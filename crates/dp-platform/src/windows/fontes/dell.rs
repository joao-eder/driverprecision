//! Fonte: catálogo da Dell (`CatalogPC.cab`) pelo System ID (SystemSKU).
//!
//! O catálogo lista pacotes por modelo (`Model/systemID`) e sistema operacional. Os pacotes de
//! BIOS/firmware são contados mas não viram candidato (o programa não instala firmware). Quando a
//! Dell não informa Hardware ID, o pacote entra na lista "do modelo" para conferência pelo nome.

use dp_core::windows::drivers::{win_major, Candidato, Dispositivo, Nivel, Origem, Sistema};
use dp_core::Erro;

use super::{
    atributo, cab_xml, descendentes, documento, filhos, id_match, texto_de, xml_texto, Acesso,
};

/// `DELL_OS`: os códigos de sistema operacional por versão do Windows.
fn dell_os(build: u32) -> (&'static str, &'static str) {
    let s = Sistema {
        build,
        ..Sistema::default()
    };
    if win_major(&s) == 11 {
        ("W21P4", "W11TM")
    } else {
        ("W10P4", "WT64A")
    }
}

/// O atributo como o `dict.get` do Python: ausente vira o texto "None".
fn attr_ou_none(no: roxmltree::Node, nome: &str) -> String {
    no.attribute(nome).unwrap_or("None").to_string()
}

/// `datetime.strptime(rel, "%B %d, %Y").strftime("%Y-%m-%d")`; devolve o original se não casar.
fn data_dell(rel: &str) -> String {
    let partes: Vec<&str> = rel.split_whitespace().collect();
    if partes.len() != 3 {
        return rel.to_string();
    }
    let mes = match partes[0].to_lowercase().as_str() {
        "january" => "01",
        "february" => "02",
        "march" => "03",
        "april" => "04",
        "may" => "05",
        "june" => "06",
        "july" => "07",
        "august" => "08",
        "september" => "09",
        "october" => "10",
        "november" => "11",
        "december" => "12",
        _ => return rel.to_string(),
    };
    let dia: u32 = match partes[1].trim_end_matches(',').parse() {
        Ok(d) => d,
        Err(_) => return rel.to_string(),
    };
    let ano: u32 = match partes[2].parse() {
        Ok(a) => a,
        Err(_) => return rel.to_string(),
    };
    format!("{ano:04}-{mes}-{dia:02}")
}

