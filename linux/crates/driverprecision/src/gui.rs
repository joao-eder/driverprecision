//! A janela do DriverPrecision Linux: Saúde, Drivers e firmware, Jogos e Otimização.
//!
//! Mesma interface do app do Windows (`driverprecision_tema.py`): tema escuro, menu lateral com a
//! logo, tabela com cabeçalho e categorias expansíveis, msg colorida e botões na base. A leitura é
//! sempre livre; o que muda o sistema vai pelo `pkexec` (binário `driverprecision-priv`), que pede
//! a senha. As verificações rodam em threads e a janela só recebe os dados por canais.
//!
//! Os itens de Saúde e Otimização podem trazer uma [`Acao`] (reparo ou otimização que o app faz por
//! eles). A janela mostra o botão só para o item selecionado, explica o que será feito e só depois
//! de confirmado chama o helper. A janela nunca inventa comando: cada ação vira um dos verbetes da
//! lista fechada do helper (`dp_platform::linux::comando_privilegiado`).

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver};

use dp_core::{Acao, Nivel, Relatorio, Resultado};
use dp_platform::linux::{
    DadosDrivers, EstadoComponente, EstadoJogos, OtimizacaoLinux, SaudeLinux,
};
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

/// Caminho do binário privilegiado (instalado pelo .deb; a política de polkit trata dele).
const PRIV: &str = "/usr/bin/driverprecision-priv";

/// As páginas da janela, na ordem do menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pagina {
    Saude,
    Drivers,
    Jogos,
    Otimiza,
}

impl Pagina {
    fn titulo(self) -> &'static str {
        match self {
            Pagina::Saude => "Saúde do PC",
            Pagina::Drivers => "Drivers e firmware",
            Pagina::Jogos => "Jogos",
            Pagina::Otimiza => "Otimização",
        }
    }

    fn sub(self) -> &'static str {
        match self {
            Pagina::Saude => "Segurança, integridade do sistema, memória e rede numa olhada só. A verificação só lê; os reparos pedem a sua senha.",
            Pagina::Drivers => "Firmware pelo LVFS e drivers proprietários recomendados pelo Ubuntu. A leitura é livre; instalar e atualizar pedem a sua senha.",
            Pagina::Jogos => "O que falta para rodar jogos: Vulkan, GameMode, MangoHud, GameScope, Wine e Steam.",
            Pagina::Otimiza => "Tempo de boot, energia, inicialização e limpeza — tudo medido na sua máquina; o que o app aplica pede a sua senha.",
        }
    }

    fn carregando(self) -> &'static str {
        match self {
            Pagina::Saude => "Verificando segurança, disco, memória e rede (até 1 minuto)...",
            Pagina::Drivers => "Consultando o LVFS e o ubuntu-drivers (até 1 minuto)...",
            Pagina::Jogos => "Conferindo os componentes de jogos...",
            Pagina::Otimiza => "Medindo boot, energia e limpeza...",
        }
    }
}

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

/// O estado geral em duas linhas, como no Windows: msg forte colorida + texto de apoio.
fn msg_geral(r: &Relatorio) -> (String, Color32, String) {
    let problemas = r.contar(Nivel::Atencao);
    let avisos = r.contar(Nivel::Aviso);
    if problemas > 0 || avisos > 0 {
        let mut partes = Vec::new();
        if problemas > 0 {
            partes.push(format!("{problemas} problema(s)"));
        }
        if avisos > 0 {
            partes.push(format!("{avisos} ponto(s) de atenção"));
        }
        (
            format!(
                "{}. Clique em cada um para ver o que fazer.",
                partes.join(" e ")
            ),
            if problemas > 0 { VERMELHO } else { LARANJA },
            "Clique num item para ver a dica.".to_string(),
        )
    } else {
        (
            "✔ Tudo em ordem neste PC.".to_string(),
            VERDE,
            "Tudo verificado; rode \"Verificar de novo\" quando quiser conferir de novo."
                .to_string(),
        )
    }
}

