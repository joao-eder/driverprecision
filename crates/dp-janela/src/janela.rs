//! A janela inteira: estado, desenho e o diálogo de confirmação.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Margin, Pos2, Rect, RichText,
    Sense, Stroke, Ui, Vec2,
};

use super::log::{Etapa, Fim, LinhaLog, Pergunta, Perguntador};
use super::tabela::{self, botao, botao_azul, botao_de_texto, botao_largura};
use super::{
    Confirmacao, Contagem, InfoPagina, Leitura, LinhaTela, Pagina, Pedido, Plataforma, Tom,
    APAGADO, AZUL, AZUL_ESCURO, BORDA, CARTAO, CARTAO_2, FUNDO, LARANJA, LATERAL, SUAVE, TEXTO,
    VERDE,
};

/// Quantas linhas a janela "Detalhes" guarda (as mais velhas saem primeiro).
const LOG_MAXIMO: usize = 3000;

/// Alturas fixas (em pontos): nenhuma delas muda com o estado, então a tabela não salta.
const ALTURA_TITULO: f32 = 42.0;
const ALTURA_SUB: f32 = 46.0; // duas linhas
const ALTURA_SELECAO: f32 = 32.0;
const ALTURA_STATUS: f32 = 26.0;
const ALTURA_DESCRICAO: f32 = 64.0;
const ALTURA_CABECALHO: f32 = 26.0;
const ALTURA_LINHA: f32 = 30.0;
const REPAROS_POR_LINHA: usize = 4;

/// Logo do app (a mesma do Windows), embutida no binário.
const LOGO_PNG: &[u8] = include_bytes!("../../../assets/logo_88.png");

/// O que a janela pede a quem roda os trabalhos. O programa real abre uma thread para cada; os
/// testes só anotam o pedido e devolvem o fim que quiserem.
pub(crate) enum Trabalho {
    /// Ler a página (sem senha).
    Ler(Pagina, Sender<Leitura>),
    /// Rodar uma etapa confirmada.
    Executar(Box<dyn Etapa>, Sender<Fim>),
}

/// Quem roda os trabalhos. O programa real abre threads; os testes só anotam os pedidos.
pub(crate) type Lancador = Box<dyn FnMut(Trabalho) + Send>;

/// O lançador do programa real: uma thread por trabalho, e um pedido de redesenho no fim (a janela
/// só redesenha por evento; sem isto ela só veria o fim no próximo movimento do mouse).
fn lancar_real(
    ctx: egui::Context,
    log: Sender<LinhaLog>,
    perguntador: Perguntador,
    plataforma: Arc<dyn Plataforma>,
) -> Lancador {
    Box::new(move |trabalho: Trabalho| {
        let ctx = ctx.clone();
        let log = log.clone();
        let perguntador = perguntador.clone();
        let plataforma = Arc::clone(&plataforma);
        std::thread::spawn(move || {
            match trabalho {
                Trabalho::Ler(pagina, tx) => {
                    let _ = tx.send(plataforma.ler(pagina, &log));
                }
                Trabalho::Executar(etapa, tx) => {
                    let _ = tx.send(etapa.executar(&log, &perguntador));
                }
            }
            ctx.request_repaint();
        });
    })
}

/// Um pedido em andamento (as etapas rodam uma de cada vez).
struct Andamento {
    titulo: String,
    feito: String,
    vazio: String,
    nota: String,
    feitos: usize,
    ignorados: usize,
    pendentes: VecDeque<Box<dyn Etapa>>,
    rx: Option<Receiver<Fim>>,
}

impl Andamento {
    fn sucesso(&self) -> String {
        let mut msg = self.feito.clone();
        if !self.nota.is_empty() {
            msg.push(' ');
            msg.push_str(&self.nota);
        }
        if self.ignorados > 0 {
            msg.push_str(&format!(
                " {} não precisaram (já estavam como o app deixaria ou não tinham sido mudados \
                 por ele).",
                self.ignorados
            ));
        }
        msg
    }
}

/// A janela inteira.
struct Janela {
    plataforma: Arc<dyn Plataforma>,
    logo: egui::TextureHandle,
    lancar: Lancador,
    atual: Pagina,
    /// Os dados de cada página e o canal da leitura em andamento (índice = [`Pagina::indice`]).
    dados: [Option<Leitura>; 5],
    rx: [Option<Receiver<Leitura>>; 5],
    marcados: [HashSet<String>; 5],
    selecionado: Option<String>,
    detalhes: bool,
    log: VecDeque<LinhaLog>,
    rx_log: Receiver<LinhaLog>,
    /// O pedido esperando a pessoa confirmar; fechar o diálogo é cancelar.
    confirmacao: Option<Confirmacao>,
    /// A pergunta que uma etapa fez e está esperando a resposta.
    pergunta: Option<Pergunta>,
    rx_pergunta: Receiver<Pergunta>,
    andamento: Option<Andamento>,
    resultado: Option<(Tom, String)>,
    /// Onde cada coisa clicável foi desenhada neste quadro (os testes clicam por aqui).
    retangulos: HashMap<String, Rect>,
    /// O texto dos botões neste quadro (os testes conferem o que o botão está dizendo).
    textos: HashMap<String, String>,
}

