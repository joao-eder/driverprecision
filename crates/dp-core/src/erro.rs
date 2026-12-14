//! O erro do programa: um texto pronto para a tela.
//!
//! O programa em Python mostra uma exceção com `dp.erro_texto`: as mensagens do próprio programa
//! (`RuntimeError`) vão como estão, e as dos outros tipos ganham o nome do tipo na frente
//! (`"HTTPError: HTTP Error 404: Not Found"`, `"ValueError: URL inválida"`). [`Erro`] já carrega
//! esse texto final, porque é o que a tela e o relatório mostram.
//!
//! `estado_http` guarda o código da resposta nos erros de HTTP: é o `HTTPError.code` do Python,
//! usado para o download não tentar de novo um 404.

use std::fmt;
use std::io;

/// Um erro que sobe até a tela. Veja o [doc do módulo](self).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Erro {
    /// Texto final, como a tela mostra.
    mensagem: String,
    /// Código da resposta HTTP nos erros de HTTP (`HTTPError.code`).
    estado_http: Option<u16>,
}

impl Erro {
    /// Erro do próprio programa (`RuntimeError` do Python): o texto vai como está. Para os erros
    /// de outro tipo, o chamador escreve o tipo na frente, como em `"ValueError: URL inválida"`.
    pub fn novo(texto: impl Into<String>) -> Self {
        Erro {
            mensagem: texto.into(),
            estado_http: None,
        }
    }

    /// `HTTPError` do Python: o texto é `HTTPError: HTTP Error <código>: <motivo>`.
    pub fn http(estado: u16, motivo: &str) -> Self {
        Erro {
            mensagem: format!("HTTPError: HTTP Error {estado}: {motivo}"),
            estado_http: Some(estado),
        }
    }

    /// `HTTPError` com o texto do motivo já montado (o `http_error_302` do `urllib` acrescenta
    /// avisos ao motivo: redirecionamento para outro esquema, laço infinito).
    pub fn http_com(estado: u16, motivo: impl AsRef<str>) -> Self {
        Erro {
            mensagem: format!("HTTPError: HTTP Error {estado}: {}", motivo.as_ref()),
            estado_http: Some(estado),
        }
    }

    /// O texto final, como a tela mostra.
    pub fn mensagem(&self) -> &str {
        &self.mensagem
    }

    /// Código da resposta HTTP, quando é um erro de HTTP.
    pub fn estado_http(&self) -> Option<u16> {
        self.estado_http
    }
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.mensagem)
    }
}

impl std::error::Error for Erro {}

/// Erro do sistema (arquivo, conexão, registro): fica só a mensagem, sem o nome da classe que o
/// Python poria na frente (`OSError:`, `PermissionError:`).
impl From<io::Error> for Erro {
    fn from(e: io::Error) -> Self {
        Erro::novo(e.to_string())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn http_leva_o_tipo_o_codigo_e_o_motivo() {
        let e = Erro::http(404, "Not Found");
        assert_eq!(e.mensagem(), "HTTPError: HTTP Error 404: Not Found");
        assert_eq!(e.to_string(), "HTTPError: HTTP Error 404: Not Found");
        assert_eq!(e.estado_http(), Some(404));
    }

    #[test]
    fn http_com_aceita_o_motivo_montado_pelo_redirecionamento() {
        let e = Erro::http_com(302, "Found - Redirection to url 'ftp://x' is not allowed");
        assert_eq!(
            e.mensagem(),
            "HTTPError: HTTP Error 302: Found - Redirection to url 'ftp://x' is not allowed"
        );
        assert_eq!(e.estado_http(), Some(302));
    }

    #[test]
    fn erro_do_programa_e_o_texto_como_esta() {
        let e = Erro::novo("não foi possível abrir o catálogo");
        assert_eq!(e.mensagem(), "não foi possível abrir o catálogo");
        assert_eq!(e.estado_http(), None);
        // o tipo na frente é o chamador que escreve, igual ao erro_texto do Python
        assert_eq!(
            Erro::novo("ValueError: URL inválida").mensagem(),
            "ValueError: URL inválida"
        );
    }

    #[test]
    fn erro_de_io_vira_erro_so_com_a_mensagem() {
        let e: Erro = io::Error::other("disco cheio").into();
        assert_eq!(e.mensagem(), "disco cheio");
        assert_eq!(e.estado_http(), None);
        assert_ne!(e, Erro::http(500, "Internal Server Error"));
    }
}
