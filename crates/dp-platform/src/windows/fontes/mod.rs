//! As fontes de driver do Windows: busca, download, cache e interpretação dos catálogos.
//!
//! As **decisões** ficam no `dp-core` ([`dp_core::windows::drivers`]); aqui ficam as fontes que
//! fazem I/O: Lenovo, Dell, HP, NVIDIA, AMD, Windows Update e o Catálogo da Microsoft. Cada fonte
//! preenche os [`Candidato`] do dispositivo e o `dp-core` decide (`avaliar`).
//!
//! O I/O fica atrás de [`Acesso`] (cache, download, `.cab` e PowerShell). A implementação de
//! verdade só existe no Windows; os testes usam um falso, sem rede. O XML é lido com
//! `roxmltree`, recusando DTD/entidades e documentos acima do tamanho esperado, como o Python.

pub mod amd;
pub mod catalogo;
pub mod dell;
pub mod hp;
pub mod lenovo;
pub mod nvidia;
pub mod wu;

use std::path::Path;
use std::time::Duration;

use dp_core::windows::drivers::{Candidato, Dispositivo, Sistema};
use dp_core::Erro;
use regex::Regex;
use roxmltree::{Document, Node};

use super::rede::{glob, url};
use super::texto;

/// O que as fontes precisam da máquina: cache em disco, download, extração de `.cab` e o
/// PowerShell. `Sync` porque as fontes baixam vários pacotes ao mesmo tempo.
pub trait Acesso: Sync {
    /// O conteúdo do cache, se ainda estiver dentro do `ttl_h` (horas).
    fn cache_ler(&self, nome: &str, ttl_h: f64) -> Option<Vec<u8>>;
    /// Publica o conteúdo no cache (escrita atômica).
    fn cache_gravar(&self, nome: &str, dados: &[u8]) -> Result<(), Erro>;
    /// Apaga um item do cache (usado quando o checksum não confere).
    fn cache_apagar(&self, nome: &str);
    /// `http_get`: 3 tentativas, 404 sem nova tentativa.
    fn baixar(&self, url: &str, timeout: Duration) -> Result<Vec<u8>, Erro>;
    /// Extrai o maior arquivo de dentro do `.cab` já baixado com `cached`.
    fn expandir_cab(&self, nome: &str) -> Result<Vec<u8>, Erro>;
    /// O Windows PowerShell 5.1.
    fn powershell(&self, script: &str, timeout: Duration) -> Result<String, Erro>;

    /// `urlopen_seguro` gravando o corpo direto no arquivo; devolve a URL final. O padrão baixa
    /// para a memória; o acesso real usa o fluxo do transporte.
    fn baixar_para(&self, url: &str, destino: &Path, timeout: Duration) -> Result<String, Erro> {
        let dados = self.baixar(url, timeout)?;
        crate::windows::arquivos::gravar_atomico(destino, &dados).map_err(Erro::from)?;
        Ok(url.to_string())
    }

    /// `http_get` com corpo (o `DownloadDialog.aspx` do Catálogo). O padrão não suporta.
    fn postar(&self, url: &str, _corpo: &[u8], _timeout: Duration) -> Result<Vec<u8>, Erro> {
        Err(Erro::novo(format!("POST não suportado para {url}")))
    }

    /// `expand_cab`: extrai o `.cab` inteiro para a pasta (o `pnputil` do Catálogo).
    fn expandir(&self, arquivo: &Path, _destino: &Path) -> Result<(), Erro> {
        Err(Erro::novo(format!(
            "não sei extrair o .cab {}",
            arquivo.display()
        )))
    }

