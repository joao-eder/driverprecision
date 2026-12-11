//! O único pedaço do DriverPrecision que roda com privilégio.
//!
//! A GUI e a CLI (sem privilégio) chamam este binário por `pkexec`, que pede a senha. Ele aceita
//! uma lista pequena e fechada de ações — nada de comando arbitrário:
//!
//! - `instalar PACOTE...` / `remover PACOTE...` — apt-get (`install`/`remove`) com nomes validados (sem shell)
//! - `firmware` — fwupdmgr update
//! - `trim` — fstrim -av
//! - `swappiness VALOR` (0 a 100) — grava `/etc/sysctl.d/99-driverprecision.conf` e aplica com `sysctl`
//! - `apt-limpar` — apt-get clean (o cache de pacotes baixados em `/var/cache/apt/archives`)
//! - `dns-limpar` — resolvectl flush-caches
//! - `tmp-limpar` — systemd-tmpfiles --clean (só o que já passou do prazo do próprio systemd)
//! - `impressao-destravar` — cancela os trabalhos presos nas impressoras paradas e religa essas filas
//! - `trim-semanal` — `systemctl enable --now fstrim.timer` (o TRIM do SSD rodar sozinho toda semana)
//! - `perfil-desempenho` — `powerprofilesctl set performance`
//! - `lote ACAO+ACAO...` — várias ações numa chamada só (2 a 20, separadas por `+`), para o polkit
//!   pedir a senha uma única vez; o pedido inteiro é conferido antes da primeira ação e uma que
//!   falha não impede as seguintes
//! - `desfazer [ACAO...]` — desfaz, em ordem inversa, o que este binário registrou e ainda não foi
//!   desfeito; com os nomes das ações, só elas (o resto continua no registro)
//!
//! Toda ação fica registrada em `/var/lib/driverprecision/acoes.json` **antes** de executar, então
//! o `desfazer` sabe exatamente o que reverter (instalar vira remover e vice-versa; o swappiness
//! volta ao valor anterior e o arquivo do DriverPrecision é removido; o TRIM semanal é desligado de
//! novo se estava desligado; o perfil de energia volta ao que estava) mesmo se o programa morrer
//! no meio. **Sem registro, nada é executado.** Firmware, TRIM e as limpezas não têm como
//! desfazer: ficam no registro só como histórico, e dele saem sozinhas quando ficam velhas
//! ([`SEM_REVERSO_GUARDADAS`]). Depois do desfazer sai do registro o que foi desfeito; a etapa
//! que falha fica nele, para a próxima tentativa repetir só ela. A ação que o próprio programa
//! recusou (o apt devolveu erro: pacote inexistente, sem rede…) também sai do registro: como nada
//! foi feito, não há o que desfazer. Só fica registrado o que foi feito — ou o que estava sendo
//! feito quando o processo morreu.
//!
//! A janela mostra ao usuário, quando a ação falha, apenas a **última linha de stderr**: por isso
//! cada erro termina numa linha curta e completa.
//!
//! No pacote `.deb` este binário vive em `/usr/bin/driverprecision-priv`, e a política de polkit
//! (`com.driverprecision.policy`) dá a mensagem em português na hora da senha.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Onde fica o registro das ações (para o `desfazer`).
const REGISTRO: &str = "/var/lib/driverprecision/acoes.json";

/// Arquivo de sysctl do sistema, aplicado por último no boot (depois do nosso).
const SYSCTL_CONF: &str = "/etc/sysctl.conf";

/// Pastas de sysctl lidas no boot, em ordem de prioridade crescente; na primeira é gravado o
/// arquivo do DriverPrecision.
const SYSCTL_PASTAS: [&str; 3] = ["/etc/sysctl.d", "/run/sysctl.d", "/usr/lib/sysctl.d"];

/// Valor do swappiness em vigor agora (o kernel escreve aqui).
const SWAPPINESS_AGORA: &str = "/proc/sys/vm/swappiness";

/// Nome do arquivo que o DriverPrecision grava na pasta de sysctl. No boot vale o último arquivo
/// (em ordem de nome) que define a chave; por isso [`sysctl_que_vence`] recusa a ação se algum
/// arquivo chamado depois deste definir o swappiness.
const ARQUIVO_SWAPPINESS: &str = "99-driverprecision.conf";

/// Quantas entradas, de cada ação sem reverso, são guardadas no registro.
const SEM_REVERSO_GUARDADAS: usize = 10;

/// Como o helper aciona os programas do sistema. O programa real é [`Real`]; os testes passam um
/// executor falso, que só anota as chamadas, para exercitar os caminhos sem tocar no sistema.
trait Executor {
    /// Roda um programa sem shell, herdando a saída (a pessoa está vendo), e devolve o código.
    fn rodar(&mut self, programa: &str, args: &[&str], pacotes: &[String]) -> i32;

    /// Roda um programa e devolve a saída padrão, sempre em inglês (`LC_ALL=C`): quem lê a saída
    /// é o programa, não a pessoa. `Err` traz a última linha do erro.
    fn consultar(&mut self, programa: &str, args: &[&str]) -> Result<String, String>;

    /// Roda um programa e devolve o código de saída junto com a saída padrão (em inglês), para
    /// consultas em que o código também informa (`systemctl is-enabled`: 0 = ligado, 1 = desligado).
    fn status(&mut self, programa: &str, args: &[&str]) -> (i32, String);
}

/// Onde ficam, no sistema, o registro e os arquivos que a ação `swappiness` lê ou grava. Os
/// testes e `ferramentas/reproducao_dp_priv.sh` passam uma pasta temporária.
struct Caminhos {
    registro: String,
    sysctl_pastas: Vec<String>,
    sysctl_conf: String,
    swappiness_agora: String,
}

impl Caminhos {
    fn real(registro: &str) -> Self {
        Self {
            registro: registro.to_string(),
            sysctl_pastas: SYSCTL_PASTAS.iter().map(|s| s.to_string()).collect(),
            sysctl_conf: SYSCTL_CONF.to_string(),
            swappiness_agora: SWAPPINESS_AGORA.to_string(),
        }
    }

    /// O arquivo de sysctl do DriverPrecision, na primeira pasta.
    fn arquivo_swappiness(&self) -> PathBuf {
        Path::new(&self.sysctl_pastas[0]).join(ARQUIVO_SWAPPINESS)
    }
}

/// Uma ação registrada (ou desfazível).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Registro {
    /// Data e hora locais, ISO 8601 (ex.: `2026-12-10T10:26:26-03:00`), só para o humano ler.
    /// Registros gravados até a 0.2.1 trazem `epoca:<segundos desde 1970>`.
    quando: String,
    /// "instalar", "remover", "firmware", "trim", "swappiness", "apt-limpar", "dns-limpar",
    /// "tmp-limpar", "impressao-destravar", "trim-semanal" ou "perfil-desempenho".
    acao: String,
    #[serde(default)]
    pacotes: Vec<String>,
    /// Só na ação `swappiness`: o valor que estava antes, para o desfazer devolver.
    #[serde(default)]
    valor_anterior: Option<u8>,
    /// Só em `trim-semanal` ("desligado") e `perfil-desempenho` (o perfil que estava antes).
    #[serde(default)]
    texto_anterior: Option<String>,
}

/// Se a ação tem reverso no `desfazer`.
fn tem_reverso(acao: &str) -> bool {
    matches!(
        acao,
        "instalar" | "remover" | "swappiness" | "trim-semanal" | "perfil-desempenho"
    )
}

/// As ações que o `desfazer` aceita por nome (só as que têm reverso).
const ACOES_COM_REVERSO: [&str; 5] = [
    "instalar",
    "remover",
    "swappiness",
    "trim-semanal",
    "perfil-desempenho",
];

/// O que vai em `texto_anterior` quando o TRIM semanal estava desligado.
const TRIM_DESLIGADO: &str = "desligado";

/// Nome de perfil de energia que pode ser passado de volta ao `powerprofilesctl`: letras
/// minúsculas, dígitos e traço, começando por letra (é o próprio programa que os inventa:
/// `balanced`, `power-saver`, `performance`…).
fn perfil_valido(nome: &str) -> bool {
    !nome.is_empty()
        && nome.len() <= 32
        && nome.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && nome
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ExitCode::from(atender(&args, REGISTRO, &mut Real).clamp(0, 255) as u8)
}

/// Atende uma chamada e devolve o código de saída. O registro e o executor são parâmetros para
/// os testes usarem arquivo temporário e executor falso; o programa real usa [`REGISTRO`] e
/// [`Real`].
fn atender(args: &[String], registro: &str, rodar: &mut dyn Executor) -> i32 {
    atender_em(args, &Caminhos::real(registro), rodar)
}

/// [`atender`] com todos os caminhos do sistema explícitos.
fn atender_em(args: &[String], caminhos: &Caminhos, rodar: &mut dyn Executor) -> i32 {
    let Some(acao) = args.first().map(String::as_str) else {
        uso();
        return 2;
    };
    match acao {
        "instalar" | "remover" => {
            let pacotes: Vec<String> = args[1..].to_vec();
            if pacotes.is_empty() || pacotes.len() > 20 {
                eprintln!("informe de 1 a 20 pacotes");
                return 2;
            }
            if let Some(ruim) = pacotes.iter().find(|p| !pacote_valido(p)) {
                eprintln!("nome de pacote inválido: {ruim:?}");
                return 2;
            }
            let entrada = match registrar(&caminhos.registro, acao, &pacotes, None, None) {
                Ok(e) => e,
                Err(e) => return sem_registro(e),
            };
            // A chamada e o registro ficam em português; o apt só conhece `install` e `remove`.
            let verbo = if acao == "instalar" {
                "install"
            } else {
                "remove"
            };
            executar_e_anotar(
                &caminhos.registro,
                &entrada,
                rodar,
                "apt-get",
                &[verbo, "-y", "--"],
                &pacotes,
            )
        }
        "impressao-destravar" => {
            if args.len() != 1 {
                eprintln!("{acao} não recebe argumentos");
                return 2;
            }
            impressao_destravar(&caminhos.registro, rodar)
        }
        // Ações de uma chamada só, sem argumentos e sem reverso.
        "firmware" | "trim" | "apt-limpar" | "dns-limpar" | "tmp-limpar" => {
            if args.len() != 1 {
                eprintln!("{acao} não recebe argumentos");
                return 2;
            }
            match acao {
                "firmware" => sem_reverso(
                    &caminhos.registro,
                    "firmware",
                    rodar,
                    "fwupdmgr",
                    &["update"],
                ),
                "trim" => sem_reverso(&caminhos.registro, "trim", rodar, "fstrim", &["-av"]),
                "apt-limpar" => sem_reverso(
                    &caminhos.registro,
                    "apt-limpar",
                    rodar,
                    "apt-get",
                    &["clean"],
                ),
                "dns-limpar" => sem_reverso(
                    &caminhos.registro,
                    "dns-limpar",
                    rodar,
                    "resolvectl",
                    &["flush-caches"],
                ),
                "tmp-limpar" => sem_reverso(
                    &caminhos.registro,
                    acao,
                    rodar,
                    "systemd-tmpfiles",
                    &["--clean"],
                ),
                _ => unreachable!("as ações sem argumentos estão todas na lista acima"),
            }
        }
        "swappiness" => {
            // só a escrita normal do número, de 0 a 100: "010", "+10" ou texto colado são recusados
            let valor = match args.get(1).and_then(|v| v.parse::<u16>().ok()) {
                Some(v) if args.len() == 2 && v <= 100 && args[1] == n_texto(&args[1]) => v as u8,
                _ => {
                    eprintln!("uso: driverprecision-priv swappiness VALOR, com VALOR de 0 a 100");
                    return 2;
                }
            };
            swappiness(caminhos, rodar, valor)
        }
        "trim-semanal" | "perfil-desempenho" => {
            if args.len() != 1 {
                eprintln!("{acao} não recebe argumentos");
                return 2;
            }
            if acao == "trim-semanal" {
                trim_semanal(&caminhos.registro, rodar)
            } else {
                perfil_desempenho(&caminhos.registro, rodar)
            }
        }
        "lote" => lote(&args[1..], caminhos, rodar),
        "desfazer" => desfazer_em(caminhos, rodar, &args[1..]),
        "--help" | "-h" | "ajuda" => {
            uso();
            0
        }
        _ => {
            uso();
            2
        }
    }
}

