//! DriverPrecision para Linux.
//!
//! Sem argumentos abre a janela (se compilada com `gui`); `saude` imprime a Saúde na linha de
//! comando e é o que o CI roda. Mesmo `SaudeLinux` nos dois casos.

use std::process::ExitCode;

use dp_core::Nivel;
use dp_platform::linux::SaudeLinux;
use dp_platform::FonteReal;

#[cfg(feature = "gui")]
mod gui;

const VERSAO: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => janela(),
        Some("gui") => janela(),
        Some("saude") => saude(&args[1..]),
        Some("--version") | Some("-V") => {
            println!("DriverPrecision {VERSAO}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "DriverPrecision {VERSAO} (Linux)\n\nUso: driverprecision            abre a janela\n      driverprecision saude [--json]\n      driverprecision --version"
            );
            ExitCode::from(2)
        }
    }
}

#[cfg(feature = "gui")]
fn janela() -> ExitCode {
    match gui::abrir() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Não consegui abrir a janela ({e}). Sem display? Use `driverprecision saude` para a linha de comando.");
            ExitCode::from(1)
        }
    }
}

#[cfg(not(feature = "gui"))]
fn janela() -> ExitCode {
    eprintln!("Compilado sem a janela. Use `driverprecision saude`.");
    ExitCode::from(2)
}

fn saude(args: &[String]) -> ExitCode {
    let relatorio = SaudeLinux::nova(FonteReal).relatorio();
    if args.iter().any(|a| a == "--json") {
        println!(
            "{}",
            serde_json::to_string_pretty(&relatorio).expect("relatório serializável")
        );
        return ExitCode::SUCCESS;
    }
    println!("DriverPrecision {VERSAO} — Saúde do PC (somente leitura)\n");
    for r in &relatorio.resultados {
        println!("[{:>2}] {:<28} {}", r.nivel.simbolo(), r.nome, r.detalhe);
        if !r.dica.is_empty() {
            println!("      → {}", r.dica);
        }
    }
    println!(
        "\n{}: {} OK, {} informação, {} aviso, {} atenção, {} não se aplicam",
        relatorio.geral().rotulo(),
        relatorio.contar(Nivel::Ok),
        relatorio.contar(Nivel::Info),
        relatorio.contar(Nivel::Aviso),
        relatorio.contar(Nivel::Atencao),
        relatorio.contar(Nivel::Inaplicavel)
    );
    ExitCode::SUCCESS
}