    /// `assinatura`: o status e o assunto do certificado Authenticode.
    fn assinatura(&self, caminho: &Path) -> Result<(String, String), Erro> {
        let p = caminho.to_string_lossy().replace('\'', "''");
        let ps = format!(
            "$s=Get-AuthenticodeSignature -LiteralPath '{p}';\
             [pscustomobject]@{{st=[string]$s.Status;sub=$s.SignerCertificate.Subject}}|ConvertTo-Json -Compress"
        );
        let saida = self.powershell(&ps, Duration::from_secs(120))?;
        let valor: serde_json::Value = serde_json::from_str(&saida)
            .map_err(|e| Erro::novo(format!("JSON da assinatura: {e}")))?;
        let texto = |nome: &str| {
            valor
                .get(nome)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        Ok((texto("st"), texto("sub")))
    }

    /// `amd_versao_instalada`: a versão de lançamento gravada pelo driver instalado.
    fn amd_versao_instalada(&self, instance_id: &str) -> String {
        let ps = format!(
            "$k=(Get-PnpDeviceProperty -InstanceId '{}' -KeyName DEVPKEY_Device_Driver).Data;\
             (Get-ItemProperty \"HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Class\\$k\" -ErrorAction Stop).ReleaseVersion",
            instance_id.replace('\'', "''")
        );
        match self.powershell(&ps, Duration::from_secs(60)) {
            Ok(saida) => {
                let saida = texto::strip_python(&saida);
                saida.lines().last().unwrap_or("").trim().to_string()
            }
            Err(_) => String::new(),
        }
    }
}

/// O `cached` do Python: cache dentro do TTL; senão baixa e grava.
pub fn cached(
    acesso: &dyn Acesso,
    url: &str,
    nome: &str,
    ttl_h: f64,
    timeout: Duration,
) -> Result<Vec<u8>, Erro> {
    if let Some(dados) = acesso.cache_ler(nome, ttl_h) {
        return Ok(dados);
    }
    let dados = acesso.baixar(url, timeout)?;
    acesso.cache_gravar(nome, &dados)?;
    Ok(dados)
}

/// O `cab_xml` do Python: baixa o `.cab` (com cache), extrai e devolve o XML de dentro.
pub fn cab_xml(acesso: &dyn Acesso, url: &str, nome: &str, ttl_h: f64) -> Result<Vec<u8>, Erro> {
    cached(acesso, url, nome, ttl_h, Duration::from_secs(180))?;
    acesso.expandir_cab(nome)
}

/// `id_match`: casa um ID do pacote com os Hardware IDs do dispositivo (aceita curinga `*`/`?`).
///
/// Fica aqui (e não no núcleo) porque só as fontes usam; o casamento de texto é o `fnmatch` do
/// [`glob`], já portado na etapa 2.
pub fn id_match(dev_ids: &[String], pkg_id: &str) -> Option<String> {
    let pid = pkg_id.trim().to_uppercase();
    if pid.is_empty() {
        return None;
    }
    let curinga = pid.contains('*') || pid.contains('?');
    for d in dev_ids {
        if *d == pid || (curinga && glob::fnmatchcase(d, &pid)) {
            return Some(d.clone());
        }
    }
    if !pid.contains('\\') {
        // Lenovo usa IDs sem barramento (ex.: VEN_10EC&DEV_0257): casa como trecho completo.
        let rx =
            Regex::new(&format!(r"[\\&]{}(&|$)", regex::escape(&pid))).expect("regex de id_match");
        for d in dev_ids {
            if rx.is_match(d) {
                return Some(d.clone());
            }
        }
    }
    None
}

/// `_no_dominio`: HTTPS e host igual ou subdomínio de um dos domínios.
pub fn no_dominio(endereco: &str, dominios: &[&str]) -> bool {
    let Ok(partes) = url::urlsplit(endereco) else {
        return false;
    };
    let host = url::hostname(&partes.netloc)
        .unwrap_or_default()
        .to_lowercase();
    let host = host.trim_end_matches('.');
    partes.esquema == "https"
        && dominios
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// O XML dos catálogos: recusa DTD/entidades e documento acima do tamanho esperado, e devolve o
/// texto já decodificado (BOM removido).
pub fn xml_texto(dados: &[u8], origem: &str, max_mb: u64) -> Result<String, Erro> {
    if dados.len() as u64 > max_mb << 20 {
        return Err(Erro::novo(format!(
            "XML de {origem} maior que o esperado ({} MB)",
            dados.len() / 1_000_000
        )));
    }
    let texto = decodificar(dados);
    let sem_espaco = texto
        .to_lowercase()
        .replace([' ', '\t', '\r', '\n', '\u{b}', '\u{c}'], "");
    if sem_espaco.contains("<!doctype") || sem_espaco.contains("<!entity") {
        return Err(Erro::novo(format!(
            "XML de {origem} com DTD/entidades, recusado"
        )));
    }
    Ok(texto)
}

/// Decodifica o XML do catálogo respeitando o BOM e a declaração `encoding` (o `ET.fromstring`
/// aceita UTF-16; os catálogos reais são UTF-8, mas não custa aceitar os dois).
fn decodificar(dados: &[u8]) -> String {
    const BOM8: &[u8] = &[0xEF, 0xBB, 0xBF];
    if let Some(resto) = dados.strip_prefix(BOM8) {
        return String::from_utf8_lossy(resto).into_owned();
    }
    let le = |b: &[u8]| -> String {
        let unidades: Vec<u16> = b
            .chunks_exact(2)
            .map(|par| u16::from_le_bytes([par[0], par[1]]))
            .collect();
        String::from_utf16_lossy(&unidades)
    };
    let be = |b: &[u8]| -> String {
        let unidades: Vec<u16> = b
            .chunks_exact(2)
            .map(|par| u16::from_be_bytes([par[0], par[1]]))
            .collect();
        String::from_utf16_lossy(&unidades)
    };
    if let Some(resto) = dados.strip_prefix(&[0xFF, 0xFE]) {
        return le(resto);
    }
    if let Some(resto) = dados.strip_prefix(&[0xFE, 0xFF]) {
        return be(resto);
    }
    // Sem BOM: a declaração `<?xml` fica em bytes alternados quando é UTF-16.
    if dados.starts_with(&[b'<', 0]) {
        le(dados)
    } else if dados.starts_with(&[0, b'<']) {
        be(dados)
    } else {
        String::from_utf8_lossy(dados).into_owned()
    }
}

/// Interpreta o XML já validado por [`xml_texto`].
pub fn documento<'a>(texto: &'a str, origem: &str) -> Result<Document<'a>, Erro> {
    Document::parse(texto).map_err(|e| Erro::novo(format!("XML de {origem} inválido: {e}")))
}

