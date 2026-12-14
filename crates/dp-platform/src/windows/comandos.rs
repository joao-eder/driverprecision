//! Comandos do Windows atrás de uma trait.
//!
//! O app roda as ferramentas do Windows sempre sem shell (`subprocess.run` com lista), captura
//! stdout e stderr e encerra o processo se ele passar do tempo máximo. [`ComandosReal`] faz o
//! mesmo com o `std`: `CreateProcess` direto, sem janela (`CREATE_NO_WINDOW`), saída lida por duas
//! threads e `kill` no estouro do prazo.
//!
//! [`powershell`] monta e roda o mesmo `powershell.exe` do original (script em base64 UTF-16LE,
//! sem o `PSModulePath` herdado) e traduz o erro do PowerShell para texto legível ([`erro_ps`]).

use std::path::Path;
use std::time::Duration;

use dp_core::Erro;

use crate::windows::texto;

/// Como rodar um comando, como o `subprocess.run` do original.
#[derive(Debug, Clone, Copy)]
pub struct Opcoes<'a> {
    /// Pasta de trabalho; `None` = a do processo.
    pub pasta: Option<&'a Path>,
    /// Tempo máximo; ao estourar, o processo é encerrado.
    pub timeout: Duration,
    /// Variáveis de ambiente a não passar ao filho (nomes sem diferença de caixa).
    pub sem_ambiente: &'a [&'a str],
}

impl<'a> Opcoes<'a> {
    pub fn new(timeout: Duration) -> Self {
        Opcoes {
            pasta: None,
            timeout,
            sem_ambiente: &[],
        }
    }

    pub fn com_pasta(mut self, pasta: &'a Path) -> Self {
        self.pasta = Some(pasta);
        self
    }

    pub fn sem_ambiente(mut self, nomes: &'a [&'a str]) -> Self {
        self.sem_ambiente = nomes;
        self
    }
}

/// O que o processo devolveu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Execucao {
    /// Código de saída como o Python o mostra: o DWORD do Windows, sem sinal (por isso `i64`).
    pub codigo: i64,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Roda um programa sem shell, com prazo e ambiente controlados.
pub trait Comandos {
    fn rodar(&self, programa: &Path, args: &[&str], opcoes: &Opcoes) -> Result<Execucao, Erro>;
}

/// A mensagem do `subprocess.TimeoutExpired` como o `erro_texto` do app a mostra:
/// `TimeoutExpired: Command '['powercfg', '/list']' timed out after 120 seconds`.
pub fn mensagem_de_timeout(programa: &Path, args: &[&str], timeout: Duration) -> String {
    let programa = programa.to_string_lossy();
    let mut lista: Vec<&str> = Vec::with_capacity(args.len() + 1);
    lista.push(&programa);
    lista.extend_from_slice(args);
    format!(
        "TimeoutExpired: Command '{}' timed out after {} seconds",
        texto::repr_lista(&lista),
        timeout.as_secs_f64()
    )
}

/// `_erro_ps`: o erro do PowerShell em texto legível. Ele devolve XML `CLIXML` quando a saída é
/// capturada; cada `<S S="Error">…</S>` é uma linha, juntada e com os espaços normalizados.
pub fn erro_ps(err: &str) -> String {
    let mut texto = err.to_string();
    if texto.contains("CLIXML") {
        let mut partes = String::new();
        let mut resto = texto.as_str();
        while let Some(ini) = resto.find("<S S=\"Error\">") {
            let depois = &resto[ini + "<S S=\"Error\">".len()..];
            match depois.find("</S>") {
                Some(fim) => {
                    partes.push_str(&depois[..fim]);
                    resto = &depois[fim + "</S>".len()..];
                }
                None => break,
            }
        }
        texto = partes.replace("_x000D__x000A_", " ");
        texto = texto::unescape(&texto::normaliza_espacos(&texto));
    }
    let texto = texto::strip_python(&texto);
    texto.chars().take(600).collect()
}

