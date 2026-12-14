//! A entrada do DriverPrecision.
//!
//! No Linux o binário é a janela e as páginas da linha de comando (`saude`, `drivers`, `jogos`,
//! `otimiza`); no Windows é o CLI do port (`scan`, `auto`, `baixar`, `instalar`). O código de
//! cada sistema fica no módulo próprio, e só o do alvo atual é compilado.

use std::process::ExitCode;

#[cfg(all(feature = "gui", target_os = "linux"))]
mod gui;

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
