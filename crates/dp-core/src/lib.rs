//! Regras do DriverPrecision.
//!
//! Este crate não sabe que sistema operacional existe: não abre arquivo, não roda comando.
//! Ele define o que é um resultado de verificação, os níveis e as regras puras que transformam
//! números (porcentagem de disco, saúde da bateria, ciclos...) em nível. Os testes daqui são a
//! especificação que qualquer plataforma (Linux, Windows, macOS) precisa obedecer.

pub mod erro;
pub mod windows;

pub use erro::Erro;
use serde::{Deserialize, Serialize};

/// Gravidade de um resultado. A ordem importa: o estado geral do relatório é o pior nível.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Nivel {
    /// Nada a fazer.
    Ok,
    /// Informação útil, sem ação necessária.
    Info,
    /// Vale a pena olhar; não é urgente.
    Aviso,
    /// Precisa de atenção.
    Atencao,
    /// Não se aplica a esta máquina (desktop sem bateria, ferramenta ausente, sem permissão).
    Inaplicavel,
}

impl Nivel {
    pub fn rotulo(self) -> &'static str {
        match self {
            Nivel::Ok => "OK",
            Nivel::Info => "Informação",
            Nivel::Aviso => "Aviso",
            Nivel::Atencao => "Atenção",
            Nivel::Inaplicavel => "Não se aplica",
        }
    }

    /// Letra curta para o CLI e para testes.
    pub fn simbolo(self) -> &'static str {
        match self {
            Nivel::Ok => "OK",
            Nivel::Info => "i",
            Nivel::Aviso => "!",
            Nivel::Atencao => "!!",
            Nivel::Inaplicavel => "-",
        }
    }

    /// Um resultado "não se aplica" não piora o estado geral, mas também não conta como OK.
    pub fn conta_para_o_geral(self) -> bool {
        !matches!(self, Nivel::Inaplicavel)
    }
}

/// O que uma verificação descobriu na máquina.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resultado {
    pub id: String,
    pub nome: String,
    pub categoria: String,
    pub nivel: Nivel,
    /// O que foi encontrado, em uma linha ("93% livre de 237 GB").
    pub detalhe: String,
    /// O que o usuário pode fazer; vazio quando não há ação.
    pub dica: String,
    /// A manutenção que o próprio app faz por este item (sempre com a senha do usuário).
    /// `None`: o item só informa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acao: Option<Acao>,
}

impl Resultado {
    pub fn novo(
        id: &str,
        nome: &str,
        categoria: &str,
        nivel: Nivel,
        detalhe: impl Into<String>,
        dica: impl Into<String>,
    ) -> Self {
        Resultado {
            id: id.to_string(),
            nome: nome.to_string(),
            categoria: categoria.to_string(),
            nivel,
            detalhe: detalhe.into(),
            dica: dica.into(),
            acao: None,
        }
    }

    /// O mesmo resultado, com a ação que o app pode fazer por este item.
    pub fn com_acao(mut self, acao: Acao) -> Self {
        self.acao = Some(acao);
        self
    }
}

/// Manutenção que o app sabe fazer. É uma lista fechada: a interface só oferece o que está aqui, e
/// cada plataforma decide como cada ação é executada (no Linux, pelo binário privilegiado).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Acao {
    /// Deixa o swappiness neste valor (0 a 100).
    Swappiness(u8),
    /// TRIM dos SSDs agora.
    Trim,
    /// Apaga os pacotes que o apt já baixou (eles são baixados de novo se precisar).
    LimparCachePacotes,
    /// Limpa o cache DNS.
    LimparDns,
    /// Remove os temporários que já passaram do prazo.
    LimparTemporarios,
    /// Cancela os trabalhos presos e religa as impressoras paradas.
    DestravarImpressao,
    /// Liga o TRIM semanal do sistema (`fstrim.timer`).
    TrimSemanal,
    /// Põe o perfil de energia em desempenho.
    PerfilDesempenho,
}

