//! A janela do DriverPrecision para Linux: Drivers e firmware, Jogos, Otimização e Saúde do PC.
//!
//! Mesmo comportamento do app do Windows (`driverprecision_gui.py` e `driverprecision_abas.py`):
//! abre em Drivers, menu lateral, tabela com cabeçalho e caixinha de seleção (clicar em qualquer
//! ponto da linha marca ou desmarca e mostra a descrição embaixo), "Marcar todos / Desmarcar
//! todos", mensagem de estado em cima, botões de ação fixos na base e "Detalhes" numa janela à
//! parte. O que está pendente já vem marcado; na Otimização, vêm marcados os recomendados.
//!
//! A leitura é sempre livre e roda em threads; a janela só recebe os dados por canais. O que muda
//! o sistema tem dois caminhos:
//!
//! - **com senha**: o binário privilegiado (`driverprecision-priv`), chamado por `pkexec`. A janela
//!   nunca inventa comando: cada pedido vira um dos verbetes da lista fechada do helper. Vários
//!   ajustes marcados vão numa chamada só (verbete `lote`), para o polkit pedir a senha uma vez. A
//!   saída do helper aparece linha a linha na janela "Detalhes".
//! - **sem senha**: os ajustes que são preferências da própria sessão do usuário
//!   ([`dp_platform::linux::aplicar_usuario`]), com o valor original guardado antes de gravar.
//!
//! Nada roda antes de a pessoa ler o que será feito e clicar em "Continuar". A etapa com senha vem
//! primeiro: se a senha é cancelada, nada mais é tentado.
//!
//! Este arquivo guarda o estado da janela e o desenho. Os pedidos (o que cada botão faz) estão em
//! [`pedidos`] e são funções puras; as threads em [`threads`]; o que é pintado à mão em
//! [`tabela`].

mod pedidos;
mod tabela;
mod threads;

use std::collections::{HashMap, HashSet, VecDeque};

use std::sync::mpsc::{self, Receiver};

use dp_core::{resumo_ajustes, Acao, EstadoAjuste, Nivel, Relatorio, Resultado, Risco};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Margin, Pos2, Rect, RichText,
    Sense, Stroke, Ui, Vec2,
};

use pedidos::{
    chave_driver, chave_firmware, chave_jogo, contagem, pedido, pre_marcados, Confirmacao, Dados,
    Etapa, Pedido,
};
use tabela::{botao, botao_azul, botao_de_texto, botao_largura, rotulo_fixo, Celula, Grade};
use threads::{lancar_real, Fim, Lancador, LinhaLog, Trabalho};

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
const ALTURA_REPAROS: f32 = 66.0;

/// Logo do app (a mesma do Windows), embutida no binário.
const LOGO_PNG: &[u8] = include_bytes!("../../../../../assets/logo_88.png");

/// As páginas, na ordem do menu (o Windows abre em Drivers; aqui também).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Pagina {
    Drivers,
    Jogos,
    Otimiza,
    Saude,
}

const ORDEM: [Pagina; 4] = [
    Pagina::Drivers,
    Pagina::Jogos,
    Pagina::Otimiza,
    Pagina::Saude,
];

impl Pagina {
    fn indice(self) -> usize {
        ORDEM.iter().position(|p| *p == self).unwrap_or(0)
    }

