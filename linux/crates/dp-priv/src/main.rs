//! O único pedaço do DriverPrecision que roda com privilégio.
//!
//! A GUI e a CLI (sem privilégio) chamam este binário por `pkexec`, que pede a senha. Ele aceita
//! uma lista pequena e fechada de ações — nada de comando arbitrário:
//!
//! - `instalar PACOTE...` / `remover PACOTE...` — apt-get (`install`/`remove`) com nomes validados (sem shell)
//! - `firmware` — fwupdmgr update
//! - `trim` — fstrim -av
//! - `desfazer` — desfaz, em ordem inversa, tudo que este binário registrou e ainda não foi desfeito
//!
//! Toda ação fica registrada em `/var/lib/driverprecision/acoes.json` **antes** de executar, então
//! o `desfazer` sabe exatamente o que reverter (instalar vira remover, e vice-versa) mesmo se o
//! programa morrer no meio. **Sem registro, nada é executado.** Firmware e TRIM não têm como
//! desfazer e são registrados como tal. Depois do desfazer sai do registro o que foi desfeito; a
//! etapa que falha fica nele, para a próxima tentativa repetir só ela. A ação que o próprio
//! programa recusou (o apt devolveu erro: pacote inexistente, sem rede…) também sai do registro:
//! como nada foi feito, não há o que desfazer. Só fica registrado o que foi feito — ou o que estava
//! sendo feito quando o processo morreu.
//!
//! A janela mostra ao usuário, quando a ação falha, apenas a **última linha de stderr**: por isso
//! cada erro termina numa linha curta e completa.
//!
//! No pacote `.deb` este binário vive em `/usr/bin/driverprecision-priv`, e a política de polkit
//! (`com.driverprecision.policy`) dá a mensagem em português na hora da senha.

use std::io::Write;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Onde fica o registro das ações (para o `desfazer`).
const REGISTRO: &str = "/var/lib/driverprecision/acoes.json";

/// Roda um programa do sistema. O programa real é [`executar`]; os testes passam um executor
/// falso, que só anota as chamadas, para exercitar o caminho feliz sem tocar no sistema.
type Executor<'a> = &'a mut dyn FnMut(&str, &[&str], &[String]) -> i32;

/// Uma ação registrada (ou desfazível).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Registro {
    /// Data e hora locais, ISO 8601 (ex.: `2026-12-10T10:26:26-03:00`), só para o humano ler.
    /// Registros gravados até a 0.2.1 trazem `epoca:<segundos desde 1970>`.
    quando: String,
    /// "instalar", "remover", "firmware" ou "trim".
    acao: String,
    #[serde(default)]
    pacotes: Vec<String>,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ExitCode::from(atender(&args, REGISTRO, &mut executar).clamp(0, 255) as u8)
}

/// Atende uma chamada e devolve o código de saída. O registro e o executor são parâmetros para
/// os testes usarem arquivo temporário e executor falso; o programa real usa [`REGISTRO`] e
/// [`executar`].
fn atender(args: &[String], registro: &str, rodar: Executor) -> i32 {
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
            let entrada = match registrar(registro, acao, &pacotes) {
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
                registro,
                &entrada,
                rodar,
                "apt-get",
                &[verbo, "-y", "--"],
                &pacotes,
            )
        }
        "firmware" => {
            let entrada = match registrar(registro, "firmware", &[]) {
                Ok(e) => e,
                Err(e) => return sem_registro(e),
            };
            executar_e_anotar(registro, &entrada, rodar, "fwupdmgr", &["update"], &[])
        }
        "trim" => {
            let entrada = match registrar(registro, "trim", &[]) {
                Ok(e) => e,
                Err(e) => return sem_registro(e),
            };
            executar_e_anotar(registro, &entrada, rodar, "fstrim", &["-av"], &[])
        }
        "desfazer" => desfazer(registro, rodar),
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

