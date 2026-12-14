//! O que o motor da Otimização precisa do sistema, atrás de uma trait.
//!
//! Os testes usam um [`Sistema`] falso em memória ([`crate::windows::falso::SistemaFalso`]); o app
//! usa [`SistemaReal`], que só existe no Windows: o registro de verdade, os programas do Windows e
//! a escrita atômica dos arquivos.

use std::path::Path;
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

    /// Roda um programa sem shell, com o prazo padrão do `_cmd` (120 s).
    fn rodar(&self, programa: &Path, args: &[&str]) -> Result<Execucao, Erro>;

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

    fn rodar(&self, programa: &Path, args: &[&str]) -> Result<Execucao, Erro> {
        use crate::windows::comandos::{Comandos, Opcoes};
        self.comandos
            .rodar(programa, args, &Opcoes::new(Duration::from_secs(120)))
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
}
