//! O inventário do PC: o `PS_INVENTARIO` e a normalização dos dispositivos.
//!
//! O PowerShell devolve o JSON bruto (`system` + `devices`); aqui ficam só as regras puras que o
//! Python aplica depois: descartar o que não é físico, subir os IDs para maiúsculas, montar os
//! IDs de casamento e completar o nome de quem está sem driver. A leitura da máquina fica em
//! `dp-platform` (`windows/inventario.rs`).

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::Erro;

use super::drivers::{
    classe_pelos_ids, fabricante_peca, nome_classe, Dispositivo, Sistema, PHYS_BUS,
};

/// O `PS_INVENTARIO` do Python, sem uma vírgula de diferença.
pub const PS_INVENTARIO: &str = r#"
$ErrorActionPreference='SilentlyContinue'
$cs=Get-CimInstance Win32_ComputerSystem; $bios=Get-CimInstance Win32_BIOS
$os=Get-CimInstance Win32_OperatingSystem; $bb=Get-CimInstance Win32_BaseBoard
$prod=Get-CimInstance Win32_ComputerSystemProduct
$cv=Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$drv=@{}
Get-CimInstance Win32_PnPSignedDriver | Where-Object { $_.DeviceID } | ForEach-Object { $drv[$_.DeviceID]=$_ }
$devs=Get-CimInstance Win32_PnPEntity | ForEach-Object {
  $d=$drv[$_.DeviceID]
  [pscustomobject]@{
    id=$_.DeviceID; name=$_.Name; cls=$_.PNPClass; mfr=$_.Manufacturer
    hwids=@($_.HardwareID); compat=@($_.CompatibleID); err=[int]$_.ConfigManagerErrorCode
    present=$_.Present; ver=$d.DriverVersion
    date=$(if($d.DriverDate){$d.DriverDate.ToString('yyyy-MM-dd')}else{$null})
    provider=$d.DriverProviderName; inf=$d.InfName; signer=$d.Signer; devname=$d.DeviceName
  }
}
[pscustomobject]@{
  system=[pscustomobject]@{
    mfr=$cs.Manufacturer; model=$cs.Model; sku=$cs.SystemSKUNumber; family=$cs.SystemFamily
    version=$prod.Version; serial=$bios.SerialNumber; bios=$bios.SMBIOSBIOSVersion
    biosmajor=$bios.SystemBiosMajorVersion; biosminor=$bios.SystemBiosMinorVersion
    bbmfr=$bb.Manufacturer; bbproduct=$bb.Product
    os=$os.Caption; build=[int]$os.BuildNumber; ubr=$cv.UBR; display=$cv.DisplayVersion
    arch=$env:PROCESSOR_ARCHITECTURE; computer=$env:COMPUTERNAME
    notebook=[bool](Get-CimInstance Win32_Battery)
  }
  devices=@($devs)
} | ConvertTo-Json -Depth 5 -Compress
"#;

/// O PowerShell devolve `null` quando a propriedade do WMI não existe; o Python trata isso com
/// `.get(...) or ""`. Aqui o mesmo: `null` vira texto vazio (e `null` num número vira ausente).
fn texto_ou_vazio<'de, D>(d: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

/// Um inteiro que pode vir como número, texto ou `null`.
fn inteiro_ou_nada<'de, D>(d: D) -> Result<Option<i64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let valor = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match valor {
        Some(serde_json::Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(serde_json::Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    })
}

/// `[int]$x`: número, texto ou `null` (que o PowerShell converte em 0).
fn inteiro_ou_zero<'de, D>(d: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(inteiro_ou_nada(d)?
        .unwrap_or(0)
        .clamp(0, i64::from(u32::MAX)) as u32)
}

/// Uma lista de textos que pode vir com `null` no lugar de um item (o `@($null)` do PowerShell).
fn lista_de_texto<'de, D>(d: D) -> Result<Option<Vec<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let bruto = Option::<Vec<Option<String>>>::deserialize(d)?;
    Ok(bruto.map(|v| v.into_iter().flatten().collect()))
}

