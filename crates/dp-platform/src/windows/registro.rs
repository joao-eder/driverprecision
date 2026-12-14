//! O registro do Windows atrás de uma trait.
//!
//! O port sempre lê e grava na visão 64 bits (`KEY_WOW64_64KEY`), como o app original. As regras
//! que mexem no registro (a Otimização, os Jogos) não conhecem o registro de verdade: recebem uma
//! implementação de [`Registro`], e os testes usam um registro falso em memória.
//!
//! Os tipos de valor são os que o `winreg` do Python devolve, com os mesmos nomes do app
//! (`DWORD`, `SZ`, `MULTI_SZ`, `EXPAND_SZ`); qualquer outro tipo do Windows (inclusive o binário)
//! chega cru em [`Valor::Outros`], identificado pelo número do tipo.

use dp_core::Erro;

/// As duas raízes que o app usa (`HIVES` no original).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

/// O que o app precisa do registro: ler, gravar, apagar um valor e listar subchaves.
///
/// `get` devolve `None` em qualquer erro, como o `except OSError` do original (chave ou valor
/// inexistente, sem permissão, valor de tipo não suportado).
pub trait Registro {
    fn get(&self, raiz: Raiz, caminho: &str, nome: &str) -> Option<Valor>;
    /// Grava `valor` com o tipo pedido. Um `tipo` fora dos quatro do app (ou que não combina com o
    /// valor) devolve erro, como o `KeyError`/`ValueError` do Python.
    fn set(
        &self,
        raiz: Raiz,
        caminho: &str,
        nome: &str,
        tipo: &str,
        valor: &Valor,
    ) -> Result<(), Erro>;
    /// Apaga o valor; chave ou valor inexistente não é erro (o `FileNotFoundError` do original).
    fn delete(&self, raiz: Raiz, caminho: &str, nome: &str) -> Result<(), Erro>;
    /// Nomes das subchaves; `[]` em qualquer erro.
    fn subkeys(&self, raiz: Raiz, caminho: &str) -> Vec<String>;
}

/// O tipo que o Python não conhece em `TIPOS[nome]`: `KeyError: 'NOME'`.
pub fn erro_tipo_desconhecido(tipo: &str) -> Erro {
    Erro::novo(format!(
        "KeyError: {}",
        crate::windows::texto::repr_str(tipo)
    ))
}

/// O valor não combina com o tipo pedido (`Py2Reg`): a mesma mensagem do Python.
pub fn erro_valor_incompativel() -> Erro {
    Erro::novo("ValueError: Could not convert the data to the specified type.")
}

/// Mensagem de um erro do sistema, no formato do `std` (`... (os error N)`).
pub fn erro_sistema(codigo: u32) -> Erro {
    Erro::novo(std::io::Error::from_raw_os_error(codigo as i32).to_string())
}

/// Os quatro tipos que o app grava, com o nome e o número do Windows.
fn tipo_do_app(tipo: &str) -> Option<u32> {
    match tipo {
        "DWORD" => Some(4),     // REG_DWORD
        "SZ" => Some(1),        // REG_SZ
        "MULTI_SZ" => Some(7),  // REG_MULTI_SZ
        "EXPAND_SZ" => Some(2), // REG_EXPAND_SZ
        _ => None,
    }
}

/// Os bytes que o `Py2Reg` grava para um valor, ou o erro do Python se o valor não combina.
pub fn dados_do_valor(tipo: &str, valor: &Valor) -> Result<(u32, Vec<u8>), Erro> {
    let numero = tipo_do_app(tipo).ok_or_else(|| erro_tipo_desconhecido(tipo))?;
    let dados = match (tipo, valor) {
        ("DWORD", Valor::Dword(v)) => v.to_le_bytes().to_vec(),
        ("SZ", Valor::Sz(s)) => {
            let mut b = crate::windows::texto::utf16le(s);
            b.extend_from_slice(&[0, 0]);
            b
        }
        ("EXPAND_SZ", Valor::ExpandSz(s)) => {
            let mut b = crate::windows::texto::utf16le(s);
            b.extend_from_slice(&[0, 0]);
            b
        }
        ("MULTI_SZ", Valor::MultiSz(itens)) => {
            let mut b = Vec::new();
            for item in itens {
                b.extend_from_slice(&crate::windows::texto::utf16le(item));
                b.extend_from_slice(&[0, 0]);
            }
            b.extend_from_slice(&[0, 0]);
            b
        }
        _ => return Err(erro_valor_incompativel()),
    };
    Ok((numero, dados))
}

// --------------------------------------------------------------------------- implementação real

