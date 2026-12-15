//! A tela Otimização do Linux: os ajustes que o app oferece e as leituras de informação.
//!
//! Cada ajuste ([`Ajuste`], lista fechada do `dp-core`) é lido de verdade na máquina e vira um
//! [`EstadoDoAjuste`] (● Ativo, ○ Padrão, ◐ Parcial, — Não se aplica). Toda leitura passa por
//! [`Fonte`]. Aplicar tem dois caminhos:
//!
//! - **Ajustes do sistema** (swappiness, TRIM, perfil de energia, cache do apt): a janela chama o
//!   binário privilegiado por `pkexec`, que pede a senha ([`super::comando_privilegiado`]).
//! - **Ajustes da sessão do usuário** ([`AJUSTES_USUARIO`]): são preferências do próprio usuário
//!   no GNOME (`gsettings`), que ele mesmo mudaria nas Configurações — não precisam de senha nem de
//!   privilégio. O valor que estava antes é guardado num arquivo do usuário
//!   ([`RegistroUsuario`]) **antes** de gravar, e o Desfazer o devolve.
//!
//! Nada aqui escreve no sistema por conta própria: [`Preferencias`] é a única forma de gravar, e a
//! implementação real ([`Gsettings`]) só roda `gsettings set` com esquema, chave e valor que vêm
//! da lista fechada daqui.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::checks;
use crate::{Fonte, TEMPO_MAXIMO};
use dp_core::{
    Ajuste, EstadoAjuste, EstadoDoAjuste, Nivel, Relatorio, Resultado, SWAPPINESS_RECOMENDADO,
};

/// Segundos desde 1970 agora.
pub fn agora_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// --------------------------------------------------------------------------- leituras de informação

/// Tempo total do boot, em segundos, de `systemd-analyze`
/// ("Startup finished in 2.5s (kernel) + ... = 1min 3.2s").
pub fn tempo_boot(texto: &str) -> Option<f64> {
    let parte = texto.rsplit_once('=')?.1.trim();
    let mut segundos = 0.0;
    for pedaco in parte.split_whitespace() {
        if let Some(v) = pedaco
            .strip_suffix("min")
            .and_then(|v| v.parse::<f64>().ok())
        {
            segundos += v * 60.0;
        } else if let Some(v) = pedaco.strip_suffix('s').and_then(|v| v.parse::<f64>().ok()) {
            segundos += v;
        }
    }
    (segundos > 0.0).then_some(segundos)
}

/// Quantidade de programas de inicialização: entradas .desktop do usuário e do sistema.
fn entradas_autostart(f: &dyn Fonte) -> usize {
    let mut total = f.listar("/etc/xdg/autostart").map(|l| l.len()).unwrap_or(0);
    if let Some(home) = f.home() {
        if let Some(pasta) = home.join(".config/autostart").to_str() {
            total += f.listar(pasta).map(|l| l.len()).unwrap_or(0);
        }
    }
    total
}

fn formatar_segundos(s: f64) -> String {
    if s >= 60.0 {
        format!("{:.0} min {:.0} s", s / 60.0, s % 60.0)
    } else {
        format!("{s:.1} s")
    }
}

/// As três leituras que só informam (não têm ajuste): tempo de boot, programas da sessão e cache
/// do usuário. Ficam no grupo "Informações" da tela Otimização.
pub fn informacoes(f: &dyn Fonte) -> Relatorio {
    let (nivel_boot, mut detalhe_boot, dica_boot) = match f.comando("systemd-analyze", &[]) {
        Err(_) => (Nivel::Inaplicavel, "systemd não disponível".to_string(), ""),
        Ok(s) if s.expirou || s.codigo != 0 => (
            Nivel::Inaplicavel,
            "systemd-analyze não respondeu".to_string(),
            "",
        ),
        Ok(s) => match tempo_boot(&s.saida) {
            None => (
                Nivel::Inaplicavel,
                "não deu para medir o boot (sistema sem journal?)".to_string(),
                "",
            ),
            Some(t) if t < 45.0 => (
                Nivel::Ok,
                format!("{} até o desktop", formatar_segundos(t)),
                "",
            ),
            Some(t) => (
                Nivel::Aviso,
                format!("{} até o desktop", formatar_segundos(t)),
                "Rode `systemd-analyze blame` para ver o que mais pesa na inicialização.",
            ),
        },
    };
    if nivel_boot == Nivel::Aviso {
        detalhe_boot.push_str(" — devagar");
    }
    let total = entradas_autostart(f);
    let (nivel_auto, detalhe_auto, dica_auto) = if total == 0 {
        (
            Nivel::Info,
            "nenhum programa de inicialização".to_string(),
            "",
        )
    } else if total <= 10 {
        (Nivel::Ok, format!("{total} programa(s)"), "")
    } else {
        (
            Nivel::Aviso,
            format!("{total} programas abrem junto com a sessão — isso pesa no boot"),
            "Desative os que você não usa todo dia em Configurações > Aplicativos de inicialização.",
        )
    };
    let cache = match f.home() {
        None => "pasta pessoal não encontrada".to_string(),
        Some(home) => {
            let gib = f.tamanho(&home.join(".cache").to_string_lossy()) as f64 / 1_073_741_824.0;
            format!("{gib:.1} GB em ~/.cache")
        }
    };
    Relatorio::novo(vec![
        Resultado::novo(
            "boot",
            "Tempo até o desktop",
            "Informações",
            nivel_boot,
            detalhe_boot,
            dica_boot,
        ),
        Resultado::novo(
            "autostart",
            "Programas que abrem com a sessão",
            "Informações",
            nivel_auto,
            detalhe_auto,
            dica_auto,
        ),
        Resultado::novo(
            "cache_usuario",
            "Cache do usuário",
            "Informações",
            Nivel::Info,
            cache,
            "",
        ),
    ])
}

// --------------------------------------------------------------------------- ajustes do sistema

/// Swappiness em vigor (`/proc/sys/vm/swappiness`): até 10 é ● Ativo; acima, ○ Padrão.
fn swappiness(f: &dyn Fonte) -> EstadoDoAjuste {
    let valor = f
        .ler("/proc/sys/vm/swappiness")
        .ok()
        .and_then(|t| t.trim().parse::<u8>().ok())
        .ok_or(());
    match valor {
        Ok(v) if v <= SWAPPINESS_RECOMENDADO => EstadoDoAjuste::novo(
            Ajuste::Swappiness,
            EstadoAjuste::Ativo,
            format!("swappiness = {v}"),
        ),
        Ok(v) => EstadoDoAjuste::novo(
            Ajuste::Swappiness,
            EstadoAjuste::Padrao,
            format!(
                "swappiness = {v}{}",
                if v == 60 {
                    " (o padrão do Ubuntu)"
                } else {
                    ""
                }
            ),
        ),
        Err(_) => EstadoDoAjuste::novo(
            Ajuste::Swappiness,
            EstadoAjuste::Inaplicavel,
            "valor de swappiness ilegível",
        ),
    }
}

/// A saída do `lsblk` desta página.
fn ler_lsblk(f: &dyn Fonte) -> String {
    f.comando(
        "lsblk",
        &["-D", "-l", "-n", "-o", "NAME,TYPE,SIZE,DISC-GRAN,ROTA"],
    )
    .map(|s| s.saida)
    .unwrap_or_default()
}

/// Se há um SSD (não rotativo) na saída do `lsblk`.
pub fn tem_ssd(saida_lsblk: &str) -> bool {
    checks::discos_lsblk(saida_lsblk)
        .iter()
        .any(|(_, d)| d.ssd && !d.rotativo)
}

