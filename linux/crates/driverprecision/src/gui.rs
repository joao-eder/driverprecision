//! A janela da Saúde: desenha o que `SaudeLinux` devolve, nada mais.
//!
//! Mesma interface do app do Windows (`driverprecision_tema.py`): tema escuro, menu lateral com a
//! logo, tabela com cabeçalho e categorias expansíveis, msg colorida e botões na base. Sem a área
//! de "Reparos", que no Linux ainda não existe (entra com o binário privilegiado via pkexec).
//! As verificações rodam numa thread e a janela só recebe o `Relatorio` por um canal.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver};

use dp_core::{Nivel, Relatorio, Resultado};
use dp_platform::linux::SaudeLinux;
use dp_platform::FonteReal;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, RichText, Sense,
    Stroke, Ui, Vec2,
};

// ---------------------------------------------------------------- paleta (do tema do Windows)
const FUNDO: Color32 = Color32::from_rgb(0x0f, 0x11, 0x17); // janela
const LATERAL: Color32 = Color32::from_rgb(0x15, 0x18, 0x21); // menu lateral
const CARTAO: Color32 = Color32::from_rgb(0x1b, 0x1f, 0x2a); // listas e caixas
const CARTAO_2: Color32 = Color32::from_rgb(0x23, 0x28, 0x38); // cabeçalho de tabela / hover
const BORDA: Color32 = Color32::from_rgb(0x2a, 0x30, 0x42);
const TEXTO: Color32 = Color32::from_rgb(0xe9, 0xec, 0xf2);
const SUAVE: Color32 = Color32::from_rgb(0x98, 0xa2, 0xb3);
const APAGADO: Color32 = Color32::from_rgb(0x5d, 0x66, 0x78);
const AZUL: Color32 = Color32::from_rgb(0x4c, 0x8d, 0xff);
const AZUL_ESCURO: Color32 = Color32::from_rgb(0x1d, 0x35, 0x66);
const VERDE: Color32 = Color32::from_rgb(0x3e, 0xcf, 0x8e);
const LARANJA: Color32 = Color32::from_rgb(0xf5, 0xa5, 0x24);
const VERMELHO: Color32 = Color32::from_rgb(0xff, 0x5c, 0x6c);

/// Rótulo e cor da coluna "Situação" (os mesmos do Windows: ✔ OK, ⚠ Atenção, ✖ Problema, ℹ Informação).
fn situacao(nivel: Nivel) -> (&'static str, Color32) {
    match nivel {
        Nivel::Ok => ("✔ OK", TEXTO),
        Nivel::Aviso => ("⚠ Atenção", LARANJA),
        Nivel::Atencao => ("✖ Problema", VERMELHO),
        Nivel::Info => ("ℹ Informação", SUAVE),
        Nivel::Inaplicavel => ("– Não se aplica", APAGADO),
    }
}

/// Ordem de gravidade na tabela (a do Windows: problema primeiro; "não se aplica" por último).
fn peso(nivel: Nivel) -> u8 {
    match nivel {
        Nivel::Atencao => 0,
        Nivel::Aviso => 1,
        Nivel::Info => 2,
        Nivel::Ok => 3,
        Nivel::Inaplicavel => 4,
    }
}

/// Uma linha da tabela: título de categoria ou item.
enum Linha {
    Categoria(String),
    Item(String),
}

/// A tabela montada como no Windows: grupos ordenados pelo pior status, itens pela gravidade.
fn linhas(r: &Relatorio) -> Vec<Linha> {
    let mut pior: std::collections::HashMap<&str, u8> = std::collections::HashMap::new();
    for res in &r.resultados {
        let e = pior.entry(res.categoria.as_str()).or_insert(9);
        *e = (*e).min(peso(res.nivel));
    }
    let mut ordem: Vec<(&str, u8)> = pior.into_iter().collect();
    ordem.sort_by_key(|(categoria, p)| {
        (
            *p,
            r.resultados
                .iter()
                .position(|res| res.categoria == *categoria)
                .unwrap_or(0),
        )
    });
    let mut saida = Vec::new();
    for (categoria, _) in &ordem {
        saida.push(Linha::Categoria((*categoria).to_string()));
        let mut itens: Vec<&Resultado> = r
            .resultados
            .iter()
            .filter(|res| res.categoria == *categoria)
            .collect();
        itens.sort_by_key(|res| peso(res.nivel));
        for res in itens {
            saida.push(Linha::Item(res.id.clone()));
        }
    }
    saida
}

/// Logo do app (a mesma do Windows), embutida no binário.
const LOGO_PNG: &[u8] = include_bytes!("../../../../assets/logo_88.png");