/// O tema da janela: escuro, e **sem rótulo selecionável**. Rótulo selecionável é um widget que
/// sente o clique; dentro de uma linha da tabela, o clique valia só para o texto.
fn estilo(ctx: &egui::Context) {
    let mut vis = egui::Visuals::dark();
    vis.panel_fill = FUNDO;
    vis.window_fill = CARTAO;
    vis.faint_bg_color = CARTAO;
    vis.extreme_bg_color = FUNDO;
    vis.selection.bg_fill = AZUL_ESCURO;
    vis.selection.stroke = Stroke::new(1.0, AZUL);
    ctx.set_visuals(vis);
    ctx.all_styles_mut(|s| s.interaction.selectable_labels = false);
}

fn textura_logo(ctx: &egui::Context) -> egui::TextureHandle {
    let img = image::load_from_memory(LOGO_PNG)
        .expect("logo embutida é um PNG válido")
        .to_rgba8();
    let tamanho = [img.width() as usize, img.height() as usize];
    ctx.load_texture(
        "logo",
        egui::ColorImage::from_rgba_unmultiplied(tamanho, &img.into_raw()),
        egui::TextureOptions::LINEAR,
    )
}

/// Abre a janela com a plataforma dada (Linux ou Windows).
pub fn abrir(plataforma: Box<dyn Plataforma>) -> eframe::Result<()> {
    let logo = image::load_from_memory(LOGO_PNG)
        .expect("logo embutida é um PNG válido")
        .to_rgba8();
    let icone = egui::IconData {
        rgba: logo.clone().into_raw(),
        width: logo.width(),
        height: logo.height(),
    };
    let opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 720.0])
            .with_min_inner_size([960.0, 690.0])
            .with_title("DriverPrecision — Seu PC em dia")
            .with_icon(std::sync::Arc::new(icone)),
        ..Default::default()
    };
    let plataforma: Arc<dyn Plataforma> = Arc::from(plataforma);
    eframe::run_native(
        "DriverPrecision — Seu PC em dia",
        opcoes,
        Box::new(move |cc| {
            estilo(&cc.egui_ctx);
            let (tx_log, rx_log) = mpsc::channel();
            let (tx_pergunta, rx_pergunta) = mpsc::channel();
            let perguntador = Perguntador::novo(tx_pergunta);
            let lancar = lancar_real(
                cc.egui_ctx.clone(),
                tx_log,
                perguntador,
                Arc::clone(&plataforma),
            );
            Ok(Box::new(Janela::novo(
                &cc.egui_ctx,
                plataforma,
                lancar,
                rx_log,
                rx_pergunta,
            )))
        }),
    )
}

impl Janela {
    /// A janela recém-criada, já lendo a página inicial.
    fn novo(
        ctx: &egui::Context,
        plataforma: Arc<dyn Plataforma>,
        lancar: Lancador,
        rx_log: Receiver<LinhaLog>,
        rx_pergunta: Receiver<Pergunta>,
    ) -> Self {
        let atual = plataforma
            .paginas()
            .first()
            .copied()
            .unwrap_or(Pagina::Drivers);
        let mut j = Janela {
            plataforma,
            logo: textura_logo(ctx),
            lancar,
            atual,
            dados: std::array::from_fn(|_| None),
            rx: std::array::from_fn(|_| None),
            marcados: std::array::from_fn(|_| HashSet::new()),
            selecionado: None,
            detalhes: false,
            log: VecDeque::new(),
            rx_log,
            confirmacao: None,
            pergunta: None,
            rx_pergunta,
            andamento: None,
            resultado: None,
            retangulos: HashMap::new(),
            textos: HashMap::new(),
        };
        j.ler_pagina(atual);
        j
    }

    fn info(&self) -> InfoPagina {
        self.plataforma.info(self.atual)
    }

    /// Se algum botão de ação pode ser usado (nada em andamento, nenhum diálogo aberto).
    fn livre(&self) -> bool {
        self.andamento.is_none() && self.confirmacao.is_none() && self.pergunta.is_none()
    }

    /// Dispara a leitura da página. A tabela antiga continua visível até a nova chegar.
    fn ler_pagina(&mut self, pagina: Pagina) {
        let i = pagina.indice();
        if self.rx[i].is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx[i] = Some(rx);
        if self.atual == pagina {
            self.selecionado = None;
        }
        (self.lancar)(Trabalho::Ler(pagina, tx));
    }

    /// A página foi lida: guarda os dados, marca o que está pendente e troca o log.
    fn guardar(&mut self, pagina: Pagina, dados: Leitura) {
        let i = pagina.indice();
        self.marcados[i] = dados.pre_marcados.clone();
        if self.atual == pagina {
            self.log = dados.log.clone();
            self.selecionado = None;
        }
        self.dados[i] = Some(dados);
    }

    fn ir(&mut self, pagina: Pagina) {
        if self.atual == pagina {
            return;
        }
        self.atual = pagina;
        self.resultado = None;
        self.selecionado = None;
        self.log = self.dados[pagina.indice()]
            .as_ref()
            .map(|d| d.log.clone())
            .unwrap_or_default();
        // uma página lida antes continua valendo; a que nunca foi lida (ou cuja leitura falhou)
        // é lida agora
        if self.dados[pagina.indice()].is_none() && self.rx[pagina.indice()].is_none() {
            self.ler_pagina(pagina);
        }
    }

    fn marcado(&self, chave: &str) -> bool {
        self.marcados[self.atual.indice()].contains(chave)
    }

    fn marcar(&mut self, chave: &str, sim: bool) {
        let marcas = &mut self.marcados[self.atual.indice()];
        if sim {
            marcas.insert(chave.to_string());
        } else {
            marcas.remove(chave);
        }
    }

