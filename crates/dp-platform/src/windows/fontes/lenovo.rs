//! Fonte: catálogo da Lenovo (Machine Type do modelo).
//!
//! O catálogo (`{MT}_{Win11|Win10}.xml`) lista pacotes; cada pacote aponta para um descritor que
//! traz os Hardware IDs e a versão do driver. O checksum do descritor é conferido com SHA-256 e
//! o pacote sem Hardware ID (BIOS, firmware, utilitário) é ignorado, como no Python.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use dp_core::windows::drivers::{
    especificidade_pacote, limpa_ver, Candidato, Dispositivo, Especificidade, Nivel, Origem,
    Sistema,
};
use dp_core::Erro;
use sha2::{Digest, Sha256};

use super::{
    atributo, cached, descendentes, documento, filho, filhos, segundos, texto_de, texto_do_no,
    texto_ou, wins_do_sistema, xml_texto, Acesso,
};

/// Uma entrada do catálogo: onde baixar o descritor, a categoria e o checksum.
struct Entrada {
    local: String,
    categoria: String,
    checksum: String,
}

/// O resultado de baixar um descritor.
struct Baixado {
    local: String,
    categoria: String,
    dados: Vec<u8>,
}

/// `fonte_lenovo`: preenche os candidatos OEM dos dispositivos com o catálogo do modelo.
pub fn fonte_lenovo(
    acesso: &dyn Acesso,
    sistema: &Sistema,
    devs: &mut [Dispositivo],
) -> Result<String, Erro> {
    let model = sistema.model.trim().to_uppercase();
    let mt: String = model.chars().take(4).collect();
    if mt.chars().count() != 4
        || !mt
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return Ok("modelo sem Machine Type reconhecível".to_string());
    }
    let mut cat = None;
    let mut osu = "";
    for w in wins_do_sistema(sistema) {
        let url = format!("https://download.lenovo.com/catalog/{mt}_{w}.xml");
        let nome = format!("lenovo_{mt}_{w}.xml");
        match cached(acesso, &url, &nome, 24.0, segundos(90)) {
            Ok(dados) => {
                cat = Some(dados);
                osu = w;
                break;
            }
            Err(e) if e.estado_http().is_some() => continue,
            Err(e) => return Err(e),
        }
    }
    let Some(cat) = cat else {
        return Ok(format!(
            "Lenovo não publica catálogo para MT {mt} (linha consumer?)"
        ));
    };

    let texto_cat = xml_texto(&cat, "Lenovo", 64)?;
    let doc = documento(&texto_cat, "Lenovo")?;
    let raiz = doc.root_element();
    let entradas: Vec<Entrada> = filhos(raiz, "package")
        .into_iter()
        .map(|p| Entrada {
            local: filho(p, "location")
                .and_then(|n| n.text())
                .unwrap_or("")
                .trim()
                .to_string(),
            categoria: filho(p, "category")
                .and_then(|n| n.text())
                .unwrap_or("")
                .trim()
                .to_string(),
            checksum: texto_de(p, "checksum"),
        })
        .collect();

    let total_pacotes = entradas.len();
    let baixados = baixa_em_grupos(acesso, &entradas);

    let nome_fonte = format!("Lenovo ({mt}, {osu})");
    let mut associacoes = 0usize;
    for b in baixados.into_iter().flatten() {
        let Some((
            pid,
            titulo,
            versao_pacote,
            data,
            base,
            arquivo,
            sha,
            tamanho,
            extrair,
            instalar,
            rc,
            readme,
            kind,
            manual,
            ids,
            versoes,
        )) = interpreta_descriptor(&b)
        else {
            continue;
        };
        let categoria = b.categoria;
        let _ = kind;
        if ids.is_empty() {
            continue; // pacote sem Hardware ID: BIOS, firmware, utilitário
        }
        for d in devs.iter_mut() {
            let mut hits: Vec<(String, String)> = Vec::new();
            for i in &ids {
                if let Some(h) = super::id_match(&d.mids, i) {
                    hits.push((h, i.clone()));
                }
            }
            if hits.is_empty() {
                continue;
            }
            // `bool(drv_ver.get(id))` no Python: a versão vazia conta como ausente.
            let tem_versao = |id: &str| versoes.get(id).map(|v| !v.is_empty()).unwrap_or(false);
            hits.sort_by(|a, b| {
                let ka = (a.0.chars().count(), tem_versao(&a.1));
                let kb = (b.0.chars().count(), tem_versao(&b.1));
                kb.cmp(&ka)
            });
            let (hit, key) = hits[0].clone();
            let v = versoes
                .get(&key)
                .filter(|v| !v.is_empty())
                .or_else(|| {
                    hits.iter()
                        .find_map(|(_, i)| versoes.get(i).filter(|v| !v.is_empty()))
                })
                .cloned()
                .unwrap_or_default();
            let mut c = Candidato::novo(Origem::Oem, nome_fonte.clone(), titulo.clone());
            c.cid = format!("LEN:{pid}");
            c.versao_pacote = versao_pacote.clone();
            c.versao = Some(limpa_ver(
                Some(if v.is_empty() {
                    versao_pacote.as_deref().unwrap_or("")
                } else {
                    &v
                }),
                d.versao.as_deref(),
            ));
            c.versao_e_do_pacote = v.is_empty();
            c.data = Some(data.clone());
            c.categoria = Some(categoria.clone());
            c.url = Some(if arquivo.is_empty() {
                String::new()
            } else {
                format!("{base}/{arquivo}")
            });
            c.arquivo = Some(arquivo.clone());
            c.sha256 = Some(sha.clone());
            c.tamanho = tamanho;
            c.extrair = Some(extrair.clone());
            c.install = Some(instalar.clone());
            c.install_rc = Some(rc.clone());
            c.readme = Some(readme.clone());
            c.manual = manual.clone();
            c.nivel = if d.hwids.contains(&hit) {
                if especificidade_pacote(&key) == Especificidade::Exato {
                    Nivel::Exato
                } else {
                    Nivel::Chip
                }
            } else {
                Nivel::Modelo
            };
            c.id_casado = Some(hit);
            d.candidatos.push(c);
            associacoes += 1;
        }
    }
    Ok(format!(
        "ok - {total_pacotes} pacotes do modelo, {associacoes} associações"
    ))
}

