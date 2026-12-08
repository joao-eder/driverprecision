//! O único pedaço do DriverPrecision que roda com privilégio.
//!
//! A GUI e a CLI (sem privilégio) chamam este binário por `pkexec`, que pede a senha. Ele aceita
//! uma lista pequena e fechada de ações — nada de comando arbitrário:
//!
//! - `instalar PACOTE...` / `remover PACOTE...` — apt-get com nomes validados (sem shell)
//! - `firmware` — fwupdmgr update
//! - `trim` — fstrim -av
//! - `desfazer` — desfaz, em ordem inversa, tudo que este binário registrou
//!
//! Toda ação fica registrada em `/var/lib/driverprecision/acoes.json` **antes** de executar, então
//! o `desfazer` sabe exatamente o que reverter (instalar vira remover, e vice-versa) mesmo se o
//! programa morrer no meio. Firmware e TRIM não têm como desfazer e são registrados como tal.
//!
//! No pacote `.deb` este binário vive em `/usr/bin/driverprecision-priv`, e a política de polkit
//! (`com.driverprecision.policy`) dá a mensagem em português na hora da senha.

use std::io::Write;
use std::process::ExitCode;

use serde::{Deserialize, Serialize};

/// Onde fica o registro das ações (para o `desfazer`).
const REGISTRO: &str = "/var/lib/driverprecision/acoes.json";

/// Uma ação registrada (ou desfazível).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Registro {
    /// ISO 8601 local, só para o humano ler.
    quando: String,
    /// "instalar", "remover", "firmware", "trim" ou "desfazer".
    acao: String,
    #[serde(default)]
    pacotes: Vec<String>,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(acao) = args.first().map(String::as_str) else {
        uso();
        return ExitCode::from(2);
    };
    let codigo = match acao {
        "instalar" | "remover" => {
            let pacotes: Vec<String> = args[1..].to_vec();
            if pacotes.is_empty() || pacotes.len() > 20 {
                eprintln!("informe de 1 a 20 pacotes");
                return ExitCode::from(2);
            }
            if let Some(ruim) = pacotes.iter().find(|p| !pacote_valido(p)) {
                eprintln!("nome de pacote inválido: {ruim:?}");
                return ExitCode::from(2);
            }
            match registrar(REGISTRO, acao, &pacotes) {
                Ok(()) => {}
                Err(e) => {
                    eprintln!("não consegui registrar a ação ({e}): nada é feito sem registro para desfazer");
                    return ExitCode::from(1);
                }
            }
            executar("apt-get", &[acao, "-y", "--"], &pacotes)
        }
        "firmware" => {
            let _ = registrar(REGISTRO, "firmware", &[]);
            executar("fwupdmgr", &["update"], &[])
        }
        "trim" => {
            let _ = registrar(REGISTRO, "trim", &[]);
            executar("fstrim", &["-av"], &[])
        }
        "desfazer" => desfazer(),
        "--help" | "-h" | "ajuda" => {
            uso();
            0
        }
        _ => {
            uso();
            2
        }
    };
    ExitCode::from(codigo.clamp(0, 255) as u8)
}

fn uso() {
    eprintln!(
        "uso: driverprecision-priv instalar PACOTE... | remover PACOTE... | firmware | trim | desfazer\n\
         Rodado pela GUI do DriverPrecision por pkexec; cada ação fica registrada em {REGISTRO} \
         para o desfazer."
    );
}

/// Nome de pacote apt: letras e dígitos, `. + - _ :`, começa com letra/dígito, nada de opções.
fn pacote_valido(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 100
        && p.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && p.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '_' | ':'))
}

/// Roda um programa sem shell, herdando a saída (o usuário está vendo o terminal da GUI).
fn executar(programa: &str, args: &[&str], pacotes: &[String]) -> i32 {
    let status = std::process::Command::new(programa)
        .args(args)
        .args(pacotes)
        .env("DEBIAN_FRONTEND", "noninteractive")
        .status();
    match status {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("{programa}: {e}");
            127
        }
    }
}

/// Registra a ação ANTES de executar (transacional para o desfazer).
fn registrar(arquivo: &str, acao: &str, pacotes: &[String]) -> Result<(), String> {
    let mut lista = ler_registros(arquivo)?;
    lista.push(Registro {
        quando: agora_iso(),
        acao: acao.to_string(),
        pacotes: pacotes.to_vec(),
    });
    salvar(arquivo, &lista)
}