    /// Marca ou desmarca as linhas com caixinha (`ids` vazio = todas).
    fn marcar_linhas(&mut self, sim: bool, ids: &[String]) {
        let chaves: Vec<String> = match ids.is_empty() {
            false => ids.to_vec(),
            true => match self.dados[self.atual.indice()].as_ref() {
                Some(dados) => dados
                    .tela
                    .linhas
                    .iter()
                    .filter_map(|l| match l {
                        LinhaTela::Item {
                            chave,
                            caixinha: true,
                            ..
                        } => Some(chave.clone()),
                        _ => None,
                    })
                    .collect(),
                None => Vec::new(),
            },
        };
        for chave in chaves {
            self.marcar(&chave, sim);
        }
    }

    /// O que a pessoa pediu num botão: reler a página, abrir a confirmação ou só avisar.
    fn fazer_pedido(&mut self, pedido_feito: Pedido) {
        if !self.livre() {
            return;
        }
        if pedido_feito == Pedido::Verificar {
            self.resultado = None;
            self.ler_pagina(self.atual);
            return;
        }
        let Some(dados) = self.dados[self.atual.indice()].as_ref() else {
            return;
        };
        if let Pedido::Extra(id) = pedido_feito {
            self.resultado = self
                .plataforma
                .extra(self.atual, id, dados)
                .map(|msg| (Tom::Info, msg));
            return;
        }
        let marcas = self.marcados[self.atual.indice()].clone();
        match self
            .plataforma
            .pedido(self.atual, pedido_feito, dados, &marcas)
        {
            Ok(c) => self.confirmacao = Some(c),
            Err(msg) => self.resultado = Some((Tom::Info, msg)),
        }
    }

    /// "Continuar" foi clicado: as etapas rodam uma de cada vez, na ordem.
    fn comecar(&mut self, c: Confirmacao) {
        self.resultado = None;
        self.log
            .push_back(LinhaLog::texto(format!("══ {}", c.titulo)));
        self.andamento = Some(Andamento {
            titulo: c.titulo,
            feito: c.feito,
            vazio: c.vazio,
            nota: c.nota,
            feitos: 0,
            ignorados: 0,
            pendentes: c.etapas.into_iter().collect(),
            rx: None,
        });
        self.proxima_etapa();
    }

    fn proxima_etapa(&mut self) {
        let proxima = match self.andamento.as_mut() {
            Some(a) => a.pendentes.pop_front(),
            None => return,
        };
        let Some(etapa) = proxima else {
            self.concluir();
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.log
            .push_back(LinhaLog::texto(format!("─ {}", etapa.descricao())));
        if let Some(a) = self.andamento.as_mut() {
            a.rx = Some(rx);
        }
        (self.lancar)(Trabalho::Executar(etapa, tx));
    }

    /// Todas as etapas terminaram bem.
    fn concluir(&mut self) {
        let Some(a) = self.andamento.take() else {
            return;
        };
        let msg = if a.feitos == 0 && !a.vazio.is_empty() {
            a.vazio.clone()
        } else {
            a.sucesso()
        };
        self.log.push_back(LinhaLog::texto(format!("✔ {msg}")));
        self.resultado = Some((Tom::Ok, msg));
        self.ler_pagina(self.atual);
    }

    /// Uma etapa terminou com erro ou foi cancelada: as seguintes não são tentadas.
    fn abortar(&mut self, motivo: String) {
        let Some(a) = self.andamento.take() else {
            return;
        };
        let msg = if a.feitos > 0 {
            format!(
                "{motivo} As {} etapa(s) anterior(es) foram concluídas e ficam valendo.",
                a.feitos
            )
        } else {
            motivo
        };
        self.log.push_back(LinhaLog::erro(format!("⚠ {msg}")));
        self.resultado = Some((Tom::Aviso, msg));
        self.ler_pagina(self.atual);
    }

    /// Recebe o que as threads mandaram: leituras, linhas do log, perguntas e o fim de cada etapa.
    fn receber(&mut self) {
        for pagina in self.plataforma.paginas() {
            let i = pagina.indice();
            let chegou = match self.rx[i].as_ref() {
                // o canal fica até a resposta chegar; se a thread morreu sem responder, ele é
                // largado para a leitura poder ser pedida de novo
                Some(rx) => match rx.try_recv() {
                    Ok(dados) => Some(dados),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.rx[i] = None;
                        None
                    }
                },
                None => None,
            };
            if let Some(dados) = chegou {
                self.rx[i] = None;
                self.guardar(*pagina, dados);
            }
        }
        while let Ok(linha) = self.rx_log.try_recv() {
            if self.log.len() >= LOG_MAXIMO {
                self.log.pop_front();
            }
            self.log.push_back(linha);
        }
        if self.pergunta.is_none() {
            if let Ok(p) = self.rx_pergunta.try_recv() {
                self.pergunta = Some(p);
            }
        }
        // o fim da etapa em andamento (o canal só é largado quando chegou algo ou fechou)
        let (fim, fechou) = match self.andamento.as_ref().and_then(|a| a.rx.as_ref()) {
            Some(rx) => match rx.try_recv() {
                Ok(fim) => (Some(fim), false),
                Err(mpsc::TryRecvError::Empty) => (None, false),
                Err(mpsc::TryRecvError::Disconnected) => (None, true),
            },
            None => (None, false),
        };
        if fim.is_none() && !fechou {
            return;
        }
        if let Some(a) = self.andamento.as_mut() {
            a.rx = None;
        }
        match fim {
            Some(fim) if fim.ok => {
                let ultima = match self.andamento.as_mut() {
                    Some(a) => {
                        a.feitos += fim.feitos;
                        a.ignorados += fim.ignorados;
                        a.pendentes.is_empty()
                    }
                    None => true,
                };
                if ultima {
                    self.concluir();
                } else {
                    self.proxima_etapa();
                }
            }
            Some(fim) => self.abortar(format!("{} (veja Detalhes)", fim.msg)),
            None => {
                self.abortar("A etapa terminou sem responder (erro interno do app).".to_string())
            }
        }
    }

