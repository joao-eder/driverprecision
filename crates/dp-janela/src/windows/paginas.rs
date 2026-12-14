//! O que cada página do Windows mostra: os textos do menu e do cabeçalho, as colunas, a tabela, a
//! mensagem de estado, os avisos e o log de "Detalhes". Nada aqui muda o sistema.

use std::collections::{HashMap, VecDeque};
use std::sync::OnceLock;

use dp_core::windows::drivers::{Candidato, Origem, Status};
use dp_core::windows::jogos::{Item as ItemJogo, Status as StatusJogo};
use dp_core::windows::otimizacao::{por_id as ajuste_por_id, ItemLista};
use dp_core::windows::relatorio::resumo_console;
use dp_core::windows::saude::{reparo as reparo_do_catalogo, Item as ItemSaude, Situacao};
use eframe::egui::Color32;
use regex::Regex;

use super::dados::{
    chave_driver, chave_jogo, chave_saude, marcavel_jogo, marcavel_otimiza, pre_marcados,
    recomendados, Dados, EstadoDrivers,
};
use crate::log::LinhaLog;
use crate::{
    item, Celula, Grade, InfoPagina, Leitura, LinhaTela, Pagina, Tom, APAGADO, LARANJA, SUAVE,
    TEXTO, VERDE, VERMELHO,
};

/// As colunas de cada tabela (as mesmas do app do Windows).
const GRADE_DRIVERS: Grade = Grade {
    cabecalhos: &[
        "",
        "Peça do computador",
        "Versão atual",
        "Nova versão",
        "Driver de",
    ],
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

/// Os sete reparos da Saúde, na ordem do Windows (o mesmo catálogo do `dp-core`).
const REPAROS_INFO: [(&str, &str); 7] = [
    ("dns", "Limpar DNS"),
    ("spooler", "Destravar impressão"),
    ("temp", "Limpar temporários"),
    ("chkdsk", "Verificar disco"),
    ("sfc", "Reparar sistema"),
    ("dism", "Reparar imagem"),
    ("rede_reset", "Redefinir rede"),
];

fn grade_da(pagina: Pagina) -> &'static Grade {
    match pagina {
        Pagina::Drivers => &GRADE_DRIVERS,
        Pagina::Jogos => &GRADE_JOGOS,
        Pagina::Otimiza | Pagina::Escritorio => &GRADE_OTIMIZA,
        Pagina::Saude => &GRADE_SAUDE,
    }
}

/// O nome no menu lateral e a descrição pequena embaixo dele (os do app do Windows).
fn menu(pagina: Pagina) -> (&'static str, &'static str) {
    match pagina {
        Pagina::Drivers => ("Drivers", "Atualizar pelo fabricante"),
        Pagina::Jogos => ("Jogos", "DirectX, Visual C++ e cia."),
        Pagina::Otimiza => ("Otimização", "Ajustes para jogar"),
        Pagina::Escritorio => ("Escritório", "Abas, planilhas e rede"),
        Pagina::Saude => ("Saúde do PC", "Segurança e reparos"),
    }
}

fn titulo(pagina: Pagina) -> &'static str {
    match pagina {
        Pagina::Drivers => "Drivers do seu computador",
        Pagina::Jogos => "Pronto para jogar?",
        Pagina::Otimiza => "Otimização avançada",
        Pagina::Escritorio => "Escritório",
        Pagina::Saude => "Saúde do PC",
    }
}

fn sub(pagina: Pagina) -> &'static str {
    match pagina {
        Pagina::Drivers => {
            "Encontra e instala o driver certo de cada peça, direto do fabricante. Nada de driver \
             genérico."
        }
        Pagina::Jogos => {
            "Verifica os componentes que os jogos precisam para abrir — independe da placa de \
             vídeo. Sem eles aparecem erros como 'MSVCP140.dll não encontrado', 'd3dx9_43.dll \
             ausente' ou o jogo simplesmente fecha."
        }
        Pagina::Otimiza => {
            "Ajustes profundos do Windows para jogos. Marque o que quer aplicar. Antes de mexer, o \
             valor original de cada configuração é guardado (e, com a Proteção do sistema ligada, \
             é criado um ponto de restauração) — tudo pode ser desfeito por aqui."
        }
        Pagina::Escritorio => {
            "Para trabalhar com muitas abas, planilhas (Excel, Google Planilhas, LibreOffice), \
             pastas e impressoras da rede e VPN, com mais segurança. O valor original de cada \
             configuração é guardado e tudo pode ser desfeito."
        }
        Pagina::Saude => {
            "Segurança, integridade do Windows, memória e rede numa olhada só. A verificação só \
             lê; nada é alterado até você clicar num reparo."
        }
    }
}

