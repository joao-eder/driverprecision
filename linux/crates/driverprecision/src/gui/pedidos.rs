//! Os pedidos que a janela sabe montar, sem desenhar nada: o que cada botão vai fazer, com que
//! argumentos e o que a pessoa lê antes de confirmar. Tudo aqui é função pura dos dados da página
//! e das linhas marcadas — por isso os testes conferem o pedido sem abrir janela.
//!
//! Regras que valem para todo pedido:
//!
//! - o que muda o sistema só entra como verbete da lista fechada do helper
//!   ([`dp_platform::linux::comando_privilegiado`], [`comando_privilegiado_lote`] ou
//!   [`comando_desfazer`]): a janela não inventa comando;
//! - a etapa com senha vem antes da sem senha, para o cancelamento da senha não deixar nada pela
//!   metade;
//! - os ajustes da sessão do usuário só são aplicados ou desfeitos com o registro deles legível
//!   (sem o registro o app não sabe o que devolver).

use std::collections::HashSet;

use dp_core::Relatorio;
use dp_core::{recomendados, Acao, Ajuste, Risco};
use dp_platform::linux::{
    comando_desfazer, comando_privilegiado, comando_privilegiado_lote, DadosDrivers, EstadoJogos,
    FirmwareAtualizacao, PaginaOtimizacao, RegistroUsuario,
};

/// O que uma página mostra, depois de lida.
pub(super) enum Dados {
    Saude(Relatorio),
    Drivers(DadosDrivers),
    Jogos(EstadoJogos),
    Otimiza(PaginaOtimizacao, EstadoSessao),
}

/// O que a janela precisa saber dos ajustes da sessão que o próprio app já aplicou.
#[derive(Debug, Default)]
pub(super) struct EstadoSessao {
    /// Os ajustes da sessão aplicados pelo app e ainda não desfeitos.
    pub registro: RegistroUsuario,
    /// Por que o registro não pôde ser lido (`None` = lido).
    pub erro: Option<String>,
}

impl EstadoSessao {
    /// Se os ajustes da sessão podem ser aplicados ou desfeitos.
    pub(super) fn sessao_utilizavel(&self) -> bool {
        self.erro.is_none()
    }
}

/// As chaves das linhas marcáveis (cada página com o seu prefixo, para não haver choque).
pub(super) fn chave_driver(modelo: &str) -> String {
    format!("drv:{modelo}")
}

pub(super) fn chave_firmware(dispositivo: &str) -> String {
    format!("fw:{dispositivo}")
}

pub(super) fn chave_jogo(nome: &str) -> String {
    format!("jg:{nome}")
}

/// O que fica marcado ao abrir a página: o que está pendente (Drivers e Jogos) ou os recomendados
/// que ainda não estão ativos (Otimização), como no Windows.
pub(super) fn pre_marcados(dados: &Dados) -> HashSet<String> {
    match dados {
        Dados::Drivers(d) => d
            .firmware
            .iter()
            .map(|fw| chave_firmware(&fw.dispositivo))
            .chain(
                d.dispositivos
                    .iter()
                    .filter(|dd| !dd.instalado)
                    .map(|dd| chave_driver(&dd.modelo)),
            )
            .collect(),
        Dados::Jogos(j) => j
            .componentes
            .iter()
            .filter(|c| !c.instalado && c.essencial)
            .map(|c| chave_jogo(c.nome))
            .collect(),
        Dados::Otimiza(p, _) => recomendados(&p.ajustes)
            .into_iter()
            .map(String::from)
            .collect(),
        Dados::Saude(_) => HashSet::new(),
    }
}

/// O que os botões da página contam.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Contagem {
    /// Linhas marcadas que o botão principal instala (Drivers e Jogos).
    pub instalar: usize,
    /// Ajustes marcados que ainda dá para aplicar.
    pub aplicar: usize,
    /// Ajustes marcados que têm reverso (para o botão "Desfazer").
    pub desfazer: usize,
    /// Se há atualização de firmware pendente.
    pub tem_firmware: bool,
    /// Componentes de jogos que faltam (os essenciais).
    pub faltam_jogos: usize,
}

