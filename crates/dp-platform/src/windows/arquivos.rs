//! Arquivos do app no Windows: pastas, escrita atômica e a checagem de administrador.
//!
//! A escrita atômica é a mesma do original: o conteúdo vai para um temporário na mesma pasta,
//! com `fsync`, e só então é renomeado por cima do destino. Uma queda no meio da gravação não
//! deixa um JSON pela metade.
//!
//! Este módulo compila em qualquer sistema (as regras de pasta e a escrita atômica são testáveis
//! no Linux); só o `IsUserAnAdmin` precisa do Windows.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// As pastas fixas do app, na mesma ordem de dependência do original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pastas {
    /// `%LOCALAPPDATA%\DriverPrecision`
    pub base: PathBuf,
    /// `base\cache`
    pub cache: PathBuf,
    /// `cwd\DriverPrecision_saida`
    pub saida: PathBuf,
    /// `saida\ultimo_scan.json`
    pub estado: PathBuf,
    /// `%SystemRoot%\System32`
    pub sys32: PathBuf,
}

/// `ntpath.expanduser("~")`: `USERPROFILE`, senão `HOMEDRIVE` + `HOMEPATH`, senão `HOMEPATH`;
/// `None` onde o Python devolve o próprio `~` (não deu para saber a pasta).
fn pasta_pessoal(ambiente: &HashMap<String, String>) -> Option<String> {
    if let Some(p) = ambiente.get("USERPROFILE") {
        return Some(p.clone());
    }
    let homedrive = ambiente.get("HOMEDRIVE").cloned().unwrap_or_default();
    ambiente
        .get("HOMEPATH")
        .map(|homepath| format!("{homedrive}{homepath}"))
}

impl Pastas {
    /// As pastas a partir do ambiente e da pasta atual, com as regras do Python. Puro: não lê o
    /// ambiente de verdade nem o disco (por isso dá para testar qualquer combinação).
    pub fn novo(ambiente: &HashMap<String, String>, atual: &Path) -> Self {
        let raiz = match ambiente.get("LOCALAPPDATA") {
            Some(local) => PathBuf::from(local),
            None => PathBuf::from(pasta_pessoal(ambiente).unwrap_or_else(|| "~".to_string())),
        };
        let base = raiz.join("DriverPrecision");
        let cache = base.join("cache");
        let saida = atual.join("DriverPrecision_saida");
        let estado = saida.join("ultimo_scan.json");
        let systemroot = ambiente
            .get("SystemRoot")
            .map(String::as_str)
            .unwrap_or(r"C:\Windows");
        let sys32 = PathBuf::from(systemroot).join("System32");
        Pastas {
            base,
            cache,
            saida,
            estado,
            sys32,
        }
    }

    /// As pastas da máquina de agora. A pasta atual é necessária (o original também falha sem
    /// ela); a pasta pessoal só é necessária quando não há `LOCALAPPDATA`, e aí a falta dela dá
    /// erro claro em vez de gravar em `~\DriverPrecision`.
    pub fn do_ambiente() -> io::Result<Self> {
        let mut ambiente = HashMap::new();
        for (chave, valor) in std::env::vars_os() {
            ambiente.insert(
                chave.to_string_lossy().into_owned(),
                valor.to_string_lossy().into_owned(),
            );
        }
        if !ambiente.contains_key("LOCALAPPDATA") && pasta_pessoal(&ambiente).is_none() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "não consegui descobrir a pasta pessoal do usuário (USERPROFILE, HOMEDRIVE + HOMEPATH)",
            ));
        }
        let atual = std::env::current_dir()?;
        Ok(Pastas::novo(&ambiente, &atual))
    }
}

/// Cria o temporário (`nome.<8 caracteres>.tmp`) na pasta do destino. O `create_new` garante que
/// ninguém escreve no mesmo nome; em caso de colisão, tenta outro nome.
fn criar_temporario(pasta: &Path, prefixo: &str) -> io::Result<(PathBuf, File)> {
    for _ in 0..10_000 {
        let caminho = pasta.join(crate::windows::texto::nome_temporario(prefixo));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&caminho)
        {
            Ok(arquivo) => return Ok((caminho, arquivo)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "não consegui criar um arquivo temporário",
    ))
}

/// Grava o arquivo inteiro e só então o publica (mesma pasta, `fsync`, `rename`). O temporário é
/// apagado mesmo quando a gravação falha.
pub fn gravar_atomico(caminho: &Path, dados: &[u8]) -> io::Result<()> {
    let pasta = match caminho.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(pasta)?;
    let nome = caminho
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (tmp, mut arquivo) = criar_temporario(pasta, &format!("{nome}."))?;
    let resultado = arquivo.write_all(dados).and_then(|()| arquivo.sync_all());
    drop(arquivo);
    let resultado = resultado.and_then(|()| fs::rename(&tmp, caminho));
    // Depois do `rename` o temporário já não existe; o erro de "não encontrado" é o normal.
    let _ = fs::remove_file(&tmp);
    resultado
}

/// [`gravar_atomico`] para texto UTF-8 (o único `encoding` que o app usa).
pub fn texto_atomico(caminho: &Path, texto: &str) -> io::Result<()> {
    gravar_atomico(caminho, texto.as_bytes())
}