fn carregando(pagina: Pagina) -> &'static str {
    match pagina {
        Pagina::Drivers => "Verificando o hardware e procurando os drivers certos…",
        Pagina::Jogos => "Verificando componentes…",
        Pagina::Otimiza | Pagina::Escritorio => "Lendo configurações atuais…",
        Pagina::Saude => "Verificando segurança, disco, memória e rede (até 1 minuto)…",
    }
}

fn dica(pagina: Pagina) -> &'static str {
    match pagina {
        Pagina::Drivers => {
            "Clique numa linha para marcar ou desmarcar e ver o detalhe. O que foi encontrado já \
             vem marcado."
        }
        Pagina::Jogos => {
            "Clique numa linha para marcar ou desmarcar e ver o que o componente faz. O que falta \
             já vem marcado."
        }
        Pagina::Otimiza | Pagina::Escritorio => "Clique num ajuste para ver o que ele faz.",
        Pagina::Saude => {
            "Clique num item para ver a dica. Passe o mouse num reparo para ver o que ele faz."
        }
    }
}

/// Os textos e as colunas de uma página, antes de ela ser lida.
pub(crate) fn info(pagina: Pagina, admin: bool) -> InfoPagina {
    let otimiza = matches!(pagina, Pagina::Otimiza | Pagina::Escritorio);
    InfoPagina {
        menu: menu(pagina),
        titulo: titulo(pagina),
        sub: sub(pagina),
        carregando: carregando(pagina),
        dica: dica(pagina),
        grade: grade_da(pagina),
        tem_marcadores: pagina != Pagina::Saude,
        recomendados: otimiza,
        tem_firmware: false,
        tem_desfazer: otimiza,
        reparos: if pagina == Pagina::Saude {
            &REPAROS_INFO
        } else {
            &[]
        },
        extras: Vec::new(),
        admin,
        vazio: "Verificar de novo",
    }
}

/// A mensagem extra quando o processo não está elevado: a Otimização avisa, como o Python.
fn aviso_sem_admin(pagina: Pagina) -> Option<&'static str> {
    match pagina {
        Pagina::Otimiza | Pagina::Escritorio => {
            Some("Abra o programa como administrador para aplicar ajustes.")
        }
        Pagina::Drivers | Pagina::Jogos | Pagina::Saude => None,
    }
}

// --------------------------------------------------------------------------- Estados e rótulos

fn situacao(status: Situacao) -> (&'static str, Color32) {
    match status {
        Situacao::Ok => ("✔ OK", TEXTO),
        Situacao::Atencao => ("⚠ Atenção", LARANJA),
        Situacao::Problema => ("✖ Problema", VERMELHO),
        Situacao::Info => ("ℹ Informação", SUAVE),
    }
}

/// Ordem de gravidade da Saúde (a do Windows: problema primeiro).
fn peso(status: Situacao) -> u8 {
    match status {
        Situacao::Problema => 0,
        Situacao::Atencao => 1,
        Situacao::Info => 2,
        Situacao::Ok => 3,
    }
}

fn simbolo(status: Situacao) -> &'static str {
    match status {
        Situacao::Ok => "✔",
        Situacao::Atencao => "⚠",
        Situacao::Problema => "✖",
        Situacao::Info => "ℹ",
    }
}

fn rotulo_jogo(status: StatusJogo) -> (&'static str, Color32) {
    match status {
        StatusJogo::Ok => ("✔ Instalado", TEXTO),
        StatusJogo::Falta => ("✖ Falta", VERMELHO),
        StatusJogo::Desatualizado => ("⚠ Desatualizado", LARANJA),
        StatusJogo::Info => ("ℹ Informação", SUAVE),
    }
}

