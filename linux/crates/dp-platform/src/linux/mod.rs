//! Saúde, Drivers, Jogos e Otimização no Linux.
//!
//! Cada verificação lê `/proc`, `/sys` ou uma ferramenta do sistema (sempre por [`Fonte`], nunca
//! por shell). Tudo é somente leitura: o que muda o sistema é o binário privilegiado
//! (`driverprecision-priv`), que a GUI chama por `pkexec` e que pede a senha do usuário.

mod checks;
mod paginas;

pub use paginas::{
    DadosDrivers, DispositivoDriver, DriversLinux, EstadoComponente, EstadoJogos,
    FirmwareAtualizacao, JogosLinux, OtimizacaoLinux, VERIFICACOES_OTIMIZACAO,
};

use crate::Fonte;
use dp_core::{Acao, Relatorio, Resultado};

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
    }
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
        ];
        for (acao, esperado) in casos {
            assert_eq!(
                comando_privilegiado(acao),
                esperado.iter().map(|s| s.to_string()).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn ids_das_verificacoes_sao_unicos() {
        for (nome, lista) in [
            ("Saúde", VERIFICACOES),
            ("Otimização", VERIFICACOES_OTIMIZACAO),
        ] {
            let mut ids: Vec<&str> = lista.iter().map(|v| v.id).collect();
            ids.sort();
            let total = ids.len();
            ids.dedup();
            assert_eq!(ids.len(), total, "id repetido em {nome}");
        }
    }
}
