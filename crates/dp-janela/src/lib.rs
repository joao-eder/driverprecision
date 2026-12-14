//! A janela do DriverPrecision, comum ao Linux e ao Windows.
//!
//! A tela é uma só: menu lateral, cabeçalho, barra de seleção, tabela com caixinhas, linha de
//! estado, botões fixos na base e "Detalhes" numa janela à parte. O que muda de um sistema para o
//! outro fica atrás da trait [`Plataforma`]: os textos de cada página, o que a tabela mostra, o que
//! os botões contam, a confirmação antes de mexer no sistema e a etapa que executa o pedido.
//!
//! A leitura é sempre livre e roda em threads; a janela só recebe os dados por canais. O que muda
//! o sistema sempre passa por uma confirmação e por uma [`Etapa`], que o sistema implementa com o
//! caminho certo: no Linux, o binário privilegiado por `pkexec`; no Windows, as APIs do port.
//!
//! Regras que valem para toda plataforma:
//!
//! - nada é executado sem a pessoa clicar em "Continuar";
//! - as etapas de um pedido rodam na ordem, uma de cada vez, e a falha de uma não tenta as
//!   seguintes;
//! - fechar o diálogo, clicar fora ou cancelar não roda nada.

mod janela;
#[cfg(target_os = "linux")]
pub mod linux;
mod log;
mod tabela;
pub mod windows;

use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::Sender;

use eframe::egui::Color32;

pub use janela::abrir;
pub use log::{Etapa, Fim, LinhaLog, Pergunta, Perguntador, Perguntar};
pub use tabela::Grade;

/// O texto de uma célula e a cor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Celula {
    pub texto: String,
    pub cor: Color32,
}

impl Celula {
    pub fn nova(texto: impl Into<String>, cor: Color32) -> Self {
        Celula {
            texto: texto.into(),
            cor,
        }
    }

    /// Célula vazia (a da coluna das caixinhas).
    pub fn vazia() -> Self {
        Self::nova("", Color32::TRANSPARENT)
    }
}

/// A grade de uma página que ainda não foi lida (nenhuma coluna).
pub static GRADE_VAZIA: Grade = Grade {
    cabecalhos: &[],
    pesos: &[],
};

/// O azul do app.
pub const AZUL: Color32 = Color32::from_rgb(0x4c, 0x8d, 0xff);
pub const AZUL_ESCURO: Color32 = Color32::from_rgb(0x1d, 0x3c, 0x6e);
pub const VERDE: Color32 = Color32::from_rgb(0x4c, 0xcf, 0x7f);
pub const LARANJA: Color32 = Color32::from_rgb(0xff, 0xb0, 0x4c);
pub const VERMELHO: Color32 = Color32::from_rgb(0xff, 0x5c, 0x6c);
pub const FUNDO: Color32 = Color32::from_rgb(0x16, 0x18, 0x1c);
pub const LATERAL: Color32 = Color32::from_rgb(0x1b, 0x1e, 0x23);
pub const CARTAO: Color32 = Color32::from_rgb(0x21, 0x25, 0x2b);
pub const CARTAO_2: Color32 = Color32::from_rgb(0x2a, 0x2f, 0x36);
pub const BORDA: Color32 = Color32::from_rgb(0x33, 0x39, 0x41);
pub const TEXTO: Color32 = Color32::from_rgb(0xe9, 0xed, 0xf2);
pub const SUAVE: Color32 = Color32::from_rgb(0xb8, 0xc0, 0xca);
pub const APAGADO: Color32 = Color32::from_rgb(0x7d, 0x86, 0x92);

/// As páginas, na ordem do menu. O Windows tem as cinco; o Linux, as quatro sem o Escritório.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pagina {
    Drivers,
    Jogos,
    Otimiza,
    Escritorio,
    Saude,
}

impl Pagina {
    pub fn indice(self) -> usize {
        match self {
            Pagina::Drivers => 0,
            Pagina::Jogos => 1,
            Pagina::Otimiza => 2,
            Pagina::Escritorio => 3,
            Pagina::Saude => 4,
        }
    }