fn rotulo_estado(estado: &str) -> &str {
    match estado {
        "ATIVO" => "● Ativo",
        "PADRÃO" => "○ Padrão",
        "PARCIAL" => "◐ Parcial",
        "N/A" => "— Não se aplica",
        outro => outro,
    }
}

fn cor_do_estado(estado: &str) -> Color32 {
    match estado {
        "ATIVO" => VERDE,
        "PADRÃO" => TEXTO,
        "PARCIAL" => LARANJA,
        _ => APAGADO,
    }
}

fn estado_da_linha(i: &ItemLista) -> String {
    let mut texto = rotulo_estado(&i.estado).to_string();
    if i.reiniciar {
        texto.push_str("  ↻ reinicie");
    }
    if i.bloqueado.starts_with("PC gerenciado") {
        texto.push_str("  🔒 empresa");
    }
    texto
}

/// A primeira letra em maiúscula ("bloqueado" → "Bloqueado").
fn maiuscula(texto: &str) -> String {
    let mut chars = texto.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

// --------------------------------------------------------------------------- origem do driver

/// `re.sub(r",? (Inc|Corporation|Corp|Co|Ltd|Semiconductor)\.?.*$", "", provider, re.I)`.
fn re_sufixo() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i),? (Inc|Corporation|Corp|Co|Ltd|Semiconductor)\.?.*$")
            .expect("expressão do sufixo corporativo válida")
    })
}

/// A coluna "Driver de" do app do Windows (o fabricante do PC, o da peça ou a Microsoft).
fn origem(c: &Candidato) -> String {
    if c.origem == Origem::Oem {
        return c
            .nome_fonte
            .split(" (")
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
    }
    let provedor = c.provedor.as_deref().unwrap_or("");
    let quem = re_sufixo().replace(provedor, "").trim().to_string();
    match quem.to_lowercase().as_str() {
        "advanced micro devices" => "AMD".to_string(),
        "realtek" => "Realtek".to_string(),
        "intel" => "Intel".to_string(),
        _ if quem.is_empty() => "Microsoft (WHQL)".to_string(),
        _ => quem,
    }
}

// --------------------------------------------------------------------------- linhas da tabela

fn linhas_drivers(d: &EstadoDrivers) -> Vec<LinhaTela> {
    let mut linhas: Vec<LinhaTela> = Vec::new();
    for (dispositivo, candidato) in d.candidatos() {
        let atual = dispositivo.versao.as_deref().unwrap_or("nenhum");
        let nova = candidato
            .versao
            .as_deref()
            .or(candidato.versao_pacote.as_deref())
            .unwrap_or("?");
        let fonte = origem(candidato);
        linhas.push(item(
            chave_driver(&candidato.cid),
            true,
            vec![
                Celula::vazia(),
                Celula::nova(&dispositivo.nome, TEXTO),
                Celula::nova(atual, SUAVE),
                Celula::nova(nova, VERDE),
                Celula::nova(&fonte, SUAVE),
            ],
            format!(
                "{} — {}. Versão atual: {}; nova versão: {}. Driver de {}. A tela pode piscar e a \
                 internet pode cair por alguns segundos durante a instalação; não desligue o \
                 computador.",
                dispositivo.nome, candidato.titulo, atual, nova, fonte
            ),
        ));
    }
    if linhas.is_empty() {
        linhas.push(item(
            "nada".to_string(),
            false,
            vec![
                Celula::vazia(),
                Celula::nova("Nenhum driver pendente", SUAVE),
                Celula::vazia(),
                Celula::vazia(),
                Celula::vazia(),
            ],
            "✔ Os drivers deste computador estão em dia. Rode \"Verificar de novo\" quando quiser \
             conferir."
                .to_string(),
        ));
    }
    linhas
}

fn linhas_jogos(itens: &[ItemJogo]) -> Vec<LinhaTela> {
    itens
        .iter()
        .map(|i| {
            let nome = if i.opcional {
                format!("{}  (opcional)", i.nome)
            } else {
                i.nome.to_string()
            };
            let (situacao, cor) = rotulo_jogo(i.status);
            item(
                chave_jogo(i.id),
                marcavel_jogo(i),
                vec![
                    Celula::vazia(),
                    Celula::nova(
                        nome,
                        if i.status == StatusJogo::Ok {
                            TEXTO
                        } else {
                            Color32::WHITE
                        },
                    ),
                    Celula::nova(situacao, cor),
                    Celula::nova(&i.detalhe, SUAVE),
                ],
                i.desc.to_string(),
            )
        })
        .collect()
}

