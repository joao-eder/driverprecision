//! As verificações, uma função por verificação. Cada parser é puro (texto entra, struct sai) e tem
//! teste com a saída real da ferramenta; a função da verificação só junta parser + regra do core.

use std::collections::HashMap;
use std::time::Duration;

use crate::Fonte;
use dp_core::{
    gb, nivel_ciclos_bateria, nivel_espaco_disco, nivel_memoria, nivel_saude_bateria, Nivel,
    Resultado,
};

// --------------------------------------------------------------------------- kernel

/// Versão de kernel "7.0.0-44-generic" → (7, 0, 0, 44): versão + ABI. O sufixo (-generic) é ignorado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct VersaoKernel(pub [u32; 4]);

impl VersaoKernel {
    pub fn parse(s: &str) -> Option<Self> {
        let base = s.strip_prefix("vmlinuz-").unwrap_or(s);
        let mut trechos = base.split('-');
        let numeros: Vec<&str> = trechos.next()?.split('.').collect();
        if numeros.len() < 2 {
            return None;
        }
        let mut v = [0u32; 4];
        for (i, p) in numeros.iter().take(3).enumerate() {
            v[i] = p.parse().ok()?;
        }
        // ABI: o número depois da versão ("-44-generic"); sufixos sem número (-rc1) valem zero
        v[3] = trechos.next().and_then(|t| t.parse().ok()).unwrap_or(0);
        Some(VersaoKernel(v))
    }
}

/// Kernel em execução, lido de /proc/version ("Linux version 7.0.0-44-generic (buildd@...)").
pub fn kernel_rodando(proc_version: &str) -> Option<VersaoKernel> {
    let mut it = proc_version.split_whitespace();
    if it.next()? != "Linux" || it.next()? != "version" {
        return None;
    }
    VersaoKernel::parse(it.next()?)
}

/// Kernel mais novo instalado, pelos vmlinuz-* de /boot.
pub fn kernel_instalado_mais_novo(entradas: &[String]) -> Option<VersaoKernel> {
    entradas.iter().filter_map(|e| VersaoKernel::parse(e)).max()
}

pub fn kernel(f: &dyn Fonte) -> Resultado {
    const ID: &str = "kernel";
    const NOME: &str = "Kernel e reinício pendente";
    const CAT: &str = "Sistema";
    let rodando = f.ler("/proc/version").ok().and_then(|v| kernel_rodando(&v));
    let Some(rodando) = rodando else {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "não consegui ler /proc/version",
            "",
        );
    };
    let instalado = f.listar("/boot").unwrap_or_default();
    let mais_novo = kernel_instalado_mais_novo(&instalado).unwrap_or(rodando);
    let formato = |v: VersaoKernel| format!("{}.{}.{}-{}", v.0[0], v.0[1], v.0[2], v.0[3]);
    if mais_novo > rodando {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Aviso,
            format!(
                "rodando {}, mas o {} já está instalado",
                formato(rodando),
                formato(mais_novo)
            ),
            "Reinicie o computador para usar o kernel novo (correções de segurança e de drivers).",
        );
    }
    // o Ubuntu também avisa quando um update exige reinício (bibliotecas centrais trocadas)
    let pro = f
        .comando("pro", &["security-status", "--format", "json"])
        .ok()
        .filter(|s| s.codigo == 0);
    let reinicio = pro
        .and_then(|s| serde_json::from_str::<ProStatus>(&s.saida).ok())
        .and_then(|p| p.summary.reboot_required);
    if reinicio.as_deref() == Some("yes") {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Aviso,
            format!(
                "kernel {}, mas uma atualização exige reinício",
                formato(rodando)
            ),
            "Reinicie o computador.",
        );
    }
    Resultado::novo(
        ID,
        NOME,
        CAT,
        Nivel::Ok,
        format!("kernel {}, o mais novo instalado", formato(rodando)),
        "",
    )
}

// --------------------------------------------------------------------------- atualizações