    /// Chave estável (identificadores dos retângulos e da rolagem).
    pub fn chave(self) -> &'static str {
        match self {
            Pagina::Drivers => "drivers",
            Pagina::Jogos => "jogos",
            Pagina::Otimiza => "otimiza",
            Pagina::Escritorio => "escritorio",
            Pagina::Saude => "saude",
        }
    }

    /// Se a página tem caixinhas de seleção (Saúde só informa e oferece reparos).
    pub fn tem_caixinha(self) -> bool {
        self != Pagina::Saude
    }
}

/// O que a janela precisa saber de uma página antes de ela ser lida.
pub struct InfoPagina {
    /// O nome no menu lateral e a descrição pequena embaixo dele.
    pub menu: (&'static str, &'static str),
    pub titulo: &'static str,
    pub sub: &'static str,
    pub carregando: &'static str,
    /// O que a descrição diz quando nenhuma linha está selecionada.
    pub dica: &'static str,
    /// As colunas da tabela.
    pub grade: &'static Grade,
    /// Se há "Marcar todos / Desmarcar todos".
    pub tem_marcadores: bool,
    /// Se há o botão "Marcar recomendados".
    pub recomendados: bool,
    /// Se há o botão "Atualizar firmware" (Linux).
    pub tem_firmware: bool,
    /// Se há os botões "Desfazer" e "Desfazer tudo".
    pub tem_desfazer: bool,
    /// Os reparos da Saúde: (id, rótulo).
    pub reparos: &'static [(&'static str, &'static str)],
    /// Botões secundários da base (o relatório e o site do fabricante, no Windows).
    pub extras: Vec<BotaoExtra>,
    /// Se o programa está com permissão de administrador (no Windows, sem ele não se instala).
    pub admin: bool,
    /// O texto do botão principal quando nada está marcado.
    pub vazio: &'static str,
}

impl Default for InfoPagina {
    fn default() -> Self {
        InfoPagina {
            menu: ("", ""),
            titulo: "",
            sub: "",
            carregando: "",
            dica: "",
            grade: &GRADE_VAZIA,
            tem_marcadores: true,
            recomendados: false,
            tem_firmware: false,
            tem_desfazer: false,
            reparos: &[],
            extras: Vec::new(),
            admin: true,
            vazio: "Verificar de novo",
        }
    }
}

/// Um botão secundário da base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BotaoExtra {
    pub id: &'static str,
    pub rotulo: &'static str,
}

/// O que uma página mostra, depois de lida.
pub struct Leitura {
    pub tela: Tela,
    /// A mensagem de estado e o tom dela.
    pub mensagem: (String, Tom),
    /// O que a janela "Detalhes" mostra quando a página é lida.
    pub log: VecDeque<LinhaLog>,
    /// O que fica marcado ao abrir a página (o pendente ou os recomendados).
    pub pre_marcados: HashSet<String>,
    /// O que o botão "Marcar recomendados" marca (na Otimização, os ajustes recomendados; no
    /// Linux, o mesmo conjunto que já vem marcado).
    pub recomendados: HashSet<String>,
    /// Avisos fixos abaixo da linha de estado (por exemplo, o site da AMD).
    pub extras: Vec<String>,
    /// Os dados da plataforma que a contagem e os pedidos usam (`Dados` no Linux, no Windows o
    /// que a página leu). A janela não olha para dentro.
    pub dados: Box<dyn std::any::Any + Send + Sync>,
}

impl Leitura {
    pub fn vazia() -> Self {
        Leitura {
            tela: Tela {
                grade: &GRADE_VAZIA,
                linhas: Vec::new(),
            },
            mensagem: (String::new(), Tom::Info),
            log: VecDeque::new(),
            pre_marcados: HashSet::new(),
            recomendados: HashSet::new(),
            extras: Vec::new(),
            dados: Box::new(()),
        }
    }
}

/// O tom da mensagem de estado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tom {
    Ok,
    Aviso,
    Info,
}

impl Tom {
    pub fn cor(self) -> Color32 {
        match self {
            Tom::Ok => VERDE,
            Tom::Aviso => LARANJA,
            Tom::Info => AZUL,
        }
    }
}

