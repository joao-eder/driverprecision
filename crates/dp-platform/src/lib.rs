//! O que o DriverPrecision precisa da máquina, atrás de uma trait.
//!
//! Toda leitura da Saúde passa por [`Fonte`]: arquivo, listagem, comando, espaço em disco. A
//! implementação real só usa `std` + `libc` (sem shell, com timeout); os testes usam uma
//! implementação falsa com o conteúdo que quiserem, então cada verificação é testável em
//! qualquer sistema sem depender do estado da máquina.
//!
//! [`Fonte`] e [`FonteReal`] são do Linux (espaço em disco pelo `statvfs`). O Windows tem a
//! própria base em [`windows`]: registro, comandos, arquivos e rede, cada um atrás de uma
//! trait com uma implementação falsa para os testes. O módulo `windows` compila em qualquer
//! sistema (as regras puras são testadas em qualquer um); só o I/O de verdade do Windows, como
//! o registro e o `IsUserAnAdmin`, é compilado exclusivamente no Windows.

#[cfg(target_os = "linux")]
pub mod linux;
pub mod windows;

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Tempo máximo para um comando do sistema antes de ser encerrado.
pub const TEMPO_MAXIMO: Duration = Duration::from_secs(20);

/// Resultado de um comando: código de saída, stdout e stderr. `expirou` = encerrado por timeout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saida {
    pub codigo: i32,
    pub saida: String,
    pub erro: String,
    pub expirou: bool,
}

impl Saida {
    pub fn ok(saida: &str) -> Self {
        Saida {
            codigo: 0,
            saida: saida.to_string(),
            erro: String::new(),
            expirou: false,
        }
    }
}

/// Espaço de um sistema de arquivos, em bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Espaco {
    pub total: u64,
    pub livre: u64,
}

impl Espaco {
    pub fn livre_pct(&self) -> f64 {
        if self.total == 0 {
            return 100.0;
        }
        self.livre as f64 / self.total as f64 * 100.0
    }
}

pub trait Fonte {
    /// Conteúdo de um arquivo de texto (perde bytes inválidos em vez de falhar).
    fn ler(&self, caminho: &str) -> io::Result<String>;
    fn existe(&self, caminho: &str) -> bool;
    /// Nomes (sem o diretório) das entradas de um diretório.
    fn listar(&self, diretorio: &str) -> io::Result<Vec<String>>;
    /// Roda um programa sem shell, com timeout. `NotFound` se o programa não está instalado.
    fn comando(&self, programa: &str, args: &[&str]) -> io::Result<Saida>;
    fn espaco(&self, caminho: &str) -> io::Result<Espaco>;
    /// Soma dos tamanhos dos arquivos abaixo do diretório (sem seguir links; erros ignorados).
    fn tamanho(&self, diretorio: &str) -> u64;
    /// Pasta pessoal do usuário.
    fn home(&self) -> Option<PathBuf>;
}

// --------------------------------------------------------------------------- implementação real

#[derive(Debug, Default, Clone, Copy)]
pub struct FonteReal;

impl Fonte for FonteReal {
    fn ler(&self, caminho: &str) -> io::Result<String> {
        let mut bytes = Vec::new();
        fs::File::open(caminho)?.read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn existe(&self, caminho: &str) -> bool {
        Path::new(caminho).exists()
    }

    fn listar(&self, diretorio: &str) -> io::Result<Vec<String>> {
        let mut nomes: Vec<String> = fs::read_dir(diretorio)?
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        nomes.sort();
        Ok(nomes)
    }

    fn comando(&self, programa: &str, args: &[&str]) -> io::Result<Saida> {
        rodar(programa, args, TEMPO_MAXIMO)
    }

    fn espaco(&self, caminho: &str) -> io::Result<Espaco> {
        espaco_statvfs(caminho)
    }

    fn tamanho(&self, diretorio: &str) -> u64 {
        let mut pilha = vec![PathBuf::from(diretorio)];
        let mut total = 0u64;
        while let Some(p) = pilha.pop() {
            let Ok(entradas) = fs::read_dir(&p) else {
                continue;
            };
            for e in entradas.flatten() {
                let Ok(meta) = e.metadata() else { continue };
                if meta.is_dir() {
                    pilha.push(e.path());
                } else if meta.is_file() {
                    total += meta.len();
                }
            }
        }
        total
    }

    fn home(&self) -> Option<PathBuf> {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

/// Espaço de um sistema de arquivos pelo `statvfs` (chamada do Linux).
#[cfg(target_os = "linux")]
fn espaco_statvfs(caminho: &str) -> io::Result<Espaco> {
    // SAFETY: statvfs só escreve na estrutura apontada; o caminho é um ponteiro válido para uma
    // CString terminada em NUL. O campo f_frsize é o tamanho de bloco (f_bsize é legado).
    let c = std::ffi::CString::new(caminho)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "caminho com NUL"))?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Espaco {
        total: st.f_frsize as u64 * st.f_blocks as u64,
        livre: st.f_frsize as u64 * st.f_bavail as u64,
    })
}