/// Roda o Windows PowerShell 5.1 como o original e devolve o stdout sem os espaços das pontas.
pub fn powershell(
    comandos: &dyn Comandos,
    sys32: &Path,
    script: &str,
    timeout: Duration,
) -> Result<String, Erro> {
    const PRE: &str =
        "$ProgressPreference='SilentlyContinue';[Console]::OutputEncoding=[Text.Encoding]::UTF8;";
    let enc = texto::base64(&texto::utf16le(&format!("{PRE}{script}")));
    let exe = sys32
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    let opcoes = Opcoes::new(timeout).sem_ambiente(&["PSModulePath"]);
    let r = comandos.rodar(
        &exe,
        &[
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &enc,
        ],
        &opcoes,
    )?;
    let out = texto::strip_python(&String::from_utf8_lossy(&r.stdout)).to_string();
    if r.codigo != 0 {
        let detalhe = erro_ps(&String::from_utf8_lossy(&r.stderr));
        let mensagem = if detalhe.is_empty() {
            format!("código de saída {}", r.codigo)
        } else {
            detalhe
        };
        return Err(Erro::novo(mensagem));
    }
    Ok(out)
}

// --------------------------------------------------------------------------- implementação real

#[cfg(windows)]
mod real {
    use super::*;
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    /// Roda os programas do Windows sem shell e sem janela.
    #[derive(Debug, Default, Clone, Copy)]
    pub struct ComandosReal;

    impl Comandos for ComandosReal {
        fn rodar(&self, programa: &Path, args: &[&str], opcoes: &Opcoes) -> Result<Execucao, Erro> {
            use std::os::windows::process::CommandExt;

            let mut comando = Command::new(programa);
            comando.args(args);
            if let Some(pasta) = opcoes.pasta {
                comando.current_dir(pasta);
            }
            if !opcoes.sem_ambiente.is_empty() {
                // O ambiente do Windows não diferencia caixa, e o Python filtra por `k.upper()`.
                comando.env_clear();
                for (chave, valor) in std::env::vars_os() {
                    let texto = chave.to_string_lossy();
                    if opcoes
                        .sem_ambiente
                        .iter()
                        .any(|nome| texto.eq_ignore_ascii_case(nome))
                    {
                        continue;
                    }
                    comando.env(chave, valor);
                }
            }
            let mut filho = comando
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| Erro::novo(e.to_string()))?;
            let mut out = filho.stdout.take().expect("stdout capturado");
            let mut err = filho.stderr.take().expect("stderr capturado");
            let t_out = std::thread::spawn(move || {
                let mut b = Vec::new();
                let _ = out.read_to_end(&mut b);
                b
            });
            let t_err = std::thread::spawn(move || {
                let mut b = Vec::new();
                let _ = err.read_to_end(&mut b);
                b
            });
            let prazo = Instant::now() + opcoes.timeout;
            let estado = loop {
                match filho.try_wait() {
                    Ok(Some(e)) => break Some(e),
                    Ok(None) if Instant::now() >= prazo => {
                        let _ = filho.kill();
                        let _ = filho.wait();
                        break None;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(25)),
                    Err(e) => return Err(Erro::novo(e.to_string())),
                }
            };
            let stdout = t_out.join().unwrap_or_default();
            let stderr = t_err.join().unwrap_or_default();
            match estado {
                Some(status) => Ok(Execucao {
                    // `GetExitCodeProcess` devolve o DWORD sem sinal, como o `returncode` do
                    // Python; o `code()` do std é i32, então desfaz o sinal.
                    codigo: i64::from(status.code().unwrap_or_default() as u32),
                    stdout,
                    stderr,
                }),
                None => Err(Erro::novo(mensagem_de_timeout(
                    programa,
                    args,
                    opcoes.timeout,
                ))),
            }
        }
    }
}