/// As ações que entram num `lote`: os ajustes do sistema da tela Otimização (os que a janela
/// marca com caixinha), cada uma sem argumento de lista.
const ACOES_DO_LOTE: [&str; 4] = ["trim", "apt-limpar", "trim-semanal", "perfil-desempenho"];

/// Várias ações numa chamada só, para o polkit pedir a senha uma vez: `lote swappiness-10+trim`.
/// Cada uma é atendida como se viesse sozinha, na ordem dada; uma que falha não impede as
/// seguintes. O código é 0 quando todas deram certo, 1 quando alguma falhou e 2 quando o pedido
/// está mal formado (aí nada roda: o pedido inteiro é conferido antes da primeira ação).
fn lote(pedido: &[String], caminhos: &Caminhos, rodar: &mut dyn Executor) -> i32 {
    let aviso = || eprintln!("uso: driverprecision-priv lote ACAO+ACAO... (2 a 20 ações)");
    let [unico] = pedido else {
        aviso();
        return 2;
    };
    let partes: Vec<&str> = unico.split('+').collect();
    if !(2..=20).contains(&partes.len()) {
        aviso();
        return 2;
    }
    let mut chamadas: Vec<Vec<String>> = Vec::new();
    for parte in partes {
        let chamada: Vec<String> = match parte.split_once('-') {
            Some(("swappiness", valor))
                if valor.parse::<u16>().is_ok_and(|v| v <= 100) && valor == valor.trim() =>
            {
                vec!["swappiness".to_string(), valor.to_string()]
            }
            _ => vec![parte.to_string()],
        };
        let valido = match chamada.as_slice() {
            [a] => ACOES_DO_LOTE.contains(&a.as_str()),
            [a, v] => {
                a == "swappiness" && v.parse::<u16>().is_ok_and(|n| n <= 100) && v == &n_texto(v)
            }
            _ => false,
        };
        if !valido {
            eprintln!("lote: ação fora da lista ({parte:?})");
            return 2;
        }
        chamadas.push(chamada);
    }
    let mut codigo = 0;
    for chamada in &chamadas {
        if atender_em(chamada, caminhos, rodar) != 0 {
            codigo = 1;
        }
    }
    codigo
}

/// Se `texto` é a escrita normal de um número de 0 a 100 (sem zero à esquerda, sem sinal).
fn n_texto(texto: &str) -> String {
    texto
        .parse::<u16>()
        .map(|n| n.to_string())
        .unwrap_or_default()
}

fn uso() {
    eprintln!(
        "uso: driverprecision-priv instalar PACOTE... | remover PACOTE... | firmware | trim | \
         swappiness VALOR | apt-limpar | dns-limpar | tmp-limpar | impressao-destravar | \
         trim-semanal | perfil-desempenho | lote ACAO+ACAO... | desfazer [ACAO...]\n\
         Rodado pela GUI do DriverPrecision por pkexec; cada ação fica registrada em {REGISTRO} \
         para o desfazer."
    );
}

/// Nome de pacote apt: letras e dígitos, `. + - _ :`, começa com letra/dígito, nada de opções.
fn pacote_valido(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 100
        && p.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && p.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '_' | ':'))
}

fn sem_registro(erro: String) -> i32 {
    eprintln!("não consegui registrar a ação ({erro}): nada é feito sem registro para desfazer");
    1
}

/// Roda um programa sem shell, herdando a saída (o usuário está vendo o terminal da GUI).
fn executar(programa: &str, args: &[&str], pacotes: &[String]) -> i32 {
    let status = std::process::Command::new(programa)
        .args(args)
        .args(pacotes)
        .env("DEBIAN_FRONTEND", "noninteractive")
        .status();
    match status {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("{programa}: {e}");
            127
        }
    }
}

/// A última linha de um texto (o resto do programa mostra só ela quando dá erro).
fn ultima_linha(texto: &str) -> String {
    texto
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string()
}

/// O executor real.
struct Real;

impl Executor for Real {
    fn rodar(&mut self, programa: &str, args: &[&str], pacotes: &[String]) -> i32 {
        executar(programa, args, pacotes)
    }

    fn consultar(&mut self, programa: &str, args: &[&str]) -> Result<String, String> {
        match std::process::Command::new(programa)
            .args(args)
            .env("LC_ALL", "C")
            .output()
        {
            Ok(s) if s.status.success() => Ok(String::from_utf8_lossy(&s.stdout).into_owned()),
            Ok(s) => {
                let linha = ultima_linha(&String::from_utf8_lossy(&s.stderr));
                let codigo = s.status.code().unwrap_or(1);
                Err(if linha.is_empty() {
                    format!("{programa}: código de saída {codigo}")
                } else {
                    linha
                })
            }
            Err(e) => Err(format!("{programa}: {e}")),
        }
    }

    fn status(&mut self, programa: &str, args: &[&str]) -> (i32, String) {
        match std::process::Command::new(programa)
            .args(args)
            .env("LC_ALL", "C")
            .output()
        {
            Ok(s) => (
                s.status.code().unwrap_or(1),
                String::from_utf8_lossy(&s.stdout).into_owned(),
            ),
            Err(_) => (127, String::new()),
        }
    }
}

/// Registra a ação ANTES de executar (transacional para o desfazer) e devolve a entrada gravada.
fn registrar(
    arquivo: &str,
    acao: &str,
    pacotes: &[String],
    valor_anterior: Option<u8>,
    texto_anterior: Option<String>,
) -> Result<Registro, String> {
    let mut lista = ler_registros(arquivo)?;
    let entrada = Registro {
        quando: agora_iso(),
        acao: acao.to_string(),
        pacotes: pacotes.to_vec(),
        valor_anterior,
        texto_anterior,
    };
    lista.push(entrada.clone());
    if !tem_reverso(acao) {
        cortar_sem_reverso(&mut lista, acao);
    }
    salvar(arquivo, &lista)?;
    Ok(entrada)
}

/// Mantém o registro pequeno: das ações sem reverso, que só contam o que foi feito, ficam as
/// [`SEM_REVERSO_GUARDADAS`] mais recentes de cada tipo.
fn cortar_sem_reverso(lista: &mut Vec<Registro>, acao: &str) {
    let mut antigos: Vec<usize> = Vec::new();
    let mut iguais = 0usize;
    for (i, r) in lista.iter().enumerate().rev() {
        if r.acao == acao {
            iguais += 1;
            if iguais > SEM_REVERSO_GUARDADAS {
                antigos.push(i);
            }
        }
    }
    for i in antigos {
        lista.remove(i);
    }
}

/// Roda a ação e, se o programa devolver erro, tira do registro a entrada dela: o apt (ou o
/// fwupdmgr, ou o fstrim…) já avisou o motivo, e não há o que desfazer. Se o processo morrer no
/// meio, ninguém tira a entrada — e o desfazer continua tendo o que reverter.
fn executar_e_anotar(
    registro: &str,
    entrada: &Registro,
    rodar: &mut dyn Executor,
    programa: &str,
    args: &[&str],
    pacotes: &[String],
) -> i32 {
    let codigo = rodar.rodar(programa, args, pacotes);
    if codigo != 0 {
        if let Err(e) = cancelar_registro(registro, entrada) {
            eprintln!(
                "a ação falhou e não consegui tirá-la do registro ({e}): o desfazer vai tentar revertê-la"
            );
        }
    }
    codigo
}

/// Uma ação de uma chamada só, sem argumentos e sem reverso (firmware, TRIM e as limpezas).
fn sem_reverso(
    registro: &str,
    acao: &str,
    rodar: &mut dyn Executor,
    programa: &str,
    args: &[&str],
) -> i32 {
    let entrada = match registrar(registro, acao, &[], None, None) {
        Ok(e) => e,
        Err(e) => return sem_registro(e),
    };
    executar_e_anotar(registro, &entrada, rodar, programa, args, &[])
}

/// Tira do registro a entrada de uma ação que falhou (a última igual a ela).
fn cancelar_registro(arquivo: &str, entrada: &Registro) -> Result<(), String> {
    let mut lista = ler_registros(arquivo)?;
    if let Some(i) = lista.iter().rposition(|r| r == entrada) {
        lista.remove(i);
        salvar(arquivo, &lista)?;
    }
    Ok(())
}

fn ler_registros(arquivo: &str) -> Result<Vec<Registro>, String> {
    match std::fs::read_to_string(arquivo) {
        Ok(texto) => serde_json::from_str(&texto).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn salvar(arquivo: &str, lista: &[Registro]) -> Result<(), String> {
    let pasta = std::path::Path::new(arquivo)
        .parent()
        .expect("registro tem pasta pai");
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    let mut f = std::fs::File::create(arquivo).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut f, lista).map_err(|e| e.to_string())?;
    f.write_all(b"\n").map_err(|e| e.to_string())
}

/// Data e hora locais no formato ISO 8601, para o humano ler. Sem biblioteca de datas: a
/// conversão é feita pelo próprio sistema (`localtime_r`, que usa o fuso da máquina). Se o
/// sistema não souber informar o fuso, devolve os segundos desde 1970 — o formato das versões
/// até a 0.2.1, que continuam sendo lidas.
fn agora_iso() -> String {
    let desde_epoca = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let segundos = desde_epoca as libc::time_t;
    // SAFETY: `localtime_r` só escreve na estrutura apontada (zerada aqui) e devolve null se
    // não conseguir converter.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&segundos, &mut tm) }.is_null() {
        return format!("epoca:{desde_epoca}");
    }
    let desloc = tm.tm_gmtoff; // segundos a leste do UTC
    let (sinal, desloc) = if desloc < 0 {
        ('-', -desloc)
    } else {
        ('+', desloc)
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        sinal,
        desloc / 3600,
        (desloc % 3600) / 60
    )
}

// ---------------------------------------------------------------- -- swappiness

