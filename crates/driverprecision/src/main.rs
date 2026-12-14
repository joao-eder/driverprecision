//! A entrada do DriverPrecision.
//!
//! No Linux o binário é a janela e as páginas da linha de comando (`saude`, `drivers`, `jogos`,
//! `otimiza`); no Windows é o CLI do port (`scan`, `auto`, `baixar`, `instalar`). O código de
//! cada sistema fica no módulo próprio, e só o do alvo atual é compilado.

// No Windows, o build com a janela é um app gráfico, como o `--noconsole` do PyInstaller na
// v1.6.1: sem console nenhum atrás da janela. O build sem a feature `gui` continua console,
// porque é o CLI (`scan`, `auto`, `baixar`, `instalar`) e imprime a saída.
#![cfg_attr(all(windows, feature = "gui"), windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    linux::main()
}

#[cfg(windows)]
mod cli;

#[cfg(windows)]
fn main() -> ExitCode {
    cli::main()
}

#[cfg(not(any(target_os = "linux", windows)))]
fn main() -> ExitCode {
    eprintln!("DriverPrecision: este sistema ainda não tem port.");
    ExitCode::from(2)
}
