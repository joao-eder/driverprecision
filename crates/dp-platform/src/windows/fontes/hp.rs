//! Fonte: referência da HP (`platformList.cab` + o `.cab` de referência do Platform ID).
//!
//! A lista de plataformas diz qual arquivo de referência vale para o Windows e o idioma; o arquivo
//! de referência traz os softpaqs e os dispositivos (Hardware ID). O `DeviceId` é usado quando a
//! referência não publica `HardwareId`.

use std::collections::{HashMap, HashSet};

use dp_core::windows::drivers::{
    especificidade, especificidade_pacote, win_major, Candidato, Dispositivo, Especificidade,
    Nivel, Origem, Sistema,
};
use dp_core::Erro;
use roxmltree::Node;

use super::{cab_xml, descendentes, documento, filho, filhos, id_match, xml_texto, Acesso};

/// O texto de um elemento (`findtext`): vazio quando o elemento não existe.
fn texto_filho(no: Node, nome: &str) -> String {
    filho(no, nome)
        .map(|n| n.text().unwrap_or("").trim().to_string())
        .unwrap_or_default()
}

/// A URL no formato que o Python monta (`"https://" + url.split("://")[-1]`).
fn https(url: &str) -> String {
    format!("https://{}", url.split("://").last().unwrap_or(""))
}