/// Define o swappiness (de 0 a 100) agora e nos próximos boots. O valor anterior vai no registro
/// e o `desfazer` o devolve, removendo o arquivo do DriverPrecision.
fn swappiness(caminhos: &Caminhos, rodar: &mut dyn Executor, valor: u8) -> i32 {
    if let Some(arquivo) = sysctl_que_vence(caminhos) {
        eprintln!(
            "o swappiness já é definido em {}, que tem prioridade sobre o DriverPrecision: nada foi feito",
            arquivo.display()
        );
        return 1;
    }
    let Some(atual) = ler_u8(&caminhos.swappiness_agora) else {
        eprintln!(
            "não consegui ler o swappiness atual em {}: nada foi feito",
            caminhos.swappiness_agora
        );
        return 1;
    };
    if atual == valor {
        println!("o swappiness já está em {valor}; nada a fazer");
        return 0;
    }
    let arquivo = caminhos.arquivo_swappiness();
    let Some(texto_do_arquivo) = arquivo.to_str() else {
        eprintln!("caminho inválido para o arquivo de sysctl: nada foi feito");
        return 1;
    };
    let lista = match ler_registros(&caminhos.registro) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("não consegui ler o registro ({e}): nada foi feito");
            return 1;
        }
    };
    let registrado = lista.iter().any(|r| r.acao == "swappiness");
    if arquivo.exists() && !registrado {
        eprintln!(
            "já existe {} sem registro do DriverPrecision para desfazer: nada foi feito",
            texto_do_arquivo
        );
        return 1;
    }
    let entrada = match registrar(&caminhos.registro, "swappiness", &[], Some(atual), None) {
        Ok(e) => e,
        Err(e) => return sem_registro(e),
    };
    let desiste = |motivo: String| {
        let _ = std::fs::remove_file(&arquivo);
        if let Err(e) = cancelar_registro(&caminhos.registro, &entrada) {
            eprintln!(
                "a ação falhou e não consegui tirá-la do registro ({e}): o desfazer vai devolver o swappiness a {atual}"
            );
        }
        eprintln!("{motivo}");
    };
    if let Err(e) = gravar_swappiness(&arquivo, valor) {
        desiste(format!(
            "não consegui gravar {} ({e}): o swappiness não foi alterado",
            texto_do_arquivo
        ));
        return 1;
    }
    let codigo = rodar.rodar("sysctl", &["-q", "-p", texto_do_arquivo], &[]);
    if codigo != 0 {
        desiste(format!(
            "o sysctl falhou (código {codigo}): o arquivo foi removido; o swappiness agora pode ter ficado em {valor}, confira"
        ));
        return codigo;
    }
    println!(
        "swappiness: {atual} → {valor}, agora e nos próximos boots (o desfazer devolve {atual})"
    );
    0
}

/// Grava o arquivo de sysctl do DriverPrecision sem deixar meio-arquivo para trás: escreve ao
/// lado e renomeia.
fn gravar_swappiness(arquivo: &Path, valor: u8) -> Result<(), String> {
    let pasta = arquivo.parent().ok_or("o arquivo não tem pasta")?;
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    let texto = format!(
        "# Este arquivo é do DriverPrecision. A opção \"Desfazer\" do programa o remove e\n\
         # devolve o valor que o swappiness tinha antes. Para voltar ao padrão do sistema sem\n\
         # o programa: apague este arquivo e reinicie o computador.\n\
         vm.swappiness = {valor}\n"
    );
    let temporario = PathBuf::from(format!("{}.novo", arquivo.display()));
    if let Err(e) = std::fs::write(&temporario, texto) {
        return Err(e.to_string());
    }
    if let Err(e) = std::fs::rename(&temporario, arquivo) {
        let _ = std::fs::remove_file(&temporario);
        return Err(e.to_string());
    }
    Ok(())
}

/// O arquivo de sysctl que, no boot, seria aplicado depois do nosso e definirá o swappiness
/// (levando o nosso a não valer depois de reiniciar), se houver.
fn sysctl_que_vence(caminhos: &Caminhos) -> Option<PathBuf> {
    let mut arquivos = vec![PathBuf::from(&caminhos.sysctl_conf)];
    for pasta in &caminhos.sysctl_pastas {
        if let Ok(entradas) = std::fs::read_dir(pasta) {
            let mut nomes: Vec<PathBuf> = entradas
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    nome_do_arquivo(p)
                        .is_some_and(|n| n.ends_with(".conf") && n.as_str() > ARQUIVO_SWAPPINESS)
                })
                .collect();
            arquivos.append(&mut nomes);
        }
    }
    arquivos.into_iter().find(|a| define_swappiness(a))
}

fn nome_do_arquivo(caminho: &Path) -> Option<String> {
    caminho
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
}

/// Se um arquivo de sysctl define o swappiness numa linha ativa (fora de comentário).
fn define_swappiness(arquivo: &Path) -> bool {
    let Ok(texto) = std::fs::read_to_string(arquivo) else {
        return false;
    };
    texto.lines().any(|linha| {
        let linha = linha.trim();
        if linha.is_empty() || linha.starts_with('#') || linha.starts_with(';') {
            return false;
        }
        matches!(
            linha.split('=').next().unwrap_or("").trim(),
            "vm.swappiness" | "vm/swappiness"
        )
    })
}

/// Lê um número de 0 a 255 de um arquivo de uma linha do sistema (ex.: `/proc/sys/vm/swappiness`).
fn ler_u8(arquivo: &str) -> Option<u8> {
    std::fs::read_to_string(arquivo)
        .ok()?
        .trim()
        .parse::<u8>()
        .ok()
}

// ---------------------------------------------------------------- -- TRIM semanal e perfil de energia

/// Liga o TRIM semanal do sistema (`fstrim.timer`), já valendo agora. Já ligado: nada faz. Ligado
/// mas parado: só inicia (é o que o boot faria; não há o que desfazer). Desligado: registra isso
/// **antes** e liga; o `desfazer` desliga de novo. Unidade que não existe (ou está mascarada por
/// quem administra a máquina): recusa.
fn trim_semanal(registro: &str, rodar: &mut dyn Executor) -> i32 {
    let (codigo, _) = rodar.status("systemctl", &["is-enabled", "fstrim.timer"]);
    match codigo {
        0 => {
            let (_, ativo) = rodar.status("systemctl", &["is-active", "fstrim.timer"]);
            if ativo.trim() == "active" {
                println!("o TRIM semanal já está ligado; nada a fazer");
                return 0;
            }
            let codigo = rodar.rodar("systemctl", &["start", "fstrim.timer"], &[]);
            if codigo == 0 {
                println!(
                    "o TRIM semanal estava agendado mas parado: foi iniciado (nada a desfazer)"
                );
            } else {
                eprintln!("o TRIM semanal estava agendado mas parado, e não deu para iniciá-lo");
            }
            codigo
        }
        1 => {
            let entrada = match registrar(
                registro,
                "trim-semanal",
                &[],
                None,
                Some(TRIM_DESLIGADO.to_string()),
            ) {
                Ok(e) => e,
                Err(e) => return sem_registro(e),
            };
            let codigo = executar_e_anotar(
                registro,
                &entrada,
                rodar,
                "systemctl",
                &["enable", "--now", "fstrim.timer"],
                &[],
            );
            if codigo == 0 {
                println!("TRIM semanal ligado (o desfazer desliga de novo)");
            }
            codigo
        }
        codigo => {
            eprintln!(
                "o agendador do TRIM do sistema (fstrim.timer) não está disponível aqui \
                 (código {codigo}): nada foi feito"
            );
            1
        }
    }
}

/// Põe o perfil de energia em desempenho. O perfil que estava antes vai no registro **antes** da
/// troca, e o `desfazer` o devolve. Já em desempenho: nada faz. Se o perfil anterior já está no
/// registro (aplicado antes e ainda não desfeito), não guarda outro: o primeiro é o que vale.
fn perfil_desempenho(registro: &str, rodar: &mut dyn Executor) -> i32 {
    let atual = match rodar.consultar("powerprofilesctl", &["get"]) {
        Ok(p) => p.trim().to_string(),
        Err(e) => {
            eprintln!("não consegui ler o perfil de energia ({e}): nada foi feito");
            return 1;
        }
    };
    if atual == "performance" {
        println!("o perfil de energia já está em desempenho; nada a fazer");
        return 0;
    }
    if !perfil_valido(&atual) {
        eprintln!(
            "o perfil de energia atual ({atual}) não é um que o programa saiba devolver: nada foi feito"
        );
        return 1;
    }
    let lista = match ler_registros(registro) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("não consegui ler o registro ({e}): nada foi feito");
            return 1;
        }
    };
    if lista.iter().any(|r| r.acao == "perfil-desempenho") {
        return rodar.rodar("powerprofilesctl", &["set", "performance"], &[]);
    }
    let entrada = match registrar(
        registro,
        "perfil-desempenho",
        &[],
        None,
        Some(atual.clone()),
    ) {
        Ok(e) => e,
        Err(e) => return sem_registro(e),
    };
    let codigo = executar_e_anotar(
        registro,
        &entrada,
        rodar,
        "powerprofilesctl",
        &["set", "performance"],
        &[],
    );
    if codigo == 0 {
        println!("perfil de energia: {atual} → desempenho (o desfazer devolve {atual})");
    }
    codigo
}

// ---------------------------------------------------------------- -- impressão

/// Destrava a impressão: cancela os trabalhos não concluídos que estão presos nas impressoras
/// **paradas** e religa essas impressoras. Filas que estão rodando não são tocadas (um trabalho
/// em curso lá é impressão de verdade, não trava).
fn impressao_destravar(registro: &str, rodar: &mut dyn Executor) -> i32 {
    let paradas = match rodar.consultar("lpstat", &["-p"]) {
        Ok(saida) => impressoras_paradas(&saida),
        Err(e) => {
            eprintln!("não consegui consultar as impressoras ({e}): nada foi feito");
            return 1;
        }
    };
    if paradas.is_empty() {
        println!("nenhuma impressora está parada; nada a fazer");
        return 0;
    }
    let presos = match rodar.consultar("lpstat", &["-W", "not-completed", "-o"]) {
        Ok(saida) => trabalhos_presos(&saida, &paradas),
        Err(e) => {
            eprintln!("não consegui consultar os trabalhos de impressão ({e}): nada foi feito");
            return 1;
        }
    };
    let entrada = match registrar(registro, "impressao-destravar", &[], None, None) {
        Ok(e) => e,
        Err(e) => return sem_registro(e),
    };
    let mut codigo = 0;
    if !presos.is_empty() && rodar.rodar("cancel", &[], &presos) != 0 {
        eprintln!(
            "impressão: o cancel falhou ao cancelar os trabalhos presos (veja a mensagem acima)"
        );
        codigo = 1;
    }
    if rodar.rodar("cupsenable", &[], &paradas) != 0 {
        eprintln!("impressão: não consegui religar as filas paradas (veja a mensagem acima)");
        codigo = 1;
    }
    if codigo != 0 {
        if let Err(e) = cancelar_registro(registro, &entrada) {
            eprintln!("não consegui tirar a ação do registro ({e})");
        }
        return codigo;
    }
    println!(
        "impressão destravada: {} fila(s) religada(s), {} trabalho(s) cancelado(s)",
        paradas.len(),
        presos.len()
    );
    0
}

/// Da saída de `lpstat -p` (em inglês), as impressoras paradas. Linha parada:
/// `printer NOME disabled since DATA -`; linha normal: `printer NOME is idle.  enabled since DATA`.
/// Nomes que parecem opção (começam com `-`) são ignorados.
fn impressoras_paradas(saida: &str) -> Vec<String> {
    saida
        .lines()
        .filter_map(|linha| {
            let partes: Vec<&str> = linha.split_whitespace().collect();
            match partes.as_slice() {
                ["printer", nome, "disabled", ..] if nome_valido(nome) => Some(nome.to_string()),
                _ => None,
            }
        })
        .collect()
}

/// Da saída de `lpstat -W not-completed -o` (em inglês), os identificadores dos trabalhos
/// (`IMPRESSORA-NÚMERO`) das impressoras paradas.
fn trabalhos_presos(saida: &str, paradas: &[String]) -> Vec<String> {
    saida
        .lines()
        .filter_map(|linha| linha.split_whitespace().next())
        .filter(|id| match id.rsplit_once('-') {
            Some((impressora, numero)) => {
                !numero.is_empty()
                    && numero.chars().all(|c| c.is_ascii_digit())
                    && paradas.iter().any(|p| p == impressora)
            }
            None => false,
        })
        .map(str::to_string)
        .collect()
}

