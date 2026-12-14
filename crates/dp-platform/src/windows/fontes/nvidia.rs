//! Fonte: site oficial da NVIDIA (lista de produtos + busca de driver).
//!
//! O `nvidia.com/drivers` usa dois serviços não documentados: a lista de produtos
//! (`lookupValueSearch.aspx`) e a busca de driver (`AjaxDriverService.php`). A fonte aceita só
//! Game Ready WHQL estável, com versão no formato `NNN.NN` e link dentro do domínio da NVIDIA.

use std::time::Duration;

use dp_core::windows::drivers::{
    eh_nvidia, nv_produto, win_major, windows_de_nv, Candidato, Dispositivo, Nivel, Origem, Sistema,
};
use dp_core::Erro;
use serde_json::Value;

use super::{cached, descendentes, documento, no_dominio, texto_de, xml_texto, Acesso};
use crate::windows::rede::url;

const NV_LISTA: &str =
    "https://www.nvidia.com/Download/API/lookupValueSearch.aspx?TypeID={tipo}&ParentID={pai}";
const NV_BUSCA: &str = "https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php?func=DriverManualLookup&psid={psid}&pfid={pfid}&osID={osid}&languageCode=1033&beta=0&isWHQL=1&dch=1&upCRD=0&sort1=0&numberOfResults=1";

/// `NV_OS`: Windows 11 / Windows 10 64 bits.
fn os_nvidia(sistema: &Sistema) -> u16 {
    if win_major(sistema) == 11 {
        135
    } else {
        57
    }
}

/// `_nv_lista`: a lista de séries/produtos da NVIDIA.
fn lista(acesso: &dyn Acesso, tipo: u8, pai: &str) -> Result<Vec<(String, String)>, Erro> {
    let url = NV_LISTA
        .replace("{tipo}", &tipo.to_string())
        .replace("{pai}", pai);
    let nome = format!("nv_lista_{tipo}_{pai}.xml");
    let dados = cached(acesso, &url, &nome, 24.0 * 7.0, Duration::from_secs(40))?;
    let texto = xml_texto(&dados, "NVIDIA", 64)?;
    let doc = documento(&texto, "NVIDIA")?;
    Ok(descendentes(doc.root_element(), "LookupValue")
        .into_iter()
        .filter_map(|v| {
            let valor = texto_de(v, "Value");
            if valor.is_empty() {
                None
            } else {
                Some((texto_de(v, "Name"), valor))
            }
        })
        .collect())
}

/// O `str()` do Python para valores de JSON.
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

/// O driver devolvido pela busca da NVIDIA.
struct InfoNv {
    versao: String,
    url: String,
    nome: String,
    beta: bool,
    whql: bool,
    data: String,
    id: String,
}

/// O `str(valor or "")` do Python: nulo, falso, zero e vazio viram texto vazio.
fn ou_vazio(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => String::new(),
        Some(Value::Bool(b)) => {
            if *b {
                "True".to_string()
            } else {
                String::new()
            }
        }
        Some(outro) => outro.to_string(),
    }
}

/// `nv_driver`: a busca oficial. `None` quando a NVIDIA não devolve um link válido.
fn driver_nv(
    acesso: &dyn Acesso,
    psid: &str,
    pfid: &str,
    osid: u16,
) -> Result<Option<InfoNv>, Erro> {
    let url = NV_BUSCA
        .replace("{psid}", psid)
        .replace("{pfid}", pfid)
        .replace("{osid}", &osid.to_string());
    let dados = acesso.baixar(&url, Duration::from_secs(40))?;
    let texto = String::from_utf8_lossy(&dados);
    let json: Value =
        serde_json::from_str(&texto).map_err(|e| Erro::novo(format!("JSON da NVIDIA: {e}")))?;
    let Some(ids) = json.get("IDS").and_then(Value::as_array) else {
        return Ok(None);
    };
    for item in ids {
        let Some(info) = item.get("downloadInfo") else {
            continue;
        };
        let sucesso = info
            .get("Success")
            .map(|v| texto_json(Some(v)))
            .unwrap_or_else(|| "1".to_string());
        let link = info.get("DownloadURL").map(|v| texto_json(Some(v)));
        if sucesso != "1" || link.as_deref().unwrap_or("").is_empty() {
            continue;
        }
        return Ok(Some(InfoNv {
            versao: ou_vazio(info.get("Version")),
            url: link.unwrap_or_default(),
            nome: url::unquote(&ou_vazio(info.get("Name"))),
            beta: info
                .get("IsBeta")
                .map(|v| texto_json(Some(v)) == "1")
                .unwrap_or(false),
            whql: info
                .get("IsWHQL")
                .map(|v| texto_json(Some(v)) == "1")
                .unwrap_or(true),
            data: ou_vazio(info.get("ReleaseDateTime"))
                .chars()
                .take(40)
                .collect(),
            id: ou_vazio(info.get("ID")),
        }));
    }
    Ok(None)
}

