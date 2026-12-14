//! O `zipfile` do Python, só o necessário para os componentes de jogos.
//!
//! A extração confere o que o Python confere antes de escrever qualquer coisa: nenhum membro sai
//! da pasta de destino (`..`, caminho absoluto, letra de unidade), nenhum é um link simbólico, o
//! total descomprimido cabe no limite e cada entrada bate com o CRC e o tamanho declarados.
//!
//! Suporta os dois métodos que os pacotes oficiais usam (sem compressão e *deflate*); ZIP64 e
//! entradas cifradas são recusados com mensagem clara em vez de extraídos pela metade.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use dp_core::Erro;
use flate2::read::DeflateDecoder;

const EOCD: u32 = 0x0605_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const LOCAL: u32 = 0x0403_4b50;

struct Entrada {
    nome: String,
    metodo: u16,
    flags: u16,
    crc: u32,
    comprimido: u64,
    descomprimido: u64,
    local: u64,
    externo: u32,
}

/// Extrai o ZIP inteiro para `destino` com as conferências do Python.
pub fn extrair_seguro(arquivo: &Path, destino: &Path, max_mb: u64) -> Result<(), Erro> {
    let meta = std::fs::metadata(arquivo).map_err(Erro::from)?;
    if meta.len() > 1 << 30 {
        return Err(Erro::novo("ZIP grande demais para extrair (> 1 GB)"));
    }
    let dados = std::fs::read(arquivo).map_err(Erro::from)?;
    extrair_bytes(&dados, destino, max_mb)
}

/// A mesma extração, a partir dos bytes (usada nos testes).
pub fn extrair_bytes(dados: &[u8], destino: &Path, max_mb: u64) -> Result<(), Erro> {
    let entradas = ler_central(dados)?;
    let total: u64 = entradas.iter().map(|e| e.descomprimido).sum();
    if total > max_mb << 20 {
        return Err(Erro::novo(format!(
            "ZIP maior que o esperado ao descomprimir (limite {max_mb} MB)"
        )));
    }
    // O Python recusa antes de extrair qualquer coisa: nada é escrito quando um membro é suspeito.
    for entrada in &entradas {
        let nome = normalizar(&entrada.nome);
        checar_nome(&nome, &entrada.nome)?;
        if (entrada.externo >> 16) & 0o170000 == 0o120000 {
            return Err(Erro::novo(format!(
                "entrada suspeita no ZIP: {:?}",
                entrada.nome
            )));
        }
    }
    for entrada in &entradas {
        let nome = normalizar(&entrada.nome);
        let relativo = PathBuf::from(&nome);
        let alvo = destino.join(&relativo);
        if nome.ends_with('/') {
            std::fs::create_dir_all(&alvo).map_err(Erro::from)?;
            continue;
        }
        let conteudo = ler_entrada(dados, entrada)?;
        if let Some(pai) = alvo.parent() {
            std::fs::create_dir_all(pai).map_err(Erro::from)?;
        }
        std::fs::write(&alvo, &conteudo).map_err(Erro::from)?;
    }
    Ok(())
}

/// `i.filename.replace("\\\\", "/")` do Python: a conferência vale para os dois separadores.
fn normalizar(nome: &str) -> String {
    nome.replace('\\', "/")
}

fn checar_nome(nome: &str, original: &str) -> Result<(), Erro> {
    let bytes = nome.as_bytes();
    let absoluto = nome.starts_with('/')
        || (bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic());
    let suspeito = absoluto
        || nome.is_empty()
        || nome.split('/').any(|parte| parte == "..")
        || Path::new(nome)
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir));
    if suspeito {
        return Err(Erro::novo(format!("entrada suspeita no ZIP: {original:?}")));
    }
    Ok(())
}

