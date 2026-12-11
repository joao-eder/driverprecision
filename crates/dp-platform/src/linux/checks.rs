//! As verificações, uma função por verificação. Cada parser é puro (texto entra, struct sai) e tem
//! teste com a saída real da ferramenta; a função da verificação só junta parser + regra do core.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::{Fonte, Saida};
use dp_core::{
    gb, nivel_ciclos_bateria, nivel_espaco_disco, nivel_memoria, nivel_saude_bateria, Acao, Nivel,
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
    // o reparo só é oferecido quando o cache DNS é do systemd-resolved (o que o reparo limpa)
    let com_reparo = systemctl_ativo(f, "systemd-resolved");
    let dica = if com_reparo {
        "Tente o reparo \"Limpar cache DNS\" (pede a sua senha). Sem rede? Confira a conexão; em VPN corporativa, o DNS pode ser o da empresa."
    } else {
        "Confira a conexão; em VPN corporativa, o DNS pode ser o da empresa."
    };
    let r = match crate::resolver_com_timeout("archive.ubuntu.com", Duration::from_secs(5)) {
        Ok(Some(_)) => Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Ok,
            format!("DNS resolvendo nomes ({servidores_txt})"),
            "",
        ),
        Ok(None) => Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Aviso,
            format!("o DNS não respondeu a tempo ({servidores_txt})"),
            dica,
        ),
        Err(_) => Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Aviso,
            format!("não consegui resolver nomes ({servidores_txt})"),
            dica,
        ),
    };
    if r.nivel != Nivel::Ok && com_reparo {
        r.com_acao(Acao::LimparDns)
    } else {
        r
    }
}

/// Se uma unidade do systemd está ativa (`systemctl is-active UNIDADE`). `None`: o `systemctl`
/// não respondeu (ausente ou sem tempo), quando não se afirma nada sobre a unidade.
fn systemctl_estado(f: &dyn Fonte, unidade: &str) -> Option<bool> {
    match f.comando("systemctl", &["is-active", unidade]) {
        Ok(s) if !s.expirou => Some(s.codigo == 0 && s.saida.trim() == "active"),
        _ => None,
    }
}

/// [`systemctl_estado`] como "está ativa"; sem resposta, `false`.
fn systemctl_ativo(f: &dyn Fonte, unidade: &str) -> bool {
    systemctl_estado(f, unidade) == Some(true)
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

/// Lê a saúde dos discos pelo udisks2 (serviço do sistema que já sabe falar SMART e NVMe), sem
/// root e sem senha. Cada linha é um disco que informa saúde.
pub fn smart(f: &dyn Fonte) -> Resultado {
    const ID: &str = "smart";
    const NOME: &str = "Saúde do disco (SMART)";
    const CAT: &str = "Hardware";
    let Some(mut discos) = smart_ler(f) else {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "udisks2 não respondeu: não dá para ler a saúde do disco",
            "O DriverPrecision lê o SMART pelo udisks2. Confira se ele está ativo: `systemctl status udisks2`.",
        );
    };
    if discos.is_empty() {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "nenhum disco informa saúde (pendrives e caixas USB normalmente não informam)",
            "",
        );
    }
    // Medição velha? Pede dados novos ao udisks2 (é leitura: ele consulta o disco de novo) e
    // relê. Se não der, mostra a medição que existe, dizendo a idade dela.
    let agora = agora_unix();
    for chamada in chamadas_de_atualizacao(&discos, agora) {
        let args: Vec<&str> = chamada.iter().map(String::as_str).collect();
        let _ = f.comando("busctl", &args);
    }
    if let Some(novos) = smart_ler(f) {
        if !novos.is_empty() {
            discos = novos;
        }
    }
    smart_resultado(&discos, agora)
}

const UDISKS: &str = "org.freedesktop.UDisks2";
const UDISKS_OBJETOS: &str = "/org/freedesktop/UDisks2";
const UDISKS_DRIVES: &str = "/org/freedesktop/UDisks2/drives/";
const IFACE_ATA: &str = "org.freedesktop.UDisks2.Drive.Ata";
const IFACE_NVME: &str = "org.freedesktop.UDisks2.NVMe.Controller";
/// Idade (em segundos) a partir da qual a medição do udisks2 é considerada velha.
const SMART_FRESCO: u64 = 15 * 60;
/// Temperatura do disco, em °C, a partir da qual o item vira aviso.
const SMART_QUENTE: f64 = 70.0;

/// A saúde de um disco, como o udisks2 informa.
#[derive(Debug, Clone, PartialEq)]
pub struct SmartDisco {
    /// Caminho do objeto do udisks2 no D-Bus (para pedir a atualização).
    pub caminho: String,
    pub modelo: String,
    /// Interface NVMe (senão é SATA/ATA).
    pub nvme: bool,
    /// SATA: o próprio disco declarou que está falhando.
    pub falhando: bool,
    /// NVMe: avisos críticos do disco (ex.: `spare`, `degraded`, `temperature`).
    pub criticos: Vec<String>,
    pub temperatura_c: Option<f64>,
    pub horas: Option<u64>,
    /// Quando o udisks2 mediu pela última vez (segundos desde 1970).
    pub atualizado_em: Option<u64>,
}

/// Os argumentos de cada chamada ao `busctl`: a lista do udisks2 e, por disco velho, o pedido de
/// atualização. Função pura: os testes conferem as chamadas sem rodar nada.
fn chamadas_de_atualizacao(discos: &[SmartDisco], agora: u64) -> Vec<Vec<String>> {
    discos
        .iter()
        .filter(|d| medicao_velha(d, agora) && caminho_do_disco_ok(&d.caminho))
        .map(|d| {
            vec![
                "call".to_string(),
                "--system".to_string(),
                UDISKS.to_string(),
                d.caminho.clone(),
                if d.nvme { IFACE_NVME } else { IFACE_ATA }.to_string(),
                "SmartUpdate".to_string(),
                "a{sv}".to_string(),
                "0".to_string(),
            ]
        })
        .collect()
}

/// Medição velha: sem data ou com mais de [`SMART_FRESCO`] segundos.
fn medicao_velha(d: &SmartDisco, agora: u64) -> bool {
    d.atualizado_em
        .is_none_or(|t| agora.saturating_sub(t) > SMART_FRESCO)
}

/// O caminho do objeto vem do próprio udisks2; ainda assim só é reaproveitado se tiver a forma
/// esperada, sem espaços nem caracteres de controle.
fn caminho_do_disco_ok(caminho: &str) -> bool {
    caminho.starts_with(UDISKS_DRIVES)
        && caminho.len() < 256
        && caminho[UDISKS_DRIVES.len()..]
            .chars()
            .all(|c| !c.is_whitespace() && !c.is_control())
}

fn agora_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Pede ao udisks2 a lista de tudo que ele gerencia e devolve os discos que informam saúde.
/// `None` se o udisks2 não atendeu ou a resposta não coube no formato conhecido.
fn smart_ler(f: &dyn Fonte) -> Option<Vec<SmartDisco>> {
    let saida = f
        .comando(
            "busctl",
            &[
                "call",
                "--system",
                "--json=short",
                UDISKS,
                UDISKS_OBJETOS,
                "org.freedesktop.DBus.ObjectManager",
                "GetManagedObjects",
            ],
        )
        .ok()?;
    if saida.codigo != 0 || saida.expirou {
        return None;
    }
    smart_udisks(&saida.saida)
}