/// `fonte_hp`: preenche os candidatos OEM pela referência da HP.
pub fn fonte_hp(
    acesso: &dyn Acesso,
    sistema_info: &Sistema,
    devs: &mut [Dispositivo],
    sistema: &mut Vec<Candidato>,
) -> Result<String, Erro> {
    let _ = sistema;
    let plat = sistema_info.bbproduct.trim().to_uppercase();
    if plat.chars().count() != 4
        || !plat
            .chars()
            .all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c))
    {
        return Ok(format!("BaseBoard '{plat}' não é um Platform ID HP"));
    }
    let lista = cab_xml(
        acesso,
        "https://hpia.hpcloud.hp.com/ref/platformList.cab",
        "hp_platformList.cab",
        72.0,
    )?;
    let texto_lista = xml_texto(&lista, "HP", 64)?;
    let doc_lista = documento(&texto_lista, "HP")?;
    let raiz_lista = doc_lista.root_element();
    let mut alvo: Option<Node> = None;
    for p in descendentes(raiz_lista, "Platform") {
        let ids: Vec<String> = texto_filho(p, "SystemID")
            .split(',')
            .map(|s| s.trim().to_uppercase())
            .collect();
        if ids.contains(&plat) {
            alvo = Some(p);
            break;
        }
    }
    let Some(alvo) = alvo else {
        return Ok(format!("Platform ID {plat} não consta na lista da HP"));
    };
    let w11 = win_major(sistema_info) == 11;
    let disp = sistema_info.display.to_uppercase();
    let mut oss: Vec<(bool, i64, String, String)> = Vec::new();
    for o in filhos(alvo, "OS") {
        let win11 = texto_filho(o, "IsWindows11") == "true";
        if win11 != w11 || texto_filho(o, "OSArchitecture") != "64" {
            continue;
        }
        oss.push((
            texto_filho(o, "OSReleaseIdDisplay").to_uppercase() == disp,
            texto_filho(o, "OSBuildId").parse().unwrap_or(0),
            texto_filho(o, "OSVersion"),
            texto_filho(o, "OSReleaseIdFilename"),
        ));
    }
    if oss.is_empty() {
        return Ok(format!(
            "HP não tem referência de Windows {} para {plat}",
            if w11 { 11 } else { 10 }
        ));
    }
    // `sort(reverse=True)` do Python: ordem decrescente e estável entre iguais.
    oss.sort_by(|a, b| b.cmp(a));
    let pl_low = plat.to_lowercase();
    let mut ref_doc: Option<(String, String, String)> = None;
    // A lista da HP às vezes cita versões cujo arquivo de referência não existe: tenta em ordem.
    for (_, _, osv, rid) in &oss {
        let mut candidatos_rid = Vec::new();
        for r in [rid.clone(), rid.to_lowercase(), rid.to_uppercase()] {
            if !candidatos_rid.contains(&r) {
                candidatos_rid.push(r);
            }
        }
        for r in candidatos_rid {
            let url = format!("https://hpia.hpcloud.hp.com/ref/{pl_low}/{pl_low}_64_{osv}.{r}.cab");
            let nome = format!("hp_{pl_low}_{osv}.{r}.cab");
            match cab_xml(acesso, &url, &nome, 24.0) {
                Ok(dados) => {
                    let texto = xml_texto(&dados, "HP", 64)?;
                    documento(&texto, "HP")?;
                    ref_doc = Some((texto, osv.clone(), r));
                    break;
                }
                Err(e) if e.estado_http().is_some() => continue,
                Err(e) => return Err(e),
            }
        }
        if ref_doc.is_some() {
            break;
        }
    }
    let Some((texto_ref, osv, rid)) = ref_doc else {
        return Ok(format!(
            "HP não publica arquivo de referência para {plat} neste Windows"
        ));
    };
    let doc_ref = documento(&texto_ref, "HP")?;
    let raiz_ref = doc_ref.root_element();
    let mut sp: HashMap<String, Node> = HashMap::new();
    // Py: `ref.findall("Solutions/UpdateInfo")` — só os softpaqs do nível Solutions.
    for sol in filhos(raiz_ref, "Solutions") {
        for ui in filhos(sol, "UpdateInfo") {
            let id = texto_filho(ui, "Id");
            if !id.is_empty() {
                sp.insert(id, ui);
            }
        }
    }
    let modelo = {
        let m = texto_filho(alvo, "ProductName");
        if m.is_empty() {
            plat.clone()
        } else {
            m
        }
    };
    let nome_fonte = format!("HP ({modelo}, {osv}.{rid})");
    let mut n = 0usize;
    let mut vistos: HashSet<(String, String)> = HashSet::new();

    let monta = |ui: Node, spid: &str| -> Candidato {
        let catg = texto_filho(ui, "Category");
        let url = texto_filho(ui, "Url");
        let mut c = Candidato::novo(Origem::Oem, nome_fonte.clone(), texto_filho(ui, "Name"));
        c.cid = format!("HP:{spid}");
        c.versao_pacote = Some(texto_filho(ui, "Version"));
        c.versao = Some(texto_filho(ui, "Version"));
        c.versao_e_do_pacote = true;
        c.data = Some(texto_filho(ui, "DateReleased"));
        c.categoria = Some(catg.clone());
        c.url = Some(https(&url));
        c.arquivo = Some(url.rsplit('/').next().unwrap_or("").to_string());
        c.sha256 = Some(texto_filho(ui, "SHA256").to_uppercase());
        c.tamanho = texto_filho(ui, "Size").parse().unwrap_or(0);
        c.readme = Some(https(&texto_filho(ui, "ReleaseNotesUrl")));
        c.tipo = if regex::Regex::new(r"(?i)BIOS|Firmware")
            .expect("regex de categoria")
            .is_match(&catg)
        {
            dp_core::windows::drivers::Tipo::Firmware
        } else {
            dp_core::windows::drivers::Tipo::Driver
        };
        c
    };

    for dv in descendentes(raiz_ref, "Device") {
        let mut hid = texto_filho(dv, "HardwareId").to_uppercase();
        if hid.is_empty() {
            // Algumas referências só trazem DeviceId (ID + instância).
            hid = texto_filho(dv, "DeviceId")
                .to_uppercase()
                .split('\\')
                .take(2)
                .collect::<Vec<_>>()
                .join("\\");
        }
        let refs: Vec<Option<String>> = filhos(dv, "Solutions")
            .into_iter()
            .flat_map(|s| filhos(s, "UpdateInfo"))
            .map(|u| u.attribute("IdRef").map(str::to_string))
            .collect();
        if hid.is_empty() || refs.is_empty() {
            continue;
        }
        for d in devs.iter_mut() {
            let Some(hit) = id_match(&d.mids, &hid) else {
                continue;
            };
            for r in refs.iter().flatten() {
                if !sp.contains_key(r) || vistos.contains(&(d.id.clone(), r.clone())) {
                    continue;
                }
                vistos.insert((d.id.clone(), r.clone()));
                let nivel = if especificidade(&hit) == Especificidade::Exato
                    && especificidade_pacote(&hid) == Especificidade::Exato
                {
                    Nivel::Exato
                } else {
                    Nivel::Chip
                };
                let mut c = monta(*(sp.get(r).expect("softpaq")), r);
                c.id_casado = Some(hit.clone());
                c.nivel = nivel;
                d.candidatos.push(c);
                n += 1;
            }
        }
    }
    Ok(format!(
        "ok - {} softpaqs na referência {osv}.{rid}, {n} associações",
        sp.len()
    ))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn platform_id_invalido_nao_baixa_nada() {
        let acesso = crate::windows::falso::AcessoFalso::novo();
        let s = Sistema {
            bbproduct: "XYZ".into(),
            ..Sistema::default()
        };
        let mut devs = Vec::new();
        let mut sistema = Vec::new();
        assert_eq!(
            fonte_hp(&acesso, &s, &mut devs, &mut sistema).unwrap(),
            "BaseBoard 'XYZ' não é um Platform ID HP"
        );
        assert!(acesso.baixados().is_empty());
    }

    #[test]
    fn url_vira_https() {
        assert_eq!(https("http://x/y"), "https://x/y");
        assert_eq!(https("x/y"), "https://x/y");
        assert_eq!(https(""), "https://");
    }
}
