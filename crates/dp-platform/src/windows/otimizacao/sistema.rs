//! O que o motor da Otimização precisa do sistema, atrás de uma trait.
//!
//! Os testes usam um [`Sistema`] falso em memória ([`crate::windows::falso::SistemaFalso`]); o app
//! usa [`SistemaReal`], que só existe no Windows: o registro de verdade, os programas do Windows e
//! a escrita atômica dos arquivos.

use std::path::{Path, PathBuf};
use std::time::Duration;

use dp_core::Erro;

use crate::windows::comandos::Execucao;
use crate::windows::registro::Registro;

/// O que o motor da Otimização precisa: registro, comandos, arquivos, relógio e pausa.
///
/// `Sync` porque a janela pode consultar o estado de outra thread; as implementações reais usam
/// chamadas independentes e o falso usa `Mutex`.
pub trait Sistema: Sync {
    /// O registro do Windows (o falso, em memória).
    fn registro(&self) -> &dyn Registro;

    /// Roda um programa sem shell, com o prazo dado (`_exec`/`_cmd` do Python usam prazos
    /// diferentes: 60 s no DNS, 3600 s no chkdsk, 5400 s no SFC).
    fn rodar_com(
        &self,
        programa: &Path,
        args: &[&str],
        timeout: Duration,
    ) -> Result<Execucao, Erro>;

    /// Roda um programa sem shell com uma pasta de trabalho (o `cwd` do `_run` da instalação).
    fn rodar_em(
        &self,
        programa: &Path,
        args: &[&str],
        _pasta: &Path,
        timeout: Duration,
    ) -> Result<Execucao, Erro> {
        self.rodar_com(programa, args, timeout)
    }

    /// Roda um programa sem shell, com o prazo padrão do `_cmd` (120 s).
    fn rodar(&self, programa: &Path, args: &[&str]) -> Result<Execucao, Erro> {
        self.rodar_com(programa, args, Duration::from_secs(120))
    }

    /// Roda o Windows PowerShell 5.1 com o script e devolve o stdout sem os espaços das pontas.
    fn powershell(&self, script: &str, timeout: Duration) -> Result<String, Erro>;

    /// Lê um arquivo de texto; `NotFound` é o `FileNotFoundError` do Python.
    fn ler_arquivo(&self, caminho: &Path) -> std::io::Result<String>;

    /// Grava um arquivo de texto de forma atômica, criando as pastas que faltarem.
    fn gravar_atomico(&self, caminho: &Path, texto: &str) -> std::io::Result<()>;

    /// `time.time()`.
    fn agora(&self) -> f64;

    /// `ligado_desde()`: o instante em que o Windows iniciou de verdade.
    fn ligado_desde(&self) -> f64;

    /// `time.sleep`.
    fn dormir(&self, segundos: u64);

    /// `dp.log`: o log da operação, quando há um.
    fn log(&self, mensagem: &str);

    /// `os.environ.get`: uma variável do ambiente (no Windows, sem diferenciar caixa).
    fn ambiente(&self, nome: &str) -> Option<String>;

    /// `Path.exists()`.
    fn existe(&self, caminho: &Path) -> bool;

    /// Nomes das subpastas (`iterdir()` filtrando diretórios).
    fn subpastas(&self, caminho: &Path) -> Vec<String>;

    /// `%SystemRoot%\System32`, onde ficam `ipconfig.exe`, `sfc.exe`, `chkdsk.exe`…
    fn sys32(&self) -> PathBuf;
}

/// O sistema de verdade. O registro e os comandos são os do Windows; a escrita atômica é a do app.
#[cfg(windows)]
pub struct SistemaReal {
    registro: crate::windows::registro::RegistroReal,
    comandos: crate::windows::comandos::ComandosReal,
    sys32: std::path::PathBuf,
}

#[cfg(windows)]
impl SistemaReal {
    /// O sistema da máquina, com a pasta `System32` das [`Pastas`](crate::windows::arquivos::Pastas).
    pub fn novo(pastas: &crate::windows::arquivos::Pastas) -> Self {
        SistemaReal {
            registro: crate::windows::registro::RegistroReal,
            comandos: crate::windows::comandos::ComandosReal,
            sys32: pastas.sys32.clone(),
        }
    }
}

#[cfg(windows)]
impl Sistema for SistemaReal {
    fn registro(&self) -> &dyn Registro {
        &self.registro
    }

    fn rodar_com(
        &self,
        programa: &Path,
        args: &[&str],
        timeout: Duration,
    ) -> Result<Execucao, Erro> {
        use crate::windows::comandos::{Comandos, Opcoes};
        self.comandos.rodar(programa, args, &Opcoes::new(timeout))
    }

    fn rodar_em(
        &self,
        programa: &Path,
        args: &[&str],
        pasta: &Path,
        timeout: Duration,
    ) -> Result<Execucao, Erro> {
        use crate::windows::comandos::{Comandos, Opcoes};
        let mut opcoes = Opcoes::new(timeout);
        opcoes.pasta = Some(pasta);
        self.comandos.rodar(programa, args, &opcoes)
    }

    fn powershell(&self, script: &str, timeout: Duration) -> Result<String, Erro> {
        crate::windows::comandos::powershell(&self.comandos, &self.sys32, script, timeout)
    }

    fn ler_arquivo(&self, caminho: &Path) -> std::io::Result<String> {
        std::fs::read_to_string(caminho)
    }

    fn gravar_atomico(&self, caminho: &Path, texto: &str) -> std::io::Result<()> {
        if let Some(pasta) = caminho.parent() {
            std::fs::create_dir_all(pasta)?;
        }
        crate::windows::arquivos::texto_atomico(caminho, texto)
    }

    fn agora(&self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0)
    }

    fn ligado_desde(&self) -> f64 {
        // O `ctypes` do original: GetTickCount64 em milissegundos desde a inicialização real.
        let tique = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
        self.agora() - tique as f64 / 1000.0
    }

    fn dormir(&self, segundos: u64) {
        std::thread::sleep(Duration::from_secs(segundos));
    }

    fn log(&self, mensagem: &str) {
        println!("{mensagem}");
    }

    fn ambiente(&self, nome: &str) -> Option<String> {
        std::env::var(nome).ok()
    }

    fn existe(&self, caminho: &Path) -> bool {
        caminho.exists()
    }

    fn subpastas(&self, caminho: &Path) -> Vec<String> {
        let Ok(entradas) = std::fs::read_dir(caminho) else {
            return Vec::new();
        };
        entradas
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()
    }

    fn sys32(&self) -> PathBuf {
        self.sys32.clone()
    }
}