    /// Chave estável (identificadores dos retângulos e da rolagem).
    fn chave(self) -> &'static str {
        match self {
            Pagina::Drivers => "drivers",
            Pagina::Jogos => "jogos",
            Pagina::Otimiza => "otimiza",
            Pagina::Saude => "saude",
        }
    }

    /// O nome no menu lateral e a descrição pequena embaixo dele.
    fn menu(self) -> (&'static str, &'static str) {
        match self {
            Pagina::Drivers => ("Drivers e firmware", "Drivers do Ubuntu e LVFS"),
            Pagina::Jogos => ("Jogos", "Vulkan, GameMode e mais"),
            Pagina::Otimiza => ("Otimização", "Energia, SSD e limpeza"),
            Pagina::Saude => ("Saúde do PC", "Segurança e reparos"),
        }
    }

    fn titulo(self) -> &'static str {
        match self {
            Pagina::Drivers => "Drivers e firmware",
            Pagina::Jogos => "Pronto para jogar?",
            Pagina::Otimiza => "Otimização avançada",
            Pagina::Saude => "Saúde do PC",
        }
    }

    fn sub(self) -> &'static str {
        match self {
            Pagina::Drivers => "Drivers recomendados pelo Ubuntu para o seu computador e atualizações de firmware (BIOS, SSD). O que está pendente já vem marcado; instalar pede a sua senha.",
            Pagina::Jogos => "Verifica os componentes que os jogos precisam para abrir — independe da placa de vídeo. Sem eles aparecem erros como \"MSVCP140.dll não encontrado\" ou o jogo simplesmente fecha.",
            Pagina::Otimiza => "Ajustes medidos na sua máquina. Os recomendados que ainda não estão ativos já vêm marcados. Os do sistema pedem a sua senha; os da sua sessão, não. Tudo pode ser desfeito.",
            Pagina::Saude => "Segurança, integridade do sistema, memória e rede numa olhada só. A verificação só lê; nada é alterado até você clicar num reparo.",
        }
    }

    fn carregando(self) -> &'static str {
        match self {
            Pagina::Drivers => "Consultando o ubuntu-drivers e o LVFS (pode levar até 1 minuto)…",
            Pagina::Jogos => "Conferindo os componentes de jogos…",
            Pagina::Otimiza => "Medindo os ajustes na sua máquina…",
            Pagina::Saude => {
                "Verificando segurança, disco, memória e rede (pode levar até 1 minuto)…"
            }
        }
    }

    /// O que a descrição diz quando nenhuma linha está selecionada.
    fn dica(self) -> &'static str {
        match self {
            Pagina::Drivers => "Clique numa linha para marcar ou desmarcar e ver o detalhe. O que está pendente já vem marcado; \"Instalar\" e \"Atualizar firmware\" pedem a sua senha.",
            Pagina::Jogos => "Clique numa linha para marcar ou desmarcar e ver o que o componente faz. O que falta (e é essencial) já vem marcado.",
            Pagina::Otimiza => "Clique num ajuste para marcar ou desmarcar e ver o que ele faz. Antes de aplicar, o app mostra a lista e pede a senha só para os do sistema.",
            Pagina::Saude => "Clique num item para ver a dica. Passe o mouse num reparo para ver o que ele faz.",
        }
    }

    /// Se a página tem caixinhas de seleção (Saúde só informa e oferece reparos).
    fn tem_caixinha(self) -> bool {
        self != Pagina::Saude
    }
}

/// As colunas de cada tabela.
const GRADE_DRIVERS: Grade = Grade {
    cabecalhos: &["", "Peça", "Versão atual", "Nova versão", "Driver de"],
    pesos: &[0.0, 34.0, 18.0, 20.0, 18.0],
};
const GRADE_JOGOS: Grade = Grade {
    cabecalhos: &["", "Componente", "Situação", "Detalhe"],
    pesos: &[0.0, 44.0, 18.0, 30.0],
};
const GRADE_OTIMIZA: Grade = Grade {
    cabecalhos: &["", "Ajuste", "Risco", "Estado atual"],
    pesos: &[0.0, 46.0, 10.0, 36.0],
};
const GRADE_SAUDE: Grade = Grade {
    cabecalhos: &["Item", "Situação", "Detalhe"],
    pesos: &[40.0, 17.0, 35.0],
};

/// As colunas da tabela de uma página, antes de ela ser lida.
fn grade_da(pagina: Pagina) -> &'static Grade {
    match pagina {
        Pagina::Drivers => &GRADE_DRIVERS,
        Pagina::Jogos => &GRADE_JOGOS,
        Pagina::Otimiza => &GRADE_OTIMIZA,
        Pagina::Saude => &GRADE_SAUDE,
    }
}

/// Os reparos da Saúde, na grade fixa abaixo da tabela (na ordem do Windows).
const REPAROS: [Acao; 3] = [
    Acao::LimparDns,
    Acao::DestravarImpressao,
    Acao::LimparTemporarios,
];