/// A página Drivers como uma tabela: firmware pendente + dispositivos com driver recomendado.
fn tabela_drivers(d: &DadosDrivers) -> Relatorio {
    let mut res: Vec<Resultado> = Vec::new();
    for fw in &d.firmware {
        res.push(Resultado::novo(
            &format!("fw:{}", fw.dispositivo),
            &fw.dispositivo,
            "Firmware (LVFS)",
            Nivel::Aviso,
            format!("{} atualização(ões) disponíveis", fw.quantidade),
            "Use o botão \"Atualizar firmware\" (pede a sua senha; algumas só terminam ao reiniciar).",
        ));
    }
    for dd in &d.dispositivos {
        if dd.instalado {
            res.push(Resultado::novo(
                &format!("drv:{}", dd.modelo),
                &dd.modelo,
                "Drivers",
                Nivel::Ok,
                format!("{} instalado", dd.pacote),
                "",
            ));
        } else {
            res.push(Resultado::novo(
                &format!("drv:{}", dd.modelo),
                &dd.modelo,
                "Drivers",
                Nivel::Aviso,
                format!("driver recomendado: {} (não instalado)", dd.pacote),
                format!("Use o botão \"Instalar {}\" (pede a sua senha).", dd.pacote),
            ));
        }
    }
    if res.is_empty() {
        res.push(Resultado::novo(
            "nada",
            "Nada pendente",
            "Drivers e firmware",
            Nivel::Ok,
            "nenhuma atualização de firmware e nenhum driver proprietário recomendado pendente",
            "",
        ));
    }
    Relatorio::novo(res)
}

/// A página Jogos como uma tabela: um item por componente.
fn tabela_jogos(d: &EstadoJogos) -> Relatorio {
    let res = d
        .componentes
        .iter()
        .map(|c| {
            if c.instalado {
                Resultado::novo(
                    &format!("jg:{}", c.nome),
                    c.nome,
                    "Componentes",
                    Nivel::Ok,
                    "instalado",
                    "",
                )
            } else {
                Resultado::novo(
                    &format!("jg:{}", c.nome),
                    c.nome,
                    "Componentes",
                    Nivel::Info,
                    format!("não instalado ({})", c.pacote),
                    format!("Use o botão \"Instalar {}\" (pede a sua senha).", c.pacote),
                )
            }
        })
        .collect();
    Relatorio::novo(res)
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
        Box::new(|cc| Ok(Box::new(Janela::nova(cc)))),
    )
}

/// Um item do menu lateral.
struct ItemMenu {
    titulo: &'static str,
    descricao: &'static str,
    pagina: Pagina,
}

const ITENS_MENU: &[ItemMenu] = &[
    ItemMenu {
        titulo: "Saúde do PC",
        descricao: "Segurança, rede e hardware",
        pagina: Pagina::Saude,
    },
    ItemMenu {
        titulo: "Drivers e firmware",
        descricao: "LVFS e drivers do Ubuntu",
        pagina: Pagina::Drivers,
    },
    ItemMenu {
        titulo: "Jogos",
        descricao: "Vulkan, GameMode e mais",
        pagina: Pagina::Jogos,
    },
    ItemMenu {
        titulo: "Otimização",
        descricao: "Boot, energia e limpeza",
        pagina: Pagina::Otimiza,
    },
];

/// Relatório de uma página que carrega por canal (Saúde e Otimização).
struct Carrega {
    rx: Receiver<Relatorio>,
    relatorio: Option<Relatorio>,
    rodando: bool,
}

/// A janela inteira.
struct Janela {
    logo: egui::TextureHandle,
    atual: Pagina,
    saude: Carrega,
    otimiza: Carrega,
    drivers: Option<DadosDrivers>,
    rx_drivers: Receiver<DadosDrivers>,
    drivers_rodando: bool,
    jogos: Option<EstadoJogos>,
    rx_jogos: Receiver<EstadoJogos>,
    jogos_rodando: bool,
    selecionado: Option<String>,
    detalhes_aberto: bool,
    colapsados: HashSet<String>,
    /// Ação via pkexec em andamento (o canal traz (ok, mensagem)).
    rx_acao: Option<Receiver<(bool, String)>>,
    resultado_acao: Option<(bool, String)>,
    /// Ação esperando a pessoa confirmar (o diálogo fica aberto até continuar ou cancelar).
    confirmacao: Option<Acao>,
}

