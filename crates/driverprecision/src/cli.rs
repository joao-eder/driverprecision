//! A linha de comando do Windows: `scan`, `auto`, `baixar` e `instalar`.
//!
//! É o `main()` do `driverprecision.py`: as mesmas flags, as mesmas mensagens e os mesmos códigos
//! de saída. Sem argumentos o Python abre a janela (`driverprecision_gui`); aqui ela é a janela do
//! `dp-janela` com o backend do Windows.

use std::io::{BufRead, Write};
use std::process::ExitCode;

use dp_core::windows::drivers::Candidato;
use dp_core::windows::relatorio::{achar_cands, recomendados, Estado};
use dp_core::Erro;
#[cfg(feature = "gui")]
use dp_platform::windows::arquivos::reabrir_como_admin;
use dp_platform::windows::arquivos::{is_admin, Pastas};
use dp_platform::windows::download::baixar_um;
use dp_platform::windows::fontes::AcessoReal;
use dp_platform::windows::instalacao::{instalar_lista, ponto_restauracao};
use dp_platform::windows::otimizacao::sistema::SistemaReal;
use dp_platform::windows::{relogio, scan};

const VERSAO: &str = env!("CARGO_PKG_VERSION");

const USO: &str = "\
uso: driverprecision {scan,auto,baixar,instalar} [opções]

  scan      inventário + busca nas fontes + relatório (somente leitura)
  auto      verifica, baixa e instala os recomendados sem perguntas (admin)
  baixar    baixa e valida (hash + assinatura) sem instalar
  instalar  instala os IDs dados, ou todos os recomendados se nenhum for dado (admin)

Opções do scan: --sem-oem --sem-wu --sem-catalogo --sem-fabricantes --nao-abrir
Opções do instalar: --sim (não perguntar)
  --version mostra a versão";

/// O que os comandos recebem já pronto: as pastas, o sistema real e o acesso de rede/cache.
struct Contexto {
    pastas: Pastas,
    sistema: SistemaReal,
    acesso: AcessoReal,
}

impl Contexto {
    fn novo() -> Result<Self, Erro> {
        let pastas =
            Pastas::do_ambiente().map_err(|e| Erro::novo(format!("pastas do app: {e}")))?;
        let sistema = SistemaReal::novo(&pastas);
        let acesso = AcessoReal::novo(pastas.clone());
        Ok(Contexto {
            pastas,
            sistema,
            acesso,
        })
    }
}

/// A entrada: lê os argumentos e despacha. Erros de programa saem como `Erro: ...` (código 1),
/// como o `main()` do Python; as mensagens de uso saem como o `argparse` (código 2).
pub fn main() -> ExitCode {
    let brutos: Vec<String> = std::env::args().skip(1).collect();
    let sem_elevar = brutos.iter().any(|a| a == "--sem-elevar");
    let args: Vec<String> = brutos.into_iter().filter(|a| a != "--sem-elevar").collect();
    // Sem argumentos (duplo clique) é a janela, como o Python; `--sem-elevar` marca a instância
    // que o UAC já reabriu como administrador.
    if args.is_empty() {
        return sem_argumentos(sem_elevar);
    }
    match executar(&args) {
        Ok(codigo) => codigo,
        Err(ex) => {
            eprintln!("Erro: {ex}");
            ExitCode::FAILURE
        }
    }
}

/// A janela do app, reabrindo elevada quando dá (um aviso do UAC; recusar continua sem admin,
/// com as ações desabilitadas, como o `_elevar_se_preciso` do Python).
#[cfg(feature = "gui")]
fn sem_argumentos(sem_elevar: bool) -> ExitCode {
    if !is_admin() && !sem_elevar && reabrir_como_admin() {
        return ExitCode::SUCCESS;
    }
    match abrir_janela() {
        Ok(codigo) => codigo,
        Err(ex) => {
            eprintln!("Erro: {ex}");
            ExitCode::FAILURE
        }
    }
}

/// Sem a janela compilada (`--no-default-features`), o comando sem argumentos mostra o uso.
#[cfg(not(feature = "gui"))]
fn sem_argumentos(_sem_elevar: bool) -> ExitCode {
    eprintln!("{USO}");
    ExitCode::from(2)
}