pub fn abrir() -> eframe::Result<()> {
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
            .with_inner_size([1060.0, 700.0])
            .with_min_inner_size([960.0, 600.0])
            .with_title("DriverPrecision — Seu PC em dia")
            .with_icon(std::sync::Arc::new(icone)),
        ..Default::default()
    };
    eframe::run_native(
        "DriverPrecision — Seu PC em dia",
        opcoes,
        Box::new(|cc| Ok(Box::new(SaudeApp::nova(cc)))),
    )
}

/// Um item do menu lateral. Só a Saúde existe; os outros são o roteiro (e dizem isso).
struct ItemMenu {
    titulo: &'static str,
    descricao: &'static str,
    ativo: bool,
}

const ITENS_MENU: &[ItemMenu] = &[
    ItemMenu {
        titulo: "Saúde do PC",
        descricao: "Segurança e reparos",
        ativo: true,
    },
    ItemMenu {
        titulo: "Drivers e firmware",
        descricao: "Em breve",
        ativo: false,
    },
    ItemMenu {
        titulo: "Jogos",
        descricao: "Em breve",
        ativo: false,
    },
    ItemMenu {
        titulo: "Otimização",
        descricao: "Em breve",
        ativo: false,
    },
];

struct SaudeApp {
    logo: egui::TextureHandle,
    rx: Receiver<Relatorio>,
    relatorio: Option<Relatorio>,
    rodando: bool,
    selecionado: Option<String>,
    detalhes_aberto: bool,
    colapsados: HashSet<String>,
}

impl SaudeApp {
    fn nova(cc: &eframe::CreationContext<'_>) -> Self {
        let mut vis = egui::Visuals::dark();
        vis.panel_fill = FUNDO;
        vis.window_fill = CARTAO;
        vis.faint_bg_color = CARTAO;
        vis.extreme_bg_color = FUNDO;
        vis.selection.bg_fill = AZUL_ESCURO;
        vis.selection.stroke = Stroke::new(1.0, AZUL);
        cc.egui_ctx.set_visuals(vis);

        let mut app = SaudeApp {
            logo: textura_logo(&cc.egui_ctx),
            rx: mpsc::channel().1,
            relatorio: None,
            rodando: false,
            selecionado: None,
            detalhes_aberto: false,
            colapsados: HashSet::new(),
        };
        app.verificar();
        app
    }

    fn verificar(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.rx = rx;
        self.rodando = true;
        self.selecionado = None;
        std::thread::spawn(move || {
            let _ = tx.send(SaudeLinux::nova(FonteReal).relatorio());
        });
    }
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

/// Texto do painel "Detalhes": as mesmas linhas da linha de comando.
fn log_texto(r: &Relatorio) -> String {
    let mut s = String::new();
    for res in &r.resultados {
        s.push_str(&format!("[{:>2}] {}\n", res.nivel.simbolo(), res.nome));
        s.push_str(&format!("       {}\n", res.detalhe));
        if !res.dica.is_empty() {
            s.push_str(&format!("      → {}\n", res.dica));
        }
    }
    s
}

// ---------------------------------------------------------------- widgets

/// Botão no estilo do tema (fundo escuro, sem borda, canto reto).
fn botao(ui: &mut Ui, texto: &str, fundo: Color32, ativo: bool) -> bool {
    let mut b =
        egui::Button::new(RichText::new(texto).color(if ativo { Color32::WHITE } else { APAGADO }))
            .fill(fundo)
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(110.0, 32.0));
    b = b.small();
    ui.add_enabled(ativo, b).clicked()
}

/// Item do menu lateral: barra azul na borda esquerda quando ativo, fundo no ativo/hover.
fn item_menu(ui: &mut Ui, item: &ItemMenu) {
    let ativo = item.ativo;
    let borda_esq = ui.min_rect().left();
    let (rect, resp) = ui.allocate_exact_size([ui.available_width(), 48.0].into(), Sense::hover());
    let hover = resp.hovered() && !ativo;
    if ativo {
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(borda_esq, rect.top()),
                Vec2::new(4.0, rect.height()),
            ),
            CornerRadius::ZERO,
            AZUL,
        );
    }
    ui.painter().rect_filled(
        Rect::from_min_max(
            Pos2::new(rect.left() + 6.0, rect.top()),
            Pos2::new(rect.right() - 6.0, rect.bottom()),
        ),
        CornerRadius::same(4),
        if ativo {
            CARTAO_2
        } else if hover {
            CARTAO
        } else {
            Color32::TRANSPARENT
        },
    );
    let cor_bullet = if ativo {
        AZUL
    } else if hover {
        TEXTO
    } else {
        SUAVE
    };
    let cor_titulo = if ativo || hover { TEXTO } else { SUAVE };
    ui.put(
        Rect::from_min_size(
            Pos2::new(rect.left() + 16.0, rect.center().y),
            Vec2::new(14.0, 20.0),
        ),
        egui::Label::new(RichText::new("•").size(15.0).color(cor_bullet)),
    );
    ui.put(
        Rect::from_min_size(
            Pos2::new(rect.left() + 36.0, rect.top() + 5.0),
            Vec2::new(rect.width() - 42.0, 22.0),
        ),
        egui::Label::new(
            RichText::new(item.titulo)
                .strong()
                .size(14.0)
                .color(cor_titulo),
        ),
    );
    ui.put(
        Rect::from_min_size(
            Pos2::new(rect.left() + 36.0, rect.top() + 26.0),
            Vec2::new(rect.width() - 42.0, 16.0),
        ),
        egui::Label::new(RichText::new(item.descricao).size(11.0).color(APAGADO)),
    );
}