/// Dias desde 1970 de uma data do calendário (algoritmo de Howard Hinnant; sem biblioteca).
fn dias_desde_epoca(ano: i64, mes: i64, dia: i64) -> i64 {
    let y = if mes <= 2 { ano - 1 } else { ano };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if mes > 2 { mes - 3 } else { mes + 9 };
    let doy = (153 * mp + 2) / 5 + dia - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// De uma data do systemd ("Mon 2026-12-07 08:17:07 -03"), os segundos desde 1970. `None` se não
/// está no formato (inclusive "n/a").
pub fn unix_da_data_systemd(texto: &str) -> Option<i64> {
    let partes: Vec<&str> = texto.split_whitespace().collect();
    let [_, data, hora, fuso] = partes.as_slice() else {
        return None;
    };
    let numero = |v: &str| v.parse::<i64>().ok();
    let mut d = data.split('-');
    let (ano, mes, dia) = (numero(d.next()?)?, numero(d.next()?)?, numero(d.next()?)?);
    let mut h = hora.split(':');
    let (hora, min, seg) = (numero(h.next()?)?, numero(h.next()?)?, numero(h.next()?)?);
    if !(1..=12).contains(&mes) || !(1..=31).contains(&dia) || fuso.len() < 3 {
        return None;
    }
    let (sinal, resto) = match fuso.as_bytes()[0] {
        b'+' => (-1, &fuso[1..]),
        b'-' => (1, &fuso[1..]),
        _ => return None,
    };
    let (fh, fm) = match resto.len() {
        2 => (numero(resto)?, 0),
        4 => (numero(&resto[..2])?, numero(&resto[2..])?),
        _ => return None,
    };
    Some(
        dias_desde_epoca(ano, mes, dia) * 86_400
            + hora * 3_600
            + min * 60
            + seg
            + sinal * (fh * 3_600 + fm * 60),
    )
}

/// "Mon 2026-12-07 08:17:07 -03" (data do systemd) → "2026-12-07 08:17"; fora do formato, como veio.
pub fn data_systemctl_legivel(texto: &str) -> String {
    let t: Vec<&str> = texto.split_whitespace().collect();
    match t.as_slice() {
        [_, dia, hora, ..] if dia.contains('-') && hora.contains(':') => {
            format!("{dia} {}", &hora[..hora.len() - 3])
        }
        _ => texto.to_string(),
    }
}

/// O "TRIM agora" conta como em dia quando o sistema fez um TRIM há até este número de dias.
pub const TRIM_EM_DIA_DIAS: i64 = 7;

/// Situação do "TRIM agora" a partir do `LastTriggerUSec` do `fstrim.timer` (texto do systemd,
/// "n/a" se nunca rodou) e do agora (segundos desde 1970).
pub fn trim_agora_estado(ultimo: &str, agora: i64) -> EstadoDoAjuste {
    let Some(t) = unix_da_data_systemd(ultimo) else {
        return EstadoDoAjuste::novo(
            Ajuste::TrimAgora,
            EstadoAjuste::Padrao,
            "sem registro do último TRIM",
        );
    };
    let dias = ((agora - t) / 86_400).max(0);
    let quando = match dias {
        0 => "hoje".to_string(),
        1 => "ontem".to_string(),
        n => format!("há {n} dias"),
    };
    EstadoDoAjuste::novo(
        Ajuste::TrimAgora,
        if dias <= TRIM_EM_DIA_DIAS {
            EstadoAjuste::Ativo
        } else {
            EstadoAjuste::Padrao
        },
        format!("último TRIM: {} ({quando})", data_systemctl_legivel(ultimo)),
    )
}

/// Uma propriedade da saída de `systemctl show -p NOME...`: "NOME=valor".
pub fn propriedade_systemctl(saida: &str, nome: &str) -> Option<String> {
    saida
        .lines()
        .filter_map(|l| l.strip_prefix(nome)?.strip_prefix('='))
        .next()
        .map(str::to_string)
}

fn trim_agora(f: &dyn Fonte, agora: i64) -> EstadoDoAjuste {
    if !tem_ssd(&ler_lsblk(f)) {
        return EstadoDoAjuste::novo(
            Ajuste::TrimAgora,
            EstadoAjuste::Inaplicavel,
            "nenhum SSD detectado",
        );
    }
    let show = f
        .comando(
            "systemctl",
            &[
                "show",
                "fstrim.timer",
                "-p",
                "LastTriggerUSec",
                "-p",
                "ActiveState",
            ],
        )
        .ok()
        .filter(|s| !s.expirou && s.codigo == 0)
        .map(|s| s.saida)
        .unwrap_or_default();
    let ultimo = propriedade_systemctl(&show, "LastTriggerUSec")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "n/a".to_string());
    trim_agora_estado(&ultimo, agora)
}

/// Situação do TRIM semanal a partir de `systemctl is-enabled` e `is-active fstrim.timer`.
/// `None` em um deles = não deu para saber.
pub fn trim_semanal_estado(habilitado: Option<bool>, ativo: Option<bool>) -> EstadoDoAjuste {
    match (habilitado, ativo) {
        (Some(true), Some(true)) => EstadoDoAjuste::novo(
            Ajuste::TrimSemanal,
            EstadoAjuste::Ativo,
            "TRIM semanal ativo",
        ),
        (Some(true), _) => EstadoDoAjuste::novo(
            Ajuste::TrimSemanal,
            EstadoAjuste::Parcial,
            "agendado, mas parado neste momento",
        ),
        (Some(false), _) | (_, Some(false)) => EstadoDoAjuste::novo(
            Ajuste::TrimSemanal,
            EstadoAjuste::Padrao,
            "TRIM semanal desativado",
        ),
        _ => EstadoDoAjuste::novo(
            Ajuste::TrimSemanal,
            EstadoAjuste::Inaplicavel,
            "não deu para saber se o TRIM semanal está ligado",
        ),
    }
}

fn trim_semanal(f: &dyn Fonte) -> EstadoDoAjuste {
    if !tem_ssd(&ler_lsblk(f)) {
        return EstadoDoAjuste::novo(
            Ajuste::TrimSemanal,
            EstadoAjuste::Inaplicavel,
            "nenhum SSD detectado",
        );
    }
    let saber = |args: &[&str]| {
        f.comando("systemctl", args)
            .ok()
            .filter(|s| !s.expirou)
            .map(|s| s.saida.trim().to_string())
    };
    let habilitado = saber(&["is-enabled", "fstrim.timer"])
        .map(|s| matches!(s.as_str(), "enabled" | "enabled-runtime" | "alias"));
    let ativo = saber(&["is-active", "fstrim.timer"]).map(|s| s == "active");
    trim_semanal_estado(habilitado, ativo)
}

/// Da saída de `powerprofilesctl list`: se o perfil desempenho existe nesta máquina e se o próprio
/// sistema o está reduzindo agora ("Degraded: yes (lap-detected)").
pub fn perfil_desempenho(listagem: &str) -> (bool, bool) {
    let (mut tem, mut reduzido) = (false, false);
    let mut no_desempenho = false;
    for linha in listagem.lines() {
        let t = linha.trim();
        match t
            .strip_suffix(':')
            .map(|n| n.trim_start_matches('*').trim())
        {
            Some(nome) if !nome.contains(char::is_whitespace) => {
                no_desempenho = nome == "performance";
                tem |= no_desempenho;
            }
            _ if no_desempenho => {
                if let Some(v) = t.strip_prefix("Degraded:") {
                    reduzido = v.trim().starts_with("yes");
                }
            }
            _ => {}
        }
    }
    (tem, reduzido)
}

/// Situação do perfil de energia a partir do perfil em vigor.
pub fn perfil_estado(perfil: &str, tem_desempenho: bool, reduzido: bool) -> EstadoDoAjuste {
    let nome = match perfil {
        "performance" => "desempenho",
        "power-saver" => "economia de energia",
        "balanced" => "balanceado",
        "" => "balanceado",
        outro => {
            return EstadoDoAjuste::novo(
                Ajuste::PerfilDesempenho,
                EstadoAjuste::Inaplicavel,
                format!("perfil de energia desconhecido ({outro})"),
            )
        }
    };
    let estado = if !tem_desempenho {
        EstadoAjuste::Inaplicavel
    } else if perfil == "performance" && reduzido {
        EstadoAjuste::Parcial
    } else if perfil == "performance" {
        EstadoAjuste::Ativo
    } else {
        EstadoAjuste::Padrao
    };
    let mut texto = nome.to_string();
    if perfil == "performance" && reduzido {
        texto.push_str(" (reduzido pelo sistema agora)");
    }
    EstadoDoAjuste::novo(Ajuste::PerfilDesempenho, estado, texto)
}