#[derive(Debug, serde::Deserialize)]
struct ProStatus {
    #[serde(default)]
    summary: ProSummary,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
struct ProSummary {
    reboot_required: Option<String>,
    num_standard_security_updates: Option<u64>,
    num_esm_infra_updates: Option<u64>,
    num_esm_apps_updates: Option<u64>,
    ua: Option<ProUa>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
struct ProUa {
    attached: Option<bool>,
}

pub fn atualizacoes(f: &dyn Fonte) -> Resultado {
    const ID: &str = "atualizacoes";
    const NOME: &str = "Atualizações de segurança";
    const CAT: &str = "Sistema";
    let saida = f.comando("pro", &["security-status", "--format", "json"]);
    let status = match saida {
        Ok(s) if s.codigo == 0 => serde_json::from_str::<ProStatus>(&s.saida).ok(),
        _ => None,
    };
    let Some(status) = status else {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "`pro security-status` não respondeu (só existe no Ubuntu)",
            "Em outra distribuição, use o gerenciador de pacotes para conferir atualizações pendentes.",
        );
    };
    let pendentes = status.summary.num_standard_security_updates.unwrap_or(0);
    let esm = status.summary.num_esm_infra_updates.unwrap_or(0)
        + status.summary.num_esm_apps_updates.unwrap_or(0);
    let pro_ligado = status.summary.ua.and_then(|u| u.attached).unwrap_or(false);
    let mut detalhe = match pendentes {
        0 => "nenhuma atualização de segurança pendente".to_string(),
        1 => "1 atualização de segurança pendente".to_string(),
        n => format!("{n} atualizações de segurança pendentes"),
    };
    if esm > 0 && !pro_ligado {
        detalhe.push_str(&format!(
            "; mais {esm} disponíveis só com Ubuntu Pro (gratuito para uso pessoal)"
        ));
    }
    let (nivel, dica) = if pendentes > 0 {
        (
            Nivel::Aviso,
            "Rode `sudo apt update && sudo apt upgrade` ou abra a App Store > Atualizações."
                .to_string(),
        )
    } else {
        (Nivel::Ok, String::new())
    };
    Resultado::novo(ID, NOME, CAT, nivel, detalhe, dica)
}

// --------------------------------------------------------------------------- serviços

/// Unidades em falha, de `systemctl --failed --no-legend --plain` (uma por linha: "unit.service loaded failed failed Descrição").
pub fn unidades_falhando(saida: &str) -> Vec<String> {
    saida
        .lines()
        .map(str::trim)
        .filter_map(|l| {
            let mut c = l.split_whitespace();
            let unidade = c.next()?;
            // "unidade loaded failed failed Descrição"; descarta cabeçalho e linhas vazias
            (c.next() == Some("loaded")).then(|| unidade.to_string())
        })
        .collect()
}

pub fn servicos(f: &dyn Fonte) -> Resultado {
    const ID: &str = "servicos";
    const NOME: &str = "Serviços com falha";
    const CAT: &str = "Sistema";
    let Ok(s) = f.comando(
        "systemctl",
        &["--failed", "--no-legend", "--plain", "--no-pager"],
    ) else {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "systemd não disponível",
            "",
        );
    };
    if s.codigo != 0 && s.saida.trim().is_empty() {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "sem acesso ao systemd nesta sessão",
            "",
        );
    }
    let falhas = unidades_falhando(&s.saida);
    if falhas.is_empty() {
        return Resultado::novo(ID, NOME, CAT, Nivel::Ok, "nenhum serviço com falha", "");
    }
    let mut lista: Vec<String> = falhas.iter().take(5).cloned().collect();
    if falhas.len() > 5 {
        lista.push(format!("… (+{})", falhas.len() - 5));
    }
    Resultado::novo(
        ID,
        NOME,
        CAT,
        Nivel::Atencao,
        format!(
            "{} serviço(s) com falha: {}",
            falhas.len(),
            lista.join(", ")
        ),
        "Veja o motivo com `systemctl status SERVIÇO` e `journalctl -u SERVIÇO`.",
    )
}

// --------------------------------------------------------------------------- erros do boot

pub fn erros_boot(f: &dyn Fonte) -> Resultado {
    const ID: &str = "erros_boot";
    const NOME: &str = "Erros neste boot";
    const CAT: &str = "Sistema";
    let s = match f.comando(
        "journalctl",
        &[
            "-b",
            "-p",
            "err",
            "-q",
            "--no-pager",
            "-o",
            "cat",
            "--no-hostname",
        ],
    ) {
        Ok(s) => s,
        Err(_) => {
            return Resultado::novo(
                ID,
                NOME,
                CAT,
                Nivel::Inaplicavel,
                "journalctl não disponível",
                "",
            )
        }
    };
    if s.expirou {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "o journal demorou demais para responder",
            "",
        );
    }
    if s.codigo != 0 || s.erro.contains("permission") || s.erro.contains("Permiss") {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "sem acesso ao journal do sistema",
            "Peça para adicionar seu usuário ao grupo: `sudo usermod -aG systemd-journal SEU_USUARIO` (relogue depois).",
        );
    }
    let linhas: Vec<&str> = s
        .saida
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "-- No entries --")
        .collect();
    if linhas.is_empty() {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Ok,
            "nenhum erro registrado neste boot",
            "",
        );
    }
    let mut amostra: Vec<&str> = linhas.iter().take(3).copied().collect();
    if linhas.len() > 3 {
        amostra.push("…");
    }
    Resultado::novo(
        ID,
        NOME,
        CAT,
        Nivel::Aviso,
        format!(
            "{} mensagem(ns) de erro, ex.: {}",
            linhas.len(),
            amostra.join(" | ")
        ),
        "Veja todas com `journalctl -b -p err`.",
    )
}

// --------------------------------------------------------------------------- relógio

pub fn relogio(f: &dyn Fonte) -> Resultado {
    const ID: &str = "relogio";
    const NOME: &str = "Relógio sincronizado";
    const CAT: &str = "Sistema";
    let s = match f.comando("timedatectl", &["show", "-p", "NTPSynchronized", "--value"]) {
        Ok(s) => s,
        Err(_) => {
            return Resultado::novo(
                ID,
                NOME,
                CAT,
                Nivel::Inaplicavel,
                "timedatectl não disponível",
                "",
            )
        }
    };
    match s.saida.trim() {
        "yes" => Resultado::novo(ID, NOME, CAT, Nivel::Ok, "relógio sincronizado por NTP", ""),
        "no" => Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Aviso,
            "relógio NÃO sincronizado",
            "Ative: `sudo timedatectl set-ntp true`. Relógio errado quebra HTTPS, atualizações e arquivos.",
        ),
        _ => Resultado::novo(ID, NOME, CAT, Nivel::Inaplicavel, "timedatectl não informou a sincronização", ""),
    }
}

