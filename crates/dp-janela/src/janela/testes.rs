//! Os testes da janela, sem abrir janela: um `egui::Context` comum recebe quadros com eventos de
//! mouse (`run_ui`), e a janela é desenhada como no programa. Quem roda as threads é um lançador
//! falso que só anota os pedidos; os testes devolvem o fim de cada etapa quando querem.
//!
//! Cada coisa clicável deixa no quadro o retângulo onde foi desenhada (`retangulos`), então os
//! testes clicam onde a pessoa clicaria: no meio da linha, longe da caixinha, no botão.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use dp_core::{Acao, EstadoAjuste, EstadoDoAjuste, Nivel, Relatorio, Resultado};
use dp_platform::linux::{
    DadosDrivers, DispositivoDriver, EstadoComponente, EstadoJogos, FirmwareAtualizacao,
    PaginaOtimizacao, RegistroUsuario,
};
use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect};

use super::*;
use crate::linux::paginas::leitura;
use crate::linux::pedidos::{Dados, EstadoSessao};
use crate::linux::PlataformaLinux;

const GPU: &str = "drv:GP108GLM [NVIDIA RTX A400]";
const REALTEK: &str = "drv:Realtek RTL8125";
const BIOS: &str = "fw:System Firmware";

/// O que o lançador falso recebeu.
#[derive(Default)]
struct Gravador {
    pedidos: Vec<String>,
    fins: VecDeque<Sender<Fim>>,
    leituras: HashMap<Pagina, Sender<Leitura>>,
}

type Compartilhado = Arc<Mutex<Gravador>>;

fn lancar_falso(compartilhado: &Compartilhado) -> Lancador {
    let compartilhado = Arc::clone(compartilhado);
    Box::new(move |trabalho: Trabalho| {
        let mut g = compartilhado.lock().expect("gravador sem envenenar");
        match &trabalho {
            Trabalho::Ler(pagina, tx) => {
                g.leituras.insert(*pagina, tx.clone());
            }
            Trabalho::Executar(_, tx) => g.fins.push_back(tx.clone()),
        }
        g.pedidos.push(descricao(&trabalho));
    })
}

/// Uma linha para o gravador ("ler: drivers", "senha: lote trim+apt-limpar").
fn descricao(trabalho: &Trabalho) -> String {
    match trabalho {
        Trabalho::Ler(pagina, _) => format!("ler: {}", pagina.chave()),
        Trabalho::Executar(etapa, _) => etapa.descricao(),
    }
}

/// A janela num quadro de teste.
struct Teste {
    ctx: egui::Context,
    j: Janela,
    g: Compartilhado,
    tempo: f64,
}

impl Teste {
    fn novo() -> Self {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        estilo(&ctx);
        let g: Compartilhado = Arc::new(Mutex::new(Gravador::default()));
        let (_tx_log, rx_log) = mpsc::channel();
        let (_tx_pergunta, rx_pergunta) = mpsc::channel();
        let plataforma: Arc<dyn Plataforma> = Arc::new(PlataformaLinux);
        let j = Janela::novo(&ctx, plataforma, lancar_falso(&g), rx_log, rx_pergunta);
        let mut t = Teste {
            ctx,
            j,
            g,
            tempo: 0.0,
        };
        t.quadro(Vec::new());
        t
    }