fn perfil(f: &dyn Fonte) -> EstadoDoAjuste {
    let Ok(s) = f.comando("powerprofilesctl", &["get"]) else {
        return EstadoDoAjuste::novo(
            Ajuste::PerfilDesempenho,
            EstadoAjuste::Inaplicavel,
            "power-profiles-daemon não instalado",
        );
    };
    if s.expirou || s.codigo != 0 {
        return EstadoDoAjuste::novo(
            Ajuste::PerfilDesempenho,
            EstadoAjuste::Inaplicavel,
            "powerprofilesctl não respondeu",
        );
    }
    let (tem, reduzido) = f
        .comando("powerprofilesctl", &["list"])
        .ok()
        .filter(|s| !s.expirou && s.codigo == 0)
        .map(|s| perfil_desempenho(&s.saida))
        .unwrap_or((true, false));
    perfil_estado(s.saida.trim(), tem, reduzido)
}

/// Situação do cache do apt: ● Ativo quando não há nada que valha limpar.
pub fn cache_apt_estado(bytes: u64) -> EstadoDoAjuste {
    let tamanho = checks::tamanho_legivel(bytes);
    if bytes >= checks::CACHE_APT_VALE_LIMPAR {
        EstadoDoAjuste::novo(
            Ajuste::LimparCachePacotes,
            EstadoAjuste::Padrao,
            format!("cache do apt: {tamanho} em pacotes já baixados"),
        )
    } else {
        EstadoDoAjuste::novo(
            Ajuste::LimparCachePacotes,
            EstadoAjuste::Ativo,
            format!("cache do apt: {tamanho} — nada que valha limpar"),
        )
    }
}

// --------------------------------------------------------------------------- ajustes da sessão do usuário

/// Um ajuste que é uma preferência do próprio usuário no GNOME (`gsettings`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AjusteUsuario {
    pub ajuste: Ajuste,
    pub esquema: &'static str,
    pub chave: &'static str,
    /// O valor que o ajuste grava, no texto do `gsettings` ("uint32 0", "'nothing'").
    pub alvo: &'static str,
    /// Outra chave do mesmo esquema que só ajuda a descrever o valor atual.
    pub tempo: Option<&'static str>,
}

/// Os ajustes da sessão: lista fechada. O que o app grava é só `esquema`, `chave` e `alvo` daqui,
/// ou o valor original que ele mesmo guardou.
pub const AJUSTES_USUARIO: &[AjusteUsuario] = &[
    AjusteUsuario {
        ajuste: Ajuste::TelaSemApagar,
        esquema: "org.gnome.desktop.session",
        chave: "idle-delay",
        alvo: "uint32 0",
        tempo: None,
    },
    AjusteUsuario {
        ajuste: Ajuste::SemSuspenderSozinho,
        esquema: "org.gnome.settings-daemon.plugins.power",
        chave: "sleep-inactive-ac-type",
        alvo: "'nothing'",
        tempo: Some("sleep-inactive-ac-timeout"),
    },
    AjusteUsuario {
        ajuste: Ajuste::MouseSemAceleracao,
        esquema: "org.gnome.desktop.peripherals.mouse",
        chave: "accel-profile",
        alvo: "'flat'",
        tempo: None,
    },
];

pub fn ajuste_usuario(ajuste: Ajuste) -> Option<&'static AjusteUsuario> {
    AJUSTES_USUARIO.iter().find(|a| a.ajuste == ajuste)
}

/// Como o app lê e grava as preferências da sessão do usuário. A implementação real é
/// [`Gsettings`]; os testes usam uma memória.
pub trait Preferencias {
    /// O valor atual, no texto do `gsettings` ("uint32 300", "'nothing'"). `Err` traz a última
    /// linha do erro do programa.
    fn ler(&mut self, esquema: &str, chave: &str) -> Result<String, String>;
    fn gravar(&mut self, esquema: &str, chave: &str, valor: &str) -> Result<(), String>;
}

/// Última linha de um texto (o programa mostra só ela quando dá erro).
fn ultima_linha(texto: &str) -> String {
    texto
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string()
}

/// As preferências reais, pelo `gsettings` do GNOME (sem shell, com timeout, sem privilégio).
pub struct Gsettings;

impl Preferencias for Gsettings {
    fn ler(&mut self, esquema: &str, chave: &str) -> Result<String, String> {
        match rodar_gsettings(&["get", esquema, chave]) {
            Ok(s) if s.codigo == 0 => Ok(s.saida.trim().to_string()),
            Ok(s) => Err(ultima_linha(&s.erro)),
            Err(e) => Err(format!("gsettings: {e}")),
        }
    }

    fn gravar(&mut self, esquema: &str, chave: &str, valor: &str) -> Result<(), String> {
        match rodar_gsettings(&["set", esquema, chave, valor]) {
            Ok(s) if s.codigo == 0 => Ok(()),
            Ok(s) => Err(ultima_linha(&s.erro)),
            Err(e) => Err(format!("gsettings: {e}")),
        }
    }
}

fn rodar_gsettings(args: &[&str]) -> std::io::Result<crate::Saida> {
    crate::rodar("gsettings", args, TEMPO_MAXIMO)
}

/// Se o programa está rodando dentro de uma sessão gráfica (com barramento de sessão). Fora dela
/// (terminal sem desktop, linha de comando pelo ssh) o `gsettings` gravaria numa memória que
/// ninguém vê — por isso os ajustes da sessão ficam "não se aplica".
pub fn sessao_grafica() -> bool {
    std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|v| !v.is_empty())
}

/// "uint32 900" → 900.
fn numero_gvariant(valor: &str) -> Option<u64> {
    let (_, n) = valor.trim().split_once(char::is_whitespace)?;
    n.trim().parse().ok()
}

/// Uma quantidade de segundos em português: "45 s", "15 min", "2 h", "1 h 30 min".
pub fn duracao(segundos: u64) -> String {
    match (segundos / 3_600, (segundos % 3_600) / 60, segundos % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, 0) => format!("{m} min"),
        (h, 0, 0) => format!("{h} h"),
        (h, m, 0) => format!("{h} h {m} min"),
        (h, m, s) => format!("{h} h {m} min {s} s"),
    }
}

/// O que o valor atual de um ajuste da sessão significa, em uma linha. `tempo` é o valor da chave
/// complementar (o tempo até suspender, por exemplo).
pub fn sessao_estado(
    def: &AjusteUsuario,
    valor: Result<&str, &str>,
    tempo: Option<&str>,
) -> EstadoDoAjuste {
    let fora = |v: &str| {
        EstadoDoAjuste::novo(
            def.ajuste,
            EstadoAjuste::Padrao,
            format!("valor fora do esperado ({v})"),
        )
    };
    let Ok(v) = valor else {
        // o texto do erro é do `gsettings`, em inglês
        let erro = valor.unwrap_err();
        let texto = if erro.contains("No such schema") || erro.contains("No such key") {
            "só vale no GNOME (o desktop do Ubuntu)".to_string()
        } else if erro.contains("No such file") {
            "gsettings não está instalado".to_string()
        } else {
            format!(
                "não consegui ler a preferência: {}",
                erro.chars().take(70).collect::<String>()
            )
        };
        return EstadoDoAjuste::novo(def.ajuste, EstadoAjuste::Inaplicavel, texto);
    };
    match def.ajuste {
        Ajuste::TelaSemApagar => match (v == def.alvo, numero_gvariant(v)) {
            (true, _) => {
                EstadoDoAjuste::novo(def.ajuste, EstadoAjuste::Ativo, "nunca apaga sozinha")
            }
            (false, Some(n)) => EstadoDoAjuste::novo(
                def.ajuste,
                EstadoAjuste::Padrao,
                format!("apaga após {} sem uso", duracao(n)),
            ),
            (false, None) => fora(v),
        },
        Ajuste::SemSuspenderSozinho => {
            let quando = tempo.and_then(numero_gvariant).map(duracao);
            match (v == def.alvo, v.trim_matches('\'')) {
                (true, _) => EstadoDoAjuste::novo(
                    def.ajuste,
                    EstadoAjuste::Ativo,
                    "não suspende sozinho na tomada",
                ),
                (false, "suspend" | "hibernate") => EstadoDoAjuste::novo(
                    def.ajuste,
                    EstadoAjuste::Padrao,
                    match quando {
                        Some(d) => format!("suspende após {d} sem uso na tomada"),
                        None => "suspende sozinho na tomada".to_string(),
                    },
                ),
                (false, "interactive") => EstadoDoAjuste::novo(
                    def.ajuste,
                    EstadoAjuste::Padrao,
                    match quando {
                        Some(d) => format!("pergunta o que fazer após {d} sem uso na tomada"),
                        None => "pergunta o que fazer quando fica sem uso na tomada".to_string(),
                    },
                ),
                (false, _) => fora(v),
            }
        }
        Ajuste::MouseSemAceleracao => match (v == def.alvo, v.trim_matches('\'')) {
            (true, _) => {
                EstadoDoAjuste::novo(def.ajuste, EstadoAjuste::Ativo, "sem aceleração (flat)")
            }
            (false, "default" | "adaptive") => {
                EstadoDoAjuste::novo(def.ajuste, EstadoAjuste::Padrao, "com aceleração (padrão)")
            }
            (false, _) => fora(v),
        },
        _ => fora(v),
    }
}

