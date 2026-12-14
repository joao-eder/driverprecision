//! O motor da Otimização: lê o registro, roda `powercfg`/`bcdedit`/PowerShell e guarda o backup.
//!
//! É o `driverprecision_otimiza.py` v1.6.1: as decisões (catálogo, perfis, bloqueio de PC de
//! empresa, texto da hibernação) estão em `dp_core::windows::otimizacao`; aqui ficam só as
//! operações no sistema, atrás da trait [`Sistema`]. Assim os testes usam um sistema falso em
//! memória, sem tocar na máquina de quem roda os testes.
//!
//! O backup é escrito **antes** da primeira alteração (write-ahead). Se um passo falhar, o motor
//! tenta devolver o original na hora; se a volta também falhar, a entrada fica no backup para o
//! "Desfazer" tentar de novo. Backup ilegível é erro, nunca "{}" (senão a próxima aplicação
//! apagaria os originais).

pub mod backup;
pub mod sistema;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use dp_core::windows::otimizacao::{
    self as regras, Ajuste, Ambiente, Estado, ItemLista, Perfil, Requisito, Tipo,
};
use dp_core::windows::registro::{Raiz, Valor};
use dp_core::Erro;

pub use backup::{Backup, BackupInvalido, EnergiaOriginal, Entrada, RegOriginal};
pub use sistema::Sistema;

use crate::windows::texto;
use crate::windows::trabalho::Trabalho;

/// O GUID do plano Desempenho Máximo escondido.
pub const ULTIMATE: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";
/// O GUID do plano Alto Desempenho (o que sobra em notebook com Modern Standby).
pub const ALTO_DESEMPENHO: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

/// `SYSTEM\CurrentControlSet\Control\Power` (a chave da hibernação).
pub const PWR: &str = r"SYSTEM\CurrentControlSet\Control\Power";
/// A classe das placas de rede.
pub const NET_CLASS: &str =
    r"SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}";
/// As interfaces de rede que têm IP.
pub const TCPIP_INTERFACES: &str = r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces";

/// As preferências pessoais que o plano novo herda do anterior.
const PREFERENCIAS_PLANO: &[(&str, &str)] = &[
    ("SUB_BUTTONS", "LIDACTION"),
    ("SUB_BUTTONS", "PBUTTONACTION"),
    ("SUB_BUTTONS", "SBUTTONACTION"),
    ("SUB_VIDEO", "VIDEOIDLE"),
    ("SUB_SLEEP", "STANDBYIDLE"),
];

/// Desempenho também na bateria, aplicado no plano Desempenho Máximo.
const DESEMPENHO_NA_BATERIA: &[(&str, &str, i64)] = &[
    (
        "44f3beca-a7c0-460e-9df2-bb8b99e0cba6",
        "3619c3f2-afb2-4afc-b0e9-e7fef372de36",
        2,
    ),
    (
        "9596fb26-9850-41fd-ac3e-f7c3c00afd4b",
        "03680956-93bc-4294-bba6-4e0f09bb717f",
        1,
    ),
    (
        "9596fb26-9850-41fd-ac3e-f7c3c00afd4b",
        "10778347-1370-4ee0-8bbd-33bdacaade49",
        1,
    ),
    (
        "9596fb26-9850-41fd-ac3e-f7c3c00afd4b",
        "34c7b99f-9a6b-4b3c-8dc7-b6693b78cef4",
        0,
    ),
];

/// Um valor de registro já resolvido para aplicar/ler (inclusive os descobertos na hora).
#[derive(Debug, Clone, PartialEq)]
struct RegAlvo {
    raiz: Raiz,
    caminho: String,
    nome: String,
    tipo: &'static str,
    valor: Valor,
}

impl RegAlvo {
    fn da_catalogo(r: &dp_core::windows::otimizacao::RegValor) -> Self {
        RegAlvo {
            raiz: r.raiz,
            caminho: r.caminho.to_string(),
            nome: r.nome.to_string(),
            tipo: r.tipo,
            valor: r.valor.registro(),
        }
    }
}

/// O motor da Otimização. Um por processo (a trava de [`Trabalho`] é dele).
pub struct Motor<'a> {
    sistema: &'a dyn Sistema,
    base: PathBuf,
    trabalho: Trabalho,
    ambiente: Mutex<Option<Ambiente>>,
    bateria: Mutex<Option<bool>>,
    hiber_suportada: Mutex<Option<bool>>,
}

impl<'a> Motor<'a> {
    /// O motor com a pasta base do app (`%LOCALAPPDATA%\DriverPrecision`, onde fica o backup).
    pub fn novo(sistema: &'a dyn Sistema, base: impl Into<PathBuf>) -> Self {
        Motor {
            sistema,
            base: base.into(),
            trabalho: Trabalho::novo(),
            ambiente: Mutex::new(None),
            bateria: Mutex::new(None),
            hiber_suportada: Mutex::new(None),
        }
    }

    /// A trava de "uma operação por vez" do app.
    pub fn trabalho(&self) -> &Trabalho {
        &self.trabalho
    }

    fn backup_path(&self) -> PathBuf {
        self.base.join("otimizacao_backup.json")
    }

    fn reinicio_path(&self) -> PathBuf {
        self.base.join("otimizacao_reinicio.json")
    }

    // ------------------------------------------------------------------ registro e comandos

    fn registro(&self) -> &dyn crate::windows::registro::Registro {
        self.sistema.registro()
    }

    /// O `_cmd` do original: roda sem shell e junta stdout + stderr (o motivo da recusa do Windows
    /// vem no stderr).
    fn cmd(&self, args: &[&str]) -> Result<(i64, String), Erro> {
        let (programa, resto) = args.split_first().expect("comando sem programa");
        let execucao = self.sistema.rodar(Path::new(programa), resto)?;
        let erro = texto::strip_python(&texto::dec_cmd(&execucao.stderr)).to_string();
        let saida = texto::dec_cmd(&execucao.stdout);
        let saida = if erro.is_empty() {
            saida
        } else {
            format!("{saida}\n{erro}")
        };
        Ok((execucao.codigo, saida))
    }

    fn powershell(&self, script: &str, timeout: Duration) -> Result<String, Erro> {
        self.sistema.powershell(script, timeout)
    }

    // ------------------------------------------------------------------ ambiente e programas

    /// `ambiente()`: domínio, Entra ID e Intune/MDM, lidos uma vez por motor.
    pub fn ambiente(&self) -> Ambiente {
        let mut cache = self.ambiente.lock().expect("ambiente");
        cache
            .get_or_insert_with(|| {
                match self.powershell(regras::PS_AMBIENTE, Duration::from_secs(60)) {
                    Ok(texto) => Ambiente::de_json(&texto),
                    Err(_) => Ambiente::nenhum(),
                }
            })
            .clone()
    }