/// Uma linha da tabela como ela é desenhada (já com os textos prontos).
#[derive(Clone)]
pub enum LinhaTela {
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

#[derive(Clone)]
pub struct Tela {
    pub grade: &'static Grade,
    pub linhas: Vec<LinhaTela>,
}

pub fn item(chave: String, caixinha: bool, celulas: Vec<Celula>, descricao: String) -> LinhaTela {
    LinhaTela::Item {
        chave,
        celulas,
        caixinha,
        descricao,
    }
}

/// O que os botões da página contam.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Contagem {
    /// Linhas marcadas que o botão principal instala ou aplica.
    pub primario: usize,
    /// Ajustes marcados que têm reverso (para o botão "Desfazer").
    pub desfazer: usize,
    /// Ajustes desta tela que o app aplicou (para o botão "Desfazer tudo"; o Windows não exige
    /// que estejam marcados, como o app original).
    pub desfazer_tudo: usize,
    /// Se há atualização de firmware pendente.
    pub tem_firmware: bool,
    /// Componentes de jogos que faltam (os essenciais).
    pub faltam: usize,
}

/// O que a pessoa pediu num botão.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pedido {
    /// Reler a página.
    Verificar,
    /// O botão principal: instalar drivers/componentes ou aplicar ajustes.
    Primario,
    /// "Atualizar firmware": tudo que está pendente (Linux).
    Firmware,
    /// "Desfazer" os ajustes marcados.
    Desfazer,
    /// "Desfazer tudo".
    DesfazerTudo,
    /// Um reparo da Saúde, pelo id.
    Reparo(&'static str),
    /// Um botão secundário (abrir o relatório, o site do fabricante).
    Extra(&'static str),
}

/// Um pedido esperando a pessoa confirmar. "Continuar" roda as etapas na ordem.
pub struct Confirmacao {
    pub titulo: String,
    pub texto: String,
    /// Se alguma etapa pede a senha.
    pub senha: bool,
    pub etapas: Vec<Box<dyn Etapa>>,
    /// Quantos itens o pedido cobre.
    pub total: usize,
    /// A mensagem quando deu certo.
    pub feito: String,
    /// A mensagem quando deu certo mas nada precisou ser mudado.
    pub vazio: String,
    /// Acrescentada à mensagem quando há linhas marcadas que o pedido deixa de fora.
    pub nota: String,
}

impl Confirmacao {
    pub fn nova(titulo: impl Into<String>, texto: impl Into<String>) -> Self {
        Confirmacao {
            titulo: titulo.into(),
            texto: texto.into(),
            senha: false,
            etapas: Vec::new(),
            total: 0,
            feito: String::new(),
            vazio: String::new(),
            nota: String::new(),
        }
    }
}

impl std::fmt::Debug for Confirmacao {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Confirmacao")
            .field("titulo", &self.titulo)
            .field("texto", &self.texto)
            .field("senha", &self.senha)
            .field("etapas", &self.etapas.len())
            .field("total", &self.total)
            .field("feito", &self.feito)
            .field("vazio", &self.vazio)
            .field("nota", &self.nota)
            .finish()
    }
}

/// O que a plataforma de cada sistema implementa.
pub trait Plataforma: Send + Sync + 'static {
    /// As páginas e a ordem do menu.
    fn paginas(&self) -> &'static [Pagina];

    /// Os textos e as colunas de uma página.
    fn info(&self, pagina: Pagina) -> InfoPagina;

    /// Lê a página (somente leitura). O log da operação vai para `log`.
    fn ler(&self, pagina: Pagina, log: &Sender<LinhaLog>) -> Leitura;

    /// O que os botões contam com as linhas marcadas.
    fn contagem(&self, pagina: Pagina, leitura: &Leitura, marcados: &HashSet<String>) -> Contagem;

    /// Monta a confirmação de um botão; `Err` é a mensagem a mostrar (nada a fazer).
    fn pedido(
        &self,
        pagina: Pagina,
        pedido: Pedido,
        leitura: &Leitura,
        marcados: &HashSet<String>,
    ) -> Result<Confirmacao, String>;

    /// Os botões secundários da base. O padrão são os de [`InfoPagina::extras`]; uma plataforma
    /// pode mostrá-los conforme o que a página leu (o relatório e o site, no Windows).
    fn extras(&self, pagina: Pagina, _leitura: Option<&Leitura>) -> Vec<BotaoExtra> {
        self.info(pagina).extras
    }

    /// Um botão secundário que age na hora (abrir o relatório, o site do fabricante).
    fn extra(&self, _pagina: Pagina, _id: &str, _leitura: &Leitura) -> Option<String> {
        None
    }
}