// --------------------------------------------------------------------------- registro do usuário

/// O valor que um ajuste da sessão tinha antes de o app mudá-lo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Original {
    pub antes: String,
    /// Quando o app aplicou (segundos desde 1970), só para o humano ler.
    pub quando: u64,
}

/// Os ajustes da sessão que o app aplicou e ainda não foram desfeitos. Fica num arquivo do
/// próprio usuário (`~/.config/driverprecision/ajustes.json`), gravado **antes** de cada mudança.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistroUsuario {
    /// Chave: id do ajuste.
    #[serde(default)]
    pub originais: BTreeMap<String, Original>,
}

impl RegistroUsuario {
    pub fn tem(&self, id: &str) -> bool {
        self.originais.contains_key(id)
    }

    /// Guarda o valor original. `false` se já estava guardado (o primeiro valor é o que vale).
    pub fn registrar(&mut self, id: &str, antes: &str, quando: u64) -> bool {
        if self.tem(id) {
            return false;
        }
        self.originais.insert(
            id.to_string(),
            Original {
                antes: antes.to_string(),
                quando,
            },
        );
        true
    }

    pub fn tirar(&mut self, id: &str) -> Option<Original> {
        self.originais.remove(id)
    }

    pub fn pôr_de_volta(&mut self, id: &str, original: Original) {
        self.originais.insert(id.to_string(), original);
    }

    /// Os ids guardados, na ordem dos ajustes da tela.
    pub fn aplicados(&self) -> Vec<&'static str> {
        dp_core::AJUSTES
            .iter()
            .filter(|a| self.tem(a.id()))
            .map(|a| a.id())
            .collect()
    }
}

/// Onde fica o registro: `~/.config/driverprecision/ajustes.json` (`None` sem pasta pessoal).
pub fn caminho_registro(home: Option<PathBuf>) -> Option<PathBuf> {
    home.map(|h| h.join(".config/driverprecision/ajustes.json"))
}

/// Lê o registro; arquivo que não existe é um registro vazio. Arquivo ilegível é erro: sem ele o
/// app não sabe o que devolver, e por isso não aplica ajuste da sessão nenhum.
pub fn ler_registro(caminho: &Path) -> Result<RegistroUsuario, String> {
    match std::fs::read_to_string(caminho) {
        Ok(texto) => serde_json::from_str(&texto).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(RegistroUsuario::default()),
        Err(e) => Err(e.to_string()),
    }
}

/// Grava o registro sem deixar meio-arquivo para trás: escreve ao lado e renomeia. O arquivo é do
/// usuário e só ele lê (permissão 0600).
pub fn salvar_registro(caminho: &Path, registro: &RegistroUsuario) -> Result<(), String> {
    let pasta = caminho.parent().ok_or("o registro não tem pasta")?;
    std::fs::create_dir_all(pasta)
        .map_err(|e| format!("não consegui criar {}: {e}", pasta.display()))?;
    let texto = serde_json::to_string_pretty(registro).map_err(|e| e.to_string())?;
    let temporario = PathBuf::from(format!("{}.novo", caminho.display()));
    let gravar = || -> std::io::Result<()> {
        let mut opcoes = std::fs::OpenOptions::new();
        opcoes.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opcoes.mode(0o600);
        }
        let mut f = opcoes.open(&temporario)?;
        f.write_all(texto.as_bytes())?;
        f.write_all(b"\n")?;
        f.sync_all()?;
        std::fs::rename(&temporario, caminho)
    };
    gravar().map_err(|e| {
        let _ = std::fs::remove_file(&temporario);
        format!("não consegui gravar {}: {e}", caminho.display())
    })
}

/// Se um valor lido do `gsettings` pode ser guardado no registro e devolvido ao `gsettings set`
/// depois: uma linha curta, só com os caracteres que o texto de um GVariant usa, e nunca
/// começando por `-` (seria lido como opção do programa).
pub fn valor_valido(valor: &str) -> bool {
    !valor.is_empty()
        && valor.len() <= 80
        && !valor.starts_with('-')
        && valor.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(
                    c,
                    ' ' | '.'
                        | ','
                        | ':'
                        | '-'
                        | '_'
                        | '/'
                        | '\''
                        | '"'
                        | '@'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | '<'
                        | '>'
                )
        })
}

/// O que fazer quando uma aplicação falha depois de o app já ter mexido em algo: volta o que dá.
/// `entrou_agora` diz se o registro original desta tentativa foi criado agora (se já existia de
/// uma aplicação anterior, ele continua valendo). Devolve os avisos do que não deu para voltar.
fn recolher_falha(
    ajuste: Ajuste,
    preferencias: &mut dyn Preferencias,
    registro: &mut RegistroUsuario,
    salvar: &mut dyn FnMut(&RegistroUsuario) -> Result<(), String>,
    entrou_agora: bool,
    gravou: bool,
) -> Vec<String> {
    let def = ajuste_usuario(ajuste).expect("ajuste da sessão");
    let mut avisos = Vec::new();
    if gravou {
        // a preferência ficou no valor do ajuste: devolve o que estava antes, se sabemos
        match registro.originais.get(ajuste.id()) {
            Some(original) => {
                if let Err(e) = preferencias.gravar(def.esquema, def.chave, &original.antes) {
                    avisos.push(format!(
                        "a preferência ficou em {} e não deu para devolver ({e})",
                        def.alvo
                    ));
                }
            }
            None => avisos.push(format!(
                "a preferência ficou em {} e não há valor anterior guardado para devolver",
                def.alvo
            )),
        }
    }
    if entrou_agora {
        registro.tirar(ajuste.id());
        if let Err(e) = salvar(registro) {
            avisos.push(format!(
                "o registro ficou com este ajuste ({e}); o Desfazer tenta de novo"
            ));
        }
    }
    avisos
}

/// Aplica um ajuste da sessão do usuário. Na ordem: lê o valor atual; guarda o original no
/// registro e manda salvar (**antes** de gravar qualquer coisa); grava o valor do ajuste; confere
/// relendo. Se não pegou, devolve o valor de antes e tira do registro o que entrou agora.
/// `salvar` grava o registro em disco a cada mudança dele. O `Ok` é a mensagem de sucesso.
pub fn aplicar_usuario(
    ajuste: Ajuste,
    preferencias: &mut dyn Preferencias,
    registro: &mut RegistroUsuario,
    salvar: &mut dyn FnMut(&RegistroUsuario) -> Result<(), String>,
) -> Result<String, String> {
    let def = ajuste_usuario(ajuste).ok_or("este ajuste não é da sessão do usuário")?;
    let atual = preferencias
        .ler(def.esquema, def.chave)
        .map_err(|e| format!("não consegui ler a preferência: {e}"))?;
    if atual.trim() == def.alvo {
        return Ok(format!("{} já estava aplicado", ajuste.nome()));
    }
    let id = ajuste.id();
    let entrou_agora = !registro.tem(id);
    if entrou_agora {
        if !valor_valido(atual.trim()) {
            return Err(format!(
                "o valor que está agora ({atual}) não é um que o app saiba devolver: nada foi feito"
            ));
        }
        registro.registrar(id, atual.trim(), agora_unix().max(0) as u64);
        salvar(registro)?;
    }
    let motivo = match preferencias.gravar(def.esquema, def.chave, def.alvo) {
        Err(e) => Some(format!("não consegui gravar: {e}")),
        Ok(()) => {
            let conferido = preferencias.ler(def.esquema, def.chave).unwrap_or_default();
            (conferido.trim() != def.alvo)
                .then(|| format!("gravou, mas a preferência continua em {conferido}"))
        }
    };
    match motivo {
        None => Ok(format!("{} aplicado", ajuste.nome())),
        Some(motivo) => {
            let gravou = !motivo.starts_with("não consegui gravar");
            let mut avisos =
                recolher_falha(ajuste, preferencias, registro, salvar, entrou_agora, gravou);
            let mut texto = format!("{motivo}: nada ficou mudado");
            if !avisos.is_empty() {
                texto = format!("{motivo}. {}", avisos.join("; "));
                avisos.clear();
            }
            Err(texto)
        }
    }
}