/// Da saída de `busctl call --json=short … GetManagedObjects`, os discos (objetos em
/// `/org/freedesktop/UDisks2/drives/`) que têm a interface SMART do udisks2 — SATA
/// (`Drive.Ata`) ou NVMe (`NVMe.Controller`). Discos sem essas interfaces (pendrives, caixas
/// USB) ficam de fora. `None` se o texto não for a resposta esperada.
pub fn smart_udisks(json: &str) -> Option<Vec<SmartDisco>> {
    use serde_json::Value;
    let raiz: Value = serde_json::from_str(json).ok()?;
    let objetos = raiz.get("data")?.get(0)?.as_object()?;
    let mut discos: Vec<SmartDisco> = objetos
        .iter()
        .filter_map(|(caminho, ifaces)| {
            if !caminho.starts_with(UDISKS_DRIVES) {
                return None;
            }
            // cada propriedade do udisks2 vem como {"type": "t", "data": 920}
            let dado = |iface: &str, prop: &str| ifaces.get(iface)?.get(prop)?.get("data");
            let texto =
                |iface: &str, prop: &str| dado(iface, prop).and_then(Value::as_str).unwrap_or("");
            let numero = |iface: &str, prop: &str| dado(iface, prop).and_then(Value::as_f64);
            let inteiro = |iface: &str, prop: &str| dado(iface, prop).and_then(|v| v.as_u64());
            let nvme = ifaces.get(IFACE_NVME).is_some();
            let ata = ifaces.get(IFACE_ATA).is_some();
            if !nvme && !ata {
                return None;
            }
            let criticos = match dado(IFACE_NVME, "SmartCriticalWarning") {
                Some(Value::Array(itens)) => itens
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
                _ => Vec::new(),
            };
            let modelo = texto("org.freedesktop.UDisks2.Drive", "Model").to_string();
            Some(SmartDisco {
                caminho: caminho.clone(),
                modelo: if modelo.is_empty() {
                    "disco".to_string()
                } else {
                    modelo
                },
                nvme,
                falhando: dado(IFACE_ATA, "SmartFailing").and_then(Value::as_bool) == Some(true),
                criticos,
                // o udisks2 informa Kelvin
                temperatura_c: numero(
                    if nvme { IFACE_NVME } else { IFACE_ATA },
                    "SmartTemperature",
                )
                .map(|k| k - 273.15),
                horas: inteiro(
                    if nvme { IFACE_NVME } else { IFACE_ATA },
                    "SmartPowerOnHours",
                ),
                atualizado_em: inteiro(if nvme { IFACE_NVME } else { IFACE_ATA }, "SmartUpdated"),
            })
        })
        .collect();
    discos.sort_by(|a, b| a.caminho.cmp(&b.caminho));
    Some(discos)
}

/// Regra pura: dos discos sai o item da Saúde. Um disco que se declara falhando ou com aviso
/// crítico é **Atenção**; um disco quente é **Aviso**; o resto é OK.
pub fn smart_resultado(discos: &[SmartDisco], agora: u64) -> Resultado {
    const ID: &str = "smart";
    const NOME: &str = "Saúde do disco (SMART)";
    const CAT: &str = "Hardware";
    let mut nivel = Nivel::Ok;
    let resumos: Vec<String> = discos
        .iter()
        .map(|d| {
            let (nivel_disco, estado) = if d.falhando {
                (
                    Nivel::Atencao,
                    "o disco avisou que está falhando".to_string(),
                )
            } else if !d.criticos.is_empty() {
                (
                    Nivel::Atencao,
                    format!("aviso crítico do disco ({})", d.criticos.join(", ")),
                )
            } else if d.temperatura_c.is_some_and(|t| t >= SMART_QUENTE) {
                (Nivel::Aviso, "quente".to_string())
            } else {
                (Nivel::Ok, "sem aviso de falha".to_string())
            };
            nivel = nivel.max(nivel_disco);
            let mut partes = vec![format!(
                "{} ({}): {estado}",
                d.modelo,
                if d.nvme { "NVMe" } else { "SATA" }
            )];
            if let Some(t) = d.temperatura_c {
                partes.push(format!("{:.0} °C", t));
            }
            if let Some(h) = d.horas {
                partes.push(format!("{h} h ligado"));
            }
            partes.push(idade_da_medicao(d.atualizado_em, agora));
            partes.join("; ")
        })
        .collect();
    let dica = match nivel {
        Nivel::Atencao => "Faça backup dos seus arquivos agora e planeje a troca do disco. Para ver cada atributo, com a senha: `sudo apt install smartmontools` e `sudo smartctl -a DISCO` (o `sudo smartctl --scan` lista os discos).",
        Nivel::Aviso => "Disco acima de 70 °C: confira a ventilação e a poeira do computador; calor constante encurta a vida útil.",
        _ => "",
    };
    Resultado::novo(ID, NOME, CAT, nivel, resumos.join(". "), dica)
}

/// "medido agora", "medido há 3 h"…: a idade da medição que o udisks2 guardou.
fn idade_da_medicao(atualizado_em: Option<u64>, agora: u64) -> String {
    let Some(t) = atualizado_em else {
        return "sem data da medição".to_string();
    };
    let idade = agora.saturating_sub(t);
    if idade < 5 * 60 {
        "medido agora".to_string()
    } else if idade < 3600 {
        format!("medido há {} min", idade / 60)
    } else if idade < 48 * 3600 {
        format!("medido há {} h", idade / 3600)
    } else {
        format!("medido há {} dias", idade / 86_400)
    }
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

// --------------------------------------------------------------------------- impressão

/// Uma fila de impressão, como o `lpstat` informa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fila {
    pub nome: String,
    pub parada: bool,
    /// Desde quando a fila está parada ("11 Dec 2026 09:07"), se o lpstat informou.
    pub desde: Option<String>,
    /// Trabalhos não concluídos esperando nela.
    pub presos: usize,
}

/// Da saída de `lpstat -p` (lida em inglês), as filas. Linha normal:
/// `printer NOME is idle.  enabled since DATA`; linha parada: `printer NOME disabled since DATA -`
/// (o motivo vem na linha seguinte). Linhas fora do formato e nomes que parecem opção (começam
/// com `-`) são ignorados. **[hipótese para a linha parada: formato do fonte do CUPS 2.4.11; a
/// linha normal foi conferida numa impressora de verdade.]**
pub fn filas_lpstat(impressoras: &str) -> Vec<Fila> {
    impressoras
        .lines()
        .filter_map(|linha| {
            let partes: Vec<&str> = linha.split_whitespace().collect();
            let restante = match partes.as_slice() {
                ["printer", nome, restante @ ..] if !nome.is_empty() && !nome.starts_with('-') => {
                    restante
                }
                _ => return None,
            };
            let parada = restante.first() == Some(&"disabled");
            Some(Fila {
                nome: partes[1].to_string(),
                parada,
                desde: if parada { data_lpstat(restante) } else { None },
                presos: 0,
            })
        })
        .collect()
}

/// "Fri Dec 11 08:15:02 2026" → "11 Dec 2026 08:15"; fora desse formato, os termos como vieram.
fn data_lpstat(partes: &[&str]) -> Option<String> {
    let i = partes.iter().position(|p| *p == "since")?;
    let d = partes.get(i + 1..)?;
    let d: Vec<&str> = d.iter().copied().filter(|t| *t != "-").collect();
    match d.as_slice() {
        [_, mes, dia, hora, ano] if hora.len() > 3 && hora.contains(':') => {
            Some(format!("{dia} {mes} {ano} {}", &hora[..hora.len() - 3]))
        }
        _ => Some(d.join(" ")),
    }
}

/// Marca, em cada fila **parada**, os trabalhos não concluídos: saída de
/// `lpstat -W not-completed -o`, uma linha por trabalho começando por `IMPRESSORA-NÚMERO`.
/// Filas que estão rodando não são tocadas.
pub fn com_trabalhos_presos(mut filas: Vec<Fila>, trabalhos: &str) -> Vec<Fila> {
    for id in trabalhos
        .lines()
        .filter_map(|l| l.split_whitespace().next())
    {
        if let Some((impressora, numero)) = id.rsplit_once('-') {
            if numero.is_empty() || !numero.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if let Some(fila) = filas.iter_mut().find(|f| f.parada && f.nome == impressora) {
                fila.presos += 1;
            }
        }
    }
    filas
}