#[cfg(windows)]
pub use real::ComandosReal;

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::ComandosFalso;

    /// Decodificador base64 só para os testes (o app só precisa codificar).
    fn base64_inv(texto: &str) -> Vec<u8> {
        const ALFABETO: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut bits = 0u32;
        let mut n = 0u32;
        let mut saida = Vec::new();
        for &c in texto.as_bytes() {
            if c == b'=' {
                break;
            }
            let valor = ALFABETO.iter().position(|&a| a == c).unwrap() as u32;
            bits = (bits << 6) | valor;
            n += 6;
            if n >= 8 {
                n -= 8;
                saida.push((bits >> n) as u8);
                bits &= (1 << n) - 1;
            }
        }
        saida
    }

    fn utf16le_inv(bytes: &[u8]) -> String {
        let unidades: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        String::from_utf16(&unidades).unwrap()
    }

    #[test]
    fn a_mensagem_de_timeout_e_a_do_python_com_a_classe_na_frente() {
        let msg = mensagem_de_timeout(Path::new("powercfg"), &["/list"], Duration::from_secs(120));
        assert_eq!(
            msg,
            "TimeoutExpired: Command '['powercfg', '/list']' timed out after 120 seconds"
        );
    }

    #[test]
    fn erro_ps_extrai_o_texto_do_clixml() {
        let xml = r#"#< CLIXML
<Objs Version="1.1.0.1" xmlns="http://schemas.microsoft.com/powershell/2004/04"><Obj S="progress" RefId="0"><TN RefId="0"><T>System.Management.Automation.PSCustomObject</T><TN>T</TN></T></TN><MS><I64 N="SourceId">1</I64><PR N="Record"><AV>Preparando módulos para uso</AV><AI>0</AI><Nil /><PI>-1</PI><PC>-1</PC><T>Processing</T><SR>-1</SR><SD>Concluído</SD></PR></MS></Obj><S S="Error">+ CategoryInfo          : NotSpecified: (:) [], MethodInvocationException_x000D__x000A_</S><S S="Error">    + FullyQualifiedErrorId : InvalidArgument_x000D__x000A_</S></Objs>"#;
        let texto = erro_ps(xml);
        assert!(texto.starts_with("+ CategoryInfo"), "{texto}");
        assert!(
            texto.contains(" + FullyQualifiedErrorId : InvalidArgument"),
            "{texto}"
        );
        assert!(!texto.contains("_x000D_"), "{texto}");
    }

    #[test]
    fn erro_ps_sem_clixml_so_apareia_e_corta_em_600() {
        assert_eq!(erro_ps("  erro\n  "), "erro");
        let longo = "a".repeat(700);
        assert_eq!(erro_ps(&longo).chars().count(), 600);
        // corte em caracteres, não em bytes
        let acentos = "á".repeat(700);
        assert_eq!(erro_ps(&acentos).chars().count(), 600);
    }

    #[test]
    fn powershell_monta_o_script_como_o_python() {
        let fake = ComandosFalso::novo();
        fake.responder(Execucao {
            codigo: 0,
            stdout: b"  ol\xc3\xa1  \n".to_vec(),
            stderr: Vec::new(),
        });
        let saida = powershell(
            &fake,
            Path::new("/win/System32"),
            "'olá ' + (1+1)",
            Duration::from_secs(600),
        )
        .unwrap();
        assert_eq!(saida, "olá");
        let chamadas = fake.chamadas();
        assert_eq!(chamadas.len(), 1);
        let c = &chamadas[0];
        assert_eq!(
            c.programa,
            Path::new("/win/System32/WindowsPowerShell/v1.0/powershell.exe")
        );
        assert_eq!(
            c.args[0..5],
            [
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand"
            ]
        );
        let bytes = base64_inv(&c.args[5]);
        let script = utf16le_inv(&bytes);
        assert_eq!(
            script,
            "$ProgressPreference='SilentlyContinue';[Console]::OutputEncoding=[Text.Encoding]::UTF8;'olá ' + (1+1)"
        );
        assert_eq!(c.sem_ambiente, ["PSModulePath"]);
        assert_eq!(c.timeout, Duration::from_secs(600));
        assert_eq!(c.pasta, None);
    }

    #[test]
    fn powershell_com_erro_usa_o_stderr_ou_o_codigo() {
        let fake = ComandosFalso::novo();
        fake.responder(Execucao {
            codigo: 1,
            stdout: Vec::new(),
            stderr: b"throw: falhou".to_vec(),
        });
        let erro =
            powershell(&fake, Path::new("/w"), "throw", Duration::from_secs(60)).unwrap_err();
        assert_eq!(erro.to_string(), "throw: falhou");

        let fake = ComandosFalso::novo();
        fake.responder(Execucao {
            codigo: 2,
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
        let erro = powershell(&fake, Path::new("/w"), "x", Duration::from_secs(60)).unwrap_err();
        assert_eq!(erro.to_string(), "código de saída 2");
    }
}
