//! A janela do DriverPrecision para Linux: Drivers e firmware, Jogos, Otimização e Saúde do PC.
//!
//! O desenho e o estado ficam na crate (comum ao Windows); aqui está o que é do Linux:
//!
//! - **com senha**: o binário privilegiado (`driverprecision-priv`), chamado por `pkexec`. A janela
//!   nunca inventa comando: cada pedido vira um dos verbetes da lista fechada do helper. Vários
//!   ajustes marcados vão numa chamada só (verbete `lote`), para o polkit pedir a senha uma vez.
//! - **sem senha**: os ajustes que são preferências da própria sessão do usuário, com o valor
//!   original guardado antes de gravar.
//!
//! Nada roda antes de a pessoa ler o que será feito e clicar em "Continuar". A etapa com senha vem
//! primeiro: se a senha é cancelada, nada mais é tentado.

pub(crate) mod paginas;
pub(crate) mod pedidos;
pub(crate) mod threads;

use std::collections::HashSet;
use std::sync::mpsc::Sender;

use crate::log::LinhaLog;
use crate::{Confirmacao, Contagem, InfoPagina, Leitura, Pagina, Pedido, Plataforma};

const PAGINAS: [Pagina; 4] = [
    Pagina::Drivers,
    Pagina::Jogos,
    Pagina::Otimiza,
    Pagina::Saude,
];

/// A plataforma Linux: lê as quatro páginas e executa os pedidos pelo helper.
pub struct PlataformaLinux;

impl Plataforma for PlataformaLinux {
    fn paginas(&self) -> &'static [Pagina] {
        &PAGINAS
    }

    fn info(&self, pagina: Pagina) -> InfoPagina {
        paginas::info(pagina)
    }

    fn ler(&self, pagina: Pagina, _log: &Sender<LinhaLog>) -> Leitura {
        paginas::leitura(threads::ler(pagina))
    }

    fn contagem(&self, _pagina: Pagina, leitura: &Leitura, marcados: &HashSet<String>) -> Contagem {
        match leitura.dados.downcast_ref::<pedidos::Dados>() {
            Some(dados) => pedidos::contagem(dados, marcados),
            None => Contagem::default(),
        }
    }

    fn pedido(
        &self,
        _pagina: Pagina,
        pedido: Pedido,
        leitura: &Leitura,
        marcados: &HashSet<String>,
    ) -> Result<Confirmacao, String> {
        let dados = leitura
            .dados
            .downcast_ref::<pedidos::Dados>()
            .ok_or_else(|| "a página ainda não foi lida".to_string())?;
        pedidos::pedido(&pedido, dados, marcados)
    }
}