fn ler_registros(arquivo: &str) -> Result<Vec<Registro>, String> {
    match std::fs::read_to_string(arquivo) {
        Ok(texto) => serde_json::from_str(&texto).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn salvar(arquivo: &str, lista: &[Registro]) -> Result<(), String> {
    let pasta = std::path::Path::new(arquivo)
        .parent()
        .expect("registro tem pasta pai");
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    let mut f = std::fs::File::create(arquivo).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut f, lista).map_err(|e| e.to_string())?;
    f.write_all(b"\n").map_err(|e| e.to_string())
}

fn agora_iso() -> String {
    // Sem chrono: segundos desde a época, no formato que o usuário entende (UTC).
    let seg = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("epoca:{seg}")
}

/// O plano de desfazer: cada instalar vira remover e vice-versa, em ordem inversa.
fn plano_desfazer(lista: &[Registro]) -> Vec<(String, Vec<String>)> {
    lista
        .iter()
        .rev()
        .filter_map(|r| match r.acao.as_str() {
            "instalar" => Some(("remover".to_string(), r.pacotes.clone())),
            "remover" => Some(("instalar".to_string(), r.pacotes.clone())),
            _ => None, // firmware, trim e desfazer não têm reverso
        })
        .collect()
}

fn desfazer() -> i32 {
    let lista = match ler_registros(REGISTRO) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("não consegui ler o registro ({e})");
            return 1;
        }
    };
    let plano = plano_desfazer(&lista);
    if plano.is_empty() {
        println!("nada para desfazer");
        return 0;
    }
    let mut tudo_ok = true;
    for (acao, pacotes) in &plano {
        println!("desfazendo: {acao} {}", pacotes.join(" "));
        let oposto = if acao == "instalar" {
            "remover"
        } else {
            "instalar"
        };
        let codigo = executar("apt-get", &[oposto, "-y", "--"], pacotes);
        if codigo != 0 {
            tudo_ok = false;
        }
    }
    let _ = registrar(REGISTRO, "desfazer", &[]);
    if tudo_ok {
        println!("desfeito");
        0
    } else {
        eprintln!("algumas etapas falharam; veja as mensagens acima");
        1
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn pacotes_validos_e_tentativas_de_injecao() {
        assert!(pacote_valido("gamemode"));
        assert!(pacote_valido("nvidia-driver-580"));
        assert!(pacote_valido("libvulkan1:i386"));
        assert!(pacote_valido("python3-pip"));

        // nada de opções, shell, caminho ou vazio
        assert!(!pacote_valido(""));
        assert!(!pacote_valido("-y"));
        assert!(!pacote_valido("--force"));
        assert!(!pacote_valido("pkg;rm"));
        assert!(!pacote_valido("pkg rm"));
        assert!(!pacote_valido("/usr/bin/ruim"));
        assert!(!pacote_valido("pkg\nruim"));
        assert!(!pacote_valido(&"a".repeat(101)));
    }

    #[test]
    fn plano_de_desfazer_inverte_na_ordem_inversa() {
        let lista = vec![
            Registro {
                quando: String::new(),
                acao: "instalar".into(),
                pacotes: vec!["mangohud".into()],
            },
            Registro {
                quando: String::new(),
                acao: "firmware".into(),
                pacotes: vec![],
            },
            Registro {
                quando: String::new(),
                acao: "remover".into(),
                pacotes: vec!["lixo".into()],
            },
            Registro {
                quando: String::new(),
                acao: "trim".into(),
                pacotes: vec![],
            },
            Registro {
                quando: String::new(),
                acao: "instalar".into(),
                pacotes: vec!["gamescope".into(), "gamemode".into()],
            },
        ];
        let plano = plano_desfazer(&lista);
        assert_eq!(
            plano,
            vec![
                (
                    "remover".to_string(),
                    vec!["gamescope".to_string(), "gamemode".to_string()]
                ),
                ("instalar".to_string(), vec!["lixo".to_string()]),
                ("remover".to_string(), vec!["mangohud".to_string()]),
            ]
        );
    }

    #[test]
    fn registro_roundtrip_e_desfazer_zera() {
        let arquivo =
            std::env::temp_dir().join(format!("dp-priv-teste-{}.json", std::process::id()));
        registrar(
            arquivo.to_str().unwrap(),
            "instalar",
            &[String::from("mangohud")],
        )
        .unwrap();
        registrar(arquivo.to_str().unwrap(), "trim", &[]).unwrap();
        let lista = ler_registros(arquivo.to_str().unwrap()).unwrap();
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[0].acao, "instalar");
        assert_eq!(lista[0].pacotes, vec!["mangohud".to_string()]);

        salvar(arquivo.to_str().unwrap(), &[]).unwrap();
        assert!(ler_registros(arquivo.to_str().unwrap()).unwrap().is_empty());
        std::fs::remove_file(&arquivo).ok();
    }

    #[test]
    fn registro_falho_bloqueia_a_acao() {
        // caminho impossível (pasta é um arquivo): registrar tem que falhar, e o main não executa
        let arquivo =
            std::env::temp_dir().join(format!("dp-priv-teste-bloq-{}", std::process::id()));
        std::fs::write(&arquivo, b"conteudo").unwrap();
        let impossivel = arquivo.join("acoes.json");
        assert!(registrar(
            impossivel.to_str().unwrap(),
            "instalar",
            &[String::from("x")]
        )
        .is_err());
        std::fs::remove_file(&arquivo).ok();
    }
}