pub(super) fn contagem(dados: &Dados, marcados: &HashSet<String>) -> Contagem {
    match dados {
        Dados::Drivers(d) => Contagem {
            instalar: marcados
                .iter()
                .filter(|chave| {
                    d.dispositivos
                        .iter()
                        .any(|dd| !dd.instalado && chave_driver(&dd.modelo) == **chave)
                        || d.firmware
                            .iter()
                            .any(|fw| chave_firmware(&fw.dispositivo) == **chave)
                })
                .count(),
            tem_firmware: !d.firmware.is_empty(),
            ..Contagem::default()
        },
        Dados::Jogos(j) => Contagem {
            instalar: j
                .componentes
                .iter()
                .filter(|c| !c.instalado && marcados.contains(&chave_jogo(c.nome)))
                .count(),
            faltam_jogos: j
                .componentes
                .iter()
                .filter(|c| !c.instalado && c.essencial)
                .count(),
            ..Contagem::default()
        },
        Dados::Otimiza(p, s) => Contagem {
            aplicar: p
                .ajustes
                .iter()
                .filter(|i| {
                    marcados.contains(i.ajuste.id())
                        && i.estado.aplicavel()
                        && (i.ajuste.pede_senha() || s.sessao_utilizavel())
                })
                .count(),
            desfazer: p
                .ajustes
                .iter()
                .filter(|i| marcados.contains(i.ajuste.id()) && i.ajuste.tem_reverso())
                .count(),
            ..Contagem::default()
        },
        Dados::Saude(_) => Contagem::default(),
    }
}

/// O que a pessoa pediu num botão.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Pedido {
    /// Reler a página.
    Verificar,
    /// "Instalar N driver(s)" / "Instalar N componente(s)".
    Instalar,
    /// "Atualizar firmware": tudo que está pendente.
    Firmware,
    /// "Aplicar N ajuste(s)".
    Aplicar,
    /// "Desfazer" os ajustes marcados.
    Desfazer,
    /// "Desfazer tudo".
    DesfazerTudo,
    /// Um reparo da Saúde.
    Reparo(Acao),
}

/// Uma etapa de um pedido confirmado.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Etapa {
    /// O binário privilegiado, por `pkexec` (pede a senha): os argumentos e quantos itens a
    /// chamada cobre.
    Senha(Vec<String>, usize),
    /// Ajustes da sessão do usuário (sem senha): aplicar ou desfazer.
    Sessao(Vec<Ajuste>, bool),
}

impl Etapa {
    /// Uma linha para o log e para os testes ("senha: lote swappiness-10+trim").
    pub(super) fn descricao(&self) -> String {
        match self {
            Etapa::Senha(args, _) => format!("senha: {}", args.join(" ")),
            Etapa::Sessao(ajustes, desfazer) => format!(
                "sessao: {} {}",
                if *desfazer { "desfazer" } else { "aplicar" },
                ajustes.iter().map(|a| a.id()).collect::<Vec<_>>().join("+")
            ),
        }
    }
}

/// Um pedido esperando a pessoa confirmar. "Continuar" roda as etapas na ordem.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Confirmacao {
    pub(super) titulo: String,
    pub(super) texto: String,
    /// Se alguma etapa pede a senha.
    pub(super) senha: bool,
    pub(super) etapas: Vec<Etapa>,
    /// Quantos itens o pedido cobre.
    pub(super) total: usize,
    /// A mensagem quando deu certo.
    pub(super) feito: String,
    /// A mensagem quando deu certo mas nada precisou ser mudado.
    pub(super) vazio: String,
    /// Acrescentada à mensagem quando há linhas marcadas que o pedido deixa de fora.
    pub(super) nota: String,
}