    /// Define o ambiente (o `ot._AMBIENTE = {...}` dos testes do original).
    pub fn definir_ambiente(&self, ambiente: Ambiente) {
        *self.ambiente.lock().expect("ambiente") = Some(ambiente);
    }

    /// `tem_bateria`: notebook (tem bateria e, portanto, tampa).
    pub fn tem_bateria(&self) -> bool {
        let mut cache = self.bateria.lock().expect("bateria");
        if let Some(valor) = *cache {
            return valor;
        }
        let valor = match self.powershell(
            "[bool](Get-CimInstance Win32_Battery)",
            Duration::from_secs(60),
        ) {
            Ok(saida) => saida.trim().to_lowercase() == "true",
            Err(_) => false,
        };
        *cache = Some(valor);
        valor
    }

    /// `_tem_chave`: a subchave existe ou a chave-padrão (nome "") existe.
    fn tem_chave(&self, chaves: &[(Raiz, &str)]) -> bool {
        chaves.iter().any(|(raiz, caminho)| {
            !self.registro().subkeys(*raiz, caminho).is_empty()
                || self.registro().get(*raiz, caminho, "").is_some()
        })
    }

    pub fn tem_chrome(&self) -> bool {
        let ap = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe";
        self.tem_chave(&[(Raiz::Hklm, ap), (Raiz::Hkcu, ap)])
    }

    pub fn tem_firefox(&self) -> bool {
        let ap = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\firefox.exe";
        self.tem_chave(&[
            (Raiz::Hklm, ap),
            (Raiz::Hkcu, ap),
            (Raiz::Hklm, r"SOFTWARE\Mozilla\Mozilla Firefox"),
        ])
    }

    pub fn tem_office(&self) -> bool {
        self.tem_chave(&[
            (
                Raiz::Hklm,
                r"SOFTWARE\Microsoft\Office\ClickToRun\Configuration",
            ),
            (
                Raiz::Hklm,
                r"SOFTWARE\Microsoft\Office\16.0\Excel\InstallRoot",
            ),
            (Raiz::Hkcu, r"Software\Microsoft\Office\16.0\Excel"),
        ])
    }

    pub fn tem_libreoffice(&self) -> bool {
        self.tem_chave(&[
            (Raiz::Hklm, r"SOFTWARE\LibreOffice"),
            (Raiz::Hklm, r"SOFTWARE\WOW6432Node\LibreOffice"),
        ])
    }

    /// O `aplica_se` do ajuste.
    fn requisito(&self, requisito: Requisito) -> bool {
        match requisito {
            Requisito::Bateria => self.tem_bateria(),
            Requisito::Chrome => self.tem_chrome(),
            Requisito::Firefox => self.tem_firefox(),
            Requisito::Office => self.tem_office(),
            Requisito::LibreOffice => self.tem_libreoffice(),
            Requisito::Hibernacao => self.hibernacao_suportada(),
        }
    }

    /// `bloqueado`: o motivo pelo qual o ajuste não pode ser aplicado (`""` = pode).
    pub fn bloqueado(&self, a: &Ajuste) -> String {
        regras::bloqueado(a, &self.ambiente(), |req| self.requisito(req))
    }

    // ------------------------------------------------------------------ chaves descobertas na hora