/// Se a impressão está travada: filas paradas pelo CUPS (impressora em erro, trabalho preso).
pub fn impressao(f: &dyn Fonte) -> Resultado {
    const ID: &str = "impressao";
    const NOME: &str = "Impressão";
    const CAT: &str = "Hardware";
    let inaplicavel =
        |detalhe: &str| Resultado::novo(ID, NOME, CAT, Nivel::Inaplicavel, detalhe, "");
    let impressoras = match f.comando("lpstat", &["-p"]) {
        Ok(s) if !s.expirou && s.codigo == 0 => s.saida,
        Ok(_) => return inaplicavel("serviço de impressão (CUPS) fora do ar"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return inaplicavel("impressão (CUPS) não instalada")
        }
        Err(_) => return inaplicavel("o serviço de impressão não respondeu a tempo"),
    };
    let filas = filas_lpstat(&impressoras);
    if filas.is_empty() {
        return inaplicavel("nenhuma impressora configurada");
    }
    let filas = match f.comando("lpstat", &["-W", "not-completed", "-o"]) {
        Ok(s) if !s.expirou && s.codigo == 0 => com_trabalhos_presos(filas, &s.saida),
        _ => filas,
    };
    let paradas: Vec<&Fila> = filas.iter().filter(|f| f.parada).collect();
    if paradas.is_empty() {
        let nomes: Vec<&str> = filas.iter().map(|f| f.nome.as_str()).collect();
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Ok,
            format!("{} com a fila liberada", nomes.join(", ")),
            "",
        );
    }
    let partes: Vec<String> = paradas
        .iter()
        .map(|fila| {
            let mut texto = format!("{} parada", fila.nome);
            if let Some(desde) = &fila.desde {
                texto.push_str(&format!(" desde {desde}"));
            }
            if fila.presos > 0 {
                texto.push_str(&format!(" com {} trabalho(s) preso(s)", fila.presos));
            }
            texto
        })
        .collect();
    Resultado::novo(
        ID,
        NOME,
        CAT,
        Nivel::Atencao,
        format!("{}; nada imprime nessas filas", partes.join("; ")),
        "Use o reparo \"Destravar impressão\": ele cancela os trabalhos presos e religa só as filas paradas (pede a sua senha).",
    )
    .com_acao(Acao::DestravarImpressao)
}

// --------------------------------------------------------------------------- temporários

/// Tamanho dos temporários a partir do qual o item vira aviso e oferece a limpeza.
pub const TEMPORARIOS_GRANDE: u64 = 1_000_000_000;

/// Tamanho legível: MB até 1 GB, depois GB/TB no padrão do programa.
pub fn tamanho_legivel(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        gb(bytes)
    } else {
        format!("{:.0} MB", bytes as f64 / 1e6)
    }
}

/// Arquivos temporários (`/tmp`) e se a limpeza diária do sistema está ligada. Só enxerga o que
/// a conta do usuário consegue ler.
pub fn temporarios(f: &dyn Fonte) -> Resultado {
    const ID: &str = "temporarios";
    const NOME: &str = "Arquivos temporários";
    const CAT: &str = "Limpeza";
    let bytes = f.tamanho("/tmp");
    let tamanho = tamanho_legivel(bytes);
    let grande = bytes >= TEMPORARIOS_GRANDE;
    let medido = format!("{tamanho} em /tmp (sem os arquivos de outros usuários)");
    match systemctl_estado(f, "systemd-tmpfiles-clean.timer") {
        Some(true) if !grande => Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Ok,
            format!("{medido}; a limpeza diária do sistema está ativa"),
            "",
        ),
        Some(true) => Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Aviso,
            format!("{medido}; a limpeza diária do sistema está ativa"),
            "A limpeza remove só o que passou do prazo do sistema (30 dias em /tmp, no Ubuntu); o reparo \"Limpar temporários\" \
             a faz agora (pede a sua senha).",
        )
        .com_acao(Acao::LimparTemporarios),
        Some(false) => {
            let r = Resultado::novo(
                ID,
                NOME,
                CAT,
                Nivel::Aviso,
                format!("{medido}; a limpeza diária do sistema está desativada"),
                "Ative a limpeza diária: `sudo systemctl enable --now systemd-tmpfiles-clean.timer`.",
            );
            if grande {
                r.com_acao(Acao::LimparTemporarios)
            } else {
                r
            }
        }
        None if grande => Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Aviso,
            format!("{medido}; não deu para saber se a limpeza diária do sistema está ativa"),
            "Confira: `systemctl status systemd-tmpfiles-clean.timer`. A limpeza remove só o que está \
             sem uso há 30 dias no Ubuntu; o reparo \"Limpar temporários\" a faz agora (pede a sua senha).",
        )
        .com_acao(Acao::LimparTemporarios),
        None => Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Info,
            format!("{medido}; não deu para saber se a limpeza diária do sistema está ativa"),
            "Confira: `systemctl status systemd-tmpfiles-clean.timer`.",
        ),
    }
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

/// Cache do apt a partir do qual vale limpar.
pub const CACHE_APT_VALE_LIMPAR: u64 = 100_000_000;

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
    let mut partes = vec![format!("cache do apt: {}", tamanho_legivel(apt))];
    if snaps_antigos > 0 {
        partes.push(format!("{snaps_antigos} revisão(ões) antiga(s) de snap"));
    } else {
        partes.push("sem revisões antigas de snap".to_string());
    }
    let vale_limpar = apt >= CACHE_APT_VALE_LIMPAR;
    let dica = match (vale_limpar, snaps_antigos > 0) {
        (true, true) => "Use o reparo \"Limpar cache do apt\" (pede a sua senha). Para as revisões antigas de snap: `sudo snap set system refresh.retain=2`.".to_string(),
        (true, false) => "Use o reparo \"Limpar cache do apt\" (pede a sua senha); nenhum programa é removido.".to_string(),
        (false, true) => "Para as revisões antigas de snap: `sudo snap set system refresh.retain=2`.".to_string(),
        (false, false) => String::new(),
    };
    let r = Resultado::novo(ID, NOME, CAT, nivel, partes.join("; "), dica);
    if vale_limpar {
        r.com_acao(Acao::LimparCachePacotes)
    } else {
        r
    }
}

// --------------------------------------------------------------------------- firmware (fwupd / LVFS)

#[derive(serde::Deserialize)]
struct FwupdAtualizacoes {
    #[serde(default, rename = "Devices")]
    dispositivos: Vec<FwupdDispositivo>,
}

#[derive(serde::Deserialize)]
struct FwupdDispositivo {
    #[serde(default, rename = "Name")]
    nome: Option<String>,
    #[serde(default, rename = "Updates")]
    atualizacoes: Vec<FwupdAtualizacao>,
    #[serde(default, rename = "Version")]
    version: Option<String>,
}

#[derive(serde::Deserialize)]
struct FwupdAtualizacao {
    #[serde(default, rename = "Version")]
    version: Option<String>,
}

/// De `fwupdmgr get-devices --json`: o nome de cada dispositivo e a versão de firmware que está
/// instalada nele agora (fica em branco quando o fwupd não informa).
pub fn versoes_firmware(json: &str) -> HashMap<String, String> {
    let Ok(doc) = serde_json::from_str::<FwupdAtualizacoes>(json) else {
        return HashMap::new();
    };
    doc.dispositivos
        .into_iter()
        .filter_map(|d| Some((d.nome?, d.version?)))
        .collect()
}

/// De `fwupdmgr get-updates --json`: (dispositivo, nº de atualizações, versão nova), só os que têm
/// atualização. A versão nova só aparece quando o fwupd informa uma para a primeira atualização.
pub fn atualizacoes_firmware_detalhes(json: &str) -> Option<Vec<(String, usize, Option<String>)>> {
    let doc: FwupdAtualizacoes = serde_json::from_str(json).ok()?;
    Some(
        doc.dispositivos
            .into_iter()
            .filter(|d| !d.atualizacoes.is_empty())
            .map(|d| {
                (
                    d.nome.unwrap_or_else(|| "dispositivo".to_string()),
                    d.atualizacoes.len(),
                    d.atualizacoes.into_iter().next().and_then(|u| u.version),
                )
            })
            .collect(),
    )
}

/// Versão de um pacote instalado, de `dpkg-query -W -f='${db:Status-Status}\t${Version}'`
/// (linha "installed\t1.2.3" ou "not-installed\t"). `None` se não deu para ler.
pub fn pacote_instalado_e_versao(s: &Saida) -> Option<(bool, String)> {
    if s.expirou {
        return None;
    }
    let (estado, versao) = s
        .saida
        .trim()
        .split_once('\t')
        .unwrap_or((s.saida.trim(), ""));
    Some((estado.trim() == "installed", versao.trim().to_string()))
}

/// De `fwupdmgr get-updates --json`: (dispositivo, nº de atualizações), só os que têm atualização.
pub fn atualizacoes_firmware(json: &str) -> Option<Vec<(String, usize)>> {
    Some(
        atualizacoes_firmware_detalhes(json)?
            .into_iter()
            .map(|(dispositivo, quantidade, _)| (dispositivo, quantidade))
            .collect(),
    )
}