// --------------------------------------------------------------------------- DNS

/// Servidores DNS de /etc/resolv.conf ("nameserver 1.2.3.4").
pub fn servidores_dns(resolv_conf: &str) -> Vec<String> {
    resolv_conf
        .lines()
        .filter_map(|l| l.trim().strip_prefix("nameserver ").map(str::to_string))
        .collect()
}

pub fn dns(f: &dyn Fonte) -> Resultado {
    const ID: &str = "dns";
    const NOME: &str = "Rede e DNS";
    const CAT: &str = "Rede";
    let servidores = f
        .ler("/etc/resolv.conf")
        .map(|c| servidores_dns(&c))
        .unwrap_or_default();
    let servidores_txt = if servidores.is_empty() {
        "sem resolutor configurado".to_string()
    } else {
        servidores.join(", ")
    };
    match crate::resolver_com_timeout("archive.ubuntu.com", Duration::from_secs(5)) {
        Ok(Some(_)) => Resultado::novo(ID, NOME, CAT, Nivel::Ok, format!("DNS resolvendo nomes ({servidores_txt})"), ""),
        Ok(None) => Resultado::novo(ID, NOME, CAT, Nivel::Aviso, format!("o DNS não respondeu a tempo ({servidores_txt})"), "Sem rede? Se a rede está ok, tente `resolvectl flush-caches` ou verifique o servidor DNS."),
        Err(_) => Resultado::novo(ID, NOME, CAT, Nivel::Aviso, format!("não consegui resolver nomes ({servidores_txt})"), "Confira a conexão; em VPN corporativa, o DNS pode ser o da empresa."),
    }
}

// --------------------------------------------------------------------------- espaço em disco

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PontoMontado {
    pub dispositivo: String,
    pub caminho: String,
}

/// Pontos de /proc/mounts que valem conferir: sistemas de arquivos reais, um por dispositivo (o mais
/// raiz), fora de /snap e /boot/efi.
pub fn pontos_reais(proc_mounts: &str) -> Vec<PontoMontado> {
    let tipos = ["ext2", "ext3", "ext4", "xfs", "btrfs", "zfs", "f2fs"];
    let mut vistos: HashMap<&str, String> = HashMap::new();
    for linha in proc_mounts.lines() {
        let campos: Vec<&str> = linha.split_whitespace().collect();
        if campos.len() < 3 || !tipos.contains(&campos[2]) {
            continue;
        }
        let caminho = campos[1].replace("\\040", " ");
        if caminho.starts_with("/snap/") || caminho == "/boot/efi" {
            continue;
        }
        vistos
            .entry(campos[0])
            .and_modify(|c| {
                if caminho.len() < c.len() {
                    *c = caminho.clone();
                }
            })
            .or_insert_with(|| caminho.clone());
    }
    let mut pontos: Vec<PontoMontado> = vistos
        .into_iter()
        .map(|(d, c)| PontoMontado {
            dispositivo: d.to_string(),
            caminho: c,
        })
        .collect();
    pontos.sort_by(|a, b| a.caminho.cmp(&b.caminho));
    pontos
}

pub fn espaco_disco(f: &dyn Fonte) -> Resultado {
    const ID: &str = "espaco_disco";
    const NOME: &str = "Espaço em disco";
    const CAT: &str = "Hardware";
    let pontos = f
        .ler("/proc/mounts")
        .map(|m| pontos_reais(&m))
        .unwrap_or_default();
    let mut medidos: Vec<(String, crate::Espaco)> = pontos
        .iter()
        .filter_map(|p| f.espaco(&p.caminho).ok().map(|e| (p.caminho.clone(), e)))
        .collect();
    if medidos.is_empty() {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "nenhum ponto de montagem para conferir",
            "",
        );
    }
    medidos.sort_by(|a, b| a.1.livre_pct().total_cmp(&b.1.livre_pct()));
    let (caminho, pior) = &medidos[0];
    let nivel = nivel_espaco_disco(pior.livre_pct());
    let detalhe = if medidos.len() == 1 {
        format!(
            "{} ({:.0}% livre) em {}",
            gb(pior.livre),
            pior.livre_pct(),
            caminho
        )
    } else {
        let partes: Vec<String> = medidos
            .iter()
            .map(|(c, e)| format!("{c}: {:.0}%", e.livre_pct()))
            .collect();
        format!(
            "{} de {} livre em {}; {}",
            gb(pior.livre),
            gb(pior.total),
            caminho,
            partes.join(", ")
        )
    };
    let dica = if nivel == Nivel::Ok {
        String::new()
    } else {
        "Veja o que ocupa espaço com `df -h` e `sudo du -xh --max-depth=1 / | sort -h`; a limpeza de pacotes está na aba Limpeza.".to_string()
    };
    Resultado::novo(ID, NOME, CAT, nivel, detalhe, dica)
}

// --------------------------------------------------------------------------- TRIM

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disco {
    pub ssd: bool,
    pub rotativo: bool,
}

/// Discos físicos de `lsblk -D -l -n -o NAME,TYPE,DISC-GRAN,ROTA` (uma linha por dispositivo).
pub fn discos_lsblk(saida: &str) -> Vec<(String, Disco)> {
    saida
        .lines()
        .filter_map(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            if c.len() < 5 || c[1] != "disk" {
                return None;
            }
            let ssd = c[3] != "0B" && c[3] != "0";
            let rotativo = c[4] == "1";
            Some((c[0].to_string(), Disco { ssd, rotativo }))
        })
        .collect()
}