fn linhas_otimiza(itens: &[ItemLista]) -> Vec<LinhaTela> {
    let mut linhas: Vec<LinhaTela> = Vec::new();
    let mut categoria = "";
    for i in itens {
        if i.cat != categoria {
            categoria = &i.cat;
            linhas.push(LinhaTela::Categoria(categoria.to_string()));
        }
        let nome = if i.seguranca {
            format!("{}  ⚠ reduz segurança", i.nome)
        } else {
            i.nome.clone()
        };
        let mut descricao = format!("{} — risco {}. {}{}", i.nome, i.risco, i.desc, {
            if i.reiniciar {
                " Aguardando você reiniciar o PC."
            } else if i.reboot {
                " Precisa reiniciar para valer."
            } else {
                ""
            }
        });
        if !i.bloqueado.is_empty() {
            descricao.push_str(&format!(" [{}.]", maiuscula(&i.bloqueado)));
        }
        linhas.push(item(
            i.id.clone(),
            marcavel_otimiza(i),
            vec![
                Celula::vazia(),
                Celula::nova(&nome, if marcavel_otimiza(i) { TEXTO } else { APAGADO }),
                Celula::nova(&i.risco, if i.risco == "alto" { VERMELHO } else { TEXTO }),
                Celula::nova(estado_da_linha(i), cor_do_estado(&i.estado)),
            ],
            descricao,
        ));
    }
    linhas
}

fn linhas_saude(itens: &[ItemSaude]) -> Vec<LinhaTela> {
    // os grupos e os itens em ordem de gravidade: o que precisa de ação primeiro
    let mut pior: HashMap<&str, u8> = HashMap::new();
    for i in itens {
        let e = pior.entry(i.grupo).or_insert(u8::MAX);
        *e = (*e).min(peso(i.status));
    }
    let mut ordenados: Vec<&ItemSaude> = itens.iter().collect();
    ordenados.sort_by_key(|i| (pior.get(i.grupo).copied().unwrap_or(2), peso(i.status)));
    let mut linhas: Vec<LinhaTela> = Vec::new();
    let mut grupo = "";
    for i in &ordenados {
        if i.grupo != grupo {
            grupo = i.grupo;
            linhas.push(LinhaTela::Categoria(grupo.to_string()));
        }
        let (rotulo, cor) = situacao(i.status);
        let mut descricao = format!("{}: {}.", i.nome, i.detalhe);
        if !i.dica.is_empty() {
            descricao.push_str(&format!(" {}", i.dica));
        }
        if let Some(id) = i.reparo {
            if let Some(r) = reparo_do_catalogo(id) {
                descricao.push_str(&format!(" → Reparo sugerido: {}.", r.nome));
            }
        }
        if let Some(id) = i.ajuste {
            if let Some(a) = ajuste_por_id(id) {
                descricao.push_str(&format!(" → Ajuste: {} (tela Escritório).", a.nome));
            }
        }
        linhas.push(item(
            chave_saude(&i.id),
            false,
            vec![
                Celula::nova(&i.nome, TEXTO),
                Celula::nova(rotulo, cor),
                Celula::nova(
                    &i.detalhe,
                    if i.status == Situacao::Ok {
                        SUAVE
                    } else {
                        TEXTO
                    },
                ),
            ],
            descricao,
        ));
    }
    linhas
}

fn tela(pagina: Pagina, dados: &Dados) -> crate::Tela {
    match dados {
        Dados::Drivers(d) => crate::Tela {
            grade: &GRADE_DRIVERS,
            linhas: linhas_drivers(d),
        },
        Dados::Jogos(itens) => crate::Tela {
            grade: &GRADE_JOGOS,
            linhas: linhas_jogos(itens),
        },
        Dados::Otimiza(itens) => crate::Tela {
            grade: &GRADE_OTIMIZA,
            linhas: linhas_otimiza(itens),
        },
        Dados::Saude(itens) => crate::Tela {
            grade: &GRADE_SAUDE,
            linhas: linhas_saude(itens),
        },
        Dados::NaoLido(_) | Dados::Erro(_) => crate::Tela {
            grade: grade_da(pagina),
            linhas: Vec::new(),
        },
    }
}