pub fn firmware(f: &dyn Fonte) -> Resultado {
    const ID: &str = "firmware";
    const NOME: &str = "Firmware (UEFI, SSD, dock)";
    const CAT: &str = "Drivers e firmware";
    let s = match f.comando(
        "fwupdmgr",
        &["get-updates", "--json", "--no-metadata-check"],
    ) {
        Ok(s) => s,
        Err(_) => return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "fwupd não instalado",
            "Instale para receber atualizações de firmware pelo LVFS: `sudo apt install fwupd`.",
        ),
    };
    // fwupd sai com 2 quando não há nada a atualizar; aceitamos 0 e 2 se a saída é JSON válido
    let atualizacoes = if s.expirou || !(s.codigo == 0 || s.codigo == 2) {
        None
    } else {
        atualizacoes_firmware(&s.saida)
    };
    let Some(atualizacoes) = atualizacoes else {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "o fwupd não respondeu (serviço parado ou sem permissão)",
            "Tente `fwupdmgr get-updates` no terminal para ver o motivo.",
        );
    };
    if atualizacoes.is_empty() {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Ok,
            "nenhuma atualização de firmware disponível",
            "",
        );
    }
    let total: usize = atualizacoes.iter().map(|(_, n)| n).sum();
    let lista: Vec<String> = atualizacoes
        .iter()
        .map(|(d, n)| format!("{d} ({n})"))
        .collect();
    Resultado::novo(
        ID,
        NOME,
        CAT,
        Nivel::Aviso,
        format!("{total} atualização(ões) de firmware: {}", lista.join(", ")),
        "Atualize com `sudo fwupdmgr update` (algumas só terminam depois de reiniciar; notebook na tomada).",
    )
}

// --------------------------------------------------------------------------- drivers proprietários (ubuntu-drivers)

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DispositivoDriver {
    pub modelo: Option<String>,
    /// Driver recomendado pelo Ubuntu que não vem no kernel (ex.: nvidia-driver-535).
    pub recomendado: Option<String>,
}

/// Blocos de `ubuntu-drivers devices` ("== /sys/... ==", depois "model    : ...", "driver   : pkg - distro non-free recommended").
pub fn dispositivos_drivers(saida: &str) -> Vec<DispositivoDriver> {
    let mut lista: Vec<DispositivoDriver> = Vec::new();
    for linha in saida.lines() {
        let linha = linha.trim_end();
        if linha.starts_with("== ") {
            lista.push(DispositivoDriver::default());
            continue;
        }
        let Some(d) = lista.last_mut() else { continue };
        let Some((chave, valor)) = linha.split_once(": ") else {
            continue;
        };
        match chave.trim() {
            "model" => d.modelo = Some(valor.trim().to_string()),
            "driver" => {
                let (pacote, flags) = valor.split_once(" - ").unwrap_or((valor, ""));
                if flags.split_whitespace().any(|f| f == "recommended")
                    && !flags.split_whitespace().any(|f| f == "builtin")
                {
                    d.recomendado = Some(pacote.trim().to_string());
                }
            }
            _ => {}
        }
    }
    lista.retain(|d| d.recomendado.is_some());
    lista
}

/// Pacote instalado? (`dpkg-query -W -f=${db:Status-Status} pacote` imprime "installed" ou "not-installed"/"config-files")
pub fn pacote_instalado(s: &Saida) -> bool {
    !s.expirou && s.saida.trim() == "installed"
}

pub fn drivers(f: &dyn Fonte) -> Resultado {
    const ID: &str = "drivers";
    const NOME: &str = "Drivers proprietários";
    const CAT: &str = "Drivers e firmware";
    let s = match f.comando("ubuntu-drivers", &["devices"]) {
        Ok(s) => s,
        Err(_) => {
            return Resultado::novo(
                ID,
                NOME,
                CAT,
                Nivel::Inaplicavel,
                "ubuntu-drivers só existe no Ubuntu",
                "Em outra distribuição, veja o driver em uso com `lspci -k` (coluna \"Kernel driver in use\").",
            )
        }
    };
    if s.expirou || s.codigo != 0 {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "ubuntu-drivers não respondeu",
            "Rode `ubuntu-drivers devices` no terminal para ver o motivo.",
        );
    }
    let dispositivos = dispositivos_drivers(&s.saida);
    let mut pendentes: Vec<(String, String)> = Vec::new();
    let mut instalados: Vec<(String, String)> = Vec::new();
    for d in dispositivos {
        let Some(pacote) = d.recomendado else {
            continue;
        };
        let modelo = d.modelo.unwrap_or_else(|| "dispositivo".to_string());
        if f.comando("dpkg-query", &["-W", "-f=${db:Status-Status}", &pacote])
            .is_ok_and(|s| pacote_instalado(&s))
        {
            instalados.push((modelo, pacote));
        } else {
            pendentes.push((modelo, pacote));
        }
    }
    if !pendentes.is_empty() {
        let lista: Vec<String> = pendentes
            .iter()
            .map(|(m, p)| format!("{m} ({p})"))
            .collect();
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Aviso,
            format!("driver recomendado não instalado: {}", lista.join(", ")),
            "Instale com `sudo ubuntu-drivers install` ou por App Store > Drivers adicionais (troca de driver pede reinício).",
        );
    }
    if !instalados.is_empty() {
        let lista: Vec<String> = instalados.iter().map(|(_, p)| p.clone()).collect();
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Ok,
            format!("driver proprietário instalado: {}", lista.join(", ")),
            "",
        );
    }
    Resultado::novo(
        ID,
        NOME,
        CAT,
        Nivel::Ok,
        "nenhum driver proprietário necessário (hardware coberto pelo kernel)",
        "",
    )
}

// --------------------------------------------------------------------------- componentes de jogos

/// Os pacotes que a verificação (e a página Jogos) consultam no dpkg.
pub const PACOTES_JOGOS: &[&str] = &[
    "gamemode",
    "mangohud",
    "gamescope",
    "wine",
    "wine64",
    "wine-stable",
    "wine-stable-amd64",
    "wine32",
    "wine86",
    "steam-installer",
    "steam",
    "steam-launcher",
    "libvulkan1",
    "libvulkan1:i386",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComponenteJogo {
    pub nome: &'static str,
    /// Qualquer um deles instalado basta.
    pub pacotes: &'static [&'static str],
    /// Sem ele os jogos (nativos e Proton) não rodam.
    pub essencial: bool,
    /// O que ele faz, mostrado quando a linha é selecionada.
    pub desc: &'static str,
}

pub const COMPONENTES_JOGOS: &[ComponenteJogo] = &[
    ComponenteJogo {
        nome: "Vulkan",
        desc: "A camada gráfica que os jogos nativos do Linux e o Proton da Steam usam. Sem ela, a maioria dos jogos não abre.",
        pacotes: &["libvulkan1"],
        essencial: true,
    },
    ComponenteJogo {
        nome: "Vulkan 32 bits (Steam)",
        desc: "O mesmo Vulkan, na versão de 32 bits, que o Steam e alguns jogos mais antigos ainda chamam.",
        pacotes: &["libvulkan1:i386"],
        essencial: false,
    },
    ComponenteJogo {
        nome: "GameMode",
        desc: "Quando um jogo abre, o GameMode pede ao sistema para dar prioridade a ele (menos trabalho em segundo plano). Ligue com `gamemoderun jogo`.",
        pacotes: &["gamemode"],
        essencial: false,
    },
    ComponenteJogo {
        nome: "MangoHud",
        desc: "Um painel por cima do jogo com FPS, temperatura e uso da placa de vídeo. Ligue com `mangohud jogo`.",
        pacotes: &["mangohud"],
        essencial: false,
    },
    ComponenteJogo {
        nome: "GameScope",
        desc: "Roda o jogo numa sessão própria em tela cheia, como no Steam Deck; ajuda em jogos que não alternam bem a tela.",
        pacotes: &["gamescope"],
        essencial: false,
    },
    ComponenteJogo {
        nome: "Wine",
        desc: "Roda programas e jogos feitos para Windows no Linux, sem instalar o Windows.",
        pacotes: &[
            "wine",
            "wine64",
            "wine-stable",
            "wine-stable-amd64",
            "wine32",
            "wine86",
        ],
        essencial: false,
    },
    ComponenteJogo {
        nome: "Steam",
        desc: "A loja e o launcher da Steam, com o Proton para abrir jogos de Windows.",
        pacotes: &["steam-installer", "steam", "steam-launcher"],
        essencial: false,
    },
];