pub fn trim(f: &dyn Fonte) -> Resultado {
    const ID: &str = "trim";
    const NOME: &str = "TRIM do SSD";
    const CAT: &str = "Hardware";
    let discos = f
        .comando(
            "lsblk",
            &["-D", "-l", "-n", "-o", "NAME,TYPE,SIZE,DISC-GRAN,ROTA"],
        )
        .map(|s| discos_lsblk(&s.saida))
        .unwrap_or_default();
    let ssds: Vec<&str> = discos
        .iter()
        .filter(|(_, d)| d.ssd && !d.rotativo)
        .map(|(n, _)| n.as_str())
        .collect();
    if ssds.is_empty() {
        let so_hdd = !discos.is_empty() && discos.iter().all(|(_, d)| d.rotativo);
        let detalhe = if so_hdd {
            "só discos mecânicos (HDD): TRIM não se aplica"
        } else {
            "nenhum SSD detectado"
        };
        return Resultado::novo(ID, NOME, CAT, Nivel::Inaplicavel, detalhe, "");
    }
    let timer = f.comando("systemctl", &["is-enabled", "fstrim.timer"]);
    let ligado = matches!(&timer, Ok(s) if s.codigo == 0 && s.saida.trim() == "enabled");
    let lista = ssds.join(", ");
    if ligado {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Ok,
            format!("SSD ({lista}) com TRIM semanal ativo (fstrim.timer)"),
            "",
        );
    }
    Resultado::novo(
        ID,
        NOME,
        CAT,
        Nivel::Aviso,
        format!("SSD ({lista}) sem o TRIM agendado (fstrim.timer desativado)"),
        "Ative: `sudo systemctl enable --now fstrim.timer`. Sem TRIM o SSD perde velocidade de gravação com o tempo.",
    )
}

// --------------------------------------------------------------------------- SMART

pub fn smart(f: &dyn Fonte) -> Resultado {
    const ID: &str = "smart";
    const NOME: &str = "Saúde do disco (SMART)";
    const CAT: &str = "Hardware";
    let instalado = f
        .comando("smartctl", &["--version"])
        .is_ok_and(|s| !s.expirou);
    if !instalado {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "smartmontools não instalado",
            "Instale para acompanhar a saúde do disco: `sudo apt install smartmontools`.",
        );
    }
    Resultado::novo(
        ID,
        NOME,
        CAT,
        Nivel::Info,
        "smartctl instalado; a leitura precisa de root e entra na etapa privilegiada (pkexec)",
        "",
    )
}

// --------------------------------------------------------------------------- memória

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Memoria {
    pub total_kb: u64,
    pub disponivel_kb: u64,
    pub swap_total_kb: u64,
    pub swap_livre_kb: u64,
}

/// Valores de /proc/meminfo, em kB.
pub fn meminfo(texto: &str) -> Memoria {
    let mut m = Memoria::default();
    for linha in texto.lines() {
        let mut c = linha.split_whitespace();
        let Some(chave) = c.next() else { continue };
        let valor = c.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        match chave.trim_end_matches(':') {
            "MemTotal" => m.total_kb = valor,
            "MemAvailable" => m.disponivel_kb = valor,
            "SwapTotal" => m.swap_total_kb = valor,
            "SwapFree" => m.swap_livre_kb = valor,
            _ => {}
        }
    }
    m
}

impl Memoria {
    pub fn disponivel_pct(&self) -> f64 {
        if self.total_kb == 0 {
            return 100.0;
        }
        self.disponivel_kb as f64 / self.total_kb as f64 * 100.0
    }

    pub fn swap_usado_kb(&self) -> u64 {
        self.swap_total_kb.saturating_sub(self.swap_livre_kb)
    }
}

pub fn memoria(f: &dyn Fonte) -> Resultado {
    const ID: &str = "memoria";
    const NOME: &str = "Memória e swap";
    const CAT: &str = "Hardware";
    let m = match f.ler("/proc/meminfo") {
        Ok(t) => meminfo(&t),
        Err(_) => {
            return Resultado::novo(
                ID,
                NOME,
                CAT,
                Nivel::Inaplicavel,
                "não consegui ler /proc/meminfo",
                "",
            )
        }
    };
    if m.total_kb == 0 {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "/proc/meminfo sem MemTotal",
            "",
        );
    }
    let nivel = nivel_memoria(m.disponivel_pct());
    let mut detalhe = format!(
        "{:.0}% de {} disponível",
        m.disponivel_pct(),
        gb(m.total_kb * 1024)
    );
    if m.swap_total_kb > 0 && m.swap_usado_kb() > 0 {
        detalhe.push_str(&format!(
            "; swap {} de {}",
            gb(m.swap_usado_kb() * 1024),
            gb(m.swap_total_kb * 1024)
        ));
    } else if m.swap_total_kb > 0 {
        detalhe.push_str(&format!("; swap de {} sem uso", gb(m.swap_total_kb * 1024)));
    } else {
        detalhe.push_str("; sem swap");
    }
    let dica = if nivel == Nivel::Ok {
        String::new()
    } else {
        "Feche programas pesados; se isso é o uso normal, o computador está com pouca memória para o seu trabalho.".to_string()
    };
    Resultado::novo(ID, NOME, CAT, nivel, detalhe, dica)
}

