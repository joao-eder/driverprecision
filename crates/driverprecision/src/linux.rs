//! DriverPrecision para Linux.
//!
//! A entrada fica em `main.rs` (que escolhe este módulo ou o CLI do Windows).
//! Sem argumentos abre a janela (se compilada com `gui`); `saude`, `drivers`, `jogos` e `otimiza`
//! imprimem a página na linha de comando — é o que o CI roda. GUI e CLI usam os mesmos coletores.

use std::process::ExitCode;

use dp_core::{resumo_ajustes, Nivel};
use dp_platform::linux::{
    sessao_grafica, DriversLinux, Gsettings, JogosLinux, OtimizacaoLinux, Preferencias, SaudeLinux,
};
use dp_platform::FonteReal;

#[cfg(feature = "gui")]
use dp_janela::linux::PlataformaLinux;

const VERSAO: &str = env!("CARGO_PKG_VERSION");

pub fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => janela(),
        Some("gui") => janela(),
        Some(qual @ ("saude" | "drivers" | "jogos" | "otimiza")) => pagina(qual, &args[1..]),
        Some("--version") | Some("-V") => {
            println!("DriverPrecision {VERSAO}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "DriverPrecision {VERSAO} (Linux)\n\nUso: driverprecision            abre a janela\n      driverprecision saude | drivers | jogos | otimiza [--json]\n      driverprecision --version"
            );
            ExitCode::from(2)
        }
    }
}

#[cfg(feature = "gui")]
fn janela() -> ExitCode {
    match dp_janela::abrir(Box::new(PlataformaLinux)) {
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

/// A página Otimização da linha de comando: os oito ajustes com o estado de cada um e as leituras
/// que só informam. Somente leitura — aplicar é na janela.
fn otimiza(args: &[String]) -> ExitCode {
    let mut preferencias = Gsettings;
    let da_sessao = if sessao_grafica() {
        Some(&mut preferencias as &mut dyn Preferencias)
    } else {
        None
    };
    let pagina = OtimizacaoLinux::nova(FonteReal).pagina(da_sessao);
    if args.iter().any(|a| a == "--json") {
        println!(
            "{}",
            serde_json::to_string_pretty(&pagina).expect("página serializável")
        );
        return ExitCode::SUCCESS;
    }
    println!("DriverPrecision {VERSAO} — Otimização (somente leitura)\n");
    println!("{}\n", resumo_ajustes(&pagina.ajustes));
    for i in &pagina.ajustes {
        println!(
            "{:<16} {:<34} {}",
            i.estado.rotulo(),
            i.ajuste.nome(),
            i.atual
        );
        let senha = if i.ajuste.pede_senha() {
            " (pede a sua senha)"
        } else {
            ""
        };
        println!(
            "                 risco {} · aplicar na janela: \"{}\"{senha}",
            i.ajuste.risco().rotulo(),
            match i.ajuste.acao() {
                Some(acao) => acao.rotulo(),
                None => i.ajuste.nome().to_string(),
            }
        );
    }
    println!("\nInformações (só leitura):");
    for r in &pagina.informacoes.resultados {
        println!("[{:>2}] {:<32} {}", r.nivel.simbolo(), r.nome, r.detalhe);
        if !r.dica.is_empty() {
            println!("      → {}", r.dica);
        }
    }
    ExitCode::SUCCESS
}

fn pagina(comando: &str, args: &[String]) -> ExitCode {
    if comando == "otimiza" {
        return otimiza(args);
    }
    let (titulo, relatorio) = match comando {
        "saude" => ("Saúde do PC", SaudeLinux::nova(FonteReal).relatorio()),
        "drivers" => (
            "Drivers e firmware",
            DriversLinux::nova(FonteReal).relatorio(),
        ),
        "jogos" => ("Jogos", JogosLinux::nova(FonteReal).relatorio()),
        _ => unreachable!("o despacho só aceita os quatro comandos"),
    };
    if args.iter().any(|a| a == "--json") {
        println!(
            "{}",
            serde_json::to_string_pretty(&relatorio).expect("relatório serializável")
        );
        return ExitCode::SUCCESS;
    }
    println!("DriverPrecision {VERSAO} — {titulo} (somente leitura)\n");
    for r in &relatorio.resultados {
        println!("[{:>2}] {:<32} {}", r.nivel.simbolo(), r.nome, r.detalhe);
        if !r.dica.is_empty() {
            println!("      → {}", r.dica);
        }
        // a linha de comando continua somente leitura: ela só avisa que a janela tem o botão
        if let Some(acao) = r.acao {
            println!(
                "      ⚙ ação disponível na janela: \"{}\" (pede a sua senha)",
                acao.rotulo()
            );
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