/// Pacotes instalados de `dpkg-query -W -f='${binary:Package}\t${db:Status-Status}\t${Version}'`.
/// O sufixo de arquitetura é removido, exceto `:i386` (que é o que identifica o Vulkan de 32 bits).
pub fn pacotes_instalados(saida: &str) -> HashSet<String> {
    saida
        .lines()
        .filter_map(|l| {
            let mut c = l.split('\t');
            let nome = c.next()?;
            (c.next()?.trim() == "installed").then(|| match nome.rsplit_once(':') {
                Some((_, "i386")) => nome.to_string(),
                Some((base, _)) => base.to_string(),
                None => nome.to_string(),
            })
        })
        .collect()
}

pub fn jogos(f: &dyn Fonte) -> Resultado {
    const ID: &str = "jogos";
    const NOME: &str = "Componentes de jogos";
    const CAT: &str = "Jogos";
    let mut args = vec![
        "-W",
        "-f=${binary:Package}\t${db:Status-Status}\t${Version}\n",
    ];
    args.extend(PACOTES_JOGOS.iter().copied());
    let Ok(s) = f.comando("dpkg-query", &args) else {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "dpkg-query não disponível (só Debian/Ubuntu)",
            "",
        );
    };
    if s.expirou {
        return Resultado::novo(
            ID,
            NOME,
            CAT,
            Nivel::Inaplicavel,
            "dpkg-query demorou demais",
            "",
        );
    }
    let instalados = pacotes_instalados(&s.saida);
    let ok = |c: &ComponenteJogo| c.pacotes.iter().any(|p| instalados.contains(*p));
    let presentes: Vec<&str> = COMPONENTES_JOGOS
        .iter()
        .filter(|c| ok(c))
        .map(|c| c.nome)
        .collect();
    let faltando: Vec<&ComponenteJogo> = COMPONENTES_JOGOS.iter().filter(|c| !ok(c)).collect();
    let nivel = if faltando.iter().any(|c| c.essencial) {
        Nivel::Aviso
    } else if !faltando.is_empty() {
        Nivel::Info
    } else {
        Nivel::Ok
    };
    let mut detalhe = format!(
        "instalados: {}",
        if presentes.is_empty() {
            "nenhum".to_string()
        } else {
            presentes.join(", ")
        }
    );
    if !faltando.is_empty() {
        let nomes: Vec<&str> = faltando.iter().map(|c| c.nome).collect();
        detalhe.push_str(&format!("; não instalados: {}", nomes.join(", ")));
    }
    let dica = if faltando.is_empty() {
        String::new()
    } else {
        let pacotes: Vec<&str> = faltando.iter().map(|c| c.pacotes[0]).collect();
        let gamemode = presentes.contains(&"GameMode");
        format!(
            "`sudo apt install {}` (só o que for usar).{}",
            pacotes.join(" "),
            if gamemode {
                " GameMode: rode o jogo com `gamemoderun <jogo>`; no Steam, opção de lançamento `gamemoderun %command%`."
            } else {
                ""
            }
        )
    };
    Resultado::novo(ID, NOME, CAT, nivel, detalhe, dica)
}

// --------------------------------------------------------------------------- testes: uma fonte falsa