/// Rótulo e cor da coluna "Situação" da Saúde (os mesmos do Windows).
fn situacao(nivel: Nivel) -> (&'static str, Color32) {
    match nivel {
        Nivel::Ok => ("✔ OK", TEXTO),
        Nivel::Aviso => ("⚠ Atenção", LARANJA),
        Nivel::Atencao => ("✖ Problema", VERMELHO),
        Nivel::Info => ("ℹ Informação", SUAVE),
        Nivel::Inaplicavel => ("– Não se aplica", APAGADO),
    }
}

/// Ordem de gravidade na tabela da Saúde (a do Windows: problema primeiro).
fn peso(nivel: Nivel) -> u8 {
    match nivel {
        Nivel::Atencao => 0,
        Nivel::Aviso => 1,
        Nivel::Info => 2,
        Nivel::Ok => 3,
        Nivel::Inaplicavel => 4,
    }
}

/// Uma linha da tabela da Saúde: título de categoria ou item.
enum LinhaDoRelatorio {
    Categoria(String),
    Item(String),
}

/// A tabela da Saúde como no Windows: grupos ordenados pelo pior status, itens pela gravidade.
fn linhas_do_relatorio(r: &Relatorio) -> Vec<LinhaDoRelatorio> {
    let mut pior: HashMap<&str, u8> = HashMap::new();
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
        saida.push(LinhaDoRelatorio::Categoria((*categoria).to_string()));
        let mut itens: Vec<&Resultado> = r
            .resultados
            .iter()
            .filter(|res| res.categoria == *categoria)
            .collect();
        itens.sort_by_key(|res| peso(res.nivel));
        for res in itens {
            saida.push(LinhaDoRelatorio::Item(res.id.clone()));
        }
    }
    saida
}

/// A mensagem de estado da Saúde (os mesmos textos do Windows) e a cor.
fn msg_saude(r: &Relatorio) -> (String, Color32) {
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
        )
    } else {
        ("✔ Tudo em ordem neste PC.".to_string(), VERDE)
    }
}

/// As linhas de um relatório (as mesmas da linha de comando) para a janela "Detalhes".
fn log_do_relatorio(r: &Relatorio) -> Vec<LinhaLog> {
    let mut saida = Vec::new();
    for res in &r.resultados {
        saida.push(LinhaLog::texto(format!(
            "[{:>2}] {}",
            res.nivel.simbolo(),
            res.nome
        )));
        saida.push(LinhaLog::texto(format!("       {}", res.detalhe)));
        if !res.dica.is_empty() {
            saida.push(LinhaLog::texto(format!("      → {}", res.dica)));
        }
    }
    saida
}

/// O que a janela "Detalhes" mostra quando a página é lida.
fn log_da_pagina(dados: &Dados) -> VecDeque<LinhaLog> {
    let linhas: Vec<LinhaLog> = match dados {
        Dados::Saude(r) => log_do_relatorio(r),
        Dados::Drivers(d) => d.resumo().lines().map(LinhaLog::texto).collect(),
        Dados::Jogos(j) => j
            .componentes
            .iter()
            .map(|c| {
                LinhaLog::texto(format!(
                    "{}: {} (pacote {})\n       {}",
                    c.nome,
                    if c.instalado {
                        "instalado"
                    } else if c.essencial {
                        "falta"
                    } else {
                        "não instalado (opcional)"
                    },
                    c.pacote,
                    c.desc
                ))
            })
            .collect(),
        Dados::Otimiza(p, s) => {
            let mut saida = vec![LinhaLog::texto(resumo_ajustes(&p.ajustes))];
            for i in &p.ajustes {
                saida.push(LinhaLog::texto(format!(
                    "{}  {} — {}",
                    i.estado.rotulo(),
                    i.ajuste.nome(),
                    i.atual
                )));
            }
            if let Some(erro) = &s.erro {
                saida.push(LinhaLog::erro(format!(
                    "registro dos ajustes da sessão: {erro}"
                )));
            }
            saida.extend(log_do_relatorio(&p.informacoes));
            saida
        }
    };
    linhas.into_iter().collect()
}

/// Cor do estado de um ajuste na coluna "Estado atual".
fn cor_do_estado(estado: EstadoAjuste) -> Color32 {
    match estado {
        EstadoAjuste::Ativo => VERDE,
        EstadoAjuste::Padrao => TEXTO,
        EstadoAjuste::Parcial => LARANJA,
        EstadoAjuste::Inaplicavel => APAGADO,
    }
}