    /// A mensagem de estado da página e o tom dela.
    fn mensagem(&self) -> (String, Tom) {
        let i = self.atual.indice();
        let carregando = self.info().carregando;
        if let Some(a) = &self.andamento {
            let titulo = a.titulo.trim_end_matches('?');
            return (
                format!("{titulo} — em andamento. Acompanhe em Detalhes."),
                Tom::Aviso,
            );
        }
        if let Some((tom, msg)) = &self.resultado {
            let reconfirmando = if self.rx[i].is_some() && self.dados[i].is_some() {
                " (conferindo de novo…)"
            } else {
                ""
            };
            return (format!("{msg}{reconfirmando}"), *tom);
        }
        let Some(dados) = &self.dados[i] else {
            return (carregando.to_string(), Tom::Info);
        };
        if self.rx[i].is_some() {
            return (format!("Verificando de novo… {carregando}"), Tom::Info);
        }
        dados.mensagem.clone()
    }

    /// O texto da descrição fixa embaixo da tabela.
    fn descricao(&self) -> String {
        let dica = self.info().dica;
        let Some(dados) = &self.dados[self.atual.indice()] else {
            return dica.to_string();
        };
        let Some(chave) = &self.selecionado else {
            return dica.to_string();
        };
        dados
            .tela
            .linhas
            .iter()
            .find_map(|l| match l {
                LinhaTela::Item {
                    chave: k,
                    descricao,
                    ..
                } if k == chave => Some(descricao.clone()),
                _ => None,
            })
            .unwrap_or_else(|| dica.to_string())
    }
}

// ---------------------------------------------------------------- o desenho

impl Janela {
    /// Um resumo do que muda o desenho. Se mudou durante o quadro (um clique processado depois de a
    /// base já ter sido desenhada), a janela pede mais um quadro: o egui só redesenha com um evento
    /// novo, e sem isto a tela ficaria um clique atrasada até o mouse se mexer.
    fn assinatura(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.atual.hash(&mut h);
        self.selecionado.hash(&mut h);
        self.detalhes.hash(&mut h);
        self.pergunta.is_some().hash(&mut h);
        self.confirmacao
            .as_ref()
            .map(|c| (&c.titulo, &c.texto, c.etapas.len()))
            .hash(&mut h);
        self.resultado.hash(&mut h);
        self.andamento
            .as_ref()
            .map(|a| (a.pendentes.len(), a.rx.is_some(), a.feitos, a.ignorados))
            .hash(&mut h);
        for i in 0..5 {
            let mut marcas: Vec<&String> = self.marcados[i].iter().collect();
            marcas.sort();
            marcas.hash(&mut h);
            self.rx[i].is_some().hash(&mut h);
            self.dados[i].is_some().hash(&mut h);
        }
        h.finish()
    }

    fn desenhar(&mut self, ui: &mut Ui) {
        let antes = self.assinatura();
        self.receber();
        let i = self.atual.indice();
        if self.dados[i].is_none() && self.rx[i].is_none() {
            self.ler_pagina(self.atual);
        }
        self.retangulos.clear();
        self.textos.clear();
        self.painel_lateral(ui);
        self.painel_base(ui);
        self.painel_central(ui);
        self.janela_detalhes(ui);
        self.dialogo_de_confirmacao(ui);
        self.dialogo_da_pergunta(ui);
        if self.assinatura() != antes {
            ui.ctx().request_repaint();
        }
    }