type Descriptor = (
    String,
    String,
    Option<String>,
    String,
    String,
    String,
    String,
    u64,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Vec<String>,
    HashMap<String, String>,
);

/// Interpreta o descritor do pacote (XML da Lenovo). `None` quando o XML não serve.
#[allow(clippy::type_complexity)]
fn interpreta_descriptor(b: &Baixado) -> Option<Descriptor> {
    let mut dados = b.dados.clone();
    if dados.starts_with(&[0xef, 0xbb, 0xbf]) {
        dados.drain(0..3);
    }
    let bruto = String::from_utf8_lossy(&dados).into_owned();
    // O Python remove a instrução `<?pcdDescriptor ...?>` antes de interpretar.
    let bruto = regex::Regex::new(r"(?s)<\?pcdDescriptor[^>]*\?>")
        .expect("regex do descritor Lenovo")
        .replace_all(&bruto, "")
        .into_owned();
    let doc = documento(&bruto, &format!("Lenovo {}", b.local)).ok()?;
    let p = doc.root_element();
    // O f-string do Python imprime `None` quando o atributo não existe.
    let pid = p
        .attribute("id")
        .map(str::to_string)
        .unwrap_or_else(|| "None".to_string());
    let titulo = texto_de(p, "Title/Desc");
    let pver = p.attribute("version").map(str::to_string);
    let data = texto_de(p, "ReleaseDate");
    let base = b
        .local
        .rsplit_once('/')
        .map(|(x, _)| x.to_string())
        .unwrap_or_default();
    let inst = filho(p, "Files")
        .and_then(|n| filho(n, "Installer"))
        .and_then(|n| filho(n, "File"));
    let fname = inst.map(|n| texto_de(n, "Name")).unwrap_or_default();
    let sha = inst
        .map(|n| texto_de(n, "CRC").to_uppercase())
        .unwrap_or_default();
    let tamanho = inst
        .map(|n| texto_ou(n, "Size", "0"))
        .unwrap_or_else(|| "0".to_string())
        .parse::<u64>()
        .ok()?;
    let extrair = texto_de(p, "ExtractCommand");
    let instalar = texto_de(p, "Install/Cmdline");
    let rc = filho(p, "Install")
        .map(|n| atributo(n, "rc"))
        .filter(|r| !r.is_empty())
        .unwrap_or_else(|| "0".to_string());
    let readme = filho(p, "Files")
        .and_then(|n| filho(n, "Readme"))
        .and_then(|n| filho(n, "File"))
        .map(|n| format!("{base}/{}", texto_de(n, "Name")))
        .unwrap_or_default();
    let kind = if regex::Regex::new(r"(?i)BIOS|Firmware")
        .expect("regex de categoria")
        .is_match(&b.categoria)
    {
        "firmware"
    } else {
        "driver"
    };
    let manual = filho(p, "Reboot")
        .filter(|n| matches!(atributo(*n, "type").as_str(), "1" | "4" | "5"))
        .map(|_| {
            "o instalador da Lenovo reinicia o PC sozinho; instale à parte, com tudo salvo"
                .to_string()
        });

    let mut ids: Vec<String> = Vec::new();
    let mut versoes: HashMap<String, String> = HashMap::new();
    for drvel in descendentes(p, "_Driver") {
        let hid = texto_de(drvel, "HardwareID").to_uppercase();
        if !hid.is_empty() {
            if !ids.contains(&hid) {
                ids.push(hid.clone());
            }
            versoes.insert(
                hid,
                texto_de(drvel, "Version").trim_end_matches('^').to_string(),
            );
        }
    }
    for pn in descendentes(p, "_PnPID") {
        let texto = texto_do_no(pn).to_uppercase();
        if !texto.is_empty() && !ids.contains(&texto) {
            ids.push(texto);
        }
    }
    Some((
        pid,
        titulo,
        pver,
        data,
        base,
        fname,
        sha,
        tamanho,
        extrair,
        instalar,
        rc,
        readme,
        kind.to_string(),
        manual,
        ids,
        versoes,
    ))
}

