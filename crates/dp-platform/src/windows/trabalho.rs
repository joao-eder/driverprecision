//! Uma alteração no sistema por vez (instalação, reparo ou ajuste) e o contador da interface.
//!
//! É o `trabalho_exclusivo` do original: um `RLock` global que deixa a mesma thread entrar de novo
//! (os lotes já rodam dentro da trava) e recusa outra thread enquanto a primeira trabalha. A trava
//! do original é do processo inteiro; aqui ela pertence a quem a cria — o app usa uma só, e cada
//! teste usa a sua, para os testes não brigarem entre si.

use std::collections::HashSet;
use std::sync::Mutex;
use std::thread::ThreadId;

use dp_core::Erro;

/// A mensagem do `OperacaoEmAndamento` do original.
pub const MENSAGEM_EM_ANDAMENTO: &str =
    "outra instalação, reparo ou ajuste já está em andamento; espere terminar";

/// A trava reentrante de uma thread, exclusiva entre threads.
#[derive(Debug, Default)]
pub struct Trabalho {
    estado: Mutex<Estado>,
}

#[derive(Debug, Default)]
struct Estado {
    dono: Option<ThreadId>,
    profundidade: usize,
}

impl Trabalho {
    pub fn novo() -> Self {
        Self::default()
    }

    /// Entra na operação. Outra thread com a trava dá erro; a mesma thread entra de novo.
    pub fn entrar(&self) -> Result<Guarda<'_>, Erro> {
        let mut estado = self.estado.lock().expect("trava do trabalho");
        match estado.dono {
            Some(dono) if dono != std::thread::current().id() => {
                return Err(Erro::novo(MENSAGEM_EM_ANDAMENTO))
            }
            Some(_) => estado.profundidade += 1,
            None => {
                estado.dono = Some(std::thread::current().id());
                estado.profundidade = 1;
            }
        }
        Ok(Guarda { trabalho: self })
    }

    /// `trabalho_em_curso`: alguma thread está alterando o sistema.
    pub fn em_curso(&self) -> bool {
        self.estado
            .lock()
            .expect("trava do trabalho")
            .dono
            .is_some()
    }
}

/// A guarda da [`Trabalho`]: sai da operação quando é solta.
#[derive(Debug)]
pub struct Guarda<'a> {
    trabalho: &'a Trabalho,
}

impl Drop for Guarda<'_> {
    fn drop(&mut self) {
        let mut estado = self.trabalho.estado.lock().expect("trava do trabalho");
        estado.profundidade -= 1;
        if estado.profundidade == 0 {
            estado.dono = None;
        }
    }
}

// --------------------------------------------------------------------------- trabalhos da interface

static TRABALHOS_GUI: Mutex<Option<HashSet<ThreadId>>> = Mutex::new(None);

/// `trabalho_gui`: marca a thread de trabalho da interface como ativa. O fechamento da janela
/// consulta [`trabalhos_ativos`] antes de sair.
pub fn trabalho_gui() -> TrabalhoGui {
    let mut conjunto = TRABALHOS_GUI.lock().expect("trabalhos da interface");
    conjunto
        .get_or_insert_with(HashSet::new)
        .insert(std::thread::current().id());
    TrabalhoGui
}

/// A guarda do [`trabalho_gui`].
#[derive(Debug)]
pub struct TrabalhoGui;

impl Drop for TrabalhoGui {
    fn drop(&mut self) {
        if let Ok(mut conjunto) = TRABALHOS_GUI.lock() {
            if let Some(conjunto) = conjunto.as_mut() {
                conjunto.remove(&std::thread::current().id());
            }
        }
    }
}

/// `trabalhos_ativos`: quantas threads da interface estão trabalhando.
pub fn trabalhos_ativos() -> usize {
    TRABALHOS_GUI
        .lock()
        .expect("trabalhos da interface")
        .as_ref()
        .map_or(0, HashSet::len)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_segunda_operacao_e_recusada_enquanto_a_primeira_roda() {
        let trabalho = Trabalho::novo();
        let (parado_tx, parado_rx) = mpsc::channel();
        let (liberar_tx, liberar_rx) = mpsc::channel::<()>();
        let trabalho_ref = &trabalho;
        std::thread::scope(|escopo| {
            escopo.spawn(move || {
                let _guarda = trabalho_ref.entrar().unwrap();
                parado_tx.send(()).unwrap();
                liberar_rx.recv().unwrap();
            });
            parado_rx.recv().unwrap();
            assert!(trabalho.em_curso());
            let erro = trabalho.entrar().unwrap_err();
            assert_eq!(erro.mensagem(), MENSAGEM_EM_ANDAMENTO);
            liberar_tx.send(()).unwrap();
        });
        assert!(!trabalho.em_curso());
        assert!(trabalho.entrar().is_ok());
    }

    #[test]
    fn a_trava_e_reentrante_na_mesma_thread_e_exclusiva_entre_threads() {
        let trabalho = Trabalho::novo();
        let guarda = trabalho.entrar().unwrap();
        let segunda = trabalho.entrar().unwrap();
        let visto = std::thread::scope(|escopo| {
            escopo
                .spawn(|| (trabalho.em_curso(), trabalho.entrar().is_err()))
                .join()
                .unwrap()
        });
        assert_eq!(visto, (true, true));
        drop(segunda);
        assert!(trabalho.em_curso());
        drop(guarda);
        assert!(!trabalho.em_curso());
    }

    #[test]
    fn o_trabalho_da_interface_conta_threads_ativas() {
        assert_eq!(trabalhos_ativos(), 0);
        {
            let _guarda = trabalho_gui();
            assert_eq!(trabalhos_ativos(), 1);
        }
        assert_eq!(trabalhos_ativos(), 0);
    }
}
