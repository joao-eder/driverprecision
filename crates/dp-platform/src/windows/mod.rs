//! Os módulos do Windows: registro, comandos, arquivos, rede, texto, drivers, otimização, jogos e
//! saúde.
//!
//! Tudo aqui compila em qualquer sistema; só as peças que falam com o Windows de verdade (o
//! registro, o `CreateProcess` dos comandos, o `IsUserAnAdmin` e o transporte HTTPS) são
//! `#[cfg(windows)]`. Assim as regras puras (texto, URL, glob, proxy, arquivos atômicos, decisões
//! de jogos e de saúde) são testadas aqui e no CI do Linux, além do CI do Windows.

pub mod arquivos;
pub mod comandos;
pub mod download;
pub mod fontes;
pub mod hash;
pub mod instalacao;
pub mod inventario;
pub mod jogos;
pub mod otimizacao;
pub mod rede;
pub mod registro;
pub mod relogio;
pub mod saude;
pub mod scan;
pub mod texto;
pub mod trabalho;
pub mod zip;

#[cfg(test)]
pub mod falso;

/// A versão do port. O Python usa `VERSION = "1.6.1"`; o Rust usa a versão do workspace até o
/// mantenedor decidir se as duas devem andar juntas.
pub const VERSAO: &str = env!("CARGO_PKG_VERSION");

/// O `User-Agent` do app, igual ao do original (`UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)
/// DriverPrecision/" + VERSION`), com a versão deste binário.
pub fn ua() -> String {
    format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) DriverPrecision/{VERSAO}")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_user_agent_tem_o_formato_do_python() {
        assert_eq!(
            ua(),
            format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) DriverPrecision/{VERSAO}")
        );
    }
}