    fn painel_lateral(&mut self, ui: &mut Ui) {
        let executando = self.andamento.is_some();
        let paginas = self.plataforma.paginas();
        egui::Panel::left("lateral")
            .exact_size(232.0)
            .resizable(false)
            .show_separator_line(true)
            .frame(Frame::new().fill(LATERAL).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                ui.add_space(24.0);
                ui.horizontal(|ui| {
                    ui.add_space(20.0);
                    ui.add(
                        egui::Image::new(egui::load::SizedTexture::from_handle(&self.logo))
                            .fit_to_exact_size(Vec2::new(42.0, 42.0)),
                    );
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("DriverPrecision")
                                .strong()
                                .size(16.0)
                                .color(TEXTO),
                        );
                        ui.label(RichText::new("Seu PC em dia").size(11.0).color(APAGADO));
                    });
                });
                ui.add_space(26.0);
                for pagina in paginas {
                    self.item_menu(ui, *pagina);
                    ui.add_space(2.0);
                }
                ui.with_layout(egui::Layout::bottom_up(Align::LEFT), |ui| {
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(if executando {
                                    "● Executando (a saída está em Detalhes)"
                                } else {
                                    "● Leitura livre · ações pedem senha"
                                })
                                .size(11.0)
                                .color(if executando {
                                    LARANJA
                                } else {
                                    VERDE
                                }),
                            );
                            ui.label(
                                RichText::new(format!("Versão {}", env!("CARGO_PKG_VERSION")))
                                    .size(11.0)
                                    .color(APAGADO),
                            );
                        });
                    });
                });
            });
    }

    /// Item do menu lateral: um retângulo clicável por item, com a barra azul na borda esquerda
    /// quando ativo. O texto é pintado (não é um widget), então o clique vale para o item inteiro.
    fn item_menu(&mut self, ui: &mut Ui, pagina: Pagina) {
        let ativo = self.atual == pagina;
        let info = self.plataforma.info(pagina);
        let largura = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(largura, 52.0), Sense::click());
        let hover = resp.hovered() && !ativo;
        let p = ui.painter();
        if ativo {
            p.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(4.0, rect.height())),
                CornerRadius::ZERO,
                AZUL,
            );
        }
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(rect.left() + 6.0, rect.top() + 2.0),
                Pos2::new(rect.right() - 6.0, rect.bottom() - 2.0),
            ),
            CornerRadius::same(4),
            match (ativo, hover) {
                (true, _) => CARTAO_2,
                (false, true) => CARTAO,
                (false, false) => Color32::TRANSPARENT,
            },
        );
        let (titulo, descricao) = info.menu;
        let x = rect.left() + 16.0;
        p.text(
            Pos2::new(x, rect.center().y),
            Align2::LEFT_CENTER,
            "•",
            FontId::proportional(17.0),
            if ativo { AZUL } else { SUAVE },
        );
        let fonte = FontId::proportional(14.0);
        p.text(
            Pos2::new(x + 18.0, rect.top() + 16.0),
            Align2::LEFT_CENTER,
            tabela::texto_cortado(ui, titulo, &fonte, rect.width() - 44.0),
            fonte,
            if ativo || hover { TEXTO } else { SUAVE },
        );
        let fonte = FontId::proportional(11.0);
        p.text(
            Pos2::new(x + 18.0, rect.top() + 36.0),
            Align2::LEFT_CENTER,
            tabela::texto_cortado(ui, descricao, &fonte, rect.width() - 44.0),
            fonte,
            APAGADO,
        );
        self.retangulos
            .insert(format!("menu:{}", pagina.chave()), rect);
        if resp.clicked() && !ativo {
            self.ir(pagina);
        }
    }

    /// A base fixa: "Detalhes" à esquerda e os botões da página à direita, sempre presentes
    /// (desabilitados quando não cabe usá-los).
    fn painel_base(&mut self, ui: &mut Ui) {
        let pagina = self.atual;
        let info = self.plataforma.info(pagina);
        let i = pagina.indice();
        let contagem = self.dados[i]
            .as_ref()
            .map(|d| self.plataforma.contagem(pagina, d, &self.marcados[i]))
            .unwrap_or_default();
        let livre = self.livre();
        let lendo = self.rx[i].is_some();
        let extras = self.plataforma.extras(pagina, self.dados[i].as_ref());
        let mut detalhes = self.detalhes;
        let mut fila: Vec<Pedido> = Vec::new();

        egui::Panel::bottom("base")
            .exact_size(56.0)
            .resizable(false)
            .frame(Frame::new().fill(FUNDO).inner_margin(Margin {
                left: 28,
                right: 28,
                top: 11,
                bottom: 11,
            }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let r = botao(
                        ui,
                        if detalhes { "Ocultar" } else { "Detalhes" },
                        CARTAO_2,
                        true,
                    );
                    self.retangulos.insert("botao:detalhes".to_string(), r.rect);
                    if r.clicked() {
                        detalhes = !detalhes;
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        // o botão principal (o mais à direita)
                        let (texto, pedido_feito) = texto_do_primario(pagina, &info, contagem);
                        let sem_admin = !info.admin && contagem.primario > 0;
                        let texto = if lendo {
                            "Verificando…".to_string()
                        } else {
                            texto
                        };
                        let ativo = livre && pedido_feito.is_some() && !lendo && !sem_admin;
                        let r = botao_azul(ui, &texto, ativo);
                        self.retangulos.insert("botao:primario".to_string(), r.rect);
                        self.textos
                            .insert("botao:primario".to_string(), texto.clone());
                        if r.clicked() {
                            if let Some(pedido_feito) = pedido_feito {
                                fila.push(pedido_feito);
                            }
                        }
                        // os botões secundários, da direita para a esquerda
                        if info.tem_firmware {
                            let r = botao(
                                ui,
                                "Atualizar firmware",
                                CARTAO_2,
                                livre && !lendo && contagem.tem_firmware,
                            );
                            self.retangulos.insert("botao:firmware".to_string(), r.rect);
                            if r.clicked() {
                                fila.push(Pedido::Firmware);
                            }
                        }
                        if info.tem_desfazer {
                            let r = botao(
                                ui,
                                "Desfazer tudo",
                                CARTAO_2,
                                livre && !lendo && contagem.desfazer_tudo > 0,
                            );
                            self.retangulos
                                .insert("botao:desfazer_tudo".to_string(), r.rect);
                            if r.clicked() {
                                fila.push(Pedido::DesfazerTudo);
                            }
                            let r = botao(
                                ui,
                                "Desfazer",
                                CARTAO_2,
                                livre && !lendo && contagem.desfazer > 0,
                            );
                            self.retangulos.insert("botao:desfazer".to_string(), r.rect);
                            if r.clicked() {
                                fila.push(Pedido::Desfazer);
                            }
                        }
                        for extra in &extras {
                            let r = botao(ui, extra.rotulo, CARTAO_2, livre && !lendo);
                            self.retangulos
                                .insert(format!("extra:{}", extra.id), r.rect);
                            if r.clicked() {
                                fila.push(Pedido::Extra(extra.id));
                            }
                        }
                    });
                });
            });
        self.detalhes = detalhes;
        for pedido_feito in fila {
            self.fazer_pedido(pedido_feito);
        }
    }

    /// A barra de seleção em cima da tabela.
    fn barra_selecao(&mut self, ui: &mut Ui) {
        let pagina = self.atual;
        let info = self.plataforma.info(pagina);
        let livre = self.livre() && self.rx[pagina.indice()].is_none();
        let mut marcar_todos = false;
        let mut desmarcar_todos = false;
        let mut recomendados = false;
        let largura = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(largura, ALTURA_SELECAO), Sense::hover());
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        let ui = &mut ui;
        {
            ui.add_space(2.0);
            let r = botao_de_texto(ui, "Marcar todos", livre);
            self.retangulos
                .insert("botao:marcar_todos".to_string(), r.rect);
            if r.clicked() {
                marcar_todos = true;
            }
            ui.add_space(16.0);
            let r = botao_de_texto(ui, "Desmarcar todos", livre);
            self.retangulos
                .insert("botao:desmarcar_todos".to_string(), r.rect);
            if r.clicked() {
                desmarcar_todos = true;
            }
            if info.recomendados {
                ui.add_space(16.0);
                let r = botao_de_texto(ui, "Marcar recomendados", livre);
                self.retangulos
                    .insert("botao:recomendados".to_string(), r.rect);
                if r.clicked() {
                    recomendados = true;
                }
            }
        }
        if marcar_todos {
            self.marcar_linhas(true, &[]);
        }
        if desmarcar_todos {
            self.marcar_linhas(false, &[]);
        }
        if recomendados {
            self.marcar_linhas(false, &[]);
            let novos: Vec<String> = self.dados[pagina.indice()]
                .as_ref()
                .map(|d| d.recomendados.iter().cloned().collect())
                .unwrap_or_default();
            self.marcar_linhas(true, &novos);
        }
    }

    /// A linha de estado: sempre no mesmo lugar e com a mesma altura.
    fn linha_estado(&mut self, ui: &mut Ui) {
        let (texto, tom) = self.mensagem();
        let lendo = self.rx[self.atual.indice()].is_some() && self.andamento.is_none();
        let largura = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(largura, ALTURA_STATUS), Sense::hover());
        let mut filho = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        if lendo {
            filho.add(egui::Spinner::new().size(14.0));
            filho.add_space(8.0);
        }
        let fonte = FontId::proportional(13.5);
        // com o giro no começo, o texto começa depois dele
        let x = if lendo {
            rect.left() + 22.0
        } else {
            rect.left()
        };
        let texto = tabela::texto_cortado(&filho, &texto, &fonte, rect.right() - x);
        let p = filho.painter();
        p.text(
            Pos2::new(x, rect.center().y),
            Align2::LEFT_CENTER,
            texto,
            fonte,
            tom.cor(),
        );
    }

    /// Os avisos fixos da página (o site da AMD, o relatório), logo abaixo da linha de estado.
    fn avisos(&mut self, ui: &mut Ui) {
        let Some(dados) = &self.dados[self.atual.indice()] else {
            return;
        };
        if dados.extras.is_empty() {
            return;
        }
        ui.add_space(4.0);
        for aviso in &dados.extras {
            ui.add(
                egui::Label::new(RichText::new(aviso).size(12.0).color(LARANJA))
                    .wrap()
                    .selectable(false),
            );
        }
        ui.add_space(2.0);
    }

    /// A tabela: cabeçalho fixo e linhas de altura fixa dentro de uma rolagem.
    fn tabela(&mut self, ui: &mut Ui, altura: f32) {
        let pagina = self.atual;
        let info = self.plataforma.info(pagina);
        let lendo = self.dados[pagina.indice()].is_none();
        // as linhas são copiadas para a tabela poder marcar e selecionar durante o desenho
        let (grade, linhas) = match self.dados[pagina.indice()].as_ref() {
            Some(d) => (d.tela.grade, d.tela.linhas.clone()),
            None => (info.grade, Vec::new()),
        };
        let largura = ui.available_width();
        egui::Frame::new()
            .fill(CARTAO)
            .stroke(Stroke::new(1.0, BORDA))
            .inner_margin(Margin::ZERO)
            .show(ui, |ui| {
                ui.set_min_size(Vec2::new(largura, altura));
                ui.set_max_size(Vec2::new(largura, altura));
                let self_rect = ui.max_rect();
                self.retangulos.insert("tabela".to_string(), self_rect);
                let largura = ui.available_width();
                tabela::cabecalho(ui, grade, largura, ALTURA_CABECALHO);
                egui::ScrollArea::vertical()
                    .auto_shrink([false; 2])
                    .id_salt(("tabela", pagina.chave()))
                    .show(ui, |ui| {
                        // as linhas já têm a altura certa: sem espaço extra entre elas
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.set_min_width(ui.available_width());
                        let largura = ui.available_width();
                        if linhas.is_empty() {
                            // enquanto a leitura não chega, o cartão já está no lugar: nada salta
                            let texto = if lendo {
                                info.carregando
                            } else {
                                "Nada para mostrar nesta página."
                            };
                            let p = ui.painter();
                            let fonte = FontId::proportional(13.5);
                            p.text(
                                Pos2::new((ui.max_rect().center().x - 4.0).max(0.0), 60.0),
                                Align2::CENTER_TOP,
                                texto,
                                fonte,
                                SUAVE,
                            );
                        }
                        for linha in &linhas {
                            match linha {
                                LinhaTela::Categoria(nome) => {
                                    tabela::categoria(ui, largura, nome);
                                }
                                LinhaTela::Item {
                                    chave,
                                    celulas,
                                    caixinha,
                                    ..
                                } => {
                                    let selecionado =
                                        self.selecionado.as_deref() == Some(chave.as_str());
                                    let (rect, resp) = tabela::linha(
                                        ui,
                                        grade,
                                        largura,
                                        ALTURA_LINHA,
                                        selecionado,
                                        caixinha.then(|| self.marcado(chave)),
                                        celulas,
                                    );
                                    self.retangulos.insert(format!("linha:{chave}"), rect);
                                    if resp.clicked() {
                                        if *caixinha {
                                            self.marcar(chave, !self.marcado(chave));
                                        }
                                        self.selecionado = Some(chave.clone());
                                    }
                                }
                            }
                        }
                        ui.add_space(4.0);
                    });
            });
    }

    /// A grade fixa de reparos da Saúde (como no Windows: até quatro por linha).
    fn reparos(&mut self, ui: &mut Ui) {
        let info = self.plataforma.info(self.atual);
        if info.reparos.is_empty() {
            return;
        }
        ui.add_space(10.0);
        let livre = self.livre() && self.rx[self.atual.indice()].is_none() && info.admin;
        let mut fila: Vec<Pedido> = Vec::new();
        tabela::rotulo_fixo(ui, 18.0, "Reparos", SUAVE, 12.0, false);
        ui.add_space(4.0);
        let largura = ui.available_width();
        let colunas = REPAROS_POR_LINHA.min(info.reparos.len()).max(1);
        let de_cada = (largura - 8.0 * (colunas - 1) as f32) / colunas as f32;
        for (n, (id, rotulo)) in info.reparos.iter().enumerate() {
            if n % colunas == 0 {
                ui.add_space(if n == 0 { 0.0 } else { 8.0 });
            }
            ui.horizontal(|ui| {
                let r = botao_largura(ui, rotulo, de_cada, CARTAO_2, livre);
                self.retangulos.insert(format!("reparo:{id}"), r.rect);
                if r.clicked() {
                    fila.push(Pedido::Reparo(id));
                }
            });
        }
        for pedido_feito in fila {
            self.fazer_pedido(pedido_feito);
        }
    }

    /// A descrição do que está selecionado, fixa embaixo.
    fn painel_descricao(&mut self, ui: &mut Ui) {
        let texto = self.descricao();
        tabela::rotulo_fixo(ui, ALTURA_DESCRICAO, &texto, SUAVE, 13.0, true);
    }

    fn painel_central(&mut self, ui: &mut Ui) {
        egui::CentralPanel::default()
            .frame(Frame::new().fill(FUNDO).inner_margin(Margin {
                left: 28,
                right: 28,
                top: 22,
                bottom: 10,
            }))
            .show(ui, |ui| {
                // cada faixa tem a altura fixa dela: sem espaço automático entre uma e outra, a
                // tabela começa sempre no mesmo ponto
                ui.spacing_mut().item_spacing.y = 0.0;
                let pagina = self.atual;
                let info = self.plataforma.info(pagina);
                tabela::rotulo_fixo(ui, ALTURA_TITULO, info.titulo, TEXTO, 24.0, false);
                tabela::rotulo_fixo(ui, ALTURA_SUB, info.sub, SUAVE, 13.0, true);
                ui.add_space(6.0);
                if info.tem_marcadores {
                    self.barra_selecao(ui);
                }
                ui.add_space(4.0);
                self.linha_estado(ui);
                self.avisos(ui);
                ui.add_space(10.0);
                let linhas_rep = if info.reparos.is_empty() {
                    0
                } else {
                    info.reparos.len().div_ceil(REPAROS_POR_LINHA)
                };
                let embaixo = 10.0
                    + ALTURA_DESCRICAO
                    + if linhas_rep == 0 {
                        0.0
                    } else {
                        18.0 + 4.0 + 32.0 * linhas_rep as f32 + 8.0 * (linhas_rep - 1) as f32 + 10.0
                    };
                let altura_tabela = (ui.available_height() - embaixo).max(120.0);
                self.tabela(ui, altura_tabela);
                self.reparos(ui);
                ui.add_space(10.0);
                self.painel_descricao(ui);
            });
    }

    /// A janela "Detalhes": o log da página e das ações, com as linhas de erro em destaque.
    fn janela_detalhes(&mut self, ui: &mut Ui) {
        if !self.detalhes {
            return;
        }
        let mut aberto = true;
        egui::Window::new("Detalhes")
            .open(&mut aberto)
            .default_size([640.0, 380.0])
            .collapsible(false)
            .vscroll(true)
            .frame(
                Frame::new()
                    .fill(CARTAO)
                    .stroke(Stroke::new(1.0, BORDA))
                    .inner_margin(Margin::symmetric(12, 10)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false; 2])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        // só as últimas linhas: um texto enorme a cada quadro deixaria a janela lenta
                        let visiveis: Vec<&LinhaLog> =
                            self.log.iter().rev().take(600).collect::<Vec<_>>();
                        let mut bloco = String::new();
                        for linha in visiveis.iter().rev() {
                            if linha.erro {
                                bloco_de_log(ui, &bloco, false);
                                bloco.clear();
                                bloco_de_log(ui, &linha.texto, true);
                            } else {
                                bloco.push_str(&linha.texto);
                                bloco.push('\n');
                            }
                        }
                        bloco_de_log(ui, &bloco, false);
                    });
            });
        self.detalhes = aberto;
    }

    /// O diálogo de confirmação: nada roda sem "Continuar"; fechar ou cancelar não roda nada.
    fn dialogo_de_confirmacao(&mut self, ui: &mut Ui) {
        let Some(conf) = self.confirmacao.take() else {
            return;
        };
        let mut clicou: Option<bool> = None;
        let resposta = egui::Modal::new(Id::unique("confirmacao"))
            .frame(
                Frame::new()
                    .fill(CARTAO)
                    .stroke(Stroke::new(1.0, BORDA))
                    .inner_margin(Margin::symmetric(20, 16)),
            )
            .show(ui, |ui| {
                ui.set_width(520.0);
                ui.label(RichText::new(&conf.titulo).strong().size(16.0).color(TEXTO));
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new(&conf.texto).size(13.0).color(TEXTO)).wrap());
                ui.add_space(6.0);
                ui.label(
                    RichText::new(if conf.senha {
                        "O sistema vai pedir a sua senha em seguida."
                    } else {
                        "Este pedido não precisa de senha."
                    })
                    .size(12.0)
                    .color(SUAVE),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let r = botao(ui, "Cancelar", CARTAO_2, true);
                    self.retangulos.insert("botao:cancelar".to_string(), r.rect);
                    if r.clicked() {
                        clicou = Some(false);
                    }
                    let r = botao_azul(ui, "Continuar", true);
                    self.retangulos
                        .insert("botao:continuar".to_string(), r.rect);
                    if r.clicked() {
                        clicou = Some(true);
                    }
                });
            });
        if clicou == Some(true) {
            self.comecar(conf);
        } else if clicou == Some(false) || resposta.should_close() {
            // cancelar: a confirmação é largada, nada roda
        } else {
            self.confirmacao = Some(conf);
        }
    }

    /// A pergunta de uma etapa em andamento (ponto de restauração, reiniciar agora).
    fn dialogo_da_pergunta(&mut self, ui: &mut Ui) {
        let Some(p) = self.pergunta.take() else {
            return;
        };
        let mut respondeu: Option<bool> = None;
        let resposta = egui::Modal::new(Id::unique("pergunta"))
            .frame(
                Frame::new()
                    .fill(CARTAO)
                    .stroke(Stroke::new(1.0, LARANJA))
                    .inner_margin(Margin::symmetric(20, 16)),
            )
            .show(ui, |ui| {
                ui.set_width(520.0);
                ui.label(RichText::new(&p.titulo).strong().size(16.0).color(TEXTO));
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new(&p.texto).size(13.0).color(TEXTO)).wrap());
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let r = botao(ui, "Não", CARTAO_2, true);
                    self.retangulos.insert("botao:nao".to_string(), r.rect);
                    if r.clicked() {
                        respondeu = Some(false);
                    }
                    let r = botao_azul(ui, "Sim", true);
                    self.retangulos.insert("botao:sim".to_string(), r.rect);
                    if r.clicked() {
                        respondeu = Some(true);
                    }
                });
            });
        match respondeu {
            Some(sim) => {
                let _ = p.responder.send(sim);
            }
            None if resposta.should_close() => {
                let _ = p.responder.send(false);
            }
            None => self.pergunta = Some(p),
        }
    }
}