/// Nome de impressora que pode ser passado como argumento: sem espaço nem traço inicial.
fn nome_valido(nome: &str) -> bool {
    !nome.is_empty() && !nome.starts_with('-')
}

// ---------------------------------------------------------------- -- desfazer

/// Uma etapa do plano de desfazer.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Etapa {
    /// `apt-get install|remove -y -- PACOTES`; `acao` é a direção em português.
    Pacote { acao: String, pacotes: Vec<String> },
    /// Devolve o swappiness a este valor e remove o arquivo do DriverPrecision.
    Swappiness(u8),
    /// Desliga de novo o TRIM semanal, que estava desligado.
    TrimSemanal,
    /// Devolve o perfil de energia a este perfil.
    Perfil(String),
}

impl Etapa {
    fn descricao(&self) -> String {
        match self {
            Etapa::Pacote { acao, pacotes } => format!("{acao} {}", pacotes.join(" ")),
            Etapa::Swappiness(valor) => format!("swappiness de volta para {valor}"),
            Etapa::TrimSemanal => "TRIM semanal de volta para desligado".to_string(),
            Etapa::Perfil(nome) => format!("perfil de energia de volta para {nome}"),
        }
    }
}

/// O plano de desfazer, em ordem inversa à do registro: cada instalar vira remover e vice-versa,
/// e o swappiness volta ao valor anterior. Cada etapa vem com a entrada que a originou; as ações
/// sem reverso (firmware, TRIM, limpezas) não geram etapa. Registro velho ou adulterado, com valor
/// que não passa na conferência, também não gera: nada é executado com argumento suspeito.
fn plano_desfazer(lista: &[Registro]) -> Vec<(&Registro, Etapa)> {
    lista
        .iter()
        .rev()
        .filter_map(|r| {
            match (
                r.acao.as_str(),
                r.valor_anterior,
                r.texto_anterior.as_deref(),
            ) {
                ("instalar", _, _) => Some((
                    r,
                    Etapa::Pacote {
                        acao: "remover".to_string(),
                        pacotes: r.pacotes.clone(),
                    },
                )),
                ("remover", _, _) => Some((
                    r,
                    Etapa::Pacote {
                        acao: "instalar".to_string(),
                        pacotes: r.pacotes.clone(),
                    },
                )),
                ("swappiness", Some(valor), _) if valor <= 100 => {
                    Some((r, Etapa::Swappiness(valor)))
                }
                ("trim-semanal", _, Some(TRIM_DESLIGADO)) => Some((r, Etapa::TrimSemanal)),
                ("perfil-desempenho", _, Some(perfil)) if perfil_valido(perfil) => {
                    Some((r, Etapa::Perfil(perfil.to_string())))
                }
                _ => None,
            }
        })
        .collect()
}

fn executar_etapa(etapa: &Etapa, caminhos: &Caminhos, rodar: &mut dyn Executor) -> i32 {
    match etapa {
        Etapa::Pacote { acao, pacotes } => {
            // a direção fica em português no registro e na mensagem; o apt só conhece `install`/`remove`
            let verbo = if acao == "instalar" {
                "install"
            } else {
                "remove"
            };
            rodar.rodar("apt-get", &[verbo, "-y", "--"], pacotes)
        }
        Etapa::Swappiness(valor) => {
            let arquivo = caminhos.arquivo_swappiness();
            if arquivo.exists() {
                if let Err(e) = std::fs::remove_file(&arquivo) {
                    eprintln!(
                        "não consegui remover {} ({e}): o swappiness não foi devolvido",
                        arquivo.display()
                    );
                    return 1;
                }
            }
            rodar.rodar(
                "sysctl",
                &["-q", "-w", &format!("vm.swappiness={valor}")],
                &[],
            )
        }
        Etapa::TrimSemanal => rodar.rodar("systemctl", &["disable", "--now", "fstrim.timer"], &[]),
        Etapa::Perfil(nome) => rodar.rodar("powerprofilesctl", &["set", nome], &[]),
    }
}

