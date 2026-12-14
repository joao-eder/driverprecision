//! Saúde do PC: as regras de avaliação e o catálogo de reparos, copiados do
//! `driverprecision_saude.py` da v1.6.1.
//!
//! `diagnostico()` (PowerShell) e `executar()` (os reparos) ficam em `dp-platform`, atrás da trait
//! `Sistema`. Aqui ficam o script de leitura, `avaliar` — que transforma o JSON do Windows em itens
//! com situação e dica —, o texto dos sete reparos e as funções puras de saída.

use serde_json::Value;

use crate::windows::otimizacao::Ambiente;

/// A situação de um item da tela Saúde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Situacao {
    Ok,
    Atencao,
    Problema,
    Info,
}

impl Situacao {
    pub fn texto(self) -> &'static str {
        match self {
            Situacao::Ok => "OK",
            Situacao::Atencao => "ATENÇÃO",
            Situacao::Problema => "PROBLEMA",
            Situacao::Info => "INFO",
        }
    }
}

/// Um item da tela Saúde do PC, já com situação e dica.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub grupo: &'static str,
    pub id: String,
    pub nome: String,
    pub status: Situacao,
    pub detalhe: String,
    pub dica: String,
    pub reparo: Option<&'static str>,
    pub ajuste: Option<&'static str>,
}

/// O script de leitura (só leitura) que o Python chama de `PS_DIAG`.
pub const PS_DIAG: &str = r#"
$ErrorActionPreference='SilentlyContinue'
$o=[ordered]@{}
$cs=Get-CimInstance Win32_ComputerSystem; $os=Get-CimInstance Win32_OperatingSystem
$o.ram_gb=[math]::Round($cs.TotalPhysicalMemory/1GB,1)
$bi=Get-CimInstance Win32_BIOS
$o.bios_versao=[string]$bi.SMBIOSBIOSVersion; $o.bios_fabricante=[string]$bi.Manufacturer
if($bi.ReleaseDate){ $o.bios_data=$bi.ReleaseDate.ToString('yyyy-MM-dd') }
$o.pc_fabricante=[string]$cs.Manufacturer; $o.pc_modelo=[string]$cs.Model
$o.ram_livre_gb=[math]::Round($os.FreePhysicalMemory/1MB,1)
$o.uptime_h=[math]::Round(((Get-Date)-$os.LastBootUpTime).TotalHours,1)
$o.pagefile_auto=[bool]$cs.AutomaticManagedPagefile
$o.notebook=[bool](Get-CimInstance Win32_Battery)
$c=Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$env:SystemDrive'"
$o.c_livre_gb=[math]::Round($c.FreeSpace/1GB,1); $o.c_total_gb=[math]::Round($c.Size/1GB,1)
$o.discos=@(Get-PhysicalDisk | ForEach-Object { [pscustomobject]@{nome=$_.FriendlyName; saude=[string]$_.HealthStatus} })
$o.antivirus=@(Get-CimInstance -Namespace root/SecurityCenter2 -ClassName AntiVirusProduct | ForEach-Object {
  [pscustomobject]@{nome=$_.displayName; estado=[int64]$_.productState} })
$mp=Get-MpComputerStatus
if($mp){ $o.defender_rt=[bool]$mp.RealTimeProtectionEnabled; $o.defender_assin_dias=[int]$mp.AntivirusSignatureAge }
$o.firewall=@(Get-NetFirewallProfile | ForEach-Object { [pscustomobject]@{perfil=[string]$_.Name; ligado=[bool]$_.Enabled} })
$hf=Get-HotFix | Where-Object { $_.InstalledOn } | Sort-Object InstalledOn -Descending | Select-Object -First 1
if($hf){ $o.update_dias=[int]((Get-Date)-$hf.InstalledOn).TotalDays }
$bl=Get-BitLockerVolume -MountPoint $env:SystemDrive
if($bl){ $o.bitlocker=[string]$bl.ProtectionStatus }
try { $o.secureboot=[bool](Confirm-SecureBootUEFI) } catch { }
$t=Get-Tpm; if($t){ $o.tpm=[bool]($t.TpmPresent -and $t.TpmReady) }
$o.uac=(Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System).EnableLUA
$f=Get-WindowsOptionalFeature -Online -FeatureName SMB1Protocol; if($f){ $o.smb1=[string]$f.State }
$rc=Get-CimInstance -Namespace root/default -ClassName SystemRestoreConfig
if($rc){ $o.restauracao_ligada=([int]$rc.RPSessionInterval -eq 1) }
$rp=Get-ComputerRestorePoint | Select-Object -Last 1
if($rp){ $o.restauracao_dias=[int]((Get-Date)-[Management.ManagementDateTimeConverter]::ToDateTime($rp.CreationTime)).TotalDays }
$o.redes=@(Get-NetConnectionProfile | ForEach-Object { [pscustomobject]@{nome=[string]$_.Name; categoria=[string]$_.NetworkCategory
  internet=[string]$_.IPv4Connectivity} })