// --------------------------------------------------------------------------- bateria

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bateria {
    pub capacidade_pct: Option<u32>,
    pub saude_pct: Option<u64>,
    pub ciclos: Option<u32>,
    pub tecnologia: Option<String>,
}

/// Dados de /sys/class/power_supply/BAT*/ (energia em µWh ou carga em µAh; ciclos podem não existir).
pub fn bateria_campos(arquivos: &HashMap<String, String>) -> Bateria {
    let num = |n: &str| arquivos.get(n).and_then(|v| v.trim().parse::<u64>().ok());
    let saude = match (
        num("energy_full"),
        num("energy_full_design"),
        num("charge_full"),
        num("charge_full_design"),
    ) {
        (Some(cheia), Some(projeto), _, _) if projeto > 0 => Some(cheia * 100 / projeto),
        (_, _, Some(cheia), Some(projeto)) if projeto > 0 => Some(cheia * 100 / projeto),
        _ => None,
    };
    Bateria {
        capacidade_pct: num("capacity").map(|v| v as u32),
        saude_pct: saude,
        ciclos: num("cycle_count").map(|v| v as u32),
        tecnologia: arquivos.get("technology").map(|s| s.trim().to_string()),
    }
}

pub fn bateria(f: &dyn Fonte) -> Resultado {
    const ID: &str = "bateria";
    const NOME: &str = "Bateria";
    const CAT: &str = "Hardware";
    let baterias: Vec<String> = f
        .listar("/sys/class/power_supply")
        .unwrap_or_default()
        .into_iter()
        .filter(|n| n.starts_with("BAT"))
        .collect();
    let Some(nome) = baterias.first() else {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "sem bateria (desktop ou sem bateria instalada)",
            "",
        );
    };
    let base = format!("/sys/class/power_supply/{nome}");
    let mut arquivos = HashMap::new();
    for campo in [
        "capacity",
        "energy_full",
        "energy_full_design",
        "charge_full",
        "charge_full_design",
        "cycle_count",
        "technology",
    ] {
        if let Ok(v) = f.ler(&format!("{base}/{campo}")) {
            arquivos.insert(campo.to_string(), v);
        }
    }
    let b = bateria_campos(&arquivos);
    let mut partes: Vec<String> = Vec::new();
    if let Some(c) = b.capacidade_pct {
        partes.push(format!("carga {c}%"));
    }
    match b.saude_pct {
        Some(s) => partes.push(format!("saúde {s}% da capacidade de fábrica")),
        None => partes.push("saúde não informada".to_string()),
    }
    if let Some(c) = b.ciclos {
        partes.push(format!("{c} ciclos"));
    }
    if let Some(t) = &b.tecnologia {
        partes.push(t.clone());
    }
    let nivel = [
        b.saude_pct
            .map(|s| nivel_saude_bateria(s as f64))
            .unwrap_or(Nivel::Ok),
        b.ciclos.map(nivel_ciclos_bateria).unwrap_or(Nivel::Ok),
    ]
    .into_iter()
    .max()
    .unwrap_or(Nivel::Ok);
    let dica = if nivel >= Nivel::Aviso {
        "A bateria está no fim da vida útil; considere trocá-la."
    } else {
        ""
    };
    Resultado::novo(ID, NOME, CAT, nivel, partes.join(", "), dica)
}

// --------------------------------------------------------------------------- cache de pacotes

/// Revisões antigas do snap em ~/snap/<pacote>/: todo diretório que não é "current" e não é o maior número.
pub fn revisoes_antigas_snap(pastas: &[String]) -> usize {
    pastas
        .iter()
        .filter(|p| p.as_str() != "current" && p.parse::<u32>().is_ok())
        .count()
        .saturating_sub(1)
}

pub fn cache(f: &dyn Fonte) -> Resultado {
    const ID: &str = "cache";
    const NOME: &str = "Cache de pacotes";
    const CAT: &str = "Limpeza";
    let apt = f.tamanho("/var/cache/apt/archives");
    let mut snaps_antigos = 0usize;
    if let Some(home) = f.home() {
        if let Ok(pacotes) = f.listar(&home.join("snap").to_string_lossy()) {
            for p in &pacotes {
                if let Ok(revs) = f.listar(&home.join("snap").join(p).to_string_lossy()) {
                    snaps_antigos += revisoes_antigas_snap(&revs);
                }
            }
        }
    }
    let nivel = if apt >= 1_000_000_000 {
        Nivel::Aviso
    } else {
        Nivel::Info
    };
    let mut partes = vec![format!("cache do apt: {}", gb(apt))];
    if snaps_antigos > 0 {
        partes.push(format!("{snaps_antigos} revisão(ões) antiga(s) de snap"));
    } else {
        partes.push("sem revisões antigas de snap".to_string());
    }
    let dica = if apt >= 1_000_000_000 || snaps_antigos > 0 {
        "A limpeza (com pkexec) entra na próxima etapa; por enquanto, `sudo apt clean` e `sudo snap set system refresh.retain=2`.".to_string()
    } else {
        String::new()
    };
    Resultado::novo(ID, NOME, CAT, nivel, partes.join("; "), dica)
}

// --------------------------------------------------------------------------- testes: uma fonte falsa

#[cfg(test)]
pub mod testes {
    use super::*;
    use crate::Saida;
    use std::collections::HashMap as Map;
    use std::path::PathBuf;

