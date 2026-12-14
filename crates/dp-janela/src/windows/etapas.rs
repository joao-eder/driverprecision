//! A execução dos pedidos do Windows: cada etapa roda uma operação de verdade e conta o que
//! aconteceu. Nada aqui pergunta antes de mexer — a confirmação já veio da janela; só o ponto de
//! restauração recusado e o reinício no fim pedem uma resposta.

use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use dp_core::windows::otimizacao::por_id;
use dp_core::windows::saude::reparo;
use dp_platform::windows::instalacao::{instalar_lista, ponto_restauracao};
use dp_platform::windows::jogos::{instalar as instalar_jogos, Resumo as ResumoJogos};
use dp_platform::windows::otimizacao::Motor;
use dp_platform::windows::otimizacao::Sistema;
use dp_platform::windows::saude;

use crate::log::{Etapa, Fim, LinhaLog, Perguntar};

use super::dados::Acao;
use super::{Recursos, SistemaLog};

/// Uma etapa do Windows com os recursos do app (pastas, sistema e acesso à rede).
pub(crate) struct EtapaWindows {
    pub(crate) recursos: Arc<Recursos>,
    pub(crate) acao: Acao,
}

impl Etapa for EtapaWindows {
    fn descricao(&self) -> String {
        match &self.acao {
            Acao::InstalarDrivers(cs) => format!(
                "instalar: {}",
                cs.iter()
                    .map(|c| c.cid.as_str())
                    .collect::<Vec<_>>()
                    .join("+")
            ),
            Acao::InstalarJogos(ids) => format!("jogos: {}", ids.join("+")),
            Acao::Aplicar(ids) => format!("aplicar: {}", ids.join("+")),
            Acao::Desfazer(ids) => format!("desfazer: {}", ids.join("+")),
            Acao::Reparo(id) => format!("reparo: {id}"),
        }
    }

    fn executar(&self, log: &Sender<LinhaLog>, perguntar: &dyn Perguntar) -> Fim {
        let sistema = SistemaLog::novo(&self.recursos.sistema, log.clone());
        match &self.acao {
            Acao::InstalarDrivers(cs) => instalar_drivers(self, &sistema, cs, log, perguntar),
            Acao::InstalarJogos(ids) => instalar_componentes(self, &sistema, ids, log, perguntar),
            Acao::Aplicar(ids) => aplicar(self, &sistema, ids, log, perguntar),
            Acao::Desfazer(ids) => desfazer(self, &sistema, ids, log, perguntar),
            Acao::Reparo(id) => reparar(self, &sistema, id, log, perguntar),
        }
    }
}

fn texto(log: &Sender<LinhaLog>, mensagem: impl Into<String>) {
    let _ = log.send(LinhaLog::texto(mensagem));
}

fn erro(log: &Sender<LinhaLog>, mensagem: impl Into<String>) {
    let _ = log.send(LinhaLog::erro(mensagem));
}

/// Cria o ponto de restauração e diz se dá para continuar (sem ele, a pessoa decide).
fn pedir_restauracao(
    sistema: &dyn Sistema,
    log: &Sender<LinhaLog>,
    perguntar: &dyn Perguntar,
    seguindo: &str,
) -> bool {
    texto(log, "Criando ponto de restauração...");
    let (ok, msg) = ponto_restauracao(sistema);
    texto(
        log,
        if ok {
            "  criado".to_string()
        } else {
            format!("  não foi possível: {msg}")
        },
    );
    if ok {
        return true;
    }
    perguntar.sim_nao("Ponto de restauração", seguindo)
}