/// Desfaz um ajuste da sessão: devolve o valor original e tira do registro. Se não consegue
/// devolver, o ajuste continua no registro para o Desfazer tentar de novo. O `Ok` é a mensagem.
pub fn desfazer_usuario(
    ajuste: Ajuste,
    preferencias: &mut dyn Preferencias,
    registro: &mut RegistroUsuario,
    salvar: &mut dyn FnMut(&RegistroUsuario) -> Result<(), String>,
) -> Result<String, String> {
    let def = ajuste_usuario(ajuste).ok_or("este ajuste não é da sessão do usuário")?;
    let Some(original) = registro.tirar(ajuste.id()) else {
        return Ok(format!("{} não foi aplicado pelo app", ajuste.nome()));
    };
    let mut guardado_de_novo = |registro: &mut RegistroUsuario| match salvar(registro) {
        Ok(()) => String::new(),
        Err(e) => format!("; e não consegui anotar isso no registro ({e})"),
    };
    if let Err(e) = preferencias.gravar(def.esquema, def.chave, &original.antes) {
        registro.pôr_de_volta(ajuste.id(), original);
        let aviso = guardado_de_novo(registro);
        return Err(format!(
            "{}: não consegui devolver a preferência ({e}){aviso}",
            ajuste.nome()
        ));
    }
    let conferido = preferencias.ler(def.esquema, def.chave).unwrap_or_default();
    if conferido.trim() != original.antes {
        registro.pôr_de_volta(ajuste.id(), original);
        let aviso = guardado_de_novo(registro);
        return Err(format!(
            "{}: devolveu o valor, mas a preferência ficou em {conferido}{aviso}",
            ajuste.nome()
        ));
    }
    salvar(registro).map_err(|e| {
        format!(
            "{} voltou ao valor de antes, mas não consegui atualizar o registro ({e})",
            ajuste.nome()
        )
    })?;
    Ok(format!("{} voltou ao valor de antes", ajuste.nome()))
}

// --------------------------------------------------------------------------- a página

/// O que a tela Otimização mostra.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaginaOtimizacao {
    /// Os oito ajustes, na ordem da tela.
    pub ajustes: Vec<EstadoDoAjuste>,
    /// As leituras que só informam (boot, programas da sessão, cache do usuário).
    pub informacoes: Relatorio,
}

/// A página "Otimização" rodando sobre uma [`Fonte`].
pub struct OtimizacaoLinux<F: Fonte> {
    pub fonte: F,
}

impl<F: Fonte> OtimizacaoLinux<F> {
    pub fn nova(fonte: F) -> Self {
        OtimizacaoLinux { fonte }
    }

    /// Os oito ajustes lidos na máquina. `preferencias` é `Some` dentro de uma sessão gráfica
    /// ([`sessao_grafica`]); fora dela os ajustes da sessão ficam "não se aplica".
    pub fn itens(&self, preferencias: Option<&mut dyn Preferencias>) -> Vec<EstadoDoAjuste> {
        let f = &self.fonte;
        let agora = agora_unix();
        let mut saida = vec![
            swappiness(f),
            trim_agora(f, agora),
            trim_semanal(f),
            perfil(f),
        ];
        let mut preferencias = preferencias;
        for def in AJUSTES_USUARIO {
            let estado = match preferencias.as_deref_mut() {
                None => EstadoDoAjuste::novo(
                    def.ajuste,
                    EstadoAjuste::Inaplicavel,
                    "fora da sessão gráfica",
                ),
                Some(p) => {
                    let valor = p.ler(def.esquema, def.chave);
                    let tempo = def
                        .tempo
                        .filter(|_| valor.is_ok())
                        .and_then(|chave| p.ler(def.esquema, chave).ok());
                    sessao_estado(
                        def,
                        valor.as_deref().map_err(|e| e.as_str()),
                        tempo.as_deref(),
                    )
                }
            };
            saida.push(estado);
        }
        saida.push(cache_apt_estado(f.tamanho("/var/cache/apt/archives")));
        saida
    }

    pub fn pagina(&self, preferencias: Option<&mut dyn Preferencias>) -> PaginaOtimizacao {
        PaginaOtimizacao {
            ajustes: self.itens(preferencias),
            informacoes: informacoes(&self.fonte),
        }
    }
}

#[cfg(test)]
mod testes {
    use std::collections::HashMap;

    use super::super::apoio::FonteFalsa;
    use super::*;
    use dp_core::{recomendados, resumo_ajustes};

    const LSBLK_SSD: &str = "sda disk 0B 0B 1\nnvme0n1 disk 238.5G 512B 0\n";
    const AGORA: i64 = 1_797_001_200; // sex 2026-12-11 12:00:00 -03
    const ULTIMO_TRIM: &str = "Mon 2026-12-07 08:17:07 -03";

    fn lsblk(f: FonteFalsa) -> FonteFalsa {
        f.cmd("lsblk", LSBLK_SSD)
    }

    #[test]
    fn tempo_de_boot_em_varios_formatos() {
        assert_eq!(
            tempo_boot("Startup finished in 2.584s (kernel) + 5.341s (initrd) + 12.914s (userspace) = 20.839s"),
            Some(20.839)
        );
        assert_eq!(
            tempo_boot("Startup finished in 2.5s (kernel) + 1min 3.207s (userspace) = 1min 5.7s"),
            Some(65.7)
        );
        assert_eq!(tempo_boot("não deu"), None);
    }

    #[test]
    fn boot_rapido_e_informacao_lento_e_aviso() {
        let info = |f: FonteFalsa| {
            informacoes(&f)
                .resultados
                .into_iter()
                .find(|r| r.id == "boot")
                .unwrap()
        };
        let r = info(FonteFalsa::nova().cmd("systemd-analyze", "… = 20.5s"));
        assert_eq!(
            (r.nivel, r.detalhe.as_str()),
            (Nivel::Ok, "20.5 s até o desktop")
        );
        let r = info(FonteFalsa::nova().cmd("systemd-analyze", "… = 1min 12.3s"));
        assert_eq!(r.nivel, Nivel::Aviso);
        assert!(r.detalhe.ends_with("devagar"), "{}", r.detalhe);
        assert_eq!(info(FonteFalsa::nova()).nivel, Nivel::Inaplicavel);
    }

    #[test]
    fn autostart_conta_usuario_e_sistema() {
        let f = FonteFalsa::nova()
            .pasta(&["/etc/xdg/autostart"])
            .pasta(&["/home/teste/.config/autostart"]);
        let r = informacoes(&f)
            .resultados
            .into_iter()
            .find(|r| r.id == "autostart")
            .unwrap();
        assert_eq!((r.nivel, r.detalhe.as_str()), (Nivel::Ok, "6 programa(s)"));
        let mut muitas = FonteFalsa::nova();
        muitas.pastas.insert(
            "/etc/xdg/autostart".to_string(),
            (1..=12).map(|i| format!("a{i}.desktop")).collect(),
        );
        let r = informacoes(&muitas)
            .resultados
            .into_iter()
            .find(|r| r.id == "autostart")
            .unwrap();
        assert_eq!(r.nivel, Nivel::Aviso);
        assert_eq!(informacoes(&FonteFalsa::nova()).resultados.len(), 3);
    }