// ---------------------------------------------------------------- o que a tabela mostra

/// Uma linha da tabela como ela é desenhada (já com os textos prontos).
enum LinhaTela {
    Categoria(String),
    Item {
        chave: String,
        celulas: Vec<Celula>,
        /// Se a linha tem caixinha.
        caixinha: bool,
        /// O que a descrição mostra quando a linha está selecionada.
        descricao: String,
    },
}

struct Tela {
    grade: &'static Grade,
    linhas: Vec<LinhaTela>,
}

fn item(chave: String, caixinha: bool, celulas: Vec<Celula>, descricao: String) -> LinhaTela {
    LinhaTela::Item {
        chave,
        celulas,
        caixinha,
        descricao,
    }
}

fn linhas_drivers(d: &dp_platform::linux::DadosDrivers) -> Vec<LinhaTela> {
    let mut linhas: Vec<LinhaTela> = Vec::new();
    for fw in &d.firmware {
        let atual = fw.atual.as_deref().unwrap_or("versão não informada");
        let nova = fw.nova.as_deref().unwrap_or("versão não informada");
        linhas.push(item(
            chave_firmware(&fw.dispositivo),
            true,
            vec![
                Celula::vazia(),
                Celula::nova(&fw.dispositivo, TEXTO),
                Celula::nova(atual, SUAVE),
                Celula::nova(nova, VERDE),
                Celula::nova("LVFS (fwupd)", SUAVE),
            ],
            format!(
                "Firmware de {}: {} atualização(ões) disponíveis, de {} para {}. Instaladas pelo \
                 fwupd (LVFS), o serviço de firmware do próprio Linux. A da BIOS, se entrar na \
                 lista, só termina depois de reiniciar.",
                fw.dispositivo, fw.quantidade, atual, nova
            ),
        ));
    }
    for dd in &d.dispositivos {
        if dd.instalado {
            let versao = dd.versao.as_deref().unwrap_or("versão não informada");
            linhas.push(item(
                chave_driver(&dd.modelo),
                false,
                vec![
                    Celula::vazia(),
                    Celula::nova(&dd.modelo, TEXTO),
                    Celula::nova(versao, SUAVE),
                    Celula::nova("— em dia", VERDE),
                    Celula::nova("Ubuntu", SUAVE),
                ],
                format!(
                    "O driver {} já está instalado ({versao}). Nada a fazer.",
                    dd.pacote
                ),
            ));
        } else {
            linhas.push(item(
                chave_driver(&dd.modelo),
                true,
                vec![
                    Celula::vazia(),
                    Celula::nova(&dd.modelo, TEXTO),
                    Celula::nova("nenhum", LARANJA),
                    Celula::nova(&dd.pacote, VERDE),
                    Celula::nova("Ubuntu", SUAVE),
                ],
                format!(
                    "Driver proprietário recomendado pelo Ubuntu para esta peça: {}. A tela pode \
                     piscar e a internet pode cair por alguns segundos durante a instalação; não \
                     desligue o computador.",
                    dd.pacote
                ),
            ));
        }
    }
    if linhas.is_empty() {
        linhas.push(item(
            "nada".to_string(),
            false,
            vec![
                Celula::vazia(),
                Celula::nova("Nenhum driver ou firmware pendente", SUAVE),
                Celula::vazia(),
                Celula::vazia(),
                Celula::vazia(),
            ],
            "✔ Os drivers deste computador estão em dia e não há atualização de firmware no LVFS. \
             Rode \"Verificar de novo\" quando quiser conferir."
                .to_string(),
        ));
    }
    linhas
}

fn linhas_jogos(j: &dp_platform::linux::EstadoJogos) -> Vec<LinhaTela> {
    j.componentes
        .iter()
        .map(|c| {
            let nome = if c.essencial {
                c.nome.to_string()
            } else {
                format!("{}  (opcional)", c.nome)
            };
            let (situacao, cor, detalhe) = if c.instalado {
                ("✔ Instalado", TEXTO, String::new())
            } else if c.essencial {
                ("✖ Falta", VERMELHO, format!("pacote {}", c.pacote))
            } else {
                ("☐ Falta", LARANJA, format!("pacote {}", c.pacote))
            };
            item(
                chave_jogo(c.nome),
                !c.instalado,
                vec![
                    Celula::vazia(),
                    Celula::nova(nome, if c.instalado { TEXTO } else { Color32::WHITE }),
                    Celula::nova(situacao, cor),
                    Celula::nova(detalhe, SUAVE),
                ],
                c.desc.to_string(),
            )
        })
        .collect()
}