// --------------------------------------------------------------------------- mensagem e log

fn msg_saude(itens: &[ItemSaude]) -> (String, Tom) {
    let problemas = itens
        .iter()
        .filter(|i| i.status == Situacao::Problema)
        .count();
    let avisos = itens
        .iter()
        .filter(|i| i.status == Situacao::Atencao)
        .count();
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
            Tom::Aviso,
        )
    } else {
        ("✔ Tudo em ordem neste PC.".to_string(), Tom::Ok)
    }
}

fn mensagem(pagina: Pagina, dados: &Dados, admin: bool) -> (String, Tom) {
    if !admin {
        if let Some(aviso) = aviso_sem_admin(pagina) {
            return (aviso.to_string(), Tom::Aviso);
        }
    }
    match dados {
        Dados::Drivers(d) => {
            let n = d.recomendados.len();
            if n > 0 {
                (
                    format!("Encontramos {n} driver(s) para instalar ou atualizar."),
                    Tom::Info,
                )
            } else {
                (
                    "✔ Tudo certo! Os drivers deste computador estão em dia.".to_string(),
                    Tom::Ok,
                )
            }
        }
        Dados::Jogos(itens) => {
            let n = itens
                .iter()
                .filter(|i| {
                    matches!(i.status, StatusJogo::Falta | StatusJogo::Desatualizado)
                        && i.instalavel
                        && !i.opcional
                })
                .count();
            if n > 0 {
                (
                    format!("Faltam {n} componente(s) para os jogos funcionarem bem."),
                    Tom::Info,
                )
            } else {
                (
                    "✔ Tudo pronto! Este computador tem tudo o que os jogos precisam.".to_string(),
                    Tom::Ok,
                )
            }
        }
        Dados::Otimiza(itens) => {
            let ativos = itens.iter().filter(|i| i.estado == "ATIVO").count();
            let reiniciar = itens.iter().filter(|i| i.reiniciar).count();
            let empresa = itens
                .iter()
                .filter(|i| i.bloqueado.starts_with("PC gerenciado"))
                .count();
            let mut texto = format!("{ativos} de {} ajustes estão ativos.", itens.len());
            if reiniciar > 0 {
                texto.push_str(&format!(
                    " {reiniciar} só passam a valer quando você reiniciar o PC (↻)."
                ));
            }
            if empresa > 0 {
                texto.push_str(&format!(
                    " PC da empresa: {empresa} ajuste(s) ficam com a TI (🔒)."
                ));
            }
            (texto, Tom::Info)
        }
        Dados::Saude(itens) => msg_saude(itens),
        Dados::NaoLido(Pagina::Drivers) => (
            "Clique em Verificar agora. Leva de 1 a 3 minutos.".to_string(),
            Tom::Info,
        ),
        Dados::NaoLido(Pagina::Jogos) => (
            "Clique em Verificar. Leva poucos segundos.".to_string(),
            Tom::Info,
        ),
        Dados::NaoLido(_) => ("Clique em Verificar de novo.".to_string(), Tom::Info),
        Dados::Erro(_) => (
            "Algo deu errado. Verifique a internet e tente de novo.".to_string(),
            Tom::Aviso,
        ),
    }
}

/// Os avisos fixos abaixo da linha de estado (os do app do Windows: conferência técnica e site).
fn extras_da_pagina(dados: &Dados) -> Vec<String> {
    let Dados::Drivers(d) = dados else {
        if let Dados::Erro(e) = dados {
            return vec![e.chars().take(300).collect()];
        }
        return Vec::new();
    };
    let mut extras = Vec::new();
    let n_ver = d
        .estado
        .devices
        .iter()
        .filter(|x| {
            matches!(
                x.status,
                Status::Verificar | Status::Generico | Status::SemDriver
            )
        })
        .count();
    if n_ver > 0 {
        extras.push(format!(
            "{n_ver} item(ns) precisam de conferência técnica e não serão instalados \
             automaticamente (veja o relatório)."
        ));
    }
    for a in &d.avisos {
        extras.push(format!(
            "⚠ {}: versão estável {} disponível no site da AMD. A AMD só libera o download pelo \
             site dela: clique em 'Abrir site da AMD', baixe e instale por lá.",
            a.peca,
            a.versao.as_deref().unwrap_or("?")
        ));
    }
    extras
}

