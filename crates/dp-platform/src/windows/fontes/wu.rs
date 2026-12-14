//! Fonte: Windows Update (drivers oferecidos pelo Windows Update, inclusive os do Microsoft Update).
//!
//! A busca é feita pelo Windows PowerShell 5.1 com a API COM do Windows Update. Cada update de
//! driver traz um Hardware ID; o pacote só é associado ao aparelho quando esse ID casa com os IDs
//! do dispositivo (o mesmo `id_match` das outras fontes).

use std::time::Duration;

use dp_core::windows::drivers::{
    especificidade, Candidato, Dispositivo, Especificidade, Nivel, Origem, Sistema,
};
use dp_core::Erro;
use regex::Regex;
use serde_json::Value;

use super::{id_match, texto_sem_tags, Acesso};
use crate::windows::rede::url;

/// O script do `fonte_wu`: procura drivers não instalados no Windows Update e no Microsoft Update.
pub const PS_WU: &str = r#"
$ErrorActionPreference='Stop'
$s=New-Object -ComObject Microsoft.Update.Session
$q=$s.CreateUpdateSearcher()
$mu=(New-Object -ComObject Microsoft.Update.ServiceManager).Services | Where-Object { $_.ServiceID -eq '7971f918-a847-4430-9279-4a52d1efe18d' }
if($mu){ $q.ServerSelection=3; $q.ServiceID=$mu.ServiceID }
$r=$q.Search("IsInstalled=0 and Type='Driver' and IsHidden=0")
@($r.Updates | ForEach-Object {
  [pscustomobject]@{ id=$_.Identity.UpdateID; title=$_.Title; hwid=$_.DriverHardwareID
    mfr=$_.DriverManufacturer; provider=$_.DriverProvider; model=$_.DriverModel; cls=$_.DriverClass
    date=$(if($_.DriverVerDate){$_.DriverVerDate.ToString('yyyy-MM-dd')}else{$null})
    size=[int64]$_.MaxDownloadSize }
}) | ConvertTo-Json -Depth 3 -Compress
"#;

/// O `str()` do Python para um valor de JSON (ausente vira `None`).
fn texto_json(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Some(Value::Null) | None => "None".to_string(),
        Some(outro) => outro.to_string(),
    }
}

/// O nível de confiança de um ID casado (`especificidade` -> `level`).
fn nivel(hit: &str) -> Nivel {
    match especificidade(hit) {
        Especificidade::Exato => Nivel::Exato,
        Especificidade::Chip => Nivel::Chip,
    }
}