fn linhas_otimiza(p: &dp_platform::linux::PaginaOtimizacao) -> Vec<LinhaTela> {
    let mut linhas: Vec<LinhaTela> = Vec::new();
    let mut categoria = "";
    for i in &p.ajustes {
        if i.ajuste.categoria() != categoria {
            categoria = i.ajuste.categoria();
            linhas.push(LinhaTela::Categoria(categoria.to_string()));
        }
        let cor = cor_do_estado(i.estado);
        linhas.push(item(
            i.ajuste.id().to_string(),
            i.estado.marcavel(),
            vec![
                Celula::vazia(),
                Celula::nova(
                    i.ajuste.nome(),
                    if i.estado.marcavel() { TEXTO } else { APAGADO },
                ),
                Celula::nova(
                    i.ajuste.risco().rotulo(),
                    if i.ajuste.risco() == Risco::Alto {
                        VERMELHO
                    } else {
                        TEXTO
                    },
                ),
                Celula::nova(format!("{}  ·  {}", i.estado.rotulo(), i.atual), cor),
            ],
            format!(
                "{} — risco {}. {}",
                i.ajuste.nome(),
                i.ajuste.risco().rotulo(),
                i.ajuste.desc()
            ),
        ));
    }
    linhas
}

fn linhas_saude(r: &Relatorio) -> Vec<LinhaTela> {
    let mut linhas: Vec<LinhaTela> = Vec::new();
    for linha in linhas_do_relatorio(r) {
        match linha {
            LinhaDoRelatorio::Categoria(nome) => linhas.push(LinhaTela::Categoria(nome)),
            LinhaDoRelatorio::Item(id) => {
                let Some(res) = r.primeiro(&id) else {
                    continue;
                };
                let (rotulo, cor) = situacao(res.nivel);
                let mut descricao = format!("{}: {}", res.nome, res.detalhe);
                if !res.dica.is_empty() {
                    descricao.push_str(&format!(". {}", res.dica));
                }
                if let Some(acao) = res.acao {
                    if REPAROS.contains(&acao) {
                        descricao.push_str(&format!(
                            " → Reparo sugerido: \"{}\" (botão em Reparos, abaixo).",
                            acao.rotulo()
                        ));
                    } else {
                        descricao.push_str(&format!(
                            " → Ajuste disponível na tela Otimização: \"{}\".",
                            acao.rotulo()
                        ));
                    }
                }
                descricao.push('.');
                linhas.push(item(
                    id,
                    false,
                    vec![
                        Celula::nova(&res.nome, TEXTO),
                        Celula::nova(rotulo, cor),
                        Celula::nova(
                            &res.detalhe,
                            if res.nivel == Nivel::Ok { SUAVE } else { TEXTO },
                        ),
                    ],
                    descricao,
                ));
            }
        }
    }
    linhas
}

fn tela(dados: &Dados) -> Tela {
    match dados {
        Dados::Drivers(d) => Tela {
            grade: &GRADE_DRIVERS,
            linhas: linhas_drivers(d),
        },
        Dados::Jogos(j) => Tela {
            grade: &GRADE_JOGOS,
            linhas: linhas_jogos(j),
        },
        Dados::Otimiza(p, _) => Tela {
            grade: &GRADE_OTIMIZA,
            linhas: linhas_otimiza(p),
        },
        Dados::Saude(r) => Tela {
            grade: &GRADE_SAUDE,
            linhas: linhas_saude(r),
        },
    }
}

// ---------------------------------------------------------------- o estado da janela

/// O tom da mensagem de estado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Tom {
    Ok,
    Aviso,
    Info,
}

impl Tom {
    fn cor(self) -> Color32 {
        match self {
            Tom::Ok => VERDE,
            Tom::Aviso => LARANJA,
            Tom::Info => AZUL,
        }
    }
}