/// O texto e o pedido do botão principal, conforme a página e a contagem.
fn texto_do_primario(
    pagina: Pagina,
    info: &InfoPagina,
    contagem: Contagem,
) -> (String, Option<Pedido>) {
    if !info.admin && contagem.primario > 0 {
        let texto = match pagina {
            Pagina::Drivers | Pagina::Jogos => "Instalar (precisa de administrador)".to_string(),
            _ => "Aplicar (precisa de administrador)".to_string(),
        };
        return (texto, Some(Pedido::Primario));
    }
    if contagem.primario > 0 {
        let texto = match pagina {
            Pagina::Drivers => format!("Instalar {} driver(s)", contagem.primario),
            Pagina::Jogos => format!("Instalar {} componente(s)", contagem.primario),
            _ => format!("Aplicar {} ajuste(s)", contagem.primario),
        };
        return (texto, Some(Pedido::Primario));
    }
    if matches!(pagina, Pagina::Otimiza | Pagina::Escritorio) {
        return ("Aplicar ajustes".to_string(), None);
    }
    (info.vazio.to_string(), Some(Pedido::Verificar))
}

/// Um bloco de linhas do log (as linhas de erro ficam em laranja).
fn bloco_de_log(ui: &mut Ui, texto: &str, erro: bool) {
    if texto.is_empty() {
        return;
    }
    ui.add(
        egui::Label::new(RichText::new(texto).monospace().size(11.5).color(if erro {
            LARANJA
        } else {
            SUAVE
        }))
        .wrap(),
    );
}

impl eframe::App for Janela {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.desenhar(ui);
    }
}

// a tabela é usada pelos testes do módulo e pela janela
#[allow(unused_imports)]
use tabela::Grade as _Grade;

#[cfg(all(test, target_os = "linux"))]
mod testes;