/// `fonte_wu`: preenche os candidatos dos drivers oferecidos pelo Windows Update.
pub fn fonte_wu(
    acesso: &dyn Acesso,
    _sistema: &Sistema,
    devs: &mut [Dispositivo],
) -> Result<String, Erro> {
    let saida = acesso.powershell(PS_WU, Duration::from_secs(900))?;
    if saida.trim().is_empty() {
        return Ok("ok - nenhum driver pendente".to_string());
    }
    let json: Value = serde_json::from_str(&saida)
        .map_err(|e| Erro::novo(format!("JSON do Windows Update: {e}")))?;
    let itens: Vec<&Value> = match &json {
        Value::Array(v) => v.iter().collect(),
        Value::Null => Vec::new(),
        outro => vec![outro],
    };
    let rx_versao = Regex::new(r"\d+(?:\.\d+){2,3}").expect("regex de versão do WU");

    let mut n = 0usize;
    for u in &itens {
        let hid = texto_json(u.get("hwid")).to_uppercase();
        let prov = {
            let p = u.get("provider").and_then(Value::as_str).unwrap_or("");
            if p.is_empty() {
                u.get("mfr")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            } else {
                p.to_string()
            }
        };
        let titulo = u.get("title").and_then(Value::as_str).unwrap_or("");
        let vm: Vec<&str> = rx_versao.find_iter(titulo).map(|m| m.as_str()).collect();
        let versao = vm.last().copied().unwrap_or("").to_string();
        let id = texto_json(u.get("id"));
        let data = u.get("date").cloned();
        let tamanho = u.get("size").and_then(Value::as_i64).unwrap_or(0).max(0) as u64;
        let classe = u.get("cls").and_then(Value::as_str).map(str::to_string);

        for d in devs.iter_mut() {
            let Some(hit) = id_match(&d.mids, &hid) else {
                continue;
            };
            let mut c = Candidato::novo(
                Origem::Wu,
                "Windows Update",
                u.get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            );
            c.cid = format!("WU:{id}");
            c.versao = Some(versao.clone());
            c.data = data.as_ref().and_then(Value::as_str).map(str::to_string);
            c.provedor = Some(prov.clone());
            c.id_casado = Some(hit.clone());
            c.nivel = nivel(&hit);
            c.tamanho = tamanho;
            c.categoria = classe.clone();
            c.url = Some(format!(
                "https://www.catalog.update.microsoft.com/Search.aspx?q={}",
                url::quote(&hid)
            ));
            d.candidatos.push(c);
            n += 1;
        }
    }
    // `texto_sem_tags` não é usado aqui; o import mantém o helper central no módulo.
    let _ = texto_sem_tags;
    Ok(format!(
        "ok - {} drivers oferecidos, {n} associados a dispositivos",
        itens.len()
    ))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::AcessoFalso;

    fn item(id: &str, hwid: &str, title: &str, provider: &str) -> String {
        let hwid = hwid.replace('\\', "\\\\");
        format!(
            "{{\"id\":\"{id}\",\"title\":\"{title}\",\"hwid\":\"{hwid}\",\"mfr\":\"\",\
             \"provider\":\"{provider}\",\"model\":\"\",\"cls\":\"Display\",\
             \"date\":\"2026-11-18\",\"size\":123456}}"
        )
    }

    #[test]
    fn driver_do_wu_vira_candidato_com_a_versao_do_titulo() {
        let acesso = AcessoFalso::novo();
        let json = format!(
            "[{}]",
            item(
                "11111111-2222-3333-4444-555555555555",
                "PCI\\VEN_10DE&DEV_1F99&SUBSYS_3A4317AA",
                "NVIDIA - Display - 32.0.15.6636",
                "NVIDIA"
            )
        );
        acesso.powershell("Microsoft.Update.Session", &json);
        let mut devs = vec![super::super::dispositivo_de_teste(
            &["PCI\\VEN_10DE&DEV_1F99&SUBSYS_3A4317AA"],
            "DISPLAY",
            "oem20.inf",
            "27.21.14.5749",
        )];
        let r = fonte_wu(&acesso, &Sistema::default(), &mut devs).unwrap();
        assert_eq!(r, "ok - 1 drivers oferecidos, 1 associados a dispositivos");
        let c = &devs[0].candidatos[0];
        assert_eq!(c.origem, Origem::Wu);
        assert_eq!(c.versao.as_deref(), Some("32.0.15.6636"));
        assert_eq!(c.provedor.as_deref(), Some("NVIDIA"));
        assert_eq!(c.nivel, Nivel::Exato);
        assert!(c
            .url
            .as_deref()
            .unwrap()
            .contains("Search.aspx?q=PCI%5CVEN_10DE"));
    }

    #[test]
    fn sem_driver_pendente_nao_quebra() {
        let acesso = AcessoFalso::novo();
        let mut devs = Vec::new();
        assert_eq!(
            fonte_wu(&acesso, &Sistema::default(), &mut devs).unwrap(),
            "ok - nenhum driver pendente"
        );
    }

    #[test]
    fn hardware_id_diferente_nao_associa() {
        let acesso = AcessoFalso::novo();
        acesso.powershell(
            "Microsoft.Update.Session",
            &format!(
                "[{}]",
                item("id-1", "PCI\\VEN_8086&DEV_0001", "Intel - 1.2.3.4", "Intel")
            ),
        );
        let mut devs = vec![super::super::dispositivo_de_teste(
            &["PCI\\VEN_10DE&DEV_1F99"],
            "DISPLAY",
            "oem20.inf",
            "1.0",
        )];
        let r = fonte_wu(&acesso, &Sistema::default(), &mut devs).unwrap();
        assert_eq!(r, "ok - 1 drivers oferecidos, 0 associados a dispositivos");
        assert!(devs[0].candidatos.is_empty());
    }
}