#[cfg(test)]
pub mod testes {
    use super::*;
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
        fn comando(&self, programa: &str, args: &[&str]) -> std::io::Result<Saida> {
            // responde pela chave com os argumentos ("systemctl is-active cups") ou só pelo nome
            self.comandos
                .get(&format!("{programa} {}", args.join(" ")))
                .or_else(|| self.comandos.get(programa))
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

    /// Saída real de `busctl call --system --json=short … GetManagedObjects` nesta máquina
    /// (11/12/2026, udisks2 2.10.1), reduzida aos objetos de disco e com o número de série trocado.
    const UDISKS_JSON: &str = r#"{"type":"a{oa{sa{sv}}}","data":[{"/org/freedesktop/UDisks2/block_devices/nvme0n1":{"org.freedesktop.UDisks2.Block":{"Device":{"type":"ay","data":[47,100,101,118,47,110,118,109,101,48,110,49,0]},"Drive":{"type":"o","data":"/org/freedesktop/UDisks2/drives/SWG256G_412H_SERIAL0001"}}},"/org/freedesktop/UDisks2/drives/MXT_USB_Storage_Device_150101v01":{"org.freedesktop.UDisks2.Drive":{"Vendor":{"type":"s","data":"MXT-USB"},"Model":{"type":"s","data":"Storage Device"},"Serial":{"type":"s","data":"150101v01"},"Id":{"type":"s","data":"MXT-USB-Storage-Device-150101v01"},"Size":{"type":"t","data":0},"RotationRate":{"type":"i","data":0},"ConnectionBus":{"type":"s","data":"usb"},"Removable":{"type":"b","data":true}}},"/org/freedesktop/UDisks2/drives/SWG256G_412H_SERIAL0001":{"org.freedesktop.UDisks2.NVMe.Controller":{"ControllerID":{"type":"q","data":1},"NVMeRevision":{"type":"s","data":"1.3"},"SmartUpdated":{"type":"t","data":1796990084},"SmartCriticalWarning":{"type":"as","data":[]},"SmartPowerOnHours":{"type":"t","data":920},"SmartTemperature":{"type":"q","data":314},"SmartSelftestStatus":{"type":"s","data":"success"},"SmartSelftestPercentRemaining":{"type":"i","data":-1}},"org.freedesktop.UDisks2.Drive":{"Model":{"type":"s","data":"SWG256G-412H"},"Serial":{"type":"s","data":"SERIAL0001"},"Id":{"type":"s","data":"SWG256G-412H-SERIAL0001"},"Size":{"type":"t","data":256060514304},"RotationRate":{"type":"i","data":0},"ConnectionBus":{"type":"s","data":""},"Removable":{"type":"b","data":false}}}}]}"#;

    /// Um disco SATA com a interface `Drive.Ata` do udisks2, no mesmo formato (os tipos são os do
    /// manual do udisks2; não havia disco SATA nesta máquina para gravar a saída real).
    fn udisks_ata(falhando: bool, kelvin: f64) -> String {
        r#"{"type":"a{oa{sa{sv}}}","data":[{"@CAMINHO@":{"org.freedesktop.UDisks2.Drive.Ata":{"SmartUpdated":{"type":"t","data":1796990084},"SmartFailing":{"type":"b","data":@FALHA@},"SmartTemperature":{"type":"d","data":@KELVIN@},"SmartPowerOnHours":{"type":"t","data":12034}},"org.freedesktop.UDisks2.Drive":{"Model":{"type":"s","data":"CT500MX500SSD1"}}}}]}"#
            .replace("@CAMINHO@", "/org/freedesktop/UDisks2/drives/CT500MX500SSD1_SERIAL0002")
            .replace("@FALHA@", if falhando { "true" } else { "false" })
            .replace("@KELVIN@", &format!("{kelvin}"))
    }

    fn disco(nvme: bool) -> SmartDisco {
        SmartDisco {
            caminho: format!("{UDISKS_DRIVES}X"),
            modelo: "X".to_string(),
            nvme,
            falhando: false,
            criticos: Vec::new(),
            temperatura_c: Some(41.0),
            horas: Some(920),
            atualizado_em: Some(1000),
        }
    }

    #[test]
    fn smart_le_a_saida_real_do_udisks2() {
        let discos = smart_udisks(UDISKS_JSON).unwrap();
        assert_eq!(discos.len(), 1, "o pendrive não informa saúde");
        let d = &discos[0];
        assert_eq!(
            d.caminho,
            "/org/freedesktop/UDisks2/drives/SWG256G_412H_SERIAL0001"
        );
        assert_eq!(d.modelo, "SWG256G-412H");
        assert!(d.nvme);
        assert!(!d.falhando);
        assert!(d.criticos.is_empty());
        assert_eq!(d.temperatura_c, Some(314.0 - 273.15));
        assert_eq!(d.horas, Some(920));
        assert_eq!(d.atualizado_em, Some(1796990084));

        let sata = smart_udisks(&udisks_ata(true, 308.15)).unwrap();
        assert_eq!(sata[0].modelo, "CT500MX500SSD1");
        assert!(!sata[0].nvme);
        assert!(sata[0].falhando);
        assert_eq!(sata[0].horas, Some(12034));
        assert_eq!(sata[0].temperatura_c, Some(35.0));

        // o número de série nunca entra no que o app mostra
        let r = smart_resultado(&discos, 1796990084);
        assert!(
            !r.detalhe.contains("SERIAL0001") && !r.detalhe.contains("drives/"),
            "{}",
            r.detalhe
        );
    }

    #[test]
    fn smart_resposta_fora_do_formato_e_ausencia_de_udisks2_nao_viram_ok() {
        assert!(smart_udisks("").is_none());
        assert!(smart_udisks("não é json").is_none());
        assert!(smart_udisks(r#"{"type":"s","data":["x"]}"#).is_none());
        // respondeu, mas sem nenhum objeto
        assert_eq!(
            smart_udisks(r#"{"type":"a{oa{sa{sv}}}","data":[{}]}"#),
            Some(Vec::new())
        );
        assert_eq!(
            linux(FonteFalsa::default()).rodar("smart").nivel,
            Nivel::Inaplicavel,
            "sem udisks2 na fonte"
        );
        assert!(linux(FonteFalsa::default())
            .rodar("smart")
            .detalhe
            .contains("udisks2"));
        let falhou = FonteFalsa {
            comandos: Map::from([(
                "busctl".to_string(),
                crate::Saida {
                    codigo: 1,
                    saida: String::new(),
                    erro: "Failed to connect to bus".into(),
                    expirou: false,
                },
            )]),
            ..Default::default()
        };
        assert_eq!(linux(falhou).rodar("smart").nivel, Nivel::Inaplicavel);
        let lixo = FonteFalsa::default().cmd("busctl", "qualquer coisa");
        assert_eq!(linux(lixo).rodar("smart").nivel, Nivel::Inaplicavel);
        // respondeu em branco (sem disco com saúde)
        assert_eq!(
            linux(FonteFalsa::default().cmd("busctl", r#"{"type":"a{oa{sa{sv}}}","data":[{}]}"#))
                .rodar("smart")
                .nivel,
            Nivel::Inaplicavel
        );
    }

    #[test]
    fn smart_disco_falhando_ou_com_aviso_critico_e_atencao() {
        let agora = 1000;
        let ok = smart_resultado(&[disco(true)], agora);
        assert_eq!(ok.nivel, Nivel::Ok);
        assert_eq!(
            ok.detalhe,
            "X (NVMe): sem aviso de falha; 41 °C; 920 h ligado; medido agora"
        );
        assert_eq!(ok.dica, "");

        let mut d = disco(false);
        d.falhando = true;
        let r = smart_resultado(&[d], agora);
        assert_eq!(r.nivel, Nivel::Atencao);
        assert!(
            r.detalhe
                .starts_with("X (SATA): o disco avisou que está falhando; 41 °C"),
            "{}",
            r.detalhe
        );
        assert!(r.dica.contains("backup"), "{}", r.dica);

        let mut d = disco(true);
        d.criticos = vec!["spare".into(), "degraded".into()];
        let r = smart_resultado(&[d.clone()], agora);
        assert_eq!(r.nivel, Nivel::Atencao);
        assert!(
            r.detalhe
                .contains("aviso crítico do disco (spare, degraded)"),
            "{}",
            r.detalhe
        );

        // o pior disco define o item, e cada um aparece no detalhe
        let r = smart_resultado(&[disco(true), d], agora);
        assert_eq!(r.nivel, Nivel::Atencao);
        assert_eq!(r.detalhe.matches("X (").count(), 2);
    }

    #[test]
    fn smart_disco_quente_e_aviso_e_a_idade_da_medicao_aparece() {
        let agora = 1796990084;
        let mut d = disco(true);
        d.atualizado_em = Some(agora);
        d.temperatura_c = Some(69.9);
        assert_eq!(smart_resultado(&[d.clone()], agora).nivel, Nivel::Ok);
        d.temperatura_c = Some(70.0);
        let r = smart_resultado(&[d.clone()], agora);
        assert_eq!(r.nivel, Nivel::Aviso);
        assert!(
            r.detalhe.contains("quente; 70 °C") && r.dica.contains("ventilação"),
            "{}",
            r.detalhe
        );

        // sem temperatura nem horas: só o que existe é mostrado
        d.temperatura_c = None;
        d.horas = None;
        assert_eq!(
            smart_resultado(&[d.clone()], agora).detalhe,
            "X (NVMe): sem aviso de falha; medido agora"
        );

        assert_eq!(idade_da_medicao(None, agora), "sem data da medição");
        assert_eq!(idade_da_medicao(Some(agora - 299), agora), "medido agora");
        assert_eq!(
            idade_da_medicao(Some(agora - 300), agora),
            "medido há 5 min"
        );
        assert_eq!(
            idade_da_medicao(Some(agora - 10 * 60), agora),
            "medido há 10 min"
        );
        assert_eq!(
            idade_da_medicao(Some(agora - 3 * 3600), agora),
            "medido há 3 h"
        );
        assert_eq!(
            idade_da_medicao(Some(agora - 3 * 86_400), agora),
            "medido há 3 dias"
        );
        // relógio que voltou: a medição "do futuro" conta como agora
        assert_eq!(idade_da_medicao(Some(agora + 500), agora), "medido agora");
    }

    #[test]
    fn smart_medicao_velha_pede_atualizacao_so_nos_discos_certos() {
        let agora = 1000 + SMART_FRESCO + 1;
        let mut d = disco(true);
        assert!(medicao_velha(&d, agora));
        assert!(
            !medicao_velha(&d, 1000 + SMART_FRESCO),
            "no limite ainda serve"
        );
        d.atualizado_em = None;
        assert!(medicao_velha(&d, agora));
        d.atualizado_em = Some(1000);

        let sata = SmartDisco {
            nvme: false,
            caminho: format!("{UDISKS_DRIVES}sata"),
            ..d.clone()
        };
        let chamadas = chamadas_de_atualizacao(&[d, sata], agora);
        let texto = |c: &[&str]| -> Vec<String> { c.iter().map(|s| s.to_string()).collect() };
        assert_eq!(
            chamadas,
            vec![
                texto(&[
                    "call",
                    "--system",
                    UDISKS,
                    "/org/freedesktop/UDisks2/drives/X",
                    IFACE_NVME,
                    "SmartUpdate",
                    "a{sv}",
                    "0",
                ]),
                texto(&[
                    "call",
                    "--system",
                    UDISKS,
                    "/org/freedesktop/UDisks2/drives/sata",
                    IFACE_ATA,
                    "SmartUpdate",
                    "a{sv}",
                    "0",
                ]),
            ]
        );
        // caminho fora da forma esperada não é reaproveitado em chamada nenhuma
        let mut ruim = disco(true);
        ruim.caminho = "/org/freedesktop/UDisks2/drives/X y".to_string();
        assert!(!caminho_do_disco_ok(&ruim.caminho));
        ruim.caminho = "/etc/passwd".to_string();
        assert!(!caminho_do_disco_ok(&ruim.caminho));
        assert!(chamadas_de_atualizacao(&[ruim], agora).is_empty());
        assert!(caminho_do_disco_ok(&format!(
            "{UDISKS_DRIVES}SWG256G_412H_ABC"
        )));
    }

    #[test]
    fn smart_pela_fonte_mostra_o_disco_real_e_a_idade() {
        let r = linux(FonteFalsa::default().cmd("busctl", UDISKS_JSON)).rodar("smart");
        assert_eq!(r.nivel, Nivel::Ok, "{}", r.detalhe);
        assert!(
            r.detalhe.starts_with(
                "SWG256G-412H (NVMe): sem aviso de falha; 41 °C; 920 h ligado; medido há "
            ),
            "{}",
            r.detalhe
        );
        // com o disco SATA falhando, a Saúde inteira fica em atenção
        let r = linux(FonteFalsa::default().cmd("busctl", &udisks_ata(true, 308.15))).relatorio();
        assert_eq!(r.geral(), Nivel::Atencao);
        assert!(r.primeiro("smart").unwrap().detalhe.contains("falhando"));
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
    fn firmware_atualizacoes_firmware() {
        let vazio = r#"{"Devices": []}"#;
        assert_eq!(atualizacoes_firmware(vazio), Some(vec![]));
        let com = r#"{"Devices": [
            {"Name": "System Firmware", "Updates": [{"Version": "1.23.4"}]},
            {"Name": "TPM", "Updates": [{"Version": "7"}, {"Version": "8"}]},
            {"Name": "UEFI dbx", "Updates": []}
        ]}"#;
        assert_eq!(
            atualizacoes_firmware(com),
            Some(vec![("System Firmware".into(), 1), ("TPM".into(), 2)])
        );
        assert_eq!(atualizacoes_firmware("não é json"), None);

        let r = linux(FonteFalsa::default().cmd("fwupdmgr", vazio)).rodar("firmware");
        assert_eq!(r.nivel, Nivel::Ok);
        let r = linux(FonteFalsa::default().cmd("fwupdmgr", com)).rodar("firmware");
        assert_eq!(r.nivel, Nivel::Aviso);
        assert!(
            r.detalhe
                .starts_with("3 atualização(ões) de firmware: System Firmware (1), TPM (2)")
                && r.dica.contains("fwupdmgr update"),
            "{}",
            r.detalhe
        );
        // o daemon falhou (código 1, saída vazia): não é "nenhuma atualização", é "não sei"
        let f = FonteFalsa {
            comandos: [(
                "fwupdmgr".to_string(),
                Saida {
                    codigo: 1,
                    ..Saida::ok("")
                },
            )]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        assert_eq!(linux(f).rodar("firmware").nivel, Nivel::Inaplicavel);
        assert_eq!(
            linux(FonteFalsa::default()).rodar("firmware").nivel,
            Nivel::Inaplicavel
        );
    }

    #[test]
    fn drivers_proprietarios() {
        let saida = "== /sys/devices/pci0000:00/0000:00:01.0/0000:01:00.0 ==\nmodalias : pci:v000010DEd0000139B\nvendor   : NVIDIA Corporation\nmodel    : GM107M [GeForce GTX 860M]\ndriver   : nvidia-driver-470 - distro non-free recommended\ndriver   : nvidia-driver-460 - distro non-free\ndriver   : nvidia-driver-450-server - distro non-free\ndriver   : xserver-xorg-video-nouveau - distro free builtin\n\n== /sys/devices/pci0000:00/0000:00:02.0 ==\nmodalias : pci:v00008086d00001916\nvendor   : Intel Corporation\nmodel    : HD Graphics 5500\ndriver   : i915 - distro free builtin\n\n";
        let d = dispositivos_drivers(saida);
        assert_eq!(
            d.len(),
            1,
            "só o dispositivo com driver recomendado que não é builtin conta"
        );
        assert_eq!(d[0].modelo.as_deref(), Some("GM107M [GeForce GTX 860M]"));
        assert_eq!(d[0].recomendado.as_deref(), Some("nvidia-driver-470"));
        assert!(dispositivos_drivers("").is_empty());

        let f = FonteFalsa::default()
            .cmd("ubuntu-drivers", saida)
            .cmd("dpkg-query", "installed\n");
        let r = linux(f).rodar("drivers");
        assert_eq!(r.nivel, Nivel::Ok);
        assert_eq!(
            r.detalhe,
            "driver proprietário instalado: nvidia-driver-470"
        );
        let f = FonteFalsa::default()
            .cmd("ubuntu-drivers", saida)
            .cmd("dpkg-query", "not-installed\n");
        let r = linux(f).rodar("drivers");
        assert_eq!(r.nivel, Nivel::Aviso);
        assert_eq!(
            r.detalhe,
            "driver recomendado não instalado: GM107M [GeForce GTX 860M] (nvidia-driver-470)"
        );
        assert!(r.dica.contains("ubuntu-drivers install"), "{}", r.dica);
        let r = linux(FonteFalsa::default().cmd("ubuntu-drivers", "")).rodar("drivers");
        assert_eq!(r.nivel, Nivel::Ok);
        assert!(
            r.detalhe.contains("nenhum driver proprietário"),
            "{}",
            r.detalhe
        );
        assert_eq!(
            linux(FonteFalsa::default()).rodar("drivers").nivel,
            Nivel::Inaplicavel
        );
    }

    #[test]
    fn firmware_mostra_as_versoes_e_o_pacote_a_versao_instalada() {
        let dispositivos = r#"{"Devices":[
            {"Name":"System Firmware","Version":"0.1.30"},
            {"Name":"UEFI dbx"},
            {"Name":"TPM","Version":"7.63"}]}"#;
        let versoes = versoes_firmware(dispositivos);
        assert_eq!(versoes["System Firmware"], "0.1.30");
        assert_eq!(versoes.get("UEFI dbx"), None, "sem versão não entra");
        assert!(versoes_firmware("não é json").is_empty());
        let atualizacoes = r#"{"Devices": [
            {"Name": "System Firmware", "Updates": [{"Version": "0.1.31"}]},
            {"Name": "TPM", "Updates": [{"Version": "7"}, {"Version": "8"}]},
            {"Name": "UEFI dbx", "Updates": [{"Nome": "sem versão"}]}
        ]}"#;
        assert_eq!(
            atualizacoes_firmware_detalhes(atualizacoes),
            Some(vec![
                ("System Firmware".into(), 1, Some("0.1.31".into())),
                ("TPM".into(), 2, Some("7".into())),
                ("UEFI dbx".into(), 1, None),
            ])
        );
        assert_eq!(
            versoes_firmware(dispositivos).get("System Firmware"),
            Some(&"0.1.30".to_string())
        );
        assert_eq!(atualizacoes_firmware_detalhes("x"), None);
        assert_eq!(
            pacote_instalado_e_versao(&Saida::ok("installed\t580.82.09\n")),
            Some((true, "580.82.09".to_string()))
        );
        assert_eq!(
            pacote_instalado_e_versao(&Saida::ok("not-installed\t")),
            Some((false, String::new()))
        );
        assert_eq!(
            pacote_instalado_e_versao(&Saida {
                expirou: true,
                ..Saida::ok("installed\t1")
            }),
            None
        );
        for c in COMPONENTES_JOGOS {
            assert!(c.desc.len() > 40, "{}", c.nome);
        }
    }

    #[test]
    fn componentes_de_jogos() {
        let s = "gamemode\tinstalled\t1.8.1-2build1\nlibvulkan1:amd64\tinstalled\t1.3.275\nwine\tconfig-files\t9.0\nlibvulkan1:i386\tinstalled\t1.3.275\n";
        let i = pacotes_instalados(s);
        assert!(
            i.contains("gamemode") && i.contains("libvulkan1") && i.contains("libvulkan1:i386")
        );
        assert!(!i.contains("wine"), "config-files não é instalado");
        assert_eq!(
            pacotes_instalados("a\tinstalled\t1b\tinstalled\t2"),
            HashSet::from(["a".to_string()]),
            "um registro por linha; sem a quebra, o segundo nome nem existe"
        );

        // esta máquina: Vulkan e GameMode, sem o resto
        let f = FonteFalsa::default().cmd("dpkg-query", s);
        let r = linux(f).rodar("jogos");
        assert_eq!(r.nivel, Nivel::Info);
        assert_eq!(r.detalhe, "instalados: Vulkan, Vulkan 32 bits (Steam), GameMode; não instalados: MangoHud, GameScope, Wine, Steam");
        assert!(
            r.dica
                .starts_with("`sudo apt install mangohud gamescope wine steam-installer`")
                && r.dica.contains("gamemoderun"),
            "{}",
            r.dica
        );

        let r = linux(FonteFalsa::default().cmd("dpkg-query", "")).rodar("jogos");
        assert_eq!(r.nivel, Nivel::Aviso, "sem Vulkan os jogos não rodam");
        let tudo = "gamemode\tinstalled\t1\nmangohud\tinstalled\t1\ngamescope\tinstalled\t1\nwine64\tinstalled\t1\nsteam-installer\tinstalled\t1\nlibvulkan1\tinstalled\t1\nlibvulkan1:i386\tinstalled\t1\n";
        let r = linux(FonteFalsa::default().cmd("dpkg-query", tudo)).rodar("jogos");
        assert_eq!(r.nivel, Nivel::Ok);
        assert!(r.dica.is_empty());
        assert_eq!(
            linux(FonteFalsa::default()).rodar("jogos").nivel,
            Nivel::Inaplicavel
        );
    }

    const FILAS_OK: &str = "printer EPSON_L3250_Series is idle.  enabled since Fri Dec 11 09:07:45 2026\nprinter HP_LaserJet_M1536dnf_MFP_F5A2FC is idle.  enabled since Fri Dec 11 09:07:50 2026\n";
    const FILAS_PARADA: &str = "printer EPSON_L3250_Series disabled since Fri Dec 11 08:15:02 2026 -\n\tFilter failed\nprinter HP_LaserJet_M1536dnf_MFP_F5A2FC is idle.  enabled since Fri Dec 11 08:14:58 2026\n";

    #[test]
    fn impressao_le_as_filas_do_lpstat() {
        // a linha normal é a saída real desta máquina; a parada segue o fonte do CUPS [hipótese]
        let ok = filas_lpstat(FILAS_OK);
        assert_eq!(ok.len(), 2);
        assert!(ok.iter().all(|f| !f.parada && f.desde.is_none()));
        let filas = com_trabalhos_presos(
            filas_lpstat(FILAS_PARADA),
            "EPSON_L3250_Series-12   joao   2048   Fri Dec 11 08:15:02 2026\n\
             HP_LaserJet_M1536dnf_MFP_F5A2FC-7   maria   1024   Fri Dec 11 08:16:02 2026\n\
             EPSON_L3250_Series-13   ana   512   Fri Dec 11 08:17:02 2026\n",
        );
        assert_eq!(filas[0].nome, "EPSON_L3250_Series");
        assert!(filas[0].parada);
        assert_eq!(filas[0].desde.as_deref(), Some("11 Dec 2026 08:15"));
        assert_eq!(filas[0].presos, 2, "só os da fila parada contam");
        assert!(!filas[1].parada);
        assert_eq!(filas[1].presos, 0, "trabalho em fila rodando não é preso");
        // linhas fora do formato e nomes que parecem opção são ignorados
        assert!(filas_lpstat("").is_empty());
        assert!(filas_lpstat("lpstat: No destinations added.\n").is_empty());
        assert!(filas_lpstat("printer -a disabled since x -\n").is_empty());
        assert_eq!(
            filas_lpstat("printer X\n")[0].nome,
            "X",
            "sem estado informado, a fila não é parada"
        );
        assert_eq!(
            filas_lpstat("printer Y disabled since x -\n")[0]
                .desde
                .as_deref(),
            Some("x")
        );
    }

    #[test]
    fn impressao_so_oferece_o_reparo_quando_ha_fila_parada() {
        let f = || {
            FonteFalsa::default()
                .cmd("lpstat -p", FILAS_OK)
                .cmd("lpstat", "")
        };
        let r = linux(f()).rodar("impressao");
        assert_eq!(r.nivel, Nivel::Ok);
        assert_eq!(r.acao, None);
        assert!(r.detalhe.starts_with(
            "EPSON_L3250_Series, HP_LaserJet_M1536dnf_MFP_F5A2FC com a fila liberada"
        ));

        let f = || {
            FonteFalsa::default().cmd("lpstat -p", FILAS_PARADA).cmd(
                "lpstat -W not-completed -o",
                "EPSON_L3250_Series-12   joao   2048   sex\n",
            )
        };
        let r = linux(f()).rodar("impressao");
        assert_eq!(r.nivel, Nivel::Atencao);
        assert_eq!(r.acao, Some(Acao::DestravarImpressao));
        assert_eq!(
            r.detalhe,
            "EPSON_L3250_Series parada desde 11 Dec 2026 08:15 com 1 trabalho(s) preso(s); nada imprime nessas filas"
        );
        assert!(r.dica.contains("Destravar impressão"));

        // sem CUPS, sem fila, fora do ar: não se aplica, sem reparo
        let r = linux(FonteFalsa::default()).rodar("impressao");
        assert_eq!((r.nivel, r.acao), (Nivel::Inaplicavel, None));
        assert!(r.detalhe.contains("não instalada"));
        let r = linux(FonteFalsa::default().cmd("lpstat", "lpstat: No destinations added.\n"))
            .rodar("impressao");
        assert_eq!(r.nivel, Nivel::Inaplicavel);
        assert!(r.detalhe.contains("nenhuma impressora"));
        let fora = FonteFalsa {
            comandos: Map::from([(
                "lpstat -p".to_string(),
                Saida {
                    codigo: 1,
                    saida: String::new(),
                    erro: "lpstat: Scheduler is not running.".into(),
                    expirou: false,
                },
            )]),
            ..Default::default()
        };
        let r = linux(fora).rodar("impressao");
        assert_eq!((r.nivel, r.acao), (Nivel::Inaplicavel, None));
        assert!(r.detalhe.contains("fora do ar"));
    }

    #[test]
    fn temporarios_aviso_e_limpeza_so_se_grande_ou_sem_a_limpeza_diaria() {
        assert_eq!(tamanho_legivel(0), "0 MB");
        assert_eq!(tamanho_legivel(429_395_075), "429 MB");
        assert_eq!(tamanho_legivel(1_500_000_000), "1.5 GB");
        let com = |bytes: u64, diaria: Option<&str>| {
            let mut f = FonteFalsa {
                tamanhos: [("/tmp".to_string(), bytes)].into_iter().collect(),
                ..Default::default()
            };
            if let Some(estado) = diaria {
                f.comandos.insert(
                    "systemctl is-active systemd-tmpfiles-clean.timer".to_string(),
                    Saida::ok(estado),
                );
            }
            linux(f).rodar("temporarios")
        };
        let r = com(429_000_000, Some("active\n"));
        assert_eq!((r.nivel, r.acao), (Nivel::Ok, None));
        assert!(r.detalhe.starts_with("429 MB em /tmp") && r.detalhe.contains("está ativa"));
        let r = com(2_000_000_000, Some("active\n"));
        assert_eq!(r.nivel, Nivel::Aviso);
        assert_eq!(r.acao, Some(Acao::LimparTemporarios));
        assert!(r.dica.contains("30 dias"));
        // limpeza diária desativada: aviso sempre; o reparo só se há o que limpar
        let r = com(10, Some("inactive\n"));
        assert_eq!((r.nivel, r.acao), (Nivel::Aviso, None));
        assert!(r.dica.contains("systemd-tmpfiles-clean.timer"));
        let r = com(2_000_000_000, Some("inactive\n"));
        assert_eq!(r.acao, Some(Acao::LimparTemporarios));
        // sem resposta do systemctl não se afirma nem que está ativa nem que está desativada
        let r = com(2_000_000_000, None);
        assert_eq!(
            (r.nivel, r.acao),
            (Nivel::Aviso, Some(Acao::LimparTemporarios))
        );
        assert!(r.detalhe.contains("não deu para saber") && !r.detalhe.contains("desativada"));
        let r = com(10, None);
        assert_eq!((r.nivel, r.acao), (Nivel::Info, None));
    }

    #[test]
    fn reparos_da_saude_sao_oferecidos_so_quando_ha_o_que_fazer() {
        // cache do apt: o reparo aparece a partir de 100 MB (o nível continua o de antes)
        let com = |apt: u64| {
            linux(FonteFalsa {
                tamanhos: [("/var/cache/apt/archives".to_string(), apt)]
                    .into_iter()
                    .collect(),
                ..Default::default()
            })
            .rodar("cache")
        };
        let r = com(50_000_000);
        assert_eq!((r.nivel, r.acao, r.dica.as_str()), (Nivel::Info, None, ""));
        let r = com(131_500_000);
        assert_eq!(r.nivel, Nivel::Info);
        assert_eq!(r.acao, Some(Acao::LimparCachePacotes));
        assert!(r.dica.contains("Limpar cache do apt") && !r.dica.contains("pkexec"));
        let r = com(1_500_000_000);
        assert_eq!(r.nivel, Nivel::Aviso);

        // DNS que responde: sem reparo, mesmo com o resolved ativo
        let f = FonteFalsa::default().cmd("systemctl is-active systemd-resolved", "active\n");
        let r = linux(f).rodar("dns");
        // a resolução real depende da rede; nos dois casos o reparo só aparece se não está OK
        assert_eq!(
            r.acao,
            (r.nivel != Nivel::Ok).then_some(Acao::LimparDns),
            "{}",
            r.detalhe
        );
        if r.nivel != Nivel::Ok {
            assert!(r.dica.contains("Limpar cache DNS"));
        }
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