    fn gpus(&self) -> Vec<String> {
        let script = "(Get-CimInstance Win32_VideoController | Where-Object { $_.PNPDeviceID -like 'PCI\\*' }).PNPDeviceID";
        match self.powershell(script, Duration::from_secs(60)) {
            Ok(saida) => saida
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    fn interfaces_ativas(&self) -> Vec<String> {
        let mut saida = Vec::new();
        for guid in self.registro().subkeys(Raiz::Hklm, TCPIP_INTERFACES) {
            let caminho = format!(r"{TCPIP_INTERFACES}\{guid}");
            let ip = self
                .registro()
                .get(Raiz::Hklm, &caminho, "DhcpIPAddress")
                .or_else(|| self.registro().get(Raiz::Hklm, &caminho, "IPAddress"));
            let ip = match ip {
                Some(Valor::MultiSz(itens)) => itens
                    .into_iter()
                    .find(|x| !x.is_empty())
                    .unwrap_or_default(),
                Some(Valor::Sz(s)) | Some(Valor::ExpandSz(s)) => s,
                _ => String::new(),
            };
            if !ip.is_empty() && ip != "0.0.0.0" {
                saida.push(caminho);
            }
        }
        saida
    }

    fn placas_rede_ativas(&self) -> Vec<String> {
        let guids: std::collections::HashSet<String> = self
            .interfaces_ativas()
            .iter()
            .map(|p| p.rsplit('\\').next().unwrap_or_default().to_lowercase())
            .collect();
        let mut saida = Vec::new();
        for sub in self.registro().subkeys(Raiz::Hklm, NET_CLASS) {
            let caminho = format!(r"{NET_CLASS}\{sub}");
            let inst = match self
                .registro()
                .get(Raiz::Hklm, &caminho, "NetCfgInstanceId")
            {
                Some(Valor::Sz(s)) | Some(Valor::ExpandSz(s)) => s.to_lowercase(),
                _ => String::new(),
            };
            if !inst.is_empty() && guids.contains(&inst) {
                saida.push(caminho);
            }
        }
        saida
    }

    fn regs_do_ajuste(&self, a: &Ajuste) -> Vec<RegAlvo> {
        match a.tipo {
            Tipo::NicPnp => self
                .placas_rede_ativas()
                .into_iter()
                .map(|p| RegAlvo {
                    raiz: Raiz::Hklm,
                    caminho: p,
                    nome: "PnPCapabilities".to_string(),
                    tipo: "DWORD",
                    valor: Valor::Dword(24),
                })
                .collect(),
            Tipo::MsiGpu => self
                .gpus()
                .into_iter()
                .map(|g| RegAlvo {
                    raiz: Raiz::Hklm,
                    caminho: format!(
                        r"SYSTEM\CurrentControlSet\Enum\{g}\Device Parameters\Interrupt Management\MessageSignaledInterruptProperties"
                    ),
                    nome: "MSISupported".to_string(),
                    tipo: "DWORD",
                    valor: Valor::Dword(1),
                })
                .collect(),
            Tipo::Nagle => {
                let mut regs = Vec::new();
                for p in self.interfaces_ativas() {
                    for (nome, valor) in [
                        ("TcpAckFrequency", 1),
                        ("TCPNoDelay", 1),
                        ("TcpDelAckTicks", 0),
                    ] {
                        regs.push(RegAlvo {
                            raiz: Raiz::Hklm,
                            caminho: p.clone(),
                            nome: nome.to_string(),
                            tipo: "DWORD",
                            valor: Valor::Dword(valor),
                        });
                    }
                }
                regs
            }
            _ => a.reg.iter().map(RegAlvo::da_catalogo).collect(),
        }
    }

    // ------------------------------------------------------------------ powercfg / bcdedit

    fn plano_ativo(&self) -> Result<String, Erro> {
        let (_, saida) = self.cmd(&["powercfg", "/getactivescheme"])?;
        Ok(guid(&saida).unwrap_or_default())
    }

    fn plano_maximo(&self) -> Result<String, Erro> {
        let (_, lista) = self.cmd(&["powercfg", "/list"])?;
        static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        let re = RE.get_or_init(|| {
            regex::Regex::new(r"(?i)Ultimate|Desempenho M[aá]ximo").expect("regex do plano")
        });
        for linha in lista.lines() {
            if re.is_match(linha) {
                if let Some(g) = guid(linha) {
                    return Ok(g);
                }
            }
        }
        let (codigo, saida) = self.cmd(&["powercfg", "-duplicatescheme", ULTIMATE])?;
        if codigo == 0 {
            if let Some(g) = guid(&saida) {
                return Ok(g);
            }
        }
        Ok(ALTO_DESEMPENHO.to_string())
    }

    fn planos(&self) -> Result<Vec<String>, Erro> {
        let (_, lista) = self.cmd(&["powercfg", "/list"])?;
        let mut saida: Vec<String> = Vec::new();
        for g in guids(&lista) {
            if !saida.contains(&g) {
                saida.push(g);
            }
        }
        Ok(saida)
    }

    /// `_pc_lidos`: os valores em vigor (tomada, bateria), lidos pelo `powercfg /qh`.
    fn pc_lidos(
        &self,
        sub: &str,
        setting: &str,
        plano: &str,
    ) -> Result<(Option<i64>, Option<i64>), Erro> {
        let (codigo, saida) = self.cmd(&["powercfg", "/qh", plano, sub, setting])?;
        let valores = valores_qh(&saida);
        if codigo != 0 || valores.len() < 2 {
            return Ok((None, None));
        }
        let n = valores.len();
        Ok((Some(valores[n - 2]), Some(valores[n - 1])))
    }

    fn pc_set(&self, sub: &str, setting: &str, ac: i64, dc: Option<i64>) -> Result<(), Erro> {
        let (codigo, saida) = self.cmd(&[
            "powercfg",
            "/setacvalueindex",
            "SCHEME_CURRENT",
            sub,
            setting,
            &ac.to_string(),
        ])?;
        if codigo != 0 {
            let detalhe = texto::strip_python(&saida);
            let detalhe = if detalhe.is_empty() {
                String::new()
            } else {
                format!(" ({})", truncar(detalhe, 120))
            };
            return Err(Erro::novo(format!(
                "este PC não tem essa configuração de energia{detalhe}"
            )));
        }
        if let Some(dc) = dc {
            let _ = self.cmd(&[
                "powercfg",
                "/setdcvalueindex",
                "SCHEME_CURRENT",
                sub,
                setting,
                &dc.to_string(),
            ])?;
        }
        let _ = self.cmd(&["powercfg", "/setactive", "SCHEME_CURRENT"])?;
        Ok(())
    }

    fn herdar_preferencias(&self, de: &str, para: &str) -> Result<Vec<String>, Erro> {
        let mut copiados = Vec::new();
        if de.is_empty() || de == para {
            return Ok(copiados);
        }
        for (sub, setting) in PREFERENCIAS_PLANO {
            let (ac, dc) = self.pc_lidos(sub, setting, de)?;
            let Some(ac) = ac else { continue };
            let (codigo, _) = self.cmd(&[
                "powercfg",
                "/setacvalueindex",
                para,
                sub,
                setting,
                &ac.to_string(),
            ])?;
            if codigo == 0 {
                let _ = self.cmd(&[
                    "powercfg",
                    "/setdcvalueindex",
                    para,
                    sub,
                    setting,
                    &dc.map_or_else(|| "None".to_string(), |v| v.to_string()),
                ])?;
                copiados.push(setting.to_string());
            }
        }
        Ok(copiados)
    }

    fn desempenho_na_bateria(&self, plano: &str) -> Result<(), Erro> {
        for (sub, setting, valor) in DESEMPENHO_NA_BATERIA {
            let _ = self.cmd(&[
                "powercfg",
                "/setacvalueindex",
                plano,
                sub,
                setting,
                &valor.to_string(),
            ])?;
            let _ = self.cmd(&[
                "powercfg",
                "/setdcvalueindex",
                plano,
                sub,
                setting,
                &valor.to_string(),
            ])?;
        }
        Ok(())
    }

    fn levar_ajustes_de_energia(&self, plano: &str, backup: &Backup) -> Result<(), Erro> {
        for aid in backup.ids() {
            let Some(a) = regras::por_id(&aid) else {
                continue;
            };
            if a.tipo != Tipo::Powercfg {
                continue;
            }
            let Some(pc) = a.pc else { continue };
            let _ = self.cmd(&[
                "powercfg",
                "/setacvalueindex",
                plano,
                pc.sub,
                pc.setting,
                &pc.ac.to_string(),
            ])?;
            if let Some(dc) = pc.dc {
                let _ = self.cmd(&[
                    "powercfg",
                    "/setdcvalueindex",
                    plano,
                    pc.sub,
                    pc.setting,
                    &dc.to_string(),
                ])?;
            }
        }
        Ok(())
    }

    fn bitlocker_ativo(&self) -> Result<bool, Erro> {
        let (_, saida) = self.cmd(&["manage-bde", "-status", "C:"])?;
        static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        let re = RE.get_or_init(|| {
            regex::Regex::new(
                r"(?i)(Protection On|Prote[cç][aã]o Ativada|Status da Prote[cç][aã]o:\s*Ativ)",
            )
            .expect("regex do BitLocker")
        });
        Ok(re.is_match(&saida))
    }

    fn bcd_get(&self, nome: &str) -> Result<Option<String>, Erro> {
        let (_, saida) = self.cmd(&["bcdedit", "/enum", "{current}"])?;
        Ok(bcd_do_texto(&saida, nome))
    }

    // ------------------------------------------------------------------ hibernação

    fn hibernacao_desligada(&self) -> bool {
        matches!(
            self.registro().get(Raiz::Hklm, PWR, "HibernateEnabled"),
            Some(Valor::Dword(0))
        )
    }

    /// `_hibernacao_suportada`: `false` quando o `powercfg /a` já disse que este PC não tem
    /// hibernação. Com ela já desligada não há o que sondar.
    pub fn hibernacao_suportada(&self) -> bool {
        if self.hibernacao_desligada() {
            return true;
        }
        let mut cache = self.hiber_suportada.lock().expect("sonda da hibernação");
        if let Some(valor) = *cache {
            return valor;
        }
        let valor = match self.cmd(&["powercfg", "/a"]) {
            Err(_) => true,
            Ok((codigo, saida)) => regras::sonda_hibernacao(codigo, &saida),
        };
        *cache = Some(valor);
        valor
    }

    /// `_hibernacao_pode_religar`: ao aplicar, antes de qualquer alteração, tenta religar (no-op
    /// quando já está ligada). É o único teste a que o Windows responde de verdade.
    fn hibernacao_pode_religar(&self) -> Result<(), Erro> {
        if self.hibernacao_desligada() {
            return Ok(());
        }
        match self.cmd(&["powercfg", "/hibernate", "on"]) {
            Err(_) => Ok(()),
            Ok((0, _)) => {
                *self.hiber_suportada.lock().expect("sonda da hibernação") = Some(true);
                Ok(())
            }
            Ok((_, saida)) => {
                if regras::hibernacao_nao_suportada(&saida) {
                    *self.hiber_suportada.lock().expect("sonda da hibernação") = Some(false);
                    Err(Erro::novo(format!(
                        "{}. Windows: {}",
                        regras::REQUISITO_HIBER,
                        truncar(texto::strip_python(&saida), 200)
                    )))
                } else {
                    Ok(()) // outra falha (ex.: sem elevação): o passo seguinte mostra o erro
                }
            }
        }
    }

    // ------------------------------------------------------------------ PowerShell

    fn ps_ler(&self, a: &Ajuste) -> Option<String> {
        let ps = a.ps?;
        let script = format!("$ErrorActionPreference='Stop';{}", ps.ler);
        match self.powershell(&script, Duration::from_secs(180)) {
            Ok(saida) => {
                let saida = saida.trim();
                if saida.is_empty() {
                    None
                } else {
                    saida.lines().last().map(|l| l.trim().to_string())
                }
            }
            Err(_) => None,
        }
    }

    fn ps_ativo(&self, a: &Ajuste, valor: Option<&str>) -> bool {
        a.ps.is_some_and(|ps| regras::ps_ativo(&ps, valor))
    }

    fn ps_gravar(&self, a: &Ajuste, valor: &str) -> Result<(), Erro> {
        let Some(ps) = a.ps else {
            return Ok(());
        };
        let script = format!(
            "$ErrorActionPreference='Stop';{}",
            ps.gravar.replace("{v}", valor)
        );
        match self.powershell(&script, Duration::from_secs(900)) {
            Ok(_) => Ok(()),
            Err(ex) => {
                let detalhe = ex.mensagem().split(" At line:").next().unwrap_or_default();
                Err(Erro::novo(truncar(detalhe, 300)))
            }
        }
    }

    fn depois(&self, a: &Ajuste) {
        for comando in a.depois {
            let _ = self.cmd(comando);
        }
    }

    // ------------------------------------------------------------------ backup

    fn ler_backup(&self) -> Result<Backup, Erro> {
        let caminho = self.backup_path();
        let texto = match self.sistema.ler_arquivo(&caminho) {
            Ok(texto) => texto,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Backup::vazio()),
            Err(e) => {
                return Err(Erro::novo(format!(
                    "não consegui ler o backup {}: {e}",
                    caminho.display()
                )))
            }
        };
        Backup::de_json(&texto).map_err(|motivo| match motivo {
            BackupInvalido::Json(detalhe) => Erro::novo(format!(
                "o backup {} está corrompido e foi preservado ({}). Guarde uma cópia e remova o arquivo para recomeçar do zero; sem ele não é possível desfazer.",
                nome_do_arquivo(&caminho),
                detalhe
            )),
            BackupInvalido::Formato => Erro::novo(format!(
                "o backup {} tem formato desconhecido e foi preservado",
                nome_do_arquivo(&caminho)
            )),
        })
    }

    fn salvar_backup(&self, backup: &Backup) -> Result<(), Erro> {
        self.sistema
            .gravar_atomico(&self.backup_path(), &backup.para_json())
            .map_err(|e| Erro::novo(format!("OSError: {e}")))
    }

    /// `aplicados`: os ids aplicados, na ordem do backup. Backup ilegível não quebra a tela.
    pub fn aplicados(&self) -> Vec<String> {
        match self.ler_backup() {
            Ok(backup) => backup.ids(),
            Err(ex) => {
                self.sistema.log(&format!("  {ex}"));
                Vec::new()
            }
        }
    }

    // ------------------------------------------------------------------ estado

    /// `estado`: ATIVO, PADRÃO, PARCIAL ou N/A.
    pub fn estado(&self, a: &Ajuste) -> Result<Estado, Erro> {
        match a.tipo {
            Tipo::Plano => {
                let ativo = self.plano_ativo()?;
                let (_, nome) = self.cmd(&["powercfg", "/getactivescheme"])?;
                static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
                let re = RE.get_or_init(|| {
                    regex::Regex::new(r"(?i)Ultimate|Desempenho M[aá]ximo").expect("regex do plano")
                });
                Ok(
                    if ativo == ULTIMATE || ativo == ALTO_DESEMPENHO || re.is_match(&nome) {
                        Estado::Ativo
                    } else {
                        Estado::Padrao
                    },
                )
            }
            Tipo::Powercfg => {
                let Some(pc) = a.pc else {
                    return Ok(Estado::Inaplicavel);
                };
                let (ac, dc) = self.pc_lidos(pc.sub, pc.setting, "SCHEME_CURRENT")?;
                if ac.is_none() {
                    return Ok(Estado::Inaplicavel);
                }
                let mut total = 1;
                let mut iguais = usize::from(ac == Some(pc.ac));
                if let Some(alvo) = pc.dc {
                    total += 1;
                    iguais += usize::from(dc == Some(alvo));
                }
                Ok(Estado::de_iguais(iguais, total))
            }
            Tipo::Bcd => {
                let valor = self.bcd_get("disabledynamictick")?;
                Ok(match valor {
                    Some(v) if matches!(v.to_lowercase().as_str(), "yes" | "sim") => Estado::Ativo,
                    _ => Estado::Padrao,
                })
            }
            Tipo::Hiber => {
                if self.hibernacao_desligada() {
                    return Ok(Estado::Ativo);
                }
                Ok(if self.hibernacao_suportada() {
                    Estado::Padrao
                } else {
                    Estado::Inaplicavel
                })
            }
            _ => {
                if let Some(req) = a.aplica_se {
                    if !self.requisito(req) {
                        return Ok(Estado::Inaplicavel);
                    }
                }
                match a.tipo {
                    Tipo::TodosPlanos => {
                        let mut total = 0;
                        let mut iguais = 0;
                        for plano in self.planos()? {
                            for pc in a.pcs {
                                let (ac, dc) = self.pc_lidos(pc.sub, pc.setting, &plano)?;
                                if ac.is_none() {
                                    continue;
                                }
                                total += 1;
                                if (ac == Some(pc.ac)) && (dc == pc.dc) {
                                    iguais += 1;
                                }
                            }
                        }
                        if total == 0 {
                            return Ok(Estado::Inaplicavel);
                        }
                        Ok(Estado::de_iguais(iguais, total))
                    }
                    Tipo::Ps => {
                        let valor = self.ps_ler(a);
                        if valor.is_none() {
                            return Ok(Estado::Inaplicavel);
                        }
                        Ok(if self.ps_ativo(a, valor.as_deref()) {
                            Estado::Ativo
                        } else {
                            Estado::Padrao
                        })
                    }
                    _ => {
                        let regs = self.regs_do_ajuste(a);
                        if regs.is_empty() {
                            return Ok(Estado::Inaplicavel);
                        }
                        let iguais = regs
                            .iter()
                            .filter(|r| {
                                self.registro()
                                    .get(r.raiz, &r.caminho, &r.nome)
                                    .map(|v| v == r.valor)
                                    .unwrap_or(false)
                            })
                            .count();
                        Ok(Estado::de_iguais(iguais, regs.len()))
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------ aplicar / desfazer

    /// `aplicar`: guarda o original, faz as alterações e devolve a mensagem da tela.
    pub fn aplicar(&self, id: &str) -> Result<String, Erro> {
        let _guarda = self.trabalho.entrar()?;
        self.aplicar_sem_trava(id)
    }

    fn aplicar_sem_trava(&self, id: &str) -> Result<String, Erro> {
        let Some(a) = regras::por_id(id) else {
            return Err(Erro::novo(format!("KeyError: '{id}'")));
        };
        let motivo = self.bloqueado(a);
        if !motivo.is_empty() {
            return Err(Erro::novo(motivo));
        }
        if a.verifica.is_some() {
            self.hibernacao_pode_religar()?;
        }
        let mut backup = self.ler_backup()?;
        let original = self.original(a, backup.get(id))?;
        if !backup.contem(id) {
            backup.inserir(id.to_string(), original.clone());
            self.salvar_backup(&backup)?; // o original vai ao disco ANTES da primeira alteração
        }
        match self.mudancas(a, &backup) {
            Ok(mensagem) => {
                self.depois(a);
                self.marca_reinicio(a);
                Ok(mensagem
                    + if a.reboot {
                        " - reinicie para valer"
                    } else {
                        ""
                    })
            }
            Err(ex) => {
                let falhas = self.restaurar_original(a, &original);
                self.depois(a);
                if !falhas.is_empty() {
                    return Err(Erro::novo(format!(
                        "{ex}. A alteração falhou no meio e a volta automática também falhou: {}. O original continua no backup: use Desfazer.",
                        falhas.join("; ")
                    )));
                }
                let mut backup = self.ler_backup()?;
                backup.remover(id); // voltou inteiro ao original: o ajuste não está aplicado
                self.salvar_backup(&backup)?;
                Err(Erro::novo(format!(
                    "{ex}. Nada ficou aplicado: tudo voltou ao original."
                )))
            }
        }
    }

    /// O estado atual (só leitura) de um ajuste, para o backup. Se já há um original guardado, ele
    /// é mantido.
    fn original(&self, a: &Ajuste, guardado: Option<&Entrada>) -> Result<Entrada, Erro> {
        if let Some(guardado) = guardado {
            return Ok(guardado.clone());
        }
        match a.tipo {
            Tipo::TodosPlanos => {
                let mut atuais = Vec::new();
                for plano in self.planos()? {
                    for pc in a.pcs {
                        let (ac, dc) = self.pc_lidos(pc.sub, pc.setting, &plano)?;
                        if let (Some(ac), Some(dc)) = (ac, dc) {
                            atuais.push(EnergiaOriginal {
                                plano: plano.clone(),
                                sub: pc.sub.to_string(),
                                setting: pc.setting.to_string(),
                                ac,
                                dc,
                            });
                        }
                    }
                }
                if atuais.is_empty() {
                    return Err(Erro::novo("este PC não tem essa configuração de energia"));
                }
                Ok(Entrada {
                    todos_planos: Some(atuais),
                    ..Entrada::default()
                })
            }
            Tipo::Ps => {
                let valor = self
                    .ps_ler(a)
                    .ok_or_else(|| Erro::novo("recurso não disponível neste Windows"))?;
                let mut reg = Vec::new();
                for chave in a.guardar {
                    reg.push(self.reg_original(chave.raiz, chave.caminho, chave.nome)?);
                }
                Ok(Entrada {
                    ps: Some(valor),
                    reg: Some(reg),
                    ..Entrada::default()
                })
            }
            Tipo::Plano => Ok(Entrada {
                plano: Some(self.plano_ativo()?),
                ..Entrada::default()
            }),
            Tipo::Powercfg => {
                let Some(pc) = a.pc else {
                    return Err(Erro::novo("este PC não tem essa configuração de energia"));
                };
                let (ac, dc) = self.pc_lidos(pc.sub, pc.setting, "SCHEME_CURRENT")?;
                let (Some(ac), Some(dc)) = (ac, dc) else {
                    return Err(Erro::novo("este PC não tem essa configuração de energia"));
                };
                Ok(Entrada {
                    pc: Some(EnergiaOriginal {
                        plano: self.plano_ativo()?,
                        sub: pc.sub.to_string(),
                        setting: pc.setting.to_string(),
                        ac,
                        dc,
                    }),
                    ..Entrada::default()
                })
            }
            Tipo::Bcd => {
                if self.bitlocker_ativo()? {
                    return Err(Erro::novo(
                        "BitLocker ativo no disco C: - suspenda o BitLocker antes, ou deixe este ajuste de lado",
                    ));
                }
                let mut valores = Vec::new();
                for nome in ["disabledynamictick", "useplatformclock"] {
                    valores.push((nome.to_string(), self.bcd_get(nome)?));
                }
                Ok(Entrada {
                    bcd: Some(valores),
                    ..Entrada::default()
                })
            }
            Tipo::Hiber => Ok(Entrada {
                hiber: Some(!self.hibernacao_desligada()),
                ..Entrada::default()
            }),
            _ => {
                let regs = self.regs_do_ajuste(a);
                if regs.is_empty() {
                    return Err(Erro::novo(
                        "nada a aplicar neste PC (sem GPU PCI ou sem rede conectada)",
                    ));
                }
                let mut reg = Vec::new();
                for r in regs {
                    reg.push(self.reg_original(r.raiz, &r.caminho, &r.nome)?);
                }
                Ok(Entrada {
                    reg: Some(reg),
                    ..Entrada::default()
                })
            }
        }
    }

    fn reg_original(&self, raiz: Raiz, caminho: &str, nome: &str) -> Result<RegOriginal, Erro> {
        let valor = self.registro().get(raiz, caminho, nome);
        let (existe, tipo, json) = match valor {
            None => (false, None, serde_json::Value::Null),
            Some(v) => {
                let tipo = v.tipo();
                let json = valor_json(&v)?;
                (true, Some(tipo), json)
            }
        };
        Ok(RegOriginal {
            raiz,
            caminho: caminho.to_string(),
            nome: nome.to_string(),
            existe,
            tipo,
            valor: json,
        })
    }

    /// `_mudancas`: faz as alterações do ajuste. Pode falhar a qualquer passo: quem chama desfaz.
    fn mudancas(&self, a: &Ajuste, backup: &Backup) -> Result<String, Erro> {
        match a.tipo {
            Tipo::TodosPlanos => {
                let planos = self.planos()?;
                let mut atuais = Vec::new();
                for plano in &planos {
                    for pc in a.pcs {
                        let (ac, _) = self.pc_lidos(pc.sub, pc.setting, plano)?;
                        if ac.is_some() {
                            atuais.push((plano.clone(), pc));
                        }
                    }
                }
                if atuais.is_empty() {
                    return Err(Erro::novo("este PC não tem essa configuração de energia"));
                }
                for (plano, pc) in atuais {
                    // o alvo é o do catálogo: o valor lido só decide se o PC tem a configuração
                    let _ = self.cmd(&[
                        "powercfg",
                        "/setacvalueindex",
                        &plano,
                        pc.sub,
                        pc.setting,
                        &pc.ac.to_string(),
                    ])?;
                    if let Some(dc) = pc.dc {
                        let _ = self.cmd(&[
                            "powercfg",
                            "/setdcvalueindex",
                            &plano,
                            pc.sub,
                            pc.setting,
                            &dc.to_string(),
                        ])?;
                    }
                }
                let _ = self.cmd(&["powercfg", "/setactive", "SCHEME_CURRENT"])?;
                Ok(format!("aplicado em {} plano(s) de energia", planos.len()))
            }
            Tipo::Ps => {
                let valor = self
                    .ps_ler(a)
                    .ok_or_else(|| Erro::novo("recurso não disponível neste Windows"))?;
                if !self.ps_ativo(a, Some(&valor)) {
                    let alvo = a.ps.map(|p| p.alvo).unwrap_or_default();
                    self.ps_gravar(a, alvo)?;
                    let mut refletiu = false;
                    for espera in [0, 1, 2, 3, 4] {
                        self.sistema.dormir(espera);
                        if self.ps_ativo(a, self.ps_ler(a).as_deref()) {
                            refletiu = true;
                            break;
                        }
                    }
                    if !refletiu {
                        return Err(Erro::novo("o Windows não aceitou a alteração"));
                    }
                }
                Ok("aplicado".to_string())
            }
            Tipo::Plano => {
                let mut plano = self.plano_maximo()?;
                let anterior = self.plano_ativo()?;
                self.herdar_preferencias(&anterior, &plano)?;
                self.desempenho_na_bateria(&plano)?;
                self.levar_ajustes_de_energia(&plano, backup)?;
                let (mut codigo, mut saida) = self.cmd(&["powercfg", "/setactive", &plano])?;
                if codigo != 0 && plano != ALTO_DESEMPENHO {
                    // Modern Standby: tenta o Alto Desempenho
                    plano = ALTO_DESEMPENHO.to_string();
                    self.herdar_preferencias(&anterior, &plano)?;
                    self.desempenho_na_bateria(&plano)?;
                    self.levar_ajustes_de_energia(&plano, backup)?;
                    (codigo, saida) = self.cmd(&["powercfg", "/setactive", &plano])?;
                }
                if codigo != 0 {
                    return Err(Erro::novo(format!(
                        "o Windows não aceitou trocar o plano de energia: {}",
                        truncar(texto::strip_python(&saida), 160)
                    )));
                }
                Ok(if plano != ALTO_DESEMPENHO {
                    "plano Desempenho Máximo ativo"
                } else {
                    "plano Alto Desempenho ativo (Desempenho Máximo indisponível neste PC)"
                }
                .to_string())
            }
            Tipo::Powercfg => {
                let Some(pc) = a.pc else {
                    return Err(Erro::novo("este PC não tem essa configuração de energia"));
                };
                self.pc_set(pc.sub, pc.setting, pc.ac, pc.dc)?;
                Ok("aplicado no plano de energia atual".to_string())
            }
            Tipo::Bcd => {
                let (codigo, saida) =
                    self.cmd(&["bcdedit", "/set", "disabledynamictick", "yes"])?;
                if codigo != 0 {
                    return Err(Erro::novo(format!(
                        "bcdedit recusou a alteração: {}",
                        truncar(texto::strip_python(&saida), 160)
                    )));
                }
                let _ = self.cmd(&["bcdedit", "/deletevalue", "useplatformclock"])?;
                Ok("configuração de boot alterada".to_string())
            }
            Tipo::Hiber => {
                let (codigo, saida) = self.cmd(&["powercfg", "/hibernate", "off"])?;
                if codigo != 0 {
                    return Err(Erro::novo(format!(
                        "powercfg recusou desligar a hibernação: {}",
                        truncar(texto::strip_python(&saida), 200)
                    )));
                }
                Ok("hibernação desligada (hiberfil.sys removido)".to_string())
            }
            _ => {
                let regs = self.regs_do_ajuste(a);
                if regs.is_empty() {
                    return Err(Erro::novo(
                        "nada a aplicar neste PC (sem GPU PCI ou sem rede conectada)",
                    ));
                }
                for r in &regs {
                    self.registro()
                        .set(r.raiz, &r.caminho, &r.nome, r.tipo, &r.valor)?;
                }
                Ok(format!("{} valor(es) do registro alterados", regs.len()))
            }
        }
    }

    /// `desfazer`: devolve o sistema ao estado do backup.
    pub fn desfazer(&self, id: &str) -> Result<String, Erro> {
        let _guarda = self.trabalho.entrar()?;
        self.desfazer_sem_trava(id)
    }

    fn desfazer_sem_trava(&self, id: &str) -> Result<String, Erro> {
        let Some(a) = regras::por_id(id) else {
            return Err(Erro::novo(format!("KeyError: '{id}'")));
        };
        let mut backup = self.ler_backup()?;
        let Some(original) = backup.get(id).cloned() else {
            return Ok("nada a desfazer (não foi aplicado por este programa)".to_string());
        };
        let aviso = if original.ps.is_some() && a.nao_desfaz.is_some() {
            format!(" - {}", a.nao_desfaz.unwrap_or_default())
        } else {
            String::new()
        };
        let falhas = self.restaurar_original(a, &original);
        if !falhas.is_empty() {
            return Err(Erro::novo(format!(
                "não consegui devolver tudo ao original: {}. O backup foi mantido; tente desfazer de novo (se o problema for de arquivo em uso, reinicie antes).",
                falhas.join("; ")
            )));
        }
        self.depois(a);
        backup.remover(id);
        self.salvar_backup(&backup)?;
        self.marca_reinicio(a);
        Ok((if aviso.is_empty() {
            "restaurado ao valor original"
        } else {
            "removido da lista de aplicados"
        })
        .to_string()
            + &aviso
            + if a.reboot {
                " - reinicie para valer"
            } else {
                ""
            })
    }

    /// `_restaurar_original`: devolve o sistema ao estado do backup. Devolve o que não pôde ser
    /// restaurado (vazio = tudo certo).
    fn restaurar_original(&self, a: &Ajuste, original: &Entrada) -> Vec<String> {
        let mut falhas = Vec::new();

        if let Some(ps) = &original.ps {
            let alvo = a.ps.map(|p| p.alvo).unwrap_or_default();
            if a.nao_desfaz.is_none()
                && (!self.ps_ativo(a, Some(ps)) || ps.to_lowercase() != alvo.to_lowercase())
            {
                if let Err(ex) = self.ps_gravar(a, ps) {
                    falhas.push(format!("{}: {ex}", a.nome));
                }
            }
        }
        if let Some(plano) = &original.plano {
            if !plano.is_empty() {
                self.cmd_restaurar(
                    &mut falhas,
                    &["powercfg", "/setactive", plano],
                    "plano de energia anterior",
                    true,
                );
            }
        }
        if let Some(bcd) = &original.bcd {
            for (nome, valor) in bcd {
                match valor {
                    None => self.cmd_restaurar(
                        &mut falhas,
                        &["bcdedit", "/deletevalue", nome],
                        &format!("bcdedit {nome}"),
                        false,
                    ),
                    Some(valor) => self.cmd_restaurar(
                        &mut falhas,
                        &[
                            "bcdedit",
                            "/set",
                            nome,
                            if regras::bcd_ligado(valor) {
                                "yes"
                            } else {
                                "no"
                            },
                        ],
                        &format!("bcdedit {nome}"),
                        true,
                    ),
                }
            }
        }
        if original.hiber == Some(true) {
            self.cmd_restaurar(
                &mut falhas,
                &["powercfg", "/hibernate", "on"],
                "hibernação",
                true,
            );
        }
        if let Some(lista) = &original.todos_planos {
            for e in lista {
                self.cmd_restaurar(
                    &mut falhas,
                    &[
                        "powercfg",
                        "/setacvalueindex",
                        &e.plano,
                        &e.sub,
                        &e.setting,
                        &e.ac.to_string(),
                    ],
                    &format!("energia {} no plano {}", e.setting, e.plano),
                    false,
                );
                self.cmd_restaurar(
                    &mut falhas,
                    &[
                        "powercfg",
                        "/setdcvalueindex",
                        &e.plano,
                        &e.sub,
                        &e.setting,
                        &e.dc.to_string(),
                    ],
                    &format!("energia {} (bateria) no plano {}", e.setting, e.plano),
                    false,
                );
            }
            self.cmd_restaurar(
                &mut falhas,
                &["powercfg", "/setactive", "SCHEME_CURRENT"],
                "reativar o plano de energia",
                true,
            );
        }
        if let Some(e) = &original.pc {
            self.cmd_restaurar(
                &mut falhas,
                &[
                    "powercfg",
                    "/setacvalueindex",
                    &e.plano,
                    &e.sub,
                    &e.setting,
                    &e.ac.to_string(),
                ],
                "configuração de energia",
                true,
            );
            self.cmd_restaurar(
                &mut falhas,
                &[
                    "powercfg",
                    "/setdcvalueindex",
                    &e.plano,
                    &e.sub,
                    &e.setting,
                    &e.dc.to_string(),
                ],
                "configuração de energia (bateria)",
                false,
            );
            self.cmd_restaurar(
                &mut falhas,
                &["powercfg", "/setactive", "SCHEME_CURRENT"],
                "reativar o plano de energia",
                true,
            );
        }
        for r in original.reg.as_deref().unwrap_or_default() {
            if let Some((plano, sub, setting)) = caminho_do_plano(&r.caminho) {
                // backup de versão antiga (até 1.3.0) guardava a chave do plano, que o Windows não
                // deixa regravar
                if r.existe {
                    let comando = if r.nome.to_uppercase().starts_with("AC") {
                        "/setacvalueindex"
                    } else {
                        "/setdcvalueindex"
                    };
                    self.cmd_restaurar(
                        &mut falhas,
                        &[
                            "powercfg",
                            comando,
                            &plano,
                            &sub,
                            &setting,
                            &texto_do_json(&r.valor),
                        ],
                        &format!("energia {}", r.nome),
                        false,
                    );
                }
                continue;
            }
            let restaurado: Result<(), Erro> = if r.existe
                && matches!(
                    r.tipo.as_deref(),
                    Some("DWORD" | "SZ" | "MULTI_SZ" | "EXPAND_SZ")
                ) {
                let tipo = r.tipo.as_deref().unwrap_or_default();
                match valor_do_json(tipo, &r.valor) {
                    Some(v) => self.registro().set(r.raiz, &r.caminho, &r.nome, tipo, &v),
                    None => Err(Erro::novo(format!(
                        "ValueError: valor inválido para {tipo}"
                    ))),
                }
            } else {
                self.registro().delete(r.raiz, &r.caminho, &r.nome)
            };
            if let Err(ex) = restaurado {
                falhas.push(format!("registro {}: {ex}", r.nome));
            }
        }
        if original.recarregar_plano == Some(true) {
            self.cmd_restaurar(
                &mut falhas,
                &["powercfg", "/setactive", "SCHEME_CURRENT"],
                "reativar o plano de energia",
                true,
            );
        }
        falhas
    }

    /// O `cmd` interno do `_restaurar_original`: guarda a falha ou só registra no log.
    fn cmd_restaurar(&self, falhas: &mut Vec<String>, args: &[&str], rotulo: &str, estrito: bool) {
        match self.cmd(args) {
            Err(ex) => falhas.push(format!("{rotulo}: {ex}")),
            Ok((codigo, saida)) => {
                if codigo != 0 {
                    let saida = texto::strip_python(&saida);
                    let detalhe = if saida.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", truncar(saida, 120))
                    };
                    let aviso = format!("{rotulo}: código {codigo}{detalhe}");
                    if estrito {
                        falhas.push(aviso);
                    } else {
                        self.sistema.log(&format!("  {aviso}"));
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------ reinício pendente

    fn marca_reinicio(&self, a: &Ajuste) {
        if !a.reboot {
            return;
        }
        let caminho = self.reinicio_path();
        let mut dados = match self.sistema.ler_arquivo(&caminho) {
            Ok(texto) => serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&texto)
                .unwrap_or_default(),
            Err(_) => serde_json::Map::new(),
        };
        dados.insert(a.id.to_string(), serde_json::json!(self.sistema.agora()));
        let _ = self.sistema.gravar_atomico(
            &caminho,
            &serde_json::to_string(&serde_json::Value::Object(dados))
                .unwrap_or_else(|_| "{}".to_string()),
        );
    }

    /// `aguardando_reinicio`: ajustes alterados depois da última inicialização.
    pub fn aguardando_reinicio(&self) -> std::collections::HashSet<String> {
        let Ok(texto) = self.sistema.ler_arquivo(&self.reinicio_path()) else {
            return std::collections::HashSet::new();
        };
        let Ok(serde_json::Value::Object(dados)) =
            serde_json::from_str::<serde_json::Value>(&texto)
        else {
            return std::collections::HashSet::new();
        };
        let desde = self.sistema.ligado_desde();
        dados
            .into_iter()
            .filter(|(_, quando)| quando.as_f64().is_some_and(|q| q > desde))
            .map(|(id, _)| id)
            .collect()
    }

    // ------------------------------------------------------------------ lista da tela

    /// `listar`: os ajustes da tela com estado, bloqueio e o que este app aplicou.
    pub fn listar(&self, perfil: Option<Perfil>) -> Vec<ItemLista> {
        let pendentes = self.aguardando_reinicio();
        let nossos = self.aplicados();
        regras::do_perfil(perfil)
            .into_iter()
            .map(|a| {
                let estado = self
                    .estado(a)
                    .unwrap_or(Estado::Inaplicavel)
                    .codigo()
                    .to_string();
                ItemLista {
                    id: a.id.to_string(),
                    nome: a.nome.to_string(),
                    cat: a.cat.to_string(),
                    risco: a.risco.nome().to_string(),
                    estado,
                    desc: a.desc.to_string(),
                    reboot: a.reboot,
                    seguranca: a.seguranca,
                    nosso: nossos.iter().any(|id| id == a.id),
                    reiniciar: pendentes.contains(a.id),
                    bloqueado: self.bloqueado(a),
                    recomendado: a.recomendado,
                }
            })
            .collect()
    }
}

// --------------------------------------------------------------------------- utilidades do módulo

fn truncar(texto: &str, limite: usize) -> String {
    texto.chars().take(limite).collect()
}

fn nome_do_arquivo(caminho: &Path) -> String {
    caminho
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// O primeiro GUID do texto, em minúsculas (o `re.search(GUID, …, re.I)` do original).
fn guid(texto: &str) -> Option<String> {
    guids(texto).into_iter().next()
}

/// Todos os GUIDs do texto, em minúsculas.
fn guids(texto: &str) -> Vec<String> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?i)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")
            .expect("regex de GUID")
    });
    re.find_iter(texto)
        .map(|m| m.as_str().to_lowercase())
        .collect()
}

/// Os valores em hexa do `powercfg /qh` (as duas últimas linhas), na ordem do texto.
fn valores_qh(texto: &str) -> Vec<i64> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?m):\s*0x([0-9a-fA-F]{8})\s*$").expect("regex do powercfg /qh")
    });
    re.captures_iter(texto)
        .filter_map(|c| c.get(1))
        .filter_map(|m| i64::from_str_radix(m.as_str(), 16).ok())
        .collect()
}

/// O valor de um BCD pelo `bcdedit /enum {current}`.
fn bcd_do_texto(texto: &str, nome: &str) -> Option<String> {
    let re = regex::Regex::new(&format!(r"(?im)^{}\s+(\S+)", regex::escape(nome))).ok()?;
    re.captures(texto)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

/// `PowerSchemes\{GUID}\{GUID}\{GUID}` no fim do caminho (backup de versão antiga).
fn caminho_do_plano(caminho: &str) -> Option<(String, String, String)> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(
            r"(?i)PowerSchemes\\([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\\([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\\([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$",
        )
        .expect("regex do caminho do plano")
    });
    let c = re.captures(caminho)?;
    Some((
        c.get(1)?.as_str().to_string(),
        c.get(2)?.as_str().to_string(),
        c.get(3)?.as_str().to_string(),
    ))
}

