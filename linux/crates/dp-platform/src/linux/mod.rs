//! Saúde, Drivers, Jogos e Otimização no Linux.
//!
//! Cada verificação lê `/proc`, `/sys` ou uma ferramenta do sistema (sempre por [`Fonte`], nunca
//! por shell). Tudo é somente leitura: o que muda o sistema é o binário privilegiado
//! (`driverprecision-priv`), que a GUI chama por `pkexec` e que pede a senha do usuário.

mod checks;
mod otimizacao;
mod paginas;

pub use otimizacao::{
    ajuste_usuario, aplicar_usuario, caminho_registro, desfazer_usuario, ler_registro,
    salvar_registro, sessao_grafica, AjusteUsuario, Gsettings, OtimizacaoLinux, PaginaOtimizacao,
    Preferencias, RegistroUsuario, AJUSTES_USUARIO,
};
pub use paginas::{
    DadosDrivers, DispositivoDriver, DriversLinux, EstadoComponente, EstadoJogos,
    FirmwareAtualizacao, JogosLinux,
};

use crate::Fonte;
use dp_core::{Acao, Ajuste, Relatorio, Resultado};

/// Uma verificação disponível: id estável (usado pela UI e pelos testes), nome e categoria na tela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verificacao {
    pub id: &'static str,
    pub nome: &'static str,
    pub categoria: &'static str,
}

/// As verificações da Saúde, na ordem da tela.
pub const VERIFICACOES: &[Verificacao] = &[
    Verificacao {
        id: "kernel",
        nome: "Kernel e reinício pendente",
        categoria: "Sistema",
    },
    Verificacao {
        id: "atualizacoes",
        nome: "Atualizações de segurança",
        categoria: "Sistema",
    },
    Verificacao {
        id: "servicos",
        nome: "Serviços com falha",
        categoria: "Sistema",
    },
    Verificacao {
        id: "erros_boot",
        nome: "Erros neste boot",
        categoria: "Sistema",
    },
    Verificacao {
        id: "relogio",
        nome: "Relógio sincronizado",
        categoria: "Sistema",
    },
    Verificacao {
        id: "dns",
        nome: "Rede e DNS",
        categoria: "Rede",
    },
    Verificacao {
        id: "espaco_disco",
        nome: "Espaço em disco",
        categoria: "Hardware",
    },
    Verificacao {
        id: "trim",
        nome: "TRIM do SSD",
        categoria: "Hardware",
    },
    Verificacao {
        id: "smart",
        nome: "Saúde do disco (SMART)",
        categoria: "Hardware",
    },
    Verificacao {
        id: "memoria",
        nome: "Memória e swap",
        categoria: "Hardware",
    },
    Verificacao {
        id: "bateria",
        nome: "Bateria",
        categoria: "Hardware",
    },
    Verificacao {
        id: "impressao",
        nome: "Impressão",
        categoria: "Hardware",
    },
    Verificacao {
        id: "firmware",
        nome: "Firmware (UEFI, SSD, dock)",
        categoria: "Drivers e firmware",
    },
    Verificacao {
        id: "drivers",
        nome: "Drivers proprietários",
        categoria: "Drivers e firmware",
    },
    Verificacao {
        id: "jogos",
        nome: "Componentes de jogos",
        categoria: "Jogos",
    },
    Verificacao {
        id: "temporarios",
        nome: "Arquivos temporários",
        categoria: "Limpeza",
    },
    Verificacao {
        id: "cache",
        nome: "Cache de pacotes",
        categoria: "Limpeza",
    },
];