/// `fonte_nvidia`: preenche os candidatos da fonte oficial da NVIDIA.
pub fn fonte_nvidia(
    acesso: &dyn Acesso,
    sistema: &Sistema,
    devs: &mut [Dispositivo],
) -> Result<String, Erro> {
    let series = lista(acesso, 2, "1")?;
    let rx_versao = regex::Regex::new(r"^\d{3}\.\d{2}$").expect("regex de versão NVIDIA");
    let mut achados: Vec<String> = Vec::new();
    for d in devs.iter_mut() {
        if !eh_nvidia(d) {
            continue;
        }
        let nome = d.nome.clone();
        let notebook = sistema.notebook;
        // Uma série que falha não impede as outras: o Python engole o erro de cada `_nv_lista(3)`.
        let produtos = nv_produto(&nome, notebook, &series, |psid| {
            lista(acesso, 3, psid).unwrap_or_default()
        });
        let Some((_psid, pfid, nome_prod)) = produtos else {
            achados.push(format!("{nome}: produto não encontrado na lista da NVIDIA"));
            continue;
        };
        let psid = _psid;
        let info = driver_nv(acesso, &psid, &pfid, os_nvidia(sistema))?;
        let Some(info) = info else {
            achados.push(format!("{nome_prod}: sem driver WHQL estável"));
            continue;
        };
        let versao_ok = rx_versao.is_match(&info.versao);
        if info.beta || !info.whql || !versao_ok {
            achados.push(format!("{nome_prod}: sem driver WHQL estável"));
            continue;
        }
        if !no_dominio(&info.url, &["nvidia.com"]) {
            achados.push(format!(
                "{nome_prod}: link fora do domínio da NVIDIA, ignorado"
            ));
            continue;
        }
        let prefixo = d
            .versao
            .clone()
            .unwrap_or_else(|| "32.0".to_string())
            .split('.')
            .take(2)
            .collect::<Vec<_>>()
            .join(".");
        let mut c = Candidato::novo(
            Origem::Nvidia,
            "NVIDIA (site oficial)",
            format!(
                "NVIDIA {} {} ({nome_prod})",
                if info.nome.is_empty() {
                    "Game Ready Driver"
                } else {
                    &info.nome
                },
                info.versao
            ),
        );
        c.cid = format!(
            "NV:{}",
            if info.id.is_empty() {
                &info.versao
            } else {
                &info.id
            }
        );
        c.versao = Some(windows_de_nv(&info.versao, &prefixo));
        c.nv_version = Some(info.versao.clone());
        c.data = Some(info.data.clone());
        c.provedor = Some("NVIDIA".to_string());
        c.id_casado = d.hwids.first().cloned();
        c.nivel = Nivel::Fabricante;
        c.url = Some(info.url.clone());
        c.arquivo = Some(info.url.rsplit('/').next().unwrap_or("").to_string());
        c.assinante = Some("NVIDIA".to_string());
        c.categoria = Some("Display".to_string());
        c.tamanho = 0;
        d.candidatos.push(c);
        achados.push(format!("{nome_prod}: {}", info.versao));
    }
    Ok(if achados.is_empty() {
        "ok - nenhuma placa NVIDIA".to_string()
    } else {
        format!("ok - {}", achados.join("; "))
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::AcessoFalso;
    use dp_core::windows::drivers::{avaliar, Status};

    const SERIES: &str = "<r><LookupValue><Name>GeForce RTX 30 Series (Notebooks)</Name><Value>123</Value></LookupValue>\
                          <LookupValue><Name>GeForce RTX 30 Series</Name><Value>120</Value></LookupValue></r>";
    const PRODUTOS: &str =
        "<r><LookupValue><Name>GeForce GTX 1650</Name><Value>889</Value></LookupValue></r>";

    fn resposta(versao: &str, beta: &str, whql: &str, url: &str) -> String {
        format!(
            "{{\"Success\":\"1\",\"IDS\":[{{\"downloadInfo\":{{\"Success\":\"1\",\"ID\":\"285321\",\"Name\":\"GeForce%20Game%20Ready%20Driver\",\"Version\":\"{versao}\",\"IsBeta\":\"{beta}\",\"IsWHQL\":\"{whql}\",\"ReleaseDateTime\":\"Tue Oct 21, 2025\",\"DownloadURL\":\"{url}\"}}}}]}}"
        )
    }

    fn gpu() -> Dispositivo {
        let mut d = super::super::dispositivo_de_teste(
            &[
                "PCI\\VEN_10DE&DEV_1F99&SUBSYS_3A4317AA&REV_A1",
                "PCI\\VEN_10DE&DEV_1F99",
            ],
            "DISPLAY",
            "oem20.inf",
            "27.21.14.5749",
        );
        d.nome = "NVIDIA GeForce GTX 1650".into();
        d
    }

    #[test]
    fn driver_whql_vira_candidato() {
        let acesso = AcessoFalso::novo();
        acesso.cache("nv_lista_2_1.xml", SERIES.as_bytes());
        acesso.cache("nv_lista_3_123.xml", PRODUTOS.as_bytes());
        acesso.responder(
            "AjaxDriverService",
            resposta(
                "581.57",
                "0",
                "1",
                "https://us.download.nvidia.com/Windows/581.57/581.57-notebook-win10-win11-64bit-international-dch-whql.exe",
            )
            .as_bytes(),
        );
        let mut devs = vec![gpu()];
        let r = fonte_nvidia(
            &acesso,
            &Sistema {
                build: 26100,
                notebook: true,
                ..Sistema::default()
            },
            &mut devs,
        )
        .unwrap();
        assert!(r.contains("581.57"));
        let c = devs[0]
            .candidatos
            .iter()
            .find(|c| c.origem == Origem::Nvidia)
            .unwrap();
        assert_eq!(c.nv_version.as_deref(), Some("581.57"));
        assert_eq!(c.assinante.as_deref(), Some("NVIDIA"));
        assert_eq!(c.provedor.as_deref(), Some("NVIDIA"));
        avaliar(&mut devs[0]);
        assert_eq!(devs[0].status, Status::Atualizar);
    }

    #[test]
    fn beta_whql_ou_link_estranho_sao_recusados() {
        for (beta, whql, url) in [
            ("1", "1", "https://us.download.nvidia.com/x.exe"),
            ("0", "0", "https://us.download.nvidia.com/x.exe"),
            ("0", "1", "https://exemplo.com/x.exe"),
        ] {
            let acesso = AcessoFalso::novo();
            acesso.cache("nv_lista_2_1.xml", SERIES.as_bytes());
            acesso.cache("nv_lista_3_123.xml", PRODUTOS.as_bytes());
            acesso.responder(
                "AjaxDriverService",
                resposta("581.57", beta, whql, url).as_bytes(),
            );
            let mut devs = vec![gpu()];
            fonte_nvidia(&acesso, &Sistema::default(), &mut devs).unwrap();
            assert!(devs[0].candidatos.is_empty());
        }
    }

    #[test]
    fn placa_amd_nao_consulta_a_nvidia() {
        let acesso = AcessoFalso::novo();
        acesso.cache("nv_lista_2_1.xml", SERIES.as_bytes());
        let mut devs = vec![super::super::dispositivo_de_teste(
            &["PCI\\VEN_8086&DEV_3EA0&SUBSYS_229217AA"],
            "DISPLAY",
            "oem1.inf",
            "1.0",
        )];
        assert_eq!(
            fonte_nvidia(&acesso, &Sistema::default(), &mut devs).unwrap(),
            "ok - nenhuma placa NVIDIA"
        );
        assert!(devs[0].candidatos.is_empty());
    }
}