fn log_do_relatorio(itens: &[ItemSaude]) -> Vec<LinhaLog> {
    let mut saida = Vec::new();
    for i in itens {
        saida.push(LinhaLog::texto(format!(
            "[{}] {}",
            simbolo(i.status),
            i.nome
        )));
        saida.push(LinhaLog::texto(format!("     {}", i.detalhe)));
        if !i.dica.is_empty() {
            saida.push(LinhaLog::texto(format!("    → {}", i.dica)));
        }
    }
    saida
}

fn log_da_pagina(dados: &Dados) -> VecDeque<LinhaLog> {
    let linhas: Vec<LinhaLog> = match dados {
        Dados::Drivers(d) => resumo_console(&d.estado)
            .into_iter()
            .map(LinhaLog::texto)
            .collect(),
        Dados::Jogos(itens) => itens
            .iter()
            .map(|i| {
                LinhaLog::texto(format!(
                    "{}: {} ({})\n       {}",
                    i.nome,
                    rotulo_jogo(i.status).0,
                    if i.opcional { "opcional" } else { "essencial" },
                    i.desc
                ))
            })
            .collect(),
        Dados::Otimiza(itens) => {
            let ativos = itens.iter().filter(|i| i.estado == "ATIVO").count();
            let mut saida = vec![LinhaLog::texto(format!(
                "{ativos} de {} ajustes estão ativos.",
                itens.len()
            ))];
            for i in itens {
                saida.push(LinhaLog::texto(format!(
                    "{}  {}",
                    estado_da_linha(i),
                    i.nome
                )));
            }
            saida
        }
        Dados::Saude(itens) => log_do_relatorio(itens),
        Dados::Erro(e) => vec![LinhaLog::erro(e.clone())],
        Dados::NaoLido(_) => Vec::new(),
    };
    linhas.into_iter().collect()
}

/// Tudo o que a janela precisa para mostrar a página lida (e o que os botões precisam para contar
/// e montar o pedido).
pub(crate) fn leitura(pagina: Pagina, dados: Dados, admin: bool) -> Leitura {
    let pre = pre_marcados(&dados);
    let recomendados = recomendados(&dados);
    let (texto, tom) = mensagem(pagina, &dados, admin);
    let extras = extras_da_pagina(&dados);
    let log = log_da_pagina(&dados);
    let tela = tela(pagina, &dados);
    Leitura {
        tela,
        mensagem: (texto, tom),
        log,
        pre_marcados: pre,
        recomendados,
        extras,
        dados: Box::new(dados),
    }
}

// --------------------------------------------------------------------------- testes

#[cfg(test)]
mod testes {
    use super::*;
    use dp_core::windows::drivers::{Candidato, Dispositivo};
    use dp_core::windows::inventario::Computador;
    use dp_core::windows::relatorio::Estado;
    use dp_core::windows::saude::{Item, REPAROS};

    fn candidato(cid: &str, origem: Origem, nome_fonte: &str, provedor: Option<&str>) -> Candidato {
        Candidato {
            cid: cid.to_string(),
            origem,
            nome_fonte: nome_fonte.to_string(),
            titulo: "Driver".to_string(),
            versao: Some("2.0".to_string()),
            provedor: provedor.map(String::from),
            ..Candidato::default()
        }
    }

    #[test]
    fn a_origem_do_driver_e_a_do_app_do_windows() {
        assert_eq!(
            origem(&candidato("A", Origem::Oem, "Lenovo (OEM)", None)),
            "Lenovo"
        );
        assert_eq!(
            origem(&candidato(
                "B",
                Origem::Wu,
                "Windows Update",
                Some("Advanced Micro Devices, Inc.")
            )),
            "AMD"
        );
        assert_eq!(
            origem(&candidato(
                "C",
                Origem::Wu,
                "Windows Update",
                Some("Realtek Semiconductor Corp.")
            )),
            "Realtek"
        );
        assert_eq!(
            origem(&candidato(
                "D",
                Origem::Wu,
                "Windows Update",
                Some("Intel Corporation")
            )),
            "Intel"
        );
        // sem fabricante: a Microsoft entrega pelo Windows Update
        assert_eq!(
            origem(&candidato("E", Origem::Wu, "Windows Update", None)),
            "Microsoft (WHQL)"
        );
    }