/// Decisão do diálogo de confirmação: `clicou` é `None` (nenhum botão), `Some(false)` (Cancelar)
/// ou `Some(true)` (Continuar). Devolve (a confirmação que segue aberta, a ação a executar).
fn decidir_confirmacao(aberta: Option<Acao>, clicou: Option<bool>) -> (Option<Acao>, Option<Acao>) {
    match (aberta, clicou) {
        (Some(acao), Some(true)) => (None, Some(acao)),
        (Some(_), Some(false)) => (None, None),
        (segue, _) => (segue, None),
    }
}

impl Janela {
    fn nova(cc: &eframe::CreationContext<'_>) -> Self {
        let mut vis = egui::Visuals::dark();
        vis.panel_fill = FUNDO;
        vis.window_fill = CARTAO;
        vis.faint_bg_color = CARTAO;
        vis.extreme_bg_color = FUNDO;
        vis.selection.bg_fill = AZUL_ESCURO;
        vis.selection.stroke = Stroke::new(1.0, AZUL);
        cc.egui_ctx.set_visuals(vis);

        let mut j = Janela {
            logo: textura_logo(&cc.egui_ctx),
            atual: Pagina::Saude,
            saude: Carrega {
                rx: mpsc::channel().1,
                relatorio: None,
                rodando: false,
            },
            otimiza: Carrega {
                rx: mpsc::channel().1,
                relatorio: None,
                rodando: false,
            },
            drivers: None,
            rx_drivers: mpsc::channel().1,
            drivers_rodando: false,
            jogos: None,
            rx_jogos: mpsc::channel().1,
            jogos_rodando: false,
            selecionado: None,
            detalhes_aberto: false,
            colapsados: HashSet::new(),
            rx_acao: None,
            resultado_acao: None,
            confirmacao: None,
        };
        j.carregar(Pagina::Saude);
        j
    }

    /// Dispara a leitura da página (em threads; a janela recebe por canal).
    fn carregar(&mut self, pagina: Pagina) {
        self.selecionado = None;
        match pagina {
            Pagina::Saude => {
                let (tx, rx) = mpsc::channel();
                self.saude = Carrega {
                    rx,
                    relatorio: None,
                    rodando: true,
                };
                std::thread::spawn(move || {
                    let _ = tx.send(SaudeLinux::nova(FonteReal).relatorio());
                });
            }
            Pagina::Otimiza => {
                let (tx, rx) = mpsc::channel();
                self.otimiza = Carrega {
                    rx,
                    relatorio: None,
                    rodando: true,
                };
                std::thread::spawn(move || {
                    let _ = tx.send(OtimizacaoLinux::nova(FonteReal).relatorio());
                });
            }
            Pagina::Drivers => {
                let (tx, rx) = mpsc::channel();
                self.rx_drivers = rx;
                self.drivers = None;
                self.drivers_rodando = true;
                std::thread::spawn(move || {
                    let _ = tx.send(DadosDrivers::coletar(&FonteReal));
                });
            }
            Pagina::Jogos => {
                let (tx, rx) = mpsc::channel();
                self.rx_jogos = rx;
                self.jogos = None;
                self.jogos_rodando = true;
                std::thread::spawn(move || {
                    let _ = tx.send(EstadoJogos::coletar(&FonteReal));
                });
            }
        }
    }