/// Os argumentos que o binário privilegiado recebe para cada [`Acao`] (sem o nome do programa).
/// Lista fechada: a interface não tem como pedir ao helper outra coisa além disto.
pub fn comando_privilegiado(acao: Acao) -> Vec<String> {
    match acao {
        Acao::Swappiness(valor) => vec!["swappiness".to_string(), valor.to_string()],
        Acao::Trim => vec!["trim".to_string()],
        Acao::LimparCachePacotes => vec!["apt-limpar".to_string()],
        Acao::LimparDns => vec!["dns-limpar".to_string()],
        Acao::LimparTemporarios => vec!["tmp-limpar".to_string()],
        Acao::DestravarImpressao => vec!["impressao-destravar".to_string()],
        Acao::TrimSemanal => vec!["trim-semanal".to_string()],
        Acao::PerfilDesempenho => vec!["perfil-desempenho".to_string()],
    }
}

/// Os argumentos para o helper executar várias ações numa chamada só (o polkit pede a senha uma
/// vez por chamada). Uma ação só é chamada pelo verbete dela; duas ou mais vão pelo verbete
/// `lote`, unidas por `+`, na ordem da tela e sem repetição. Ações que a janela nunca junta
/// (pacotes, firmware) não entram: só as sem argumento de lista, mais o swappiness.
pub fn comando_privilegiado_lote(acoes: &[Acao]) -> Vec<String> {
    let mut nomes: Vec<String> = Vec::new();
    for acao in acoes {
        let args = comando_privilegiado(*acao);
        let nome = match args.as_slice() {
            [uma] => uma.clone(),
            [verbo, valor] if verbo == "swappiness" => format!("swappiness-{valor}"),
            _ => continue,
        };
        if !nomes.contains(&nome) {
            nomes.push(nome);
        }
    }
    match nomes.as_slice() {
        [] => Vec::new(),
        // sozinho não é lote: vai o verbete do próprio ajuste (o swappiness com o valor separado)
        [uma] => match uma.strip_prefix("swappiness-") {
            Some(valor) => vec!["swappiness".to_string(), valor.to_string()],
            None => vec![uma.clone()],
        },
        _ => vec!["lote".to_string(), nomes.join("+")],
    }
}

/// Os argumentos para o helper desfazer só alguns ajustes da tela Otimização (os do sistema que
/// têm reverso). Lista vazia: nada a desfazer por lá, e a chamada é `None`.
pub fn comando_desfazer(ajustes: &[Ajuste]) -> Option<Vec<String>> {
    let mut nomes: Vec<&str> = Vec::new();
    for a in ajustes {
        if !a.tem_reverso() {
            continue;
        }
        match a {
            Ajuste::Swappiness => nomes.push("swappiness"),
            Ajuste::TrimSemanal => nomes.push("trim-semanal"),
            Ajuste::PerfilDesempenho => nomes.push("perfil-desempenho"),
            _ => {}
        }
    }
    (!nomes.is_empty()).then(|| {
        let mut args: Vec<String> = vec!["desfazer".to_string()];
        args.extend(nomes.iter().map(|n| n.to_string()));
        args
    })
}

/// A Saúde do Linux rodando sobre uma [`Fonte`].
pub struct SaudeLinux<F: Fonte> {
    pub fonte: F,
}

impl<F: Fonte> SaudeLinux<F> {
    pub fn nova(fonte: F) -> Self {
        SaudeLinux { fonte }
    }

    /// Roda uma verificação pelo id. Id desconhecido é erro de programação (a lista é estática).
    pub fn rodar(&self, id: &str) -> Resultado {
        match id {
            "kernel" => checks::kernel(&self.fonte),
            "atualizacoes" => checks::atualizacoes(&self.fonte),
            "servicos" => checks::servicos(&self.fonte),
            "erros_boot" => checks::erros_boot(&self.fonte),
            "relogio" => checks::relogio(&self.fonte),
            "dns" => checks::dns(&self.fonte),
            "espaco_disco" => checks::espaco_disco(&self.fonte),
            "trim" => checks::trim(&self.fonte),
            "smart" => checks::smart(&self.fonte),
            "memoria" => checks::memoria(&self.fonte),
            "bateria" => checks::bateria(&self.fonte),
            "impressao" => checks::impressao(&self.fonte),
            "firmware" => checks::firmware(&self.fonte),
            "drivers" => checks::drivers(&self.fonte),
            "jogos" => checks::jogos(&self.fonte),
            "temporarios" => checks::temporarios(&self.fonte),
            "cache" => checks::cache(&self.fonte),
            outro => Resultado::novo(
                outro,
                outro,
                "?",
                dp_core::Nivel::Inaplicavel,
                "verificação desconhecida",
                "",
            ),
        }
    }

