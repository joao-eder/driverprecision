//! Regras do DriverPrecision.
//!
//! Este crate não sabe que sistema operacional existe: não abre arquivo, não roda comando.
//! Ele define o que é um resultado de verificação, os níveis e as regras puras que transformam
//! números (porcentagem de disco, saúde da bateria, ciclos...) em nível. Os testes daqui são a
//! especificação que qualquer plataforma (Linux, Windows, macOS) precisa obedecer.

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
        }
    }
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