#[cfg(windows)]
mod real {
    use super::*;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW,
        RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, KEY_WOW64_64KEY,
    };

    /// O registro de verdade, sempre na visão 64 bits.
    #[derive(Debug, Default, Clone, Copy)]
    pub struct RegistroReal;

    /// Códigos que o `winreg` transforma em `FileNotFoundError` (`errmap.h` do CPython):
    /// 2 arquivo, 3 caminho, 15 unidade, 18 sem mais arquivos, 53 caminho de rede,
    /// 67 nome de rede, 161 caminho inválido, 206 nome comprido demais.
    const NAO_ENCONTRADO: [u32; 8] = [2, 3, 15, 18, 53, 67, 161, 206];

    /// Chave aberta que fecha sozinha, mesmo quando uma função sai mais cedo.
    struct Chave(HKEY);

    impl Drop for Chave {
        fn drop(&mut self) {
            // SAFETY: o handle veio de uma abertura bem-sucedida e só é fechado aqui.
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn larga(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn hkey(raiz: Raiz) -> HKEY {
        match raiz {
            Raiz::Hkcu => HKEY_CURRENT_USER,
            Raiz::Hklm => HKEY_LOCAL_MACHINE,
        }
    }

    fn abrir(raiz: Raiz, caminho: &str, acesso: u32) -> Result<Chave, u32> {
        let sub = larga(caminho);
        let mut chave: HKEY = std::ptr::null_mut();
        // SAFETY: `sub` termina em NUL e `chave` é um HKEY válido para escrita.
        let rc = unsafe { RegOpenKeyExW(hkey(raiz), sub.as_ptr(), 0, acesso, &mut chave) };
        if rc != ERROR_SUCCESS {
            return Err(rc);
        }
        Ok(Chave(chave))
    }

    impl Registro for RegistroReal {
        fn get(&self, raiz: Raiz, caminho: &str, nome: &str) -> Option<Valor> {
            let chave = abrir(raiz, caminho, KEY_READ | KEY_WOW64_64KEY).ok()?;
            let nome_w = larga(nome);
            let mut tipo: u32 = 0;
            let mut tamanho: u32 = 0;
            // SAFETY: `chave.0` está aberta; buffer nulo pede só o tamanho.
            let rc = unsafe {
                RegQueryValueExW(
                    chave.0,
                    nome_w.as_ptr(),
                    std::ptr::null(),
                    &mut tipo,
                    std::ptr::null_mut(),
                    &mut tamanho,
                )
            };
            if rc == 234 {
                // ERROR_MORE_DATA
                tamanho = 256;
            } else if rc != ERROR_SUCCESS {
                return None;
            }
            let mut buffer = vec![0u8; tamanho as usize];
            let rc = loop {
                let mut lido = tamanho;
                // SAFETY: o buffer tem `tamanho` bytes, o mesmo valor informado.
                let rc = unsafe {
                    RegQueryValueExW(
                        chave.0,
                        nome_w.as_ptr(),
                        std::ptr::null(),
                        &mut tipo,
                        buffer.as_mut_ptr(),
                        &mut lido,
                    )
                };
                if rc != 234 || tamanho == 0 {
                    break rc;
                }
                tamanho = tamanho.saturating_mul(2);
                buffer.resize(tamanho as usize, 0);
            };
            if rc != ERROR_SUCCESS {
                return None;
            }
            // Como o `Reg2Py` do Python: o tamanho que vale é o do buffer, não o que voltou.
            Some(de_bytes(&buffer, tipo))
        }

        fn set(
            &self,
            raiz: Raiz,
            caminho: &str,
            nome: &str,
            tipo: &str,
            valor: &Valor,
        ) -> Result<(), Erro> {
            let (numero, dados) = dados_do_valor(tipo, valor)?;
            let sub = larga(caminho);
            let mut chave: HKEY = std::ptr::null_mut();
            let mut disposicao: u32 = 0;
            // SAFETY: `sub` termina em NUL; `chave` e `disposicao` são válidos para escrita.
            let rc = unsafe {
                RegCreateKeyExW(
                    hkey(raiz),
                    sub.as_ptr(),
                    0,
                    std::ptr::null(),
                    0,
                    KEY_SET_VALUE | KEY_WOW64_64KEY,
                    std::ptr::null(),
                    &mut chave,
                    &mut disposicao,
                )
            };
            if rc != ERROR_SUCCESS {
                return Err(erro_sistema(rc));
            }
            let chave = Chave(chave);
            let nome_w = larga(nome);
            // SAFETY: chave aberta, nome termina em NUL e `dados` tem o tamanho informado.
            let rc = unsafe {
                RegSetValueExW(
                    chave.0,
                    nome_w.as_ptr(),
                    0,
                    numero,
                    dados.as_ptr(),
                    dados.len() as u32,
                )
            };
            if rc != ERROR_SUCCESS {
                return Err(erro_sistema(rc));
            }
            Ok(())
        }

        fn delete(&self, raiz: Raiz, caminho: &str, nome: &str) -> Result<(), Erro> {
            let chave = match abrir(raiz, caminho, KEY_SET_VALUE | KEY_WOW64_64KEY) {
                Ok(c) => c,
                Err(codigo) if NAO_ENCONTRADO.contains(&codigo) => return Ok(()),
                Err(codigo) => return Err(erro_sistema(codigo)),
            };
            let nome_w = larga(nome);
            // SAFETY: chave aberta e nome termina em NUL.
            let rc = unsafe { RegDeleteValueW(chave.0, nome_w.as_ptr()) };
            if rc != ERROR_SUCCESS && !NAO_ENCONTRADO.contains(&rc) {
                return Err(erro_sistema(rc));
            }
            Ok(())
        }

        fn subkeys(&self, raiz: Raiz, caminho: &str) -> Vec<String> {
            let chave = match abrir(raiz, caminho, KEY_READ | KEY_WOW64_64KEY) {
                Ok(c) => c,
                Err(_) => return Vec::new(),
            };
            let mut total: u32 = 0;
            // SAFETY: chave aberta; os demais ponteiros podem ser nulos.
            let rc = unsafe {
                RegQueryInfoKeyW(
                    chave.0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    &mut total,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if rc != ERROR_SUCCESS {
                return Vec::new();
            }
            let mut saida = Vec::new();
            for indice in 0..total {
                // O `EnumKey` do Python usa 257 (nome de até 256 caracteres sem NUL).
                let mut buffer = [0u16; 257];
                let mut tamanho: u32 = buffer.len() as u32;
                // SAFETY: buffer de 257 wchar e tamanho informado corretamente.
                let rc = unsafe {
                    RegEnumKeyExW(
                        chave.0,
                        indice,
                        buffer.as_mut_ptr(),
                        &mut tamanho,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                    )
                };
                if rc != ERROR_SUCCESS {
                    return Vec::new();
                }
                let nome = String::from_utf16_lossy(&buffer[..tamanho as usize]);
                saida.push(nome);
            }
            saida
        }
    }

    /// O `Reg2Py` do Python: bytes crus, tamanho alocado e tipo numérico → [`Valor`].
    fn de_bytes(bytes: &[u8], tipo: u32) -> Valor {
        match tipo {
            4 => {
                // REG_DWORD: os quatro primeiros bytes (zero quando vazio).
                let mut b = [0u8; 4];
                let n = bytes.len().min(4);
                b[..n].copy_from_slice(&bytes[..n]);
                Valor::Dword(u32::from_le_bytes(b))
            }
            11 => {
                // REG_QWORD
                let mut b = [0u8; 8];
                let n = bytes.len().min(8);
                b[..n].copy_from_slice(&bytes[..n]);
                Valor::Qword(u64::from_le_bytes(b))
            }
            1 | 2 => {
                // REG_SZ / REG_EXPAND_SZ: até o primeiro NUL, ignorando o último byte ímpar.
                let palavras = bytes.len() / 2;
                let mut unidades = Vec::with_capacity(palavras);
                for i in 0..palavras {
                    unidades.push(u16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]]));
                }
                let fim = unidades.iter().position(|&u| u == 0).unwrap_or(palavras);
                let texto = String::from_utf16_lossy(&unidades[..fim]);
                if tipo == 1 {
                    Valor::Sz(texto)
                } else {
                    Valor::ExpandSz(texto)
                }
            }
            7 => Valor::MultiSz(multi_sz(bytes)),
            outro => {
                if bytes.is_empty() {
                    Valor::Outros {
                        tipo: outro,
                        dados: None,
                    }
                } else {
                    Valor::Outros {
                        tipo: outro,
                        dados: Some(bytes.to_vec()),
                    }
                }
            }
        }
    }

    /// A lista do `fixupMultiSZ`/`countStrings`: as strings terminadas em NUL, sem a última vazia
    /// (o NUL final é o terminador da lista).
    fn multi_sz(bytes: &[u8]) -> Vec<String> {
        let palavras: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|par| u16::from_le_bytes([par[0], par[1]]))
            .collect();
        let total = palavras.len();
        if total == 0 {
            return Vec::new();
        }
        let fim = if palavras[total - 1] == 0 {
            total - 1
        } else {
            total
        };
        let mut saida = Vec::new();
        let mut posicao = 0;
        while posicao < fim {
            let inicio = posicao;
            while posicao < fim && palavras[posicao] != 0 {
                posicao += 1;
            }
            saida.push(String::from_utf16_lossy(&palavras[inicio..posicao]));
            posicao += 1;
        }
        saida
    }
}