    #[test]
    fn a_tabela_de_drivers_mostra_a_peca_e_nao_o_dispositivo_em_dia() {
        let mut estado = Estado {
            computador: Computador::default(),
            ..Estado::default()
        };
        estado.devices = vec![
            Dispositivo {
                id: "PCI\\1".to_string(),
                nome: "Placa de vídeo".to_string(),
                status: Status::Atualizar,
                versao: Some("1.0".to_string()),
                candidatos: vec![candidato("LEN:1", Origem::Oem, "Lenovo (OEM)", None)],
                melhor: Some(0),
                ..Dispositivo::default()
            },
            Dispositivo {
                id: "PCI\\2".to_string(),
                nome: "Rede".to_string(),
                status: Status::Ok,
                versao: Some("9.0".to_string()),
                ..Dispositivo::default()
            },
        ];
        let l = leitura(
            Pagina::Drivers,
            Dados::Drivers(Box::new(EstadoDrivers::novo(estado))),
            true,
        );
        // só o recomendado vira linha com caixinha
        let itens: Vec<_> = l
            .tela
            .linhas
            .iter()
            .filter_map(|x| match x {
                LinhaTela::Item {
                    chave, caixinha, ..
                } => Some((chave.clone(), *caixinha)),
                _ => None,
            })
            .collect();
        assert_eq!(itens, [("drv:LEN:1".to_string(), true)]);
        assert!(l.mensagem.0.contains("1 driver(s)"));
        assert_eq!(l.pre_marcados.len(), 1);
    }

    #[test]
    fn a_saude_ordena_pelo_pior_status_e_tem_os_sete_reparos() {
        let itens = vec![
            Item {
                grupo: "Rede",
                id: "ok".to_string(),
                nome: "Tudo bem".to_string(),
                status: Situacao::Ok,
                detalhe: "ok".to_string(),
                dica: String::new(),
                reparo: None,
                ajuste: None,
            },
            Item {
                grupo: "Disco",
                id: "ruim".to_string(),
                nome: "Problema".to_string(),
                status: Situacao::Problema,
                detalhe: "ruim".to_string(),
                dica: "faça algo".to_string(),
                reparo: Some("chkdsk"),
                ajuste: None,
            },
        ];
        let l = leitura(Pagina::Saude, Dados::Saude(itens), true);
        let chaves: Vec<&str> = l
            .tela
            .linhas
            .iter()
            .filter_map(|x| match x {
                LinhaTela::Item { chave, .. } => Some(chave.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(chaves, ["sd:ruim", "sd:ok"]);
        assert!(l.mensagem.0.contains("1 problema(s)"));
        let info = info(Pagina::Saude, true);
        assert_eq!(info.reparos.len(), 7);
        // os rótulos dos reparos são os do catálogo do `dp-core`
        for (id, nome) in info.reparos {
            let r = reparo_do_catalogo(id).expect("reparo do catálogo");
            assert_eq!(r.nome, *nome);
        }
        assert_eq!(REPAROS.len(), info.reparos.len());
    }

    #[test]
    fn os_botoes_de_cada_pagina_sao_os_do_app_do_windows() {
        let drivers = info(Pagina::Drivers, true);
        assert!(drivers.tem_marcadores);
        assert!(!drivers.recomendados);
        assert!(!drivers.tem_firmware);
        assert!(drivers.extras.is_empty());
        let otimiza = info(Pagina::Otimiza, true);
        assert!(otimiza.recomendados && otimiza.tem_desfazer);
        let escritorio = info(Pagina::Escritorio, true);
        assert!(escritorio.recomendados && escritorio.tem_desfazer);
        let saude = info(Pagina::Saude, false);
        assert!(!saude.tem_marcadores && !saude.admin);
        assert!(aviso_sem_admin(Pagina::Otimiza).is_some());
        assert!(aviso_sem_admin(Pagina::Drivers).is_none());
        assert!(aviso_sem_admin(Pagina::Saude).is_none());
    }
}
