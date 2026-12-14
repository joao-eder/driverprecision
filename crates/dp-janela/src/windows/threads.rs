//! As leituras da plataforma Windows: cada página chama o `dp-platform` e devolve os dados que a
//! janela desenha. Tudo aqui é somente leitura; quem mexe no sistema são as etapas, depois da
//! confirmação. A saída das operações longas (o scan) vai linha a linha para "Detalhes".

use std::sync::mpsc::Sender;

use dp_core::windows::otimizacao::Perfil;
use dp_core::windows::saude::avaliar;
use dp_platform::windows::jogos;
use dp_platform::windows::otimizacao::Motor;
use dp_platform::windows::saude;
use dp_platform::windows::{relogio, scan};

use crate::log::LinhaLog;
use crate::Pagina;

use super::dados::{Dados, EstadoDrivers};
use super::paginas;
use super::{Recursos, SistemaLog};

/// Lê uma página (somente leitura) e devolve o que a janela mostra, inclusive quando a leitura
/// falha (a mensagem vai para a própria página, sem derrubar a janela).
pub(crate) fn ler(
    pagina: Pagina,
    recursos: &Recursos,
    admin: bool,
    log: &Sender<LinhaLog>,
) -> crate::Leitura {
    let sistema = SistemaLog::novo(&recursos.sistema, log.clone());
    let dados = match pagina {
        Pagina::Drivers => drivers(&sistema, recursos),
        Pagina::Jogos => Dados::Jogos(jogos::verificar(&sistema)),
        Pagina::Otimiza => Dados::Otimiza(listar(&sistema, recursos, Perfil::Jogos)),
        Pagina::Escritorio => Dados::Otimiza(listar(&sistema, recursos, Perfil::Escritorio)),
        Pagina::Saude => saude(&sistema, recursos),
    };
    paginas::leitura(pagina, dados, admin)
}

/// O `scan` do app do Windows: inventário, fontes e relatório (sem abrir o navegador; a janela
/// oferece o botão "Ver relatório completo").
fn drivers(sistema: &SistemaLog<'_>, recursos: &Recursos) -> Dados {
    let opcoes = scan::Opcoes {
        nao_abrir: true,
        ..scan::Opcoes::default()
    };
    match scan::scan(
        sistema,
        &recursos.acesso,
        &recursos.pastas,
        &opcoes,
        relogio::agora(),
    ) {
        Ok(estado) => Dados::Drivers(Box::new(EstadoDrivers::novo(estado))),
        Err(e) => Dados::Erro(e.to_string()),
    }
}

/// Os ajustes de uma tela da Otimização (o motor lê o ambiente e o que já foi aplicado).
fn listar(
    sistema: &SistemaLog<'_>,
    recursos: &Recursos,
    perfil: Perfil,
) -> Vec<dp_core::windows::otimizacao::ItemLista> {
    let motor = Motor::novo(sistema, recursos.pastas.base.clone());
    motor.listar(Some(perfil))
}

/// O diagnóstico da Saúde e a avaliação (a mesma leitura do app do Windows).
fn saude(sistema: &SistemaLog<'_>, recursos: &Recursos) -> Dados {
    let valor = match saude::diagnostico(sistema) {
        Ok(valor) => valor,
        Err(e) => return Dados::Erro(e.to_string()),
    };
    let motor = Motor::novo(sistema, recursos.pastas.base.clone());
    let ambiente = motor.ambiente();
    Dados::Saude(avaliar(&valor, Some(&ambiente)))
}
