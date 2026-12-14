//! Os dados que a janela do Windows guarda depois de ler cada página e os pedidos que os botões
//! montam. Tudo aqui é função pura dos dados e das linhas marcadas — por isso os testes conferem
//! a contagem e o pedido sem abrir janela e sem tocar na máquina.
//!
//! A leitura de verdade (PowerShell, registro, downloads) fica em `threads.rs`, atrás das traits
//! do `dp-platform`; aqui ficam só as decisões que a janela do Windows mostra.

use std::collections::HashSet;

use dp_core::windows::drivers::{Candidato, Dispositivo};
use dp_core::windows::jogos::{pendentes, Item as ItemJogo, Status as StatusJogo};
use dp_core::windows::otimizacao::ItemLista;
use dp_core::windows::relatorio::{
    avisos_site_fabricante, recomendados as escolher_recomendados, Aviso, Estado,
};
use dp_core::windows::saude::{reparo as reparo_do_catalogo, Item as ItemSaude};

use crate::{Confirmacao, Contagem, Pagina, Pedido};

/// O que uma página mostra, depois de lida.
pub(crate) enum Dados {
    Drivers(Box<EstadoDrivers>),
    Jogos(Vec<ItemJogo>),
    Otimiza(Vec<ItemLista>),
    Saude(Vec<ItemSaude>),
    /// A página ainda não foi verificada (Drivers e Jogos só leem quando a pessoa pede, como o
    /// app do Windows; a Otimização e a Saúde leem ao abrir).
    NaoLido(Pagina),
    /// A leitura falhou (o scan sem internet, o diagnóstico fora do formato): a janela mostra a
    /// mensagem e a tabela fica vazia, como o aviso do app do Windows.
    Erro(String),
}

/// O resultado do `scan` na tela Drivers: os recomendados já escolhidos e os avisos do site.
pub(crate) struct EstadoDrivers {
    pub(crate) estado: Estado,
    /// Os pares `(dispositivo, candidato)` que o botão instala (os mesmos do `recomendados`).
    pub(crate) recomendados: Vec<(usize, usize)>,
    pub(crate) avisos: Vec<Aviso>,
}

impl EstadoDrivers {
    /// Guarda o estado já com os recomendados escolhidos (que preenchem o `alvo_id` usado na
    /// conferência da versão instalada) e os avisos do site do fabricante.
    pub(crate) fn novo(mut estado: Estado) -> Self {
        let recomendados = escolher_recomendados(&mut estado.devices);
        let avisos = avisos_site_fabricante(&estado.devices);
        EstadoDrivers {
            estado,
            recomendados,
            avisos,
        }
    }

    /// O dispositivo e o candidato de cada recomendado, na ordem do scan.
    pub(crate) fn candidatos(&self) -> impl Iterator<Item = (&Dispositivo, &Candidato)> {
        self.recomendados.iter().filter_map(|(di, ci)| {
            let dispositivo = self.estado.devices.get(*di)?;
            let candidato = dispositivo.candidatos.get(*ci)?;
            Some((dispositivo, candidato))
        })
    }
}

