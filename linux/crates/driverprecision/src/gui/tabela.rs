//! O que a janela desenha à mão: cabeçalho e linhas da tabela, caixinha de seleção, textos que
//! cabem na coluna e os botões do tema.
//!
//! Nenhuma linha da tabela nem item do menu usa `Label`: um rótulo é um widget que também sente o
//! clique, e o clique valia só para o texto, não para a linha inteira. Aqui a linha é um único
//! retângulo clicável; o fundo é pintado antes (seleção, depois hover) e o texto vem por cima,
//! tudo pelo `Painter`.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};

use super::{APAGADO, AZUL, AZUL_ESCURO, CARTAO, CARTAO_2, SUAVE};

/// Largura da coluna das caixinhas.
pub(super) const LARGURA_CAIXA: f32 = 36.0;

/// O texto das colunas (cabeçalho e proporção de cada uma).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Grade {
    /// Os títulos do cabeçalho. `""` na primeira posição é a coluna das caixinhas.
    pub cabecalhos: &'static [&'static str],
    /// Quanto da largura que sobra cada coluna depois da caixinha ocupa (não precisa somar 1).
    pub pesos: &'static [f32],
}

impl Grade {
    fn tem_caixinha(&self) -> bool {
        self.cabecalhos.first() == Some(&"")
    }

    /// Onde cada coluna começa e quanto ocupa (`x` relativo à esquerda da tabela).
    fn colunas(&self, largura: f32) -> Vec<(f32, f32)> {
        let mut saida = Vec::with_capacity(self.cabecalhos.len());
        let fixa = if self.tem_caixinha() {
            LARGURA_CAIXA
        } else {
            0.0
        };
        let sobra = (largura - fixa).max(0.0);
        let total: f32 = self.pesos.iter().sum::<f32>().max(f32::MIN_POSITIVE);
        let mut x = 0.0;
        for (i, _) in self.cabecalhos.iter().enumerate() {
            let w = if i == 0 && self.tem_caixinha() {
                LARGURA_CAIXA
            } else {
                sobra * self.pesos.get(i).copied().unwrap_or(1.0) / total
            };
            saida.push((x, w));
            x += w;
        }
        saida
    }
}

/// O texto de uma célula e a cor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Celula {
    pub texto: String,
    pub cor: Color32,
}

impl Celula {
    pub(super) fn nova(texto: impl Into<String>, cor: Color32) -> Self {
        Celula {
            texto: texto.into(),
            cor,
        }
    }

    /// Célula vazia (a da coluna das caixinhas).
    pub(super) fn vazia() -> Self {
        Self::nova("", Color32::TRANSPARENT)
    }
}

/// O texto se ele cabe em `largura`; senão, o começo dele com "…" no fim (o egui não corta texto
/// por conta própria, e sem isto o texto de uma coluna invadiria a seguinte).
pub(super) fn texto_cortado(ui: &Ui, texto: &str, fonte: &FontId, largura: f32) -> String {
    let p = ui.painter();
    let mede = |t: &str| {
        p.layout_no_wrap(t.to_owned(), fonte.clone(), Color32::PLACEHOLDER)
            .size()
            .x
    };
    if largura <= 0.0 || mede(texto) <= largura {
        return texto.to_owned();
    }
    let chars: Vec<char> = texto.chars().collect();
    let (mut cabe, mut nao_cabe) = (0usize, chars.len()); // `cabe` cabe, `nao_cabe` não
    while nao_cabe - cabe > 1 {
        let meio = (cabe + nao_cabe) / 2;
        let candidato: String = chars[..meio].iter().collect::<String>() + "…";
        if mede(&candidato) <= largura {
            cabe = meio;
        } else {
            nao_cabe = meio;
        }
    }
    let mut saida: String = chars[..cabe]
        .iter()
        .collect::<String>()
        .trim_end()
        .to_owned();
    saida.push('…');
    saida
}

/// Um texto que ocupa exatamente `altura` (a tabela não salta quando o texto muda).
pub(super) fn rotulo_fixo(
    ui: &mut Ui,
    altura: f32,
    texto: &str,
    cor: Color32,
    tamanho: f32,
    quebrar: bool,
) -> Rect {
    let largura = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(largura, altura), Sense::hover());
    let layout = egui::Layout::left_to_right(Align::Center).with_main_wrap(quebrar);
    let mut filho = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    // o texto nunca vaza para a faixa de baixo
    filho.set_clip_rect(rect.intersect(ui.clip_rect()));
    let rotulo = egui::Label::new(RichText::new(texto).size(tamanho).color(cor));
    filho.add(if quebrar {
        rotulo.wrap()
    } else {
        rotulo.truncate()
    });
    rect
}

/// A linha do cabeçalho da tabela.
pub(super) fn cabecalho(ui: &mut Ui, grade: &Grade, largura: f32, altura: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(largura, altura), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, CARTAO_2);
    let fonte = FontId::proportional(12.0);
    for ((x, w), titulo) in grade.colunas(largura).into_iter().zip(grade.cabecalhos) {
        if titulo.is_empty() {
            continue;
        }
        let celula = celula_da(rect, x, w);
        let p = ui.painter().with_clip_rect(celula);
        let texto = texto_cortado(ui, titulo, &fonte, celula.width() - 24.0);
        p.text(
            Pos2::new(celula.left() + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            texto,
            fonte.clone(),
            SUAVE,
        );
    }
}