/// Um pedido em andamento (as etapas rodam uma de cada vez).
struct Andamento {
    titulo: String,
    feito: String,
    vazio: String,
    nota: String,
    feitos: usize,
    ignorados: usize,
    pendentes: VecDeque<Etapa>,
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
pub(crate) struct Janela {
    logo: egui::TextureHandle,
    lancar: Lancador,
    atual: Pagina,
    /// Os dados de cada página e o canal da leitura em andamento (índice = [`Pagina::indice`]).
    dados: [Option<Dados>; 4],
    rx: [Option<Receiver<Dados>>; 4],
    marcados: [HashSet<String>; 4],
    selecionado: Option<String>,
    detalhes: bool,
    log: VecDeque<LinhaLog>,
    rx_log: Receiver<LinhaLog>,
    /// O pedido esperando a pessoa confirmar; fechar o diálogo é cancelar.
    confirmacao: Option<Confirmacao>,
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

pub(crate) fn abrir() -> eframe::Result<()> {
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
    eframe::run_native(
        "DriverPrecision — Seu PC em dia",
        opcoes,
        Box::new(|cc| {
            estilo(&cc.egui_ctx);
            let (tx_log, rx_log) = mpsc::channel();
            let lancar = lancar_real(cc.egui_ctx.clone(), tx_log);
            Ok(Box::new(Janela::novo(&cc.egui_ctx, lancar, rx_log)))
        }),
    )
}

impl Janela {
    /// A janela recém-criada, já lendo a página inicial (Drivers).
    fn novo(ctx: &egui::Context, lancar: Lancador, rx_log: Receiver<LinhaLog>) -> Self {
        let mut j = Janela {
            logo: textura_logo(ctx),
            lancar,
            atual: Pagina::Drivers,
            dados: std::array::from_fn(|_| None),
            rx: std::array::from_fn(|_| None),
            marcados: std::array::from_fn(|_| HashSet::new()),
            selecionado: None,
            detalhes: false,
            log: VecDeque::new(),
            rx_log,
            confirmacao: None,
            andamento: None,
            resultado: None,
            retangulos: HashMap::new(),
            textos: HashMap::new(),
        };
        j.ler_pagina(Pagina::Drivers);
        j
    }