/// Abre a janela com as cinco páginas do Windows.
#[cfg(feature = "gui")]
fn abrir_janela() -> Result<ExitCode, Erro> {
    let plataforma = dp_janela::windows::PlataformaWindows::novo()?;
    dp_janela::abrir(Box::new(plataforma))
        .map_err(|e| Erro::novo(format!("não consegui abrir a janela: {e}")))?;
    Ok(ExitCode::SUCCESS)
}

fn executar(args: &[String]) -> Result<ExitCode, Erro> {
    if args.iter().any(|a| a == "--version") {
        println!("DriverPrecision {VERSAO}");
        return Ok(ExitCode::SUCCESS);
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USO}");
        return Ok(ExitCode::SUCCESS);
    }
    let Some(comando) = args.first().map(String::as_str) else {
        eprintln!("{USO}");
        return Ok(ExitCode::from(2));
    };
    let resto = &args[1..];
    match comando {
        "scan" => cmd_scan(resto),
        "auto" => cmd_auto(),
        "baixar" => cmd_baixar(resto),
        "instalar" => cmd_instalar(resto),
        outro => {
            eprintln!("driverprecision: comando inválido: {outro}\n\n{USO}");
            Ok(ExitCode::from(2))
        }
    }
}

fn opcoes_do_scan(resto: &[String]) -> Result<scan::Opcoes, ExitCode> {
    let mut opcoes = scan::Opcoes::default();
    for arg in resto {
        match arg.as_str() {
            "--sem-oem" => opcoes.sem_oem = true,
            "--sem-wu" => opcoes.sem_wu = true,
            "--sem-catalogo" => opcoes.sem_catalogo = true,
            "--sem-fabricantes" => opcoes.sem_fabricantes = true,
            "--nao-abrir" => opcoes.nao_abrir = true,
            outro => {
                eprintln!("driverprecision scan: opção inválida: {outro}");
                return Err(ExitCode::from(2));
            }
        }
    }
    Ok(opcoes)
}

fn cmd_scan(resto: &[String]) -> Result<ExitCode, Erro> {
    let opcoes = match opcoes_do_scan(resto) {
        Ok(o) => o,
        Err(codigo) => return Ok(codigo),
    };
    let ctx = Contexto::novo()?;
    scan::scan(
        &ctx.sistema,
        &ctx.acesso,
        &ctx.pastas,
        &opcoes,
        relogio::agora(),
    )?;
    Ok(ExitCode::SUCCESS)
}

fn cmd_auto() -> Result<ExitCode, Erro> {
    if !is_admin() {
        return Ok(morrer("O modo auto exige terminal como Administrador."));
    }
    let ctx = Contexto::novo()?;
    let opcoes = scan::Opcoes {
        nao_abrir: true,
        ..scan::Opcoes::default()
    };
    scan::scan(
        &ctx.sistema,
        &ctx.acesso,
        &ctx.pastas,
        &opcoes,
        relogio::agora(),
    )?;
    instalar(&ctx, &[], true)
}