$o.spooler=[string](Get-Service Spooler).Status
$o.office_plataforma=[string](Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Office\ClickToRun\Configuration).Platform
$o.inicializacao=@(Get-CimInstance Win32_StartupCommand | ForEach-Object { [string]$_.Name } | Sort-Object -Unique)
$o | ConvertTo-Json -Depth 4 -Compress
"#;

/// Um reparo da tela Saúde (o texto que o botão mostra).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reparo {
    pub id: &'static str,
    pub nome: &'static str,
    pub tempo: &'static str,
    pub reboot: bool,
    pub desc: &'static str,
}

/// Os sete reparos, na ordem do Python.
pub const REPAROS: [Reparo; 7] = [
    Reparo {
        id: "dns",
        nome: "Limpar DNS",
        tempo: "segundos",
        reboot: false,
        desc: "Site ou sistema interno que 'não abre' mas abre no celular: costuma ser endereço velho guardado no PC.",
    },
    Reparo {
        id: "spooler",
        nome: "Destravar impressão",
        tempo: "segundos",
        reboot: false,
        desc: "Para o serviço de impressão, apaga a fila travada (documentos presos) e liga de novo.",
    },
    Reparo {
        id: "temp",
        nome: "Limpar temporários",
        tempo: "até 1 minuto",
        reboot: false,
        desc: "Apaga arquivos temporários com mais de 1 dia, do usuário e do Windows. Não mexe em documentos, downloads ou senhas.",
    },
    Reparo {
        id: "chkdsk",
        nome: "Verificar disco",
        tempo: "1 a 5 minutos",
        reboot: false,
        desc: "Procura erros no sistema de arquivos sem interromper o uso (chkdsk /scan).",
    },
    Reparo {
        id: "sfc",
        nome: "Reparar sistema",
        tempo: "10 a 30 minutos",
        reboot: true,
        desc: "Confere todos os arquivos do Windows e troca os corrompidos por cópias boas (sfc /scannow).",
    },
    Reparo {
        id: "dism",
        nome: "Reparar imagem",
        tempo: "10 a 40 minutos, precisa de internet",
        reboot: true,
        desc: "Conserta a base que o SFC usa para reparar, baixando peças do Windows Update (DISM /RestoreHealth). Use se o SFC disser que não conseguiu reparar tudo.",
    },
    Reparo {
        id: "rede_reset",
        nome: "Redefinir rede",
        tempo: "segundos + reiniciar",
        reboot: true,
        desc: "Último recurso para internet que não volta: refaz as configurações de rede do Windows (Winsock e TCP/IP). Senhas de Wi-Fi ficam. Algumas VPNs podem precisar ser reinstaladas.",
    },
];

/// O reparo de um id, como o `REP_ID` do Python.
pub fn reparo(id: &str) -> Option<&'static Reparo> {
    REPAROS.iter().find(|r| r.id == id)
}

// --------------------------------------------------------------------------- avaliação

fn campo<'a>(d: &'a Value, chave: &str) -> Option<&'a Value> {
    match d.get(chave) {
        None | Some(Value::Null) => None,
        Some(v) => Some(v),
    }
}

fn numero(d: &Value, chave: &str) -> Option<f64> {
    campo(d, chave).and_then(Value::as_f64)
}

fn inteiro(d: &Value, chave: &str) -> Option<i64> {
    campo(d, chave).and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_f64().map(|n| n as i64))
            .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
    })
}

fn texto<'a>(d: &'a Value, chave: &str) -> Option<&'a str> {
    campo(d, chave).and_then(Value::as_str)
}

fn booleano(d: &Value, chave: &str) -> Option<bool> {
    campo(d, chave).and_then(|v| match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => Some(n.as_f64().unwrap_or(0.0) != 0.0),
        Value::String(s) => Some(!s.is_empty()),
        _ => None,
    })
}

/// `_lista`: um valor sozinho vira lista de um; `None` vira lista vazia.
fn lista<'a>(d: &'a Value, chave: &str) -> Vec<&'a Value> {
    match campo(d, chave) {
        None => Vec::new(),
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v) => vec![v],
    }
}