/// "• a\n• b"
fn lista(itens: &[String]) -> String {
    itens
        .iter()
        .map(|i| format!("• {i}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A primeira letra em maiúscula ("cache DNS limpo" → "Cache DNS limpo").
fn maiuscula(texto: &str) -> String {
    let mut chars = texto.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Monta o pedido. `Err` é o que dizer quando não há o que fazer (a janela só mostra a mensagem).
pub(super) fn pedido(
    pedido: &Pedido,
    dados: &Dados,
    marcados: &HashSet<String>,
) -> Result<Confirmacao, String> {
    match (pedido, dados) {
        (Pedido::Instalar, Dados::Drivers(d)) => pedido_instalar(d, marcados),
        (Pedido::Firmware, Dados::Drivers(d)) => pedido_firmware(d),
        (Pedido::Instalar, Dados::Jogos(j)) => pedido_jogos(j, marcados),
        (Pedido::Aplicar, Dados::Otimiza(p, s)) => pedido_aplicar(p, s, marcados),
        (Pedido::Desfazer, Dados::Otimiza(p, s)) => pedido_desfazer(p, s, marcados),
        (Pedido::DesfazerTudo, Dados::Otimiza(_, s)) => pedido_desfazer_tudo(s),
        (Pedido::Reparo(acao), _) => Ok(pedido_reparo(*acao)),
        (Pedido::Verificar, _) => Err("verificar não é um pedido com etapas".to_string()),
        (Pedido::Instalar, _) | (Pedido::Firmware, _) => {
            Err("esta página não instala nada".to_string())
        }
        (Pedido::Aplicar, _) | (Pedido::Desfazer, _) | (Pedido::DesfazerTudo, _) => {
            Err("só a Otimização tem ajustes".to_string())
        }
    }
}

fn pedido_reparo(acao: Acao) -> Confirmacao {
    Confirmacao {
        titulo: acao.rotulo(),
        texto: acao.confirmacao(),
        senha: true,
        etapas: vec![Etapa::Senha(comando_privilegiado(acao), 1)],
        total: 1,
        feito: format!("{}.", maiuscula(&acao.feito())),
        vazio: String::new(),
        nota: String::new(),
    }
}

/// "Instalar N driver(s)": os drivers recomendados e as atualizações de firmware marcados. Drivers
/// primeiro, firmware depois (cada um é uma chamada ao helper).
fn pedido_instalar(d: &DadosDrivers, marcados: &HashSet<String>) -> Result<Confirmacao, String> {
    let pacotes: Vec<&str> = d
        .dispositivos
        .iter()
        .filter(|dd| !dd.instalado && marcados.contains(&chave_driver(&dd.modelo)))
        .map(|dd| dd.pacote.as_str())
        .collect();
    let firmware: Vec<&FirmwareAtualizacao> = d
        .firmware
        .iter()
        .filter(|fw| marcados.contains(&chave_firmware(&fw.dispositivo)))
        .collect();
    let mut itens: Vec<String> = d
        .dispositivos
        .iter()
        .filter(|dd| !dd.instalado && marcados.contains(&chave_driver(&dd.modelo)))
        .map(|dd| format!("{} — driver {}", dd.modelo, dd.pacote))
        .collect();
    itens.extend(
        firmware
            .iter()
            .map(|fw| format!("{} — firmware", fw.dispositivo)),
    );
    if itens.is_empty() {
        return Err("Nada marcado para instalar.".to_string());
    }
    let mut etapas = Vec::new();
    if !pacotes.is_empty() {
        let mut args = vec!["instalar".to_string()];
        args.extend(pacotes.iter().map(|p| p.to_string()));
        etapas.push(Etapa::Senha(args, pacotes.len()));
    }
    if !firmware.is_empty() {
        etapas.push(Etapa::Senha(vec!["firmware".to_string()], firmware.len()));
    }
    let mut texto = format!(
        "Vamos instalar {} item(ns):\n{}\n\nA tela pode piscar e a internet pode cair por alguns \
         segundos durante a instalação. Não desligue o computador.",
        itens.len(),
        lista(&itens)
    );
    if !firmware.is_empty() {
        texto.push_str(
            " Atualizações de firmware, como a da BIOS, só terminam depois de reiniciar.",
        );
    }
    Ok(Confirmacao {
        titulo: format!("Instalar {} item(ns)?", itens.len()),
        texto,
        senha: true,
        etapas,
        total: itens.len(),
        feito: format!("{} item(ns) instalado(s).", itens.len()),
        vazio: String::new(),
        nota: String::new(),
    })
}

/// "Atualizar firmware": todas as atualizações pendentes, sem precisar marcar.
fn pedido_firmware(d: &DadosDrivers) -> Result<Confirmacao, String> {
    if d.firmware.is_empty() {
        return Err("Nenhuma atualização de firmware pendente.".to_string());
    }
    let itens: Vec<String> = d
        .firmware
        .iter()
        .map(|fw| format!("{} — {} atualização(ões)", fw.dispositivo, fw.quantidade))
        .collect();
    Ok(Confirmacao {
        titulo: format!("Atualizar o firmware de {} dispositivo(s)?", itens.len()),
        texto: format!(
            "Vamos instalar as atualizações de firmware:\n{}\n\nAlgumas (como a da BIOS) só terminam \
             depois de reiniciar. Não desligue o computador durante.",
            lista(&itens)
        ),
        senha: true,
        etapas: vec![Etapa::Senha(vec!["firmware".to_string()], d.firmware.len())],
        total: d.firmware.len(),
        feito: format!("Firmware de {} dispositivo(s) atualizado.", itens.len()),
        vazio: String::new(),
        nota: String::new(),
    })
}

/// "Instalar N componente(s)".
fn pedido_jogos(j: &EstadoJogos, marcados: &HashSet<String>) -> Result<Confirmacao, String> {
    let mut itens: Vec<String> = Vec::new();
    let mut pacotes: Vec<String> = Vec::new();
    for c in &j.componentes {
        if c.instalado || !marcados.contains(&chave_jogo(c.nome)) {
            continue;
        }
        itens.push(format!("{} — pacote {}", c.nome, c.pacote));
        if !pacotes.iter().any(|p| p == c.pacote) {
            pacotes.push(c.pacote.to_string());
        }
    }
    if itens.is_empty() {
        return Err("Nada marcado para instalar.".to_string());
    }
    let mut args = vec!["instalar".to_string()];
    args.extend(pacotes);
    Ok(Confirmacao {
        titulo: format!("Instalar {} componente(s)?", itens.len()),
        texto: format!(
            "Vamos instalar:\n{}\n\nOs pacotes vêm do repositório do Ubuntu. Não desligue o \
             computador durante.",
            lista(&itens)
        ),
        senha: true,
        etapas: vec![Etapa::Senha(args, itens.len())],
        total: itens.len(),
        feito: format!("{} componente(s) instalado(s).", itens.len()),
        vazio: String::new(),
        nota: String::new(),
    })
}

/// Separa os ajustes em "com senha" (binário privilegiado) e "da sessão" (sem senha).
fn dividir(ajustes: &[Ajuste]) -> (Vec<Ajuste>, Vec<Ajuste>) {
    let sistema = ajustes.iter().copied().filter(|a| a.pede_senha()).collect();
    let sessao = ajustes
        .iter()
        .copied()
        .filter(|a| !a.pede_senha())
        .collect();
    (sistema, sessao)
}

/// As etapas de um pedido da Otimização: a senha primeiro, a sessão depois.
fn etapas_da_otimizacao(sistema: &[Ajuste], sessao: &[Ajuste], desfazer: bool) -> Vec<Etapa> {
    let mut etapas = Vec::new();
    if !sistema.is_empty() {
        let args = if desfazer {
            comando_desfazer(sistema)
                .expect("ajuste do sistema com reverso tem verbete de desfazer")
        } else {
            let acoes: Vec<Acao> = sistema.iter().filter_map(|a| a.acao()).collect();
            comando_privilegiado_lote(&acoes)
        };
        etapas.push(Etapa::Senha(args, sistema.len()));
    }
    if !sessao.is_empty() {
        etapas.push(Etapa::Sessao(sessao.to_vec(), desfazer));
    }
    etapas
}

/// "Aplicar N ajuste(s)": os marcados que ainda não estão ativos.
fn pedido_aplicar(
    p: &PaginaOtimizacao,
    s: &EstadoSessao,
    marcados: &HashSet<String>,
) -> Result<Confirmacao, String> {
    let mut nota = String::new();
    let mut alvo: Vec<Ajuste> = Vec::new();
    let mut ja_ativos = 0;
    let mut sem_registro = 0;
    for i in &p.ajustes {
        if !marcados.contains(i.ajuste.id()) || !i.estado.marcavel() {
            continue;
        }
        if !i.estado.aplicavel() {
            ja_ativos += 1;
        } else if !i.ajuste.pede_senha() && !s.sessao_utilizavel() {
            sem_registro += 1;
        } else {
            alvo.push(i.ajuste);
        }
    }
    if alvo.is_empty() {
        return Err(if ja_ativos > 0 {
            format!("{ja_ativos} ajuste(s) marcado(s) já está(ão) ativos: nada a aplicar.")
        } else {
            "Marque pelo menos um ajuste (clique na linha).".to_string()
        });
    }
    if ja_ativos > 0 {
        nota.push_str(&format!(
            "{ja_ativos} já estava(am) ativo(s) e ficam como está(ão)."
        ));
    }
    if sem_registro > 0 {
        if !nota.is_empty() {
            nota.push(' ');
        }
        nota.push_str(&format!(
            "{sem_registro} ajuste(s) da sua sessão não foram aplicados: o registro dos ajustes \
             não pôde ser lido (veja Detalhes)."
        ));
    }
    let (sistema, sessao) = dividir(&alvo);
    let mut texto = format!(
        "Vamos aplicar {} ajuste(s):\n{}",
        alvo.len(),
        lista(
            &alvo
                .iter()
                .map(|a| {
                    format!(
                        "{}{}",
                        a.nome(),
                        if a.pede_senha() { "" } else { " (sem senha)" }
                    )
                })
                .collect::<Vec<_>>()
        )
    );
    let medios: Vec<&Ajuste> = alvo.iter().filter(|a| a.risco() == Risco::Medio).collect();
    if !medios.is_empty() {
        texto.push_str(&format!(
            "\n\nAtenção, ajuste(s) de risco médio:\n{}\nLeia a descrição de cada um. Se algo não \
             combinar com o seu uso, use o Desfazer.",
            lista(
                &medios
                    .iter()
                    .map(|a| a.nome().to_string())
                    .collect::<Vec<_>>()
            )
        ));
    }
    texto.push_str(
        "\n\nDepois dá para desfazer pelo botão Desfazer, menos \"TRIM do SSD agora\" e \"Limpar \
         cache do apt\", que são ações pontuais.",
    );
    Ok(Confirmacao {
        titulo: format!("Aplicar {} ajuste(s)?", alvo.len()),
        texto,
        senha: !sistema.is_empty(),
        etapas: etapas_da_otimizacao(&sistema, &sessao, false),
        total: alvo.len(),
        feito: format!("{} ajuste(s) aplicado(s).", alvo.len()),
        vazio: String::new(),
        nota,
    })
}

/// "Desfazer": os ajustes marcados que têm reverso.
fn pedido_desfazer(
    p: &PaginaOtimizacao,
    s: &EstadoSessao,
    marcados: &HashSet<String>,
) -> Result<Confirmacao, String> {
    let marcados_com_reverso: Vec<Ajuste> = p
        .ajustes
        .iter()
        .map(|i| i.ajuste)
        .filter(|a| a.tem_reverso() && marcados.contains(a.id()))
        .collect();
    let (sistema, mut sessao) = dividir(&marcados_com_reverso);
    sessao.retain(|a| s.registro.tem(a.id()));
    if sistema.is_empty() && sessao.is_empty() {
        return Err(
            "Os ajustes marcados não foram aplicados pelo app: não há o que desfazer.".to_string(),
        );
    }
    let mut itens: Vec<String> = sistema
        .iter()
        .map(|a| format!("{} (só se foi o app que mudou)", a.nome()))
        .collect();
    itens.extend(sessao.iter().map(|a| a.nome().to_string()));
    Ok(Confirmacao {
        titulo: format!("Desfazer {} ajuste(s)?", itens.len()),
        texto: format!(
            "Vamos devolver ao valor de antes:\n{}\n\nNada mais é mudado.",
            lista(&itens)
        ),
        senha: !sistema.is_empty(),
        etapas: etapas_da_otimizacao(&sistema, &sessao, true),
        total: itens.len(),
        feito: "Desfeito: o que o app tinha mudado nos ajustes marcados voltou ao valor de antes."
            .to_string(),
        vazio: "Nada para desfazer: os ajustes marcados não tinham sido mudados pelo app."
            .to_string(),
        nota: String::new(),
    })
}

/// "Desfazer tudo": tudo o que o app pode ter mudado nesta tela.
fn pedido_desfazer_tudo(s: &EstadoSessao) -> Result<Confirmacao, String> {
    let sistema = [
        Ajuste::Swappiness,
        Ajuste::TrimSemanal,
        Ajuste::PerfilDesempenho,
    ];
    let sessao: Vec<Ajuste> = dp_core::AJUSTES
        .iter()
        .copied()
        .filter(|a| !a.pede_senha() && s.registro.tem(a.id()))
        .collect();
    let etapas = etapas_da_otimizacao(&sistema, &sessao, true);
    let mut texto = String::from(
        "Vamos devolver ao valor de antes tudo o que este app mudou nesta tela:\n• Swappiness, \
         TRIM automático toda semana e Perfil de energia (só os que o app tiver mudado)",
    );
    if !sessao.is_empty() {
        texto.push_str(&format!(
            "\n{}",
            lista(
                &sessao
                    .iter()
                    .map(|a| a.nome().to_string())
                    .collect::<Vec<_>>()
            )
        ));
    }
    texto.push_str("\n\nNada mais é mudado.");
    Ok(Confirmacao {
        titulo: "Desfazer tudo?".to_string(),
        texto,
        senha: true,
        etapas,
        total: sistema.len() + sessao.len(),
        feito: "Desfazer concluído: o que o app tinha mudado nesta tela voltou ao valor de antes."
            .to_string(),
        vazio: "Nada para desfazer: nenhum ajuste desta tela foi aplicado pelo app.".to_string(),
        nota: String::new(),
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use dp_core::{EstadoAjuste, EstadoDoAjuste, Nivel, Resultado, SWAPPINESS_RECOMENDADO};
    use dp_platform::linux::{DispositivoDriver, EstadoComponente};

    /// Os verbetes que o helper aceita como primeiro argumento (a lista fechada de `atender_em`).
    const VERBETES: [&str; 10] = [
        "instalar",
        "firmware",
        "lote",
        "swappiness",
        "trim",
        "apt-limpar",
        "dns-limpar",
        "tmp-limpar",
        "impressao-destravar",
        "desfazer",
    ];
    const DO_LOTE: [&str; 4] = ["trim", "apt-limpar", "trim-semanal", "perfil-desempenho"];

    /// Confere que toda etapa com senha é um verbete da lista fechada do helper.
    fn so_verbete_fechado(etapas: &[Etapa]) {
        for etapa in etapas {
            let Etapa::Senha(args, _) = etapa else {
                continue;
            };
            assert!(VERBETES.contains(&args[0].as_str()), "{args:?}");
            match args[0].as_str() {
                "lote" => {
                    assert_eq!(args.len(), 2, "{args:?}");
                    for item in args[1].split('+') {
                        let valido = DO_LOTE.contains(&item)
                            || item
                                .strip_prefix("swappiness-")
                                .is_some_and(|v| v.parse::<u8>().is_ok_and(|n| n <= 100));
                        assert!(valido, "item fora da lista no lote: {item}");
                    }
                }
                "swappiness" => assert_eq!(args.len(), 2, "{args:?}"),
                "desfazer" => assert!(
                    args[1..]
                        .iter()
                        .all(|a| ["swappiness", "trim-semanal", "perfil-desempenho"]
                            .contains(&a.as_str())),
                    "{args:?}"
                ),
                "instalar" => assert!(args.len() >= 2, "{args:?}"),
                _ => assert_eq!(args.len(), 1, "{args:?}"),
            }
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

    fn otimizacao(estados: &[(Ajuste, EstadoAjuste)], registro: RegistroUsuario) -> Dados {
        let ajustes = estados
            .iter()
            .map(|(a, e)| EstadoDoAjuste::novo(*a, *e, "valor"))
            .collect();
        Dados::Otimiza(
            PaginaOtimizacao {
                ajustes,
                informacoes: dp_core::Relatorio::default(),
            },
            EstadoSessao {
                registro,
                erro: None,
            },
        )
    }

    fn tudo_padrao() -> Vec<(Ajuste, EstadoAjuste)> {
        dp_core::AJUSTES
            .iter()
            .map(|a| (*a, EstadoAjuste::Padrao))
            .collect()
    }

    fn etapas(c: &Confirmacao) -> Vec<String> {
        c.etapas.iter().map(Etapa::descricao).collect()
    }

    #[test]
    fn pedido_verificar_nao_tem_etapas() {
        // reler a página nunca é um pedido: não há o que confirmar nem rodar
        assert!(pedido(&Pedido::Verificar, &drivers(), &HashSet::new()).is_err());
    }

    #[test]
    fn drivers_marca_o_pendente_e_instala_so_o_marcado() {
        let d = drivers();
        // o que está pendente já vem marcado; o que já está instalado não tem caixinha
        let pre = pre_marcados(&d);
        assert_eq!(
            pre,
            [
                chave_firmware("System Firmware"),
                chave_driver("GP108GLM [NVIDIA RTX A400]")
            ]
            .into_iter()
            .collect()
        );
        assert_eq!(contagem(&d, &pre).instalar, 2);
        // só o driver: uma chamada `instalar`, sem firmware
        let so_driver = [chave_driver("GP108GLM [NVIDIA RTX A400]")]
            .into_iter()
            .collect();
        let c = pedido(&Pedido::Instalar, &d, &so_driver).unwrap();
        assert_eq!(etapas(&c), ["senha: instalar nvidia-driver-570"]);
        assert!(c.texto.contains("NVIDIA RTX A400"));
        assert!(!c.texto.contains("System Firmware"));
        so_verbete_fechado(&c.etapas);
        // os dois: drivers primeiro, firmware depois
        let c = pedido(&Pedido::Instalar, &d, &pre).unwrap();
        assert_eq!(
            etapas(&c),
            ["senha: instalar nvidia-driver-570", "senha: firmware"]
        );
        assert!(c.texto.contains("BIOS"));
        // nada marcado: não há pedido
        assert!(pedido(&Pedido::Instalar, &d, &HashSet::new()).is_err());
        // "Atualizar firmware" cobre tudo que está pendente, marcado ou não
        let c = pedido(&Pedido::Firmware, &d, &HashSet::new()).unwrap();
        assert_eq!(etapas(&c), ["senha: firmware"]);
        assert_eq!(c.total, 1);
    }

    #[test]
    fn jogos_marca_so_o_essencial() {
        let j = Dados::Jogos(EstadoJogos {
            componentes: vec![
                EstadoComponente {
                    nome: "Vulkan",
                    instalado: false,
                    pacote: "mesa-vulkan-drivers",
                    essencial: true,
                    desc: "",
                },
                EstadoComponente {
                    nome: "MangoHud",
                    instalado: false,
                    pacote: "mangohud",
                    essencial: false,
                    desc: "",
                },
            ],
        });
        let pre = pre_marcados(&j);
        assert_eq!(pre, [chave_jogo("Vulkan")].into_iter().collect());
        assert_eq!(contagem(&j, &pre).instalar, 1);
        assert_eq!(contagem(&j, &pre).faltam_jogos, 1);
        let c = pedido(&Pedido::Instalar, &j, &pre).unwrap();
        assert_eq!(etapas(&c), ["senha: instalar mesa-vulkan-drivers"]);
        // dois componentes do mesmo pacote: o pacote vai uma vez só
        let j2 = Dados::Jogos(EstadoJogos {
            componentes: vec![
                EstadoComponente {
                    nome: "DirectX 9",
                    instalado: false,
                    pacote: "wine",
                    essencial: true,
                    desc: "",
                },
                EstadoComponente {
                    nome: "DirectX 11",
                    instalado: false,
                    pacote: "wine",
                    essencial: true,
                    desc: "",
                },
            ],
        });
        let c = pedido(&Pedido::Instalar, &j2, &pre_marcados(&j2)).unwrap();
        assert_eq!(etapas(&c), ["senha: instalar wine"]);
        assert_eq!(c.total, 2);
    }

    #[test]
    fn otimizacao_marca_os_recomendados_que_faltam() {
        let d = otimizacao(&tudo_padrao(), RegistroUsuario::default());
        let pre = pre_marcados(&d);
        assert_eq!(pre.len(), 8);
        assert_eq!(contagem(&d, &pre).aplicar, 8);
        // com tudo ativo, nada vem marcado
        let ativos: Vec<(Ajuste, EstadoAjuste)> = dp_core::AJUSTES
            .iter()
            .map(|a| (*a, EstadoAjuste::Ativo))
            .collect();
        let d = otimizacao(&ativos, RegistroUsuario::default());
        assert!(pre_marcados(&d).is_empty());
    }

    #[test]
    fn aplicar_vai_num_lote_so_e_depois_vem_a_sessao() {
        let d = otimizacao(&tudo_padrao(), RegistroUsuario::default());
        let pre = pre_marcados(&d);
        let c = pedido(&Pedido::Aplicar, &d, &pre).unwrap();
        // os do sistema numa chamada só (uma senha), na ordem da tela; os da sessão depois
        assert_eq!(
            etapas(&c),
            [
                "senha: lote swappiness-10+trim+trim-semanal+perfil-desempenho+apt-limpar",
                "sessao: aplicar tela_sem_apagar+sem_suspender_sozinho+mouse_sem_aceleracao",
            ]
        );
        assert!(c.senha);
        assert_eq!(c.total, 8);
        assert!(c.texto.contains("risco médio"));
        assert!(c.texto.contains("Perfil de energia: desempenho"));
        so_verbete_fechado(&c.etapas);
        // só um do sistema: o verbete dele, sem `lote`
        let um = [Ajuste::Swappiness.id().to_string()].into_iter().collect();
        let c = pedido(&Pedido::Aplicar, &d, &um).unwrap();
        assert_eq!(
            etapas(&c),
            [format!("senha: swappiness {SWAPPINESS_RECOMENDADO}")]
        );
        // só um da sessão: sem senha
        let um = [Ajuste::MouseSemAceleracao.id().to_string()]
            .into_iter()
            .collect();
        let c = pedido(&Pedido::Aplicar, &d, &um).unwrap();
        assert_eq!(etapas(&c), ["sessao: aplicar mouse_sem_aceleracao"]);
        assert!(!c.senha);
        assert!(!c.texto.contains("vai pedir a sua senha"), "{}", c.texto);
    }

    #[test]
    fn aplicar_deixa_de_fora_o_que_ja_esta_ativo_ou_nao_se_aplica() {
        let estados = vec![
            (Ajuste::Swappiness, EstadoAjuste::Ativo),
            (Ajuste::TrimAgora, EstadoAjuste::Padrao),
            (Ajuste::TrimSemanal, EstadoAjuste::Inaplicavel),
            (Ajuste::PerfilDesempenho, EstadoAjuste::Parcial),
            (Ajuste::TelaSemApagar, EstadoAjuste::Ativo),
            (Ajuste::SemSuspenderSozinho, EstadoAjuste::Padrao),
            (Ajuste::MouseSemAceleracao, EstadoAjuste::Padrao),
            (Ajuste::LimparCachePacotes, EstadoAjuste::Padrao),
        ];
        let d = otimizacao(&estados, RegistroUsuario::default());
        // marcado tudo, até o que não se aplica
        let tudo: HashSet<String> = dp_core::AJUSTES
            .iter()
            .map(|a| a.id().to_string())
            .collect();
        assert_eq!(contagem(&d, &tudo).aplicar, 5);
        let c = pedido(&Pedido::Aplicar, &d, &tudo).unwrap();
        assert_eq!(
            etapas(&c),
            [
                "senha: lote trim+perfil-desempenho+apt-limpar".to_string(),
                "sessao: aplicar sem_suspender_sozinho+mouse_sem_aceleracao".to_string(),
            ]
        );
        assert_eq!(c.total, 5);
        assert!(c.nota.contains("2 já estava"), "{}", c.nota);
        // só o que já está ativo: não há pedido, e a mensagem diz por quê
        let ativos = [
            Ajuste::Swappiness.id().to_string(),
            Ajuste::TelaSemApagar.id().to_string(),
        ]
        .into_iter()
        .collect();
        let erro = pedido(&Pedido::Aplicar, &d, &ativos).unwrap_err();
        assert!(erro.contains("já está"), "{erro}");
    }

    #[test]
    fn sem_registro_legivel_os_ajustes_da_sessao_ficam_de_fora() {
        let d = Dados::Otimiza(
            PaginaOtimizacao {
                ajustes: tudo_padrao()
                    .iter()
                    .map(|(a, e)| EstadoDoAjuste::novo(*a, *e, "valor"))
                    .collect(),
                informacoes: dp_core::Relatorio::default(),
            },
            EstadoSessao {
                registro: RegistroUsuario::default(),
                erro: Some("arquivo ilegível".to_string()),
            },
        );
        let pre = pre_marcados(&d);
        assert_eq!(contagem(&d, &pre).aplicar, 5);
        let c = pedido(&Pedido::Aplicar, &d, &pre).unwrap();
        assert_eq!(etapas(&c).len(), 1);
        assert!(c.nota.contains("3 ajuste(s) da sua sessão"), "{}", c.nota);
        // desfazer também deixa os da sessão de fora; os do sistema vão só pelo helper, que sabe o
        // que registrou
        let c = pedido(&Pedido::Desfazer, &d, &pre).unwrap();
        assert_eq!(
            etapas(&c),
            ["senha: desfazer swappiness trim-semanal perfil-desempenho"]
        );
    }

    #[test]
    fn desfazer_só_o_que_tem_reverso_e_foi_o_app_que_mudou() {
        let mut registro = RegistroUsuario::default();
        registro.registrar(Ajuste::TelaSemApagar.id(), "uint32 300", 1);
        let d = otimizacao(&tudo_padrao(), registro);
        let tudo: HashSet<String> = dp_core::AJUSTES
            .iter()
            .map(|a| a.id().to_string())
            .collect();
        // "TRIM agora" e "cache do apt" são pontuais: não entram
        assert_eq!(contagem(&d, &tudo).desfazer, 6);
        let c = pedido(&Pedido::Desfazer, &d, &tudo).unwrap();
        assert_eq!(
            etapas(&c),
            [
                "senha: desfazer swappiness trim-semanal perfil-desempenho".to_string(),
                "sessao: desfazer tela_sem_apagar".to_string(),
            ]
        );
        so_verbete_fechado(&c.etapas);
        // um ajuste da sessão que o app não aplicou: não há o que devolver
        let mouse = [Ajuste::MouseSemAceleracao.id().to_string()]
            .into_iter()
            .collect();
        assert!(pedido(&Pedido::Desfazer, &d, &mouse).is_err());
        // "Desfazer tudo" cobre os três do sistema e o que está no registro
        let c = pedido(&Pedido::DesfazerTudo, &d, &HashSet::new()).unwrap();
        assert_eq!(
            etapas(&c),
            [
                "senha: desfazer swappiness trim-semanal perfil-desempenho".to_string(),
                "sessao: desfazer tela_sem_apagar".to_string(),
            ]
        );
        assert!(c.senha);
        // "Desfazer tudo" com o registro ilegível: só o helper, que sabe o que registrou
        let d = Dados::Otimiza(
            PaginaOtimizacao {
                ajustes: tudo_padrao()
                    .iter()
                    .map(|(a, e)| EstadoDoAjuste::novo(*a, *e, "valor"))
                    .collect(),
                informacoes: dp_core::Relatorio::default(),
            },
            EstadoSessao {
                registro: RegistroUsuario::default(),
                erro: Some("ilegível".to_string()),
            },
        );
        let c = pedido(&Pedido::DesfazerTudo, &d, &HashSet::new()).unwrap();
        assert_eq!(etapas(&c).len(), 1);
    }

    #[test]
    fn reparos_da_saude_sao_um_verbete_cada() {
        let saude = Dados::Saude(dp_core::Relatorio::novo(vec![Resultado::novo(
            "dns",
            "DNS",
            "Rede",
            Nivel::Atencao,
            "falhou",
            "",
        )]));
        for (acao, verbete) in [
            (Acao::LimparDns, "dns-limpar"),
            (Acao::DestravarImpressao, "impressao-destravar"),
            (Acao::LimparTemporarios, "tmp-limpar"),
        ] {
            let c = pedido(&Pedido::Reparo(acao), &saude, &HashSet::new()).unwrap();
            assert_eq!(etapas(&c), [format!("senha: {verbete}")]);
            assert_eq!(c.texto, acao.confirmacao());
            assert!(c.senha);
            assert_eq!(c.total, 1);
        }
        // Saúde não tem caixinha nem contagem
        assert!(pre_marcados(&saude).is_empty());
        assert_eq!(contagem(&saude, &HashSet::new()), Contagem::default());
    }

    #[test]
    fn pedido_de_botao_que_nao_existe_na_pagina_e_recusado() {
        let d = drivers();
        let vazio = HashSet::new();
        assert!(pedido(&Pedido::Aplicar, &d, &vazio).is_err());
        assert!(pedido(&Pedido::Desfazer, &d, &vazio).is_err());
        assert!(pedido(&Pedido::DesfazerTudo, &d, &vazio).is_err());
        assert!(pedido(
            &Pedido::Instalar,
            &otimizacao(&tudo_padrao(), RegistroUsuario::default()),
            &vazio
        )
        .is_err());
        assert!(pedido(
            &Pedido::Firmware,
            &otimizacao(&tudo_padrao(), RegistroUsuario::default()),
            &vazio
        )
        .is_err());
    }
}