/// O primeiro filho com este nome.
pub fn filho<'a, 'input>(no: Node<'a, 'input>, nome: &str) -> Option<Node<'a, 'input>> {
    no.children()
        .find(|n| n.is_element() && n.tag_name().name() == nome)
}

/// Os filhos diretos com este nome.
pub fn filhos<'a, 'input>(no: Node<'a, 'input>, nome: &str) -> Vec<Node<'a, 'input>> {
    no.children()
        .filter(|n| n.is_element() && n.tag_name().name() == nome)
        .collect()
}

/// Os descendentes com este nome (o `iter` do ElementTree).
pub fn descendentes<'a, 'input>(no: Node<'a, 'input>, nome: &str) -> Vec<Node<'a, 'input>> {
    no.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == nome)
        .collect()
}

/// O texto do primeiro elemento no caminho `a/b/c`, com `trim` (o `_txt` do Python).
pub fn texto_de(no: Node, caminho: &str) -> String {
    let mut atual = no;
    for parte in caminho.split('/') {
        match filho(atual, parte) {
            Some(f) => atual = f,
            None => return String::new(),
        }
    }
    atual.text().unwrap_or("").trim().to_string()
}

/// O `_txt` com valor padrão.
pub fn texto_ou(no: Node, caminho: &str, padrao: &str) -> String {
    let t = texto_de(no, caminho);
    if t.is_empty() {
        padrao.to_string()
    } else {
        t
    }
}

/// O atributo como texto (vazio quando não existe).
pub fn atributo(no: Node, nome: &str) -> String {
    no.attribute(nome).unwrap_or("").to_string()
}

/// Devolve o texto do nó, se houver.
pub fn texto_do_no(no: Node) -> String {
    no.text().unwrap_or("").trim().to_string()
}

/// As versões do Windows em que procurar o catálogo Lenovo (`wins`).
pub fn wins_do_sistema(sistema: &Sistema) -> Vec<&'static str> {
    if dp_core::windows::drivers::win_major(sistema) == 11 {
        vec!["Win11", "Win10"]
    } else {
        vec!["Win10"]
    }
}

/// Um candidato do Lenovo/Dell/HP já com os campos comuns; as fontes completam o resto.
pub fn candidato_base(
    origem: dp_core::windows::drivers::Origem,
    nome_fonte: String,
    titulo: String,
) -> Candidato {
    Candidato::novo(origem, nome_fonte, titulo)
}

/// Um dispositivo sem os candidatos (usado nos testes das fontes).
#[allow(dead_code)]
pub fn dispositivo_de_teste(hwids: &[&str], classe: &str, inf: &str, versao: &str) -> Dispositivo {
    let hw: Vec<String> = hwids.iter().map(|h| h.to_uppercase()).collect();
    Dispositivo {
        id: hw.first().cloned().unwrap_or_default(),
        nome: hw.first().cloned().unwrap_or_default(),
        classe: classe.to_string(),
        barramento: hw
            .first()
            .and_then(|h| h.split('\\').next())
            .unwrap_or("")
            .to_string(),
        hwids: hw.clone(),
        mids: hw,
        inbox: !inf.to_lowercase().starts_with("oem"),
        sem_driver: inf.is_empty(),
        inf: Some(inf.to_string()),
        versao: Some(versao.to_string()),
        ..Dispositivo::default()
    }
}

/// O nome do arquivo de uma URL.
pub fn nome_do_arquivo(endereco: &str) -> String {
    endereco.rsplit('/').next().unwrap_or("").to_string()
}