    /// Roda tudo, na ordem da tela.
    pub fn relatorio(&self) -> Relatorio {
        Relatorio::novo(VERIFICACOES.iter().map(|v| self.rodar(v.id)).collect())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cada_acao_vira_um_verbete_que_o_helper_aceita() {
        // os verbetes são os da lista fechada de `atender` em dp-priv (linux/crates/dp-priv)
        let casos = [
            (Acao::Swappiness(10), vec!["swappiness", "10"]),
            (Acao::Swappiness(0), vec!["swappiness", "0"]),
            (Acao::Trim, vec!["trim"]),
            (Acao::LimparCachePacotes, vec!["apt-limpar"]),
            (Acao::LimparDns, vec!["dns-limpar"]),
            (Acao::LimparTemporarios, vec!["tmp-limpar"]),
            (Acao::DestravarImpressao, vec!["impressao-destravar"]),
            (Acao::TrimSemanal, vec!["trim-semanal"]),
            (Acao::PerfilDesempenho, vec!["perfil-desempenho"]),
        ];
        for (acao, esperado) in casos {
            assert_eq!(
                comando_privilegiado(acao),
                esperado.iter().map(|s| s.to_string()).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn lote_junta_so_as_acoes_sem_lista_numa_chamada_so() {
        let l = |acoes: &[Acao]| comando_privilegiado_lote(acoes);
        assert!(l(&[]).is_empty());
        assert_eq!(
            l(&[Acao::TrimSemanal]),
            vec!["trim-semanal".to_string()],
            "uma ação só vai pelo verbete dela"
        );
        assert_eq!(
            l(&[Acao::Swappiness(10)]),
            vec!["swappiness".to_string(), "10".to_string()],
            "o swappiness sozinho vai com o valor separado, como o helper espera"
        );
        assert_eq!(
            l(&[
                Acao::PerfilDesempenho,
                Acao::Swappiness(10),
                Acao::TrimSemanal,
                Acao::Swappiness(10),
            ]),
            vec![
                "lote".to_string(),
                "perfil-desempenho+swappiness-10+trim-semanal".to_string()
            ]
        );
        // pacotes e firmware nunca entram num lote
        assert_eq!(
            l(&[Acao::Swappiness(10), Acao::Trim, Acao::LimparCachePacotes]),
            vec![
                "lote".to_string(),
                "swappiness-10+trim+apt-limpar".to_string()
            ]
        );
    }

    #[test]
    fn ids_das_verificacoes_sao_unicos() {
        let mut ids: Vec<&str> = VERIFICACOES.iter().map(|v| v.id).collect();
        ids.sort();
        let total = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), total, "id repetido em Saúde");
        assert_eq!(total, 17);
    }

    #[test]
    fn desfazer_da_otimizacao_so_pedeba_ao_helper_o_que_tem_reverso() {
        use dp_core::AJUSTES;
        // tudo: os três do sistema que têm reverso; TRIM agora e cache do apt não têm
        assert_eq!(
            comando_desfazer(AJUSTES),
            Some(
                [
                    "desfazer",
                    "swappiness",
                    "trim-semanal",
                    "perfil-desempenho"
                ]
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
            )
        );
        // só ajustes da sessão ou pontuais: nada a pedir ao helper
        assert_eq!(
            comando_desfazer(&[Ajuste::TelaSemApagar, Ajuste::TrimAgora]),
            None
        );
        assert_eq!(comando_desfazer(&[]), None);
        assert_eq!(
            comando_desfazer(&[Ajuste::PerfilDesempenho, Ajuste::LimparCachePacotes]),
            Some(vec![
                "desfazer".to_string(),
                "perfil-desempenho".to_string()
            ])
        );
    }
}

/// Apoio dos testes dos módulos do Linux.
#[cfg(test)]
pub(super) mod apoio {
    use std::collections::HashMap;
    use std::io;
    use std::path::PathBuf;

    use crate::{Espaco, Fonte, Saida};

    /// Fonte falsa: arquivos, pastas e tamanhos na memória; cada programa devolve a saída
    /// programada (por programa, ou por programa e argumentos) com o código escolhido.
    #[derive(Clone, Default)]
    pub(super) struct FonteFalsa {
        pub arquivos: HashMap<String, String>,
        /// Resposta por programa ("lsblk") ou por programa e argumentos ("systemctl show").
        pub comandos: HashMap<String, String>,
        /// Código de saída de um comando (por programa e argumentos); sem entrada, 0.
        pub codigos: HashMap<String, i32>,
        pub pastas: HashMap<String, Vec<String>>,
        pub tamanhos: HashMap<String, u64>,
        pub home: Option<PathBuf>,
    }

    impl FonteFalsa {
        pub fn nova() -> Self {
            FonteFalsa {
                home: Some(PathBuf::from("/home/teste")),
                ..Default::default()
            }
        }

        pub fn cmd(mut self, programa: &str, saida: &str) -> Self {
            self.comandos
                .insert(programa.to_string(), saida.to_string());
            self
        }

        /// `programa args...` (argumentos separados por espaço) devolve `saida` com `codigo`.
        pub fn cmd_args(mut self, chamada: &str, saida: &str, codigo: i32) -> Self {
            self.comandos.insert(chamada.to_string(), saida.to_string());
            self.codigos.insert(chamada.to_string(), codigo);
            self
        }

        pub fn arq(mut self, caminho: &str, conteudo: &str) -> Self {
            self.arquivos
                .insert(caminho.to_string(), conteudo.to_string());
            self
        }

        pub fn pasta(mut self, diretorio: &[&str]) -> Self {
            for d in diretorio {
                self.pastas.insert(
                    d.to_string(),
                    (1..=3).map(|i| format!("app{i}.desktop")).collect(),
                );
            }
            self
        }
    }

    impl Fonte for FonteFalsa {
        fn ler(&self, caminho: &str) -> io::Result<String> {
            self.arquivos
                .get(caminho)
                .cloned()
                .ok_or(io::Error::new(io::ErrorKind::NotFound, "não tem"))
        }
        fn existe(&self, _caminho: &str) -> bool {
            false
        }
        fn listar(&self, diretorio: &str) -> io::Result<Vec<String>> {
            self.pastas
                .get(diretorio)
                .cloned()
                .ok_or(io::Error::new(io::ErrorKind::NotFound, "não tem"))
        }
        fn comando(&self, programa: &str, args: &[&str]) -> io::Result<Saida> {
            let chave = format!("{programa} {}", args.join(" "));
            self.comandos
                .get(&chave)
                .or_else(|| self.comandos.get(programa))
                .map(|s| Saida {
                    codigo: self.codigos.get(&chave).copied().unwrap_or(0),
                    ..Saida::ok(s)
                })
                .ok_or(io::Error::new(io::ErrorKind::NotFound, "não tem"))
        }
        fn espaco(&self, _caminho: &str) -> io::Result<Espaco> {
            Ok(Espaco { total: 1, livre: 1 })
        }
        fn tamanho(&self, diretorio: &str) -> u64 {
            self.tamanhos.get(diretorio).copied().unwrap_or(0)
        }
        fn home(&self) -> Option<PathBuf> {
            self.home.clone()
        }
    }
}