    /// Fonte com os conteúdos que o teste definir; comandos respondem pela tabela ou "não instalado".
    pub struct FonteFalsa {
        pub arquivos: Map<String, String>,
        pub diretorios: Map<String, Vec<String>>,
        pub comandos: Map<String, Saida>,
        pub espacos: Map<String, crate::Espaco>,
        pub tamanhos: Map<String, u64>,
        pub home: Option<PathBuf>,
    }

    impl Default for FonteFalsa {
        fn default() -> Self {
            FonteFalsa {
                arquivos: Map::new(),
                diretorios: Map::new(),
                comandos: Map::new(),
                espacos: Map::new(),
                tamanhos: Map::new(),
                home: Some(PathBuf::from("/home/ana")),
            }
        }
    }

    impl FonteFalsa {
        pub fn com(arquivos: &[(&str, &str)]) -> Self {
            FonteFalsa {
                arquivos: arquivos
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                ..Default::default()
            }
        }
        pub fn cmd(mut self, programa: &str, saida: &str) -> Self {
            self.comandos.insert(programa.to_string(), Saida::ok(saida));
            self
        }
    }

    impl Fonte for FonteFalsa {
        fn ler(&self, caminho: &str) -> std::io::Result<String> {
            self.arquivos
                .get(caminho)
                .cloned()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, caminho))
        }
        fn existe(&self, caminho: &str) -> bool {
            self.arquivos.contains_key(caminho)
        }
        fn listar(&self, diretorio: &str) -> std::io::Result<Vec<String>> {
            self.diretorios
                .get(diretorio)
                .cloned()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, diretorio))
        }
        fn comando(&self, programa: &str, _args: &[&str]) -> std::io::Result<Saida> {
            self.comandos
                .get(programa)
                .cloned()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, programa))
        }
        fn espaco(&self, caminho: &str) -> std::io::Result<crate::Espaco> {
            self.espacos
                .get(caminho)
                .copied()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, caminho))
        }
        fn tamanho(&self, diretorio: &str) -> u64 {
            self.tamanhos.get(diretorio).copied().unwrap_or(0)
        }
        fn home(&self) -> Option<PathBuf> {
            self.home.clone()
        }
    }

    fn linux(f: FonteFalsa) -> super::super::SaudeLinux<FonteFalsa> {
        super::super::SaudeLinux::nova(f)
    }

    const MOUNTS: &str = "/dev/nvme0n1p2 / ext4 rw,relatime 0 0\n/dev/nvme0n1p1 /boot/efi vfat defaults 0 0\n/dev/loop0 /snap/core/9999 squashfs ro 0 0\n/dev/sda1 /home ext4 rw 0 0\n/dev/mapper/data /dados xfs rw 0 0\n";
    const MEMINFO: &str = "MemTotal:       15986544 kB\nMemFree:         1234567 kB\nMemAvailable:    9095992 kB\nSwapTotal:       4194300 kB\nSwapFree:        4000000 kB\n";

    #[test]
    fn kernel_mais_novo_instalado_pede_reinicio() {
        let f = FonteFalsa::com(&[(
            "/proc/version",
            "Linux version 6.17.0-14-generic (buildd@x) (gcc) #44",
        )])
        .cmd("pro", "{}");
        let f = FonteFalsa {
            diretorios: [(
                "/boot".to_string(),
                vec![
                    "vmlinuz-6.17.0-14-generic".into(),
                    "vmlinuz-7.0.0-44-generic".into(),
                    "initrd.img-7.0.0-44-generic".into(),
                ],
            )]
            .into_iter()
            .collect(),
            ..f
        };
        let r = linux(f).rodar("kernel");
        assert_eq!(r.nivel, Nivel::Aviso);
        assert!(
            r.detalhe.contains("rodando 6.17.0-14")
                && r.detalhe.contains("7.0.0-44 já está instalado"),
            "{}",
            r.detalhe
        );

        let f = FonteFalsa::com(&[("/proc/version", "Linux version 7.0.0-44-generic (buildd@x)")])
            .cmd("pro", r#"{"summary": {"reboot_required": "no"}}"#);
        let r = linux(f).rodar("kernel");
        assert_eq!(r.nivel, Nivel::Ok, "{}", r.detalhe);

        let f = FonteFalsa::com(&[("/proc/version", "Linux version 7.0.0-44-generic (x)")])
            .cmd("pro", r#"{"summary": {"reboot_required": "yes"}}"#);
        let r = linux(f).rodar("kernel");
        assert_eq!(r.nivel, Nivel::Aviso);
        assert!(r.detalhe.contains("exige reinício"), "{}", r.detalhe);
    }

    #[test]
    fn ordem_de_versoes() {
        assert!(VersaoKernel::parse("7.0.0-44-generic") > VersaoKernel::parse("6.17.0-14-generic"));
        assert!(VersaoKernel::parse("6.17.0-14-generic") > VersaoKernel::parse("6.17.0-9-generic"));
        assert_eq!(VersaoKernel::parse("initrd.img"), None);
        assert_eq!(
            kernel_rodando("Linux version 7.0.0-44-generic (buildd@x)"),
            Some(VersaoKernel([7, 0, 0, 44]))
        );
    }

    #[test]
    fn atualizacoes_pendentes_aviso_sem_pro() {
        let r = linux(FonteFalsa::default().cmd("pro", r#"{"summary": {"num_standard_security_updates": 3, "num_esm_apps_updates": 5, "ua": {"attached": false}}}"#)).rodar("atualizacoes");
        assert_eq!(r.nivel, Nivel::Aviso);
        assert!(
            r.detalhe.starts_with("3 atualizações") && r.detalhe.contains("Ubuntu Pro"),
            "{}",
            r.detalhe
        );
        let r = linux(FonteFalsa::default().cmd(
            "pro",
            r#"{"summary": {"num_standard_security_updates": 0, "ua": {"attached": true}}}"#,
        ))
        .rodar("atualizacoes");
        assert_eq!(r.nivel, Nivel::Ok);
        let r = linux(FonteFalsa::default()).rodar("atualizacoes"); // sem `pro`: outra distro
        assert_eq!(r.nivel, Nivel::Inaplicavel);
    }

    #[test]
    fn servicos_falhando() {
        assert_eq!(unidades_falhando("UNIT LOAD ACTIVE SUB DESCRIPTION\nfoo.service loaded failed failed Foo\nbar.timer loaded failed dead Bar\n"), ["foo.service", "bar.timer"]);
        let r = linux(FonteFalsa::default().cmd("systemctl", "")).rodar("servicos");
        assert_eq!(r.nivel, Nivel::Ok);
        let r = linux(
            FonteFalsa::default().cmd("systemctl", "ntp.service loaded failed failed Tempo\n"),
        )
        .rodar("servicos");
        assert_eq!(r.nivel, Nivel::Atencao);
        assert!(r.detalhe.contains("ntp.service"));
        let r = linux(FonteFalsa::default()).rodar("servicos");
        assert_eq!(r.nivel, Nivel::Inaplicavel);
    }

    #[test]
    fn erros_do_boot() {
        let r = linux(FonteFalsa::default().cmd("journalctl", "iwlwifi: BIOS contains WGDS\n"))
            .rodar("erros_boot");
        assert_eq!(r.nivel, Nivel::Aviso);
        let r = linux(FonteFalsa::default().cmd("journalctl", "-- No entries --\n"))
            .rodar("erros_boot");
        assert_eq!(r.nivel, Nivel::Ok);
        let f = FonteFalsa {
            comandos: [(
                "journalctl".to_string(),
                Saida {
                    codigo: 1,
                    saida: String::new(),
                    erro: "Permission denied".into(),
                    expirou: false,
                },
            )]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        let r = linux(f).rodar("erros_boot");
        assert_eq!(r.nivel, Nivel::Inaplicavel);
        assert!(r.dica.contains("systemd-journal"), "{}", r.dica);
    }

    #[test]
    fn relogio() {
        assert_eq!(
            linux(FonteFalsa::default().cmd("timedatectl", "yes\n"))
                .rodar("relogio")
                .nivel,
            Nivel::Ok
        );
        let r = linux(FonteFalsa::default().cmd("timedatectl", "no\n")).rodar("relogio");
        assert_eq!(r.nivel, Nivel::Aviso);
        assert!(r.dica.contains("set-ntp"));
        assert_eq!(
            linux(FonteFalsa::default()).rodar("relogio").nivel,
            Nivel::Inaplicavel
        );
    }

    #[test]
    fn dns_lista_servidores() {
        assert_eq!(
            servidores_dns("# gerado\nnameserver 127.0.0.53\noptions edns0\nnameserver fe80::1\n"),
            ["127.0.0.53", "fe80::1"]
        );
        let r = linux(FonteFalsa::com(&[(
            "/etc/resolv.conf",
            "nameserver 192.168.1.1\n",
        )]))
        .rodar("dns");
        // a resolução real depende da rede do computador; só conferimos que os servidores aparecem
        assert!(r.detalhe.contains("192.168.1.1"), "{}", r.detalhe);
    }

    #[test]
    fn pontos_de_montagem_reais() {
        let p = pontos_reais(MOUNTS);
        let caminhos: Vec<&str> = p.iter().map(|m| m.caminho.as_str()).collect();
        assert_eq!(caminhos, ["/", "/dados", "/home"]); // /boot/efi e /snap fora; ordenados
    }

    #[test]
    fn espaco_disco_pior_ponto_decide() {
        let f = FonteFalsa::com(&[("/proc/mounts", MOUNTS)]);
        let f = FonteFalsa {
            espacos: [
                (
                    "/".to_string(),
                    crate::Espaco {
                        total: 237_000_000_000,
                        livre: 150_000_000_000,
                    },
                ),
                (
                    "/home".to_string(),
                    crate::Espaco {
                        total: 500_000_000_000,
                        livre: 30_000_000_000,
                    },
                ),
            ]
            .into_iter()
            .collect(),
            ..f
        };
        let r = linux(f).rodar("espaco_disco");
        assert_eq!(r.nivel, Nivel::Aviso); // 6% livre
        assert!(
            r.detalhe.starts_with("30.0 GB de 500.0 GB livre em /home"),
            "{}",
            r.detalhe
        );
    }

    #[test]
    fn trim() {
        let d = discos_lsblk("loop0 loop 4K 4K 0\nsda disk 0B 0B 1\nnvme0n1 disk 238.5G 512B 0\nnvme0n1p2 part 237.4G 512B 0\n");
        assert_eq!(
            d,
            [
                (
                    "sda".to_string(),
                    Disco {
                        ssd: false,
                        rotativo: true
                    }
                ),
                (
                    "nvme0n1".to_string(),
                    Disco {
                        ssd: true,
                        rotativo: false
                    }
                )
            ]
        );
        let r = linux(FonteFalsa::default().cmd("lsblk", "sda disk 0B 0B 1\n")).rodar("trim");
        assert_eq!(r.nivel, Nivel::Inaplicavel);
        let r = linux(
            FonteFalsa::default()
                .cmd("lsblk", "nvme0n1 disk 238.5G 512B 0\n")
                .cmd("systemctl", "enabled\n"),
        )
        .rodar("trim");
        assert_eq!(r.nivel, Nivel::Ok);
        assert!(r.detalhe.contains("nvme0n1"));
        let r = linux(
            FonteFalsa::default()
                .cmd("lsblk", "nvme0n1 disk 238.5G 512B 0\n")
                .cmd("systemctl", "disabled\n"),
        )
        .rodar("trim");
        assert_eq!(r.nivel, Nivel::Aviso);
        assert!(r.dica.contains("fstrim.timer"));
    }

    #[test]
    fn smart_sem_ferramenta_nao_se_aplica() {
        let r = linux(FonteFalsa::default()).rodar("smart");
        assert_eq!(r.nivel, Nivel::Inaplicavel);
        assert!(r.dica.contains("smartmontools"));
        assert_eq!(
            linux(FonteFalsa::default().cmd("smartctl", "smartctl 7.4"))
                .rodar("smart")
                .nivel,
            Nivel::Info
        );
    }

    #[test]
    fn memoria() {
        let m = meminfo(MEMINFO);
        assert_eq!(
            (m.total_kb, m.disponivel_kb, m.swap_usado_kb()),
            (15986544, 9095992, 194300)
        );
        let r = linux(FonteFalsa::com(&[("/proc/meminfo", MEMINFO)])).rodar("memoria");
        assert_eq!(r.nivel, Nivel::Ok);
        assert_eq!(
            r.detalhe,
            "57% de 16.4 GB disponível; swap 0.2 GB de 4.3 GB"
        );
        let f = FonteFalsa::com(&[(
            "/proc/meminfo",
            "MemTotal: 1000 kB\nMemAvailable: 500 kB\nSwapTotal: 100 kB\nSwapFree: 100 kB\n",
        )]);
        assert_eq!(
            linux(f).rodar("memoria").detalhe,
            "50% de 0.0 GB disponível; swap de 0.0 GB sem uso"
        );
        let f = FonteFalsa::com(&[("/proc/meminfo", "MemTotal: 1000 kB\nMemAvailable: 50 kB\n")]);
        assert_eq!(linux(f).rodar("memoria").nivel, Nivel::Atencao);
    }

    #[test]
    fn bateria() {
        let f = FonteFalsa {
            diretorios: [(
                "/sys/class/power_supply".to_string(),
                vec!["AC".into(), "BAT0".into()],
            )]
            .into_iter()
            .collect(),
            arquivos: [
                ("/sys/class/power_supply/BAT0/capacity", "93"),
                ("/sys/class/power_supply/BAT0/energy_full", "41600000"),
                (
                    "/sys/class/power_supply/BAT0/energy_full_design",
                    "50450000",
                ),
                ("/sys/class/power_supply/BAT0/cycle_count", "275"),
                ("/sys/class/power_supply/BAT0/technology", "Li-poly"),
            ]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
            ..Default::default()
        };
        let r = linux(f).rodar("bateria");
        assert_eq!(r.nivel, Nivel::Ok);
        assert_eq!(
            r.detalhe,
            "carga 93%, saúde 82% da capacidade de fábrica, 275 ciclos, Li-poly"
        );
        assert_eq!(
            linux(FonteFalsa::default()).rodar("bateria").nivel,
            Nivel::Inaplicavel
        );
    }

    #[test]
    fn cache_de_pacotes() {
        assert_eq!(
            revisoes_antigas_snap(&["current".into(), "10".into(), "12".into()]),
            1
        );
        assert_eq!(revisoes_antigas_snap(&["current".into(), "12".into()]), 0);
        let f = FonteFalsa {
            diretorios: [
                ("/home/ana/snap".to_string(), vec!["firefox".into()]),
                (
                    "/home/ana/snap/firefox".to_string(),
                    vec![
                        "current".into(),
                        "4000".into(),
                        "4898".into(),
                        "5300".into(),
                    ],
                ),
            ]
            .into_iter()
            .collect(),
            tamanhos: [("/var/cache/apt/archives".to_string(), 1_500_000_000)]
                .into_iter()
                .collect(),
            ..Default::default()
        };
        let r = linux(f).rodar("cache");
        assert_eq!(r.nivel, Nivel::Aviso);
        assert!(
            r.detalhe.contains("1.5 GB") && r.detalhe.contains("2 revisão(ões)"),
            "{}",
            r.detalhe
        );
    }

    #[test]
    fn relatorio_tem_todas_na_ordem() {
        let rep = linux(FonteFalsa::default()).relatorio();
        let ids: Vec<&str> = rep.resultados.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            super::super::VERIFICACOES
                .iter()
                .map(|v| v.id)
                .collect::<Vec<_>>()
        );
        assert_eq!(rep.geral(), Nivel::Info); // só o cache (informação) conta numa fonte vazia: nada quebra
    }
}