/// O bloco `system` do inventário. O Python guarda todos estes campos no `sysinfo`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Computador {
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub mfr: String,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub model: String,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub sku: String,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub family: String,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub version: String,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub serial: String,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub bios: String,
    #[serde(deserialize_with = "inteiro_ou_nada")]
    pub biosmajor: Option<i64>,
    #[serde(deserialize_with = "inteiro_ou_nada")]
    pub biosminor: Option<i64>,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub bbmfr: String,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub bbproduct: String,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub os: String,
    #[serde(deserialize_with = "inteiro_ou_zero")]
    pub build: u32,
    #[serde(deserialize_with = "inteiro_ou_nada")]
    pub ubr: Option<i64>,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub display: String,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub arch: String,
    #[serde(deserialize_with = "texto_ou_vazio")]
    pub computer: String,
    pub notebook: bool,
}

impl Computador {
    /// O subconjunto que as regras de driver usam.
    pub fn sistema(&self) -> Sistema {
        Sistema {
            build: self.build,
            arch: self.arch.clone(),
            notebook: self.notebook,
            model: self.model.clone(),
            sku: self.sku.clone(),
            bbmfr: self.bbmfr.clone(),
            bbproduct: self.bbproduct.clone(),
            display: self.display.clone(),
            mfr: self.mfr.clone(),
            serial: self.serial.clone(),
        }
    }
}

/// Um dispositivo como o `Win32_PnPEntity` devolve (o dicionário `d` do Python).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PnpBruto {
    pub id: Option<String>,
    pub name: Option<String>,
    pub cls: Option<String>,
    pub mfr: Option<String>,
    #[serde(deserialize_with = "lista_de_texto")]
    pub hwids: Option<Vec<String>>,
    #[serde(deserialize_with = "lista_de_texto")]
    pub compat: Option<Vec<String>>,
    #[serde(rename = "err")]
    pub erro: u32,
    pub present: Option<bool>,
    #[serde(rename = "ver")]
    pub versao: Option<String>,
    pub date: Option<String>,
    pub provider: Option<String>,
    pub inf: Option<String>,
    pub signer: Option<String>,
    pub devname: Option<String>,
}

/// O JSON inteiro que o `PS_INVENTARIO` imprime.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Bruto {
    pub system: Computador,
    pub devices: Vec<PnpBruto>,
}

/// `inventario()`: lê o JSON e aplica o filtro/normalização do Python.
pub fn inventario_de_json(texto: &str) -> Result<(Computador, Vec<Dispositivo>), Erro> {
    let bruto: Bruto =
        serde_json::from_str(texto).map_err(|e| Erro::novo(format!("JSON do inventário: {e}")))?;
    Ok((bruto.system, normalizar(&bruto.devices)))
}