/// Os segundos de um `timeout` em `Duration`.
pub fn segundos(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// `texto.unescape` + remoção de tags, como no `catalogo_busca`.
pub fn texto_sem_tags(html: &str) -> String {
    let sem_tags = Regex::new(r"(?s)<[^>]+>")
        .expect("regex de tags")
        .replace_all(html, " ");
    texto::unescape(&sem_tags).trim().to_string()
}

/// Junta os espaços repetidos (`re.sub(r"\s+", " ", s)`).
pub fn normaliza_espacos(s: &str) -> String {
    texto::normaliza_espacos(s)
}

/// Os bytes do `.cab` são do Windows; só a plataforma real extrai.
#[cfg(windows)]
mod real {
    use super::*;
    use std::collections::HashMap;
    use std::fs;
    use std::time::SystemTime;

    use crate::windows::arquivos::Pastas;
    use crate::windows::comandos::{self, ComandosReal};
    use crate::windows::rede::{http_get, http_get_para, PedidoGet, TransporteReal};
    use crate::windows::registro::RegistroReal;

    /// O acesso de verdade: cache em `Pastas.cache`, `http_get` e o `expand.exe`.
    pub struct AcessoReal {
        pub pastas: Pastas,
    }

    impl AcessoReal {
        pub fn novo(pastas: Pastas) -> Self {
            AcessoReal { pastas }
        }

        fn caminho(&self, nome: &str) -> std::path::PathBuf {
            self.pastas.cache.join(nome)
        }

        fn ambiente() -> HashMap<String, String> {
            let mut ambiente = HashMap::new();
            for (chave, valor) in std::env::vars_os() {
                ambiente.insert(
                    chave.to_string_lossy().into_owned(),
                    valor.to_string_lossy().into_owned(),
                );
            }
            ambiente
        }
    }

    impl Acesso for AcessoReal {
        fn cache_ler(&self, nome: &str, ttl_h: f64) -> Option<Vec<u8>> {
            let caminho = self.caminho(nome);
            let meta = fs::metadata(&caminho).ok()?;
            let idade = meta
                .modified()
                .ok()
                .and_then(|m| SystemTime::now().duration_since(m).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(f64::MAX);
            if idade < ttl_h * 3600.0 {
                fs::read(caminho).ok()
            } else {
                None
            }
        }

        fn cache_gravar(&self, nome: &str, dados: &[u8]) -> Result<(), Erro> {
            crate::windows::arquivos::gravar_atomico(&self.caminho(nome), dados).map_err(Erro::from)
        }

        fn cache_apagar(&self, nome: &str) {
            let _ = fs::remove_file(self.caminho(nome));
        }

        fn baixar(&self, url: &str, timeout: Duration) -> Result<Vec<u8>, Erro> {
            let ambiente = Self::ambiente();
            let pedido = PedidoGet::nova(url, timeout);
            http_get(&TransporteReal, &ambiente, &RegistroReal, &pedido)
        }

        fn baixar_para(
            &self,
            url: &str,
            destino: &Path,
            timeout: Duration,
        ) -> Result<String, Erro> {
            let ambiente = Self::ambiente();
            let pedido = PedidoGet::nova(url, timeout);
            http_get_para(&TransporteReal, &ambiente, &RegistroReal, &pedido, destino)
        }

        fn postar(&self, url: &str, corpo: &[u8], timeout: Duration) -> Result<Vec<u8>, Erro> {
            let ambiente = Self::ambiente();
            let cabecalhos = [(
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            )];
            let pedido = PedidoGet {
                url,
                timeout,
                dados: Some(corpo.to_vec()),
                cabecalhos: &cabecalhos,
            };
            http_get(&TransporteReal, &ambiente, &RegistroReal, &pedido)
        }

        fn expandir(&self, arquivo: &Path, destino: &Path) -> Result<(), Erro> {
            fs::create_dir_all(destino).map_err(Erro::from)?;
            let expand = self.pastas.sys32.join("expand.exe");
            let mut comando = std::process::Command::new(&expand);
            comando.args(["-F:*"]).arg(arquivo).arg(destino);
            use std::os::windows::process::CommandExt;
            comando.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            let saida = comando.output().map_err(Erro::from)?;
            if !saida.status.success() {
                return Err(Erro::novo(format!(
                    "expand.exe falhou ao extrair {}",
                    arquivo.display()
                )));
            }
            Ok(())
        }

        fn expandir_cab(&self, nome: &str) -> Result<Vec<u8>, Erro> {
            let cab = self.caminho(nome);
            let dest = self.caminho(&format!("{nome}_x"));
            let xmlp = dest.join("conteudo.xml");
            if let (Ok(m_xml), Ok(m_cab)) = (fs::metadata(&xmlp), fs::metadata(&cab)) {
                if let (Ok(t_xml), Ok(t_cab)) = (m_xml.modified(), m_cab.modified()) {
                    if t_xml >= t_cab {
                        return fs::read(&xmlp).map_err(Erro::from);
                    }
                }
            }
            if dest.exists() {
                let _ = fs::remove_dir_all(&dest);
            }
            fs::create_dir_all(&dest).map_err(Erro::from)?;
            let expand = self.pastas.sys32.join("expand.exe");
            let mut comando = std::process::Command::new(&expand);
            comando.args(["-F:*"]).arg(&cab).arg(&dest);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                comando.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            }
            let _ = comando.output();
            // O `rglob("*")` do Python: recursivo, e o `max` fica com o primeiro no empate.
            let mut maior: Option<(u64, std::path::PathBuf)> = None;
            let mut pilha = vec![dest.clone()];
            while let Some(dir) = pilha.pop() {
                let Ok(entradas) = fs::read_dir(&dir) else {
                    continue;
                };
                for entrada in entradas.flatten() {
                    let caminho = entrada.path();
                    match fs::metadata(&caminho) {
                        Ok(meta) if meta.is_dir() => pilha.push(caminho),
                        Ok(meta) => {
                            let tamanho = meta.len();
                            if maior.as_ref().is_none_or(|(t, _)| tamanho > *t) {
                                maior = Some((tamanho, caminho));
                            }
                        }
                        Err(_) => {}
                    }
                }
            }
            let Some((_, arquivo)) = maior else {
                return Err(Erro::novo(format!("não consegui extrair {nome}")));
            };
            let dados = fs::read(arquivo).map_err(Erro::from)?;
            if let Err(e) = crate::windows::arquivos::gravar_atomico(&xmlp, &dados) {
                return Err(Erro::from(e));
            }
            Ok(dados)
        }

        fn powershell(&self, script: &str, timeout: Duration) -> Result<String, Erro> {
            comandos::powershell(&ComandosReal, &self.pastas.sys32, script, timeout)
        }
    }
}

#[cfg(windows)]
pub use real::AcessoReal;

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn id_match_como_o_python() {
        let ids = vec![
            "PCI\\VEN_10EC&DEV_0257&SUBSYS_17AA2292".to_string(),
            "HDAUDIO\\FUNC_01&VEN_10EC&DEV_0257&SUBSYS_17AA2292".to_string(),
        ];
        assert_eq!(
            id_match(&ids, "pci\\ven_10ec&dev_0257&subsys_17aa2292").as_deref(),
            Some("PCI\\VEN_10EC&DEV_0257&SUBSYS_17AA2292")
        );
        assert_eq!(
            id_match(&ids, "PCI\\VEN_10EC&DEV_*").as_deref(),
            Some("PCI\\VEN_10EC&DEV_0257&SUBSYS_17AA2292")
        );
        assert_eq!(
            id_match(&ids, "VEN_10EC&DEV_0257").as_deref(),
            Some("PCI\\VEN_10EC&DEV_0257&SUBSYS_17AA2292")
        );
        assert_eq!(
            id_match(&ids, "HDAUDIO\\FUNC_01&VEN_10EC&DEV_0257&SUBSYS_17AA2292").as_deref(),
            Some("HDAUDIO\\FUNC_01&VEN_10EC&DEV_0257&SUBSYS_17AA2292")
        );
        assert_eq!(id_match(&ids, "VEN_9999&DEV_0001"), None);
        assert_eq!(id_match(&ids, "  "), None);
    }

    #[test]
    fn dominio_so_https_e_subdominio_de_verdade() {
        assert!(no_dominio("https://www.nvidia.com/x", &["nvidia.com"]));
        assert!(no_dominio("https://nvidia.com/x", &["nvidia.com"]));
        assert!(no_dominio("https://NVIDIA.COM./x", &["nvidia.com"]));
        assert!(!no_dominio("https://xnvidia.com/x", &["nvidia.com"]));
        assert!(!no_dominio("https://evil-nvidia.com/x", &["nvidia.com"]));
        assert!(!no_dominio("http://www.nvidia.com/x", &["nvidia.com"]));
        assert!(!no_dominio("https://amd.com/x", &["nvidia.com"]));
    }

    #[test]
    fn xml_recusa_dtd_e_aceita_catalogo_simples() {
        assert!(xml_texto(b"<a><b/></a>", "teste", 64).is_ok());
        assert!(xml_texto(b"<?xml version='1.0'?><a/>", "teste", 64).is_ok());
        assert!(xml_texto(b"<!DOCTYPE a><a/>", "teste", 64).is_err());
        assert!(xml_texto(b"<!ENTITY x 'y'><a/>", "teste", 64).is_err());
        assert!(xml_texto(b"  <! doctype a><a/>", "teste", 64).is_err());
        assert!(xml_texto(&b"<a/>".repeat(10), "teste", 0).is_err());
    }

    #[test]
    fn caminho_de_texto_como_o_txt_do_python() {
        let texto = "<p><Title><Desc> Driver X </Desc></Title><Vazio/></p>";
        let doc = documento(texto, "teste").unwrap();
        let raiz = doc.root_element();
        assert_eq!(texto_de(raiz, "Title/Desc"), "Driver X");
        assert_eq!(texto_de(raiz, "Title/Nada"), "");
        assert_eq!(texto_ou(raiz, "Title/Nada", "padrão"), "padrão");
    }
}