impl Acao {
    /// O que o botão diz.
    pub fn rotulo(self) -> String {
        match self {
            Acao::Swappiness(v) => format!("Aplicar swappiness {v}"),
            Acao::Trim => "Fazer TRIM agora".to_string(),
            Acao::LimparCachePacotes => "Limpar cache do apt".to_string(),
            Acao::LimparDns => "Limpar cache DNS".to_string(),
            Acao::LimparTemporarios => "Limpar temporários".to_string(),
            Acao::DestravarImpressao => "Destravar impressão".to_string(),
            Acao::TrimSemanal => "Ligar TRIM semanal".to_string(),
            Acao::PerfilDesempenho => "Perfil de energia: desempenho".to_string(),
        }
    }

    /// O que será feito, para a pessoa confirmar antes de o app pedir a senha.
    pub fn confirmacao(self) -> String {
        match self {
            Acao::Swappiness(v) => format!(
                "O uso da swap (memória de troca em disco) vai passar a começar só quando a memória \
                 estiver quase toda usada (swappiness {v}). Vale agora e depois de reiniciar. Não \
                 perde nada, e dá para desfazer com o botão Desfazer."
            ),
            Acao::Trim => "Vai avisar ao SSD quais espaços estão livres, para ele manter a velocidade \
                 de gravação. Leva de segundos a alguns minutos e não apaga nenhum arquivo."
                .to_string(),
            Acao::LimparCachePacotes => "Vai apagar os pacotes que o apt já baixou e já instalou. Nenhum \
                 programa é removido; se algum pacote faltar, o apt baixa de novo."
                .to_string(),
            Acao::LimparDns => "Vai esquecer as respostas de nomes que o sistema guardou. Os sites \
                 passam a ser consultados de novo; nada é desconfigurado."
                .to_string(),
            Acao::LimparTemporarios => {
                "Vai remover dos arquivos temporários só o que já passou do prazo definido pelo \
                 próprio sistema (em /tmp, no Ubuntu: mais de 30 dias sem uso) — a mesma limpeza que o sistema \
                 faz sozinho todo dia."
                    .to_string()
            }
            Acao::DestravarImpressao => "Vai cancelar os trabalhos presos nas impressoras paradas e \
                 liberar essas filas de novo. Impressoras que estão funcionando não são tocadas."
                .to_string(),
            Acao::TrimSemanal => "Vai ligar o agendamento do próprio sistema para o TRIM do SSD rodar \
                 sozinho uma vez por semana. Nenhum arquivo é tocado agora, e dá para desfazer com o \
                 botão Desfazer."
                .to_string(),
            Acao::PerfilDesempenho => "Vai trocar o plano de energia para desempenho. O PC fica mais \
                 rápido e gasta um pouco mais de energia; em notebook, a bateria dura menos. O plano \
                 que estava antes fica guardado, e dá para desfazer com o botão Desfazer."
                .to_string(),
        }
    }

    /// A mensagem quando deu certo.
    pub fn feito(self) -> String {
        match self {
            Acao::Swappiness(v) => format!("swappiness agora em {v}"),
            Acao::Trim => "TRIM do SSD executado".to_string(),
            Acao::LimparCachePacotes => "cache do apt limpo".to_string(),
            Acao::LimparDns => "cache DNS limpo".to_string(),
            Acao::LimparTemporarios => "limpeza dos temporários executada".to_string(),
            Acao::DestravarImpressao => "impressão destravada".to_string(),
            Acao::TrimSemanal => "TRIM semanal ligado".to_string(),
            Acao::PerfilDesempenho => "perfil de energia em desempenho".to_string(),
        }
    }
}

// --------------------------------------------------------------------------- ajustes (Otimização)

/// O quanto um ajuste pode incomodar se não combinar com o uso da pessoa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Risco {
    Baixo,
    Medio,
    Alto,
}

impl Risco {
    pub fn rotulo(self) -> &'static str {
        match self {
            Risco::Baixo => "Baixo",
            Risco::Medio => "Médio",
            Risco::Alto => "Alto",
        }
    }
}