/// Se o processo está elevado. Fora do Windows é sempre `false` (não há o que elevar).
#[cfg(windows)]
pub fn is_admin() -> bool {
    // SAFETY: `IsUserAnAdmin` não recebe nada e só consulta o token do processo.
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

/// Se o processo está elevado. Fora do Windows é sempre `false` (não há o que elevar).
#[cfg(not(windows))]
pub fn is_admin() -> bool {
    false
}

/// `_elevar_se_preciso` do original: reabre o próprio programa como administrador (com
/// `--sem-elevar`) e diz se o UAC aceitou. `false` também quando a pessoa recusou — aí o app
/// segue sem administrador e só verifica.
#[cfg(windows)]
pub fn reabrir_como_admin() -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;

    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let pasta = std::env::current_dir().unwrap_or_default();
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let operacao = wide("runas");
    let arquivo = wide(&exe.to_string_lossy());
    let parametros = wide("--sem-elevar");
    let diretorio = wide(&pasta.to_string_lossy());
    // SAFETY: as strings ficam vivas até a chamada terminar; o resto é nulo. O retorno <= 32
    // significa que o Shell não abriu o processo (UAC recusado, por exemplo).
    let resultado = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operacao.as_ptr(),
            arquivo.as_ptr(),
            parametros.as_ptr(),
            diretorio.as_ptr(),
            1,
        )
    };
    resultado as isize > 32
}

/// Fora do Windows não há UAC: nunca reabre.
#[cfg(not(windows))]
pub fn reabrir_como_admin() -> bool {
    false
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ambiente(pares: &[(&str, &str)]) -> HashMap<String, String> {
        pares
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn pasta_de_teste(nome: &str) -> PathBuf {
        let pasta = std::env::temp_dir().join(crate::windows::texto::nome_temporario(&format!(
            "dp_{nome}_"
        )));
        fs::create_dir_all(&pasta).unwrap();
        pasta
    }

    #[test]
    fn pastas_seguem_o_ambiente_do_python() {
        let atual = Path::new("/trabalho");
        let p = Pastas::novo(
            &ambiente(&[("LOCALAPPDATA", "/dados/locais"), ("SystemRoot", "/win")]),
            atual,
        );
        assert_eq!(p.base, Path::new("/dados/locais/DriverPrecision"));
        assert_eq!(p.cache, Path::new("/dados/locais/DriverPrecision/cache"));
        assert_eq!(p.saida, Path::new("/trabalho/DriverPrecision_saida"));
        assert_eq!(
            p.estado,
            Path::new("/trabalho/DriverPrecision_saida/ultimo_scan.json")
        );
        assert_eq!(p.sys32, Path::new("/win/System32"));

        // Sem LOCALAPPDATA: USERPROFILE; SystemRoot ausente cai no padrão do Windows.
        let p = Pastas::novo(&ambiente(&[("USERPROFILE", "/casa/jo")]), atual);
        assert_eq!(p.base, Path::new("/casa/jo/DriverPrecision"));
        assert_eq!(p.sys32, Path::new(r"C:\Windows/System32"));
    }

    #[test]
    fn pasta_pessoal_usa_homedrive_e_homepath_e_desiste_com_tudo_vazio() {
        assert_eq!(
            pasta_pessoal(&ambiente(&[("USERPROFILE", "")])),
            Some(String::new())
        );
        assert_eq!(
            pasta_pessoal(&ambiente(&[
                ("HOMEDRIVE", "D:"),
                ("HOMEPATH", r"\Users\jo")
            ])),
            Some(r"D:\Users\jo".to_string())
        );
        assert_eq!(
            pasta_pessoal(&ambiente(&[("HOMEPATH", r"\Users\jo")])),
            Some(r"\Users\jo".to_string())
        );
        assert_eq!(pasta_pessoal(&ambiente(&[])), None);
        // USERPROFILE vence HOMEDRIVE/HOMEPATH.
        assert_eq!(
            pasta_pessoal(&ambiente(&[
                ("USERPROFILE", r"C:\Users\jo"),
                ("HOMEDRIVE", "D:"),
                ("HOMEPATH", r"\Users\outro"),
            ])),
            Some(r"C:\Users\jo".to_string())
        );
    }

    #[test]
    fn grava_substitui_e_nao_deixa_temporario() {
        let pasta = pasta_de_teste("gravar");
        let arquivo = pasta.join("sub").join("dados.json");
        gravar_atomico(&arquivo, b"primeiro").unwrap();
        assert_eq!(fs::read(&arquivo).unwrap(), b"primeiro");
        gravar_atomico(&arquivo, "segundo ✓".as_bytes()).unwrap();
        assert_eq!(fs::read_to_string(&arquivo).unwrap(), "segundo ✓");
        let sobras: Vec<_> = fs::read_dir(pasta.join("sub"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .filter(|n| n.to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(sobras.is_empty(), "{sobras:?}");
        fs::remove_dir_all(&pasta).unwrap();
    }

    #[test]
    fn texto_atomico_grave_utf8() {
        let pasta = pasta_de_teste("texto");
        let arquivo = pasta.join("a.txt");
        texto_atomico(&arquivo, "ação ✓").unwrap();
        assert_eq!(fs::read(&arquivo).unwrap(), "ação ✓".as_bytes());
        fs::remove_dir_all(&pasta).unwrap();
    }

    #[test]
    fn nome_temporario_variado_nao_colide() {
        let mut nomes: Vec<String> = (0..50)
            .map(|_| crate::windows::texto::nome_temporario("a."))
            .collect();
        nomes.sort();
        let total = nomes.len();
        nomes.dedup();
        assert_eq!(nomes.len(), total);
    }

    #[cfg(not(windows))]
    #[test]
    fn fora_do_windows_nunca_e_admin() {
        assert!(!is_admin());
    }
}