    /// Preferências em memória para os testes (chave "esquema chave" → valor).
    #[derive(Default)]
    struct Memoria {
        valores: HashMap<String, String>,
        /// Falha a gravação a partir desta chamada (None = nunca falha).
        falha_em: Option<usize>,
        gravacoes: usize,
        ignora: bool,
    }

    impl Memoria {
        fn com(itens: &[(&str, &str, &str)]) -> Self {
            Memoria {
                valores: itens
                    .iter()
                    .map(|(e, c, v)| (format!("{e} {c}"), v.to_string()))
                    .collect(),
                ..Default::default()
            }
        }
    }

    impl Preferencias for Memoria {
        fn ler(&mut self, esquema: &str, chave: &str) -> Result<String, String> {
            self.valores
                .get(&format!("{esquema} {chave}"))
                .cloned()
                .ok_or_else(|| "No such key “x” in schema “y”".to_string())
        }
        fn gravar(&mut self, esquema: &str, chave: &str, valor: &str) -> Result<(), String> {
            self.gravacoes += 1;
            if self.falha_em == Some(self.gravacoes) {
                return Err("Falha crítico".to_string());
            }
            if !self.ignora {
                self.valores
                    .insert(format!("{esquema} {chave}"), valor.to_string());
            }
            Ok(())
        }
    }

    /// `padrão`: a máquina como o Ubuntu sai de fábrica (swappiness 60, TRIM semanal ligado,
    /// último TRIM há 4 dias, perfil balanceado, tela em 5 min, suspende em 20 min, mouse default).
    fn maquina_padrao() -> FonteFalsa {
        lsblk(FonteFalsa::nova())
            .arq("/proc/sys/vm/swappiness", "60\n")
            .cmd(
                "systemctl show fstrim.timer -p LastTriggerUSec -p ActiveState",
                &format!("LastTriggerUSec={ULTIMO_TRIM}\nActiveState=active\n"),
            )
            .cmd_args("systemctl is-enabled fstrim.timer", "enabled\n", 0)
            .cmd_args("systemctl is-active fstrim.timer", "active\n", 0)
            .cmd("powerprofilesctl get", "balanced\n")
            .cmd(
                "powerprofilesctl list",
                "* balanced:\n    Degraded: no\n  performance:\n    Degraded: no\n\n",
            )
    }

    fn estados(fonte: &FonteFalsa, p: Option<&mut Memoria>) -> Vec<EstadoDoAjuste> {
        OtimizacaoLinux::nova(fonte.clone()).itens(p.map(|m| m as &mut dyn Preferencias))
    }

    fn ids(lista: &[EstadoDoAjuste]) -> Vec<&str> {
        lista.iter().map(|i| i.ajuste.id()).collect()
    }

    #[test]
    fn oito_ajustes_na_ordem_da_tela() {
        let lista = estados(&maquina_padrao(), None);
        assert_eq!(
            ids(&lista),
            [
                "swappiness",
                "trim_agora",
                "trim_semanal",
                "perfil_desempenho",
                "tela_sem_apagar",
                "sem_suspender_sozinho",
                "mouse_sem_aceleracao",
                "cache_apt",
            ]
        );
        assert_eq!(lista[0].estado, EstadoAjuste::Padrao);
        assert!(
            lista[0].atual.contains("padrão do Ubuntu"),
            "{}",
            lista[0].atual
        );
        // TRIM fixo em 2026-12-07: o estado depende de quantos dias passaram desde então, então o
        // teste calcula o esperado com o relógio de agora (em vez de carimbar "4 dias" para sempre).
        let dias = ((agora_unix() - unix_da_data_systemd(ULTIMO_TRIM).unwrap()) / 86_400).max(0);
        let quando = match dias {
            0 => "hoje".to_string(),
            1 => "ontem".to_string(),
            n => format!("há {n} dias"),
        };
        assert_eq!(
            lista[1].estado,
            if dias <= TRIM_EM_DIA_DIAS {
                EstadoAjuste::Ativo
            } else {
                EstadoAjuste::Padrao
            }
        );
        assert_eq!(
            lista[1].atual,
            format!("último TRIM: 2026-12-07 08:17 ({quando})")
        );
        assert_eq!(lista[2].estado, EstadoAjuste::Ativo);
        assert_eq!(lista[3].estado, EstadoAjuste::Padrao);
        assert_eq!(lista[3].atual, "balanceado");
        // fora da sessão gráfica os da sessão não se aplicam
        assert_eq!(lista[4].estado, EstadoAjuste::Inaplicavel);
        assert_eq!(lista[7].estado, EstadoAjuste::Ativo, "cache vazia");
        let rec = recomendados(&lista);
        // Depois de TRIM_EM_DIA_DIAS sem TRIM, o "TRIM agora" entra nos recomendados.
        assert_eq!(
            rec,
            if dias <= TRIM_EM_DIA_DIAS {
                vec!["swappiness", "perfil_desempenho"]
            } else {
                vec!["swappiness", "trim_agora", "perfil_desempenho"]
            }
        );
        let ativos = if dias <= TRIM_EM_DIA_DIAS { 3 } else { 2 };
        assert_eq!(
            resumo_ajustes(&lista),
            format!("{ativos} de 8 ajustes estão ativos.")
        );
    }

    #[test]
    fn maquina_do_usuario_que_ajustou_tudo_a_mao() {
        let f = lsblk(FonteFalsa::nova())
            .arq("/proc/sys/vm/swappiness", "10\n")
            .cmd(
                "systemctl show fstrim.timer -p LastTriggerUSec -p ActiveState",
                &format!("LastTriggerUSec={ULTIMO_TRIM}\nActiveState=active\n"),
            )
            .cmd_args("systemctl is-enabled fstrim.timer", "enabled\n", 0)
            .cmd_args("systemctl is-active fstrim.timer", "active\n", 0)
            .cmd("powerprofilesctl get", "performance\n")
            .cmd(
                "powerprofilesctl list",
                "* performance:\n    Degraded: yes (lap-detected)\n  balanced:\n    Degraded: no\n\n",
            );
        let mut p = Memoria::com(&[
            ("org.gnome.desktop.session", "idle-delay", "uint32 0"),
            (
                "org.gnome.settings-daemon.plugins.power",
                "sleep-inactive-ac-type",
                "'nothing'",
            ),
            (
                "org.gnome.desktop.peripherals.mouse",
                "accel-profile",
                "'flat'",
            ),
        ]);
        let lista = estados(&f, Some(&mut p));
        let dias = ((agora_unix() - unix_da_data_systemd(ULTIMO_TRIM).unwrap()) / 86_400).max(0);
        assert_eq!(lista[0].estado, EstadoAjuste::Ativo);
        assert_eq!(
            lista[3].estado,
            EstadoAjuste::Parcial,
            "desempenho reduzido"
        );
        assert!(lista[3].atual.contains("reduzido"));
        assert_eq!(lista[4].atual, "nunca apaga sozinha");
        assert_eq!(lista[4].estado, EstadoAjuste::Ativo);
        assert_eq!(lista[5].estado, EstadoAjuste::Ativo);
        assert_eq!(lista[6].estado, EstadoAjuste::Ativo);
        // Se o último TRIM já passou de TRIM_EM_DIA_DIAS, o "TRIM agora" também é recomendado
        // (e deixa de contar como ativo).
        let (rec, ativos) = if dias <= TRIM_EM_DIA_DIAS {
            (vec!["perfil_desempenho"], 7)
        } else {
            (vec!["trim_agora", "perfil_desempenho"], 6)
        };
        assert_eq!(recomendados(&lista), rec);
        assert_eq!(
            resumo_ajustes(&lista),
            format!("{ativos} de 8 ajustes estão ativos.")
        );
    }