    /// Se algum botão de ação pode ser usado (nada em andamento, nenhum diálogo aberto).
    fn livre(&self) -> bool {
        self.andamento.is_none() && self.confirmacao.is_none()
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
    fn guardar(&mut self, pagina: Pagina, dados: Dados) {
        let i = pagina.indice();
        self.marcados[i] = pre_marcados(&dados);
        if self.atual == pagina {
            self.log = log_da_pagina(&dados);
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
            .map(log_da_pagina)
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
                Some(dados) => tela(dados)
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
        match pedido_feito {
            Pedido::Verificar => {
                self.resultado = None;
                self.ler_pagina(self.atual);
            }
            pedido_feito => {
                let Some(dados) = self.dados[self.atual.indice()].as_ref() else {
                    return;
                };
                let marcas = self.marcados[self.atual.indice()].clone();
                match pedido(&pedido_feito, dados, &marcas) {
                    Ok(c) => self.confirmacao = Some(c),
                    Err(msg) => self.resultado = Some((Tom::Info, msg)),
                }
            }
        }
    }

    /// "Continuar" foi clicado: as etapas rodam uma de cada vez, na ordem.
    fn comecar(&mut self) {
        let Some(c) = self.confirmacao.take() else {
            return;
        };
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
        let trabalho = match etapa {
            Etapa::Senha(args, itens) => Trabalho::Senha(args, itens, tx),
            Etapa::Sessao(ajustes, desfazer) => Trabalho::Sessao(ajustes, desfazer, tx),
        };
        (self.lancar)(trabalho);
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

    /// Recebe o que as threads mandaram: leituras, linhas do log e o fim de cada etapa.
    fn receber(&mut self) {
        for (i, pagina) in ORDEM.iter().enumerate() {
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
            return (self.atual.carregando().to_string(), Tom::Info);
        };
        if self.rx[i].is_some() {
            return (
                format!("Verificando de novo… {}", self.atual.carregando()),
                Tom::Info,
            );
        }
        match dados {
            Dados::Drivers(d) => {
                let n = d.firmware.len() + d.dispositivos.iter().filter(|dd| !dd.instalado).count();
                if n > 0 {
                    (
                        format!("Encontramos {n} driver(s) ou atualização(ões) de firmware para instalar ou atualizar."),
                        Tom::Info,
                    )
                } else {
                    (
                        "✔ Tudo certo! Os drivers deste computador estão em dia.".to_string(),
                        Tom::Ok,
                    )
                }
            }
            Dados::Jogos(j) => {
                let n = j
                    .componentes
                    .iter()
                    .filter(|c| !c.instalado && c.essencial)
                    .count();
                if n > 0 {
                    (
                        format!("Faltam {n} componente(s) para os jogos funcionarem bem."),
                        Tom::Info,
                    )
                } else {
                    (
                        "✔ Tudo pronto! Este computador tem tudo o que os jogos precisam."
                            .to_string(),
                        Tom::Ok,
                    )
                }
            }
            Dados::Otimiza(p, s) => {
                let mut msg = resumo_ajustes(&p.ajustes);
                if let Some(erro) = &s.erro {
                    msg.push_str(&format!(
                        " ⚠ Não consegui ler o registro dos ajustes da sessão ({erro}): os da sessão \
                         ficam de fora até o arquivo ser corrigido (veja Detalhes)."
                    ));
                }
                (msg, Tom::Info)
            }
            Dados::Saude(r) => {
                let (msg, cor) = msg_saude(r);
                let tom = if cor == VERDE { Tom::Ok } else { Tom::Aviso };
                (msg, tom)
            }
        }
    }

    /// O texto da descrição fixa embaixo da tabela.
    fn descricao(&self) -> String {
        let Some(dados) = &self.dados[self.atual.indice()] else {
            return self.atual.dica().to_string();
        };
        let Some(chave) = &self.selecionado else {
            return self.atual.dica().to_string();
        };
        tela(dados)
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
            .unwrap_or_else(|| self.atual.dica().to_string())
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
        self.confirmacao.hash(&mut h);
        self.resultado.hash(&mut h);
        self.andamento
            .as_ref()
            .map(|a| (a.pendentes.len(), a.rx.is_some(), a.feitos, a.ignorados))
            .hash(&mut h);
        for i in 0..4 {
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
        if self.assinatura() != antes {
            ui.ctx().request_repaint();
        }
    }

    fn painel_lateral(&mut self, ui: &mut Ui) {
        let executando = self.andamento.is_some();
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
                for pagina in ORDEM {
                    self.item_menu(ui, pagina);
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
        let (titulo, descricao) = pagina.menu();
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
        let contagem = self.dados[pagina.indice()]
            .as_ref()
            .map(|d| contagem(d, &self.marcados[pagina.indice()]))
            .unwrap_or_default();
        let livre = self.livre();
        let lendo = self.rx[pagina.indice()].is_some();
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
                        let (texto, pedido_feito) = match pagina {
                            Pagina::Drivers if contagem.instalar > 0 => (
                                format!("Instalar {} driver(s)", contagem.instalar),
                                Some(Pedido::Instalar),
                            ),
                            Pagina::Jogos if contagem.instalar > 0 => (
                                format!("Instalar {} componente(s)", contagem.instalar),
                                Some(Pedido::Instalar),
                            ),
                            Pagina::Otimiza if contagem.aplicar > 0 => (
                                format!("Aplicar {} ajuste(s)", contagem.aplicar),
                                Some(Pedido::Aplicar),
                            ),
                            Pagina::Otimiza => ("Aplicar ajustes".to_string(), None),
                            _ => ("Verificar de novo".to_string(), Some(Pedido::Verificar)),
                        };
                        let texto = if lendo {
                            "Verificando…".to_string()
                        } else {
                            texto
                        };
                        let ativo = livre && pedido_feito.is_some() && !lendo;
                        let r = botao_azul(ui, &texto, ativo);
                        self.retangulos.insert("botao:primario".to_string(), r.rect);
                        self.textos
                            .insert("botao:primario".to_string(), texto.clone());
                        if r.clicked() {
                            if let Some(pedido_feito) = pedido_feito {
                                fila.push(pedido_feito);
                            }
                        }
                        match pagina {
                            Pagina::Drivers => {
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
                            Pagina::Otimiza => {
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
                                let r = botao(ui, "Desfazer tudo", CARTAO_2, livre && !lendo);
                                self.retangulos
                                    .insert("botao:desfazer_tudo".to_string(), r.rect);
                                if r.clicked() {
                                    fila.push(Pedido::DesfazerTudo);
                                }
                            }
                            Pagina::Jogos | Pagina::Saude => {}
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
            if pagina == Pagina::Otimiza {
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
                .map(|d| pre_marcados(d).into_iter().collect())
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

    /// A tabela: cabeçalho fixo e linhas de altura fixa dentro de uma rolagem.
    fn tabela(&mut self, ui: &mut Ui, altura: f32) {
        let pagina = self.atual;
        let lendo = self.dados[pagina.indice()].is_none();
        let tela = self.dados[pagina.indice()].as_ref().map(tela);
        let grade = tela.as_ref().map_or_else(|| grade_da(pagina), |t| t.grade);
        let linhas: &[LinhaTela] = tela.as_ref().map_or(&[], |t| &t.linhas);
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
                        // as linhas já têm a altura certa: sem espaço extra entre elas, as oito da
                        // Otimização com os três grupos cabem na janela mínima sem rolar
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.set_min_width(ui.available_width());
                        let largura = ui.available_width();
                        if linhas.is_empty() {
                            // enquanto a leitura não chega, o cartão já está no lugar: nada salta
                            let texto = if lendo {
                                pagina.carregando()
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
                        for linha in linhas {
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

    /// A grade fixa de reparos da Saúde (como no Windows).
    fn reparos(&mut self, ui: &mut Ui) {
        ui.add_space(10.0);
        let livre = self.livre() && self.rx[Pagina::Saude.indice()].is_none();
        let mut fila: Vec<Pedido> = Vec::new();
        rotulo_fixo(ui, 18.0, "Reparos", SUAVE, 12.0, false);
        ui.add_space(4.0);
        let largura = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(largura, 34.0), Sense::hover());
        let mut filho = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        let de_cada = (largura - 16.0) / REPAROS.len() as f32;
        for (n, acao) in REPAROS.iter().enumerate() {
            let r = botao_largura(&mut filho, &acao.rotulo(), de_cada, CARTAO_2, livre)
                .on_hover_text(acao.confirmacao());
            self.retangulos
                .insert(format!("reparo:{}", acao_chave(*acao)), r.rect);
            if r.clicked() {
                fila.push(Pedido::Reparo(*acao));
            }
            if n + 1 < REPAROS.len() {
                filho.add_space(8.0);
            }
        }
        for pedido_feito in fila {
            self.fazer_pedido(pedido_feito);
        }
    }

    /// A descrição do que está selecionado, fixa embaixo.
    fn painel_descricao(&mut self, ui: &mut Ui) {
        let texto = self.descricao();
        rotulo_fixo(ui, ALTURA_DESCRICAO, &texto, SUAVE, 13.0, true);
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
                rotulo_fixo(ui, ALTURA_TITULO, pagina.titulo(), TEXTO, 24.0, false);
                rotulo_fixo(ui, ALTURA_SUB, pagina.sub(), SUAVE, 13.0, true);
                ui.add_space(6.0);
                if pagina.tem_caixinha() {
                    self.barra_selecao(ui);
                }
                ui.add_space(4.0);
                self.linha_estado(ui);
                ui.add_space(10.0);
                let embaixo = 10.0
                    + ALTURA_DESCRICAO
                    + if pagina == Pagina::Saude {
                        ALTURA_REPAROS
                    } else {
                        0.0
                    };
                let altura_tabela = (ui.available_height() - embaixo).max(120.0);
                self.tabela(ui, altura_tabela);
                if pagina == Pagina::Saude {
                    self.reparos(ui);
                }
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
        let Some(conf) = self.confirmacao.clone() else {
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
            self.comecar();
        } else if clicou == Some(false) || resposta.should_close() {
            self.confirmacao = None;
        }
    }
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

/// A chave de um reparo para os retângulos dos testes.
fn acao_chave(acao: Acao) -> &'static str {
    match acao {
        Acao::LimparDns => "dns",
        Acao::DestravarImpressao => "impressao",
        Acao::LimparTemporarios => "temporarios",
        _ => "outra",
    }
}

impl eframe::App for Janela {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.desenhar(ui);
    }
}

#[cfg(test)]
mod testes;