/// Situação de um ajuste perto do que o app deixaria (os mesmos estados da tela Otimização do
/// Windows: ● Ativo, ○ Padrão, ◐ Parcial, — Não se aplica).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EstadoAjuste {
    /// Já está como o app deixaria.
    Ativo,
    /// Ainda no valor de antes; dá para aplicar.
    Padrao,
    /// Aplicado em parte (ex.: perfil de desempenho reduzido pelo sistema agora).
    Parcial,
    /// Não se aplica a esta máquina (sem SSD, sem GNOME, ferramenta ausente).
    Inaplicavel,
}

impl EstadoAjuste {
    pub fn rotulo(self) -> &'static str {
        match self {
            EstadoAjuste::Ativo => "● Ativo",
            EstadoAjuste::Padrao => "○ Padrão",
            EstadoAjuste::Parcial => "◐ Parcial",
            EstadoAjuste::Inaplicavel => "— Não se aplica",
        }
    }

    /// Se a linha tem caixinha (dá para aplicar).
    pub fn marcavel(self) -> bool {
        self != EstadoAjuste::Inaplicavel
    }

    /// Se ainda dá para aplicar (e por isso "Marcar recomendados" marca).
    pub fn aplicavel(self) -> bool {
        matches!(self, EstadoAjuste::Padrao | EstadoAjuste::Parcial)
    }
}

/// Um ajuste da tela Otimização. É uma lista fechada, como [`Acao`]: a interface só oferece o que
/// está aqui. Os do sistema viram uma [`Acao`] (senha, pelo binário privilegiado); os da sessão do
/// usuário são preferências do próprio usuário (sem senha), com o valor original guardado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Ajuste {
    Swappiness,
    TrimAgora,
    TrimSemanal,
    PerfilDesempenho,
    TelaSemApagar,
    SemSuspenderSozinho,
    MouseSemAceleracao,
    LimparCachePacotes,
}

/// Todos os ajustes, na ordem da tela.
pub const AJUSTES: &[Ajuste] = &[
    Ajuste::Swappiness,
    Ajuste::TrimAgora,
    Ajuste::TrimSemanal,
    Ajuste::PerfilDesempenho,
    Ajuste::TelaSemApagar,
    Ajuste::SemSuspenderSozinho,
    Ajuste::MouseSemAceleracao,
    Ajuste::LimparCachePacotes,
];

/// O swappiness que o app oferece aplicar.
pub const SWAPPINESS_RECOMENDADO: u8 = 10;

