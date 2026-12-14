//! Os tipos de dados do registro do Windows, sem I/O.
//!
//! Eles são compartilhados pelas regras ([`crate::windows::otimizacao`]) e pela plataforma
//! (`dp_platform::windows::registro`), que reexporta estes tipos e implementa a leitura e a
//! gravação. Como são só dados, cabem no núcleo: o catálogo dos ajustes guarda valores e chaves
//! do registro, e quem aplica precisa dos mesmos tipos para ler o original e devolvê-lo.

use std::fmt;

/// As duas raízes que o app usa (`HIVES` no original).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Raiz {
    /// `HKEY_CURRENT_USER`
    Hkcu,
    /// `HKEY_LOCAL_MACHINE`
    Hklm,
}

impl Raiz {
    /// O nome usado no backup (`HKCU`, `HKLM`).
    pub fn nome(self) -> &'static str {
        match self {
            Raiz::Hkcu => "HKCU",
            Raiz::Hklm => "HKLM",
        }
    }

    /// A raiz a partir do nome do backup; `None` para qualquer outro nome.
    pub fn por_nome(nome: &str) -> Option<Raiz> {
        match nome {
            "HKCU" => Some(Raiz::Hkcu),
            "HKLM" => Some(Raiz::Hklm),
            _ => None,
        }
    }
}

impl fmt::Display for Raiz {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.nome())
    }
}

/// Um valor do registro, na forma em que o `winreg` o devolve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Valor {
    Dword(u32),
    Qword(u64),
    Sz(String),
    ExpandSz(String),
    MultiSz(Vec<String>),
    /// `REG_BINARY` e qualquer tipo que o app não conhece: os bytes crus. `dados: None` é o `None`
    /// que o Python devolve para um valor de tamanho zero.
    Outros {
        tipo: u32,
        dados: Option<Vec<u8>>,
    },
}

impl Valor {
    /// O nome do tipo como o app o guarda: `DWORD`, `SZ`, `MULTI_SZ`, `EXPAND_SZ`; os demais
    /// viram o número (`TIPOS_INV.get(t, str(t))` no original).
    pub fn tipo(&self) -> String {
        match self {
            Valor::Dword(_) => "DWORD".to_string(),
            Valor::Sz(_) => "SZ".to_string(),
            Valor::MultiSz(_) => "MULTI_SZ".to_string(),
            Valor::ExpandSz(_) => "EXPAND_SZ".to_string(),
            Valor::Qword(_) => "11".to_string(),
            Valor::Outros { tipo, .. } => tipo.to_string(),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn raiz_vai_e_volta_pelo_nome_do_backup() {
        assert_eq!(Raiz::Hkcu.nome(), "HKCU");
        assert_eq!(Raiz::Hklm.nome(), "HKLM");
        assert_eq!(Raiz::por_nome("HKCU"), Some(Raiz::Hkcu));
        assert_eq!(Raiz::por_nome("HKLM"), Some(Raiz::Hklm));
        assert_eq!(Raiz::por_nome("HKCR"), None);
        assert_eq!(Raiz::Hklm.to_string(), "HKLM");
    }

    #[test]
    fn tipo_do_valor_tem_os_nomes_do_app() {
        assert_eq!(Valor::Dword(1).tipo(), "DWORD");
        assert_eq!(Valor::Sz("x".into()).tipo(), "SZ");
        assert_eq!(Valor::ExpandSz("x".into()).tipo(), "EXPAND_SZ");
        assert_eq!(Valor::MultiSz(vec!["x".into()]).tipo(), "MULTI_SZ");
        assert_eq!(Valor::Qword(1).tipo(), "11");
        assert_eq!(
            Valor::Outros {
                tipo: 3,
                dados: Some(vec![1])
            }
            .tipo(),
            "3"
        );
    }
}