fn cmd_baixar(ids: &[String]) -> Result<ExitCode, Erro> {
    if ids.is_empty() {
        eprintln!("driverprecision baixar: informe ao menos um ID\n\n{USO}");
        return Ok(ExitCode::from(2));
    }
    let ctx = Contexto::novo()?;
    let Some(estado) = carregar_estado(&ctx.pastas)? else {
        return Ok(ExitCode::FAILURE);
    };
    let cands = match achar_cands(&estado, ids) {
        Ok(cs) => cs,
        Err(ex) => return Ok(morrer(&ex.to_string())),
    };
    for c in cands {
        println!("\n{} - {}", c.cid, c.titulo);
        match baixar_um(&ctx.sistema, &ctx.acesso, &c, &ctx.pastas.saida) {
            Ok(Some(caminho)) => println!("  OK: {}", caminho.display()),
            Ok(None) => {}
            Err(ex) => println!("  FALHOU: {ex}"),
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_instalar(resto: &[String]) -> Result<ExitCode, Erro> {
    let mut sim = false;
    let mut ids: Vec<String> = Vec::new();
    for arg in resto {
        match arg.as_str() {
            "--sim" => sim = true,
            outro if outro.starts_with('-') => {
                eprintln!("driverprecision instalar: opção inválida: {outro}");
                return Ok(ExitCode::from(2));
            }
            _ => ids.push(arg.clone()),
        }
    }
    if !is_admin() {
        return Ok(morrer("Instalar exige terminal como Administrador."));
    }
    let ctx = Contexto::novo()?;
    instalar(&ctx, &ids, sim)
}

/// O `cmd_instalar` do Python: lista, confirma, cria o ponto de restauração e instala em lote.
fn instalar(ctx: &Contexto, ids: &[String], sim: bool) -> Result<ExitCode, Erro> {
    let Some(mut estado) = carregar_estado(&ctx.pastas)? else {
        return Ok(ExitCode::FAILURE);
    };
    let cs: Vec<Candidato> = if ids.is_empty() {
        recomendados(&mut estado.devices)
            .into_iter()
            .filter_map(|(di, ci)| estado.devices.get(di)?.candidatos.get(ci).cloned())
            .collect()
    } else {
        match achar_cands(&estado, ids) {
            Ok(cs) => cs,
            Err(ex) => return Ok(morrer(&ex.to_string())),
        }
    };
    if cs.is_empty() {
        return Ok(morrer("Nada recomendado para instalar."));
    }
    println!("Será instalado:");
    for c in &cs {
        println!(
            "  - {}  {}  v{}  [{}]",
            c.cid,
            c.titulo,
            versao_ou_none(c),
            c.nome_fonte
        );
    }
    if !sim && !confirma("\nDigite SIM para continuar: ") {
        return Ok(morrer("Cancelado."));
    }
    println!("Criando ponto de restauração...");
    let (ok, msg) = ponto_restauracao(&ctx.sistema);
    if ok {
        println!("  criado");
    } else {
        println!("  não foi possível: {msg}");
    }
    if !ok {
        println!(
            "  Sugestão: a Proteção do sistema parece desligada. Para ter como voltar atrás, ligue em \
             Painel de Controle > Sistema > Proteção do sistema (o programa não muda essa configuração)."
        );
    }
    if !ok && !sim && !confirma("Continuar sem ponto de restauração? (SIM/não): ") {
        return Ok(morrer("Cancelado."));
    }
    let r = instalar_lista(&ctx.sistema, &ctx.acesso, &cs, &ctx.pastas.saida);
    println!(
        "\nConcluído: {} instalados, {} com falha.{}",
        r.ok.len(),
        r.falha.len(),
        if r.reboot {
            " Reinicie o computador."
        } else {
            ""
        }
    );
    Ok(ExitCode::SUCCESS)
}

/// A versão do candidato como o Python mostra (`version`, senão `pkg_version`, senão `None`).
fn versao_ou_none(c: &Candidato) -> String {
    c.versao
        .clone()
        .or_else(|| c.versao_pacote.clone())
        .unwrap_or_else(|| "None".to_string())
}

/// O `carregar_estado` do Python: sem o `ultimo_scan.json` o comando termina com a mensagem dele.
fn carregar_estado(pastas: &Pastas) -> Result<Option<Estado>, Erro> {
    if !pastas.estado.exists() {
        eprintln!("Rode 'scan' primeiro (não há ultimo_scan.json nesta pasta).");
        return Ok(None);
    }
    let texto = std::fs::read_to_string(&pastas.estado).map_err(Erro::from)?;
    let estado: Estado = serde_json::from_str(&texto)
        .map_err(|e| Erro::novo(format!("JSON do último scan: {e}")))?;
    Ok(Some(estado))
}

/// O `input(...)`: lê uma linha; fim da entrada conta como NÃO (sem erro), como no Python.
fn confirma(pergunta: &str) -> bool {
    print!("{pergunta}");
    let _ = std::io::stdout().flush();
    let mut linha = String::new();
    match std::io::stdin().lock().read_line(&mut linha) {
        Ok(0) | Err(_) => {
            println!("(sem resposta: cancelado)");
            false
        }
        Ok(_) => {
            let limpo = linha
                .trim()
                .trim_start_matches(['\u{feff}', '\u{200b}'])
                .trim();
            limpo.to_uppercase() == "SIM"
        }
    }
}

/// Uma mensagem do `sys.exit(...)` do Python: sem o prefixo `Erro:` e com código 1.
fn morrer(mensagem: &str) -> ExitCode {
    eprintln!("{mensagem}");
    ExitCode::FAILURE
}