/// Desfaz, em ordem inversa, o que está no registro. O que foi desfeito sai do registro (inclusive
/// firmware e TRIM, que não têm reverso); a etapa que falha continua nele, para um `desfazer`
/// seguinte repetir só ela.
///
/// Com `apenas` (nomes de [`ACOES_COM_REVERSO`]), desfaz só as ações pedidas e deixa todo o resto
/// no registro como está — é o que a tela Otimização usa para desfazer os ajustes dela sem
/// desinstalar drivers que a tela Drivers instalou.
fn desfazer_em(caminhos: &Caminhos, rodar: &mut dyn Executor, apenas: &[String]) -> i32 {
    if let Some(ruim) = apenas
        .iter()
        .find(|a| !ACOES_COM_REVERSO.contains(&a.as_str()))
    {
        eprintln!("desfazer: ação desconhecida ou sem desfazer ({ruim:?})");
        uso();
        return 2;
    }
    let registro = &caminhos.registro;
    let lista = match ler_registros(registro) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("não consegui ler o registro ({e})");
            return 1;
        }
    };
    let selecionada = |r: &Registro| apenas.is_empty() || apenas.contains(&r.acao);
    let plano: Vec<(&Registro, Etapa)> = plano_desfazer(&lista)
        .into_iter()
        .filter(|(r, _)| selecionada(r))
        .collect();
    if plano.is_empty() {
        println!("nada para desfazer");
        return 0;
    }
    let mut falharam: Vec<Registro> = Vec::new();
    for (entrada, etapa) in &plano {
        println!("desfazendo: {}", etapa.descricao());
        if executar_etapa(etapa, caminhos, rodar) == 0 {
            continue;
        }
        falharam.push((*entrada).clone());
    }
    let falhas = falharam.len();
    // Sem filtro, do registro saem todas as ações desfeitas (e as sem reverso, que só contam
    // histórico). Com filtro, saem só as pedidas que foram desfeitas; o resto continua.
    let mut fica: Vec<Registro> = if apenas.is_empty() {
        falharam
    } else {
        lista
            .into_iter()
            .filter(|r| {
                !selecionada(r)
                    || plano_desfazer(std::slice::from_ref(r)).is_empty()
                    || falharam.contains(r)
            })
            .collect()
    };
    if apenas.is_empty() {
        fica.reverse(); // a ordem original do registro
    }
    if let Err(e) = salvar(registro, &fica) {
        eprintln!("não consegui atualizar o registro ({e}): um novo desfazer vai repetir o que já foi desfeito");
        return 1;
    }
    if falhas == 0 {
        println!("desfeito");
        0
    } else {
        eprintln!(
            "desfazer incompleto: {} etapa(s) falharam e continuam no registro; \
             tentar de novo repete só elas",
            falhas
        );
        1
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::VecDeque;
    use std::path::PathBuf;

    // ---------------------------------------------------------------- -- apoio: executor falso e arquivos temporários

    /// Executor falso: anota cada chamada (programa e argumentos) e devolve os códigos
    /// programados, um por chamada — 0 quando a lista acabou. As consultas devolvem as saídas
    /// programadas, uma por chamada, na ordem.
    #[derive(Default)]
    struct Falso {
        chamadas: Vec<String>,
        codigos: VecDeque<i32>,
        saidas: VecDeque<Result<String, String>>,
        /// Respostas de [`Executor::status`]: código e saída, uma por chamada.
        status: VecDeque<(i32, String)>,
    }

    impl Falso {
        fn consulta(&mut self, saida: &str) {
            self.saidas.push_back(Ok(saida.to_string()));
        }

        fn consulta_falha(&mut self, erro: &str) {
            self.saidas.push_back(Err(erro.to_string()));
        }

        fn estado(&mut self, codigo: i32, saida: &str) {
            self.status.push_back((codigo, saida.to_string()));
        }

        fn acoes(&self, reg: &Temporario) -> Vec<String> {
            ler_registros(reg.caminho())
                .unwrap()
                .iter()
                .map(|r| r.acao.clone())
                .collect()
        }
    }

    impl Executor for Falso {
        fn rodar(&mut self, programa: &str, args: &[&str], pacotes: &[String]) -> i32 {
            let mut tudo: Vec<String> = vec![programa.to_string()];
            tudo.extend(args.iter().map(|s| s.to_string()));
            tudo.extend(pacotes.iter().cloned());
            self.chamadas.push(tudo.join(" "));
            self.codigos.pop_front().unwrap_or(0)
        }

        fn consultar(&mut self, programa: &str, args: &[&str]) -> Result<String, String> {
            self.chamadas
                .push(format!("{programa} {} → (saída lida)", args.join(" ")));
            self.saidas.pop_front().unwrap_or_else(|| Ok(String::new()))
        }

        fn status(&mut self, programa: &str, args: &[&str]) -> (i32, String) {
            self.chamadas.push(format!(
                "{programa} {} → (código e saída lidos)",
                args.join(" ")
            ));
            self.status.pop_front().unwrap_or((0, String::new()))
        }
    }

    /// Um registro em arquivo temporário, apagado quando sai de escopo.
    struct Temporario(PathBuf);

    impl Temporario {
        fn novo(nome: &str) -> Self {
            Self(
                std::env::temp_dir()
                    .join(format!("dp-priv-teste-{nome}-{}.json", std::process::id())),
            )
        }

        fn caminho(&self) -> &str {
            self.0.to_str().unwrap()
        }
    }

    impl Drop for Temporario {
        fn drop(&mut self) {
            std::fs::remove_file(&self.0).ok();
        }
    }

    /// Uma pasta temporária com os arquivos que a ação `swappiness` usa, apagada quando sai de
    /// escopo. O "valor em vigor" começa em 60.
    struct Sistema {
        raiz: PathBuf,
        caminhos: Caminhos,
    }

    impl Sistema {
        fn novo(nome: &str) -> Self {
            let raiz = std::env::temp_dir().join(format!(
                "dp-priv-teste-sistema-{nome}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&raiz);
            let caminhos = Caminhos {
                registro: raiz
                    .join("registro/acoes.json")
                    .to_string_lossy()
                    .into_owned(),
                sysctl_pastas: vec![
                    raiz.join("etc-sysctl.d").to_string_lossy().into_owned(),
                    raiz.join("run-sysctl.d").to_string_lossy().into_owned(),
                    raiz.join("lib-sysctl.d").to_string_lossy().into_owned(),
                ],
                sysctl_conf: raiz.join("sysctl.conf").to_string_lossy().into_owned(),
                swappiness_agora: raiz.join("proc-swappiness").to_string_lossy().into_owned(),
            };
            std::fs::create_dir_all(&caminhos.sysctl_pastas[0]).unwrap();
            std::fs::write(&caminhos.swappiness_agora, "60\n").unwrap();
            Self { raiz, caminhos }
        }

        fn em_vigor(&self) -> u8 {
            ler_u8(&self.caminhos.swappiness_agora).unwrap()
        }

        /// Simula o kernel aceitando o valor que o `sysctl` aplicou.
        fn aplica(&self, valor: u8) {
            std::fs::write(&self.caminhos.swappiness_agora, format!("{valor}\n")).unwrap();
        }

        fn swappiness(&self, falso: &mut Falso, valor: &str) -> i32 {
            let args = vec!["swappiness".to_string(), valor.to_string()];
            atender_em(&args, &self.caminhos, falso)
        }

        fn desfazer(&self, falso: &mut Falso) -> i32 {
            atender_em(&["desfazer".to_string()], &self.caminhos, falso)
        }
    }

    impl Drop for Sistema {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.raiz).ok();
        }
    }

    fn args(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    fn atender_com(falso: &mut Falso, reg: &Temporario, l: &[&str]) -> i32 {
        atender(&args(l), reg.caminho(), falso)
    }

    // ---------------------------------------------------------------- -- o caminho feliz

    #[test]
    fn instalar_e_remover_chegam_ao_apt_com_os_verbos_do_apt() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("verbos");
        assert_eq!(
            atender_com(&mut falso, &reg, &["instalar", "mangohud", "gamemode"]),
            0
        );
        assert_eq!(
            atender_com(&mut falso, &reg, &["remover", "pacote-velho"]),
            0
        );
        assert_eq!(
            falso.chamadas,
            [
                "apt-get install -y -- mangohud gamemode",
                "apt-get remove -y -- pacote-velho",
            ]
        );
        let lista = ler_registros(reg.caminho()).unwrap();
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[0].acao, "instalar");
        assert_eq!(lista[0].pacotes, ["mangohud", "gamemode"]);
        assert_eq!(lista[1].acao, "remover");
        assert_eq!(lista[1].pacotes, ["pacote-velho"]);
    }

    #[test]
    fn desfazer_reverte_na_ordem_inversa_e_esvazia_o_registro() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("desfazer");
        assert_eq!(atender_com(&mut falso, &reg, &["instalar", "mangohud"]), 0);
        assert_eq!(atender_com(&mut falso, &reg, &["firmware"]), 0);
        assert_eq!(
            atender_com(&mut falso, &reg, &["remover", "pacote-velho"]),
            0
        );
        falso.chamadas.clear();

        assert_eq!(atender_com(&mut falso, &reg, &["desfazer"]), 0);
        assert_eq!(
            falso.chamadas,
            [
                "apt-get install -y -- pacote-velho",
                "apt-get remove -y -- mangohud"
            ]
        );
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());

        assert_eq!(atender_com(&mut falso, &reg, &["desfazer"]), 0);
        assert_eq!(
            falso.chamadas.len(),
            2,
            "um segundo desfazer não repete o plano"
        );
    }

    #[test]
    fn etapa_que_falha_no_desfazer_continua_no_registro() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("desfazer-parcial");
        assert_eq!(atender_com(&mut falso, &reg, &["instalar", "mangohud"]), 0);
        assert_eq!(atender_com(&mut falso, &reg, &["instalar", "gamescope"]), 0);
        falso.chamadas.clear();
        falso.codigos.push_back(100); // a primeira etapa do desfazer (a mais recente) falha

        assert_eq!(atender_com(&mut falso, &reg, &["desfazer"]), 1);
        assert_eq!(
            falso.chamadas,
            [
                "apt-get remove -y -- gamescope",
                "apt-get remove -y -- mangohud"
            ]
        );
        let lista = ler_registros(reg.caminho()).unwrap();
        assert_eq!(lista.len(), 1, "só a etapa que falhou continua: {lista:?}");
        assert_eq!(lista[0].acao, "instalar");
        assert_eq!(lista[0].pacotes, ["gamescope"]);

        falso.chamadas.clear();
        assert_eq!(atender_com(&mut falso, &reg, &["desfazer"]), 0);
        assert_eq!(falso.chamadas, ["apt-get remove -y -- gamescope"]);
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
    }

    #[test]
    fn acao_que_o_programa_recusou_nao_fica_no_registro() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("recusada");
        assert_eq!(atender_com(&mut falso, &reg, &["instalar", "mangohud"]), 0);
        falso.codigos.push_back(100); // o apt não achou este pacote
        assert_eq!(
            atender_com(&mut falso, &reg, &["instalar", "pacote-inexistente"]),
            100
        );
        falso.codigos.push_back(100); // o fwupdmgr falhou
        assert_eq!(atender_com(&mut falso, &reg, &["firmware"]), 100);
        assert_eq!(atender_com(&mut falso, &reg, &["remover", "lixo"]), 0);

        // só o que foi feito (código 0) continua registrado
        let lista = ler_registros(reg.caminho()).unwrap();
        let resumo: Vec<String> = lista
            .iter()
            .map(|r| format!("{} {}", r.acao, r.pacotes.join(" ")))
            .collect();
        assert_eq!(resumo, ["instalar mangohud", "remover lixo"]);

        // o desfazer reverte só isso, e esvazia o registro
        falso.chamadas.clear();
        assert_eq!(atender_com(&mut falso, &reg, &["desfazer"]), 0);
        assert_eq!(
            falso.chamadas,
            [
                "apt-get install -y -- lixo",
                "apt-get remove -y -- mangohud"
            ]
        );
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
    }

    #[test]
    fn firmware_e_trim_rodam_o_programa_certo_quando_ha_registro() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("firmware-trim");
        assert_eq!(atender_com(&mut falso, &reg, &["firmware"]), 0);
        assert_eq!(atender_com(&mut falso, &reg, &["trim"]), 0);
        assert_eq!(falso.chamadas, ["fwupdmgr update", "fstrim -av"]);
        let lista = ler_registros(reg.caminho()).unwrap();
        assert_eq!(
            lista.iter().map(|r| r.acao.as_str()).collect::<Vec<_>>(),
            ["firmware", "trim"]
        );
    }

    #[test]
    fn limpezas_rodam_o_programa_certo_ficam_registradas_e_nao_geram_desfazer() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("limpezas");
        assert_eq!(atender_com(&mut falso, &reg, &["apt-limpar"]), 0);
        assert_eq!(atender_com(&mut falso, &reg, &["dns-limpar"]), 0);
        assert_eq!(atender_com(&mut falso, &reg, &["tmp-limpar"]), 0);
        assert_eq!(
            falso.chamadas,
            [
                "apt-get clean",
                "resolvectl flush-caches",
                "systemd-tmpfiles --clean",
            ]
        );
        assert_eq!(
            falso.acoes(&reg),
            ["apt-limpar", "dns-limpar", "tmp-limpar"]
        );

        falso.chamadas.clear();
        assert_eq!(atender_com(&mut falso, &reg, &["desfazer"]), 0);
        assert!(falso.chamadas.is_empty(), "limpeza não tem reverso");
    }

    #[test]
    fn limpeza_recusada_passa_o_codigo_e_sai_do_registro() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("limpeza-recusada");
        // o systemd-resolved não está rodando: o resolvectl devolve 1
        falso.codigos.push_back(1);
        assert_eq!(atender_com(&mut falso, &reg, &["dns-limpar"]), 1);
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
    }

    #[test]
    fn acoes_sem_reverso_velhas_sao_cortadas_do_registro() {
        let reg = Temporario::novo("corte");
        for _ in 0..13 {
            registrar(reg.caminho(), "trim", &[], None, None).unwrap();
        }
        assert_eq!(
            ler_registros(reg.caminho()).unwrap().len(),
            SEM_REVERSO_GUARDADAS
        );
        // as de outro tipo, e as que têm reverso, não são cortadas
        registrar(reg.caminho(), "instalar", &[String::from("a")], None, None).unwrap();
        registrar(reg.caminho(), "firmware", &[], None, None).unwrap();
        for _ in 0..12 {
            registrar(reg.caminho(), "dns-limpar", &[], None, None).unwrap();
        }
        let lista = ler_registros(reg.caminho()).unwrap();
        let conta = |acao: &str| lista.iter().filter(|r| r.acao == acao).count();
        assert_eq!(conta("trim"), SEM_REVERSO_GUARDADAS);
        assert_eq!(conta("dns-limpar"), SEM_REVERSO_GUARDADAS);
        assert_eq!(conta("instalar"), 1);
        assert_eq!(conta("firmware"), 1);
    }

    #[test]
    fn sem_registro_nenhuma_acao_executa() {
        // caminho impossível: onde o programa criaria a pasta do registro existe um arquivo comum
        let bloq = Temporario::novo("bloq");
        std::fs::write(&bloq.0, b"arquivo").unwrap();
        let impossivel = bloq.0.join("acoes.json").to_string_lossy().into_owned();
        let sistema = Sistema::novo("bloq");
        let mut caminhos = Caminhos {
            registro: impossivel,
            ..Caminhos::real("")
        };
        caminhos.sysctl_pastas = sistema.caminhos.sysctl_pastas.clone();
        caminhos.sysctl_conf = sistema.caminhos.sysctl_conf.clone();
        caminhos.swappiness_agora = sistema.caminhos.swappiness_agora.clone();
        let mut falso = Falso::default();
        falso.consulta(FILAS);
        falso.consulta("EPSON_L3250_Series-12   joao   2048   Fri Dec 11 08:15:02 2026");
        for l in [
            vec!["instalar", "mangohud"],
            vec!["remover", "mangohud"],
            vec!["firmware"],
            vec!["trim"],
            vec!["apt-limpar"],
            vec!["dns-limpar"],
            vec!["tmp-limpar"],
            vec!["impressao-destravar"],
            vec!["swappiness", "10"],
        ] {
            let codigo = atender_em(&args(&l), &caminhos, &mut falso);
            assert_eq!(codigo, 1, "{l:?}");
        }
        // As únicas chamadas são as duas leituras do CUPS (consultas, não alteram nada).
        assert_eq!(
            falso.chamadas,
            [
                "lpstat -p → (saída lida)",
                "lpstat -W not-completed -o → (saída lida)",
            ],
            "nenhum programa que altera o sistema é executado sem registro"
        );
        assert!(
            !sistema.caminhos.arquivo_swappiness().exists(),
            "o arquivo de sysctl não é gravado sem registro"
        );
    }

    #[test]
    fn quando_e_uma_data_e_hora_legiveis() {
        let t = agora_iso();
        let c: Vec<char> = t.chars().collect();
        assert_eq!(c.len(), 25, "{t}");
        for (i, ch) in c.iter().enumerate() {
            match i {
                4 | 7 => assert_eq!(*ch, '-', "{t}"),
                10 => assert_eq!(*ch, 'T', "{t}"),
                13 | 16 | 22 => assert_eq!(*ch, ':', "{t}"),
                19 => assert!(matches!(ch, '+' | '-'), "{t}"),
                _ => assert!(ch.is_ascii_digit(), "{t}"),
            }
        }
        assert!(t.starts_with("20"), "{t}");
    }

    // ---------------------------------------------------------------- -- impressão

    const FILAS: &str = "printer EPSON_L3250_Series disabled since Fri Dec 11 08:15:02 2026 -\n\
                         \tFilter failed\n\
                         printer HP_LaserJet_M1536dnf_MFP_F5A2FC is idle.  enabled since Fri Dec 11 08:15:02 2026\n\
                         printer HP_LaserJet_M1536dnf_MFP_F5A2FC/ duplex is idle.  enabled since Fri Dec 11 08:15:02 2026\n";

    #[test]
    fn impressora_parada_e_trabalhos_presos_sao_lidos_da_saida_do_lpstat() {
        assert_eq!(impressoras_paradas(FILAS), ["EPSON_L3250_Series"]);
        assert_eq!(
            trabalhos_presos(
                "EPSON_L3250_Series-12   joao   2048   Fri Dec 11 08:15:02 2026\n\
                 HP_LaserJet_M1536dnf_MFP_F5A2FC-7   maria   1024   Fri Dec 11 08:16:02 2026\n\
                 EPSON_L3250_Series-13   ana   512   Fri Dec 11 08:17:02 2026\n",
                &["EPSON_L3250_Series".to_string()]
            ),
            ["EPSON_L3250_Series-12", "EPSON_L3250_Series-13"]
        );
    }

    #[test]
    fn linhas_fora_do_formato_e_nomes_perigosos_sao_ignorados() {
        assert!(impressoras_paradas("").is_empty());
        assert!(impressoras_paradas("lpstat: No destinations added.\n").is_empty());
        assert!(impressoras_paradas("printer -a disabled since x -").is_empty());
        assert_eq!(
            impressoras_paradas("printer X disabled since x -\nprinter -y disabled since x -"),
            ["X"]
        );
        let x = ["X".to_string()];
        // sem número, com letras no número, de outra impressora ou sem traço: nada
        assert!(trabalhos_presos("X-   joao   1   data\nX-abc   joao   1   data\nY-1   joao   1   data\nX1   joao   1   data\n-1 joao 1 data", &x).is_empty());
        assert_eq!(trabalhos_presos("X-1   joao   1   data", &x), ["X-1"]);
    }

    #[test]
    fn impressao_destravar_cancela_os_presos_e_religa_as_paradas() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("impressao");
        falso.consulta(FILAS);
        falso.consulta(
            "EPSON_L3250_Series-12   joao   2048   Fri Dec 11 08:15:02 2026\n\
             HP_LaserJet_M1536dnf_MFP_F5A2FC-7   maria   1024   Fri Dec 11 08:16:02 2026\n",
        );
        assert_eq!(atender_com(&mut falso, &reg, &["impressao-destravar"]), 0);
        assert_eq!(
            falso.chamadas,
            [
                "lpstat -p → (saída lida)",
                "lpstat -W not-completed -o → (saída lida)",
                // o trabalho da fila que está rodando (HP) não é tocado
                "cancel EPSON_L3250_Series-12",
                "cupsenable EPSON_L3250_Series",
            ]
        );
        assert_eq!(falso.acoes(&reg), ["impressao-destravar"]);
    }

    #[test]
    fn impressora_parada_sem_trabalhos_so_e_religada() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("impressao-sem-trabalho");
        falso.consulta(FILAS);
        falso.consulta(
            "HP_LaserJet_M1536dnf_MFP_F5A2FC-7   maria   1024   Fri Dec 11 08:16:02 2026\n",
        );
        assert_eq!(atender_com(&mut falso, &reg, &["impressao-destravar"]), 0);
        assert_eq!(
            falso.chamadas.split_off(2),
            ["cupsenable EPSON_L3250_Series"]
        );
    }

    #[test]
    fn sem_impressora_parada_nada_e_feito_nem_registrado() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("impressao-normal");
        falso.consulta("printer X is idle.  enabled since Fri Dec 11 08:15:02 2026");
        falso.consulta("X-1   joao   1   Fri Dec 11 08:15:02 2026");
        assert_eq!(atender_com(&mut falso, &reg, &["impressao-destravar"]), 0);
        assert_eq!(falso.chamadas.len(), 1, "só a primeira consulta");
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
    }

    #[test]
    fn cups_fora_do_ar_recusa_a_impressao() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("impressao-fora");
        falso.consulta_falha("lpstat: Scheduler is not running.");
        assert_eq!(atender_com(&mut falso, &reg, &["impressao-destravar"]), 1);
        assert_eq!(falso.chamadas.len(), 1);
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());

        // fila parada, mas a lista de trabalhos não veio: também nada
        falso.chamadas.clear();
        falso.consulta(FILAS);
        falso.consulta_falha("lpstat: Scheduler is not running.");
        assert_eq!(atender_com(&mut falso, &reg, &["impressao-destravar"]), 1);
        assert_eq!(falso.chamadas.len(), 2, "{:?}", falso.chamadas);
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
    }

    #[test]
    fn cancel_que_falha_nao_impede_de_religar_a_fila() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("impressao-cancel-falha");
        falso.consulta(FILAS);
        falso.consulta("EPSON_L3250_Series-12   joao   2048   Fri Dec 11 08:15:02 2026");
        falso.codigos.push_back(1); // o cancel falha
        assert_eq!(atender_com(&mut falso, &reg, &["impressao-destravar"]), 1);
        assert_eq!(
            falso.chamadas.split_off(2),
            [
                "cancel EPSON_L3250_Series-12",
                "cupsenable EPSON_L3250_Series"
            ]
        );
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
    }

    // ---------------------------------------------------------------- -- swappiness

    #[test]
    fn swappiness_grava_o_arquivo_aplica_e_o_desfazer_devolve() {
        let sistema = Sistema::novo("swappiness");
        let arquivo = sistema.caminhos.arquivo_swappiness();
        let mut falso = Falso::default();
        assert_eq!(sistema.swappiness(&mut falso, "10"), 0);
        assert_eq!(
            falso.chamadas,
            [format!("sysctl -q -p {}", arquivo.display())]
        );
        let gravado = std::fs::read_to_string(&arquivo).unwrap();
        assert_eq!(gravado.lines().last(), Some("vm.swappiness = 10"));
        assert!(
            gravado
                .lines()
                .all(|l| l.starts_with('#') || l == "vm.swappiness = 10"),
            "{gravado}"
        );
        let lista = ler_registros(&sistema.caminhos.registro).unwrap();
        assert_eq!(lista[0].acao, "swappiness");
        assert_eq!(lista[0].valor_anterior, Some(60));
        assert!(lista[0].pacotes.is_empty());

        sistema.aplica(10);
        assert_eq!(
            sistema.swappiness(&mut falso, "10"),
            0,
            "já está: nada a fazer"
        );
        assert_eq!(falso.chamadas.len(), 1);
        assert_eq!(ler_registros(&sistema.caminhos.registro).unwrap().len(), 1);

        falso.chamadas.clear();
        assert_eq!(sistema.desfazer(&mut falso), 0);
        assert_eq!(falso.chamadas, ["sysctl -q -w vm.swappiness=60"]);
        assert!(!arquivo.exists(), "o desfazer remove o arquivo");
        assert!(ler_registros(&sistema.caminhos.registro)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn swappiness_entra_no_desfazer_na_ordem_certa() {
        let sistema = Sistema::novo("swappiness-ordem");
        let mut falso = Falso::default();
        let instalar = || vec!["instalar".to_string(), "mangohud".to_string()];
        assert_eq!(atender_em(&instalar(), &sistema.caminhos, &mut falso), 0);
        assert_eq!(sistema.swappiness(&mut falso, "10"), 0);
        assert_eq!(
            atender_em(
                &["remover".to_string(), "lixo".to_string()],
                &sistema.caminhos,
                &mut falso
            ),
            0
        );
        falso.chamadas.clear();
        assert_eq!(sistema.desfazer(&mut falso), 0);
        assert_eq!(
            falso.chamadas,
            [
                "apt-get install -y -- lixo",
                "sysctl -q -w vm.swappiness=60",
                "apt-get remove -y -- mangohud",
            ]
        );
    }

    #[test]
    fn swappiness_que_o_sysctl_recusou_deixa_tudo_como_estava() {
        let sistema = Sistema::novo("swappiness-sysctl-falha");
        let arquivo = sistema.caminhos.arquivo_swappiness();
        let mut falso = Falso::default();
        falso.codigos.push_back(255);
        assert_eq!(sistema.swappiness(&mut falso, "10"), 255);
        assert!(
            !arquivo.exists(),
            "o arquivo não fica sem ter sido aplicado"
        );
        assert!(ler_registros(&sistema.caminhos.registro)
            .unwrap()
            .is_empty());

        // depois de devolver o valor, o sysctl falha no desfazer: a entrada continua
        falso.codigos.clear();
        assert_eq!(sistema.swappiness(&mut falso, "10"), 0);
        falso.codigos.push_back(1);
        assert_eq!(sistema.desfazer(&mut falso), 1);
        let lista = ler_registros(&sistema.caminhos.registro).unwrap();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].acao, "swappiness");
        assert_eq!(lista[0].valor_anterior, Some(60));
        // tentar de novo repete só ela
        assert_eq!(sistema.desfazer(&mut falso), 0);
        assert_eq!(
            falso.chamadas.split_off(falso.chamadas.len() - 1),
            ["sysctl -q -w vm.swappiness=60"]
        );
        assert!(ler_registros(&sistema.caminhos.registro)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn swappiness_nao_e_oferecido_quem_outro_arquivo_vence() {
        // /etc/sysctl.conf é aplicado depois do nosso arquivo
        let sistema = Sistema::novo("swappiness-vencido");
        std::fs::write(
            &sistema.caminhos.sysctl_conf,
            "# vm.swappiness = 10\n\nvm.swappiness=30\n",
        )
        .unwrap();
        let mut falso = Falso::default();
        assert_eq!(sistema.swappiness(&mut falso, "10"), 1);
        assert_eq!(sistema.em_vigor(), 60);

        // comentário lá não conta
        std::fs::write(
            &sistema.caminhos.sysctl_conf,
            "# vm.swappiness = 10\n;vm.swappiness=1\n",
        )
        .unwrap();
        assert_eq!(sistema.swappiness(&mut falso, "10"), 0);

        // arquivo com nome posterior ao nosso, em qualquer pasta, também vence
        let sistema = Sistema::novo("swappiness-vencido-2");
        std::fs::create_dir_all(sistema.raiz.join("lib-sysctl.d")).unwrap();
        std::fs::write(
            sistema.raiz.join("lib-sysctl.d/local.conf"),
            "vm/swappiness = 20\n",
        )
        .unwrap();
        let mut falso = Falso::default();
        assert_eq!(sistema.swappiness(&mut falso, "10"), 1);
        assert!(falso.chamadas.is_empty());

        // o nome anterior ao nosso perde para o nosso: a ação segue
        std::fs::remove_file(sistema.raiz.join("lib-sysctl.d/local.conf")).unwrap();
        std::fs::write(
            sistema.raiz.join("etc-sysctl.d/60-x.conf"),
            "vm.swappiness = 20\n",
        )
        .unwrap();
        assert_eq!(sistema.swappiness(&mut falso, "10"), 0);
    }

    #[test]
    fn arquivo_de_outrem_sem_registro_e_recusado() {
        let sistema = Sistema::novo("swappiness-arquivo-alheio");
        let arquivo = sistema.caminhos.arquivo_swappiness();
        std::fs::write(&arquivo, "vm.swappiness = 5\n").unwrap();
        let mut falso = Falso::default();
        assert_eq!(sistema.swappiness(&mut falso, "10"), 1);
        assert!(falso.chamadas.is_empty());
        assert_eq!(
            std::fs::read_to_string(&arquivo).unwrap(),
            "vm.swappiness = 5\n"
        );
        assert!(ler_registros(&sistema.caminhos.registro)
            .unwrap()
            .is_empty());

        // com registro pendente nosso, o arquivo é nosso: a ação segue
        registrar(
            &sistema.caminhos.registro,
            "swappiness",
            &[],
            Some(40),
            None,
        )
        .unwrap();
        sistema.aplica(50);
        assert_eq!(sistema.swappiness(&mut falso, "10"), 0);
        let lista = ler_registros(&sistema.caminhos.registro).unwrap();
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[1].valor_anterior, Some(50));
    }

    #[test]
    fn swappiness_sem_ler_o_valor_atual_recusa() {
        let sistema = Sistema::novo("swappiness-sem-ler");
        std::fs::remove_file(&sistema.caminhos.swappiness_agora).unwrap();
        let mut falso = Falso::default();
        assert_eq!(sistema.swappiness(&mut falso, "10"), 1);
        assert!(falso.chamadas.is_empty());
        assert!(!sistema.caminhos.arquivo_swappiness().exists());
    }

    #[test]
    fn valor_do_swappiness_invalido_e_recusado() {
        let sistema = Sistema::novo("swappiness-invalido");
        let mut falso = Falso::default();
        for l in [
            vec!["swappiness"],
            vec!["swappiness", "101"],
            vec!["swappiness", "-1"],
            vec!["swappiness", "abc"],
            vec!["swappiness", "010"],
            vec!["swappiness", "+10"],
            vec!["swappiness", "10", "20"],
        ] {
            let codigo = atender_em(&args(&l), &sistema.caminhos, &mut falso);
            assert_eq!(codigo, 2, "{l:?}");
        }
        assert!(falso.chamadas.is_empty(), "{:?}", falso.chamadas);
        assert!(!sistema.caminhos.arquivo_swappiness().exists());
        assert_eq!(sistema.em_vigor(), 60);

        // os limites são aceitos
        assert_eq!(sistema.swappiness(&mut falso, "0"), 0);
        assert_eq!(
            std::fs::read_to_string(sistema.caminhos.arquivo_swappiness())
                .unwrap()
                .lines()
                .last(),
            Some("vm.swappiness = 0")
        );
        sistema.aplica(0);
        assert_eq!(sistema.swappiness(&mut falso, "100"), 0);
    }

    #[test]
    fn registro_antigo_sem_o_valor_anterior_ainda_e_lido_e_nao_gera_etapa() {
        let reg = Temporario::novo("swappiness-antigo");
        std::fs::write(
            &reg.0,
            r#"[{"quando":"2026-12-11T10:00:00-03:00","acao":"swappiness","pacotes":[]}]"#,
        )
        .unwrap();
        let lista = ler_registros(reg.caminho()).unwrap();
        assert_eq!(lista[0].valor_anterior, None);
        assert!(plano_desfazer(&lista).is_empty());
    }

    // ---------------------------------------------------------------- -- recusa

    #[test]
    fn pacotes_validos_e_tentativas_de_injecao() {
        assert!(pacote_valido("gamemode"));
        assert!(pacote_valido("nvidia-driver-580"));
        assert!(pacote_valido("libvulkan1:i386"));
        assert!(pacote_valido("python3-pip"));

        // nada de opções, shell, caminho ou vazio
        assert!(!pacote_valido(""));
        assert!(!pacote_valido("-y"));
        assert!(!pacote_valido("--force"));
        assert!(!pacote_valido("pkg;rm"));
        assert!(!pacote_valido("pkg rm"));
        assert!(!pacote_valido("/usr/bin/ruim"));
        assert!(!pacote_valido("pkg\nruim"));
        assert!(!pacote_valido(&"a".repeat(101)));
    }

    #[test]
    fn acao_invalida_nao_executa_nada() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("recusa");
        for l in [
            vec!["instalar", "pkg;rm"],
            vec!["instalar"],
            vec!["remover", "-y"],
            vec!["formatar"],
            vec!["apt-limpar", "extra"],
            vec![],
        ] {
            let codigo = atender_com(&mut falso, &reg, &l);
            assert_eq!(codigo, 2, "{l:?}");
        }
        assert!(falso.chamadas.is_empty(), "{:?}", falso.chamadas);
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
    }

    #[test]
    fn plano_de_desfazer_inverte_na_ordem_inversa() {
        let lista = vec![
            Registro {
                quando: String::new(),
                acao: "instalar".into(),
                pacotes: vec!["mangohud".into()],
                valor_anterior: None,
                texto_anterior: None,
            },
            Registro {
                quando: String::new(),
                acao: "firmware".into(),
                pacotes: vec![],
                valor_anterior: None,
                texto_anterior: None,
            },
            Registro {
                quando: String::new(),
                acao: "swappiness".into(),
                pacotes: vec![],
                valor_anterior: Some(60),
                texto_anterior: None,
            },
            Registro {
                quando: String::new(),
                acao: "remover".into(),
                pacotes: vec!["lixo".into()],
                valor_anterior: None,
                texto_anterior: None,
            },
            Registro {
                quando: String::new(),
                acao: "trim".into(),
                pacotes: vec![],
                valor_anterior: None,
                texto_anterior: None,
            },
            Registro {
                quando: String::new(),
                acao: "instalar".into(),
                pacotes: vec!["gamescope".into(), "gamemode".into()],
                valor_anterior: None,
                texto_anterior: None,
            },
        ];
        let plano = plano_desfazer(&lista);
        assert_eq!(
            plano.iter().map(|(_, e)| e.clone()).collect::<Vec<_>>(),
            vec![
                Etapa::Pacote {
                    acao: "remover".to_string(),
                    pacotes: vec!["gamescope".to_string(), "gamemode".to_string()]
                },
                Etapa::Pacote {
                    acao: "instalar".to_string(),
                    pacotes: vec!["lixo".to_string()]
                },
                Etapa::Swappiness(60),
                Etapa::Pacote {
                    acao: "remover".to_string(),
                    pacotes: vec!["mangohud".to_string()]
                },
            ]
        );
        // cada etapa do plano corresponde à entrada que a gerou, na mesma ordem
        let fontes: Vec<&str> = plano
            .iter()
            .map(|(r, _)| match r.acao.as_str() {
                "swappiness" => "swappiness",
                _ => r.pacotes[0].as_str(),
            })
            .collect();
        assert_eq!(fontes, ["gamescope", "lixo", "swappiness", "mangohud"]);
        assert_eq!(plano[2].1.descricao(), "swappiness de volta para 60");
        assert_eq!(plano[0].1.descricao(), "remover gamescope gamemode");
    }

    #[test]
    fn registro_roundtrip_e_desfazer_zera() {
        let arquivo =
            std::env::temp_dir().join(format!("dp-priv-teste-{}.json", std::process::id()));
        registrar(
            arquivo.to_str().unwrap(),
            "instalar",
            &[String::from("mangohud")],
            None,
            None,
        )
        .unwrap();
        registrar(arquivo.to_str().unwrap(), "trim", &[], None, None).unwrap();
        let lista = ler_registros(arquivo.to_str().unwrap()).unwrap();
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[0].acao, "instalar");
        assert_eq!(lista[0].pacotes, vec!["mangohud".to_string()]);

        salvar(arquivo.to_str().unwrap(), &[]).unwrap();
        assert!(ler_registros(arquivo.to_str().unwrap()).unwrap().is_empty());
        std::fs::remove_file(&arquivo).ok();
    }

    #[test]
    fn registro_falho_bloqueia_a_acao() {
        // caminho impossível (pasta é um arquivo): registrar tem que falhar, e o main não executa
        let arquivo =
            std::env::temp_dir().join(format!("dp-priv-teste-bloq-{}", std::process::id()));
        std::fs::write(&arquivo, b"conteudo").unwrap();
        let impossivel = arquivo.join("acoes.json");
        assert!(registrar(
            impossivel.to_str().unwrap(),
            "instalar",
            &[String::from("x")],
            None,
            None
        )
        .is_err());
        std::fs::remove_file(&arquivo).ok();
    }

    #[test]
    fn registro_antigo_no_formato_epoca_ainda_e_lido() {
        // o que a 0.2.1 gravou: `quando` em segundos desde 1970
        let reg = Temporario::novo("antigo");
        std::fs::write(
            &reg.0,
            r#"[{"quando":"epoca:1796904048","acao":"instalar","pacotes":["mangohud"]}]"#,
        )
        .unwrap();
        let lista = ler_registros(reg.caminho()).unwrap();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].quando, "epoca:1796904048");
        let mut falso = Falso::default();
        assert_eq!(atender_com(&mut falso, &reg, &["desfazer"]), 0);
        assert_eq!(falso.chamadas, ["apt-get remove -y -- mangohud"]);
    }

    // ---------------------------------------------------------------- -- TRIM semanal e perfil de energia

    const LE_ENABLED: &str = "systemctl is-enabled fstrim.timer → (código e saída lidos)";
    const LE_ACTIVE: &str = "systemctl is-active fstrim.timer → (código e saída lidos)";

    #[test]
    fn trim_semanal_desligado_liga_registra_e_o_desfazer_desliga() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("trim-semanal");
        falso.estado(1, "disabled\n");
        assert_eq!(atender_com(&mut falso, &reg, &["trim-semanal"]), 0);
        assert_eq!(
            falso.chamadas,
            [LE_ENABLED, "systemctl enable --now fstrim.timer"]
        );
        let lista = ler_registros(reg.caminho()).unwrap();
        assert_eq!(falso.acoes(&reg), ["trim-semanal"]);
        assert_eq!(lista[0].texto_anterior.as_deref(), Some("desligado"));
        // com argumento é recusado
        assert_eq!(atender_com(&mut falso, &reg, &["trim-semanal", "x"]), 2);
        falso.chamadas.clear();
        assert_eq!(atender_com(&mut falso, &reg, &["desfazer"]), 0);
        assert_eq!(falso.chamadas, ["systemctl disable --now fstrim.timer"]);
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
    }

    #[test]
    fn trim_semanal_ja_ligado_nada_faz_e_parado_so_inicia() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("trim-já");
        falso.estado(0, "enabled\n");
        falso.estado(0, "active\n");
        assert_eq!(atender_com(&mut falso, &reg, &["trim-semanal"]), 0);
        assert_eq!(falso.chamadas, [LE_ENABLED, LE_ACTIVE]);
        assert!(falso.acoes(&reg).is_empty(), "já ligado: nada registrado");
        // agendado mas parado (o que a tela mostra como ◐ Parcial): só inicia, sem registro
        let mut falso = Falso::default();
        falso.estado(0, "enabled\n");
        falso.estado(3, "inactive\n");
        assert_eq!(atender_com(&mut falso, &reg, &["trim-semanal"]), 0);
        assert_eq!(
            falso.chamadas,
            [LE_ENABLED, LE_ACTIVE, "systemctl start fstrim.timer"]
        );
        assert!(falso.acoes(&reg).is_empty());
    }

    #[test]
    fn trim_semanal_recusado_ou_sem_o_agendador_nao_fica_no_registro() {
        let reg = Temporario::novo("trim-falha");
        let mut falso = Falso::default();
        falso.estado(1, "disabled\n");
        falso.codigos.push_back(1);
        assert_eq!(atender_com(&mut falso, &reg, &["trim-semanal"]), 1);
        assert!(falso.acoes(&reg).is_empty(), "o que falhou sai do registro");
        // unidade que não existe (código 4) ou mascarada: recusa antes de registrar
        for codigo in [4, 5, 127] {
            let mut falso = Falso::default();
            falso.estado(codigo, "");
            assert_eq!(atender_com(&mut falso, &reg, &["trim-semanal"]), 1);
            assert_eq!(falso.chamadas, [LE_ENABLED], "código {codigo}");
        }
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
    }

    #[test]
    fn perfil_desempenho_guarda_o_anterior_e_o_desfazer_devolve() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("perfil");
        falso.consulta("balanced\n");
        assert_eq!(atender_com(&mut falso, &reg, &["perfil-desempenho"]), 0);
        assert_eq!(
            falso.chamadas,
            [
                "powerprofilesctl get → (saída lida)",
                "powerprofilesctl set performance"
            ]
        );
        let lista = ler_registros(reg.caminho()).unwrap();
        assert_eq!(lista[0].texto_anterior.as_deref(), Some("balanced"));
        // já em desempenho: nada faz
        falso.chamadas.clear();
        falso.consulta("performance\n");
        assert_eq!(atender_com(&mut falso, &reg, &["perfil-desempenho"]), 0);
        assert_eq!(falso.chamadas, ["powerprofilesctl get → (saída lida)"]);
        // trocado à mão para economia e aplicado de novo: troca, mas o primeiro anterior continua
        falso.chamadas.clear();
        falso.consulta("power-saver\n");
        assert_eq!(atender_com(&mut falso, &reg, &["perfil-desempenho"]), 0);
        assert_eq!(falso.acoes(&reg), ["perfil-desempenho"]);
        let lista = ler_registros(reg.caminho()).unwrap();
        assert_eq!(lista[0].texto_anterior.as_deref(), Some("balanced"));
        // desfazer devolve o perfil que valia antes da primeira aplicação
        falso.chamadas.clear();
        assert_eq!(atender_com(&mut falso, &reg, &["desfazer"]), 0);
        assert_eq!(falso.chamadas, ["powerprofilesctl set balanced"]);
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
        // uma etapa que falha continua no registro
        falso.consulta("power-saver\n");
        assert_eq!(atender_com(&mut falso, &reg, &["perfil-desempenho"]), 0);
        falso.codigos.push_back(1);
        assert_eq!(atender_com(&mut falso, &reg, &["desfazer"]), 1);
        assert_eq!(falso.acoes(&reg), ["perfil-desempenho"]);
    }

    #[test]
    fn perfil_desempenho_recusado_ou_desconhecido_nao_fica_no_registro() {
        let reg = Temporario::novo("perfil-falha");
        let mut falso = Falso::default();
        falso.consulta("balanced\n");
        falso.codigos.push_back(1);
        assert_eq!(atender_com(&mut falso, &reg, &["perfil-desempenho"]), 1);
        assert!(falso.acoes(&reg).is_empty(), "o que falhou sai do registro");
        // perfil que não está no formato que o helper sabe devolver: recusa antes de gravar
        let mut falso = Falso::default();
        falso.consulta("--reset\n");
        assert_eq!(atender_com(&mut falso, &reg, &["perfil-desempenho"]), 1);
        assert_eq!(falso.chamadas, ["powerprofilesctl get → (saída lida)"]);
        // o daemon não respondeu
        let mut falso = Falso::default();
        falso.consulta_falha("Failed to connect to bus");
        assert_eq!(atender_com(&mut falso, &reg, &["perfil-desempenho"]), 1);
        assert!(falso.chamadas.iter().all(|c| !c.contains("set")));
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
        assert!(
            perfil_valido("balanced") && perfil_valido("power-saver") && perfil_valido("quiet-2")
        );
        for ruim in ["", "--tudo", "Balanced", "a b", "a;b", &"a".repeat(33)] {
            assert!(!perfil_valido(ruim), "{ruim:?}");
        }
    }

    // ---------------------------------------------------------------- -- lote

    #[test]
    fn lote_roda_na_ordem_e_uma_falha_nao_para_as_outras() {
        // caminhos temporários: o swappiness lê e grava arquivos de verdade
        let sistema = Sistema::novo("lote");
        let mut falso = Falso::default();
        falso.estado(1, "disabled\n");
        assert_eq!(
            atender_em(
                &args(&["lote", "swappiness-10+trim-semanal+apt-limpar"]),
                &sistema.caminhos,
                &mut falso
            ),
            0
        );
        assert_eq!(
            falso.chamadas,
            [
                &format!(
                    "sysctl -q -p {}/99-driverprecision.conf",
                    sistema.caminhos.sysctl_pastas[0]
                ),
                LE_ENABLED,
                "systemctl enable --now fstrim.timer",
                "apt-get clean",
            ]
        );
        assert!(
            std::fs::read_to_string(sistema.caminhos.arquivo_swappiness())
                .unwrap()
                .contains("vm.swappiness = 10")
        );
        assert_eq!(
            falso.acoes(&reg_de(&sistema)),
            ["swappiness", "trim-semanal", "apt-limpar"]
        );
        // o perfil não responde: só ele falha, e o código é 1
        falso.chamadas.clear();
        falso.consulta_falha("Failed to connect to bus");
        assert_eq!(
            atender_em(
                &args(&["lote", "perfil-desempenho+trim"]),
                &sistema.caminhos,
                &mut falso
            ),
            1
        );
        assert_eq!(
            falso.chamadas,
            ["powerprofilesctl get → (saída lida)", "fstrim -av"]
        );
    }

    /// O registro de um [`Sistema`] como [`Temporario`] (só para ler as ações gravadas).
    fn reg_de(sistema: &Sistema) -> Temporario {
        Temporario(PathBuf::from(&sistema.caminhos.registro))
    }

    #[test]
    fn lote_mal_formado_nao_roda_nada() {
        let sistema = Sistema::novo("lote-ruim");
        let mut falso = Falso::default();
        for l in [
            vec!["lote"],
            vec!["lote", "trim"],
            vec!["lote", "trim", "apt-limpar"],
            vec!["lote", ""],
            vec!["lote", "trim+"],
            vec!["lote", "+trim"],
            vec!["lote", "instalar+mangohud"],
            vec!["lote", "firmware+trim"],
            vec!["lote", "desfazer+trim"],
            vec!["lote", "lote+trim"],
            vec!["lote", "dns-limpar+trim"],
            vec!["lote", "swappiness-010+trim"],
            vec!["lote", "swappiness-101+trim"],
            vec!["lote", "swappiness+trim"],
            vec!["lote", "trim-semanal-x+trim"],
        ] {
            assert_eq!(
                atender_em(&args(&l), &sistema.caminhos, &mut falso),
                2,
                "{l:?}"
            );
        }
        assert!(falso.chamadas.is_empty(), "{:?}", falso.chamadas);
        assert!(falso.acoes(&reg_de(&sistema)).is_empty());
    }

    // ---------------------------------------------------------------- -- desfazer filtrado

    #[test]
    fn desfazer_so_das_acoes_pedidas_deixa_o_resto_no_registro() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("filtrado");
        registrar(
            reg.caminho(),
            "instalar",
            &[String::from("mangohud")],
            None,
            None,
        )
        .unwrap();
        falso.estado(1, "disabled\n");
        assert_eq!(atender_com(&mut falso, &reg, &["trim-semanal"]), 0);
        assert_eq!(atender_com(&mut falso, &reg, &["trim"]), 0);
        registrar(
            reg.caminho(),
            "perfil-desempenho",
            &[],
            None,
            Some("power-saver".to_string()),
        )
        .unwrap();
        assert_eq!(
            falso.acoes(&reg),
            ["instalar", "trim-semanal", "trim", "perfil-desempenho"]
        );
        // a tela Otimização pede só os ajustes dela
        falso.chamadas.clear();
        assert_eq!(
            atender_com(
                &mut falso,
                &reg,
                &["desfazer", "trim-semanal", "perfil-desempenho"]
            ),
            0
        );
        assert_eq!(
            falso.chamadas,
            [
                "powerprofilesctl set power-saver",
                "systemctl disable --now fstrim.timer"
            ]
        );
        assert_eq!(falso.acoes(&reg), ["instalar", "trim"]);
        // de novo, o mesmo pedido: nada para desfazer, e o registro continua como está
        falso.chamadas.clear();
        assert_eq!(
            atender_com(&mut falso, &reg, &["desfazer", "trim-semanal"]),
            0
        );
        assert!(falso.chamadas.is_empty());
        assert_eq!(falso.acoes(&reg), ["instalar", "trim"]);
        // sem filtro continua desfazendo tudo (o driver instalado sai)
        assert_eq!(atender_com(&mut falso, &reg, &["desfazer"]), 0);
        assert_eq!(falso.chamadas, ["apt-get remove -y -- mangohud"]);
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
    }

    #[test]
    fn desfazer_com_etapa_que_falha_no_filtro_mantem_a_propria_e_as_outras() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("filtrado-falha");
        falso.estado(1, "disabled\n");
        assert_eq!(atender_com(&mut falso, &reg, &["trim-semanal"]), 0);
        registrar(
            reg.caminho(),
            "instalar",
            &[String::from("mangohud")],
            None,
            None,
        )
        .unwrap();
        falso.codigos.push_back(1);
        assert_eq!(
            atender_com(&mut falso, &reg, &["desfazer", "trim-semanal"]),
            1
        );
        assert_eq!(falso.acoes(&reg), ["trim-semanal", "instalar"]);
    }

    #[test]
    fn desfazer_com_acao_que_nao_tem_reverso_e_recusado() {
        let mut falso = Falso::default();
        let reg = Temporario::novo("filtro-ruim");
        for l in [
            vec!["desfazer", "firmware"],
            vec!["desfazer", "trim"],
            vec!["desfazer", "apt-limpar"],
            vec!["desfazer", "impressao-destravar"],
            vec!["desfazer", "swappiness=60"],
            vec!["desfazer", "--tudo"],
        ] {
            assert_eq!(atender_com(&mut falso, &reg, &l), 2, "{l:?}");
        }
        assert!(falso.chamadas.is_empty());
        assert!(ler_registros(reg.caminho()).unwrap().is_empty());
    }

    #[test]
    fn registro_velho_ou_adulterado_ainda_e_lido_e_nao_gera_etapa() {
        // gravado pela 0.3.0 (sem `texto_anterior`) e por versões futuras com chave a mais
        let lista: Vec<Registro> = serde_json::from_str(
            r#"[{"quando":"2026-12-11T10:00:00-03:00","acao":"instalar","pacotes":["mangohud"]},
                {"quando":"2026-12-11T10:00:00-03:00","acao":"swappiness","pacotes":[],"valor_anterior":60,"texto_anterior":null},
                {"quando":"2026-12-11T10:00:00-03:00","acao":"trim-semanal","pacotes":[],"outra_coisa":1}]"#,
        )
        .unwrap();
        assert_eq!(lista[1].texto_anterior, None);
        assert_eq!(lista[2].texto_anterior, None);
        // o instalar e o swappiness (valor anterior de 60) têm reverso; o trim-semanal sem o texto, não
        assert_eq!(plano_desfazer(&lista).len(), 2);
        // adulterado: nada vira comando
        let adulterado = vec![
            Registro {
                quando: String::new(),
                acao: "trim-semanal".to_string(),
                pacotes: Vec::new(),
                valor_anterior: None,
                texto_anterior: Some("ligado; rm -rf /".to_string()),
            },
            Registro {
                quando: String::new(),
                acao: "perfil-desempenho".to_string(),
                pacotes: Vec::new(),
                valor_anterior: None,
                texto_anterior: Some("--tudo".to_string()),
            },
            Registro {
                quando: String::new(),
                acao: "perfil-desempenho".to_string(),
                pacotes: Vec::new(),
                valor_anterior: None,
                texto_anterior: None,
            },
            Registro {
                quando: String::new(),
                acao: "swappiness".to_string(),
                pacotes: Vec::new(),
                valor_anterior: Some(200),
                texto_anterior: None,
            },
            Registro {
                quando: String::new(),
                acao: "instalar; rm".to_string(),
                pacotes: Vec::new(),
                valor_anterior: None,
                texto_anterior: None,
            },
        ];
        assert!(plano_desfazer(&adulterado).is_empty());
        for acao in ACOES_COM_REVERSO {
            assert!(tem_reverso(acao), "{acao}");
        }
        assert_eq!(
            Etapa::TrimSemanal.descricao(),
            "TRIM semanal de volta para desligado"
        );
        assert_eq!(
            Etapa::Perfil("balanced".to_string()).descricao(),
            "perfil de energia de volta para balanced"
        );
    }

    #[test]
    fn ultima_linha_descarta_as_vazias() {
        assert_eq!(ultima_linha("lpstat: erro\n\n"), "lpstat: erro");
        assert_eq!(ultima_linha("a\nb\n"), "b");
        assert_eq!(ultima_linha(""), "");
    }
}