    /// Ação privilegiada via pkexec (o polkit pede a senha do usuário). `feito` é a mensagem
    /// mostrada quando termina bem.
    fn executar(&mut self, args: &[&str], feito: &str) {
        // duas ações ao mesmo tempo, ou com um diálogo de confirmação aberto, não
        if self.rx_acao.is_some() || self.confirmacao.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx_acao = Some(rx);
        self.resultado_acao = None;
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let feito = feito.to_string();
        std::thread::spawn(move || {
            let saida = std::process::Command::new("pkexec")
                .arg(PRIV)
                .args(&args)
                .output();
            let (ok, msg) = match saida {
                Ok(o) if o.status.success() => (true, feito),
                Ok(o) => {
                    let erro = String::from_utf8_lossy(&o.stderr);
                    if erro.contains("dismissed")
                        || erro.contains("canceled")
                        || erro.contains("cancelled")
                    {
                        (false, "Ação cancelada por você".to_string())
                    } else {
                        let ultima = erro.trim().lines().last().unwrap_or("").to_string();
                        (
                            false,
                            format!(
                                "Ação falhou (código {}): {}",
                                o.status.code().unwrap_or(-1),
                                ultima
                            ),
                        )
                    }
                }
                Err(e) => (false, format!("Ação não conseguiu rodar o pkexec ({e})")),
            };
            let _ = tx.send((ok, msg));
        });
    }

    /// O relatório mostrado na tabela da página atual, se já carregou.
    fn tabela(&self) -> Option<Relatorio> {
        match self.atual {
            Pagina::Saude => self.saude.relatorio.clone(),
            Pagina::Otimiza => self.otimiza.relatorio.clone(),
            Pagina::Drivers => self.drivers.as_ref().map(tabela_drivers),
            Pagina::Jogos => self.jogos.as_ref().map(tabela_jogos),
        }
    }

    fn rodando(&self) -> bool {
        match self.atual {
            Pagina::Saude => self.saude.rodando && self.saude.relatorio.is_none(),
            Pagina::Otimiza => self.otimiza.rodando && self.otimiza.relatorio.is_none(),
            Pagina::Drivers => self.drivers_rodando && self.drivers.is_none(),
            Pagina::Jogos => self.jogos_rodando && self.jogos.is_none(),
        }
    }