/// `fonte_dell`: preenche os candidatos OEM do SKU e a lista de pacotes do modelo.
pub fn fonte_dell(
    acesso: &dyn Acesso,
    sistema_info: &Sistema,
    devs: &mut [Dispositivo],
    sistema: &mut Vec<Candidato>,
) -> Result<String, Erro> {
    let sku = sistema_info.sku.trim().to_uppercase();
    if sku.chars().count() != 4
        || !sku
            .chars()
            .all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c))
    {
        return Ok(format!("SystemSKU '{sku}' não é um System ID Dell"));
    }
    let xml = cab_xml(
        acesso,
        "https://downloads.dell.com/catalog/CatalogPC.cab",
        "dell_CatalogPC.cab",
        24.0,
    )?;
    let texto = xml_texto(&xml, "Dell", 64)?;
    let doc = documento(&texto, "Dell")?;
    let raiz = doc.root_element();
    let oscodes = dell_os(sistema_info.build);
    let mut n = 0usize;
    let mut tot = 0usize;

    for sc in descendentes(raiz, "SoftwareComponent") {
        let modelo_ok = descendentes(sc, "Model")
            .into_iter()
            .any(|m| atributo(m, "systemID").to_uppercase() == sku);
        if !modelo_ok {
            continue;
        }
        let os_ok = descendentes(sc, "OperatingSystem").into_iter().any(|o| {
            let codigo = atributo(o, "osCode");
            codigo == oscodes.0 || codigo == oscodes.1
        });
        if !os_ok {
            continue;
        }
        let ctype = filhos(sc, "ComponentType")
            .first()
            .map(|ct| atributo(*ct, "value"))
            .unwrap_or_default();
        if !matches!(ctype.as_str(), "DRVR" | "BIOS" | "FRMW") {
            continue;
        }
        tot += 1;
        let name = texto_de(sc, "Name/Display");
        let catg = texto_de(sc, "Category/Display");
        let rel = data_dell(&atributo(sc, "releaseDate"));
        let path = atributo(sc, "path");
        let mut base = Candidato::novo(Origem::Oem, format!("Dell (SKU {sku})"), name);
        base.cid = format!("DELL:{}", attr_ou_none(sc, "releaseID"));
        base.versao_pacote = Some(format!(
            "{} ({})",
            attr_ou_none(sc, "vendorVersion"),
            attr_ou_none(sc, "dellVersion")
        ));
        base.versao = sc.attribute("vendorVersion").map(str::to_string);
        base.data = Some(rel);
        base.categoria = Some(catg);
        base.url = Some(format!("https://downloads.dell.com/{path}"));
        base.arquivo = Some(path.rsplit('/').next().unwrap_or("").to_string());
        base.md5 = Some(atributo(sc, "hashMD5").to_uppercase());
        base.tamanho = atributo(sc, "size").parse().unwrap_or(0);
        base.tipo = if matches!(ctype.as_str(), "BIOS" | "FRMW") {
            dp_core::windows::drivers::Tipo::Firmware
        } else {
            dp_core::windows::drivers::Tipo::Driver
        };
        // Py: `sc.find("ImportantInfo").get("URL") if existe else ""`; o atributo ausente é None.
        base.readme = match filhos(sc, "ImportantInfo").first() {
            None => Some(String::new()),
            Some(ii) => ii.attribute("URL").map(str::to_string),
        };

        let mut pcis = Vec::new();
        for pi in descendentes(sc, "PCIInfo") {
            let ven = atributo(pi, "vendorID").to_uppercase();
            let dev = atributo(pi, "deviceID").to_uppercase();
            let sv = atributo(pi, "subVendorID").to_uppercase();
            let sd = atributo(pi, "subDeviceID").to_uppercase();
            if !ven.is_empty() && !dev.is_empty() {
                let mut id = format!("PCI\\VEN_{ven}&DEV_{dev}");
                if !sv.is_empty() && !sd.is_empty() {
                    id.push_str(&format!("&SUBSYS_{sd}{sv}"));
                }
                pcis.push(id);
            }
        }
        if matches!(ctype.as_str(), "BIOS" | "FRMW") {
            continue;
        }
        let mut casou = false;
        for d in devs.iter_mut() {
            for pid in &pcis {
                if let Some(hit) = id_match(&d.mids, pid) {
                    let mut c = base.clone();
                    c.id_casado = Some(hit);
                    c.nivel = if pid.contains("SUBSYS") {
                        Nivel::Exato
                    } else {
                        Nivel::Modelo
                    };
                    d.candidatos.push(c);
                    casou = true;
                    n += 1;
                    break;
                }
            }
        }
        if !casou && pcis.is_empty() {
            // Dell não informa HWID para este pacote: aplicável ao modelo, conferir pelo nome.
            let mut c = base;
            c.id_casado = Some(format!("modelo {sku}"));
            c.nivel = Nivel::Modelo;
            c.status = Some("VERIFICAR".to_string());
            c.note =
                Some("Dell não publica Hardware ID deste pacote; compare pelo nome".to_string());
            sistema.push(c);
        }
    }
    Ok(format!(
        "ok - {tot} pacotes para o SKU {sku}, {n} associações"
    ))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn data_no_formato_do_python() {
        assert_eq!(data_dell("November 18, 2026"), "2026-11-18");
        assert_eq!(data_dell("January 05, 2024"), "2024-01-05");
        assert_eq!(data_dell("18/11/2026"), "18/11/2026");
    }

    #[test]
    fn sku_invalido_nao_baixa_nada() {
        let acesso = crate::windows::falso::AcessoFalso::novo();
        let s = Sistema {
            sku: "XYZ".into(),
            ..Sistema::default()
        };
        let mut devs = Vec::new();
        let mut sistema = Vec::new();
        assert_eq!(
            fonte_dell(&acesso, &s, &mut devs, &mut sistema).unwrap(),
            "SystemSKU 'XYZ' não é um System ID Dell"
        );
        assert!(acesso.baixados().is_empty());
    }
}
