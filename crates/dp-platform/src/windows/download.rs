//! O download dos pacotes (`baixar_um`, `url_download_catalogo`) com hash e assinatura.
//!
//! O arquivo só fica no disco depois de passar por três conferências, como no Python: o nome
//! não escapa da pasta, o SHA-256/MD5 bate com o catálogo do fabricante e a assinatura
//! Authenticode é válida (e do signatário esperado, quando o catálogo diz qual é).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dp_core::windows::drivers::Candidato;
use dp_core::Erro;

use super::fontes::Acesso;
use super::hash::{md5_arquivo, sha256_arquivo};
use super::otimizacao::Sistema;

/// `re.sub(r"[^\w.-]", "_", cid)`: o nome da pasta de cada pacote.
pub fn pasta_do_cid(cid: &str) -> String {
    cid.chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// `urllib.parse.urlencode` para um único campo (o `DownloadDialog.aspx`).
pub fn urlencode(campos: &[(&str, &str)]) -> String {
    let mut partes = Vec::new();
    for (nome, valor) in campos {
        partes.push(format!("{}={}", quote_plus(nome), quote_plus(valor)));
    }
    partes.join("&")
}

fn quote_plus(s: &str) -> String {
    let mut saida = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => {
                saida.push(b as char)
            }
            b' ' => saida.push('+'),
            outro => {
                saida.push('%');
                saida.push_str(&format!("{outro:02X}"));
            }
        }
    }
    saida
}