/// O valor do registro no JSON do backup; bytes não são serializáveis no `json.dumps` do Python.
fn valor_json(valor: &Valor) -> Result<serde_json::Value, Erro> {
    use serde_json::Value as Json;
    Ok(match valor {
        Valor::Dword(v) => Json::from(*v),
        Valor::Qword(v) => Json::from(*v),
        Valor::Sz(s) | Valor::ExpandSz(s) => Json::String(s.clone()),
        Valor::MultiSz(itens) => Json::Array(itens.iter().cloned().map(Json::String).collect()),
        Valor::Outros { .. } => {
            return Err(Erro::novo(
                "TypeError: Object of type bytes is not JSON serializable",
            ))
        }
    })
}

/// O valor do backup no tipo do registro (`REG_DWORD`, `REG_SZ`, `REG_MULTI_SZ`, `REG_EXPAND_SZ`).
fn valor_do_json(tipo: &str, json: &serde_json::Value) -> Option<Valor> {
    use serde_json::Value as Json;
    Some(match (tipo, json) {
        ("DWORD", Json::Number(n)) => Valor::Dword(u32::try_from(n.as_u64()?).ok()?),
        ("SZ", Json::String(s)) => Valor::Sz(s.clone()),
        ("EXPAND_SZ", Json::String(s)) => Valor::ExpandSz(s.clone()),
        ("MULTI_SZ", Json::Array(itens)) => Valor::MultiSz(
            itens
                .iter()
                .map(|i| i.as_str().map(str::to_string))
                .collect::<Option<Vec<_>>>()?,
        ),
        _ => return None,
    })
}

/// `str(valor)` do Python para o valor do JSON (o `powercfg` recebe tudo como texto).
fn texto_do_json(json: &serde_json::Value) -> String {
    use serde_json::Value as Json;
    match json {
        Json::String(s) => s.clone(),
        Json::Null => "None".to_string(),
        Json::Bool(true) => "True".to_string(),
        Json::Bool(false) => "False".to_string(),
        outro => outro.to_string(),
    }
}

#[cfg(test)]
mod testes;