/// Uma linha de item. `caixinha` é `Some(marcado)` quando a linha tem caixinha. O fundo é pintado
/// antes do texto: selecionada em azul, e a que não está selecionada muda de cor sob o ponteiro.
/// Devolve o retângulo e a resposta do clique (vale para a linha inteira).
pub(super) fn linha(
    ui: &mut Ui,
    grade: &Grade,
    largura: f32,
    altura: f32,
    selecionada: bool,
    caixinha: Option<bool>,
    celulas: &[Celula],
) -> (Rect, egui::Response) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(largura, altura), Sense::click());
    let fundo = if selecionada { AZUL_ESCURO } else { CARTAO };
    let fundo = if !selecionada && resp.hovered() {
        CARTAO_2
    } else {
        fundo
    };
    ui.painter().rect_filled(rect, CornerRadius::ZERO, fundo);
    let fonte = FontId::proportional(13.0);
    for (i, ((x, w), celula)) in grade.colunas(largura).into_iter().zip(celulas).enumerate() {
        let limite = celula_da(rect, x, w);
        if i == 0 && grade.tem_caixinha() {
            if let Some(marcado) = caixinha {
                let p = ui.painter().with_clip_rect(limite);
                pinta_caixinha(&p, Pos2::new(limite.center().x, rect.center().y), marcado);
            }
            continue;
        }
        let p = ui.painter().with_clip_rect(limite);
        let texto = texto_cortado(ui, &celula.texto, &fonte, limite.width() - 24.0);
        p.text(
            Pos2::new(limite.left() + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            texto,
            fonte.clone(),
            celula.cor,
        );
    }
    (rect, resp)
}

/// O título de um grupo de linhas (não é clicável).
pub(super) fn categoria(ui: &mut Ui, largura: f32, texto: &str) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(largura, 26.0), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgb(0x1f, 0x24, 0x31),
    );
    let p = ui.painter().with_clip_rect(rect);
    let fonte = FontId::proportional(12.5);
    let texto = texto_cortado(ui, texto, &fonte, rect.width() - 24.0);
    p.text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        texto,
        fonte,
        SUAVE,
    );
    rect
}

/// A caixinha de seleção da primeira coluna.
fn pinta_caixinha(p: &egui::Painter, centro: Pos2, marcado: bool) {
    let r = Rect::from_center_size(centro, Vec2::splat(16.0));
    if marcado {
        p.rect_filled(r, 3, AZUL);
        p.text(
            Pos2::new(centro.x, centro.y - 0.5),
            Align2::CENTER_CENTER,
            "✔",
            FontId::proportional(11.0),
            Color32::WHITE,
        );
    } else {
        p.rect_stroke(
            r.shrink(0.5),
            3,
            Stroke::new(1.0, APAGADO),
            StrokeKind::Inside,
        );
    }
}

fn celula_da(rect: Rect, x: f32, w: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(rect.left() + x, rect.top()),
        Pos2::new(rect.left() + x + w, rect.bottom()),
    )
}

/// Botão do tema (fundo escuro, canto arredondado). Um botão desabilitado não devolve clique.
pub(super) fn botao(ui: &mut Ui, texto: &str, fundo: Color32, ativo: bool) -> egui::Response {
    let b =
        egui::Button::new(RichText::new(texto).color(if ativo { Color32::WHITE } else { APAGADO }))
            .fill(fundo)
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(110.0, 32.0))
            .small();
    ui.add_enabled(ativo, b)
}

/// Botão do tema com a largura fixa (a grade de reparos, um botão do tamanho do outro).
pub(super) fn botao_largura(
    ui: &mut Ui,
    texto: &str,
    largura: f32,
    fundo: Color32,
    ativo: bool,
) -> egui::Response {
    let b =
        egui::Button::new(RichText::new(texto).color(if ativo { Color32::WHITE } else { APAGADO }))
            .fill(fundo)
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(largura, 32.0))
            .small();
    ui.add_enabled(ativo, b)
}

/// Botão azul do tema (a ação principal da página).
pub(super) fn botao_azul(ui: &mut Ui, texto: &str, ativo: bool) -> egui::Response {
    let b = egui::Button::new(RichText::new(texto).strong().size(14.0).color(if ativo {
        Color32::WHITE
    } else {
        APAGADO
    }))
    .fill(if ativo { AZUL } else { CARTAO_2 })
    .corner_radius(CornerRadius::same(4))
    .min_size(Vec2::new(170.0, 34.0));
    ui.add_enabled(ativo, b)
}

/// Botão de texto (o da barra "Marcar todos"), que só é clicável no próprio texto.
pub(super) fn botao_de_texto(ui: &mut Ui, texto: &str, ativo: bool) -> egui::Response {
    ui.add_enabled(
        ativo,
        egui::Button::new(RichText::new(texto).size(12.5).color(if ativo {
            AZUL
        } else {
            APAGADO
        }))
        .frame(false),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}