fn ler_central(dados: &[u8]) -> Result<Vec<Entrada>, Erro> {
    let fim =
        achar_eocd(dados).ok_or_else(|| Erro::novo("ZIP inválido (sem diretório central)"))?;
    let total = u16::from_le_bytes([dados[fim + 10], dados[fim + 11]]) as usize;
    let tamanho = u32::from_le_bytes(dados[fim + 12..fim + 16].try_into().unwrap()) as usize;
    let inicio = u32::from_le_bytes(dados[fim + 16..fim + 20].try_into().unwrap()) as usize;
    let fecho = inicio
        .checked_add(tamanho)
        .filter(|&f| f <= dados.len())
        .ok_or_else(|| Erro::novo("ZIP inválido (diretório central fora do arquivo)"))?;
    let mut pos = inicio;
    let mut entradas = Vec::with_capacity(total);
    for _ in 0..total {
        if pos + 46 > fecho
            || u32::from_le_bytes(dados[pos..pos + 4].try_into().unwrap()) != CENTRAL
        {
            return Err(Erro::novo("ZIP inválido (entrada do diretório central)"));
        }
        let flags = u16::from_le_bytes([dados[pos + 8], dados[pos + 9]]);
        let metodo = u16::from_le_bytes([dados[pos + 10], dados[pos + 11]]);
        let crc = u32::from_le_bytes(dados[pos + 16..pos + 20].try_into().unwrap());
        let comprimido = u32::from_le_bytes(dados[pos + 20..pos + 24].try_into().unwrap()) as u64;
        let descomprimido =
            u32::from_le_bytes(dados[pos + 24..pos + 28].try_into().unwrap()) as u64;
        let nome_len = u16::from_le_bytes([dados[pos + 28], dados[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([dados[pos + 30], dados[pos + 31]]) as usize;
        let comentario_len = u16::from_le_bytes([dados[pos + 32], dados[pos + 33]]) as usize;
        let externo = u32::from_le_bytes(dados[pos + 38..pos + 42].try_into().unwrap());
        let local = u32::from_le_bytes(dados[pos + 42..pos + 46].try_into().unwrap()) as u64;
        if comprimido == u64::from(u32::MAX)
            || descomprimido == u64::from(u32::MAX)
            || local == u64::from(u32::MAX)
        {
            return Err(Erro::novo("ZIP64 não é suportado"));
        }
        let nome_ini = pos + 46;
        let nome_fim = nome_ini + nome_len;
        if nome_fim > fecho {
            return Err(Erro::novo("ZIP inválido (nome da entrada)"));
        }
        let nome = String::from_utf8_lossy(&dados[nome_ini..nome_fim]).into_owned();
        entradas.push(Entrada {
            nome,
            metodo,
            flags,
            crc,
            comprimido,
            descomprimido,
            local,
            externo,
        });
        pos = nome_fim + extra_len + comentario_len;
    }
    Ok(entradas)
}

fn achar_eocd(dados: &[u8]) -> Option<usize> {
    if dados.len() < 22 {
        return None;
    }
    let limite = dados.len().saturating_sub(22 + 65535);
    (limite..=dados.len() - 22)
        .rev()
        .find(|&i| u32::from_le_bytes(dados[i..i + 4].try_into().unwrap()) == EOCD)
}

fn ler_entrada(dados: &[u8], entrada: &Entrada) -> Result<Vec<u8>, Erro> {
    if entrada.flags & 1 != 0 {
        return Err(Erro::novo("ZIP cifrado não é suportado"));
    }
    let local = entrada.local as usize;
    if local + 30 > dados.len()
        || u32::from_le_bytes(dados[local..local + 4].try_into().unwrap()) != LOCAL
    {
        return Err(Erro::novo("ZIP inválido (cabeçalho local)"));
    }
    let nome_len = u16::from_le_bytes([dados[local + 26], dados[local + 27]]) as usize;
    let extra_len = u16::from_le_bytes([dados[local + 28], dados[local + 29]]) as usize;
    let inicio = local + 30 + nome_len + extra_len;
    let fim = inicio
        .checked_add(entrada.comprimido as usize)
        .filter(|&f| f <= dados.len())
        .ok_or_else(|| Erro::novo("ZIP inválido (dados da entrada)"))?;
    let bruto = &dados[inicio..fim];
    let conteudo = match entrada.metodo {
        0 => bruto.to_vec(),
        8 => {
            let mut saida = Vec::with_capacity(entrada.descomprimido as usize);
            DeflateDecoder::new(bruto)
                .read_to_end(&mut saida)
                .map_err(|e| Erro::novo(format!("ZIP inválido (deflate: {e})")))?;
            saida
        }
        outro => {
            return Err(Erro::novo(format!(
                "método de compressão não suportado no ZIP: {outro}"
            )))
        }
    };
    if conteudo.len() as u64 != entrada.descomprimido {
        return Err(Erro::novo("ZIP inválido (tamanho não confere)"));
    }
    let mut crc = crc32fast::Hasher::new();
    crc.update(&conteudo);
    if crc.finalize() != entrada.crc {
        return Err(Erro::novo("ZIP inválido (CRC não confere)"));
    }
    Ok(conteudo)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::io::Write;

    fn pasta(nome: &str) -> PathBuf {
        let pasta = std::env::temp_dir().join(crate::windows::texto::nome_temporario(&format!(
            "dp_zip_{nome}_"
        )));
        std::fs::create_dir_all(&pasta).unwrap();
        pasta
    }

    /// Monta um ZIP mínimo (sem extra), com deflate ou sem compressão.
    fn zip(entradas: &[(&str, &[u8], bool, u32)], externo_extra: &[(usize, u32)]) -> Vec<u8> {
        let mut saida = Vec::new();
        let mut central = Vec::new();
        let mut deslocamentos = Vec::new();
        for (nome, dados, deflate, _externo) in entradas {
            let (metodo, comprimido) = if *deflate {
                let mut z =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                z.write_all(dados).unwrap();
                (8u16, z.finish().unwrap())
            } else {
                (0u16, dados.to_vec())
            };
            let mut crc = crc32fast::Hasher::new();
            crc.update(dados);
            let crc = crc.finalize();
            let deslocamento = saida.len() as u32;
            deslocamentos.push(deslocamento);
            saida.extend_from_slice(&LOCAL.to_le_bytes());
            saida.extend_from_slice(&20u16.to_le_bytes()); // versão necessária
            saida.extend_from_slice(&0u16.to_le_bytes()); // flags
            saida.extend_from_slice(&metodo.to_le_bytes());
            saida.extend_from_slice(&0u16.to_le_bytes()); // hora
            saida.extend_from_slice(&0u16.to_le_bytes()); // data
            saida.extend_from_slice(&crc.to_le_bytes());
            saida.extend_from_slice(&(comprimido.len() as u32).to_le_bytes());
            saida.extend_from_slice(&(dados.len() as u32).to_le_bytes());
            saida.extend_from_slice(&(nome.len() as u16).to_le_bytes());
            saida.extend_from_slice(&0u16.to_le_bytes());
            saida.extend_from_slice(nome.as_bytes());
            saida.extend_from_slice(&comprimido);
        }
        let inicio_central = saida.len() as u32;
        for (i, (nome, dados, deflate, externo)) in entradas.iter().enumerate() {
            let externo = externo_extra
                .iter()
                .find(|(indice, _)| *indice == i)
                .map(|(_, valor)| *valor)
                .unwrap_or(*externo);
            let (metodo, comprimido) = if *deflate {
                let mut z =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                z.write_all(dados).unwrap();
                (8u16, z.finish().unwrap())
            } else {
                (0u16, dados.to_vec())
            };
            let mut crc = crc32fast::Hasher::new();
            crc.update(dados);
            central.extend_from_slice(&CENTRAL.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes()); // versão que criou
            central.extend_from_slice(&20u16.to_le_bytes()); // versão necessária
            central.extend_from_slice(&0u16.to_le_bytes()); // flags
            central.extend_from_slice(&metodo.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes()); // hora
            central.extend_from_slice(&0u16.to_le_bytes()); // data
            central.extend_from_slice(&crc.finalize().to_le_bytes());
            central.extend_from_slice(&(comprimido.len() as u32).to_le_bytes());
            central.extend_from_slice(&(dados.len() as u32).to_le_bytes());
            central.extend_from_slice(&(nome.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes()); // extra
            central.extend_from_slice(&0u16.to_le_bytes()); // comentário
            central.extend_from_slice(&0u16.to_le_bytes()); // disco
            central.extend_from_slice(&0u16.to_le_bytes()); // atributos internos
            central.extend_from_slice(&externo.to_le_bytes());
            central.extend_from_slice(&deslocamentos[i].to_le_bytes());
            central.extend_from_slice(nome.as_bytes());
        }
        let tamanho_central = central.len() as u32;
        saida.extend_from_slice(&central);
        saida.extend_from_slice(&EOCD.to_le_bytes());
        saida.extend_from_slice(&[0, 0, 0, 0]);
        saida.extend_from_slice(&(entradas.len() as u16).to_le_bytes());
        saida.extend_from_slice(&(entradas.len() as u16).to_le_bytes());
        saida.extend_from_slice(&tamanho_central.to_le_bytes());
        saida.extend_from_slice(&inicio_central.to_le_bytes());
        saida.extend_from_slice(&0u16.to_le_bytes());
        saida
    }

    #[test]
    fn extrai_arquivo_normal_com_e_sem_compressao() {
        let destino = pasta("ok");
        let dados = zip(
            &[
                ("sub/a.txt", b"conteudo", true, 0),
                ("b.bin", b"mz", false, 0),
            ],
            &[],
        );
        extrair_bytes(&dados, &destino, 512).unwrap();
        assert_eq!(
            std::fs::read(destino.join("sub/a.txt")).unwrap(),
            b"conteudo"
        );
        assert_eq!(std::fs::read(destino.join("b.bin")).unwrap(), b"mz");
        let _ = std::fs::remove_dir_all(&destino);
    }

    #[test]
    fn recusa_caminho_que_escapa_e_link_simbolico() {
        for nome in ["../evil.exe", "/abs.exe", "C:/x.exe", "a\\..\\..\\b.exe"] {
            let destino = pasta("fora");
            let dados = zip(&[(nome, b"x", false, 0)], &[]);
            let erro = extrair_bytes(&dados, &destino, 512).unwrap_err();
            assert!(erro.to_string().contains("suspeita"), "{nome}: {erro}");
            let _ = std::fs::remove_dir_all(&destino);
        }
        let destino = pasta("link");
        let dados = zip(&[("link", b"x", false, 0o120777)], &[(0, 0o120777 << 16)]);
        let erro = extrair_bytes(&dados, &destino, 512).unwrap_err();
        assert!(erro.to_string().contains("suspeita"));
        let _ = std::fs::remove_dir_all(&destino);
    }

    #[test]
    fn recusa_zip_maior_que_o_limite() {
        let destino = pasta("limite");
        let dados = zip(&[("a.bin", &vec![0u8; 4096], false, 0)], &[]);
        let erro = extrair_bytes(&dados, &destino, 0).unwrap_err();
        assert!(erro.to_string().contains("maior que o esperado"));
        let _ = std::fs::remove_dir_all(&destino);
    }

    #[test]
    fn recusa_crc_errado() {
        let destino = pasta("crc");
        let mut dados = zip(&[("a.bin", b"conteudo", false, 0)], &[]);
        let pos = dados
            .windows(b"conteudo".len())
            .position(|w| w == b"conteudo")
            .expect("dados");
        dados[pos] ^= 0xff;
        let erro = extrair_bytes(&dados, &destino, 512).unwrap_err();
        assert!(erro.to_string().contains("CRC"), "{erro}");
        let _ = std::fs::remove_dir_all(&destino);
    }
}