/// Fora do Linux a [`FonteReal`] não mede disco: o Windows não a usa (tem a própria base em
/// [`windows`]), e o erro deixa isso explícito em vez de inventar um número.
#[cfg(not(target_os = "linux"))]
fn espaco_statvfs(_caminho: &str) -> io::Result<Espaco> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "espaço em disco: só no Linux",
    ))
}

/// Roda um programa sem shell, captura stdout e stderr em paralelo e encerra se passar do timeout.
pub fn rodar(programa: &str, args: &[&str], timeout: Duration) -> io::Result<Saida> {
    let mut filho = Command::new(programa)
        .args(args)
        .env("LC_ALL", "C") // saída em inglês, números com ponto: o que os parsers esperam
        .env("LANG", "C")
        .env("SYSTEMD_PAGER", "")
        .env("PAGER", "cat")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut out = filho.stdout.take().unwrap();
    let mut err = filho.stderr.take().unwrap();
    let t_out = std::thread::spawn(move || ler_tudo(&mut out));
    let t_err = std::thread::spawn(move || ler_tudo(&mut err));

    let prazo = Instant::now() + timeout;
    let estado = loop {
        match filho.try_wait()? {
            Some(e) => break Some(e),
            None if Instant::now() >= prazo => {
                let _ = filho.kill();
                let _ = filho.wait();
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(25)),
        }
    };
    let texto = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned();
    Ok(Saida {
        codigo: estado.and_then(|e| e.code()).unwrap_or(-1),
        saida: texto(t_out.join().unwrap_or_default()),
        erro: texto(t_err.join().unwrap_or_default()),
        expirou: estado.is_none(),
    })
}

fn ler_tudo(r: &mut impl Read) -> Vec<u8> {
    let mut b = Vec::new();
    let _ = r.read_to_end(&mut b);
    b
}

/// Resolve um nome com timeout (a resolução do sistema pode demorar dezenas de segundos se a rede
/// caiu). `Ok(None)` = não resolveu a tempo.
pub fn resolver_com_timeout(
    host: &str,
    timeout: Duration,
) -> io::Result<Option<Vec<std::net::SocketAddr>>> {
    use std::net::ToSocketAddrs;
    let (tx, rx) = mpsc::channel();
    let host = host.to_string();
    std::thread::spawn(move || {
        let _ = tx.send((host.as_str(), 0u16).to_socket_addrs().map(|i| i.collect()));
    });
    match rx.recv_timeout(timeout) {
        Ok(r) => r.map(Some),
        Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::Error::other("resolvedor encerrado")),
    }
}

// Os três testes usam programas do Unix (echo, sleep, sh) e a raiz `/`: só existem lá.
#[cfg(all(test, unix))]
mod testes {
    use super::*;

    #[test]
    fn comando_sem_shell_e_com_timeout() {
        // "echo" não é builtin aqui: é /bin/echo, com os argumentos intactos (o ponto e vírgula é só texto)
        let s = rodar("echo", &["a;b", "$(id)"], TEMPO_MAXIMO).unwrap();
        assert_eq!(s.codigo, 0);
        assert_eq!(s.saida.trim(), "a;b $(id)");
        assert!(!s.expirou);

        let s = rodar("sleep", &["5"], Duration::from_millis(300)).unwrap();
        assert!(s.expirou);
        assert_eq!(s.codigo, -1);

        let e = rodar("programa-que-nao-existe", &[], TEMPO_MAXIMO).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn stderr_e_separado() {
        let s = rodar(
            "sh",
            &["-c", "echo fora; echo erro >&2; exit 3"],
            TEMPO_MAXIMO,
        )
        .unwrap();
        assert_eq!(s.saida.trim(), "fora");
        assert_eq!(s.erro.trim(), "erro");
        assert_eq!(s.codigo, 3);
    }

    #[test]
    fn espaco_do_root_existe() {
        let e = FonteReal.espaco("/").unwrap();
        assert!(e.total > 0 && e.livre <= e.total);
        assert!((0.0..=100.0).contains(&e.livre_pct()));
    }
}
