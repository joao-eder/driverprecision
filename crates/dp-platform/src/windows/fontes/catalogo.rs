//! Fonte: Catálogo da Microsoft (`catalog.update.microsoft.com`).
//!
//! A busca do site é textual; por isso o pacote só é aceito quando o Hardware ID do aparelho
//! aparece **literalmente** na lista oficial de Hardware IDs da página do update. É a última fonte
//! (prioridade 2) e a que mais rejeita: o que não confere é contado, não vira candidato.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use dp_core::windows::drivers::{
    driver_de_classe, especificidade, vtuple, x64, Candidato, Dispositivo, Especificidade, Nivel,
    Origem, Sistema, CLASSES_CRITICAS,
};
use dp_core::Erro;
use regex::Regex;
use sha1::{Digest, Sha1};

use super::{cached, texto_sem_tags, Acesso};
use crate::windows::rede::url;
use crate::windows::texto;

const CAT_SEARCH: &str = "https://www.catalog.update.microsoft.com/Search.aspx?q=";

/// Uma linha da busca do Catálogo.
#[derive(Debug, Clone, Default)]
pub struct Linha {
    pub id: String,
    pub title: String,
    pub products: String,
    pub classif: String,
    pub date: String,
    pub version: String,
    pub size: u64,
    os_score: i32,
}

/// O detalhe oficial de um update.
#[derive(Debug, Clone, Default)]
pub struct Detalhe {
    pub hwids: HashSet<String>,
    pub provider: String,
    pub manufacturer: String,
    pub model: String,
    pub version: String,
}