/// Oferece reiniciar em 10 segundos (com aviso para salvar os arquivos).
fn oferecer_reinicio(
    sistema: &dyn Sistema,
    log: &Sender<LinhaLog>,
    perguntar: &dyn Perguntar,
    motivo: &str,
) {
    let texto_da_pergunta = format!("{motivo}\n\nSalve seus arquivos. Reiniciar agora?");
    if !perguntar.sim_nao("Reiniciar", &texto_da_pergunta) {
        return;
    }
    let shutdown = sistema.sys32().join("shutdown.exe");
    let args = [
        "/r",
        "/t",
        "10",
        "/c",
        "DriverPrecision: concluindo instalação de drivers",
    ];
    match sistema.rodar_com(&shutdown, &args, Duration::from_secs(30)) {
        Ok(e) if e.codigo == 0 => texto(log, "  o PC vai reiniciar em 10 segundos"),
        Ok(e) => erro(
            log,
            format!("  não consegui reiniciar (código {})", e.codigo),
        ),
        Err(e) => erro(log, format!("  não consegui reiniciar ({e})")),
    }
}

fn instalar_drivers(
    etapa: &EtapaWindows,
    sistema: &SistemaLog<'_>,
    cs: &[dp_core::windows::drivers::Candidato],
    log: &Sender<LinhaLog>,
    perguntar: &dyn Perguntar,
) -> Fim {
    let recursos = &etapa.recursos;
    let seguir = pedir_restauracao(
        sistema,
        log,
        perguntar,
        "Não foi possível criar um ponto de restauração do Windows (a Proteção do Sistema pode \
         estar desligada).\n\nSem ele, desfazer uma instalação fica mais difícil.\n\nContinuar \
         mesmo assim?",
    );
    if !seguir {
        return Fim::ok(0, 0);
    }
    let r = instalar_lista(sistema, &recursos.acesso, cs, &recursos.pastas.saida);
    let bons = r.ok.len();
    let ruins = r.falha.len();
    if ruins == 0 {
        if r.reboot {
            oferecer_reinicio(
                sistema,
                log,
                perguntar,
                "Para concluir, o computador precisa reiniciar.",
            );
        }
        return Fim::ok(bons, 0);
    }
    let mut msg = format!("{bons} instalado(s), {ruins} não puderam ser instalados.");
    for (c, m) in &r.falha {
        msg.push_str(&format!("\n• {} ({m})", c.titulo));
    }
    if r.reboot {
        oferecer_reinicio(
            sistema,
            log,
            perguntar,
            "Para concluir, o computador precisa reiniciar.",
        );
    }
    Fim::erro(msg)
}