impl Ajuste {
    /// Id estável (chave da caixinha, do registro e do JSON).
    pub fn id(self) -> &'static str {
        match self {
            Ajuste::Swappiness => "swappiness",
            Ajuste::TrimAgora => "trim_agora",
            Ajuste::TrimSemanal => "trim_semanal",
            Ajuste::PerfilDesempenho => "perfil_desempenho",
            Ajuste::TelaSemApagar => "tela_sem_apagar",
            Ajuste::SemSuspenderSozinho => "sem_suspender_sozinho",
            Ajuste::MouseSemAceleracao => "mouse_sem_aceleracao",
            Ajuste::LimparCachePacotes => "cache_apt",
        }
    }

    pub fn por_id(id: &str) -> Option<Ajuste> {
        AJUSTES.iter().copied().find(|a| a.id() == id)
    }

    /// O nome na linha e no diálogo de confirmação.
    pub fn nome(self) -> &'static str {
        match self {
            Ajuste::Swappiness => "Swappiness 10 (menos troca em disco)",
            Ajuste::TrimAgora => "TRIM do SSD agora",
            Ajuste::TrimSemanal => "TRIM automático toda semana",
            Ajuste::PerfilDesempenho => "Perfil de energia: desempenho",
            Ajuste::TelaSemApagar => "Tela nunca apagar sozinha",
            Ajuste::SemSuspenderSozinho => "Não suspender sozinho na tomada",
            Ajuste::MouseSemAceleracao => "Mouse sem aceleração",
            Ajuste::LimparCachePacotes => "Limpar cache do apt",
        }
    }

    /// O grupo da tabela.
    pub fn categoria(self) -> &'static str {
        match self {
            Ajuste::Swappiness
            | Ajuste::TrimAgora
            | Ajuste::TrimSemanal
            | Ajuste::PerfilDesempenho => "Sistema (pede a sua senha)",
            Ajuste::TelaSemApagar | Ajuste::SemSuspenderSozinho | Ajuste::MouseSemAceleracao => {
                "Sua sessão (sem senha)"
            }
            Ajuste::LimparCachePacotes => "Limpeza (pede a sua senha)",
        }
    }

    /// O que o ajuste faz, mostrado quando a linha é selecionada.
    pub fn desc(self) -> &'static str {
        match self {
            Ajuste::Swappiness => {
                "Com swappiness menor, o sistema só usa a swap (memória de troca em disco) quando a \
                 memória está quase toda ocupada, em vez de guardar coisas no disco antes da hora. \
                 Vale agora e depois de reiniciar."
            }
            Ajuste::TrimAgora => {
                "Avisa ao SSD quais espaços estão livres, para ele manter a velocidade de gravação. \
                 Leva de segundos a alguns minutos e não apaga nenhum arquivo. É uma ação pontual: \
                 não tem desfazer."
            }
            Ajuste::TrimSemanal => {
                "Liga o agendamento do próprio sistema para o TRIM do SSD rodar sozinho uma vez por \
                 semana. Sem ele, o SSD perde velocidade de gravação com o tempo."
            }
            Ajuste::PerfilDesempenho => {
                "Põe o plano de energia no máximo, para o processador não economizar energia no meio \
                 de um jogo ou de um trabalho pesado. Em notebook, a bateria dura menos (e o próprio \
                 sistema pode reduzir o perfil quando está no colo ou na bateria)."
            }
            Ajuste::TelaSemApagar => {
                "O Ubuntu deixa de apagar a tela quando você para de usar o PC — bom para acompanhar \
                 um jogo, uma renderização ou uma planilha de longa duração. Por tabela, a tela de \
                 bloqueio (que só aparece depois da tela apagar) também deixa de surgir sozinha; em \
                 notebook, gasta mais bateria."
            }
            Ajuste::SemSuspenderSozinho => {
                "Com o cabo de energia ligado, o PC não entra em suspensão por ficar parado: \
                 downloads, jogos e renderizações longas não são interrompidos. Na bateria nada muda."
            }
            Ajuste::MouseSemAceleracao => {
                "Perfil de aceleração \"flat\": o ponteiro anda sempre a mesma distância para o mesmo \
                 movimento do mouse (mira 1:1), como a maioria dos jogos usa. Não muda a velocidade \
                 nem a sensibilidade, e vale para o mouse — o touchpad fica como está."
            }
            Ajuste::LimparCachePacotes => {
                "Apaga os pacotes que o apt já baixou e já instalou, liberando espaço em disco. \
                 Nenhum programa é removido; se algum pacote faltar, o apt baixa de novo. É uma \
                 ação pontual: não tem desfazer."
            }
        }
    }

    pub fn risco(self) -> Risco {
        match self {
            // em notebook, a bateria dura menos
            Ajuste::PerfilDesempenho => Risco::Medio,
            _ => Risco::Baixo,
        }
    }

    /// Se "Marcar recomendados" marca este ajuste.
    pub fn recomendado(self) -> bool {
        self.risco() != Risco::Alto
    }

    /// Se aplica pelo binário privilegiado (o sistema pede a senha).
    pub fn pede_senha(self) -> bool {
        self.acao().is_some()
    }

    /// Se dá para voltar ao valor de antes com o Desfazer.
    pub fn tem_reverso(self) -> bool {
        !matches!(self, Ajuste::TrimAgora | Ajuste::LimparCachePacotes)
    }

    /// A ação do binário privilegiado para os ajustes do sistema; `None` nos da sessão.
    pub fn acao(self) -> Option<Acao> {
        match self {
            Ajuste::Swappiness => Some(Acao::Swappiness(SWAPPINESS_RECOMENDADO)),
            Ajuste::TrimAgora => Some(Acao::Trim),
            Ajuste::TrimSemanal => Some(Acao::TrimSemanal),
            Ajuste::PerfilDesempenho => Some(Acao::PerfilDesempenho),
            Ajuste::LimparCachePacotes => Some(Acao::LimparCachePacotes),
            Ajuste::TelaSemApagar | Ajuste::SemSuspenderSozinho | Ajuste::MouseSemAceleracao => {
                None
            }
        }
    }
}