    #[test]
    fn sessao_padrao_do_ubuntu_e_descreve_o_valor_atual() {
        let mut p = Memoria::com(&[
            ("org.gnome.desktop.session", "idle-delay", "uint32 300"),
            (
                "org.gnome.settings-daemon.plugins.power",
                "sleep-inactive-ac-type",
                "'suspend'",
            ),
            (
                "org.gnome.settings-daemon.plugins.power",
                "sleep-inactive-ac-timeout",
                "uint32 1200",
            ),
            (
                "org.gnome.desktop.peripherals.mouse",
                "accel-profile",
                "'default'",
            ),
        ]);
        let lista = estados(&maquina_padrao(), Some(&mut p));
        let dias = ((agora_unix() - unix_da_data_systemd(ULTIMO_TRIM).unwrap()) / 86_400).max(0);
        assert_eq!(lista[4].estado, EstadoAjuste::Padrao);
        assert_eq!(lista[4].atual, "apaga após 5 min sem uso");
        assert_eq!(lista[5].atual, "suspende após 20 min sem uso na tomada");
        assert_eq!(lista[5].estado, EstadoAjuste::Padrao);
        assert_eq!(lista[6].atual, "com aceleração (padrão)");
        assert_eq!(lista[6].estado, EstadoAjuste::Padrao);
        let mut rec = vec!["swappiness"];
        if dias > TRIM_EM_DIA_DIAS {
            rec.push("trim_agora");
        }
        rec.extend([
            "perfil_desempenho",
            "tela_sem_apagar",
            "sem_suspender_sozinho",
            "mouse_sem_aceleracao",
        ]);
        assert_eq!(recomendados(&lista), rec);
        // TRIM agora, TRIM semanal e cache do apt (o TRIM agora só conta em dia até 7 dias)
        let ativos = if dias <= TRIM_EM_DIA_DIAS { 3 } else { 2 };
        assert_eq!(
            resumo_ajustes(&lista),
            format!("{ativos} de 8 ajustes estão ativos.")
        );
    }

    #[test]
    fn sem_gnome_ou_sem_ferramenta_e_nao_se_aplica() {
        // KDE: o esquema do GNOME não existe
        let lista = estados(&maquina_padrao(), Some(&mut Memoria::default()));
        assert_eq!(lista[4].estado, EstadoAjuste::Inaplicavel);
        assert_eq!(lista[4].atual, "só vale no GNOME (o desktop do Ubuntu)");
        // sem powerprofilesctl
        let mut f = maquina_padrao();
        f.comandos.remove("powerprofilesctl get");
        let lista = estados(&f, None);
        assert_eq!(lista[3].estado, EstadoAjuste::Inaplicavel);
        assert_eq!(lista[3].atual, "power-profiles-daemon não instalado");
        // sem SSD: os dois TRIM não se aplicam
        let f = FonteFalsa::nova().cmd("lsblk", "sda disk 465.8G 0B 1\n");
        let lista = estados(&f, None);
        assert_eq!(lista[1].estado, EstadoAjuste::Inaplicavel);
        assert_eq!(lista[2].estado, EstadoAjuste::Inaplicavel);
        assert!(!lista[1].estado.marcavel());
    }

    #[test]
    fn datas_do_systemd_viram_segundos_e_situacao_do_trim() {
        assert_eq!(unix_da_data_systemd(ULTIMO_TRIM), Some(1_796_642_227));
        assert_eq!(
            unix_da_data_systemd("Thu 2028-07-13 12:17:07 -03"),
            Some(1_847_114_227)
        );
        assert_eq!(
            unix_da_data_systemd("Thu 2028-07-13 15:17:07 +0000"),
            Some(1_847_114_227)
        );
        assert_eq!(unix_da_data_systemd("n/a"), None);
        assert_eq!(unix_da_data_systemd(""), None);
        assert_eq!(unix_da_data_systemd("Mon 2026-13-07 08:17:07 -03"), None);
        assert_eq!(data_systemctl_legivel(ULTIMO_TRIM), "2026-12-07 08:17");
        assert_eq!(data_systemctl_legivel("n/a"), "n/a");
        assert_eq!(
            trim_agora_estado(ULTIMO_TRIM, AGORA).estado,
            EstadoAjuste::Ativo
        );
        assert_eq!(trim_agora_estado("n/a", AGORA).estado, EstadoAjuste::Padrao);
        let velho = "Sat 2026-11-28 08:17:07 -03";
        let e = trim_agora_estado(velho, AGORA);
        assert_eq!(e.estado, EstadoAjuste::Padrao);
        assert_eq!(e.atual, "último TRIM: 2026-11-28 08:17 (há 13 dias)");
        assert_eq!(
            trim_agora_estado("Fri 2026-12-11 09:00:00 -03", AGORA).atual,
            "último TRIM: 2026-12-11 09:00 (hoje)"
        );
        assert_eq!(
            trim_agora_estado("Thu 2026-12-10 09:00:00 -03", AGORA).atual,
            "último TRIM: 2026-12-10 09:00 (ontem)"
        );
    }

    #[test]
    fn trim_semanal_e_perfil_de_energia() {
        assert_eq!(
            trim_semanal_estado(Some(true), Some(true)).estado,
            EstadoAjuste::Ativo
        );
        assert_eq!(
            trim_semanal_estado(Some(true), Some(false)).estado,
            EstadoAjuste::Parcial
        );
        assert_eq!(
            trim_semanal_estado(Some(false), None).estado,
            EstadoAjuste::Padrao
        );
        assert_eq!(
            trim_semanal_estado(None, None).estado,
            EstadoAjuste::Inaplicavel
        );
        assert_eq!(
            perfil_desempenho("* performance:\n    Degraded: yes (lap-detected)\n"),
            (true, true)
        );
        assert_eq!(
            perfil_desempenho("  performance:\n    Degraded: no\n  balanced:\n"),
            (true, false)
        );
        assert_eq!(
            perfil_desempenho("* balanced:\n    Degraded: no\n"),
            (false, false)
        );
        let e = perfil_estado("power-saver", true, false);
        assert_eq!(
            (e.estado, e.atual.as_str()),
            (EstadoAjuste::Padrao, "economia de energia")
        );
        assert_eq!(
            perfil_estado("performance", false, false).estado,
            EstadoAjuste::Inaplicavel
        );
        assert_eq!(
            perfil_estado("performance", true, true).estado,
            EstadoAjuste::Parcial
        );
        assert_eq!(
            perfil_estado("custom", true, false).estado,
            EstadoAjuste::Inaplicavel
        );
    }

    #[test]
    fn cache_duracao_e_regiao() {
        let mut f = maquina_padrao();
        f.tamanhos
            .insert("/var/cache/apt/archives".to_string(), 132_000_000);
        assert_eq!(estados(&f, None)[7].estado, EstadoAjuste::Padrao);
        assert_eq!(
            cache_apt_estado(132_000_000).atual,
            "cache do apt: 132 MB em pacotes já baixados"
        );
        assert!(cache_apt_estado(12_000_000)
            .atual
            .contains("nada que valha limpar"));
        assert_eq!(duracao(900), "15 min");
        assert_eq!(duracao(3_600), "1 h");
        assert_eq!(duracao(9_000), "2 h 30 min");
        assert_eq!(duracao(45), "45 s");
        let r = informacoes(&maquina_padrao());
        assert_eq!(r.resultados[2].detalhe, "0.0 GB em ~/.cache");
    }

