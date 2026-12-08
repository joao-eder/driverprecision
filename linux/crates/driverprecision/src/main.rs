//! DriverPrecision para Linux — linha de comando.
//!
//! Por enquanto só a Saúde, somente leitura. A interface gráfica (egui) entra no próximo passo e
//! usa o mesmo `SaudeLinux`; este CLI é o que o CI roda.

use std::process::ExitCode;

use dp_core::Nivel;
use dp_platform::linux::{SaudeLinux, VERIFICACOES};
use dp_platform::FonteReal;

const VERSAO: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("saude") => saude(&args[1..]),
        Some("--version") | Some("-V") => {
            println!("DriverPrecision {VERSAO}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("DriverPrecision {VERSAO} (Linux)\n\nUso: driverprecision [saude] [--json]\n      driverprecision --version");
            ExitCode::from(2)
        }
    }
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

/// Lista das verificações (para a UI e para o teste do CLI).
pub fn verificacoes() -> &'static [dp_platform::linux::Verificacao] {
    VERIFICACOES
}
