//! O que a janela mostra em "Detalhes" e o resultado de cada etapa.

use std::sync::mpsc::Sender;

/// Uma linha da janela "Detalhes".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinhaLog {
    /// Se veio do stderr (erros e avisos dos programas).
    pub erro: bool,
    pub texto: String,
}

impl LinhaLog {
    pub fn texto(texto: impl Into<String>) -> Self {
        LinhaLog {
            erro: false,
            texto: texto.into(),
        }
    }

    pub fn erro(texto: impl Into<String>) -> Self {
        LinhaLog {
            erro: true,
            texto: texto.into(),
        }
    }
}

/// O resultado de uma etapa (uma chamada ao helper ou um lote da sessão).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fim {
    pub ok: bool,
    /// Quantos itens a etapa mudou.
    pub feitos: usize,
    /// Quantos não precisaram (já estavam como o app deixaria, ou não tinham sido aplicados).
    pub ignorados: usize,
    /// O que aconteceu de errado (vazio quando deu certo).
    pub msg: String,
}

impl Fim {
    pub fn ok(feitos: usize, ignorados: usize) -> Self {
        Fim {
            ok: true,
            feitos,
            ignorados,
            msg: String::new(),
        }
    }

    pub fn erro(msg: impl Into<String>) -> Self {
        Fim {
            ok: false,
            feitos: 0,
            ignorados: 0,
            msg: msg.into(),
        }
    }
}

/// A pergunta que a etapa faz na janela, vinda da thread de trabalho.
#[derive(Debug)]
pub struct Pergunta {
    pub titulo: String,
    pub texto: String,
    pub responder: Sender<bool>,
}

/// Quem a etapa usa para perguntar algo Sim/Não na thread da janela (e esperar a resposta).
pub trait Perguntar: Send + Sync {
    fn sim_nao(&self, titulo: &str, texto: &str) -> bool;
}

/// O perguntador do programa real: manda a pergunta para a janela e espera a resposta.
#[derive(Clone)]
pub struct Perguntador {
    tx: Sender<Pergunta>,
}

impl Perguntador {
    pub fn novo(tx: Sender<Pergunta>) -> Self {
        Perguntador { tx }
    }
}

impl Perguntar for Perguntador {
    fn sim_nao(&self, titulo: &str, texto: &str) -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        if self
            .tx
            .send(Pergunta {
                titulo: titulo.to_string(),
                texto: texto.to_string(),
                responder: tx,
            })
            .is_err()
        {
            return false;
        }
        rx.recv().unwrap_or(false)
    }
}

/// O que uma etapa precisa fazer no Windows ou no Linux.
pub trait Etapa: Send {
    /// Uma linha para o log e para os testes ("senha: lote swappiness-10+trim").
    fn descricao(&self) -> String;

    /// Roda a etapa. `log` recebe as linhas da janela "Detalhes"; `perguntar` mostra uma pergunta
    /// Sim/Não e devolve a resposta da pessoa.
    fn executar(&self, log: &Sender<LinhaLog>, perguntar: &dyn Perguntar) -> Fim;
}
