//! Fonte: site oficial da AMD (Adrenalin WHQL).
//!
//! O `version.json` do instalador aponta para os detalhes de cada pacote WHQL (versão, link, notas
//! e a lista de chips aceitos no formato `DEV-REV`). Beta fica em outro arquivo e não é usado. A
//! AMD só entrega o instalador pelo site dela: o programa avisa e abre a página oficial.

use std::collections::HashSet;
use std::time::Duration;

use dp_core::windows::drivers::{
    amd_num, amd_sku, eh_amd_video, estavel, Candidato, Dispositivo, Nivel, Origem, Sistema,
};
use dp_core::Erro;
use serde_json::Value;
use sha1::{Digest, Sha1};

use super::{cached, no_dominio, Acesso};

const AMD_VERSAO: &str = "https://drivers.amd.com/drivers/installer/json/version.json";

/// O `str()` do Python para um valor de JSON.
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

fn sha1_hex(s: &str) -> String {
    let digest = Sha1::digest(s.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// `amd_pacotes`: os pacotes WHQL publicados pela AMD (linha atual e linhas antigas).
pub fn amd_pacotes(acesso: &dyn Acesso) -> Result<Vec<Value>, Erro> {
    let dados = cached(
        acesso,
        AMD_VERSAO,
        "amd_version.json",
        12.0,
        Duration::from_secs(40),
    )?;
    let texto = String::from_utf8_lossy(&dados);
    let indice: Value =
        serde_json::from_str(&texto).map_err(|e| Erro::novo(format!("JSON da AMD: {e}")))?;
    let Some(objetos) = indice.as_object() else {
        return Ok(Vec::new());
    };
    let rx_whql = regex::Regex::new(r"(?i)whql").expect("regex whql");
    let rx_beta = regex::Regex::new(r"(?i)beta").expect("regex beta");
    let rx_consumer = regex::Regex::new(r"(?i)consumer").expect("regex consumer");
    let mut urls: Vec<String> = Vec::new();
    for (chave, valor) in objetos {
        let url = valor.get("url").and_then(Value::as_str).unwrap_or("");
        if url.is_empty()
            || !rx_whql.is_match(chave)
            || rx_beta.is_match(chave)
            || !rx_consumer.is_match(chave)
        {
            continue;
        }
        if !urls.iter().any(|u| u == url) {
            urls.push(url.to_string());
        }
    }
    let mut saida = Vec::new();
    let mut vistos: HashSet<String> = HashSet::new();
    for url in urls {
        if !no_dominio(&url, &["amd.com", "ati.com"]) {
            continue;
        }
        let nome = format!("amd_{}.json", &sha1_hex(&url)[..12]);
        let dados = cached(acesso, &url, &nome, 12.0, Duration::from_secs(40))?;
        let texto = String::from_utf8_lossy(&dados);
        let json: Value =
            serde_json::from_str(&texto).map_err(|e| Erro::novo(format!("JSON da AMD: {e}")))?;
        let pacotes = match json {
            Value::Array(v) => v,
            outro => vec![outro],
        };
        for p in pacotes {
            let full = p.get("fullbuild").and_then(Value::as_str).unwrap_or("");
            if !full.is_empty() && !vistos.contains(full) {
                vistos.insert(full.to_string());
                saida.push(p);
            }
        }
    }
    Ok(saida)
}

/// `fonte_amd`: preenche os candidatos da fonte oficial da AMD.
pub fn fonte_amd(
    acesso: &dyn Acesso,
    _sistema: &Sistema,
    devs: &mut [Dispositivo],
) -> Result<String, Erro> {
    let pacotes = amd_pacotes(acesso)?;
    let mut achados: Vec<String> = Vec::new();
    for d in devs.iter_mut() {
        if !eh_amd_video(d) {
            continue;
        }
        let sku = amd_sku(d);
        let aceitos: Vec<&Value> = pacotes
            .iter()
            .filter(|p| {
                let tem_sku = p
                    .get("skus")
                    .and_then(Value::as_array)
                    .map(|lista| lista.iter().any(|s| s.as_str() == Some(&sku)))
                    .unwrap_or(false);
                let estavel_pkg = estavel(&{
                    let mut c = Candidato::novo(Origem::Amd, "", "");
                    c.titulo = p
                        .get("edition")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    c.versao = p
                        .get("externalbuildversion")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    c
                });
                !sku.is_empty() && tem_sku && estavel_pkg
            })
            .collect();
        if aceitos.is_empty() {
            achados.push(format!(
                "{} ({}): não consta na lista de placas do Adrenalin WHQL",
                d.nome,
                if sku.is_empty() { "sem ID" } else { &sku }
            ));
            continue;
        }
        // `max` do Python: o primeiro vence no empate.
        let mut escolhido = aceitos[0];
        for p in aceitos.iter().skip(1) {
            let atual = amd_num(
                escolhido
                    .get("internalbuildversion")
                    .and_then(Value::as_str),
            );
            let novo = amd_num(p.get("internalbuildversion").and_then(Value::as_str));
            if novo > atual {
                escolhido = p;
            }
        }
        let p = escolhido;
        let url = p.get("fullbuild").and_then(Value::as_str).unwrap_or("");
        if !no_dominio(url, &["amd.com", "ati.com"]) {
            achados.push(format!("{}: link fora do domínio da AMD, ignorado", d.nome));
            continue;
        }
        d.amd_release = Some(if d.id.is_empty() {
            String::new()
        } else {
            acesso.amd_versao_instalada(&d.id)
        });
        // O f-string do Python imprime `None` no cid/título; já a versão comparável usa `or ""`.
        let ext = texto_json(p.get("externalbuildversion"));
        let interna = p
            .get("internalbuildversion")
            .and_then(Value::as_str)
            .unwrap_or("");
        let mut c = Candidato::novo(
            Origem::Amd,
            "AMD (site oficial)",
            format!(
                "{} {ext}",
                p.get("edition")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("AMD Software: Adrenalin Edition")
            ),
        );
        c.cid = format!("AMD:{ext}");
        c.versao = Some(interna.split('-').next().unwrap_or("").to_string());
        c.amd_version = p
            .get("externalbuildversion")
            .and_then(Value::as_str)
            .map(str::to_string);
        c.data = p
            .get("releasedate")
            .and_then(Value::as_str)
            .map(str::to_string);
        c.provedor = Some("Advanced Micro Devices".to_string());
        c.id_casado = Some(sku.clone());
        c.nivel = Nivel::Fabricante;
        c.url = Some(url.to_string());
        c.arquivo = Some(url.rsplit('/').next().unwrap_or("").to_string());
        c.assinante = Some("Advanced Micro Devices".to_string());
        c.readme = Some(
            p.get("releasenotes")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        );
        c.categoria = Some("Display".to_string());
        c.manual = Some(
            "a AMD só libera o download pelo site dela: use o botão 'Abrir site da AMD'"
                .to_string(),
        );
        c.pagina = Some(
            p.get("releasenotes")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("https://www.amd.com/en/support/download/drivers.html")
                .to_string(),
        );
        let tamanho_mb = p
            .get("fullbuildfilesize")
            .map(|v| match v {
                Value::String(s) => s.parse::<f64>().unwrap_or(0.0),
                Value::Number(n) => n.as_f64().unwrap_or(0.0),
                _ => 0.0,
            })
            .unwrap_or(0.0);
        c.tamanho = (tamanho_mb * 1e6) as u64;
        d.candidatos.push(c);
        achados.push(format!(
            "{} ({sku}): Adrenalin {ext}{}",
            d.nome,
            if d.amd_release.as_deref().unwrap_or("").is_empty() {
                " (versão instalada não informada pelo driver: não comparado)"
            } else {
                ""
            }
        ));
    }
    Ok(if achados.is_empty() {
        "ok - nenhuma placa AMD".to_string()
    } else {
        format!("ok - {}", achados.join("; "))
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::AcessoFalso;
    use dp_core::windows::drivers::{avaliar, Status};

    fn indice() -> String {
        r#"{
          "ADDL_VERSION":"1.0",
          "Consumer_Whql_Win10":{"version":"26.20.29.02-261116a","url":"https://www2.ati.com/drivers/installer/json/DrvDldDetails_Consumer_WHQL_Win11.json"},
          "Consumer_Beta_Win10":{"version":"26.20.31.01","url":"https://www2.ati.com/drivers/installer/json/beta.json"}
        }"#
        .to_string()
    }

    fn pacotes() -> String {
        r#"[
          {"edition":"AMD Software: Adrenalin Edition","externalbuildversion":"26.11.2",
           "internalbuildversion":"26.20.29.02-261116a-206168C-AMD-Software-Adrenalin-Edition",
           "fullbuild":"https://www2.ati.com/drivers/whql-amd-software-adrenalin-edition-26.11.2-win11-c.exe",
           "fullbuildfilesize":"1678.32","releasedate":"11/18/2026",
           "releasenotes":"https://www.amd.com/en/resources/support-articles/release-notes/rn-rad-win-26-11-2.html",
           "skus":["7480-CF","73FF-C7","15BF-C1"]},
          {"edition":"AMD Software: Adrenalin Edition","externalbuildversion":"25.9.1",
           "internalbuildversion":"25.10.13.01-250901a-Legacy",
           "fullbuild":"https://www2.ati.com/drivers/legacy-25.9.1.exe",
           "skus":["1636-C7","15D8-C1"]}
        ]"#
        .to_string()
    }

    fn placa(dev: &str, rev: &str) -> Dispositivo {
        let mut d = super::super::dispositivo_de_teste(
            &[
                &format!("PCI\\VEN_1002&DEV_{dev}&SUBSYS_0E361002&REV_{rev}"),
                &format!("PCI\\VEN_1002&DEV_{dev}"),
            ],
            "DISPLAY",
            "oem30.inf",
            "32.0.21020.1001",
        );
        d.nome = "AMD Radeon RX 7600".into();
        d
    }

    #[test]
    fn placa_na_lista_recebe_o_whql_mais_novo() {
        let acesso = AcessoFalso::novo();
        acesso.responder("version.json", indice().as_bytes());
        acesso.responder("DrvDldDetails", pacotes().as_bytes());
        acesso.powershell("Get-PnpDeviceProperty", "26.10.20.01-260810a-ABC\n");
        let mut devs = vec![placa("7480", "CF")];
        let r = fonte_amd(&acesso, &Sistema::default(), &mut devs).unwrap();
        assert!(r.contains("26.11.2"));
        avaliar(&mut devs[0]);
        assert_eq!(devs[0].status, Status::Atualizar);
        let c = &devs[0].candidatos[devs[0].melhor.unwrap()];
        assert_eq!(c.origem, Origem::Amd);
        assert_eq!(c.amd_version.as_deref(), Some("26.11.2"));
        assert!(devs[0].motivo.contains("site da AMD"));
        assert!(!acesso.baixados().iter().any(|u| u.contains("beta")));
    }

    #[test]
    fn placa_fora_da_lista_nao_recebe_nada() {
        let acesso = AcessoFalso::novo();
        acesso.responder("version.json", indice().as_bytes());
        acesso.responder("DrvDldDetails", pacotes().as_bytes());
        let mut devs = vec![placa("9999", "00")];
        let r = fonte_amd(&acesso, &Sistema::default(), &mut devs).unwrap();
        assert!(r.contains("não consta"));
        assert!(devs[0].candidatos.is_empty());
    }
}
