//! O que cada página do Linux mostra: os textos do menu e do cabeçalho, as colunas, a tabela, a
//! mensagem de estado e o log de "Detalhes". Nada aqui muda o sistema.

use std::collections::{HashMap, VecDeque};

use dp_core::{resumo_ajustes, Acao, EstadoAjuste, Nivel, Relatorio, Resultado, Risco};
use eframe::egui::Color32;

use crate::log::LinhaLog;
use crate::{
    item, Celula, Grade, InfoPagina, Leitura, LinhaTela, Pagina, Tom, APAGADO, LARANJA, SUAVE,
    TEXTO, VERDE, VERMELHO,
};

use super::pedidos::{chave_driver, chave_firmware, chave_jogo, pre_marcados, Dados};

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
        Pagina::Otimiza | Pagina::Escritorio => &GRADE_OTIMIZA,
        Pagina::Saude => &GRADE_SAUDE,
    }
}

/// Os reparos da Saúde, na grade fixa abaixo da tabela (na ordem do Windows).
const REPAROS: [(&str, &str); 3] = [
    ("dns", "Limpar cache DNS"),
    ("impressao", "Destravar impressão"),
    ("temporarios", "Limpar temporários"),
];

/// O nome no menu lateral e a descrição pequena embaixo dele.
fn menu(pagina: Pagina) -> (&'static str, &'static str) {
    match pagina {
        Pagina::Drivers => ("Drivers e firmware", "Drivers do Ubuntu e LVFS"),
        Pagina::Jogos => ("Jogos", "Vulkan, GameMode e mais"),
        Pagina::Otimiza => ("Otimização", "Energia, SSD e limpeza"),
        Pagina::Escritorio => ("Escritório", "Energia e limpeza"),
        Pagina::Saude => ("Saúde do PC", "Segurança e reparos"),
    }
}

fn titulo(pagina: Pagina) -> &'static str {
    match pagina {
        Pagina::Drivers => "Drivers e firmware",
        Pagina::Jogos => "Pronto para jogar?",
        Pagina::Otimiza => "Otimização avançada",
        Pagina::Escritorio => "Ajustes para o escritório",
        Pagina::Saude => "Saúde do PC",
    }
}

fn sub(pagina: Pagina) -> &'static str {
    match pagina {
        Pagina::Drivers => "Drivers recomendados pelo Ubuntu para o seu computador e atualizações de firmware (BIOS, SSD). O que está pendente já vem marcado; instalar pede a sua senha.",
        Pagina::Jogos => "Verifica os componentes que os jogos precisam para abrir — independe da placa de vídeo. Sem eles aparecem erros como \"MSVCP140.dll não encontrado\" ou o jogo simplesmente fecha.",
        Pagina::Otimiza => "Ajustes medidos na sua máquina. Os recomendados que ainda não estão ativos já vêm marcados. Os do sistema pedem a sua senha; os da sua sessão, não. Tudo pode ser desfeito.",
        Pagina::Escritorio => "Ajustes medidos na sua máquina. Os recomendados que ainda não estão ativos já vêm marcados. Os do sistema pedem a sua senha; os da sua sessão, não. Tudo pode ser desfeito.",
        Pagina::Saude => "Segurança, integridade do sistema, memória e rede numa olhada só. A verificação só lê; nada é alterado até você clicar num reparo.",
    }
}

fn carregando(pagina: Pagina) -> &'static str {
    match pagina {
        Pagina::Drivers => "Consultando o ubuntu-drivers e o LVFS (pode levar até 1 minuto)…",
        Pagina::Jogos => "Conferindo os componentes de jogos…",
        Pagina::Otimiza | Pagina::Escritorio => "Medindo os ajustes na sua máquina…",
        Pagina::Saude => "Verificando segurança, disco, memória e rede (pode levar até 1 minuto)…",
    }
}