/// `url_download_catalogo`: o link direto que o Catálogo da Microsoft devolve.
pub fn url_download_catalogo(acesso: &dyn Acesso, uid: &str) -> Result<String, Erro> {
    let update =
        format!(r#"[{{"size": 0, "languages": "", "uidInfo": "{uid}", "updateID": "{uid}"}}]"#);
    let corpo = urlencode(&[("updateIDs", &update)]);
    let html = acesso.postar(
        "https://www.catalog.update.microsoft.com/DownloadDialog.aspx",
        corpo.as_bytes(),
        Duration::from_secs(120),
    )?;
    let texto = String::from_utf8_lossy(&html);
    let re = regex::Regex::new(r"\.url\s*=\s*'([^']+)'").expect("regex do catálogo");
    re.captures(&texto)
        .map(|c| c[1].to_string())
        .ok_or_else(|| Erro::novo("Catálogo não retornou link de download"))
}

/// Um nome de arquivo vindo do catálogo: simples, sem barra, sem unidade e sem `..`.
fn nome_seguro(nome: &str) -> bool {
    !nome.is_empty()
        && nome != "."
        && nome != ".."
        && !nome.contains('/')
        && !nome.contains('\\')
        && !(nome.len() >= 2
            && nome.as_bytes()[1] == b':'
            && nome.as_bytes()[0].is_ascii_alphabetic())
}

/// `baixar_um`: baixa, confere o hash e a assinatura e apaga o que não passar.
///
/// Devolve `Ok(None)` para o Windows Update (ele baixa e valida sozinho na instalação).
pub fn baixar_um(
    sistema: &dyn Sistema,
    acesso: &dyn Acesso,
    c: &Candidato,
    saida: &Path,
) -> Result<Option<PathBuf>, Erro> {
    if c.tipo == dp_core::windows::drivers::Tipo::Firmware {
        return Err(Erro::novo(
            "BIOS/firmware não é baixado nem instalado pelo programa: use a página do fabricante",
        ));
    }
    if c.origem == dp_core::windows::drivers::Origem::Wu {
        sistema.log(&format!(
            "  {}: Windows Update baixa e valida sozinho na instalação.",
            c.cid
        ));
        return Ok(None);
    }
    let url = if c.origem == dp_core::windows::drivers::Origem::Catalogo {
        let uid = c
            .uid
            .as_deref()
            .ok_or_else(|| Erro::novo(format!("candidato {} sem updateID", c.cid)))?;
        url_download_catalogo(acesso, uid)?
    } else {
        c.url
            .clone()
            .ok_or_else(|| Erro::novo(format!("candidato {} sem URL", c.cid)))?
    };
    let dest = saida.join("drivers").join(pasta_do_cid(&c.cid));
    fs::create_dir_all(&dest).map_err(Erro::from)?;
    let nome = c
        .arquivo
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| {
            url.rsplit('/')
                .next()
                .unwrap_or("")
                .split('?')
                .next()
                .unwrap_or("")
                .to_string()
        });
    if !nome_seguro(&nome) {
        return Err(Erro::novo("catálogo não informa um nome de arquivo válido"));
    }
    let arq = dest.join(&nome);
    let dest_real = dest.canonicalize().map_err(Erro::from)?;
    let symlink = arq
        .symlink_metadata()
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    let pai_real = arq
        .canonicalize()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    if symlink || (arq.exists() && pai_real.as_deref() != Some(dest_real.as_path())) {
        return Err(Erro::novo("caminho do download fora da pasta de destino"));
    }
    if !arq.exists() {
        sistema.log(&format!("  baixando {url}"));
        let tmp = PathBuf::from(format!("{}.part", arq.display()));
        acesso.baixar_para(&url, &tmp, Duration::from_secs(120))?;
        fs::rename(&tmp, &arq).map_err(Erro::from)?;
    }
    if let Some(esperado) = c.sha256.as_deref().filter(|s| !s.is_empty()) {
        let h = sha256_arquivo(&arq).map_err(Erro::from)?;
        if h != esperado.to_uppercase() {
            let _ = fs::remove_file(&arq);
            return Err(Erro::novo(format!(
                "SHA-256 não confere ({h}) - arquivo apagado"
            )));
        }
        sistema.log("  SHA-256 confere com o catálogo do fabricante");
    } else if let Some(esperado) = c.md5.as_deref().filter(|s| !s.is_empty()) {
        let h = md5_arquivo(&arq).map_err(Erro::from)?;
        if h != esperado.to_uppercase() {
            let _ = fs::remove_file(&arq);
            return Err(Erro::novo(format!(
                "MD5 não confere ({h}) - arquivo apagado"
            )));
        }
        sistema.log("  MD5 confere com o catálogo do fabricante");
    }
    let (estado, assunto) = acesso.assinatura(&arq)?;
    if estado != "Valid" {
        let tamanho = fs::metadata(&arq).map(|m| m.len()).unwrap_or(0);
        let inicio: Vec<u8> = fs::read(&arq)
            .map(|b| b.into_iter().take(2).collect())
            .unwrap_or_default();
        let _ = fs::remove_file(&arq);
        return Err(Erro::novo(
            dp_core::windows::instalacao::assinatura_invalida(&estado, tamanho, &inicio),
        ));
    }
    if let Some(esperado) = c.assinante.as_deref().filter(|s| !s.is_empty()) {
        if !assunto.to_lowercase().contains(&esperado.to_lowercase()) {
            let _ = fs::remove_file(&arq);
            return Err(Erro::novo(format!(
                "assinado por '{assunto}', não por {esperado} - arquivo apagado"
            )));
        }
    }
    sistema.log(&format!("  Assinatura válida: {assunto}"));
    Ok(Some(arq))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::{AcessoFalso, SistemaFalso};
    use dp_core::windows::drivers::{Nivel, Origem, Tipo};

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(crate::windows::texto::nome_temporario(&format!(
            "dp_dl_{nome}_"
        )));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn cand() -> Candidato {
        Candidato {
            cid: "LEN:abc".into(),
            origem: Origem::Oem,
            nome_fonte: "Lenovo".into(),
            titulo: "Driver".into(),
            url: Some("https://example.com/pkg.exe".into()),
            arquivo: Some("pkg.exe".into()),
            nivel: Nivel::Exato,
            tipo: Tipo::Driver,
            ..Candidato::default()
        }
    }

    fn acesso_ok() -> (AcessoFalso, SistemaFalso) {
        let a = AcessoFalso::novo();
        a.responder("pkg.exe", b"MZ dados");
        a.powershell(
            "Get-AuthenticodeSignature",
            r#"{"st":"Valid","sub":"CN=Lenovo"}"#,
        );
        (a, SistemaFalso::novo())
    }

    #[test]
    fn baixa_e_confere_a_assinatura() {
        let saida = pasta("ok");
        let (a, s) = acesso_ok();
        let arq = baixar_um(&s, &a, &cand(), &saida).unwrap().unwrap();
        assert_eq!(fs::read(&arq).unwrap(), b"MZ dados");
        assert!(s.logs().iter().any(|l| l.contains("Assinatura válida")));
        let _ = fs::remove_dir_all(&saida);
    }

    #[test]
    fn nome_que_escapa_da_pasta_e_recusado() {
        let saida = pasta("fora");
        let (a, s) = acesso_ok();
        for nome in ["../evil.exe", "/abs.exe", r"C:\x.exe", "..", "."] {
            let mut c = cand();
            c.arquivo = Some(nome.into());
            assert!(baixar_um(&s, &a, &c, &saida).is_err(), "{nome}");
        }
        let _ = fs::remove_dir_all(&saida);
    }

    #[test]
    fn hash_errado_apaga_o_arquivo() {
        let saida = pasta("hash");
        let (a, s) = acesso_ok();
        let mut c = cand();
        c.sha256 = Some("00".repeat(32));
        let erro = baixar_um(&s, &a, &c, &saida).unwrap_err();
        assert!(erro.to_string().contains("SHA-256 não confere"));
        assert!(!saida
            .join("drivers")
            .join("LEN_abc")
            .join("pkg.exe")
            .exists());
        let _ = fs::remove_dir_all(&saida);
    }

    #[test]
    fn assinatura_invalida_apaga_e_diz_o_tipo() {
        let saida = pasta("assin");
        let a = AcessoFalso::novo();
        a.responder("pkg.exe", b"<html>");
        a.powershell(
            "Get-AuthenticodeSignature",
            r#"{"st":"NotSigned","sub":null}"#,
        );
        let s = SistemaFalso::novo();
        let erro = baixar_um(&s, &a, &cand(), &saida).unwrap_err();
        assert!(erro.to_string().contains("não é um programa"));
        assert!(!saida
            .join("drivers")
            .join("LEN_abc")
            .join("pkg.exe")
            .exists());
        let _ = fs::remove_dir_all(&saida);
    }

    #[test]
    fn signatario_errado_apaga() {
        let saida = pasta("signer");
        let (a, s) = acesso_ok();
        let mut c = cand();
        c.assinante = Some("NVIDIA".into());
        let erro = baixar_um(&s, &a, &c, &saida).unwrap_err();
        assert!(erro.to_string().contains("não por NVIDIA"));
        let _ = fs::remove_dir_all(&saida);
    }

    #[test]
    fn windows_update_e_firmware_nao_baixam() {
        let saida = pasta("wu");
        let (a, s) = acesso_ok();
        let mut c = cand();
        c.origem = Origem::Wu;
        assert!(baixar_um(&s, &a, &c, &saida).unwrap().is_none());
        let mut c = cand();
        c.tipo = Tipo::Firmware;
        assert!(baixar_um(&s, &a, &c, &saida).is_err());
        let _ = fs::remove_dir_all(&saida);
    }

    #[test]
    fn o_link_do_catalogo_sai_do_html() {
        let a = AcessoFalso::novo();
        a.responder(
            "DownloadDialog.aspx",
            b"<script>document.getElementById('x').url = 'https://catalog.example/x.cab';</script>",
        );
        let url = url_download_catalogo(&a, "abc").unwrap();
        assert_eq!(url, "https://catalog.example/x.cab");
        assert!(a.baixados()[0].contains("DownloadDialog.aspx"));
    }

    #[test]
    fn o_urlencode_e_o_do_python() {
        let s = urlencode(&[("updateIDs", r#"[{"size": 0}]"#)]);
        assert_eq!(s, "updateIDs=%5B%7B%22size%22%3A+0%7D%5D");
    }
}