/// A parte pura de `inventario()`: os dispositivos que entram no relatório.
pub fn normalizar(brutos: &[PnpBruto]) -> Vec<Dispositivo> {
    let re_mid = Regex::new(r"(VEN|VID)_[0-9A-Z]{3,4}").expect("regex de mids");
    let mut devs = Vec::new();
    for d in brutos {
        let did = d.id.clone().unwrap_or_default();
        let barramento = did.split('\\').next().unwrap_or("").to_uppercase();
        // `present=False` é o aparelho desligado/desconectado: não entra.
        if d.present == Some(false) {
            continue;
        }
        let hwids: Vec<String> = d
            .hwids
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter(|h| !h.is_empty())
            .map(|h| h.to_uppercase())
            .collect();
        if !PHYS_BUS.contains(&barramento.as_str()) && d.erro == 0 {
            continue;
        }
        if hwids.is_empty() && d.erro == 0 {
            continue;
        }
        let compat: Vec<String> = d
            .compat
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter(|c| !c.is_empty())
            .map(|c| c.to_uppercase())
            .collect();
        let mut mids = hwids.clone();
        for c in &compat {
            if re_mid.is_match(c) && !hwids.contains(c) {
                mids.push(c.clone());
            }
        }

        let mut classe = d.cls.clone().unwrap_or_default().to_uppercase();
        if classe.is_empty() {
            let ids: Vec<String> = hwids.iter().chain(compat.iter()).cloned().collect();
            classe = classe_pelos_ids(&ids).to_string();
        }

        let nome_bruto = d
            .name
            .clone()
            .filter(|n| !n.is_empty())
            .or_else(|| d.devname.clone().filter(|n| !n.is_empty()))
            .unwrap_or_else(|| did.clone());
        let mut nome = nome_bruto;
        if nome.is_empty() || nome == did {
            // Sem driver o Windows não dá nome: monta um legível, como o Python.
            let temp = Dispositivo {
                hwids: hwids.clone(),
                ..Dispositivo::default()
            };
            let fab = fabricante_peca(&temp).map(|p| p.nome).unwrap_or("");
            let base = match nome_classe(&classe) {
                "esta peça" => "Dispositivo",
                outro => outro,
            };
            nome = format!("{base} {fab} (sem driver)").replace("  ", " ");
        }
        let inf = d.inf.clone().unwrap_or_default();
        let inf_min = inf.to_lowercase();
        let inbox = !inf_min.is_empty() && !inf_min.starts_with("oem");
        let sem_driver = [1, 18, 28, 31, 37, 39, 52].contains(&d.erro) || inf_min.is_empty();

        devs.push(Dispositivo {
            id: did,
            nome,
            classe,
            barramento,
            hwids,
            mids,
            compat,
            inbox,
            sem_driver,
            erro: d.erro,
            versao: d.versao.clone(),
            inf: if inf.is_empty() { None } else { Some(inf) },
            fabricante: d.mfr.clone().unwrap_or_default(),
            data: d.date.clone(),
            provedor: d.provider.clone(),
            ..Dispositivo::default()
        });
    }
    devs
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_json_com_null_do_powershell_nao_derruba_o_inventario() {
        // O WMI devolve `null` nas propriedades ausentes (SKU em PC montado, HardwareID de
        // dispositivo sem driver). O Python lia com `.get(...) or ""`; o port tem de aceitar igual.
        let json = r#"{
            "system": {"mfr": "ASUS", "model": null, "sku": null, "family": null,
                       "version": null, "serial": null, "bios": null, "biosmajor": null,
                       "biosminor": null, "bbmfr": null, "bbproduct": null, "os": null,
                       "build": null, "ubr": null, "display": null, "arch": "AMD64",
                       "computer": null, "notebook": false},
            "devices": [{"id": "PCI\\VEN_8086&DEV_9DF0", "name": "Video", "cls": "DISPLAY",
                         "mfr": null, "hwids": [null], "compat": [null], "err": 28,
                         "present": true, "ver": null, "date": null, "provider": null,
                         "inf": null, "signer": null, "devname": null}]
        }"#;
        let (pc, devs) = inventario_de_json(json).unwrap();
        assert_eq!(pc.mfr, "ASUS");
        assert_eq!(pc.build, 0);
        assert_eq!(devs.len(), 1);
        assert!(devs[0].hwids.is_empty());
        assert!(devs[0].sem_driver);
    }

    #[test]
    fn o_script_e_o_mesmo_do_python() {
        // O Python guarda o script em `PS_INVENTARIO`; aqui ele tem de sair igual, sem aspas extras.
        let py = include_str!("../../../../driverprecision.py");
        let inicio = py.find("PS_INVENTARIO = r\"\"\"").expect("PS_INVENTARIO");
        let corpo = &py[inicio + "PS_INVENTARIO = r\"\"\"".len()..];
        let fim = corpo.find("\"\"\"").expect("fim do script");
        assert_eq!(
            PS_INVENTARIO.trim_matches('\n'),
            corpo[..fim].trim_matches('\n')
        );
    }

    fn dev(id: &str, hwids: &[&str], erro: u32) -> PnpBruto {
        PnpBruto {
            id: Some(id.to_string()),
            hwids: Some(hwids.iter().map(|h| h.to_string()).collect()),
            erro,
            ..PnpBruto::default()
        }
    }

    #[test]
    fn descarta_desligado_e_o_que_nao_e_fisico() {
        let mut ausente = dev(r"PCI\VEN_8086&DEV_1234", &[r"PCI\VEN_8086&DEV_1234"], 0);
        ausente.present = Some(false);
        let brutos = [
            ausente,
            dev(r"ROOT\COMPOSITE_BUS", &[r"ROOT\COMPOSITE"], 0),
            dev(r"PCI\VEN_8086&DEV_9DF0", &[r"PCI\VEN_8086&DEV_9DF0"], 0),
        ];
        let devs = normalizar(&brutos);
        assert_eq!(devs.len(), 1);
        assert_eq!(devs[0].barramento, "PCI");
    }

    #[test]
    fn aceita_dispositivo_com_erro_mesmo_fora_dos_barramentos_fisicos() {
        let devs = normalizar(&[dev(r"SWD\PRINTENUM\0", &[], 28)]);
        assert_eq!(devs.len(), 1);
        assert_eq!(devs[0].classe, "");
        assert!(devs[0].sem_driver);
        assert_eq!(devs[0].nome, "Dispositivo  (sem driver)".replace("  ", " "));
    }

    #[test]
    fn monta_os_mids_e_a_classe_pelos_ids() {
        let mut d = dev(
            r"PCI\VEN_8086&DEV_9DF0&SUBSYS_1234",
            &[r"PCI\VEN_8086&DEV_9DF0&SUBSYS_1234"],
            0,
        );
        d.compat = Some(vec![
            r"PCI\VEN_8086&DEV_9DF0&REV_01".to_string(),
            r"PCI\CC_0300".to_string(),
        ]);
        let devs = normalizar(&[d]);
        assert_eq!(devs[0].classe, "DISPLAY");
        assert_eq!(
            devs[0].mids,
            vec![
                r"PCI\VEN_8086&DEV_9DF0&SUBSYS_1234".to_string(),
                r"PCI\VEN_8086&DEV_9DF0&REV_01".to_string(),
            ]
        );
        assert!(devs[0].hwids.len() == 1);
        assert_eq!(devs[0].compat.len(), 2);
    }

    #[test]
    fn nome_sem_driver_usa_a_classe_e_o_fabricante_da_peca() {
        let mut d = dev(r"PCI\VEN_10DE&DEV_1C82", &[r"PCI\VEN_10DE&DEV_1C82"], 28);
        d.cls = Some("display".to_string());
        let devs = normalizar(&[d]);
        assert_eq!(devs[0].classe, "DISPLAY");
        assert_eq!(devs[0].nome, "Placa de vídeo NVIDIA (sem driver)");
    }

    #[test]
    fn inbox_depende_do_inf_e_sem_driver_dos_codigos() {
        let mut d = dev(r"PCI\VEN_8086&DEV_9DF0", &[r"PCI\VEN_8086&DEV_9DF0"], 0);
        d.inf = Some("oem12.inf".to_string());
        let devs = normalizar(&[d]);
        assert!(!devs[0].inbox);
        assert!(!devs[0].sem_driver);

        let mut d = dev(r"PCI\VEN_8086&DEV_9DF0", &[r"PCI\VEN_8086&DEV_9DF0"], 0);
        d.inf = Some("display.inf".to_string());
        let devs = normalizar(&[d]);
        assert!(devs[0].inbox);
        assert!(!devs[0].sem_driver);
    }
}