/// Uma ação que o pedido confirmado executa de verdade (cada uma é uma etapa da janela).
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone)]
pub(crate) enum Acao {
    InstalarDrivers(Vec<Candidato>),
    InstalarJogos(Vec<&'static str>),
    Aplicar(Vec<String>),
    Desfazer(Vec<String>),
    Reparo(&'static str),
}

/// O pedido montado: a confirmação que a pessoa lê e as ações que rodam depois do "Continuar".
pub(crate) struct PedidoPronto {
    pub(crate) confirmacao: Confirmacao,
    pub(crate) acoes: Vec<Acao>,
}

// --------------------------------------------------------------------------- chaves e marcação

pub(crate) fn chave_driver(cid: &str) -> String {
    format!("drv:{cid}")
}

pub(crate) fn chave_jogo(id: &str) -> String {
    format!("jg:{id}")
}

pub(crate) fn chave_saude(id: &str) -> String {
    format!("sd:{id}")
}

/// Se a linha dos Jogos tem caixinha (falta ou está desatualizada e dá para instalar).
pub(crate) fn marcavel_jogo(i: &ItemJogo) -> bool {
    i.instalavel && matches!(i.status, StatusJogo::Falta | StatusJogo::Desatualizado)
}

/// Se a linha da Otimização tem caixinha (não é "não se aplica" nem bloqueada pela empresa).
pub(crate) fn marcavel_otimiza(i: &ItemLista) -> bool {
    i.estado != "N/A" && i.bloqueado.is_empty()
}

/// O ``recomendados()`` do Python na tela Otimização: risco baixo/médio, ainda não ativo e
/// marcado como recomendado pelo catálogo.
fn recomendado_otimiza(i: &ItemLista) -> bool {
    matches!(i.risco.as_str(), "baixo" | "médio")
        && matches!(i.estado.as_str(), "PADRÃO" | "PARCIAL")
        && i.recomendado
        && marcavel_otimiza(i)
}

/// O que fica marcado ao abrir a página: o pendente dos Drivers e dos Jogos. Na Otimização nada
/// vem marcado (o app do Windows só marca os recomendados quando a pessoa pede); na Saúde, nada.
pub(crate) fn pre_marcados(dados: &Dados) -> HashSet<String> {
    match dados {
        Dados::Drivers(d) => d.candidatos().map(|(_, c)| chave_driver(&c.cid)).collect(),
        Dados::Jogos(itens) => pendentes(itens).into_iter().map(chave_jogo).collect(),
        Dados::Otimiza(_) | Dados::Saude(_) | Dados::NaoLido(_) | Dados::Erro(_) => HashSet::new(),
    }
}

/// O que o botão "Marcar recomendados" marca (na Otimização, o que o catálogo recomenda).
pub(crate) fn recomendados(dados: &Dados) -> HashSet<String> {
    match dados {
        Dados::Otimiza(itens) => itens
            .iter()
            .filter(|i| recomendado_otimiza(i))
            .map(|i| i.id.clone())
            .collect(),
        _ => HashSet::new(),
    }
}

/// Os botões secundários que só aparecem depois de a página ser lida: o relatório do scan (quando
/// existe) e o site do fabricante (quando há aviso da AMD). Antes da leitura não há nenhum.
pub(crate) fn extras(dados: &Dados) -> Vec<crate::BotaoExtra> {
    let Dados::Drivers(d) = dados else {
        return Vec::new();
    };
    let mut extras = Vec::new();
    if !d.estado.relatorio.trim().is_empty() {
        extras.push(crate::BotaoExtra {
            id: "relatorio",
            rotulo: "Ver relatório completo",
        });
    }
    if !d.avisos.is_empty() {
        extras.push(crate::BotaoExtra {
            id: "site",
            rotulo: "Abrir site da AMD",
        });
    }
    extras
}

// --------------------------------------------------------------------------- contagem dos botões

/// O que os botões da página contam com as linhas marcadas.
pub(crate) fn contagem(dados: &Dados, marcados: &HashSet<String>) -> Contagem {
    match dados {
        Dados::Drivers(d) => Contagem {
            primario: d
                .candidatos()
                .filter(|(_, c)| marcados.contains(&chave_driver(&c.cid)))
                .count(),
            ..Contagem::default()
        },
        Dados::Jogos(itens) => Contagem {
            primario: itens
                .iter()
                .filter(|i| marcavel_jogo(i) && marcados.contains(&chave_jogo(i.id)))
                .count(),
            faltam: pendentes(itens).len(),
            ..Contagem::default()
        },
        Dados::Otimiza(itens) => Contagem {
            primario: itens
                .iter()
                .filter(|i| marcavel_otimiza(i) && marcados.contains(&i.id))
                .count(),
            desfazer: itens
                .iter()
                .filter(|i| i.nosso && marcados.contains(&i.id))
                .count(),
            desfazer_tudo: itens.iter().filter(|i| i.nosso).count(),
            ..Contagem::default()
        },
        Dados::Saude(_) | Dados::NaoLido(_) | Dados::Erro(_) => Contagem::default(),
    }
}

// --------------------------------------------------------------------------- os pedidos

/// "• a\n• b"
fn lista(itens: &[String]) -> String {
    itens
        .iter()
        .map(|i| format!("• {i}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Monta o pedido. `Err` é o que dizer quando não há o que fazer (a janela só mostra a mensagem).
pub(crate) fn pedido(
    pedido: &Pedido,
    dados: &Dados,
    marcados: &HashSet<String>,
) -> Result<PedidoPronto, String> {
    match (pedido, dados) {
        (Pedido::Primario, Dados::Drivers(d)) => pedido_instalar(d, marcados),
        (Pedido::Primario, Dados::Jogos(itens)) => pedido_jogos(itens, marcados),
        (Pedido::Primario, Dados::Otimiza(itens)) => pedido_aplicar(itens, marcados),
        (Pedido::Desfazer, Dados::Otimiza(itens)) => pedido_desfazer(itens, marcados),
        (Pedido::DesfazerTudo, Dados::Otimiza(itens)) => pedido_desfazer_tudo(itens),
        (Pedido::Verificar, _) => Err("verificar não é um pedido com etapas".to_string()),
        (_, Dados::Erro(_)) => Err("a página não foi lida: verifique de novo".to_string()),
        (_, Dados::NaoLido(_)) => Err("clique em Verificar para ler a página".to_string()),
        (Pedido::Reparo(id), _) => pedido_reparo(id),
        (Pedido::Extra(_), _) => Err("esta página não tem botão extra".to_string()),
        (Pedido::Primario, _) => Err("esta página não instala nada".to_string()),
        (Pedido::Firmware, _) => Err("esta página não atualiza firmware".to_string()),
        (Pedido::Desfazer, _) | (Pedido::DesfazerTudo, _) => {
            Err("só a Otimização tem ajustes".to_string())
        }
    }
}

fn pedido_instalar(d: &EstadoDrivers, marcados: &HashSet<String>) -> Result<PedidoPronto, String> {
    let cs: Vec<Candidato> = d
        .candidatos()
        .filter(|(_, c)| marcados.contains(&chave_driver(&c.cid)))
        .map(|(_, c)| c.clone())
        .collect();
    if cs.is_empty() {
        return Err("Nada marcado para instalar.".to_string());
    }
    let n = cs.len();
    let mut confirmacao = Confirmacao::nova(
        "Instalar drivers",
        format!(
            "Vamos criar um ponto de restauração e instalar {n} driver(s).\n\nA tela pode piscar e \
             a internet pode cair por alguns segundos durante a instalação. Não desligue o \
             computador."
        ),
    );
    confirmacao.total = n;
    confirmacao.feito = format!("{n} driver(s) instalado(s).");
    confirmacao.vazio = "Nada foi instalado.".to_string();
    Ok(PedidoPronto {
        confirmacao,
        acoes: vec![Acao::InstalarDrivers(cs)],
    })
}

fn pedido_jogos(itens: &[ItemJogo], marcados: &HashSet<String>) -> Result<PedidoPronto, String> {
    let ids: Vec<&'static str> = itens
        .iter()
        .filter(|i| marcavel_jogo(i) && marcados.contains(&chave_jogo(i.id)))
        .map(|i| i.id)
        .collect();
    if ids.is_empty() {
        return Err("Nada marcado para instalar.".to_string());
    }
    let n = ids.len();
    let mut confirmacao = Confirmacao::nova(
        "Instalar componentes",
        format!(
            "Vamos baixar e instalar {n} componente(s) direto da Microsoft (OpenAL: Creative). \
             Pode levar alguns minutos."
        ),
    );
    confirmacao.total = n;
    confirmacao.feito = format!("{n} componente(s) instalado(s).");
    confirmacao.vazio = "Nada foi instalado.".to_string();
    Ok(PedidoPronto {
        confirmacao,
        acoes: vec![Acao::InstalarJogos(ids)],
    })
}

fn pedido_aplicar(itens: &[ItemLista], marcados: &HashSet<String>) -> Result<PedidoPronto, String> {
    let ids: Vec<String> = itens
        .iter()
        .filter(|i| marcavel_otimiza(i) && marcados.contains(&i.id))
        .map(|i| i.id.clone())
        .collect();
    if ids.is_empty() {
        return Err("Marque pelo menos um ajuste (clique na caixinha).".to_string());
    }
    let fortes: Vec<&ItemLista> = itens
        .iter()
        .filter(|i| ids.contains(&i.id) && (i.risco == "alto" || i.seguranca))
        .collect();
    let mut texto = format!("Aplicar {} ajuste(s)?", ids.len());
    if !fortes.is_empty() {
        texto.push_str("\n\nAtenção, ajustes de risco ALTO:\n");
        texto.push_str(
            &fortes
                .iter()
                .map(|a| format!("• {}", a.nome))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        texto.push_str(
            "\n\nLeia a descrição de cada um. Se algo der errado, use Desfazer (ou o ponto de \
             restauração).",
        );
    }
    let n = ids.len();
    let mut confirmacao = Confirmacao::nova("Otimização avançada", texto);
    confirmacao.total = n;
    confirmacao.feito = format!("{n} ajuste(s) concluído(s).");
    confirmacao.vazio = "Nada foi aplicado.".to_string();
    Ok(PedidoPronto {
        confirmacao,
        acoes: vec![Acao::Aplicar(ids)],
    })
}

fn pedido_desfazer(
    itens: &[ItemLista],
    marcados: &HashSet<String>,
) -> Result<PedidoPronto, String> {
    let alvo: Vec<&ItemLista> = itens
        .iter()
        .filter(|i| i.nosso && marcados.contains(&i.id))
        .collect();
    if alvo.is_empty() {
        return Err(
            "Os ajustes marcados não foram aplicados pelo app: não há o que desfazer.".to_string(),
        );
    }
    let ids: Vec<String> = alvo.iter().map(|i| i.id.clone()).collect();
    let itens_texto: Vec<String> = alvo.iter().map(|i| i.nome.clone()).collect();
    let n = ids.len();
    let mut confirmacao = Confirmacao::nova(
        format!("Desfazer {n} ajuste(s)?"),
        format!(
            "Vamos devolver ao valor de antes:\n{}\n\nNada mais é mudado.",
            lista(&itens_texto)
        ),
    );
    confirmacao.total = n;
    confirmacao.feito = "Desfeito: o que o app tinha mudado nos ajustes marcados voltou ao valor \
                         de antes."
        .to_string();
    confirmacao.vazio =
        "Nada para desfazer: os ajustes marcados não tinham sido mudados pelo app.".to_string();
    Ok(PedidoPronto {
        confirmacao,
        acoes: vec![Acao::Desfazer(ids)],
    })
}

fn pedido_desfazer_tudo(itens: &[ItemLista]) -> Result<PedidoPronto, String> {
    let ids: Vec<String> = itens
        .iter()
        .filter(|i| i.nosso)
        .map(|i| i.id.clone())
        .collect();
    if ids.is_empty() {
        return Err("Nenhum ajuste desta tela foi aplicado por este programa.".to_string());
    }
    let n = ids.len();
    let mut confirmacao = Confirmacao::nova(
        "Desfazer tudo",
        format!("Voltar {n} ajuste(s) ao valor original?"),
    );
    confirmacao.total = n;
    confirmacao.feito = "Desfazer concluído: o que o app tinha mudado nesta tela voltou ao valor \
                         de antes."
        .to_string();
    confirmacao.vazio =
        "Nada para desfazer: nenhum ajuste desta tela foi aplicado pelo app.".to_string();
    Ok(PedidoPronto {
        confirmacao,
        acoes: vec![Acao::Desfazer(ids)],
    })
}

fn pedido_reparo(id: &'static str) -> Result<PedidoPronto, String> {
    let r = reparo_do_catalogo(id).ok_or_else(|| "reparo desconhecido".to_string())?;
    let mut texto = format!("{}\n\nTempo: {}.", r.desc, r.tempo);
    if r.reboot {
        texto.push_str("\nPode pedir para reiniciar no final.");
    }
    texto.push_str("\n\nContinuar?");
    let mut confirmacao = Confirmacao::nova(r.nome, texto);
    confirmacao.total = 1;
    confirmacao.feito = format!("{}: concluído.", r.nome);
    Ok(PedidoPronto {
        confirmacao,
        acoes: vec![Acao::Reparo(id)],
    })
}

// --------------------------------------------------------------------------- testes

#[cfg(test)]
mod testes {
    use super::*;
    use dp_core::windows::drivers::{Dispositivo, Origem, Status};
    use dp_core::windows::inventario::Computador;
    use dp_core::windows::jogos::{Item as ItemJogo, Status as StatusJogo};
    use dp_core::windows::relatorio::Estado;
    use dp_core::windows::saude::Situacao;

    fn candidato(cid: &str, versao: &str) -> Candidato {
        Candidato {
            cid: cid.to_string(),
            versao: Some(versao.to_string()),
            titulo: format!("Driver {cid}"),
            nome_fonte: "Lenovo (OEM)".to_string(),
            origem: Origem::Oem,
            ..Candidato::default()
        }
    }

    fn drivers() -> Dados {
        let mut estado = Estado {
            computador: Computador::default(),
            ..Estado::default()
        };
        estado.devices = vec![
            Dispositivo {
                id: "PCI\\VEN_10DE".to_string(),
                nome: "Placa de vídeo".to_string(),
                status: Status::Atualizar,
                versao: Some("31.0.15.3623".to_string()),
                candidatos: vec![candidato("LEN:1", "32.0.15.6094")],
                melhor: Some(0),
                ..Dispositivo::default()
            },
            Dispositivo {
                id: "PCI\\VEN_10EC".to_string(),
                nome: "Rede".to_string(),
                status: Status::Ok,
                versao: Some("10.50.0".to_string()),
                ..Dispositivo::default()
            },
        ];
        Dados::Drivers(Box::new(EstadoDrivers::novo(estado)))
    }

    fn jogo(id: &'static str, status: StatusJogo, instalavel: bool, opcional: bool) -> ItemJogo {
        ItemJogo {
            id,
            nome: id,
            grupo: "Grupo",
            status,
            detalhe: String::new(),
            desc: "descrição",
            opcional,
            instalavel,
        }
    }

    fn jogos() -> Dados {
        Dados::Jogos(vec![
            jogo("vc2022x64", StatusJogo::Falta, true, false),
            jogo("vulkan", StatusJogo::Info, false, false),
            jogo("mfplat", StatusJogo::Ok, true, false),
            jogo("opcional", StatusJogo::Falta, true, true),
            jogo("d3dx9", StatusJogo::Desatualizado, true, false),
        ])
    }

    fn ajuste(id: &str, risco: &str, estado: &str) -> ItemLista {
        ItemLista {
            id: id.to_string(),
            nome: id.to_string(),
            cat: "Categoria".to_string(),
            risco: risco.to_string(),
            estado: estado.to_string(),
            desc: "descrição".to_string(),
            reboot: false,
            seguranca: false,
            nosso: false,
            reiniciar: false,
            bloqueado: String::new(),
            recomendado: true,
        }
    }

    fn otimizacao() -> Dados {
        let mut nosso = ajuste("mouse", "baixo", "ATIVO");
        nosso.nosso = true;
        Dados::Otimiza(vec![
            ajuste("swappiness", "baixo", "PADRÃO"),
            ajuste("alto", "alto", "PADRÃO"),
            ajuste("parcial", "médio", "PARCIAL"),
            ajuste("inativo", "baixo", "ATIVO"),
            ajuste("nao", "baixo", "N/A"),
            nosso,
        ])
    }

    fn saude() -> Dados {
        Dados::Saude(vec![ItemSaude {
            grupo: "Rede",
            id: "dns".to_string(),
            nome: "DNS".to_string(),
            status: Situacao::Atencao,
            detalhe: "falhou".to_string(),
            dica: "dica".to_string(),
            reparo: Some("dns"),
            ajuste: None,
        }])
    }

    fn etapas(p: &PedidoPronto) -> Vec<String> {
        p.acoes.iter().map(|a| format!("{a:?}")).collect()
    }

    #[test]
    fn drivers_marca_os_recomendados_e_instala_so_o_marcado() {
        let d = drivers();
        let pre = pre_marcados(&d);
        assert_eq!(pre, [chave_driver("LEN:1")].into_iter().collect());
        assert_eq!(contagem(&d, &pre).primario, 1);
        let p = pedido(&Pedido::Primario, &d, &pre).unwrap();
        assert_eq!(etapas(&p).len(), 1);
        assert!(p.confirmacao.texto.contains("1 driver(s)"));
        // nada marcado: não há pedido
        assert!(pedido(&Pedido::Primario, &d, &HashSet::new()).is_err());
        // o dispositivo em dia não vira linha de recomendado
        if let Dados::Drivers(ed) = &d {
            assert_eq!(ed.candidatos().count(), 1);
        }
    }

    #[test]
    fn jogos_marca_o_que_falta_e_nao_o_opcional() {
        let d = jogos();
        let pre = pre_marcados(&d);
        assert_eq!(
            pre,
            [chave_jogo("vc2022x64"), chave_jogo("d3dx9")]
                .into_iter()
                .collect()
        );
        assert_eq!(contagem(&d, &pre).primario, 2);
        assert_eq!(contagem(&d, &pre).faltam, 2);
        let p = pedido(&Pedido::Primario, &d, &pre).unwrap();
        assert_eq!(etapas(&p).len(), 1);
        assert!(p.confirmacao.texto.contains("2 componente(s)"));
    }

    #[test]
    fn otimizacao_nao_marca_nada_ao_abrir_e_recomenda_o_seguro() {
        let d = otimizacao();
        // o app do Windows abre com tudo desmarcado...
        assert!(pre_marcados(&d).is_empty());
        // ...e o botão "Marcar recomendados" marca o risco baixo/médio que ainda não está ativo
        assert_eq!(
            recomendados(&d),
            ["swappiness".to_string(), "parcial".to_string()]
                .into_iter()
                .collect()
        );
        let pre = recomendados(&d);
        assert_eq!(contagem(&d, &pre).primario, 2);
        let p = pedido(&Pedido::Primario, &d, &pre).unwrap();
        assert_eq!(etapas(&p).len(), 1);
        // risco alto marcado entra no aviso
        let alto: HashSet<String> = ["alto".to_string()].into_iter().collect();
        let p = pedido(&Pedido::Primario, &d, &alto).unwrap();
        assert!(p.confirmacao.texto.contains("risco ALTO"));
    }

    #[test]
    fn a_pagina_que_nao_foi_lida_recusa_pedidos() {
        let d = Dados::Erro("sem internet".to_string());
        let vazio = HashSet::new();
        assert!(pre_marcados(&d).is_empty());
        assert!(recomendados(&d).is_empty());
        assert_eq!(contagem(&d, &vazio), Contagem::default());
        assert!(pedido(&Pedido::Primario, &d, &vazio).is_err());
        assert!(pedido(&Pedido::Reparo("dns"), &d, &vazio).is_err());
        // antes de a pessoa clicar em Verificar, nada é instalado nem contado
        let d = Dados::NaoLido(Pagina::Jogos);
        assert!(pre_marcados(&d).is_empty());
        assert_eq!(contagem(&d, &vazio), Contagem::default());
        assert!(pedido(&Pedido::Primario, &d, &vazio).is_err());
    }

    #[test]
    fn os_extras_do_drivers_so_aparecem_depois_da_leitura() {
        // antes de verificar não há relatório nem site
        assert!(extras(&Dados::NaoLido(Pagina::Drivers)).is_empty());
        // um estado sem relatório e sem aviso não mostra nenhum botão extra
        let mut d = drivers();
        assert!(extras(&d).is_empty());
        if let Dados::Drivers(ed) = &mut d {
            ed.estado.relatorio = r"C:\Users\ana\DriverPrecision\saida\relatorio.html".to_string();
        }
        let e = extras(&d);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].id, "relatorio");
        if let Dados::Drivers(ed) = &mut d {
            ed.avisos.push(Aviso {
                peca: "Vídeo".to_string(),
                versao: Some("25.1.1".to_string()),
                fabricante: Some("AMD".to_string()),
                pagina: "https://www.amd.com/pt/support".to_string(),
            });
        }
        let e = extras(&d);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].id, "relatorio");
        assert_eq!(e[1].id, "site");
        // os extras não aparecem em nenhuma outra página
        assert!(extras(&jogos()).is_empty());
        assert!(extras(&otimizacao()).is_empty());
    }

    #[test]
    fn desfazer_so_o_que_o_app_aplicou() {
        let d = otimizacao();
        let pre = pre_marcados(&d);
        // nada recomendado foi aplicado pelo app: o Desfazer recusa
        assert!(pedido(&Pedido::Desfazer, &d, &pre).is_err());
        let nosso: HashSet<String> = ["mouse".to_string()].into_iter().collect();
        assert_eq!(contagem(&d, &nosso).desfazer, 1);
        // "Desfazer tudo" não exige marcar nada: conta o que o app aplicou nesta tela
        assert_eq!(contagem(&d, &HashSet::new()).desfazer_tudo, 1);
        let p = pedido(&Pedido::Desfazer, &d, &nosso).unwrap();
        assert_eq!(etapas(&p).len(), 1);
        let p = pedido(&Pedido::DesfazerTudo, &d, &HashSet::new()).unwrap();
        assert_eq!(etapas(&p).len(), 1);
        // sem nada aplicado, "Desfazer tudo" recusa
        let vazio = Dados::Otimiza(vec![ajuste("x", "baixo", "PADRÃO")]);
        assert!(pedido(&Pedido::DesfazerTudo, &vazio, &HashSet::new()).is_err());
    }

    #[test]
    fn os_reparos_da_saude_sao_uma_etapa_cada() {
        let d = saude();
        assert!(pre_marcados(&d).is_empty());
        assert_eq!(contagem(&d, &HashSet::new()), Contagem::default());
        for id in [
            "dns",
            "spooler",
            "temp",
            "chkdsk",
            "sfc",
            "dism",
            "rede_reset",
        ] {
            let p = pedido(&Pedido::Reparo(id), &d, &HashSet::new()).unwrap();
            assert_eq!(etapas(&p), [format!("Reparo(\"{id}\")")]);
            assert_eq!(p.confirmacao.total, 1);
        }
        assert!(pedido(&Pedido::Reparo("nao-existe"), &d, &HashSet::new()).is_err());
    }

    #[test]
    fn pedido_de_botao_que_nao_existe_na_pagina_e_recusado() {
        let d = drivers();
        let vazio = HashSet::new();
        assert!(pedido(&Pedido::Verificar, &d, &vazio).is_err());
        assert!(pedido(&Pedido::Extra("relatorio"), &d, &vazio).is_err());
        assert!(pedido(&Pedido::Desfazer, &d, &vazio).is_err());
        assert!(pedido(&Pedido::Firmware, &d, &vazio).is_err());
        assert!(pedido(&Pedido::Primario, &saude(), &vazio).is_err());
    }

    #[test]
    fn o_reparo_da_saude_e_o_mesmo_do_catalogo() {
        // garante que o módulo usa o texto do catálogo do `dp-core`
        assert!(reparo_do_catalogo("dns").is_some());
        assert!(reparo_do_catalogo("nao-existe").is_none());
    }
}