/// Baixa os descritores num pool de 8 (o `ThreadPoolExecutor(8)` do Python), mantendo a ordem.
fn baixa_em_grupos(acesso: &dyn Acesso, entradas: &[Entrada]) -> Vec<Option<Baixado>> {
    let n = entradas.len();
    let mut saida: Vec<Option<Baixado>> = (0..n).map(|_| None).collect();
    let resultados: Mutex<Vec<(usize, Option<Baixado>)>> = Mutex::new(Vec::new());
    let cursor = AtomicUsize::new(0);
    let trabalhadores = 8.min(n);
    if trabalhadores > 0 {
        std::thread::scope(|s| {
            for _ in 0..trabalhadores {
                s.spawn(|| loop {
                    let i = cursor.fetch_add(1, Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    let r = baixa_uma(acesso, &entradas[i]);
                    resultados.lock().expect("descritores").push((i, r));
                });
            }
        });
    }
    for (i, r) in resultados.into_inner().expect("descritores") {
        saida[i] = r;
    }
    saida
}

/// Baixa um descritor e confere o SHA-256 quando o catálogo informa o checksum.
fn baixa_uma(acesso: &dyn Acesso, e: &Entrada) -> Option<Baixado> {
    let arquivo = e.local.rsplit('/').next().unwrap_or("");
    let nome = format!("lenovo_pkg_{arquivo}");
    let confere = |dados: &[u8]| -> bool {
        if e.checksum.is_empty() {
            return true;
        }
        let digest = Sha256::digest(dados);
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        hex == e.checksum.to_lowercase()
    };
    let mut dados = cached(acesso, &e.local, &nome, 72.0, segundos(90)).ok()?;
    if !confere(&dados) {
        acesso.cache_apagar(&nome);
        dados = acesso.baixar(&e.local, segundos(60)).ok()?;
        if !confere(&dados) {
            return None;
        }
    }
    Some(Baixado {
        local: e.local.clone(),
        categoria: e.categoria.clone(),
        dados,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn machine_type_invalido_nao_consulta_a_rede() {
        let s = dp_core::windows::drivers::Sistema {
            model: "XYZ".into(),
            ..dp_core::windows::drivers::Sistema::default()
        };
        let acesso = crate::windows::falso::AcessoFalso::novo();
        let mut devs = Vec::new();
        assert_eq!(
            fonte_lenovo(&acesso, &s, &mut devs).unwrap(),
            "modelo sem Machine Type reconhecível"
        );
    }
}