    /// Recarrega a página atual (depois de "Verificar de novo" ou de uma ação bem-sucedida).
    fn recarregar(&mut self) {
        self.carregar(self.atual);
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

/// Botão azul primário ("Verificar de novo").
fn botao_azul(ui: &mut Ui, texto: &str, ativo: bool) -> bool {
    let b = egui::Button::new(RichText::new(texto).strong().size(14.0).color(if ativo {
        Color32::WHITE
    } else {
        APAGADO
    }))
    .fill(if ativo { AZUL } else { CARTAO_2 })
    .corner_radius(CornerRadius::same(4))
    .min_size(Vec2::new(170.0, 34.0));
    ui.add_enabled(ativo, b).clicked()
}

/// Item do menu lateral: barra azul na borda esquerda quando ativo, fundo no ativo/hover.
fn item_menu(ui: &mut Ui, item: &ItemMenu, atual: Pagina) -> bool {
    let ativo = item.pagina == atual;
    let borda_esq = ui.min_rect().left();
    let (rect, resp) = ui.allocate_exact_size([ui.available_width(), 48.0].into(), Sense::click());
    let clicado = resp.clicked();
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
    clicado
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

impl eframe::App for Janela {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        // canais: relatórios, dados e ações
        if let Ok(r) = self.saude.rx.try_recv() {
            self.saude.relatorio = Some(r);
            self.saude.rodando = false;
        }
        if let Ok(r) = self.otimiza.rx.try_recv() {
            self.otimiza.relatorio = Some(r);
            self.otimiza.rodando = false;
        }
        if let Ok(d) = self.rx_drivers.try_recv() {
            self.drivers = Some(d);
            self.drivers_rodando = false;
        }
        if let Ok(d) = self.rx_jogos.try_recv() {
            self.jogos = Some(d);
            self.jogos_rodando = false;
        }
        if let Some(rx) = &self.rx_acao {
            if let Ok((ok, msg)) = rx.try_recv() {
                self.rx_acao = None;
                self.resultado_acao = Some((ok, msg));
                if ok {
                    self.recarregar();
                }
            }
        }

        let rodando = self.rodando();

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
                    if item_menu(ui, item, self.atual) && self.atual != item.pagina {
                        self.atual = item.pagina;
                        self.resultado_acao = None;
                        self.confirmacao = None;
                        self.detalhes_aberto = false;
                        if self.tabela().is_none() && !self.rodando() {
                            self.carregar(item.pagina);
                        }
                    }
                    ui.add_space(2.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(if self.rx_acao.is_some() {
                                    "● Executando com sua senha…"
                                } else {
                                    "● Leitura livre · ações pedem senha"
                                })
                                .size(11.0)
                                .color(
                                    if self.rx_acao.is_some() {
                                        LARANJA
                                    } else {
                                        VERDE
                                    },
                                ),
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

        // ---------------------------------------------------------------- base: Detalhes | Desfazer | Verificar de novo
        let acao_em_andamento = self.rx_acao.is_some();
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
                    if botao(
                        ui,
                        "Desfazer",
                        CARTAO_2,
                        !acao_em_andamento && self.confirmacao.is_none(),
                    ) {
                        self.executar(&["desfazer"], "Ação desfeita");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if botao_azul(ui, "Verificar de novo", !rodando) {
                            self.recarregar();
                        }
                    });
                });
            });

        // ---------------------------------------------------------------- página
        egui::CentralPanel::default()
            .frame(Frame::new().fill(FUNDO).inner_margin(Margin {
                left: 28,
                right: 28,
                top: 24,
                bottom: 4,
            }))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.atual.titulo())
                        .strong()
                        .size(28.0)
                        .color(TEXTO),
                );
                ui.label(RichText::new(self.atual.sub()).size(13.0).color(SUAVE));
                ui.add_space(8.0);

                if rodando {
                    ui.label(
                        RichText::new(self.atual.carregando())
                            .size(14.0)
                            .color(TEXTO),
                    );
                    ui.add(
                        egui::ProgressBar::new(0.0)
                            .animate(true)
                            .desired_height(6.0)
                            .fill(AZUL),
                    );
                    return;
                }

                // resultado da última ação, se houver
                if let Some((ok, msg)) = &self.resultado_acao {
                    ui.label(
                        RichText::new(if *ok {
                            format!("✔ {msg}.")
                        } else {
                            format!("⚠ {msg}.")
                        })
                        .strong()
                        .size(13.0)
                        .color(if *ok { VERDE } else { LARANJA }),
                    );
                    ui.add_space(2.0);
                }

                let Some(r) = self.tabela() else {
                    ui.label(
                        RichText::new("Não consegui ler os dados desta página.")
                            .size(14.0)
                            .color(LARANJA),
                    );
                    return;
                };

                // msg de estado geral, como no Windows
                let (texto, cor, apoio) = msg_geral(&r);
                ui.label(RichText::new(texto).strong().size(15.0).color(cor));
                ui.add_space(2.0);
                let dica_selecionado = self.selecionado.as_deref().and_then(|id| r.primeiro(id));
                ui.label(
                    RichText::new(match dica_selecionado {
                        Some(res) if !res.dica.is_empty() => format!("{}: {}", res.nome, res.dica),
                        Some(res) => format!("{}: {} — em ordem.", res.nome, res.detalhe),
                        None => apoio,
                    })
                    .size(13.0)
                    .color(SUAVE),
                );
                ui.add_space(6.0);

                // botões de ação da página (à direita)
                let acao_em_andamento = self.rx_acao.is_some();
                ui.horizontal(|ui| {
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| match self.atual {
                            Pagina::Drivers => {
                                let tem_firmware = self
                                    .drivers
                                    .as_ref()
                                    .is_some_and(|d| !d.firmware.is_empty());
                                if botao_azul(
                                    ui,
                                    "Atualizar firmware",
                                    tem_firmware && !acao_em_andamento,
                                ) {
                                    self.executar(&["firmware"], "Ação concluída");
                                }
                                if let Some(pkg) = self.pkg_selecionado() {
                                    if botao_azul(
                                        ui,
                                        &format!("Instalar {pkg}"),
                                        !acao_em_andamento,
                                    ) {
                                        self.executar(
                                            &["instalar", pkg.as_str()],
                                            "Ação concluída",
                                        );
                                    }
                                }
                            }
                            Pagina::Jogos => {
                                if let Some(pkg) = self.pkg_selecionado() {
                                    if botao_azul(
                                        ui,
                                        &format!("Instalar {pkg}"),
                                        !acao_em_andamento,
                                    ) {
                                        self.executar(
                                            &["instalar", pkg.as_str()],
                                            "Ação concluída",
                                        );
                                    }
                                }
                            }
                            Pagina::Saude | Pagina::Otimiza => {
                                // reparo/otimização do item selecionado: primeiro confirma
                                if let Some(acao) = self.acao_selecionada() {
                                    if botao_azul(ui, &acao.rotulo(), !acao_em_andamento) {
                                        self.confirmacao = Some(acao);
                                    }
                                }
                            }
                        },
                    );
                });

                // caixa de detalhes (log) quando aberta
                if self.detalhes_aberto {
                    egui::Frame::new()
                        .fill(CARTAO)
                        .stroke(Stroke::new(1.0, BORDA))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(160.0)
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(log_texto(&r))
                                                .monospace()
                                                .size(11.5)
                                                .color(SUAVE),
                                        )
                                        .wrap(),
                                    );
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
                        egui::Frame::new()
                            .fill(CARTAO_2)
                            .inner_margin(Margin::symmetric(0, 6))
                            .show(ui, |ui| {
                                ui.set_min_size(Vec2::new(largura - 2.0, 24.0));
                                ui.horizontal(|ui| {
                                    let titulos = ["Item", "Situação", "Detalhe"];
                                    for (i, t) in titulos.iter().enumerate() {
                                        ui.allocate_ui(Vec2::new(colunas[i], 20.0), |ui| {
                                            ui.with_layout(
                                                egui::Layout::top_down_justified(
                                                    egui::Align::Center,
                                                ),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(*t)
                                                            .strong()
                                                            .size(12.0)
                                                            .color(SUAVE),
                                                    );
                                                },
                                            );
                                        });
                                    }
                                });
                            });
                        // linhas
                        egui::ScrollArea::vertical()
                            .auto_shrink([false; 2])
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                for linha in linhas(&r) {
                                    match linha {
                                        Linha::Categoria(nome) => {
                                            let aberta = !self.colapsados.contains(&nome);
                                            let (rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(ui.available_width(), 26.0),
                                                Sense::click(),
                                            );
                                            ui.painter().rect_filled(
                                                rect,
                                                CornerRadius::ZERO,
                                                CARTAO_2,
                                            );
                                            ui.put(
                                                Rect::from_min_size(
                                                    Pos2::new(rect.left() + 12.0, rect.center().y),
                                                    Vec2::new(14.0, 18.0),
                                                ),
                                                egui::Label::new(
                                                    RichText::new(if aberta {
                                                        "▾"
                                                    } else {
                                                        "▸"
                                                    })
                                                    .size(11.0)
                                                    .color(SUAVE),
                                                ),
                                            );
                                            ui.put(
                                                Rect::from_min_size(
                                                    Pos2::new(rect.left() + 30.0, rect.center().y),
                                                    Vec2::new(rect.width() - 40.0, 18.0),
                                                ),
                                                egui::Label::new(
                                                    RichText::new(&nome)
                                                        .strong()
                                                        .size(13.0)
                                                        .color(SUAVE),
                                                ),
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
                                            let selecionado =
                                                self.selecionado.as_deref() == Some(id.as_str());
                                            let (rotulo, cor_sit) = situacao(res.nivel);
                                            let fundo =
                                                if selecionado { AZUL_ESCURO } else { CARTAO };
                                            let cores = [
                                                TEXTO,
                                                cor_sit,
                                                if selecionado { TEXTO } else { SUAVE },
                                            ];
                                            if linha_tabela(
                                                ui,
                                                colunas,
                                                30.0,
                                                fundo,
                                                [&res.nome, rotulo, &res.detalhe],
                                                cores,
                                            ) {
                                                self.selecionado = Some(id.clone());
                                            }
                                        }
                                    }
                                }
                                ui.add_space(4.0);
                            });
                    });
            });

        // ---------------------------------------------------------------- confirmação
        // Nenhuma ação de Saúde/Otimização roda sem a pessoa ler o que será feito e confirmar.
        let mut clicou = None;
        if let Some(acao) = self.confirmacao {
            egui::Window::new("Confirmar ação")
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .collapsible(false)
                .resizable(false)
                .default_width(460.0)
                .frame(
                    Frame::new()
                        .fill(CARTAO)
                        .stroke(Stroke::new(1.0, BORDA))
                        .inner_margin(Margin::symmetric(20, 16)),
                )
                .show(ui, |ui| {
                    ui.set_max_width(440.0);
                    ui.label(
                        RichText::new(acao.rotulo())
                            .strong()
                            .size(15.0)
                            .color(TEXTO),
                    );
                    ui.add_space(6.0);
                    ui.label(RichText::new(acao.confirmacao()).size(13.0).color(TEXTO));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("O sistema vai pedir a sua senha.")
                            .size(12.0)
                            .color(SUAVE),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if botao(ui, "Cancelar", CARTAO_2, true) {
                            clicou = Some(false);
                        }
                        if botao_azul(ui, "Continuar", true) {
                            clicou = Some(true);
                        }
                    });
                });
        }
        let (segue, executar) = decidir_confirmacao(self.confirmacao.take(), clicou);
        self.confirmacao = segue;
        if let Some(acao) = executar {
            let args = dp_platform::linux::comando_privilegiado(acao);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            self.executar(&args, &acao.feito());
        }
    }
}