fn instalar_componentes(
    etapa: &EtapaWindows,
    sistema: &SistemaLog<'_>,
    ids: &[&'static str],
    log: &Sender<LinhaLog>,
    perguntar: &dyn Perguntar,
) -> Fim {
    // componentes são de baixo risco: o ponto de restauração é tentado, mas não impede
    texto(log, "Criando ponto de restauração...");
    let (ok, msg) = ponto_restauracao(sistema);
    texto(
        log,
        if ok {
            "  criado".to_string()
        } else {
            format!(
                "  não foi possível ({}); seguindo, componentes são de baixo risco",
                msg.chars().take(120).collect::<String>()
            )
        },
    );
    let dl = etapa.recursos.pastas.base.join("componentes");
    let r: ResumoJogos = instalar_jogos(sistema, &etapa.recursos.acesso, ids, &dl);
    let bons = r.ok.len();
    let ruins = r.falha.len();
    if r.reboot {
        oferecer_reinicio(
            sistema,
            log,
            perguntar,
            "Algum componente pede reinício para concluir.",
        );
    }
    if ruins == 0 {
        Fim::ok(bons, 0)
    } else {
        let mut msg = format!("{bons} instalado(s), {ruins} com falha.");
        for (nome, detalhe) in &r.falha {
            msg.push_str(&format!("\n• {nome} ({detalhe})"));
        }
        Fim::erro(msg)
    }
}

fn aplicar(
    etapa: &EtapaWindows,
    sistema: &SistemaLog<'_>,
    ids: &[String],
    log: &Sender<LinhaLog>,
    perguntar: &dyn Perguntar,
) -> Fim {
    let seguir = pedir_restauracao(
        sistema,
        log,
        perguntar,
        "Não foi possível criar um ponto de restauração (a Proteção do Sistema pode estar \
         desligada).\n\nOs valores originais continuam salvos e o botão Desfazer funciona.\n\n\
         Continuar?",
    );
    if !seguir {
        return Fim::ok(0, 0);
    }
    let motor = Motor::novo(sistema, etapa.recursos.pastas.base.clone());
    let mut feitos = 0usize;
    let mut falhas: Vec<(String, String)> = Vec::new();
    let mut reiniciar = false;
    for id in ids {
        let nome = por_id(id).map(|a| a.nome).unwrap_or(id.as_str());
        texto(log, format!("Aplicando: {nome}"));
        match motor.aplicar(id) {
            Ok(msg) => {
                texto(log, format!("  {msg}"));
                feitos += 1;
                reiniciar = reiniciar || por_id(id).is_some_and(|a| a.reboot);
            }
            Err(e) => {
                erro(log, format!("  FALHOU: {e}"));
                falhas.push((nome.to_string(), e.to_string()));
            }
        }
    }
    if reiniciar {
        oferecer_reinicio(
            sistema,
            log,
            perguntar,
            "Alguns ajustes só valem depois de reiniciar.",
        );
    }
    if falhas.is_empty() {
        Fim::ok(feitos, 0)
    } else {
        let mut msg = format!(
            "{feitos} ajuste(s) concluído(s), {} com problema.",
            falhas.len()
        );
        for (nome, e) in &falhas {
            msg.push_str(&format!("\n• {nome}: {e}"));
        }
        Fim::erro(msg)
    }
}

fn desfazer(
    etapa: &EtapaWindows,
    sistema: &SistemaLog<'_>,
    ids: &[String],
    log: &Sender<LinhaLog>,
    perguntar: &dyn Perguntar,
) -> Fim {
    let motor = Motor::novo(sistema, etapa.recursos.pastas.base.clone());
    let mut feitos = 0usize;
    let mut falhas: Vec<(String, String)> = Vec::new();
    let mut reiniciar = false;
    for id in ids {
        let nome = por_id(id).map(|a| a.nome).unwrap_or(id.as_str());
        texto(log, format!("Desfazendo: {nome}"));
        match motor.desfazer(id) {
            Ok(msg) => {
                texto(log, format!("  {msg}"));
                feitos += 1;
                reiniciar = reiniciar || por_id(id).is_some_and(|a| a.reboot);
            }
            Err(e) => {
                erro(log, format!("  FALHOU: {e}"));
                falhas.push((nome.to_string(), e.to_string()));
            }
        }
    }
    if reiniciar {
        oferecer_reinicio(
            sistema,
            log,
            perguntar,
            "Alguns ajustes só voltam ao normal depois de reiniciar.",
        );
    }
    if falhas.is_empty() {
        Fim::ok(feitos, 0)
    } else {
        let mut msg = format!(
            "{feitos} ajuste(s) desfeito(s), {} com problema.",
            falhas.len()
        );
        for (nome, e) in &falhas {
            msg.push_str(&format!("\n• {nome}: {e}"));
        }
        Fim::erro(msg)
    }
}

fn reparar(
    etapa: &EtapaWindows,
    sistema: &SistemaLog<'_>,
    id: &str,
    log: &Sender<LinhaLog>,
    perguntar: &dyn Perguntar,
) -> Fim {
    let nome = reparo(id).map(|r| r.nome).unwrap_or(id);
    texto(log, format!("Reparo: {nome}"));
    match saude::executar(id, sistema, &etapa.recursos.trabalho) {
        Ok((ok, reiniciar, msg)) => {
            texto(log, format!("  {msg}"));
            if ok && reiniciar {
                oferecer_reinicio(
                    sistema,
                    log,
                    perguntar,
                    &format!("{nome} pede reinício para concluir."),
                );
            }
            if ok {
                Fim::ok(1, 0)
            } else {
                Fim::erro(format!("{nome}: {msg}"))
            }
        }
        Err(e) => {
            erro(log, format!("  FALHOU: {e}"));
            Fim::erro(format!("{nome}: {e}"))
        }
    }
}