fn texto_do_campo<'a>(v: &'a Value, chave: &str) -> Option<&'a str> {
    match v.get(chave) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

fn numero_do_campo(v: &Value, chave: &str) -> Option<f64> {
    v.get(chave).and_then(|x| {
        x.as_f64()
            .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
    })
}

/// `avaliar`: os itens da tela Saúde, já com situação e dica. Pura: não lê a máquina.
pub fn avaliar(d: &Value, amb: Option<&Ambiente>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();

    // ------------------------------------------------ Segurança
    let g = "Segurança";
    let avs = lista(d, "antivirus");
    let ativos: Vec<&str> = avs
        .iter()
        .filter(|a| {
            let estado = numero_do_campo(a, "estado").unwrap_or(0.0) as i64;
            (estado >> 12) & 0xF == 1
        })
        .filter_map(|a| texto_do_campo(a, "nome"))
        .collect();
    if !ativos.is_empty() {
        out.push(item(
            g,
            "antivirus",
            "Antivírus",
            Situacao::Ok,
            format!("{} ativo", ativos.join(", ")),
            "",
            None,
            None,
        ));
    } else if booleano(d, "defender_rt") == Some(true) {
        out.push(item(
            g,
            "antivirus",
            "Antivírus",
            Situacao::Ok,
            "Microsoft Defender com proteção em tempo real".to_string(),
            "",
            None,
            None,
        ));
    } else if !avs.is_empty() || campo(d, "defender_rt").is_some() {
        out.push(item(
            g,
            "antivirus",
            "Antivírus",
            Situacao::Problema,
            "nenhum antivírus com proteção em tempo real ligada".to_string(),
            "Abra Segurança do Windows > Proteção contra vírus e ameaças e ligue a proteção em tempo real.",
            None,
            None,
        ));
    } else {
        out.push(item(
            g,
            "antivirus",
            "Antivírus",
            Situacao::Info,
            "não foi possível ler o estado do antivírus".to_string(),
            "",
            None,
            None,
        ));
    }
    if booleano(d, "defender_rt") == Some(true) {
        if let Some(dias) = inteiro(d, "defender_assin_dias") {
            let ok = dias <= 3;
            out.push(item(
                g,
                "assinaturas",
                "Vacinas do Defender",
                if ok { Situacao::Ok } else { Situacao::Atencao },
                format!("atualizadas há {dias} dia(s)"),
                if ok {
                    ""
                } else {
                    "Rode o Windows Update: o antivírus está sem as vacinas recentes."
                },
                None,
                None,
            ));
        }
    }
    let fw = lista(d, "firewall");
    let off: Vec<&str> = fw
        .iter()
        // `not f.get("ligado")`: ausente ou falso conta como desligado.
        .filter(|f| booleano(f, "ligado") != Some(true))
        .filter_map(|f| texto_do_campo(f, "perfil"))
        .collect();
    if !fw.is_empty() {
        let desligado = !off.is_empty();
        out.push(item(
            g,
            "firewall",
            "Firewall",
            if desligado {
                Situacao::Problema
            } else {
                Situacao::Ok
            },
            if desligado {
                format!("desligado em: {}", off.join(", "))
            } else {
                "ligado em todas as redes".to_string()
            },
            if desligado {
                "Ligue em Segurança do Windows > Firewall e proteção de rede."
            } else {
                ""
            },
            None,
            None,
        ));
    }
    match inteiro(d, "update_dias") {
        None => out.push(item(
            g,
            "update",
            "Atualizações do Windows",
            Situacao::Info,
            "data da última atualização indisponível".to_string(),
            "",
            None,
            None,
        )),
        Some(up) => {
            let st = if up <= 40 {
                Situacao::Ok
            } else if up <= 90 {
                Situacao::Atencao
            } else {
                Situacao::Problema
            };
            out.push(item(
                g,
                "update",
                "Atualizações do Windows",
                st,
                format!("última instalada há {up} dia(s)"),
                if st == Situacao::Ok {
                    ""
                } else {
                    "Abra Configurações > Windows Update e instale o que estiver pendente. PC sem atualização é a principal porta de entrada de vírus e golpes."
                },
                None,
                None,
            ));
        }
    }
    if let Some(uac) = inteiro(d, "uac") {
        let ligado = uac == 1;
        out.push(item(
            g,
            "uac",
            "Controle de Conta (UAC)",
            if ligado {
                Situacao::Ok
            } else {
                Situacao::Problema
            },
            if ligado {
                "ligado".to_string()
            } else {
                "desligado: qualquer programa ganha acesso total ao PC".to_string()
            },
            if ligado {
                ""
            } else {
                "Ligue em Painel de Controle > Contas de Usuário > Alterar configurações de Controle de Conta."
            },
            None,
            None,
        ));
    }
    if let Some(smb1) = texto(d, "smb1").filter(|s| !s.is_empty()) {
        let ligado = smb1 == "Enabled";
        out.push(item(
            g,
            "smb1",
            "SMB1 (rede antiga)",
            if ligado {
                Situacao::Atencao
            } else {
                Situacao::Ok
            },
            if ligado {
                "ligado".to_string()
            } else {
                "desligado".to_string()
            },
            if ligado {
                "Usado pelo WannaCry. Desligue em Escritório > Segurança, a não ser que um NAS ou impressora antigos dependam dele."
            } else {
                ""
            },
            None,
            if ligado { Some("smb1_off") } else { None },
        ));
    }
    match texto(d, "bitlocker") {
        Some("On") => out.push(item(
            g,
            "bitlocker",
            "BitLocker (criptografia)",
            Situacao::Ok,
            "ligada".to_string(),
            "Guarde a chave de recuperação (conta Microsoft ou impressa): sem ela, uma troca de placa-mãe trava o acesso aos dados.",
            None,
            None,
        )),
        Some(_) => {
            let notebook = booleano(d, "notebook") == Some(true);
            out.push(item(
                g,
                "bitlocker",
                "BitLocker (criptografia)",
                if notebook {
                    Situacao::Atencao
                } else {
                    Situacao::Info
                },
                "desligada".to_string(),
                if notebook {
                    "Em notebook, ligue: se ele for roubado, os arquivos ficam ilegíveis. Painel de Controle > Criptografia de Unidade de Disco BitLocker."
                } else {
                    ""
                },
                None,
                None,
            ));
        }
        None => out.push(item(
            g,
            "bitlocker",
            "BitLocker (criptografia)",
            Situacao::Info,
            "não disponível nesta edição do Windows".to_string(),
            "",
            None,
            None,
        )),
    }
    let secureboot = booleano(d, "secureboot");
    let tpm = booleano(d, "tpm");
    if secureboot.is_some() || tpm.is_some() {
        let mut partes = Vec::new();
        if let Some(v) = secureboot {
            partes.push(format!(
                "Inicialização Segura {}",
                if v { "ligada" } else { "desligada" }
            ));
        }
        if let Some(v) = tpm {
            partes.push(format!("TPM {}", if v { "pronto" } else { "indisponível" }));
        }
        let bom = secureboot != Some(false) && tpm != Some(false);
        out.push(item(
            g,
            "firmware",
            "Proteção na inicialização",
            if bom { Situacao::Ok } else { Situacao::Info },
            partes.join(", "),
            if bom {
                ""
            } else {
                "Inicialização Segura e TPM se ligam no setup (BIOS/UEFI) do PC; exigidos pelo Windows 11."
            },
            None,
            None,
        ));
    }

    // ------------------------------------------------ BIOS (só a versão instalada)
    if let Some(versao) = texto(d, "bios_versao").filter(|s| !s.is_empty()) {
        let pc = [texto(d, "pc_fabricante"), texto(d, "pc_modelo")]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let pc = if pc.trim().is_empty() {
            "do seu PC"
        } else {
            pc.as_str()
        };
        let detalhe = [
            Some(versao),
            texto(d, "bios_fabricante"),
            texto(d, "bios_data"),
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        out.push(item(
            "Sistema",
            "bios",
            "BIOS/UEFI instalada",
            Situacao::Info,
            detalhe,
            &format!(
                "O DriverPrecision não verifica, não baixa e não instala BIOS. Para saber se há versão nova, procure a página de suporte do modelo ({pc}) no site oficial do fabricante e compare com a versão acima. Se for atualizar, use só o site oficial e deixe o notebook no carregador."
            ),
            None,
            None,
        ));
    }

    // ------------------------------------------------ Integridade
    let g = "Integridade do sistema";
    match booleano(d, "restauracao_ligada") {
        Some(false) => out.push(item(
            g,
            "restauracao",
            "Pontos de restauração",
            Situacao::Atencao,
            "Proteção do sistema desligada".to_string(),
            "Sugestão: ligue em Painel de Controle > Sistema > Proteção do sistema (disco C: > Configurar > Ativar). É o 'voltar no tempo' quando uma atualização ou programa estraga o Windows. O DriverPrecision não muda isso.",
            None,
            None,
        )),
        Some(true) => {
            let rd = inteiro(d, "restauracao_dias");
            let ok = rd.is_some_and(|d| d <= 30);
            out.push(item(
                g,
                "restauracao",
                "Pontos de restauração",
                if ok { Situacao::Ok } else { Situacao::Info },
                match rd {
                    Some(rd) => format!("último criado há {rd} dia(s)"),
                    None => "ligada, nenhum ponto criado ainda".to_string(),
                },
                if ok {
                    ""
                } else {
                    "O Windows cria pontos sozinho antes de atualizações; este programa cria antes de cada instalação."
                },
                None,
                None,
            ));
        }
        None => {}
    }
    for disco in lista(d, "discos") {
        let saude = texto_do_campo(disco, "saude").unwrap_or("");
        let nome = texto_do_campo(disco, "nome").unwrap_or("");
        let st = match saude {
            "Healthy" => Situacao::Ok,
            "Unhealthy" | "Warning" => Situacao::Problema,
            _ => Situacao::Info,
        };
        let nome_disco = if nome.is_empty() {
            "Disco".to_string()
        } else {
            format!("Disco {nome}")
        };
        out.push(item(
            g,
            &format!("disco_{}", if nome.is_empty() { "?" } else { nome }),
            &nome_disco,
            st,
            match saude {
                "Healthy" => "saudável".to_string(),
                "Warning" => "com alerta (SMART)".to_string(),
                "Unhealthy" => "com falha".to_string(),
                "" => "desconhecido".to_string(),
                s => s.to_string(),
            },
            match saude {
                "Healthy" => "",
                "Unhealthy" | "Warning" => {
                    "Faça backup dos arquivos importantes AGORA e troque o disco."
                }
                _ => "",
            },
            None,
            None,
        ));
    }
    if let (Some(livre), Some(total)) = (numero(d, "c_livre_gb"), numero(d, "c_total_gb")) {
        if total != 0.0 {
            let pct = livre / total * 100.0;
            let st = if pct >= 15.0 {
                Situacao::Ok
            } else if pct >= 8.0 {
                Situacao::Atencao
            } else {
                Situacao::Problema
            };
            out.push(item(
                g,
                "espaco",
                "Espaço livre no disco C:",
                st,
                format!("{livre:.0} GB livres de {total:.0} GB ({pct:.0}%)"),
                if st == Situacao::Ok {
                    ""
                } else {
                    "Com pouco espaço, o Windows não consegue se atualizar e fica lento. Use 'Limpar temporários' e apague downloads antigos."
                },
                if st == Situacao::Ok { None } else { Some("temp") },
                None,
            ));
        }
    }
    out.push(item(
        g,
        "arquivos_sistema",
        "Arquivos do sistema",
        Situacao::Info,
        "verificação demora (10 a 30 min)".to_string(),
        "Se o Windows trava, dá tela azul ou programas fecham sem motivo, rode 'Reparar sistema' e depois 'Reparar imagem'.",
        Some("sfc"),
        None,
    ));

    // ------------------------------------------------ Memória e desempenho
    let g = "Memória e desempenho";
    if let Some(ram) = numero(d, "ram_gb").filter(|v| *v != 0.0) {
        let livre = numero(d, "ram_livre_gb").unwrap_or(0.0);
        let uso = (1.0 - livre / ram) * 100.0;
        let st = if ram >= 15.0 {
            Situacao::Ok
        } else if ram >= 7.5 {
            Situacao::Atencao
        } else {
            Situacao::Problema
        };
        out.push(item(
            g,
            "ram",
            "Memória RAM",
            st,
            format!("{ram:.0} GB, {uso:.0}% em uso agora"),
            if st == Situacao::Ok {
                ""
            } else {
                "Para muitas abas e planilhas, 8 GB é o mínimo e 16 GB o confortável. Memória é a melhoria mais barata para esse uso."
            },
            None,
            None,
        ));
    }
    if let Some(up) = numero(d, "uptime_h") {
        let dias = up / 24.0;
        let ok = dias < 7.0;
        out.push(item(
            g,
            "uptime",
            "Tempo ligado sem reiniciar",
            if ok { Situacao::Ok } else { Situacao::Atencao },
            if dias >= 1.0 {
                format!("{dias:.0} dia(s)")
            } else {
                format!("{up:.0} hora(s)")
            },
            if ok {
                ""
            } else {
                "Reinicie (não só desligue): libera memória presa e conclui atualizações pendentes."
            },
            None,
            None,
        ));
    }
    if booleano(d, "pagefile_auto") == Some(false) {
        out.push(item(
            g,
            "pagefile",
            "Arquivo de paginação",
            Situacao::Atencao,
            "configurado manualmente".to_string(),
            "Tamanho fixo ou desligado faz o navegador mostrar 'Sem memória'. Corrija em Escritório > Memória.",
            None,
            Some("pagefile"),
        ));
    }
    let ini = lista(d, "inicializacao");
    if !ini.is_empty() {
        let nomes: Vec<&str> = ini.iter().filter_map(|v| v.as_str()).collect();
        let ok = nomes.len() <= 10;
        let mostrados = nomes.iter().take(8).copied().collect::<Vec<_>>().join(", ");
        out.push(item(
            g,
            "inicializacao",
            "Programas que abrem com o Windows",
            if ok { Situacao::Ok } else { Situacao::Atencao },
            format!(
                "{}: {}{}",
                nomes.len(),
                mostrados,
                if nomes.len() > 8 { "..." } else { "" }
            ),
            if ok {
                ""
            } else {
                "Desative os que você não usa todo dia em Gerenciador de Tarefas > Aplicativos de inicialização."
            },
            None,
            None,
        ));
    }
    if let Some(plat) = texto(d, "office_plataforma").filter(|s| !s.is_empty()) {
        let x64 = plat.to_lowercase() == "x64";
        out.push(item(
            g,
            "office_bits",
            "Microsoft Office",
            if x64 { Situacao::Ok } else { Situacao::Atencao },
            if x64 {
                "64 bits".to_string()
            } else {
                "32 bits".to_string()
            },
            if x64 {
                ""
            } else {
                "Excel 32 bits usa no máximo 2 GB de memória: planilhas grandes travam ou dão 'Sem recursos'. Reinstale o Office na versão 64 bits (portal da Microsoft 365)."
            },
            None,
            None,
        ));
    }

    // ------------------------------------------------ Rede
    let g = "Rede";
    for r in lista(d, "redes") {
        let cat = texto_do_campo(r, "categoria").unwrap_or("");
        let nome = texto_do_campo(r, "nome").unwrap_or("rede");
        let net = texto_do_campo(r, "internet").unwrap_or("") == "Internet";
        let id = format!("rede_{nome}");
        let titulo = format!("Conexão '{nome}'");
        if cat == "Public" {
            out.push(item(
                g,
                &id,
                &titulo,
                Situacao::Info,
                format!(
                    "rede Pública{}",
                    if net { ", com internet" } else { ", sem internet" }
                ),
                "Em rede Pública o Windows esconde este PC e não mostra pastas nem impressoras da rede. Se esta é a rede do escritório ou de casa, mude para Particular em Configurações > Rede e Internet > propriedades da conexão.",
                None,
                None,
            ));
        } else {
            let categoria = match cat {
                "Private" => "Particular",
                "DomainAuthenticated" => "Domínio da empresa",
                outra => outra,
            };
            out.push(item(
                g,
                &id,
                &titulo,
                if net { Situacao::Ok } else { Situacao::Atencao },
                format!(
                    "{categoria}{}",
                    if net {
                        ", com internet"
                    } else {
                        ", sem internet"
                    }
                ),
                if net {
                    ""
                } else {
                    "Sem internet: tente 'Limpar DNS'; se continuar, 'Redefinir rede'."
                },
                if net { None } else { Some("dns") },
                None,
            ));
        }
    }
    if let Some(sp) = texto(d, "spooler").filter(|s| !s.is_empty()) {
        let ok = sp == "Running";
        out.push(item(
            g,
            "spooler",
            "Serviço de impressão",
            if ok { Situacao::Ok } else { Situacao::Problema },
            if ok {
                "funcionando".to_string()
            } else {
                "parado: nada imprime".to_string()
            },
            if ok {
                ""
            } else {
                "Use 'Destravar impressão'."
            },
            if ok { None } else { Some("spooler") },
            None,
        ));
    }

    // ------------------------------------------------ Ambiente
    if let Some(amb) = amb.filter(|a| a.gerenciado) {
        out.push(item(
            "Empresa",
            "ambiente",
            "PC gerenciado pela empresa",
            Situacao::Info,
            amb.descricao.clone(),
            "Ajustes que a TI controla (políticas, serviços, segurança) ficam bloqueados nas telas de ajustes, para o programa não brigar com a configuração da empresa.",
            None,
            None,
        ));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn item(
    grupo: &'static str,
    id: &str,
    nome: &str,
    status: Situacao,
    detalhe: impl Into<String>,
    dica: &str,
    reparo: Option<&'static str>,
    ajuste: Option<&'static str>,
) -> Item {
    Item {
        grupo,
        id: id.to_string(),
        nome: nome.to_string(),
        status,
        detalhe: detalhe.into(),
        dica: dica.to_string(),
        reparo,
        ajuste,
    }
}

// --------------------------------------------------------------------------- saída dos reparos

/// `_ultima_frase`: a última linha útil, sem barras de progresso como `[==== 59.1% ]`.
pub fn ultima_frase(saida: &str) -> String {
    let linhas: Vec<String> = saida
        .replace('\r', "\n")
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.contains('%') && !l.chars().all(|c| "=[]-. ".contains(c)))
        .collect();
    linhas
        .last()
        .map(|l| l.chars().take(300).collect())
        .unwrap_or_default()
}

/// `_SFC_NAO_CORRIGIU`: o SFC devolve 0 mesmo quando não conseguiu reparar.
pub fn sfc_nao_corrigiu(saida: &str) -> bool {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(
            r"(?i)could not (repair|fix)|cannot repair|unable to (repair|fix)|n[aã]o (foi|conseguiu|p[eô]de) (reparar|corrigir)",
        )
        .expect("regex do SFC")
    });
    re.is_match(saida)
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn situacao(itens: &[Item], id: &str) -> Situacao {
        itens.iter().find(|i| i.id == id).unwrap().status
    }

    #[test]
    fn avaliacao_completa_como_o_teste_do_python() {
        let d = json!({
            "ram_gb": 7.8,
            "ram_livre_gb": 1,
            "uptime_h": 300,
            "pagefile_auto": false,
            "notebook": true,
            "c_livre_gb": 10,
            "c_total_gb": 240,
            "discos": {"nome": "SSD", "saude": "Warning"},
            "antivirus": [{"nome": "Windows Defender", "estado": 397568}],
            "defender_rt": true,
            "defender_assin_dias": 9,
            "firewall": [{"perfil": "Public", "ligado": false}, {"perfil": "Private", "ligado": true}],
            "update_dias": 120,
            "bitlocker": "Off",
            "uac": 0,
            "smb1": "Enabled",
            "restauracao_ligada": false,
            "redes": {"nome": "Wi-Fi", "categoria": "Public", "internet": "Internet"},
            "spooler": "Stopped",
            "office_plataforma": "x86",
            "inicializacao": (0..14).map(|i| i.to_string()).collect::<Vec<_>>(),
            "bios_versao": "M1502IA.312",
            "bios_fabricante": "American Megatrends International, LLC.",
            "bios_data": "2025-05-10",
            "pc_fabricante": "ASUSTeK COMPUTER INC.",
            "pc_modelo": "Vivobook M1502IA",
            "restauracao_dias": 100
        });
        let amb = Ambiente {
            dominio: true,
            entra: false,
            mdm: false,
            nome_dominio: "EMPRESA".to_string(),
            gerenciado: true,
            descricao: "Intune/MDM".to_string(),
        };
        let it = avaliar(&d, Some(&amb));
        let b = it.iter().find(|i| i.id == "bios").unwrap();
        assert_eq!(b.status, Situacao::Info);
        assert!(b.detalhe.contains("M1502IA.312"));
        assert!(b.dica.contains("não verifica, não baixa e não instala"));
        let esperado = [
            ("antivirus", Situacao::Ok),
            ("assinaturas", Situacao::Atencao),
            ("firewall", Situacao::Problema),
            ("update", Situacao::Problema),
            ("uac", Situacao::Problema),
            ("smb1", Situacao::Atencao),
            ("bitlocker", Situacao::Atencao),
            ("restauracao", Situacao::Atencao),
            ("disco_SSD", Situacao::Problema),
            ("espaco", Situacao::Problema),
            ("ram", Situacao::Atencao),
            ("uptime", Situacao::Atencao),
            ("pagefile", Situacao::Atencao),
            ("inicializacao", Situacao::Atencao),
            ("office_bits", Situacao::Atencao),
            ("spooler", Situacao::Problema),
            ("rede_Wi-Fi", Situacao::Info),
            ("ambiente", Situacao::Info),
        ];
        for (id, st) in esperado {
            assert_eq!(situacao(&it, id), st, "{id}");
        }
        let spooler = it.iter().find(|i| i.id == "spooler").unwrap();
        assert_eq!(spooler.reparo, Some("spooler"));
        let smb1 = it.iter().find(|i| i.id == "smb1").unwrap();
        assert_eq!(smb1.ajuste, Some("smb1_off"));
        for i in &it {
            if let Some(ajuste) = i.ajuste {
                assert!(
                    crate::windows::otimizacao::por_id(ajuste).is_some(),
                    "{ajuste}"
                );
            }
            if let Some(rid) = i.reparo {
                assert!(reparo(rid).is_some(), "{rid}");
            }
        }
    }

    #[test]
    fn pc_saudavel_e_dados_faltando() {
        let d = json!({
            "ram_gb": 16,
            "ram_livre_gb": 8,
            "uptime_h": 20,
            "pagefile_auto": true,
            "c_livre_gb": 200,
            "c_total_gb": 500,
            "discos": [{"nome": "NVMe", "saude": "Healthy"}],
            "antivirus": [],
            "defender_rt": true,
            "defender_assin_dias": 0,
            "firewall": [{"perfil": "Domain", "ligado": true}],
            "update_dias": 5,
            "bitlocker": "On",
            "uac": 1,
            "smb1": "Disabled",
            "restauracao_ligada": true,
            "restauracao_dias": 2,
            "spooler": "Running",
            "office_plataforma": "x64"
        });
        let it = avaliar(&d, None);
        let ruins: Vec<&str> = it
            .iter()
            .filter(|i| matches!(i.status, Situacao::Problema | Situacao::Atencao))
            .map(|i| i.id.as_str())
            .collect();
        assert!(ruins.is_empty(), "{ruins:?}");
        // Sem dados nenhum não quebra (Windows sem os cmdlets).
        assert!(!avaliar(&json!({}), None).is_empty());
    }

    #[test]
    fn firewall_sem_ligado_conta_como_desligado() {
        let d = json!({
            "firewall": [
                {"perfil": "Public"},
                {"perfil": "Private", "ligado": false},
                {"perfil": "Domain", "ligado": true},
            ]
        });
        let it = avaliar(&d, None);
        let fw = it.iter().find(|i| i.id == "firewall").unwrap();
        assert_eq!(fw.status, Situacao::Problema);
        assert_eq!(fw.detalhe, "desligado em: Public, Private");
    }

    #[test]
    fn ultima_frase_ignora_barras_de_progresso() {
        let sfc = "Beginning verification phase.\r\nVerification 99% complete.\r\n\r\nWindows Resource Protection found corrupt files and successfully repaired them.\r\n";
        assert_eq!(
            ultima_frase(sfc),
            "Windows Resource Protection found corrupt files and successfully repaired them."
        );
        let dism = "[==========================62.3%====       ]\r\n[==========================100.0%==========================]\r\nThe operation completed successfully.\r\n";
        assert_eq!(ultima_frase(dism), "The operation completed successfully.");
        assert_eq!(ultima_frase("   \n[]-. "), "");
    }

    #[test]
    fn sfc_reconhece_que_nao_conseguiu_reparar() {
        assert!(sfc_nao_corrigiu(
            "Windows Resource Protection found corrupt files but was unable to fix some of them."
        ));
        assert!(sfc_nao_corrigiu(
            "O Windows não conseguiu reparar alguns arquivos."
        ));
        assert!(!sfc_nao_corrigiu(
            "Windows Resource Protection found corrupt files and successfully repaired them."
        ));
    }

    #[test]
    fn script_de_diagnostico_copia_o_python_sem_aspas_escapadas() {
        // A linha do disco tem aspas retas no script do Python; uma barra invertida antes delas
        // faria o `-Filter` chegar errado ao PowerShell.
        assert!(PS_DIAG.contains(r#"-Filter "DeviceID='$env:SystemDrive'""#));
        assert!(!PS_DIAG.contains(r#"\""#));
    }

    #[test]
    fn reparos_tem_os_sete_do_python() {
        assert_eq!(REPAROS.len(), 7);
        for r in &REPAROS {
            assert!(!r.nome.is_empty() && !r.tempo.is_empty() && !r.desc.is_empty());
            assert_eq!(reparo(r.id).map(|x| x.id), Some(r.id));
        }
        assert!(reparo("nada").is_none());
        assert_eq!(
            REPAROS
                .iter()
                .filter(|r| r.reboot)
                .map(|r| r.id)
                .collect::<Vec<_>>(),
            ["sfc", "dism", "rede_reset"]
        );
    }
}