impl Janela {
    /// A ação (reparo ou otimização) do item selecionado em Saúde ou Otimização, se ele tem uma.
    fn acao_selecionada(&self) -> Option<Acao> {
        let id = self.selecionado.as_deref()?;
        match self.atual {
            Pagina::Saude | Pagina::Otimiza => self.tabela()?.primeiro(id)?.acao,
            _ => None,
        }
    }

    /// O pacote instalável do item selecionado, se a página e o item têm ação (drv:/jg:).
    fn pkg_selecionado(&self) -> Option<String> {
        let id = self.selecionado.as_deref()?;
        match self.atual {
            Pagina::Drivers => {
                let modelo = id.strip_prefix("drv:")?;
                let d = self.drivers.as_ref()?;
                let dd = d.dispositivos.iter().find(|dd| dd.modelo == modelo)?;
                (!dd.instalado).then(|| dd.pacote.clone())
            }
            Pagina::Jogos => {
                let nome = id.strip_prefix("jg:")?;
                let j = self.jogos.as_ref()?;
                let c: &EstadoComponente = j.componentes.iter().find(|c| c.nome == nome)?;
                (!c.instalado).then(|| c.pacote.to_string())
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nenhuma_acao_roda_sem_confirmar() {
        let abrir = Some(Acao::LimparDns);
        // diálogo recém-aberto: nada roda
        assert_eq!(decidir_confirmacao(abrir, None), (abrir, None));
        // cancelar fecha e não roda nada
        assert_eq!(decidir_confirmacao(abrir, Some(false)), (None, None));
        // só o "Continuar" devolve a ação para executar
        assert_eq!(
            decidir_confirmacao(abrir, Some(true)),
            (None, Some(Acao::LimparDns))
        );
        assert_eq!(decidir_confirmacao(None, Some(true)), (None, None));
    }

    #[test]
    fn toda_acao_do_item_vira_verbete_do_helper() {
        // cada ação que Saúde/Otimização podem trazer tem botão, explicação e verbete do helper
        for acao in [
            Acao::Swappiness(10),
            Acao::Trim,
            Acao::LimparCachePacotes,
            Acao::LimparDns,
            Acao::LimparTemporarios,
            Acao::DestravarImpressao,
        ] {
            assert!(!acao.rotulo().is_empty());
            assert!(acao.confirmacao().len() > 40, "explicação curta demais");
            assert!(!acao.feito().is_empty());
            let args = dp_platform::linux::comando_privilegiado(acao);
            assert!(!args.is_empty() && !args[0].starts_with('-'));
        }
    }
}