/// Um ajuste lido na máquina: a situação e o que vale agora ("swappiness = 60", "último TRIM: …").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EstadoDoAjuste {
    pub ajuste: Ajuste,
    pub estado: EstadoAjuste,
    pub atual: String,
}

impl EstadoDoAjuste {
    pub fn novo(ajuste: Ajuste, estado: EstadoAjuste, atual: impl Into<String>) -> Self {
        EstadoDoAjuste {
            ajuste,
            estado,
            atual: atual.into(),
        }
    }
}

/// A msg do topo da tela Otimização: "N de M ajustes estão ativos." (os que não se aplicam contam
/// no total, como no Windows).
pub fn resumo_ajustes(lista: &[EstadoDoAjuste]) -> String {
    let ativos = lista
        .iter()
        .filter(|i| i.estado == EstadoAjuste::Ativo)
        .count();
    format!("{ativos} de {} ajustes estão ativos.", lista.len())
}

/// Os ajustes que ficam marcados ao abrir a tela ou com "Marcar recomendados": os recomendados que
/// ainda não estão ativos e se aplicam a esta máquina.
pub fn recomendados(lista: &[EstadoDoAjuste]) -> Vec<&'static str> {
    lista
        .iter()
        .filter(|i| i.estado.aplicavel() && i.ajuste.recomendado())
        .map(|i| i.ajuste.id())
        .collect()
}

/// Conjunto de resultados, na ordem em que a tela mostra.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relatorio {
    pub resultados: Vec<Resultado>,
}

impl Relatorio {
    pub fn novo(resultados: Vec<Resultado>) -> Self {
        Relatorio { resultados }
    }

    /// Pior nível entre os resultados que contam.
    pub fn geral(&self) -> Nivel {
        self.resultados
            .iter()
            .filter(|r| r.nivel.conta_para_o_geral())
            .map(|r| r.nivel)
            .max()
            .unwrap_or(Nivel::Ok)
    }

    pub fn contar(&self, nivel: Nivel) -> usize {
        self.resultados.iter().filter(|r| r.nivel == nivel).count()
    }

    pub fn primeiro(&self, id: &str) -> Option<&Resultado> {
        self.resultados.iter().find(|r| r.id == id)
    }
}

// --------------------------------------------------------------------------- regras puras

/// Espaço livre em disco: abaixo de 5% é atenção, abaixo de 15% é aviso.
pub fn nivel_espaco_disco(livre_pct: f64) -> Nivel {
    if livre_pct < 5.0 {
        Nivel::Atencao
    } else if livre_pct < 15.0 {
        Nivel::Aviso
    } else {
        Nivel::Ok
    }
}

/// Memória disponível: abaixo de 10% é atenção, abaixo de 20% é aviso.
pub fn nivel_memoria(disponivel_pct: f64) -> Nivel {
    if disponivel_pct < 10.0 {
        Nivel::Atencao
    } else if disponivel_pct < 20.0 {
        Nivel::Aviso
    } else {
        Nivel::Ok
    }
}

/// Saúde da bateria (carga máxima atual / capacidade de fábrica): abaixo de 40% é atenção, abaixo de 60% é aviso.
pub fn nivel_saude_bateria(saude_pct: f64) -> Nivel {
    if saude_pct < 40.0 {
        Nivel::Atencao
    } else if saude_pct < 60.0 {
        Nivel::Aviso
    } else {
        Nivel::Ok
    }
}