    /// Um quadro da janela com os eventos dados (a tela é a janela mínima do programa).
    fn quadro(&mut self, eventos: Vec<Event>) {
        self.tempo += 0.016;
        let entrada = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 690.0))),
            time: Some(self.tempo),
            events: eventos,
            ..Default::default()
        };
        // o egui exige que as texturas novas do quadro sejam tratadas; numa janela de verdade quem
        // faz isso é o eframe
        let mut saida = self.ctx.run_ui(entrada, |ui| self.j.desenhar(ui));
        saida.textures_delta.clear();
    }

    /// Um clique de verdade: o mouse chega, aperta e solta no mesmo ponto.
    fn clicar_em(&mut self, pos: Pos2) {
        self.quadro(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.quadro(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        // o quadro seguinte é o que mostra o resultado do clique (na janela de verdade ele vem do
        // redesenho que a própria janela pede)
        self.quadro(Vec::new());
    }

    fn retangulo(&self, nome: &str) -> Rect {
        *self
            .j
            .retangulos
            .get(nome)
            .unwrap_or_else(|| panic!("\"{nome}\" não foi desenhado neste quadro"))
    }

    fn clicar(&mut self, nome: &str) {
        let r = self.retangulo(nome);
        self.clicar_em(r.center());
    }

    fn texto(&self, nome: &str) -> String {
        self.j
            .textos
            .get(nome)
            .cloned()
            .unwrap_or_else(|| panic!("\"{nome}\" não é um botão com texto"))
    }

    fn pedidos(&self) -> Vec<String> {
        self.g.lock().expect("gravador").pedidos.clone()
    }

    fn ultimo_pedido(&self) -> String {
        self.pedidos().pop().expect("algum pedido")
    }

    fn marcas(&self) -> Vec<String> {
        let mut marcas: Vec<String> = self.j.marcados[self.j.atual.indice()]
            .iter()
            .cloned()
            .collect();
        marcas.sort();
        marcas
    }

    fn confirmacao(&self) -> &Confirmacao {
        self.j.confirmacao.as_ref().expect("confirmação")
    }

    /// A página terminou de ser lida.
    fn entregar(&mut self, pagina: Pagina, dados: Dados) {
        let tx = self
            .g
            .lock()
            .expect("gravador")
            .leituras
            .remove(&pagina)
            .unwrap_or_else(|| panic!("a página {} não estava sendo lida", pagina.chave()));
        tx.send(leitura(dados)).expect("a janela segue viva");
        self.quadro(Vec::new());
    }

    /// A etapa em andamento terminou com este fim.
    fn terminar_etapa(&mut self, fim: Fim) {
        let tx = self
            .g
            .lock()
            .expect("gravador")
            .fins
            .pop_front()
            .expect("nenhuma etapa em andamento");
        tx.send(fim).expect("a janela segue viva");
        self.quadro(Vec::new());
    }

    fn resultado(&self) -> Option<(Tom, String)> {
        self.j.resultado.clone()
    }

    fn tom_do_resultado(&self) -> Option<Tom> {
        self.resultado().map(|(tom, _)| tom)
    }
}

fn drivers() -> Dados {
    Dados::Drivers(DadosDrivers {
        firmware: vec![FirmwareAtualizacao {
            dispositivo: "System Firmware".to_string(),
            quantidade: 2,
            atual: Some("1.85".to_string()),
            nova: Some("1.90".to_string()),
        }],
        dispositivos: vec![
            DispositivoDriver {
                modelo: "GP108GLM [NVIDIA RTX A400]".to_string(),
                pacote: "nvidia-driver-570".to_string(),
                instalado: false,
                versao: None,
            },
            DispositivoDriver {
                modelo: "Realtek RTL8125".to_string(),
                pacote: "r8125-dkms".to_string(),
                instalado: true,
                versao: Some("9.011.01".to_string()),
            },
        ],
    })
}

fn jogos() -> Dados {
    Dados::Jogos(EstadoJogos {
        componentes: vec![
            EstadoComponente {
                nome: "Vulkan",
                instalado: false,
                pacote: "mesa-vulkan-drivers",
                essencial: true,
                desc: "O Vulkan é a API gráfica que a maioria dos jogos novos usa.",
            },
            EstadoComponente {
                nome: "GameMode",
                instalado: true,
                pacote: "gamemode",
                essencial: false,
                desc: "Pediu ao sistema para priorizar o jogo.",
            },
            EstadoComponente {
                nome: "MangoHud",
                instalado: false,
                pacote: "mangohud",
                essencial: false,
                desc: "Mostra o FPS por cima do jogo.",
            },
        ],
    })
}

fn otimizacao(registro: RegistroUsuario) -> Dados {
    let ajustes = dp_core::AJUSTES
        .iter()
        .map(|a| EstadoDoAjuste::novo(*a, EstadoAjuste::Padrao, "valor de antes"))
        .collect();
    Dados::Otimiza(
        PaginaOtimizacao {
            ajustes,
            informacoes: Relatorio::default(),
        },
        EstadoSessao {
            registro,
            erro: None,
        },
    )
}

fn saude() -> Dados {
    Dados::Saude(Relatorio::novo(vec![
        Resultado::novo("kernel", "Kernel", "Sistema", Nivel::Ok, "6.8.0", ""),
        Resultado::novo(
            "dns",
            "DNS",
            "Rede",
            Nivel::Atencao,
            "não resolveu nomes",
            "Confira a rede.",
        )
        .com_acao(Acao::LimparDns),
        Resultado::novo(
            "cache",
            "Cache de pacotes",
            "Limpeza",
            Nivel::Aviso,
            "132 MB",
            "",
        )
        .com_acao(Acao::LimparCachePacotes),
    ]))
}

const LOTE: &str = "senha: lote swappiness-10+trim+trim-semanal+perfil-desempenho+apt-limpar";
const SESSAO: &str = "sessao: aplicar tela_sem_apagar+sem_suspender_sozinho+mouse_sem_aceleracao";

#[test]
fn abre_em_drivers_e_o_menu_troca_de_pagina() {
    let mut t = Teste::novo();
    assert_eq!(t.j.atual, Pagina::Drivers);
    assert_eq!(t.pedidos(), ["ler: drivers"]);
    for pagina in [
        Pagina::Jogos,
        Pagina::Otimiza,
        Pagina::Saude,
        Pagina::Drivers,
    ] {
        t.clicar(&format!("menu:{}", pagina.chave()));
        assert_eq!(t.j.atual, pagina, "o clique no menu não trocou de página");
    }
    // cada página é lida uma vez; a Drivers, que já estava sendo lida, não é lida de novo
    assert_eq!(
        t.pedidos(),
        ["ler: drivers", "ler: jogos", "ler: otimiza", "ler: saude"]
    );
}

#[test]
fn clicar_na_linha_marca_e_o_botao_conta() {
    let mut t = Teste::novo();
    t.entregar(Pagina::Drivers, drivers());
    // o que está pendente já vem marcado; o que já está instalado não tem caixinha
    assert_eq!(t.marcas(), [GPU.to_string(), BIOS.to_string()]);
    assert_eq!(t.texto("botao:primario"), "Instalar 2 driver(s)");
    // o clique longe da caixinha, no fim da linha: vale para a linha inteira
    let r = t.retangulo(&format!("linha:{GPU}"));
    assert!(r.height() >= 29.0, "linha baixa demais: {r:?}");
    t.clicar_em(Pos2::new(r.right() - 20.0, r.center().y));
    assert_eq!(t.marcas(), [BIOS.to_string()]);
    assert_eq!(t.texto("botao:primario"), "Instalar 1 driver(s)");
    assert_eq!(t.j.selecionado.as_deref(), Some(GPU));
    assert!(
        t.j.descricao().contains("nvidia-driver-570"),
        "{}",
        t.j.descricao()
    );
    // clicar de novo marca de novo
    t.clicar(&format!("linha:{GPU}"));
    assert_eq!(t.marcas().len(), 2);
    // a linha sem caixinha só seleciona
    t.clicar(&format!("linha:{REALTEK}"));
    assert_eq!(t.j.selecionado.as_deref(), Some(REALTEK));
    assert_eq!(t.marcas().len(), 2);
    assert!(t.j.descricao().contains("já está instalado"));
    // a barra de seleção
    t.clicar("botao:desmarcar_todos");
    assert!(t.marcas().is_empty());
    assert_eq!(t.texto("botao:primario"), "Verificar de novo");
    t.clicar("botao:marcar_todos");
    assert_eq!(t.marcas(), [GPU.to_string(), BIOS.to_string()]);
    // "Atualizar firmware" é um botão separado e pede confirmação
    t.clicar("botao:firmware");
    let c = t.confirmacao();
    assert!(c.texto.contains("System Firmware"));
    assert_eq!(c.etapas.len(), 1);
    assert_eq!(c.etapas[0].descricao(), "senha: firmware");
}

#[test]
fn instalar_pede_confirmacao_e_so_continuar_roda() {
    let mut t = Teste::novo();
    t.entregar(Pagina::Drivers, drivers());
    // desmarca o firmware: só o driver
    t.clicar(&format!("linha:{BIOS}"));
    t.clicar("botao:primario");
    let antes = t.pedidos().len();
    assert!(t.j.confirmacao.is_some(), "o diálogo não abriu");
    // Cancelar fecha e não roda nada
    t.clicar("botao:cancelar");
    assert!(t.j.confirmacao.is_none());
    assert_eq!(t.pedidos().len(), antes);
    // clicar fora do diálogo (no fundo) também é cancelar
    t.clicar("botao:primario");
    assert!(t.j.confirmacao.is_some());
    t.clicar_em(Pos2::new(40.0, 500.0));
    assert!(
        t.j.confirmacao.is_none(),
        "clicar fora deveria fechar o diálogo"
    );
    assert_eq!(t.pedidos().len(), antes, "rodou algo sem confirmar");
    // Continuar roda o pedido: só o verbete do helper, com o pacote marcado
    t.clicar("botao:primario");
    t.clicar("botao:continuar");
    assert_eq!(t.ultimo_pedido(), "senha: instalar nvidia-driver-570");
    assert!(t.j.andamento.is_some());
    assert!(t.j.confirmacao.is_none());
    // com a ação em andamento, os botões não iniciam nada
    let n = t.pedidos().len();
    t.clicar("botao:firmware");
    t.clicar("botao:primario");
    t.clicar("botao:detalhes");
    assert!(t.j.confirmacao.is_none());
    assert_eq!(t.pedidos().len(), n);
    // deu certo: mensagem, e a página é relida com a tabela antiga ainda na tela
    t.terminar_etapa(Fim::ok(1, 0));
    assert!(t.j.andamento.is_none());
    assert_eq!(
        t.resultado().map(|(_, m)| m),
        Some("1 item(ns) instalado(s).".to_string())
    );
    assert_eq!(t.ultimo_pedido(), "ler: drivers");
    assert!(t.j.dados[Pagina::Drivers.indice()].is_some());
    assert!(t.j.detalhes, "o botão Detalhes deveria ter aberto o log");
    // a linha de estado avisa que está conferindo de novo
    assert!(
        t.j.mensagem().0.contains("conferindo de novo"),
        "{}",
        t.j.mensagem().0
    );
}

#[test]
fn aplicar_os_ajustes_pedem_uma_senha_sozinha_e_depois_vem_os_da_sessao() {
    let mut t = Teste::novo();
    t.clicar("menu:otimiza");
    t.entregar(Pagina::Otimiza, otimizacao(RegistroUsuario::default()));
    // os recomendados que faltam já vêm marcados (todos, aqui)
    assert_eq!(t.marcas().len(), 8);
    assert_eq!(t.texto("botao:primario"), "Aplicar 8 ajuste(s)");
    // "Marcar recomendados" depois de desmarcar tudo marca os oito de novo
    t.clicar("botao:desmarcar_todos");
    assert_eq!(t.texto("botao:primario"), "Aplicar ajustes");
    t.clicar("botao:recomendados");
    assert_eq!(t.marcas().len(), 8);
    t.clicar("botao:primario");
    assert!(t.j.confirmacao.is_some());
    assert!(
        !t.pedidos().iter().any(|p| p.starts_with("senha:")),
        "rodou sem confirmar"
    );
    t.clicar("botao:continuar");
    // os cinco do sistema numa chamada só (uma senha), na ordem da tela
    assert_eq!(t.ultimo_pedido(), LOTE);
    // durante a senha: nada mais é iniciado
    let n = t.pedidos().len();
    t.clicar("botao:desfazer_tudo");
    t.clicar("botao:desfazer");
    t.clicar("botao:primario");
    assert!(t.j.confirmacao.is_none());
    assert_eq!(t.pedidos().len(), n);
    // a senha deu certo: agora os da sessão, sem senha
    t.terminar_etapa(Fim::ok(4, 0));
    assert_eq!(t.ultimo_pedido(), SESSAO);
    t.terminar_etapa(Fim::ok(3, 0));
    assert!(t.j.andamento.is_none());
    assert_eq!(
        t.resultado().map(|(_, m)| m),
        Some("8 ajuste(s) aplicado(s).".to_string())
    );
    assert_eq!(t.ultimo_pedido(), "ler: otimiza");
}

#[test]
fn senha_cancelada_ou_falha_nao_tenta_o_resto() {
    let mut t = Teste::novo();
    t.clicar("menu:otimiza");
    t.entregar(Pagina::Otimiza, otimizacao(RegistroUsuario::default()));
    t.clicar("botao:primario");
    t.clicar("botao:continuar");
    assert_eq!(t.ultimo_pedido(), LOTE);
    // a pessoa fechou a janela da senha: os da sessão não são tentados
    t.terminar_etapa(Fim::erro("A senha não foi confirmada: nada foi mudado."));
    assert!(!t.pedidos().iter().any(|p| p.starts_with("sessao:")));
    assert!(t.j.andamento.is_none());
    assert_eq!(t.tom_do_resultado(), Some(Tom::Aviso));
    assert_eq!(t.ultimo_pedido(), "ler: otimiza");
    // a página foi relida; de novo, agora falha de verdade
    t.entregar(Pagina::Otimiza, otimizacao(RegistroUsuario::default()));
    t.clicar("botao:primario");
    t.clicar("botao:continuar");
    t.terminar_etapa(Fim::erro("Ação falhou (código 1): apt-get returned 100"));
    assert!(!t.pedidos().iter().any(|p| p.starts_with("sessao:")));
    assert!(t.tom_do_resultado().is_some());
}

#[test]
fn falha_depois_da_senha_avisa_que_os_primeiros_ficaram_valendo() {
    let mut t = Teste::novo();
    t.clicar("menu:otimiza");
    t.entregar(Pagina::Otimiza, otimizacao(RegistroUsuario::default()));
    t.clicar("botao:primario");
    t.clicar("botao:continuar");
    t.terminar_etapa(Fim::ok(4, 0));
    t.terminar_etapa(Fim::erro("Não mudaram: Tela nunca apagar sozinha."));
    let (_, msg) = t.resultado().expect("mensagem");
    assert!(msg.contains("Tela nunca apagar"), "{msg}");
    assert!(msg.contains("4 etapa(s) anterior(es)"), "{msg}");
    // e o fim sem resposta (a thread morreu) também é tratado
    t.entregar(Pagina::Otimiza, otimizacao(RegistroUsuario::default()));
    t.clicar("botao:primario");
    t.clicar("botao:continuar");
    let tx =
        t.g.lock()
            .expect("gravador")
            .fins
            .pop_front()
            .expect("etapa");
    drop(tx);
    t.quadro(Vec::new());
    assert!(t.j.andamento.is_none());
    assert!(t.resultado().is_some());
}

#[test]
fn desfazer_e_desfazer_tudo_voltam_pelo_helper_e_pelo_registro() {
    let mut t = Teste::novo();
    t.clicar("menu:otimiza");
    let mut registro = RegistroUsuario::default();
    registro.registrar("tela_sem_apagar", "uint32 300", 1);
    t.entregar(Pagina::Otimiza, otimizacao(registro));
    // com tudo marcado, "Desfazer" cobre só os que têm reverso
    assert!(t.j.retangulos.contains_key("botao:desfazer"));
    t.clicar("botao:desfazer");
    {
        let c = t.confirmacao();
        assert_eq!(
            c.etapas.iter().map(|e| e.descricao()).collect::<Vec<_>>(),
            [
                "senha: desfazer swappiness trim-semanal perfil-desempenho".to_string(),
                "sessao: desfazer tela_sem_apagar".to_string(),
            ]
        );
    }
    t.clicar("botao:cancelar");
    assert!(t.j.confirmacao.is_none());
    // Desfazer tudo: um clique, e o helper diz que não havia nada registrado
    t.clicar("botao:desfazer_tudo");
    assert!(t.j.confirmacao.is_some());
    t.clicar("botao:continuar");
    assert_eq!(
        t.ultimo_pedido(),
        "senha: desfazer swappiness trim-semanal perfil-desempenho"
    );
    t.terminar_etapa(Fim::ok(0, 3));
    assert_eq!(t.ultimo_pedido(), "sessao: desfazer tela_sem_apagar");
    // a etapa da sessão não tinha nada a devolver: a mensagem é a do pedido vazio
    t.terminar_etapa(Fim::ok(0, 1));
    let (_, msg) = t.resultado().expect("mensagem");
    assert_eq!(
        msg,
        "Nada para desfazer: nenhum ajuste desta tela foi aplicado pelo app."
    );
}

#[test]
fn so_os_ajustes_aplicados_pelos_do_app_tem_o_botao_desfazer() {
    let mut t = Teste::novo();
    t.clicar("menu:otimiza");
    t.entregar(Pagina::Otimiza, otimizacao(RegistroUsuario::default()));
    // desmarca tudo: o botão fica lá, mas desabilitado — o clique não abre diálogo
    t.clicar("botao:desmarcar_todos");
    let r = t.retangulo("botao:desfazer");
    t.clicar_em(r.center());
    assert!(t.j.confirmacao.is_none());
    // marca só os pontuais (TRIM agora e cache do apt), que não têm reverso
    t.clicar("linha:trim_agora");
    t.clicar("linha:cache_apt");
    assert_eq!(t.texto("botao:primario"), "Aplicar 2 ajuste(s)");
    // o botão fica desabilitado: o clique não abre diálogo nem pede nada
    let n = t.pedidos().len();
    t.clicar("botao:desfazer");
    assert!(t.j.confirmacao.is_none());
    assert_eq!(t.pedidos().len(), n);
    // aplicar os dois pontuais: uma chamada `lote`, sem etapa de sessão
    t.clicar("botao:primario");
    let c = t.confirmacao();
    assert_eq!(c.etapas.len(), 1);
    assert_eq!(c.etapas[0].descricao(), "senha: lote trim+apt-limpar");
    assert!(c.texto.contains("não tem desfazer") || c.texto.contains("ações pontuais"));
}

#[test]
fn saude_oferece_reparos_em_botoes_e_nao_tem_desfazer() {
    let mut t = Teste::novo();
    t.clicar("menu:saude");
    t.entregar(Pagina::Saude, saude());
    // os três reparos, sempre presentes; a tabela não tem caixinha; não há Desfazer nesta tela
    for reparo in ["reparo:dns", "reparo:impressao", "reparo:temporarios"] {
        assert!(t.j.retangulos.contains_key(reparo), "falta {reparo}");
    }
    assert!(!t.j.retangulos.contains_key("botao:desfazer"));
    assert!(!t.j.retangulos.contains_key("botao:desfazer_tudo"));
    assert!(t.marcas().is_empty());
    assert_eq!(t.texto("botao:primario"), "Verificar de novo");
    // o item com problema está na tabela (e vem antes dos outros: problema primeiro)
    assert!(t.j.retangulos.contains_key("linha:dns"));
    let (dns, kernel) = (t.retangulo("linha:dns"), t.retangulo("linha:kernel"));
    assert!(
        dns.top() < kernel.top(),
        "o problema deveria vir antes do que está OK"
    );
    // a descrição do item com problema aponta o reparo
    t.clicar("linha:dns");
    assert!(
        t.j.descricao()
            .contains("Reparo sugerido: \"Limpar cache DNS\""),
        "{}",
        t.j.descricao()
    );
    t.clicar("linha:cache");
    assert!(
        t.j.descricao().contains("tela Otimização"),
        "{}",
        t.j.descricao()
    );
    // cada reparo confirma antes de pedir a senha
    t.clicar("reparo:dns");
    {
        let c = t.confirmacao();
        assert_eq!(c.texto, Acao::LimparDns.confirmacao());
        assert_eq!(c.etapas[0].descricao(), "senha: dns-limpar");
    }
    t.clicar("botao:continuar");
    assert_eq!(t.ultimo_pedido(), "senha: dns-limpar");
    t.terminar_etapa(Fim::ok(1, 0));
    assert_eq!(
        t.resultado().map(|(_, m)| m),
        Some("Cache DNS limpo.".to_string())
    );
    // a página foi relida; a verificação continua sendo só leitura
    t.entregar(Pagina::Saude, saude());
    t.clicar("botao:primario");
    assert_eq!(t.ultimo_pedido(), "ler: saude");
    assert!(
        t.j.dados[Pagina::Saude.indice()].is_some(),
        "a tabela sumiu"
    );
}

#[test]
fn jogos_instala_o_que_falta_e_o_opcional_so_se_for_marcado() {
    let mut t = Teste::novo();
    t.clicar("menu:jogos");
    t.entregar(Pagina::Jogos, jogos());
    assert_eq!(t.marcas(), ["jg:Vulkan".to_string()]);
    assert_eq!(t.texto("botao:primario"), "Instalar 1 componente(s)");
    assert!(
        t.j.mensagem().0.contains("Faltam 1 componente"),
        "{}",
        t.j.mensagem().0
    );
    t.clicar("linha:jg:MangoHud");
    assert_eq!(t.texto("botao:primario"), "Instalar 2 componente(s)");
    assert!(t.j.descricao().contains("FPS"));
    // o que já está instalado não tem caixinha
    t.clicar("linha:jg:GameMode");
    assert_eq!(t.marcas().len(), 2);
    t.clicar("botao:primario");
    t.clicar("botao:continuar");
    assert_eq!(
        t.ultimo_pedido(),
        "senha: instalar mesa-vulkan-drivers mangohud"
    );
    t.terminar_etapa(Fim::ok(2, 0));
    assert_eq!(t.ultimo_pedido(), "ler: jogos");
}

#[test]
fn verificar_de_novo_mantem_a_tabela_antiga_na_tela() {
    let mut t = Teste::novo();
    t.entregar(Pagina::Drivers, drivers());
    t.clicar("botao:primario"); // "Verificar de novo" não é o texto aqui: há 2 marcados
    assert!(
        t.j.confirmacao.is_some(),
        "com itens marcados o botão principal instala"
    );
    t.clicar("botao:cancelar");
    t.clicar("botao:desmarcar_todos");
    assert_eq!(t.texto("botao:primario"), "Verificar de novo");
    t.clicar("botao:primario");
    assert!(t.j.confirmacao.is_none(), "verificar não pede confirmação");
    assert_eq!(t.ultimo_pedido(), "ler: drivers");
    assert!(
        t.j.dados[Pagina::Drivers.indice()].is_some(),
        "a tabela sumiu"
    );
    // enquanto relê, o botão principal fica desabilitado ("Verificando…")
    assert_eq!(t.texto("botao:primario"), "Verificando…");
    let n = t.pedidos().len();
    t.clicar("botao:primario");
    t.clicar("botao:firmware");
    assert_eq!(t.pedidos().len(), n);
    assert!(t.j.confirmacao.is_none());
}

#[test]
fn a_tabela_nao_salta_todas_as_linhas_tem_a_mesma_altura() {
    let mut t = Teste::novo();
    t.clicar("menu:otimiza");
    t.entregar(Pagina::Otimiza, otimizacao(RegistroUsuario::default()));
    let antes: Vec<(String, Rect)> =
        t.j.retangulos
            .iter()
            .filter(|(k, _)| k.starts_with("linha:"))
            .map(|(k, r)| (k.clone(), *r))
            .collect();
    assert_eq!(antes.len(), 8);
    // selecionar e desmarcar não muda onde nada está
    t.clicar("linha:perfil_desempenho");
    t.clicar("botao:desmarcar_todos");
    for (nome, rect) in &antes {
        assert_eq!(t.retangulo(nome), *rect, "a linha {nome} mudou de lugar");
    }
    // os botões da base também ficam onde estavam
    let base = t.retangulo("botao:desfazer_tudo");
    t.clicar("linha:swappiness");
    assert_eq!(t.retangulo("botao:desfazer_tudo"), base);
}

#[test]
fn os_simbolos_usados_na_tela_existem_na_fonte() {
    // sem glifo, o egui desenha um quadrado vazio no lugar do símbolo
    let ctx = egui::Context::default();
    // as fontes do sistema, como o eframe liga na janela de verdade
    ctx.add_font_provider(std::sync::Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
    let mut saida = ctx.run_ui(egui::RawInput::default(), |_| {});
    saida.textures_delta.clear();
    let simbolos = "✔⚠✖ℹ●○◐→…•—·☐";
    ctx.fonts_mut(|f| {
        for tamanho in [11.0, 13.0, 14.0] {
            for simbolo in simbolos.chars() {
                assert!(
                    f.has_glyphs(&FontId::proportional(tamanho), &simbolo.to_string()),
                    "falta o glifo {simbolo:?} em {tamanho}"
                );
            }
        }
    });
}

#[test]
fn texto_que_nao_cabe_e_cortado_com_reticencias() {
    let ctx = egui::Context::default();
    let mut saida = String::new();
    let mut quadro = ctx.run_ui(egui::RawInput::default(), |ui| {
        let fonte = FontId::proportional(13.0);
        let curto = tabela::texto_cortado(ui, "Kernel", &fonte, 200.0);
        assert_eq!(curto, "Kernel");
        let longo = tabela::texto_cortado(
            ui,
            "GP108GLM [NVIDIA RTX A400] com um nome muito comprido para a coluna",
            &fonte,
            150.0,
        );
        saida = longo;
    });
    quadro.textures_delta.clear();
    assert!(saida.ends_with('…'), "{saida}");
    assert!(saida.len() > 5 && saida.len() < 60, "{saida}");
}

#[test]
fn o_log_da_pagina_vai_para_detalhes() {
    let mut t = Teste::novo();
    t.entregar(Pagina::Drivers, drivers());
    let log: Vec<String> = t.j.log.iter().map(|l| l.texto.clone()).collect();
    assert!(log.iter().any(|l| l.contains("System Firmware")), "{log:?}");
    assert!(log.iter().any(|l| l.contains("nvidia-driver-570")));
    // a Otimização com o registro ilegível avisa no log e deixa os da sessão de fora
    t.clicar("menu:otimiza");
    let mut dados = match otimizacao(RegistroUsuario::default()) {
        Dados::Otimiza(p, _) => (p, EstadoSessao::default()),
        _ => unreachable!(),
    };
    dados.1.erro = Some("arquivo ilegível".to_string());
    t.entregar(Pagina::Otimiza, Dados::Otimiza(dados.0, dados.1));
    assert!(t
        .j
        .log
        .iter()
        .any(|l| l.erro && l.texto.contains("arquivo ilegível")));
    assert!(
        t.j.mensagem().0.contains("registro dos ajustes"),
        "{}",
        t.j.mensagem().0
    );
    let marcas: HashSet<String> = t.j.marcados[Pagina::Otimiza.indice()].clone();
    assert_eq!(
        marcas.len(),
        8,
        "marcar continua livre; aplicar é que filtra"
    );
    assert_eq!(t.texto("botao:primario"), "Aplicar 5 ajuste(s)");
    t.clicar("botao:primario");
    let c = t.confirmacao();
    assert_eq!(c.etapas.len(), 1);
    assert!(c.nota.contains("3 ajuste(s) da sua sessão"), "{}", c.nota);
}

#[test]
fn marcas_de_uma_pagina_nao_vazam_para_outra() {
    let mut t = Teste::novo();
    t.entregar(Pagina::Drivers, drivers());
    assert_eq!(t.j.marcados[Pagina::Drivers.indice()].len(), 2);
    t.clicar("menu:saude");
    t.clicar("menu:drivers");
    // voltar à página mantém as marcas; a Saúde nunca teve
    assert_eq!(t.j.marcados[Pagina::Drivers.indice()].len(), 2);
    assert!(t.j.marcados[Pagina::Saude.indice()].is_empty());
    assert_eq!(t.texto("botao:primario"), "Instalar 2 driver(s)");
}

#[test]
fn na_janela_minima_as_oito_linhas_cabem_inteiras_e_o_cartao_ja_aparece_carregando() {
    let mut t = Teste::novo();
    // antes de a página chegar, o cartão da tabela já ocupa o lugar dele (nada salta ao carregar)
    let cartao = t.retangulo("tabela");
    assert!(cartao.height() > 150.0, "{cartao:?}");
    assert!(
        t.j.mensagem().0.contains("Consultando"),
        "{}",
        t.j.mensagem().0
    );
    t.clicar("menu:otimiza");
    t.entregar(Pagina::Otimiza, otimizacao(RegistroUsuario::default()));
    let cartao = t.retangulo("tabela");
    // as oito linhas, com os três grupos, sem rolar
    for chave in ["swappiness", "cache_apt"] {
        let linha = t.retangulo(&format!("linha:{chave}"));
        assert!(
            linha.bottom() <= cartao.bottom() - 1.0,
            "{chave} ({linha:?}) passa do cartão ({cartao:?})"
        );
    }
    // clicar na última linha seleciona e mostra a descrição dela
    t.clicar("linha:cache_apt");
    assert!(t.j.descricao().contains("apt"), "{}", t.j.descricao());
}