    /// Registro em disco num diretório temporário de verdade.
    fn registro_temporario() -> (PathBuf, RegistroUsuario) {
        let pasta = std::env::temp_dir().join(format!(
            "dp-otimizacao-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        (pasta.join("ajustes.json"), RegistroUsuario::default())
    }

    #[test]
    fn aplicar_sessao_guarda_o_original_antes_e_desfazer_devolve() {
        let (caminho, mut registro) = registro_temporario();
        let mut salvar = |r: &RegistroUsuario| salvar_registro(&caminho, r);
        let mut p = Memoria::com(&[("org.gnome.desktop.session", "idle-delay", "uint32 300")]);
        let msg =
            aplicar_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar).unwrap();
        assert!(msg.ends_with("aplicado"), "{msg}");
        assert_eq!(
            p.valores["org.gnome.desktop.session idle-delay"],
            "uint32 0"
        );
        // o original foi guardado em disco
        let em_disco = ler_registro(&caminho).unwrap();
        assert_eq!(em_disco.originais["tela_sem_apagar"].antes, "uint32 300");
        assert_eq!(em_disco.aplicados(), ["tela_sem_apagar"]);
        assert_eq!(registro, em_disco);
        // de novo: não troca o original
        assert!(
            aplicar_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar)
                .unwrap()
                .contains("já estava")
        );
        // o usuário mudou à mão para 1 min; aplicar de novo guarda… o primeiro original (300)
        p.valores.insert(
            "org.gnome.desktop.session idle-delay".to_string(),
            "uint32 60".to_string(),
        );
        aplicar_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar).unwrap();
        assert_eq!(
            ler_registro(&caminho).unwrap().originais["tela_sem_apagar"].antes,
            "uint32 300"
        );
        // desfazer devolve e apaga do registro
        let msg =
            desfazer_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar).unwrap();
        assert!(msg.contains("voltou ao valor de antes"), "{msg}");
        assert_eq!(
            p.valores["org.gnome.desktop.session idle-delay"],
            "uint32 300"
        );
        assert!(!ler_registro(&caminho).unwrap().tem("tela_sem_apagar"));
        assert!(
            desfazer_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar)
                .unwrap()
                .contains("não foi aplicado")
        );
        assert!(desfazer_usuario(Ajuste::Swappiness, &mut p, &mut registro, &mut salvar).is_err());
        // os três ajustes da sessão aplicam e desfazem
        for (esquema, chave, antes, alvo, ajuste) in [
            (
                "org.gnome.settings-daemon.plugins.power",
                "sleep-inactive-ac-type",
                "'suspend'",
                "'nothing'",
                Ajuste::SemSuspenderSozinho,
            ),
            (
                "org.gnome.desktop.peripherals.mouse",
                "accel-profile",
                "'default'",
                "'flat'",
                Ajuste::MouseSemAceleracao,
            ),
        ] {
            p.valores
                .insert(format!("{esquema} {chave}"), antes.to_string());
            aplicar_usuario(ajuste, &mut p, &mut registro, &mut salvar).unwrap();
            assert_eq!(p.valores[&format!("{esquema} {chave}")], alvo);
            desfazer_usuario(ajuste, &mut p, &mut registro, &mut salvar).unwrap();
            assert_eq!(p.valores[&format!("{esquema} {chave}")], antes);
        }
        assert!(ler_registro(&caminho).unwrap().originais.is_empty());
        std::fs::remove_dir_all(caminho.parent().unwrap()).unwrap();
    }

    #[test]
    fn aplicar_sessao_que_falha_nao_deixa_nada_mudado() {
        let (caminho, mut registro) = registro_temporario();
        let mut salvar = |r: &RegistroUsuario| salvar_registro(&caminho, r);
        // o gsettings falha ao gravar: nada muda, o registro fica vazio
        let mut p = Memoria {
            falha_em: Some(1),
            ..Memoria::com(&[("org.gnome.desktop.session", "idle-delay", "uint32 300")])
        };
        let erro =
            aplicar_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar).unwrap_err();
        assert!(
            erro.contains("não consegui gravar") && erro.contains("nada ficou mudado"),
            "{erro}"
        );
        assert_eq!(
            p.valores["org.gnome.desktop.session idle-delay"],
            "uint32 300"
        );
        assert!(!ler_registro(&caminho).unwrap().tem("tela_sem_apagar"));
        // grava mas a preferência não muda (o daemon recusou): não fica registrado
        let mut p = Memoria {
            ignora: true,
            ..Memoria::com(&[("org.gnome.desktop.session", "idle-delay", "uint32 300")])
        };
        let erro =
            aplicar_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar).unwrap_err();
        assert!(erro.contains("continua em uint32 300"), "{erro}");
        assert!(!ler_registro(&caminho).unwrap().tem("tela_sem_apagar"));
        // valor atual que o app não sabe devolver: recusa antes de gravar qualquer coisa
        let mut p = Memoria::com(&[("org.gnome.desktop.session", "idle-delay", "uint32 300")]);
        for estranho in ["--tudo", "@aj 'x=y'", "uint32 300\nuint32 0"] {
            p.valores.insert(
                "org.gnome.desktop.session idle-delay".to_string(),
                estranho.to_string(),
            );
            assert!(
                aplicar_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar).is_err()
            );
        }
        assert_eq!(p.gravacoes, 0, "recusou sem tentar gravar nenhuma vez");
        // valor ilegível (o gsettings falhou ao ler): não aplica
        p.valores.remove("org.gnome.desktop.session idle-delay");
        assert!(
            aplicar_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar).is_err()
        );
        // ajuste do sistema não passa por aqui
        assert!(aplicar_usuario(Ajuste::Swappiness, &mut p, &mut registro, &mut salvar).is_err());
        std::fs::remove_dir_all(caminho.parent().unwrap()).unwrap();
    }

    #[test]
    fn desfazer_sessao_que_falha_mantem_o_registro() {
        let (caminho, mut registro) = registro_temporario();
        let mut salvar = |r: &RegistroUsuario| salvar_registro(&caminho, r);
        let mut p = Memoria::com(&[("org.gnome.desktop.session", "idle-delay", "uint32 300")]);
        aplicar_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar).unwrap();
        p.falha_em = Some(p.gravacoes + 1);
        let erro = desfazer_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar)
            .unwrap_err();
        assert!(erro.contains("não consegui devolver"), "{erro}");
        assert_eq!(registro.originais["tela_sem_apagar"].antes, "uint32 300");
        assert!(ler_registro(&caminho).unwrap().tem("tela_sem_apagar"));
        p.falha_em = None;
        desfazer_usuario(Ajuste::TelaSemApagar, &mut p, &mut registro, &mut salvar).unwrap();
        assert!(registro.originais.is_empty());
        std::fs::remove_dir_all(caminho.parent().unwrap()).unwrap();
    }

    #[test]
    fn registro_e_valores_que_o_app_aceita_devolver() {
        assert_eq!(
            caminho_registro(Some(PathBuf::from("/home/a"))),
            Some(PathBuf::from(
                "/home/a/.config/driverprecision/ajustes.json"
            ))
        );
        assert_eq!(caminho_registro(None), None);
        assert!(
            valor_valido("uint32 300") && valor_valido("'suspend'") && valor_valido("uint32 0")
        );
        assert!(!valor_valido("") && !valor_valido("--reset") && !valor_valido("a\nb"));
        assert!(!valor_valido(&"x".repeat(81)));
        // arquivo ilegível é erro (o app não aplica nada da sessão sem o registro)
        let (caminho, _) = registro_temporario();
        std::fs::write(&caminho, "{ isto não é json").unwrap();
        assert!(ler_registro(&caminho).is_err());
        // arquivo antigo sem o campo: registro vazio
        std::fs::write(&caminho, "{}").unwrap();
        assert_eq!(ler_registro(&caminho).unwrap(), RegistroUsuario::default());
        // chave desconhecida no arquivo é ignorada
        std::fs::write(
            &caminho,
            "{\"originais\":{\"mouse_sem_aceleracao\":{\"antes\":\"'default'\",\"quando\":1},\"x\":{\"antes\":\"1\",\"quando\":1}}}",
        )
        .unwrap();
        assert_eq!(
            ler_registro(&caminho).unwrap().aplicados(),
            ["mouse_sem_aceleracao"]
        );
        // só o usuário lê o arquivo
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&caminho, "{}").unwrap();
            salvar_registro(&caminho, &RegistroUsuario::default()).unwrap();
            let modo = std::fs::metadata(&caminho).unwrap().permissions().mode() & 0o777;
            assert_eq!(modo, 0o600);
            assert!(!caminho.with_extension("json.novo").exists());
        }
        std::fs::remove_dir_all(caminho.parent().unwrap()).unwrap();
    }

    #[test]
    fn pagina_junta_ajustes_e_informacoes_e_o_json_tem_os_ids() {
        let pagina = OtimizacaoLinux::nova(maquina_padrao()).pagina(None);
        assert_eq!(pagina.ajustes.len(), 8);
        assert_eq!(pagina.informacoes.resultados.len(), 3);
        let json = serde_json::to_string(&pagina).unwrap();
        assert!(json.contains("\"ajuste\":\"TrimSemanal\""), "{json}");
        assert!(json.contains("\"estado\":\"Padrao\""), "{json}");
    }
}