/// Vetores diferenciais gerados pelo `driverprecision.py` (Python 3.12.3, v1.6.1).
///
/// O gerador ficou fora do repositório; o JSON é a entrada e a saída do Python para `id_match`,
/// `_alvo_catalogo`, `catalogo_busca` e `catalogo_detalhe`. É a garantia de que o port das fontes
/// não mudou nenhuma decisão. Para regerar: importe `driverprecision.py`, troque `dp.cached` por
/// um retorno fixo e grave o resultado em `tests/vetores/fontes.json`.
#[cfg(test)]
mod diferencial {
    use super::*;
    use crate::windows::falso::AcessoFalso;
    use dp_core::windows::drivers::Dispositivo;
    use serde_json::Value;

    fn dados() -> Value {
        serde_json::from_str(include_str!("../../../tests/vetores/fontes.json"))
            .expect("JSON de vetores das fontes")
    }

    #[test]
    fn id_match_como_o_python() {
        for caso in dados()["id_match"].as_array().unwrap() {
            let dev_ids: Vec<String> = caso["dev_ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            let pkg_id = caso["pkg_id"].as_str().unwrap();
            let esperado = caso["esperado"].as_str().map(str::to_string);
            assert_eq!(
                id_match(&dev_ids, pkg_id),
                esperado,
                "{dev_ids:?} / {pkg_id:?}"
            );
        }
    }

    #[test]
    fn alvo_do_catalogo_como_o_python() {
        for caso in dados()["alvo_catalogo"].as_array().unwrap() {
            let d: Dispositivo = serde_json::from_value(caso["dev"].clone()).expect("dispositivo");
            assert_eq!(
                crate::windows::fontes::catalogo::alvo_catalogo(&d),
                caso["esperado"].as_bool().unwrap(),
                "{:?}",
                caso["dev"]
            );
        }
    }

    #[test]
    fn busca_do_catalogo_como_o_python() {
        for caso in dados()["catalogo_busca"].as_array().unwrap() {
            let html = caso["html"].as_str().unwrap();
            let acesso = AcessoFalso::novo();
            acesso.responder("Search.aspx", html.as_bytes());
            let rows = catalogo::catalogo_busca(&acesso, "x").expect("busca");
            let esperadas = caso["rows"].as_array().unwrap();
            assert_eq!(rows.len(), esperadas.len(), "{html}");
            for (r, e) in rows.iter().zip(esperadas) {
                assert_eq!(r.id, e["id"].as_str().unwrap());
                assert_eq!(r.title, e["title"].as_str().unwrap());
                assert_eq!(r.products, e["products"].as_str().unwrap());
                assert_eq!(r.classif, e["classif"].as_str().unwrap());
                assert_eq!(r.date, e["date"].as_str().unwrap());
                assert_eq!(r.version, e["version"].as_str().unwrap());
                assert_eq!(r.size, e["size"].as_u64().unwrap());
            }
        }
    }

    #[test]
    fn detalhe_do_catalogo_como_o_python() {
        for caso in dados()["catalogo_detalhe"].as_array().unwrap() {
            let html = caso["html"].as_str().unwrap();
            let acesso = AcessoFalso::novo();
            acesso.responder("ScopedViewInline", html.as_bytes());
            let det = catalogo::catalogo_detalhe(&acesso, "uid-1").expect("detalhe");
            let mut hwids: Vec<String> = det.hwids.iter().cloned().collect();
            hwids.sort();
            let esperado: Vec<String> = caso["hwids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            assert_eq!(hwids, esperado);
            assert_eq!(det.provider, caso["provider"].as_str().unwrap());
            assert_eq!(det.manufacturer, caso["manufacturer"].as_str().unwrap());
            assert_eq!(det.model, caso["model"].as_str().unwrap());
            assert_eq!(det.version, caso["version"].as_str().unwrap());
        }
    }
}

/// Vetores diferenciais das fontes XML (Lenovo, Dell e HP), com o I/O falso do Python.
///
/// O gerador troca `cached`/`expand_cab`/`cab_xml` do Python por respostas fixas, roda a fonte e
/// grava a mensagem e os candidatos. Aqui o mesmo conjunto alimenta o `AcessoFalso`; a comparação
/// cobre a interpretação dos catálogos e os textos que a tela mostra.
#[cfg(test)]
mod diferencial_xml {
    use super::*;
    use crate::windows::falso::AcessoFalso;
    use dp_core::windows::drivers::{Candidato, Dispositivo, Sistema};
    use serde_json::{json, Value};

    fn dados() -> Value {
        serde_json::from_str(include_str!("../../../tests/vetores/fontes_xml.json"))
            .expect("JSON de vetores XML")
    }

    fn acesso(caso: &Value) -> AcessoFalso {
        let acesso = AcessoFalso::novo();
        if let Some(respostas) = caso["respostas"].as_object() {
            for (url, dados) in respostas {
                acesso.responder(url, dados.as_str().unwrap().as_bytes());
            }
        }
        if let Some(cabs) = caso["cabs"].as_object() {
            for (nome, dados) in cabs {
                acesso.cab(nome, dados.as_str().unwrap().as_bytes());
            }
        }
        acesso
    }

    fn normalizado(c: &Candidato) -> Value {
        json!({
            "cid": &c.cid,
            "source": serde_json::to_value(c.origem).unwrap(),
            "source_name": &c.nome_fonte,
            "title": &c.titulo,
            "version": &c.versao,
            "pkg_version": &c.versao_pacote,
            "version_is_pkg": c.versao_e_do_pacote,
            "level": serde_json::to_value(c.nivel).unwrap(),
            "provider": &c.provedor,
            "category": &c.categoria,
            "url": &c.url,
            "file": &c.arquivo,
            "sha256": &c.sha256,
            "md5": &c.md5,
            "size": c.tamanho,
            "readme": &c.readme,
            "extract": &c.extrair,
            "install": &c.install,
            "install_rc": &c.install_rc,
            "match_id": &c.id_casado,
            "signer": &c.assinante,
            "kind": serde_json::to_value(c.tipo).unwrap(),
            "status": &c.status,
            "note": &c.note,
        })
    }

    fn confere(caso: &Value, devs: &[Dispositivo], sistema_cands: Option<&[Candidato]>) {
        let esperados = caso["cands"].as_array().unwrap();
        let obtidos: Vec<Value> = devs
            .iter()
            .flat_map(|d| d.candidatos.iter())
            .map(normalizado)
            .collect();
        assert_eq!(obtidos, *esperados);
        if let Some(sistema_cands) = sistema_cands {
            let esperados = caso["sistema_cands_norm"].as_array().unwrap();
            let obtidos: Vec<Value> = sistema_cands.iter().map(normalizado).collect();
            assert_eq!(obtidos, *esperados);
        }
    }

    #[test]
    fn lenovo_como_o_python() {
        let d = dados();
        let caso = &d["lenovo"];
        let acesso = acesso(caso);
        let sistema: Sistema = serde_json::from_value(caso["sistema"].clone()).unwrap();
        let mut devs: Vec<Dispositivo> = serde_json::from_value(caso["devs"].clone()).unwrap();
        let saida = lenovo::fonte_lenovo(&acesso, &sistema, &mut devs).unwrap();
        assert_eq!(saida, caso["saida"].as_str().unwrap());
        confere(caso, &devs, None);
    }

    #[test]
    fn dell_como_o_python() {
        let d = dados();
        let caso = &d["dell"];
        let acesso = acesso(caso);
        let sistema: Sistema = serde_json::from_value(caso["sistema"].clone()).unwrap();
        let mut devs: Vec<Dispositivo> = serde_json::from_value(caso["devs"].clone()).unwrap();
        let mut sistema_cands = Vec::new();
        let saida = dell::fonte_dell(&acesso, &sistema, &mut devs, &mut sistema_cands).unwrap();
        assert_eq!(saida, caso["saida"].as_str().unwrap());
        confere(caso, &devs, Some(&sistema_cands));
    }

    #[test]
    fn hp_como_o_python() {
        let d = dados();
        let caso = &d["hp"];
        let acesso = acesso(caso);
        let sistema: Sistema = serde_json::from_value(caso["sistema"].clone()).unwrap();
        let mut devs: Vec<Dispositivo> = serde_json::from_value(caso["devs"].clone()).unwrap();
        let mut sistema_cands = Vec::new();
        let saida = hp::fonte_hp(&acesso, &sistema, &mut devs, &mut sistema_cands).unwrap();
        assert_eq!(saida, caso["saida"].as_str().unwrap());
        confere(caso, &devs, None);
    }
}

/// Vetores diferenciais de NVIDIA, AMD e Windows Update, com o I/O falso do Python.
#[cfg(test)]
mod diferencial_net {
    use super::*;
    use crate::windows::falso::AcessoFalso;
    use dp_core::windows::drivers::{Candidato, Dispositivo, Sistema};
    use serde_json::{json, Value};

    fn dados() -> Value {
        serde_json::from_str(include_str!("../../../tests/vetores/fontes_net.json"))
            .expect("JSON de vetores de rede")
    }

    fn normalizado(c: &Candidato) -> Value {
        json!({
            "cid": &c.cid,
            "source": serde_json::to_value(c.origem).unwrap(),
            "source_name": &c.nome_fonte,
            "title": &c.titulo,
            "version": &c.versao,
            "pkg_version": &c.versao_pacote,
            "version_is_pkg": c.versao_e_do_pacote,
            "level": serde_json::to_value(c.nivel).unwrap(),
            "provider": &c.provedor,
            "category": &c.categoria,
            "url": &c.url,
            "file": &c.arquivo,
            "sha256": &c.sha256,
            "md5": &c.md5,
            "size": c.tamanho,
            "readme": &c.readme,
            "extract": &c.extrair,
            "install": &c.install,
            "install_rc": &c.install_rc,
            "match_id": &c.id_casado,
            "signer": &c.assinante,
            "kind": serde_json::to_value(c.tipo).unwrap(),
            "status": &c.status,
            "note": &c.note,
            "nv_version": &c.nv_version,
            "amd_version": &c.amd_version,
            "pagina": &c.pagina,
            "manual": &c.manual,
        })
    }

    fn confere(caso: &Value, devs: &[Dispositivo]) {
        let esperados = caso["cands"].as_array().unwrap();
        let obtidos: Vec<Value> = devs
            .iter()
            .flat_map(|d| d.candidatos.iter())
            .map(normalizado)
            .collect();
        assert_eq!(obtidos, *esperados);
    }

    #[test]
    fn nvidia_como_o_python() {
        let d = dados();
        let caso = &d["nvidia"];
        let acesso = AcessoFalso::novo();
        for chave in ["respostas", "http"] {
            if let Some(m) = caso[chave].as_object() {
                for (url, dados) in m {
                    acesso.responder(url, dados.as_str().unwrap().as_bytes());
                }
            }
        }
        let sistema: Sistema = serde_json::from_value(caso["sistema"].clone()).unwrap();
        let mut devs: Vec<Dispositivo> = serde_json::from_value(caso["devs"].clone()).unwrap();
        let saida = nvidia::fonte_nvidia(&acesso, &sistema, &mut devs).unwrap();
        assert_eq!(saida, caso["saida"].as_str().unwrap());
        confere(caso, &devs);
    }

    #[test]
    fn amd_como_o_python() {
        let d = dados();
        let caso = &d["amd"];
        let acesso = AcessoFalso::novo();
        for (url, dados) in caso["respostas"].as_object().unwrap() {
            acesso.responder(url, dados.as_str().unwrap().as_bytes());
        }
        acesso.powershell(
            caso["powershell"]["trecho"].as_str().unwrap(),
            caso["powershell"]["saida"].as_str().unwrap(),
        );
        let sistema: Sistema = serde_json::from_value(caso["sistema"].clone()).unwrap();
        let mut devs: Vec<Dispositivo> = serde_json::from_value(caso["devs"].clone()).unwrap();
        let saida = amd::fonte_amd(&acesso, &sistema, &mut devs).unwrap();
        assert_eq!(saida, caso["saida"].as_str().unwrap());
        confere(caso, &devs);
    }

    #[test]
    fn windows_update_como_o_python() {
        let d = dados();
        let caso = &d["wu"];
        let acesso = AcessoFalso::novo();
        acesso.powershell("Microsoft.Update.Session", caso["json"].as_str().unwrap());
        let sistema: Sistema = serde_json::from_value(caso["sistema"].clone()).unwrap();
        let mut devs: Vec<Dispositivo> = serde_json::from_value(caso["devs"].clone()).unwrap();
        let saida = wu::fonte_wu(&acesso, &sistema, &mut devs).unwrap();
        assert_eq!(saida, caso["saida"].as_str().unwrap());
        confere(caso, &devs);
    }
}