/// Ciclos de carga: 1000 é o que a maioria dos fabricantes considera o fim da vida útil.
pub fn nivel_ciclos_bateria(ciclos: u32) -> Nivel {
    if ciclos >= 1000 {
        Nivel::Atencao
    } else if ciclos >= 600 {
        Nivel::Aviso
    } else {
        Nivel::Ok
    }
}

/// Formata bytes em GB/TB com uma casa decimal, no padrão do programa ("237,4 GB" em pt-BR usa vírgula).
pub fn gb(bytes: u64) -> String {
    let g = bytes as f64 / 1e9;
    if g >= 1000.0 {
        format!("{:.1} TB", g / 1000.0)
    } else {
        format!("{g:.1} GB")
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn acao_tem_rotulo_confirmacao_e_mensagem_para_toda_variante() {
        let acoes = [
            Acao::Swappiness(10),
            Acao::Trim,
            Acao::LimparCachePacotes,
            Acao::LimparDns,
            Acao::LimparTemporarios,
            Acao::DestravarImpressao,
            Acao::TrimSemanal,
            Acao::PerfilDesempenho,
        ];
        let mut rotulos: Vec<String> = Vec::new();
        for a in acoes {
            assert!(!a.confirmacao().trim().is_empty());
            assert!(!a.feito().trim().is_empty());
            rotulos.push(a.rotulo());
        }
        // botões distintos, senão a pessoa não sabe o que cada um faz
        rotulos.sort();
        rotulos.dedup();
        assert_eq!(rotulos.len(), acoes.len());
        assert_eq!(Acao::Swappiness(10).rotulo(), "Aplicar swappiness 10");
        assert!(Acao::Swappiness(10).confirmacao().contains("desfazer"));
        assert!(Acao::DestravarImpressao
            .confirmacao()
            .contains("não são tocadas"));
    }

    #[test]
    fn todo_ajuste_tem_nome_descricao_risco_e_mapeia_para_uma_acao_ou_para_a_sessao() {
        let mut ids: Vec<&str> = Vec::new();
        for a in AJUSTES {
            assert_eq!(Ajuste::por_id(a.id()), Some(*a));
            assert!(a.nome().len() > 8, "{}", a.id());
            assert!(a.desc().len() > 90, "{}", a.desc());
            assert!(!a.categoria().is_empty());
            // os do sistema passam pelo helper (com senha); os da sessão, não
            assert_eq!(a.pede_senha(), a.acao().is_some(), "{}", a.id());
            // ajuste sem reverso é só o que não muda configuração (ações pontuais)
            if !a.tem_reverso() {
                assert!(
                    matches!(a.acao(), Some(Acao::Trim) | Some(Acao::LimparCachePacotes)),
                    "{}",
                    a.id()
                );
            }
            ids.push(a.id());
        }
        ids.sort();
        let total = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), total);
        assert_eq!(AJUSTES.len(), 8);
        assert_eq!(Ajuste::Swappiness.acao(), Some(Acao::Swappiness(10)));
        assert_eq!(Ajuste::TelaSemApagar.acao(), None);
    }

    #[test]
    fn resumo_conta_os_ativos_e_recomendados_sao_os_que_faltam() {
        use EstadoAjuste::{Ativo, Inaplicavel, Padrao, Parcial};
        let lista = [
            EstadoDoAjuste::novo(Ajuste::Swappiness, Ativo, "swappiness = 10"),
            EstadoDoAjuste::novo(Ajuste::TrimAgora, Padrao, "último TRIM: nunca"),
            EstadoDoAjuste::novo(Ajuste::PerfilDesempenho, Parcial, "desempenho (reduzido)"),
            EstadoDoAjuste::novo(Ajuste::TelaSemApagar, Inaplicavel, "sem GNOME"),
        ];
        assert_eq!(resumo_ajustes(&lista), "1 de 4 ajustes estão ativos.");
        assert_eq!(recomendados(&lista), ["trim_agora", "perfil_desempenho"]);
        assert!(!Inaplicavel.marcavel() && Padrao.marcavel() && Ativo.marcavel());
        assert!(!Ativo.aplicavel() && !Inaplicavel.aplicavel());
        assert_eq!(Risco::Baixo.rotulo(), "Baixo");
        assert_eq!(EstadoAjuste::Inaplicavel.rotulo(), "— Não se aplica");
        let json = serde_json::to_string(&lista[1]).unwrap();
        assert!(json.contains("\"ajuste\":\"TrimAgora\""), "{json}");
    }

    #[test]
    fn resultado_nao_tem_acao_por_padrao_e_o_json_omite() {
        let r = Resultado::novo("x", "X", "C", Nivel::Ok, "d", "");
        assert_eq!(r.acao, None);
        let json = serde_json::to_string(&r).unwrap();
        assert!(!json.contains("acao"), "{json}");
        let de_volta: Resultado = serde_json::from_str(&json).unwrap();
        assert_eq!(de_volta, r);

        let r = r.com_acao(Acao::LimparDns);
        let json = serde_json::to_string(&r).unwrap();
        assert!(json.contains("\"acao\":\"LimparDns\""), "{json}");
        let de_volta: Resultado = serde_json::from_str(&json).unwrap();
        assert_eq!(de_volta.acao, Some(Acao::LimparDns));
        let json = serde_json::to_string(&r.com_acao(Acao::Swappiness(10))).unwrap();
        assert!(json.contains("\"acao\":{\"Swappiness\":10}"), "{json}");
    }

    #[test]
    fn ordem_dos_niveis() {
        assert!(
            Nivel::Ok < Nivel::Info && Nivel::Info < Nivel::Aviso && Nivel::Aviso < Nivel::Atencao
        );
        assert_eq!(Nivel::Inaplicavel.rotulo(), "Não se aplica");
    }

    #[test]
    fn espaco_de_disco() {
        assert_eq!(nivel_espaco_disco(4.9), Nivel::Atencao);
        assert_eq!(nivel_espaco_disco(5.0), Nivel::Aviso);
        assert_eq!(nivel_espaco_disco(14.9), Nivel::Aviso);
        assert_eq!(nivel_espaco_disco(15.0), Nivel::Ok);
    }

    #[test]
    fn memoria_e_bateria() {
        assert_eq!(nivel_memoria(9.0), Nivel::Atencao);
        assert_eq!(nivel_memoria(15.0), Nivel::Aviso);
        assert_eq!(nivel_memoria(50.0), Nivel::Ok);
        assert_eq!(nivel_saude_bateria(39.0), Nivel::Atencao);
        assert_eq!(nivel_saude_bateria(82.5), Nivel::Ok);
        assert_eq!(nivel_ciclos_bateria(275), Nivel::Ok);
        assert_eq!(nivel_ciclos_bateria(600), Nivel::Aviso);
        assert_eq!(nivel_ciclos_bateria(1200), Nivel::Atencao);
    }

    #[test]
    fn formata_bytes() {
        assert_eq!(gb(1_000_000_000), "1.0 GB");
        assert_eq!(gb(237_400_000_000), "237.4 GB");
        assert_eq!(gb(2_500_000_000_000), "2.5 TB");
    }

    #[test]
    fn relatorio_geral_e_o_pior_nivel() {
        let r = Relatorio::novo(vec![
            Resultado::novo("a", "A", "cat", Nivel::Ok, "", ""),
            Resultado::novo("b", "B", "cat", Nivel::Aviso, "", ""),
            Resultado::novo("c", "C", "cat", Nivel::Inaplicavel, "", ""),
        ]);
        assert_eq!(r.geral(), Nivel::Aviso);
        assert_eq!(r.contar(Nivel::Inaplicavel), 1);
        assert_eq!(r.primeiro("b").map(|x| x.nome.as_str()), Some("B"));
        assert_eq!(r.primeiro("zzz"), None);
    }
}