/// O texto de uma célula da tabela (`_cell`).
fn celula(row: &str, uid: &str, c: u8) -> String {
    let rx = Regex::new(&format!(r#"(?is)id="{uid}_C{c}_R\d+"[^>]*>(.*?)</td>"#))
        .expect("regex da célula do catálogo");
    match rx.captures(row) {
        Some(cap) => texto::unescape(&texto_sem_tags(&cap[1])).trim().to_string(),
        None => String::new(),
    }
}

/// `catalogo_busca`: as linhas da busca do Catálogo para um Hardware ID.
pub fn catalogo_busca(acesso: &dyn Acesso, q: &str) -> Result<Vec<Linha>, Erro> {
    let digest = Sha1::digest(q.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let key = &hex[..16];
    let url = format!("{CAT_SEARCH}{}", url::quote(q));
    let dados = cached(
        acesso,
        &url,
        &format!("mucat_{key}.html"),
        24.0,
        Duration::from_secs(45),
    )?;
    let t = String::from_utf8_lossy(&dados).into_owned();
    let row_rx = Regex::new(r#"(?is)<tr id="([0-9a-f-]{36})_R\d+".*?</tr>"#)
        .expect("regex das linhas do catálogo");
    let mut rows = Vec::new();
    for cap in row_rx.captures_iter(&t) {
        let uid = cap[1].to_string();
        let row = cap.get(0).map(|m| m.as_str()).unwrap_or("");
        let size_rx = Regex::new(&format!(r#"(?is)id="{uid}_originalSize">(\d+)<"#))
            .expect("regex do tamanho do catálogo");
        let size = size_rx
            .captures(row)
            .and_then(|c| c[1].parse::<u64>().ok())
            .unwrap_or(0);
        rows.push(Linha {
            id: uid.clone(),
            title: texto::normaliza_espacos(&celula(row, &uid, 1)),
            products: texto::normaliza_espacos(&celula(row, &uid, 2)),
            classif: celula(row, &uid, 3),
            date: celula(row, &uid, 4),
            version: celula(row, &uid, 5),
            size,
            os_score: 0,
        });
    }
    Ok(rows)
}

/// `catalogo_detalhe`: a lista oficial de Hardware IDs, o provedor e a versão real.
pub fn catalogo_detalhe(acesso: &dyn Acesso, uid: &str) -> Result<Detalhe, Erro> {
    let dados = cached(
        acesso,
        &format!("https://www.catalog.update.microsoft.com/ScopedViewInline.aspx?updateid={uid}"),
        &format!("mucat_det_{uid}.html"),
        24.0 * 7.0,
        Duration::from_secs(45),
    )?;
    let t = String::from_utf8_lossy(&dados).into_owned();

    // A lista de Hardware IDs fica num bloco entre `driverhwIDs` e o fim do bloco.
    let mut hwids: HashSet<String> = HashSet::new();
    if let Some(i) = t.find(r#"id="driverhwIDs""#) {
        let j = t[i..].find("</div>\r\n            </div>").map(|j| i + j);
        let fim = match j {
            Some(f) if f > 0 => f,
            _ => (i + 2_000_000).min(t.len()),
        };
        let bloco = &t[i..fim];
        let div_rx = Regex::new(r#"(?s)<div style="padding-bottom: 0.3em;">\s*(.*?)\s*</div>"#)
            .expect("regex dos Hardware IDs do catálogo");
        for cap in div_rx.captures_iter(bloco) {
            let valor = texto::unescape(cap[1].trim()).trim().to_uppercase();
            if !valor.is_empty() {
                hwids.insert(valor);
            }
        }
    }
    let mut txt = texto::unescape(&texto_sem_tags(&t));
    txt = texto::normaliza_espacos(&txt);

    let campo = |rotulo: &str| -> String {
        let rx = Regex::new(&format!(
            r#"(?s){}\s*:\s*(.*?)\s+(?:Driver |Version|More information|Support Url|Company)"#,
            regex::escape(rotulo)
        ))
        .expect("regex de campo do catálogo");
        match rx.captures(&txt) {
            Some(cap) => cap[1].trim().to_string(),
            None => String::new(),
        }
    };
    let ver_rx = Regex::new(r"(?s)Driver Provider:.*?Version:\s*(\S+)")
        .expect("regex da versão do catálogo");
    let version = ver_rx
        .captures(&txt)
        .map(|c| c[1].to_string())
        .unwrap_or_default();

    Ok(Detalhe {
        hwids,
        provider: campo("Driver Provider"),
        manufacturer: campo("Driver Manufacturer"),
        model: campo("Driver Model"),
        version,
    })
}

/// `_alvo_catalogo`: vale procurar este aparelho no Catálogo?
pub fn alvo_catalogo(d: &Dispositivo) -> bool {
    if d.sem_driver && !d.hwids.is_empty() {
        return true;
    }
    if !matches!(
        d.barramento.as_str(),
        "PCI" | "USB" | "HDAUDIO" | "INTELAUDIO" | "ACPI" | "BTH" | "SD" | "HID"
    ) {
        return false;
    }
    if d.candidatos
        .iter()
        .any(|c| c.origem == Origem::Oem && c.nivel == Nivel::Exato)
    {
        return false;
    }
    if d.inbox && driver_de_classe(d) {
        return false;
    }
    !d.inbox
        || CLASSES_CRITICAS.contains(&d.classe.as_str())
        || matches!(
            d.barramento.as_str(),
            "PCI" | "ACPI" | "HDAUDIO" | "INTELAUDIO"
        )
}

/// O nível de confiança de um ID casado (`especificidade` -> `level`).
fn nivel(hit: &str) -> Nivel {
    match especificidade(hit) {
        Especificidade::Exato => Nivel::Exato,
        Especificidade::Chip => Nivel::Chip,
    }
}

#[derive(Debug, Default)]
struct Contagem {
    buscas: usize,
    rejeitados: usize,
    aceitos: usize,
}

/// Procura um dispositivo no Catálogo. Devolve os candidatos aceitos (até 2) e atualiza a contagem.
fn busca_dispositivo(
    acesso: &dyn Acesso,
    sistema: &Sistema,
    d: &Dispositivo,
    limite: usize,
    contagem: &Mutex<Contagem>,
) -> Vec<Candidato> {
    let w = dp_core::windows::drivers::win_major(sistema);
    // No Python: `for hid in d["hwids"][:3]` com o limite global de buscas.
    let rx_versao = Regex::new(r"\d+(?:\.\d+){2,3}").expect("regex de versão do catálogo");
    for hid in d.hwids.iter().take(3) {
        if contagem.lock().expect("contagem").buscas >= limite {
            break;
        }
        if !hid.contains('&') && matches!(d.barramento.as_str(), "PCI" | "HDAUDIO" | "INTELAUDIO") {
            break;
        }
        contagem.lock().expect("contagem").buscas += 1;

        let rows = catalogo_busca(acesso, hid).unwrap_or_default();
        let mut ok: Vec<Linha> = Vec::new();
        for mut r in rows {
            let txt = format!("{} {}", r.title, r.products).to_uppercase();
            if x64(sistema)
                && txt.contains("ARM64")
                && !txt.contains("X64")
                && !txt.contains("AMD64")
            {
                continue;
            }
            if txt.contains(&format!("WINDOWS {w}")) {
                r.os_score = 2;
            } else if txt.contains("WINDOWS 10") || txt.contains("WINDOWS 11") {
                r.os_score = 1;
            } else {
                continue;
            }
            if vtuple(Some(&r.version)).is_empty() || r.version.to_lowercase() == "n/a" {
                r.version = rx_versao
                    .find_iter(&r.title)
                    .map(|m| m.as_str())
                    .last()
                    .unwrap_or("")
                    .to_string();
            }
            ok.push(r);
        }
        // `sort(..., reverse=True)` do Python: decrescente e estável entre iguais.
        ok.sort_by(|a, b| {
            (b.os_score, vtuple(Some(&b.version))).cmp(&(a.os_score, vtuple(Some(&a.version))))
        });

        let mut aceitos = 0usize;
        let mut novos = Vec::new();
        for r in ok.iter().take(6) {
            let Some(det) = catalogo_detalhe(acesso, &r.id).ok() else {
                continue;
            };
            let casados: Vec<&String> = if det.hwids.is_empty() {
                Vec::new()
            } else {
                d.mids.iter().filter(|h| det.hwids.contains(*h)).collect()
            };
            let provedor = det.provider.to_lowercase();
            if casados.is_empty() || provedor == "microsoft" || provedor == "microsoft corporation"
            {
                contagem.lock().expect("contagem").rejeitados += 1;
                continue;
            }
            let m = casados[0].clone();
            aceitos += 1;
            contagem.lock().expect("contagem").aceitos += 1;

            let mut c = Candidato::novo(
                Origem::Catalogo,
                "Microsoft Update Catalog",
                r.title.clone(),
            );
            c.cid = format!("CAT:{}", r.id);
            c.versao = Some(if det.version.is_empty() {
                r.version.clone()
            } else {
                det.version.clone()
            });
            c.data = Some(r.date.clone());
            c.tamanho = r.size;
            c.id_casado = Some(m.clone());
            c.nivel = nivel(&m);
            c.categoria = Some(r.classif.clone());
            c.produtos = Some(r.products.clone());
            c.uid = Some(r.id.clone());
            c.provedor = Some(det.provider.clone());
            c.modelo = Some(det.model.clone());
            c.url = Some(format!(
                "https://www.catalog.update.microsoft.com/ScopedViewInline.aspx?updateid={}",
                r.id
            ));
            novos.push(c);
            if aceitos >= 2 {
                break;
            }
        }
        if !novos.is_empty() {
            return novos;
        }
    }
    Vec::new()
}

/// `fonte_catalogo`: confirma os pacotes do Catálogo pela lista oficial de Hardware IDs.
pub fn fonte_catalogo(
    acesso: &dyn Acesso,
    sistema: &Sistema,
    devs: &mut [Dispositivo],
    limite: usize,
) -> Result<String, Erro> {
    let alvo: Vec<usize> = devs
        .iter()
        .enumerate()
        .filter(|(_, d)| alvo_catalogo(d))
        .map(|(i, _)| i)
        .collect();
    let contagem = Mutex::new(Contagem::default());
    let resultados: Mutex<Vec<(usize, Vec<Candidato>)>> = Mutex::new(Vec::new());
    let cursor = AtomicUsize::new(0);

    // O `ThreadPoolExecutor(6)` do Python: até 6 dispositivos ao mesmo tempo.
    let trabalhadores = 6.min(alvo.len());
    if trabalhadores > 0 {
        std::thread::scope(|s| {
            for _ in 0..trabalhadores {
                s.spawn(|| loop {
                    let k = cursor.fetch_add(1, Ordering::Relaxed);
                    if k >= alvo.len() {
                        break;
                    }
                    let i = alvo[k];
                    let cands = busca_dispositivo(acesso, sistema, &devs[i], limite, &contagem);
                    resultados.lock().expect("resultados").push((i, cands));
                });
            }
        });
    }
    for (i, cands) in resultados.into_inner().expect("resultados") {
        devs[i].candidatos.extend(cands);
    }
    let c = contagem.into_inner().expect("contagem");
    Ok(format!(
        "ok - {} dispositivos, {} buscas; {} pacotes confirmados pela lista oficial de Hardware IDs, {} rejeitados (ID não confere ou genérico Microsoft)",
        alvo.len(),
        c.buscas,
        c.aceitos,
        c.rejeitados
    ))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::AcessoFalso;

    fn busca_html(uid: &str, title: &str, products: &str, version: &str, classif: &str) -> String {
        format!(
            r##"<table><tr id="{uid}_R0">
<td id="{uid}_C1_R0"><a href="#">{title}</a></td>
<td id="{uid}_C2_R0">{products}</td>
<td id="{uid}_C3_R0">{classif}</td>
<td id="{uid}_C4_R0">11/18/2026</td>
<td id="{uid}_C5_R0">{version}</td>
<td id="{uid}_originalSize">123456</td>
</tr></table>"##
        )
    }

    fn detalhe_html(hwids: &[&str], provider: &str, version: &str) -> String {
        let lista: String = hwids
            .iter()
            .map(|h| format!("<div style=\"padding-bottom: 0.3em;\">{h}</div>"))
            .collect();
        format!(
            "<html><div id=\"driverhwIDs\">{lista}</div>\r\n            </div>\
             <div>Driver Provider: {provider} Driver Model: Modelo X Version: {version} \
             More information Support Url Company</div></html>"
        )
    }

    #[test]
    fn busca_interpreta_as_celulas() {
        let acesso = AcessoFalso::novo();
        let uid = "11111111-2222-3333-4444-555555555555";
        acesso.responder(
            "Search.aspx",
            busca_html(
                uid,
                "NVIDIA - Display - 32.0.15.6636",
                "Windows 11",
                "32.0.15.6636",
                "Drivers",
            )
            .as_bytes(),
        );
        let rows = catalogo_busca(&acesso, "PCI\\VEN_10DE&DEV_1F99").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, uid);
        assert_eq!(rows[0].title, "NVIDIA - Display - 32.0.15.6636");
        assert_eq!(rows[0].products, "Windows 11");
        assert_eq!(rows[0].version, "32.0.15.6636");
        assert_eq!(rows[0].size, 123456);
        assert_eq!(rows[0].date, "11/18/2026");
    }

    #[test]
    fn detalhe_pega_hwids_provedor_e_versao() {
        let acesso = AcessoFalso::novo();
        let uid = "11111111-2222-3333-4444-555555555555";
        acesso.responder(
            "ScopedViewInline",
            detalhe_html(
                &[
                    "PCI\\VEN_10DE&DEV_1F99&SUBSYS_3A4317AA",
                    "PCI\\VEN_10DE&DEV_1F99",
                ],
                "NVIDIA",
                "32.0.15.6636",
            )
            .as_bytes(),
        );
        let det = catalogo_detalhe(&acesso, uid).unwrap();
        assert!(det.hwids.contains("PCI\\VEN_10DE&DEV_1F99&SUBSYS_3A4317AA"));
        assert_eq!(det.provider, "NVIDIA");
        assert_eq!(det.model, "Modelo X");
        assert_eq!(det.version, "32.0.15.6636");
    }

    #[test]
    fn alvo_respeita_oem_exato_e_barramento() {
        let mut d = super::super::dispositivo_de_teste(
            &["PCI\\VEN_10DE&DEV_1F99&SUBSYS_3A4317AA"],
            "DISPLAY",
            "oem20.inf",
            "1.0",
        );
        assert!(alvo_catalogo(&d));

        d.candidatos.push({
            let mut c = Candidato::novo(Origem::Oem, "Lenovo", "x");
            c.nivel = Nivel::Exato;
            c
        });
        assert!(!alvo_catalogo(&d));

        let sem = Dispositivo {
            barramento: "UEFI".into(),
            ..Dispositivo::default()
        };
        assert!(!alvo_catalogo(&sem));

        let mut sem_driver =
            super::super::dispositivo_de_teste(&["USB\\VID_046D&PID_C52B"], "HIDCLASS", "", "");
        sem_driver.sem_driver = true;
        assert!(alvo_catalogo(&sem_driver));
    }

    #[test]
    fn fonte_so_aceita_quando_o_id_confere_e_nao_e_microsoft() {
        let acesso = AcessoFalso::novo();
        let uid = "11111111-2222-3333-4444-555555555555";
        acesso.responder(
            "Search.aspx",
            busca_html(
                uid,
                "NVIDIA - Display - 32.0.15.6636",
                "Windows 11",
                "32.0.15.6636",
                "Drivers",
            )
            .as_bytes(),
        );
        acesso.responder(
            "ScopedViewInline",
            detalhe_html(
                &["PCI\\VEN_10DE&DEV_1F99&SUBSYS_3A4317AA"],
                "NVIDIA",
                "32.0.15.6636",
            )
            .as_bytes(),
        );
        let mut devs = vec![super::super::dispositivo_de_teste(
            &["PCI\\VEN_10DE&DEV_1F99&SUBSYS_3A4317AA"],
            "DISPLAY",
            "oem20.inf",
            "27.21.14.5749",
        )];
        let r = fonte_catalogo(&acesso, &Sistema::default(), &mut devs, 150).unwrap();
        assert!(r.contains("1 pacotes confirmados"), "{r}");
        assert_eq!(devs[0].candidatos.len(), 1);
        let c = &devs[0].candidatos[0];
        assert_eq!(c.origem, Origem::Catalogo);
        assert_eq!(c.nivel, Nivel::Exato);
        assert_eq!(c.uid.as_deref(), Some(uid));
    }
}