/// Uma linha da tabela, pintada na mão para ficar igual ao Treeview do tema: fundo inteiro, texto
/// em três colunas, sem quebra de linha.
fn linha_tabela(
    ui: &mut Ui,
    colunas: [f32; 3],
    altura: f32,
    fundo: Color32,
    textos: [&str; 3],
    cores: [Color32; 3],
) -> bool {
    let largura = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(largura, altura), Sense::click());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, fundo);
    let mut x = rect.left();
    for (i, w) in colunas.iter().enumerate() {
        let celula = Rect::from_min_max(Pos2::new(x, rect.top()), Pos2::new(x + w, rect.bottom()));
        let desloc = if i == 0 { 14.0 } else { 12.0 };
        ui.painter().with_clip_rect(celula).text(
            Pos2::new(celula.left() + desloc, celula.center().y),
            Align2::LEFT_CENTER,
            textos[i],
            FontId::proportional(13.0),
            cores[i],
        );
        x += w;
    }
    if resp.hovered() && fundo == CARTAO {
        ui.painter().rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(0x23, 0x28, 0x38, 90),
        );
    }
    resp.clicked()
}

impl eframe::App for SaudeApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if let Ok(r) = self.rx.try_recv() {
            self.relatorio = Some(r);
            self.rodando = false;
        }

        // ---------------------------------------------------------------- menu lateral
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
                for item in ITENS_MENU {
                    item_menu(ui, item);
                    ui.add_space(2.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("● Somente leitura").size(12.0).color(VERDE));
                            ui.label(
                                RichText::new(format!("Versão {}", env!("CARGO_PKG_VERSION")))
                                    .size(11.0)
                                    .color(APAGADO),
                            );
                        });
                    });
                });
            });

        // ---------------------------------------------------------------- base: Detalhes | Verificar de novo
        egui::Panel::bottom("base")
            .exact_size(56.0)
            .resizable(false)
            .frame(Frame::new().fill(FUNDO).inner_margin(Margin {
                left: 28,
                right: 28,
                top: 12,
                bottom: 12,
            }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if botao(
                        ui,
                        if self.detalhes_aberto {
                            "Ocultar"
                        } else {
                            "Detalhes"
                        },
                        CARTAO_2,
                        true,
                    ) {
                        self.detalhes_aberto = !self.detalhes_aberto;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let b = egui::Button::new(
                            RichText::new("Verificar de novo")
                                .strong()
                                .size(14.0)
                                .color(if self.rodando {
                                    APAGADO
                                } else {
                                    Color32::WHITE
                                }),
                        )
                        .fill(if self.rodando { CARTAO_2 } else { AZUL })
                        .corner_radius(CornerRadius::same(4))
                        .min_size(Vec2::new(170.0, 34.0));
                        if ui.add_enabled(!self.rodando, b).clicked() {
                            self.verificar();
                        }
                    });
                });
            });

        // ---------------------------------------------------------------- página
        egui::CentralPanel::default()
            .frame(Frame::new().fill(FUNDO).inner_margin(Margin { left: 28, right: 28, top: 24, bottom: 4 }))
            .show(ui, |ui| {
                ui.label(RichText::new("Saúde do PC").strong().size(28.0).color(TEXTO));
                ui.label(
                    RichText::new(
                        "Segurança, integridade do sistema, memória e rede numa olhada só. A verificação só lê; nada é alterado.",
                    )
                    .size(13.0)
                    .color(SUAVE),
                );
                ui.add_space(8.0);

                let Some(r) = &self.relatorio else {
                    ui.label(RichText::new("Verificando segurança, disco, memória e rede (até 1 minuto)...").size(14.0).color(TEXTO));
                    ui.add(egui::ProgressBar::new(0.0).animate(true).desired_height(6.0).fill(AZUL));
                    return;
                };

                // msg de estado geral, como no Windows
                let problemas = r.contar(Nivel::Atencao);
                let avisos = r.contar(Nivel::Aviso);
                let msg = if problemas > 0 || avisos > 0 {
                    let mut partes = Vec::new();
                    if problemas > 0 {
                        partes.push(format!("{problemas} problema(s)"));
                    }
                    if avisos > 0 {
                        partes.push(format!("{avisos} ponto(s) de atenção"));
                    }
                    (
                        RichText::new(format!("{}. Clique em cada um para ver o que fazer.", partes.join(" e ")))
                            .strong()
                            .size(15.0)
                            .color(if problemas > 0 { VERMELHO } else { LARANJA }),
                        "Clique num item para ver a dica.",
                    )
                } else {
                    (
                        RichText::new("✔ Tudo em ordem neste PC.").strong().size(15.0).color(VERDE),
                        "Tudo verificado; rode \"Verificar de novo\" quando quiser conferir de novo.",
                    )
                };
                ui.label(msg.0);
                ui.add_space(2.0);
                let dica_selecionado = self.selecionado.as_deref().and_then(|id| r.primeiro(id));
                ui.label(
                    RichText::new(match dica_selecionado {
                        Some(res) if !res.dica.is_empty() => format!("{}: {}", res.nome, res.dica),
                        Some(res) => format!("{}: {} — sem dica; está em ordem.", res.nome, res.detalhe),
                        None => msg.1.to_string(),
                    })
                    .size(13.0)
                    .color(SUAVE),
                );
                ui.add_space(8.0);

                // caixa de detalhes (log) quando aberta
                if self.detalhes_aberto {
                    egui::Frame::new()
                        .fill(CARTAO)
                        .stroke(Stroke::new(1.0, BORDA))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.add(egui::Label::new(RichText::new(log_texto(r)).monospace().size(11.5).color(SUAVE)).wrap());
                            });
                        });
                    ui.add_space(6.0);
                }

                // cabeçalho da tabela
                let largura = ui.available_width();
                let colunas = [largura * 0.40, 150.0, largura * 0.60 - 150.0];
                egui::Frame::new()
                    .fill(CARTAO)
                    .stroke(Stroke::new(1.0, BORDA))
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        egui::Frame::new().fill(CARTAO_2).inner_margin(Margin::symmetric(0, 6)).show(ui, |ui| {
                            ui.set_min_size(Vec2::new(largura - 2.0, 24.0));
                            ui.horizontal(|ui| {
                                let titulos = ["Item", "Situação", "Detalhe"];
                                for (i, t) in titulos.iter().enumerate() {
                                    ui.allocate_ui(Vec2::new(colunas[i], 20.0), |ui| {
                                        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Center), |ui| {
                                            ui.label(RichText::new(*t).strong().size(12.0).color(SUAVE));
                                        });
                                    });
                                }
                            });
                        });
                        // linhas
                        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            let linhas = linhas(r);
                            for linha in linhas {
                                match linha {
                                    Linha::Categoria(nome) => {
                                        let aberta = !self.colapsados.contains(&nome);
                                        let (rect, resp) =
                                            ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
                                        ui.painter().rect_filled(rect, CornerRadius::ZERO, CARTAO_2);
                                        ui.put(
                                            Rect::from_min_size(Pos2::new(rect.left() + 12.0, rect.center().y), Vec2::new(14.0, 18.0)),
                                            egui::Label::new(
                                                RichText::new(if aberta { "▾" } else { "▸" }).size(11.0).color(SUAVE),
                                            ),
                                        );
                                        ui.put(
                                            Rect::from_min_size(Pos2::new(rect.left() + 30.0, rect.center().y), Vec2::new(rect.width() - 40.0, 18.0)),
                                            egui::Label::new(RichText::new(&nome).strong().size(13.0).color(SUAVE)),
                                        );
                                        if resp.clicked() {
                                            if aberta {
                                                self.colapsados.insert(nome.clone());
                                            } else {
                                                self.colapsados.remove(&nome);
                                            }
                                        }
                                    }
                                    Linha::Item(id) => {
                                        let Some(res) = r.primeiro(&id) else { continue };
                                        if self.colapsados.contains(&res.categoria) {
                                            continue;
                                        }
                                        let selecionado = self.selecionado.as_deref() == Some(id.as_str());
                                        let (rotulo, cor_sit) = situacao(res.nivel);
                                        let fundo = if selecionado { AZUL_ESCURO } else { CARTAO };
                                        let cores = [TEXTO, cor_sit, if selecionado { TEXTO } else { SUAVE }];
                                        if linha_tabela(ui, colunas, 30.0, fundo, [&res.nome, rotulo, &res.detalhe], cores) {
                                            self.selecionado = Some(id.clone());
                                        }
                                    }
                                }
                            }
                            ui.add_space(4.0);
                        });
                    });
            });
    }
}