fn uso() {
    eprintln!(
        "uso: driverprecision-priv instalar PACOTE... | remover PACOTE... | firmware | trim | desfazer\n\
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

/// Registra a ação ANTES de executar (transacional para o desfazer) e devolve a entrada gravada.
fn registrar(arquivo: &str, acao: &str, pacotes: &[String]) -> Result<Registro, String> {
    let mut lista = ler_registros(arquivo)?;
    let entrada = Registro {
        quando: agora_iso(),
        acao: acao.to_string(),
        pacotes: pacotes.to_vec(),
    };
    lista.push(entrada.clone());
    salvar(arquivo, &lista)?;
    Ok(entrada)
}

/// Roda a ação e, se o programa devolver erro, tira do registro a entrada dela: o apt (ou o
/// fwupdmgr, ou o fstrim) já avisou o motivo, e não há o que desfazer. Se o processo morrer no
/// meio, ninguém tira a entrada — e o desfazer continua tendo o que reverter.
fn executar_e_anotar(
    registro: &str,
    entrada: &Registro,
    rodar: Executor,
    programa: &str,
    args: &[&str],
    pacotes: &[String],
) -> i32 {
    let codigo = rodar(programa, args, pacotes);
    if codigo != 0 {
        if let Err(e) = cancelar_registro(registro, entrada) {
            eprintln!(
                "a ação falhou e não consegui tirá-la do registro ({e}): o desfazer vai tentar revertê-la"
            );
        }
    }
    codigo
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

/// O plano de desfazer: cada instalar vira remover e vice-versa, em ordem inversa. Na mesma
/// ordem, [`fontes_do_plano`] dá a entrada que originou cada etapa.
fn plano_desfazer(lista: &[Registro]) -> Vec<(String, Vec<String>)> {
    lista
        .iter()
        .rev()
        .filter_map(|r| match r.acao.as_str() {
            "instalar" => Some(("remover".to_string(), r.pacotes.clone())),
            "remover" => Some(("instalar".to_string(), r.pacotes.clone())),
            _ => None, // firmware, trim e desfazer não têm reverso
        })
        .collect()
}

/// As entradas que geraram as etapas de [`plano_desfazer`] (as de pacote), na mesma ordem.
fn fontes_do_plano(lista: &[Registro]) -> Vec<&Registro> {
    lista
        .iter()
        .rev()
        .filter(|r| matches!(r.acao.as_str(), "instalar" | "remover"))
        .collect()
}

/// Desfaz, em ordem inversa, tudo que está no registro. O que foi desfeito sai do registro
/// (inclusive firmware e TRIM, que não têm reverso); a etapa que falha continua nele, para um
/// `desfazer` seguinte repetir só ela.
fn desfazer(registro: &str, rodar: Executor) -> i32 {
    let lista = match ler_registros(registro) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("não consegui ler o registro ({e})");
            return 1;
        }
    };
    let plano = plano_desfazer(&lista);
    if plano.is_empty() {
        println!("nada para desfazer");
        return 0;
    }
    let mut pendentes: Vec<Registro> = Vec::new();
    let mut falhas = 0usize;
    for (entrada, (acao, pacotes)) in fontes_do_plano(&lista).into_iter().zip(&plano) {
        println!("desfazendo: {acao} {}", pacotes.join(" "));
        // a direção fica em português no registro e na mensagem; o apt só conhece `install`/`remove`
        let verbo = if acao == "instalar" {
            "install"
        } else {
            "remove"
        };
        if rodar("apt-get", &[verbo, "-y", "--"], pacotes) == 0 {
            continue;
        }
        falhas += 1;
        pendentes.push(entrada.clone());
    }
    pendentes.reverse(); // a ordem original do registro
    if let Err(e) = salvar(registro, &pendentes) {
        eprintln!("não consegui atualizar o registro ({e}): um novo desfazer vai repetir o que já foi desfeito");
        return 1;
    }
    if falhas == 0 {
        println!("desfeito");
        0
    } else {
        eprintln!(
            "desfazer incompleto: {falhas} etapa(s) falharam e continuam no registro; \
             tentar de novo repete só elas"
        );
        1
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::VecDeque;
    use std::path::PathBuf;

    // ---------------------------------------------------------------- -- apoio: executor falso e registro temporário

    /// Executor falso: anota cada chamada (programa e argumentos) e devolve os códigos
    /// programados, um por chamada — 0 quando a lista acabou.
    #[derive(Default)]
    struct Falso {
        chamadas: Vec<String>,
        codigos: VecDeque<i32>,
    }

    impl Falso {
        fn rodar(&mut self, programa: &str, args: &[&str], pacotes: &[String]) -> i32 {
            let mut tudo: Vec<String> = vec![programa.to_string()];
            tudo.extend(args.iter().map(|s| s.to_string()));
            tudo.extend(pacotes.iter().cloned());
            self.chamadas.push(tudo.join(" "));
            self.codigos.pop_front().unwrap_or(0)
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

    fn args(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    fn atender_com(falso: &mut Falso, reg: &Temporario, l: &[&str]) -> i32 {
        atender(&args(l), reg.caminho(), &mut |p, a, k| falso.rodar(p, a, k))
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
    fn sem_registro_nenhuma_acao_executa() {
        // caminho impossível: onde o programa criaria a pasta do registro existe um arquivo comum
        let bloq = Temporario::novo("bloq");
        std::fs::write(&bloq.0, b"arquivo").unwrap();
        let impossivel = bloq.0.join("acoes.json");
        let mut falso = Falso::default();
        for l in [
            vec!["instalar", "mangohud"],
            vec!["remover", "mangohud"],
            vec!["firmware"],
            vec!["trim"],
        ] {
            let codigo = atender(&args(&l), impossivel.to_str().unwrap(), &mut |p, a, k| {
                falso.rodar(p, a, k)
            });
            assert_eq!(codigo, 1, "{l:?}");
        }
        assert!(
            falso.chamadas.is_empty(),
            "nada é executado sem registro: {:?}",
            falso.chamadas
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
            },
            Registro {
                quando: String::new(),
                acao: "firmware".into(),
                pacotes: vec![],
            },
            Registro {
                quando: String::new(),
                acao: "remover".into(),
                pacotes: vec!["lixo".into()],
            },
            Registro {
                quando: String::new(),
                acao: "trim".into(),
                pacotes: vec![],
            },
            Registro {
                quando: String::new(),
                acao: "instalar".into(),
                pacotes: vec!["gamescope".into(), "gamemode".into()],
            },
        ];
        let plano = plano_desfazer(&lista);
        assert_eq!(
            plano,
            vec![
                (
                    "remover".to_string(),
                    vec!["gamescope".to_string(), "gamemode".to_string()]
                ),
                ("instalar".to_string(), vec!["lixo".to_string()]),
                ("remover".to_string(), vec!["mangohud".to_string()]),
            ]
        );
        // cada etapa do plano corresponde à entrada que a gerou, na mesma ordem
        let fontes: Vec<&str> = fontes_do_plano(&lista)
            .iter()
            .map(|r| r.pacotes[0].as_str())
            .collect();
        assert_eq!(fontes, ["gamescope", "lixo", "mangohud"]);
    }

    #[test]
    fn registro_roundtrip_e_desfazer_zera() {
        let arquivo =
            std::env::temp_dir().join(format!("dp-priv-teste-{}.json", std::process::id()));
        registrar(
            arquivo.to_str().unwrap(),
            "instalar",
            &[String::from("mangohud")],
        )
        .unwrap();
        registrar(arquivo.to_str().unwrap(), "trim", &[]).unwrap();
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
            &[String::from("x")]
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
}