#[cfg(windows)]
pub use real::RegistroReal;

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::RegistroFalso;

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

    #[test]
    fn raiz_vai_e_volta_pelo_nome_do_backup() {
        assert_eq!(Raiz::Hkcu.nome(), "HKCU");
        assert_eq!(Raiz::Hklm.nome(), "HKLM");
        assert_eq!(Raiz::por_nome("HKCU"), Some(Raiz::Hkcu));
        assert_eq!(Raiz::por_nome("HKLM"), Some(Raiz::Hklm));
        assert_eq!(Raiz::por_nome("HKCR"), None);
    }

    #[test]
    fn dados_do_valor_segue_o_py2reg() {
        // DWORD: quatro bytes little-endian.
        assert_eq!(
            dados_do_valor("DWORD", &Valor::Dword(0x0102_0304)),
            Ok((4, vec![4, 3, 2, 1]))
        );
        // SZ e EXPAND_SZ: UTF-16LE com o NUL final.
        assert_eq!(
            dados_do_valor("SZ", &Valor::Sz("a".into())),
            Ok((1, vec![b'a', 0, 0, 0]))
        );
        assert_eq!(
            dados_do_valor("EXPAND_SZ", &Valor::ExpandSz("".into())),
            Ok((2, vec![0, 0]))
        );
        // MULTI_SZ: item + NUL, e um NUL a mais no fim; lista vazia são dois bytes.
        assert_eq!(
            dados_do_valor("MULTI_SZ", &Valor::MultiSz(vec!["a".into(), "b".into()])),
            Ok((7, vec![b'a', 0, 0, 0, b'b', 0, 0, 0, 0, 0]))
        );
        assert_eq!(
            dados_do_valor("MULTI_SZ", &Valor::MultiSz(Vec::new())),
            Ok((7, vec![0, 0]))
        );
    }

    #[test]
    fn tipo_ou_valor_errado_tem_a_mensagem_do_python() {
        let erro = dados_do_valor("QWORD", &Valor::Qword(1)).unwrap_err();
        assert_eq!(erro.to_string(), "KeyError: 'QWORD'");
        let erro = dados_do_valor("DWORD", &Valor::Sz("x".into())).unwrap_err();
        assert_eq!(
            erro.to_string(),
            "ValueError: Could not convert the data to the specified type."
        );
    }

    #[test]
    fn o_registro_falso_guarda_sem_diferenca_de_caixa_e_conta_as_chamadas() {
        let reg = RegistroFalso::novo();
        reg.definir(Raiz::Hkcu, r"Software\Teste", "Valor", Valor::Dword(1));
        assert_eq!(
            reg.get(Raiz::Hkcu, r"software\teste", "valor"),
            Some(Valor::Dword(1))
        );
        assert_eq!(reg.get(Raiz::Hklm, r"Software\Teste", "Valor"), None);
        reg.set(
            Raiz::Hkcu,
            r"Software\Teste",
            "Outro",
            "SZ",
            &Valor::Sz("x".into()),
        )
        .unwrap();
        assert_eq!(
            reg.get(Raiz::Hkcu, r"Software\Teste", "Outro"),
            Some(Valor::Sz("x".into()))
        );
        reg.delete(Raiz::Hkcu, r"Software\Teste", "Valor").unwrap();
        assert_eq!(reg.get(Raiz::Hkcu, r"Software\Teste", "Valor"), None);
        assert_eq!(reg.chamadas(), 1);
        assert_eq!(reg.eventos(), ["set", "delete"]);
    }

    #[test]
    fn o_registro_falso_falha_na_chamada_pedida_e_mantem_o_evento() {
        let reg = RegistroFalso::novo();
        reg.falhar_em(vec![2]);
        for valor in 1..=3 {
            let r = reg.set(
                Raiz::Hkcu,
                r"Software\Teste",
                "V",
                "DWORD",
                &Valor::Dword(valor),
            );
            assert_eq!(r.is_err(), valor == 2);
        }
        assert_eq!(reg.chamadas(), 3);
        assert_eq!(reg.eventos(), ["set", "set", "set"]);
        assert_eq!(
            reg.get(Raiz::Hkcu, r"Software\Teste", "V"),
            Some(Valor::Dword(3))
        );
    }
}