/// O que a descrição diz quando nenhuma linha está selecionada.
fn dica(pagina: Pagina) -> &'static str {
    match pagina {
        Pagina::Drivers => "Clique numa linha para marcar ou desmarcar e ver o detalhe. O que está pendente já vem marcado; \"Instalar\" e \"Atualizar firmware\" pedem a sua senha.",
        Pagina::Jogos => "Clique numa linha para marcar ou desmarcar e ver o que o componente faz. O que falta (e é essencial) já vem marcado.",
        Pagina::Otimiza | Pagina::Escritorio => "Clique num ajuste para marcar ou desmarcar e ver o que ele faz. Antes de aplicar, o app mostra a lista e pede a senha só para os do sistema.",
        Pagina::Saude => "Clique num item para ver a dica. Passe o mouse num reparo para ver o que ele faz.",
    }
}

/// Os textos e as colunas de uma página, antes de ela ser lida.
pub(crate) fn info(pagina: Pagina) -> InfoPagina {
    InfoPagina {
        menu: menu(pagina),
        titulo: titulo(pagina),
        sub: sub(pagina),
        carregando: carregando(pagina),
        dica: dica(pagina),
        grade: grade_da(pagina),
        tem_marcadores: pagina != Pagina::Saude,
        recomendados: pagina == Pagina::Otimiza,
        tem_firmware: pagina == Pagina::Drivers,
        tem_desfazer: pagina == Pagina::Otimiza,
        reparos: if pagina == Pagina::Saude {
            &REPAROS
        } else {
            &[]
        },
        extras: Vec::new(),
        admin: true,
        vazio: "Verificar de novo",
    }
}

/// Rótulo e cor da coluna "Situação" da Saúde (os mesmos do Windows).
fn situacao(nivel: Nivel) -> (&'static str, eframe::egui::Color32) {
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

/// A mensagem de estado da Saúde (os mesmos textos do Windows) e o tom.
fn msg_saude(r: &Relatorio) -> (String, Tom) {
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
            Tom::Aviso,
        )
    } else {
        ("✔ Tudo em ordem neste PC.".to_string(), Tom::Ok)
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
fn cor_do_estado(estado: EstadoAjuste) -> eframe::egui::Color32 {
    match estado {
        EstadoAjuste::Ativo => VERDE,
        EstadoAjuste::Padrao => TEXTO,
        EstadoAjuste::Parcial => LARANJA,
        EstadoAjuste::Inaplicavel => APAGADO,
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
                    if reparo_no_botao(acao) {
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

/// Se a ação tem botão na grade de reparos (as outras aparecem como ajuste da Otimização).
fn reparo_no_botao(acao: Acao) -> bool {
    matches!(
        acao,
        Acao::LimparDns | Acao::DestravarImpressao | Acao::LimparTemporarios
    )
}

/// A tabela de uma página já lida.
fn tela(dados: &Dados) -> crate::Tela {
    match dados {
        Dados::Drivers(d) => crate::Tela {
            grade: &GRADE_DRIVERS,
            linhas: linhas_drivers(d),
        },
        Dados::Jogos(j) => crate::Tela {
            grade: &GRADE_JOGOS,
            linhas: linhas_jogos(j),
        },
        Dados::Otimiza(p, _) => crate::Tela {
            grade: &GRADE_OTIMIZA,
            linhas: linhas_otimiza(p),
        },
        Dados::Saude(r) => crate::Tela {
            grade: &GRADE_SAUDE,
            linhas: linhas_saude(r),
        },
    }
}

/// A mensagem de estado da página e o tom dela.
fn mensagem(dados: &Dados) -> (String, Tom) {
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
                    "✔ Tudo pronto! Este computador tem tudo o que os jogos precisam.".to_string(),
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
        Dados::Saude(r) => msg_saude(r),
    }
}

/// Tudo o que a janela precisa para mostrar a página lida (e o que os botões precisam para contar
/// e montar o pedido).
pub(crate) fn leitura(dados: Dados) -> Leitura {
    let pre = pre_marcados(&dados);
    let (texto, tom) = mensagem(&dados);
    let log = log_da_pagina(&dados);
    let tela = tela(&dados);
    Leitura {
        tela,
        mensagem: (texto, tom),
        log,
        recomendados: pre.clone(),
        pre_marcados: pre,
        extras: Vec::new(),
        dados: Box::new(dados),
    }
}
