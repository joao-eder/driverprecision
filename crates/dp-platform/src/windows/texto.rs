//! Texto do Windows: como o programa em Python decodifica a saída dos programas, lê o erro do
//! PowerShell e escreve um texto no `repr` do Python.
//!
//! Tudo aqui é regra pura sobre bytes e `str`, igual ao `dp._dec`, ao `dp._erro_ps` e ao `repr`
//! do Python 3.12.3 (a mensagem de timeout do `subprocess` leva a lista de argumentos escrita com
//! o `repr` dele). As tabelas vêm do próprio Python: [`tabelas`].

mod tabelas;

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

/// Espaço na definição do Python (`str.isspace()`, que é o `\s` do `re`): os espaços do Unicode
/// mais os quatro separadores de informação U+001C a U+001F.
pub fn espaco_python(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}')
}

/// Código cuja normalização NFKC tem `/`, `?`, `#`, `@` ou `:` (o `_checknetloc` do
/// `urllib.parse` recusa o netloc não ASCII que os contenha), em [`tabelas::NFKC_SEPARADOR`].
pub fn separador_nfkc(c: char) -> bool {
    tabelas::NFKC_SEPARADOR.binary_search(&(c as u32)).is_ok()
}

/// `str.strip()` do Python: tira dos dois lados os caracteres que [`espaco_python`] aceita.
pub fn strip_python(s: &str) -> &str {
    s.trim_matches(espaco_python)
}

/// `re.sub(r"\s+", " ", s)`: cada sequência de espaços vira um espaço só.
pub fn normaliza_espacos(s: &str) -> String {
    let mut saida = String::with_capacity(s.len());
    let mut espacos = 0usize;
    for c in s.chars() {
        if espaco_python(c) {
            espacos += 1;
        } else {
            if espacos > 0 {
                saida.push(' ');
                espacos = 0;
            }
            saida.push(c);
        }
    }
    if espacos > 0 {
        saida.push(' ');
    }
    saida
}

/// `html.unescape` do Python 3.12: referências nomeadas do HTML5 (com ou sem `;`) e numéricas.
///
/// Uma diferença declarada: uma referência numérica com mais de 4300 dígitos, que no Python levanta
/// `ValueError` (limite de conversão de `int`), aqui vira U+FFFD como qualquer valor fora da faixa.
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut saida = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '&' {
            saida.push(chars[i]);
            i += 1;
            continue;
        }
        // A regex do Python é &(#[0-9]+;?|#[xX][0-9a-fA-F]+;?|[^\t\n\f <&#;]{1,32};?): tenta as
        // alternativas nesta ordem, a partir do caractere depois do '&' (esse caractere está em i+1).
        match referencia(&chars, i + 1) {
            Some(fim) => {
                // i..fim é o casamento inteiro (com o '&'); o grupo é i+1..fim
                substitui(&chars[i + 1..fim], &mut saida);
                i = fim;
            }
            None => {
                saida.push('&');
                i += 1;
            }
        }
    }
    saida
}

/// Onde termina a referência que começa em `ini` (depois do `&`), ou `None` se nada casa.
fn referencia(chars: &[char], ini: usize) -> Option<usize> {
    if ini >= chars.len() {
        return None;
    }
    if chars[ini] == '#' {
        let mut j = ini + 1;
        if j < chars.len() && (chars[j] == 'x' || chars[j] == 'X') {
            j += 1;
            let inicio_digitos = j;
            while j < chars.len() && chars[j].is_ascii_hexdigit() {
                j += 1;
            }
            if j > inicio_digitos {
                return Some(if j < chars.len() && chars[j] == ';' {
                    j + 1
                } else {
                    j
                });
            }
            return None;
        }
        let inicio_digitos = j;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j > inicio_digitos {
            return Some(if j < chars.len() && chars[j] == ';' {
                j + 1
            } else {
                j
            });
        }
        return None;
    }
    let mut j = ini;
    while j < chars.len() && j - ini < 32 && nome_valido(chars[j]) {
        j += 1;
    }
    if j == ini {
        return None;
    }
    Some(if j < chars.len() && chars[j] == ';' {
        j + 1
    } else {
        j
    })
}

fn nome_valido(c: char) -> bool {
    !matches!(c, '\t' | '\n' | '\u{c}' | ' ' | '<' | '&' | '#' | ';')
}

/// `_replace_charref`: o grupo casado (sem o `&`) vira o texto que entra na saída.
fn substitui(s: &[char], saida: &mut String) {
    if s[0] == '#' {
        let texto: String = s[1..].iter().collect();
        let texto = texto.trim_end_matches(';');
        let (base, digitos) = if texto.starts_with(['x', 'X']) {
            (16u32, &texto[1..])
        } else {
            (10u32, texto)
        };
        let num = u64::from_str_radix(digitos, base).unwrap_or(u64::MAX);
        if num <= u64::from(u32::MAX) {
            let n = num as u32;
            if let Some((_, troca)) = tabelas::CHARREF_INVALIDO
                .binary_search_by(|(k, _)| k.cmp(&n))
                .ok()
                .map(|p| &tabelas::CHARREF_INVALIDO[p])
            {
                saida.push_str(troca);
                return;
            }
            if (0xd800..=0xdfff).contains(&n) || n > 0x10ffff {
                saida.push('\u{fffd}');
                return;
            }
            if tabelas::CODIGO_INVALIDO.binary_search(&n).is_ok() {
                return;
            }
            if let Some(c) = char::from_u32(n) {
                saida.push(c);
            }
            return;
        }
        saida.push('\u{fffd}');
        return;
    }
    let chave: String = s.iter().collect();
    if let Ok(p) = tabelas::HTML5.binary_search_by(|&(k, _)| k.cmp(chave.as_str())) {
        saida.push_str(tabelas::HTML5[p].1);
        return;
    }
    // o maior prefixo (de 2 até o tamanho menos um) que é uma entidade
    for x in (2..s.len()).rev() {
        let prefixo: String = s[..x].iter().collect();
        if let Ok(p) = tabelas::HTML5.binary_search_by(|&(k, _)| k.cmp(prefixo.as_str())) {
            saida.push_str(tabelas::HTML5[p].1);
            for c in &s[x..] {
                saida.push(*c);
            }
            return;
        }
    }
    saida.push('&');
    for c in s {
        saida.push(*c);
    }
}

/// `dp._dec`: saída de programa do Windows. UTF-16 quando a saída tem muitos NULs (sfc e outros
/// utilitários escrevem em UTF-16 quando redirecionados), senão UTF-8, senão a página do console.
/// Nunca falha.
pub fn dec(b: &[u8]) -> String {
    if b.is_empty() {
        return String::new();
    }
    if b.iter().filter(|&&x| x == 0).count() > b.len() / 4 {
        return utf16le_replace(b).replace('\0', "");
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => cp850(b),
    }
}

/// O `dec` do `ot._cmd`: UTF-8 tolerante; se apareceu U+FFFD, a saída era cp850.
pub fn dec_cmd(b: &[u8]) -> String {
    if b.is_empty() {
        return String::new();
    }
    let s = String::from_utf8_lossy(b).into_owned();
    if s.contains('\u{fffd}') {
        cp850(b)
    } else {
        s
    }
}

/// `bytes.decode("cp850", "replace")`. Os 128 bytes altos estão todos definidos na cp850.
pub fn cp850(b: &[u8]) -> String {
    b.iter()
        .map(|&x| {
            if x < 0x80 {
                x as char
            } else {
                tabelas::CP850[usize::from(x - 0x80)]
            }
        })
        .collect()
}

/// `bytes.decode("utf-16-le", "replace")` do CPython: par substituto vira um caractere; sobrando
/// um substituto sozinho vira U+FFFD; byte final solitário vira U+FFFD.
pub fn utf16le_replace(b: &[u8]) -> String {
    let mut saida = String::with_capacity(b.len() / 2);
    let mut i = 0usize;
    while i + 1 < b.len() {
        let u = u16::from_le_bytes([b[i], b[i + 1]]);
        if (0xd800..=0xdbff).contains(&u) {
            if i + 3 < b.len() {
                let v = u16::from_le_bytes([b[i + 2], b[i + 3]]);
                if (0xdc00..=0xdfff).contains(&v) {
                    let cp = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(v) - 0xdc00);
                    saida.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                    i += 4;
                    continue;
                }
                // Um par completo que não é substituto baixo: erro só deste par.
                saida.push('\u{fffd}');
                i += 2;
                continue;
            }
            // Substituto alto sem o par (faltou um dos dois bytes): um U+FFFD, consumindo o resto.
            saida.push('\u{fffd}');
            i = b.len();
            continue;
        } else if (0xdc00..=0xdfff).contains(&u) {
            saida.push('\u{fffd}');
            i += 2;
        } else {
            saida.push(char::from_u32(u32::from(u)).unwrap_or('\u{fffd}'));
            i += 2;
        }
    }
    if i < b.len() {
        saida.push('\u{fffd}');
    }
    saida
}

/// `str.encode("utf-16-le")`.
pub fn utf16le(s: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(s.len() * 2);
    for u in s.encode_utf16() {
        v.extend_from_slice(&u.to_le_bytes());
    }
    v
}

/// `base64.b64encode(...).decode("ascii")`: o alfabeto padrão, com `=` de completar.
pub fn base64(b: &[u8]) -> String {
    const ALFABETO: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for pedaco in b.chunks(3) {
        let n = pedaco.len();
        let a = u32::from(pedaco[0]) << 16
            | if n > 1 { u32::from(pedaco[1]) << 8 } else { 0 }
            | if n > 2 { u32::from(pedaco[2]) } else { 0 };
        s.push(ALFABETO[(a >> 18) as usize & 63] as char);
        s.push(ALFABETO[(a >> 12) as usize & 63] as char);
        s.push(if n > 1 {
            ALFABETO[(a >> 6) as usize & 63] as char
        } else {
            '='
        });
        s.push(if n > 2 {
            ALFABETO[a as usize & 63] as char
        } else {
            '='
        });
    }
    s
}

/// Não imprimível na definição do `repr` do Python: tudo o que `str.isprintable()` recusa (Cc,
/// Cf, Cs, Co, Cn, Zl, Zp e Zs sem o espaço), em [`tabelas::NAO_IMPRIMIVEL`].
fn nao_imprimivel(c: char) -> bool {
    if c.is_ascii() {
        return c < ' ' || c == '\u{7f}';
    }
    let n = c as u32;
    tabelas::NAO_IMPRIMIVEL
        .iter()
        .any(|&(a, b)| a <= n && n <= b)
}

/// A aspa que o `repr` do Python escolhe: `'`, a não ser que o texto tenha `'` e não tenha `"`.
fn aspas_do_repr(tem_apos: bool, tem_aspas: bool) -> char {
    if tem_apos && !tem_aspas {
        '"'
    } else {
        '\''
    }
}

fn hexadecimal(c: char, saida: &mut String) {
    let n = c as u32;
    if c <= '\u{ff}' {
        saida.push_str(&format!("\\x{n:02x}"));
    } else if c <= '\u{ffff}' {
        saida.push_str(&format!("\\u{n:04x}"));
    } else {
        saida.push_str(&format!("\\U{n:08x}"));
    }
}

/// `repr(str)` do Python: aspas simples (ou duplas, se o texto tem `'` e não tem `"`), com `\\`,
/// `\n`, `\r`, `\t` e os não imprimíveis escritos em `\xNN`, `\uNNNN` ou `\UNNNNNNNN`.
pub fn repr_str(s: &str) -> String {
    let aspas = aspas_do_repr(s.contains('\''), s.contains('"'));
    let mut saida = String::with_capacity(s.len() + 2);
    saida.push(aspas);
    for c in s.chars() {
        match c {
            '\\' => saida.push_str("\\\\"),
            '\n' => saida.push_str("\\n"),
            '\r' => saida.push_str("\\r"),
            '\t' => saida.push_str("\\t"),
            c if c == aspas => {
                saida.push('\\');
                saida.push(c);
            }
            c if nao_imprimivel(c) => hexadecimal(c, &mut saida),
            c => saida.push(c),
        }
    }
    saida.push(aspas);
    saida
}

/// `repr(bytes)` do Python: ASCII imprimível vai literal, `\n`, `\r`, `\t` e `\\` escapados, o
/// resto em `\xNN`.
pub fn repr_bytes(b: &[u8]) -> String {
    let tem_apos = b.contains(&b'\'');
    let tem_aspas = b.contains(&b'"');
    let aspas = aspas_do_repr(tem_apos, tem_aspas);
    let mut saida = String::with_capacity(b.len() + 3);
    saida.push('b');
    saida.push(aspas);
    for &x in b {
        match x {
            b'\\' => saida.push_str("\\\\"),
            b'\n' => saida.push_str("\\n"),
            b'\r' => saida.push_str("\\r"),
            b'\t' => saida.push_str("\\t"),
            x if x == aspas as u8 => {
                saida.push('\\');
                saida.push(aspas);
            }
            0x20..=0x7e => saida.push(x as char),
            x => saida.push_str(&format!("\\x{x:02x}")),
        }
    }
    saida.push(aspas);
    saida
}

/// `repr(list)`: `[` + itens com `repr_str`, separados por `, ` + `]`.
pub fn repr_lista(itens: &[&str]) -> String {
    let mut saida = String::from("[");
    for (i, s) in itens.iter().enumerate() {
        if i > 0 {
            saida.push_str(", ");
        }
        saida.push_str(&repr_str(s));
    }
    saida.push(']');
    saida
}

/// Nome de arquivo temporário no formato do `tempfile`: `prefixo` + 8 caracteres de
/// `abcdefghijklmnopqrstuvwxyz0123456789_` + `.tmp`. A aleatoriedade vem do `RandomState` (chaves
/// aleatórias do sistema a cada chamada).
pub fn nome_temporario(prefixo: &str) -> String {
    const LETRAS: &[u8; 37] = b"abcdefghijklmnopqrstuvwxyz0123456789_";
    let mut h = RandomState::new().build_hasher();
    h.write(prefixo.as_bytes());
    let mut v = h.finish();
    let mut saida = String::with_capacity(prefixo.len() + 12);
    saida.push_str(prefixo);
    for _ in 0..8 {
        saida.push(LETRAS[(v % 37) as usize] as char);
        v /= 37;
    }
    saida.push_str(".tmp");
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn espaco_e_strip_como_o_python() {
        // toda a tabela de espaços do Python 3.12.3, código a código
        for c in 0u32..=0x10ffff {
            let Some(c) = char::from_u32(c) else { continue };
            let na_tabela = tabelas::ESPACO_PYTHON
                .iter()
                .any(|&(a, b)| a <= c as u32 && c as u32 <= b);
            assert_eq!(espaco_python(c), na_tabela, "U+{:04X}", c as u32);
        }
        // o BOM não é espaço: o strip não o tira; U+001C é
        assert_eq!(strip_python(" \u{feff}x\u{1c}\n"), "\u{feff}x");
        assert_eq!(strip_python("\t 1\r\n"), "1");
        assert_eq!(strip_python(""), "");
    }

    #[test]
    fn normaliza_espacos_como_o_re() {
        assert_eq!(
            normaliza_espacos("a  b\t\tc\n\r \u{a0}d\u{1c}e"),
            "a b c d e"
        );
        assert_eq!(normaliza_espacos("  "), " ");
        assert_eq!(normaliza_espacos(""), "");
        assert_eq!(normaliza_espacos("x"), "x");
        assert_eq!(normaliza_espacos("\u{feff} a"), "\u{feff} a");
    }

    #[test]
    fn nome_temporario_no_formato_do_tempfile() {
        let n = nome_temporario("arq.json.");
        assert!(n.starts_with("arq.json.") && n.ends_with(".tmp"), "{n}");
        let meio = &n["arq.json.".len()..n.len() - 4];
        assert_eq!(meio.len(), 8);
        assert!(
            meio.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
            "{n}"
        );
        assert_ne!(nome_temporario("x."), nome_temporario("x."));
    }

    #[test]
    fn cp850_e_a_tabela_do_python() {
        let todos: Vec<u8> = (0u8..=255).collect();
        let s = cp850(&todos);
        assert_eq!(s.chars().count(), 256);
        // Bytes 0x80..0xFF, como o Python 3.12.3 os decodifica.
        let altos = "\u{c7}\u{fc}\u{e9}\u{e2}\u{e4}\u{e0}\u{e5}\u{e7}\u{ea}\u{eb}\u{e8}\u{ef}\u{ee}\u{ec}\u{c4}\u{c5}\u{c9}\u{e6}\u{c6}\u{f4}\u{f6}\u{f2}\u{fb}\u{f9}\u{ff}\u{d6}\u{dc}\u{f8}\u{a3}\u{d8}\u{d7}\u{192}\u{e1}\u{ed}\u{f3}\u{fa}\u{f1}\u{d1}\u{aa}\u{ba}\u{bf}\u{ae}\u{ac}\u{bd}\u{bc}\u{a1}\u{ab}\u{bb}\u{2591}\u{2592}\u{2593}\u{2502}\u{2524}\u{c1}\u{c2}\u{c0}\u{a9}\u{2563}\u{2551}\u{2557}\u{255d}\u{a2}\u{a5}\u{2510}\u{2514}\u{2534}\u{252c}\u{251c}\u{2500}\u{253c}\u{e3}\u{c3}\u{255a}\u{2554}\u{2569}\u{2566}\u{2560}\u{2550}\u{256c}\u{a4}\u{f0}\u{d0}\u{ca}\u{cb}\u{c8}\u{131}\u{cd}\u{ce}\u{cf}\u{2518}\u{250c}\u{2588}\u{2584}\u{a6}\u{cc}\u{2580}\u{d3}\u{df}\u{d4}\u{d2}\u{f5}\u{d5}\u{b5}\u{fe}\u{de}\u{da}\u{db}\u{d9}\u{fd}\u{dd}\u{af}\u{b4}\u{ad}\u{b1}\u{2017}\u{be}\u{b6}\u{a7}\u{f7}\u{b8}\u{b0}\u{a8}\u{b7}\u{b9}\u{b3}\u{b2}\u{25a0}\u{a0}";
        assert_eq!(&s[128..], altos);
        // Os 128 primeiros são o próprio byte (ASCII).
        for (i, c) in s.chars().take(128).enumerate() {
            assert_eq!(c as u32, i as u32);
        }
    }

    #[test]
    fn dec_como_o_dp() {
        let casos: &[(&[u8], &str)] = &[
            (b"", ""),
            (b"ol\xc3\xa1", "ol\u{e1}"),
            (b"ol\xa0 \x82", "ol\u{e1} \u{e9}"),
            (b"A\x00B\x00C\x00D", "ABC\u{fffd}"),
            (b"A\x00B\x00C\x00D\x00", "ABCD"),
            (b"==\xd8\x00A", "==\u{cf}\u{0}A"),
            (b"A\x00\x00\x00", "A"),
            (b"A\x00B", "A\u{fffd}"),
            (b"A\x00\x00\xd8\x00B", "A\u{fffd}\u{4200}"),
            (b"\x00\xdcB\x00", "\u{fffd}B"),
            (b"\x00\xd8A\x00", "\u{fffd}A"),
            (b"\xff\xfe\x00", "\u{feff}\u{fffd}"),
            (b"\x00", "\u{fffd}"),
            (b"\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01", "\u{100}"),
            (b"abc\x00", "abc\u{0}"),
            (b"a\x00b\x00c\x00d\x00e\x00", "abcde"),
            (b"\xed\xa0\x80", "\u{dd}\u{e1}\u{c7}"),
            (b"\xc3(", "\u{251c}("),
            (b"x\x81y", "x\u{fc}y"),
            (b"\x80\xff", "\u{c7}\u{a0}"),
            (b"\xd8\x00\xd8\x00A\x00", "\u{d8}\u{d8}A"),
            (b"\x00\xd8", "\u{fffd}"),
            (b"=\xd8=\xd8\x00A", "=\u{cf}=\u{cf}\u{0}A"),
            (b"\x00\xdb\xff\x00\xdc\x00", "\u{fffd}\u{ff}\u{dc}"),
            (b"1\x002\x00\x00\xd8", "12\u{fffd}"),
            (b"\x00\x00", ""),
            (b"\x00\x00\x00", "\u{fffd}"),
            (b"\x00\x00\x00\x00", ""),
            (b"\x00\x00\x00\x00\x00\x00\x00\x00\x00", "\u{fffd}"),
        ];
        for (b, esperado) in casos {
            assert_eq!(&dec(b), esperado, "dec({b:?})");
        }
    }

    #[test]
    fn dec_cmd_como_o_ot() {
        let casos: &[(&[u8], &str)] = &[
            (b"", ""),
            (b"ol\xc3\xa1", "ol\u{e1}"),
            (b"ol\xa0 \x82", "ol\u{e1} \u{e9}"),
            (b"A\x00B\x00C\x00D", "A\u{0}B\u{0}C\u{0}D"),
            (b"A\x00B\x00C\x00D\x00", "A\u{0}B\u{0}C\u{0}D\u{0}"),
            (b"==\xd8\x00A", "==\u{cf}\u{0}A"),
            (b"A\x00\x00\x00", "A\u{0}\u{0}\u{0}"),
            (b"A\x00B", "A\u{0}B"),
            (b"A\x00\x00\xd8\x00B", "A\u{0}\u{0}\u{cf}\u{0}B"),
            (b"\x00\xdcB\x00", "\u{0}\u{2584}B\u{0}"),
            (b"\x00\xd8A\x00", "\u{0}\u{cf}A\u{0}"),
            (b"\xff\xfe\x00", "\u{a0}\u{25a0}\u{0}"),
            (b"\x00", "\u{0}"),
            (
                b"\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01",
                "\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}\u{1}",
            ),
            (b"abc\x00", "abc\u{0}"),
            (
                b"a\x00b\x00c\x00d\x00e\x00",
                "a\u{0}b\u{0}c\u{0}d\u{0}e\u{0}",
            ),
            (b"\xed\xa0\x80", "\u{dd}\u{e1}\u{c7}"),
            (b"\xc3(", "\u{251c}("),
            (b"x\x81y", "x\u{fc}y"),
            (b"\x80\xff", "\u{c7}\u{a0}"),
            (b"\xd8\x00\xd8\x00A\x00", "\u{cf}\u{0}\u{cf}\u{0}A\u{0}"),
            (b"\x00\xd8", "\u{0}\u{cf}"),
            (b"=\xd8=\xd8\x00A", "=\u{cf}=\u{cf}\u{0}A"),
            (
                b"\x00\xdb\xff\x00\xdc\x00",
                "\u{0}\u{2588}\u{a0}\u{0}\u{2584}\u{0}",
            ),
            (b"1\x002\x00\x00\xd8", "1\u{0}2\u{0}\u{0}\u{cf}"),
            (b"\x00\x00", "\u{0}\u{0}"),
            (b"\x00\x00\x00", "\u{0}\u{0}\u{0}"),
            (b"\x00\x00\x00\x00", "\u{0}\u{0}\u{0}\u{0}"),
            (
                b"\x00\x00\x00\x00\x00\x00\x00\x00\x00",
                "\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}",
            ),
        ];
        for (b, esperado) in casos {
            assert_eq!(&dec_cmd(b), esperado, "dec_cmd({b:?})");
        }
    }

    #[test]
    fn repr_como_o_python() {
        let casos: &[(&str, &str)] = &[
            ("", "''"),
            ("abc", "'abc'"),
            ("a'b", "\"a'b\""),
            ("a\"b", "'a\"b'"),
            ("a'b\"c", "'a\\'b\"c'"),
            ("\\\\", "'\\\\\\\\'"),
            ("\u{a}\u{d}\u{9}", "'\\n\\r\\t'"),
            ("\u{0}\u{1f}\u{7f}", "'\\x00\\x1f\\x7f'"),
            ("\u{e9}\u{82b1}", "'\u{e9}\u{82b1}'"),
            ("\u{a0}", "'\\xa0'"),
            ("\u{2028}", "'\\u2028'"),
            ("\u{200b}", "'\\u200b'"),
            ("\u{e0020}x", "'\\U000e0020x'"),
            ("\u{10ffff}", "'\\U0010ffff'"),
            ("it's", "\"it's\""),
            ("say \"hi\"", "'say \"hi\"'"),
            ("'", "\"'\""),
            ("\"", "'\"'"),
            (
                "\u{85}\u{1680}\u{3000}\u{2007}",
                "'\\x85\\u1680\\u3000\\u2007'",
            ),
            ("\u{180e}\u{2065}", "'\\u180e\\u2065'"),
            ("\u{1f}\u{130} \"\\", "'\\x1f\u{130} \"\\\\'"),
            (
                "\u{d}\u{e9}f\"b\u{1680}'\u{a}",
                "'\\r\u{e9}f\"b\\u1680\\'\\n'",
            ),
            (" \\\u{2028}\u{a} \u{130}", "' \\\\\\u2028\\n \u{130}'"),
            ("", "''"),
            (
                "\u{9}\u{2003}\u{2069}\u{2069}f\"\u{2066}f\u{130}",
                "'\\t\\u2003\\u2069\\u2069f\"\\u2066f\u{130}'",
            ),
            ("", "''"),
            ("' \u{0}", "\"' \\x00\""),
            (" \u{1f}l\u{9}", "' \\x1fl\\t'"),
            (
                "\u{200b}  \u{85}\u{d}f\u{2066}\u{2069}\u{a0}",
                "'\\u200b  \\x85\\rf\\u2066\\u2069\\xa0'",
            ),
            ("\u{d} \u{a0}\\\u{2066}", "'\\r \\xa0\\\\\\u2066'"),
            ("", "''"),
            (
                "\u{1680}n l\u{130}\u{e0001}tft",
                "'\\u1680n l\u{130}\\U000e0001tft'",
            ),
            (
                "\u{200b}\u{2028}\u{85}\u{202e}\u{2028}",
                "'\\u200b\\u2028\\x85\\u202e\\u2028'",
            ),
            ("\u{2066}", "'\\u2066'"),
            ("un\u{10fffd} ", "'un\\U0010fffd '"),
            ("\u{ad}f\\\u{9}b \u{7f}", "'\\xadf\\\\\\tb \\x7f'"),
            (
                "\u{10fffd}\u{1f}n '\u{fffb}\\ \u{2066}\u{e0001}\u{10fffd}\u{202e}",
                "\"\\U0010fffd\\x1fn '\\ufffb\\\\ \\u2066\\U000e0001\\U0010fffd\\u202e\"",
            ),
            ("fnft\\", "'fnft\\\\'"),
            ("\u{202f}", "'\\u202f'"),
            (
                "\u{202e}\u{fffb}\\\" \u{202e}\u{200b}",
                "'\\u202e\\ufffb\\\\\" \\u202e\\u200b'",
            ),
            (
                "\u{2066} s\u{ad}\u{a0}\u{82b1}\u{fffb} bt",
                "'\\u2066 s\\xad\\xa0\u{82b1}\\ufffb bt'",
            ),
            ("\u{7f}f\u{9}n\"", "'\\x7ff\\tn\"'"),
            ("\u{ad}\u{0}\u{2028}", "'\\xad\\x00\\u2028'"),
            ("\u{130}n\u{a}\u{7f}s\u{130}", "'\u{130}n\\n\\x7fs\u{130}'"),
            (
                "\u{202f}\u{0}\u{130} \u{202f}\u{a0}  ",
                "'\\u202f\\x00\u{130} \\u202f\\xa0  '",
            ),
            (
                "\u{82b1}\u{2003}\u{1f}\u{a}\u{85}\u{1f}\u{2003}\u{fffb}\u{2003}a",
                "'\u{82b1}\\u2003\\x1f\\n\\x85\\x1f\\u2003\\ufffb\\u2003a'",
            ),
            (
                "f\u{85}\u{2029}\u{ad}a\u{1f} ",
                "'f\\x85\\u2029\\xada\\x1f '",
            ),
            (
                "\u{e9}f\u{2066}\u{e0001}\u{0}\u{202e}bf",
                "'\u{e9}f\\u2066\\U000e0001\\x00\\u202ebf'",
            ),
            (
                " \"t  \u{130}\u{130}\u{130}\u{130}\u{d}",
                "' \"t  \u{130}\u{130}\u{130}\u{130}\\r'",
            ),
            (
                "\u{2069}\u{130}\"\u{a0}\\\u{1680}s",
                "'\\u2069\u{130}\"\\xa0\\\\\\u1680s'",
            ),
            ("\u{9}\u{10fffd}", "'\\t\\U0010fffd'"),
            (
                "\"\u{d}a\u{2066}\u{1f}l\u{d}\u{e9}f",
                "'\"\\ra\\u2066\\x1fl\\r\u{e9}f'",
            ),
            ("", "''"),
            ("\u{1680}", "'\\u1680'"),
            (
                "\u{82b1}\u{1f}\u{2069}\u{2029} f\u{e9}a\u{9}",
                "'\u{82b1}\\x1f\\u2069\\u2029 f\u{e9}a\\t'",
            ),
            ("n", "'n'"),
            (
                "aa\u{200b}\u{a}\u{1f}\u{d}\u{10fffd}",
                "'aa\\u200b\\n\\x1f\\r\\U0010fffd'",
            ),
            (
                "\u{2029}a\u{202e}\u{7f}ub\u{1680}u\u{e9}\u{1f}\u{202e}",
                "'\\u2029a\\u202e\\x7fub\\u1680u\u{e9}\\x1f\\u202e'",
            ),
            (
                "bu\u{200b} \u{a}\u{202e}\u{2029}u",
                "'bu\\u200b \\n\\u202e\\u2029u'",
            ),
            ("\u{7f} \u{2003}ll", "'\\x7f \\u2003ll'"),
            (
                "b\u{10fffd}\u{2069}\u{2003}f\u{a0}\u{2028}\u{130}\u{2003}\u{a0}un",
                "'b\\U0010fffd\\u2069\\u2003f\\xa0\\u2028\u{130}\\u2003\\xa0un'",
            ),
            (" bb\u{202f}a", "' bb\\u202fa'"),
            ("\u{a0}\u{202e}f ", "'\\xa0\\u202ef '"),
            (
                "  \u{e9}\u{a}\u{2003}\u{d}\u{2003}",
                "'  \u{e9}\\n\\u2003\\r\\u2003'",
            ),
            (
                "\u{a0}\u{10fffd}\u{1680}affa",
                "'\\xa0\\U0010fffd\\u1680affa'",
            ),
            (
                "   \u{a}\u{fffb}\u{9}\u{82b1}",
                "'   \\n\\ufffb\\t\u{82b1}'",
            ),
            (
                "\u{a0}\u{a0}a\u{85}\u{130}\u{2069}\u{10fffd}\u{a} \u{130}t\u{130}",
                "'\\xa0\\xa0a\\x85\u{130}\\u2069\\U0010fffd\\n \u{130}t\u{130}'",
            ),
            (
                "\u{a} \u{7f}\u{7f}\u{0}b\u{1f}ft \u{1f}",
                "'\\n \\x7f\\x7f\\x00b\\x1fft \\x1f'",
            ),
            ("fa\u{fffb} \u{1f}  \u{0}b", "'fa\\ufffb \\x1f  \\x00b'"),
            ("", "''"),
            (
                "  \u{d}u\u{0}\u{130}\u{a0}\u{1680}b\u{2029}\u{1680}\u{ad}",
                "'  \\ru\\x00\u{130}\\xa0\\u1680b\\u2029\\u1680\\xad'",
            ),
            (
                "\u{2028}f\u{e0001}\u{2029}l \u{0}\"",
                "'\\u2028f\\U000e0001\\u2029l \\x00\"'",
            ),
            (" t\u{fffb}fu b\u{0}l\u{1f}u", "' t\\ufffbfu b\\x00l\\x1fu'"),
            ("bs\u{85}fa\u{1f}\u{85}\u{1f}", "'bs\\x85fa\\x1f\\x85\\x1f'"),
            ("f \u{9} \"\u{e0001} ", "'f \\t \"\\U000e0001 '"),
            ("u a\u{d} \"\u{2028}\u{a0}", "'u a\\r \"\\u2028\\xa0'"),
            ("'\u{d}bs", "\"'\\rbs\""),
            ("b\\s\u{e0001}fbfb", "'b\\\\s\\U000e0001fbfb'"),
            ("\u{202e}\u{202f}s", "'\\u202e\\u202fs'"),
            (
                "lab\u{2028}\u{202e}u\u{2029} ",
                "'lab\\u2028\\u202eu\\u2029 '",
            ),
        ];
        for (s, esperado) in casos {
            assert_eq!(&repr_str(s), esperado, "repr({s:?})");
        }
        assert_eq!(
            repr_lista(&["C:\\Windows\\x.exe", "a b", "it's"]),
            "['C:\\\\Windows\\\\x.exe', 'a b', \"it's\"]"
        );
        assert_eq!(repr_lista(&[]), "[]");
    }

    #[test]
    fn repr_bytes_como_o_python() {
        let casos: &[(&[u8], &str)] = &[
            (b"", "b''"),
            (b"abc", "b'abc'"),
            (b"a'b", "b\"a'b\""),
            (b"a\"b", "b'a\"b'"),
            (b"a'b\"c", "b'a\\'b\"c'"),
            (b"\\\\", "b'\\\\\\\\'"),
            (b"\x0a\x0d\x09", "b'\\n\\r\\t'"),
            (b"\x00\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e\x1f", "b'\\x00\\x01\\x02\\x03\\x04\\x05\\x06\\x07\\x08\\t\\n\\x0b\\x0c\\r\\x0e\\x0f\\x10\\x11\\x12\\x13\\x14\\x15\\x16\\x17\\x18\\x19\\x1a\\x1b\\x1c\\x1d\\x1e\\x1f'"),
            (b"\x7f\x80\xff caf\xc3\xa9", "b'\\x7f\\x80\\xff caf\\xc3\\xa9'"),
            (b"\x00", "b'\\x00'"),
            (b"a\\b'c\"d", "b'a\\\\b\\'c\"d'"),
        ];
        for (b, esperado) in casos {
            assert_eq!(&repr_bytes(b), esperado, "repr({b:?})");
        }
    }

    #[test]
    fn base64_como_o_python() {
        let casos: &[(&[u8], &str)] = &[
            (b"", ""),
            (b"a", "YQ=="),
            (b"ab", "YWI="),
            (b"abc", "YWJj"),
            (b"abcd", "YWJjZA=="),
            (b"\x00\xff\x10\x01", "AP8QAQ=="),
            (b"ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ", "WlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWg=="),
            (b"o\x00l\x00\xe1\x00", "bwBsAOEA"),
            (b"\x00\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e\x1f !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~\x7f\x80\x81\x82\x83\x84\x85\x86\x87\x88\x89\x8a\x8b\x8c\x8d\x8e\x8f\x90\x91\x92\x93\x94\x95\x96\x97\x98\x99\x9a\x9b\x9c\x9d\x9e\x9f\xa0\xa1\xa2\xa3\xa4\xa5\xa6\xa7\xa8\xa9\xaa\xab\xac\xad\xae\xaf\xb0\xb1\xb2\xb3\xb4\xb5\xb6\xb7\xb8\xb9\xba\xbb\xbc\xbd\xbe\xbf\xc0\xc1\xc2\xc3\xc4\xc5\xc6\xc7\xc8\xc9\xca\xcb\xcc\xcd\xce\xcf\xd0\xd1\xd2\xd3\xd4\xd5\xd6\xd7\xd8\xd9\xda\xdb\xdc\xdd\xde\xdf\xe0\xe1\xe2\xe3\xe4\xe5\xe6\xe7\xe8\xe9\xea\xeb\xec\xed\xee\xef\xf0\xf1\xf2\xf3\xf4\xf5\xf6\xf7\xf8\xf9\xfa\xfb\xfc\xfd\xfe\xff", "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMzQ1Njc4OTo7PD0+P0BBQkNERUZHSElKS0xNTk9QUVJTVFVWV1hZWltcXV5fYGFiY2RlZmdoaWprbG1ub3BxcnN0dXZ3eHl6e3x9fn+AgYKDhIWGh4iJiouMjY6PkJGSk5SVlpeYmZqbnJ2en6ChoqOkpaanqKmqq6ytrq+wsbKztLW2t7i5uru8vb6/wMHCw8TFxsfIycrLzM3Oz9DR0tPU1dbX2Nna29zd3t/g4eLj5OXm5+jp6uvs7e7v8PHy8/T19vf4+fr7/P3+/w=="),
        ];
        for (b, esperado) in casos {
            assert_eq!(&base64(b), esperado);
        }
    }

    #[test]
    fn utf16le_replace_como_o_python() {
        let casos: &[(&[u8], &str)] = &[
            (b"", ""),
            (b"A\x00", "A"),
            (b"\x00", "\u{fffd}"),
            (b"\x00\xd8", "\u{fffd}"),
            (b"\x00\xd8\x00", "\u{fffd}"),
            (b"\x00\xd8A\x00", "\u{fffd}A"),
            (b"\x00\xd8\x00\xdc", "\u{10000}"),
            (b"\x00\xdc", "\u{fffd}"),
            (b"\x00\xd8\x00\xd8A\x00", "\u{fffd}\u{fffd}A"),
            (b"\xff\xdb\x00\xdc", "\u{10fc00}"),
            (b"\xff\xdb\x00", "\u{fffd}"),
            (b"\x00\x00", "\u{0}"),
            (b"?\xff\x00", "\u{ff3f}\u{fffd}"),
            (b"\x00\xd8A", "\u{fffd}"),
            (b"\x00\xd8\x00\xd8", "\u{fffd}\u{fffd}"),
        ];
        for (b, esperado) in casos {
            assert_eq!(&utf16le_replace(b), esperado, "utf16({b:?})");
        }
    }

    #[test]
    fn unescape_como_o_html_do_python() {
        let casos: &[(&str, &str)] = &[
            ("&", "&"),
            ("amp", "amp"),
            ("amp;", "amp;"),
            ("lt;", "lt;"),
            ("gt;", "gt;"),
            ("quot;", "quot;"),
            ("apos", "apos"),
            ("#", "#"),
            ("x", "x"),
            ("X", "X"),
            ("0", "0"),
            ("1f", "1f"),
            ("65", "65"),
            (";", ";"),
            (" ", " "),
            ("<", "<"),
            (">", ">"),
            ("\u{9}", "\u{9}"),
            ("\u{a}", "\u{a}"),
            ("\u{c}", "\u{c}"),
            ("a", "a"),
            ("b", "b"),
            ("&#x", "&#x"),
            ("&#X", "&#X"),
            ("&#1", ""),
            ("&#xD;", "\u{d}"),
            ("not", "not"),
            ("not;", "not;"),
            ("copy", "copy"),
            ("\u{82b1}", "\u{82b1}"),
            ("&#999999999999999999999;", "\u{fffd}"),
            ("&#4294967295;", "\u{fffd}"),
            ("&#xD7FF;", "\u{d7ff}"),
            ("&#xE000;", "\u{e000}"),
            ("&#10FFFF;", "\u{a}FFFF;"),
            ("&#110000;", "\u{1adb0}"),
            ("&amp", "&"),
            ("&ampx", "&x"),
            ("&;", "&;"),
            ("&&", "&&"),
            ("&#", "&#"),
            ("&#;", "&#;"),
            ("&#x;", "&#x;"),
            ("&#xa;", "\u{a}"),
            ("&gama;", "&gama;"),
            ("&gamma", "&gamma"),
            ("&Gamma;", "\u{393}"),
            ("&there4;", "\u{2234}"),
            ("&there", "&there"),
            ("&#X1F;", ""),
            ("&#xD800;", "\u{fffd}"),
            ("&#xFFFE;", ""),
            ("&#xFFFD;", "\u{fffd}"),
            ("&#xFF;", "\u{ff}"),
            ("&#xB;", ""),
            ("&#128;", "\u{20ac}"),
            ("&#x80;", "\u{20ac}"),
            ("&_x000D_", "&_x000D_"),
            ("&apos", "&apos"),
            ("&QUOT", "\""),
            ("&nbsp", "\u{a0}"),
            ("&nbsp;", "\u{a0}"),
            ("&#0;", "\u{fffd}"),
            ("&#xg;", "&#xg;"),
            ("abababababababababababababababababababab", "abababababababababababababababababababab"),
            ("&ccccccccccccccccccccccccccccccccc;", "&ccccccccccccccccccccccccccccccccc;"),
            ("&cccccccccccccccccccccccccccccccc;", "&cccccccccccccccccccccccccccccccc;"),
            ("&ccccccccccccccccccccccccccccccc;&amp;", "&ccccccccccccccccccccccccccccccc;&"),
            ("&QUOT&_x000D_&ccccccccccccccccccccccccccccccccc;&#1&#X&ccccccccccccccccccccccccccccccccc;&nbsp", "\"&_x000D_&ccccccccccccccccccccccccccccccccc;&#X&ccccccccccccccccccccccccccccccccc;\u{a0}"),
            ("&#X65&_x000D_&;\u{a}1fquot;&#xD800;&_x000D_", "e&_x000D_&;\u{a}1fquot;\u{fffd}&_x000D_"),
            ("aampx#gt;&#1&#999999999999999999999;lt;&QUOT", "aampx#gt;\u{fffd}lt;\""),
            ("&#x80;&#xD;\u{82b1}&ampx&#xg;", "\u{20ac}\u{d}\u{82b1}&x&#xg;"),
            ("", ""),
            ("&apos", "&apos"),
            ("&#xFFFD;0&#xD7FF;&#", "\u{fffd}0\u{d7ff}&#"),
            ("&ccccccccccccccccccccccccccccccccc;&amplt;", "&ccccccccccccccccccccccccccccccccc;&lt;"),
            (";", ";"),
            (";&ampx&#X1F;xamp;&", ";&xxamp;&"),
            ("notapos&nbsp", "notapos\u{a0}"),
            ("&#xD800;&#xFF;X&#xD;&#10FFFF;&#xa;", "\u{fffd}\u{ff}X\u{d}\u{a}FFFF;\u{a}"),
            ("&&", "&&"),
            ("amp&#xFFFD;<\u{9}&#4294967295;", "amp\u{fffd}<\u{9}\u{fffd}"),
            ("amp", "amp"),
            ("", ""),
            ("&#0;&#x&#1&_x000D_&ccccccccccccccccccccccccccccccccc;&#1>", "\u{fffd}&#x&_x000D_&ccccccccccccccccccccccccccccccccc;>"),
            ("&#X1F; &#xD800;&#xFF;not;&", " \u{fffd}\u{ff}not;&"),
            ("&;amp;not&#X", "&;amp;not&#X"),
            ("65quot;\u{a}not;&#x80;&#xE000;", "65quot;\u{a}not;\u{20ac}\u{e000}"),
            ("", ""),
            ("&#x;&ampx&#X1F;XX1fnot&#4294967295;amp", "&#x;&xXX1fnot\u{fffd}amp"),
            ("&there4;&there4;&apos>&nbsp;\u{9}&#X1F;&#X\u{c}", "\u{2234}\u{2234}&apos>\u{a0}\u{9}&#X\u{c}"),
            ("\u{82b1}&#4294967295;&#1a", "\u{82b1}\u{fffd}a"),
            ("&#xD;&#X1F;&nbsp;0&#xFF;apos;;", "\u{d}\u{a0}0\u{ff}apos;;"),
            ("", ""),
            ("&#xD7FF;&#999999999999999999999;&#xD800;&#xD7FF;&#xFF;&#0;&ampx&#x", "\u{d7ff}\u{fffd}\u{fffd}\u{d7ff}\u{ff}\u{fffd}&x&#x"),
            (">", ">"),
            ("&nbsp;X&#110000;", "\u{a0}X\u{1adb0}"),
            ("notamp;x", "notamp;x"),
            ("&#xFFFD;&_x000D_&#4294967295;#", "\u{fffd}&_x000D_\u{fffd}#"),
            ("", ""),
            ("&amp&there4;", "&\u{2234}"),
            (">1f&Gamma;\u{9}&_x000D_&#x;\u{9}gt;", ">1f\u{393}\u{9}&_x000D_&#x;\u{9}gt;"),
            ("", ""),
            ("&gamma&&gt;amp;X&nbsp;x", "&gamma&>amp;X\u{a0}x"),
            ("&#\u{9}XX", "&#\u{9}XX"),
            ("&there4;quot;>&#xa;&gamma0&nbsp", "\u{2234}quot;>\u{a}&gamma0\u{a0}"),
            ("&#xFF;", "\u{ff}"),
            ("", ""),
            ("amp&there&thereampX01f", "amp&there&thereampX01f"),
            ("&#xD7FF;", "\u{d7ff}"),
            ("&#x;&#X1F;&apos&#x80;&QUOT0", "&#x;&apos\u{20ac}\"0"),
            ("&ccccccccccccccccccccccccccccccccc;lt;&&1f&nbsp;amp;\u{82b1} ", "&ccccccccccccccccccccccccccccccccc;lt;&&1f\u{a0}amp;\u{82b1} "),
            ("&#0;&#xD7FF;amp&there4;&;\u{a}&#xD;", "\u{fffd}\u{d7ff}amp\u{2234}&;\u{a}\u{d}"),
            ("b&#xa;&#x80;&#xg;&#999999999999999999999;&#;&#xFFFE;&#xD7FF;", "b\u{a}\u{20ac}&#xg;\u{fffd}&#;\u{d7ff}"),
            ("&#128;&#xD;not;", "\u{20ac}\u{d}not;"),
            ("copy&#not\u{9}\u{9}&#xg;", "copy&#not\u{9}\u{9}&#xg;"),
            ("quot;x&#110000;b ", "quot;x\u{1adb0}b "),
            ("&nbsp&#110000;not;&#xFFFD;&there&#xg;&#", "\u{a0}\u{1adb0}not;\u{fffd}&there&#xg;&#"),
            ("&_x000D_&#;Xgt;&#110000;quot;&#110000;&gamma&&", "&_x000D_&#;Xgt;\u{1adb0}quot;\u{1adb0}&gamma&&"),
            ("amp;\u{9}&#xFFFE;&apos&#1lt;&#10FFFF;&#999999999999999999999;\u{a}", "amp;\u{9}&aposlt;\u{a}FFFF;\u{fffd}\u{a}"),
            ("", ""),
            ("&_x000D_", "&_x000D_"),
            ("&there4;", "\u{2234}"),
            ("&#xD;", "\u{d}"),
            ("&nbsp&#xD7FF;&#x", "\u{a0}\u{d7ff}&#x"),
            ("", ""),
            ("gt;&#xcopy&#10FFFF;&gama;ababababababababababababababababababababa", "gt;\u{c}opy\u{a}FFFF;&gama;ababababababababababababababababababababa"),
            ("copy1f&#xFFFD;&#X1F;>&_x000D_", "copy1f\u{fffd}>&_x000D_"),
            ("&#xD;&&thereabababababababababababababababababababab&#xa;&QUOT&#;", "\u{d}&&thereabababababababababababababababababababab\u{a}\"&#;"),
            ("65<not;", "65<not;"),
            ("&#X1F;1f&&", "1f&&"),
            ("&#;&#xE000;amp;&gama;abababababababababababababababababababab0gt;&#x80;", "&#;\u{e000}amp;&gama;abababababababababababababababababababab0gt;\u{20ac}"),
            ("&#xFF;&#110000;&#0;lt;not;", "\u{ff}\u{1adb0}\u{fffd}lt;not;"),
            ("&#xB;", ""),
            ("", ""),
            ("&#x;\u{9}", "&#x;\u{9}"),
            ("\u{c}&#x80;&#xg;1fcopy&#x80;&ampx", "\u{c}\u{20ac}&#xg;1fcopy\u{20ac}&x"),
            ("b&ccccccccccccccccccccccccccccccccc;&#xD7FF;&&&therenot&;\u{a}", "b&ccccccccccccccccccccccccccccccccc;\u{d7ff}&&&therenot&;\u{a}"),
            ("&#10FFFF;&#xg;&#xD;&#xFFFD; abababababababababababababababababababab&&there", "\u{a}FFFF;&#xg;\u{d}\u{fffd} abababababababababababababababababababab&&there"),
            ("", ""),
            ("quot;&#xFFFE;<&#0;1fbx&apos", "quot;<\u{fffd}1fbx&apos"),
            ("&#xFFFE;&#10FFFF;&#4294967295;&nbsp&#xg;>", "\u{a}FFFF;\u{fffd}\u{a0}&#xg;>"),
            ("&#128;&nbsp&#;&#1", "\u{20ac}\u{a0}&#;"),
            ("lt;&#xE000;>amp;gt;&#1", "lt;\u{e000}>amp;gt;"),
            ("\u{82b1}amp", "\u{82b1}amp"),
            ("&#;&gamma&#4294967295;&#xg;", "&#;&gamma\u{fffd}&#xg;"),
            ("&#xg;", "&#xg;"),
            ("<&ccccccccccccccccccccccccccccccccc;&#xD7FF;&#xD;&#128;amp;&there&#xFFFD;a", "<&ccccccccccccccccccccccccccccccccc;\u{d7ff}\u{d}\u{20ac}amp;&there\u{fffd}a"),
            ("notnot;not;\u{9}\u{82b1}&gama;&#X&#", "notnot;not;\u{9}\u{82b1}&gama;&#X&#"),
            ("&#&#1not;&#165\u{9}&#999999999999999999999;>1f", "&#not;\u{a5}\u{9}\u{fffd}>1f"),
            ("&#X1F;65&#128;&#xFF;", "65\u{20ac}\u{ff}"),
            (">&#xD;&#xFFFE;amp;65&#xD;&gamma&Gamma;", ">\u{d}amp;65\u{d}&gamma\u{393}"),
            ("abababababababababababababababababababab", "abababababababababababababababababababab"),
            ("abababababababababababababababababababab&#1X&nbsp;;", "ababababababababababababababababababababX\u{a0};"),
            ("", ""),
            ("", ""),
            ("&ccccccccccccccccccccccccccccccccc;&nbsp;\u{a}&#1&#X not&#x", "&ccccccccccccccccccccccccccccccccc;\u{a0}\u{a}&#X not&#x"),
            ("&amp65", "&65"),
            ("#\u{9}&QUOTX65&#;&#xD800;&QUOT&#xB;", "#\u{9}\"X65&#;\u{fffd}\""),
            ("&gamma&#128;not&there4;ampquot;&#xD;&#X", "&gamma\u{20ac}not\u{2234}ampquot;\u{d}&#X"),
            ("&apos&Gamma;&there4;&#xFFFE;&#1b", "&apos\u{393}\u{2234}b"),
            ("&ccccccccccccccccccccccccccccccccc;", "&ccccccccccccccccccccccccccccccccc;"),
            ("", ""),
            ("0&#xFFFE;&#1abababababababababababababababababababab&#xa;", "0abababababababababababababababababababab\u{a}"),
            ("&#110000; a&#xFFFE;", "\u{1adb0} a"),
            ("&#x;&there4;", "&#x;\u{2234}"),
            ("&#X&#xFFFE;not&#XX&#xa;", "&#Xnot&#XX\u{a}"),
            ("&nbsp65amp&gamma", "\u{a0}65amp&gamma"),
            ("apos\u{82b1}&#10FFFF;&;&#xa;not;&#xFFFE;&#XX", "apos\u{82b1}\u{a}FFFF;&;\u{a}not;&#XX"),
            ("&ccccccccccccccccccccccccccccccccc;&#xg;not;<&#xD800;amp;", "&ccccccccccccccccccccccccccccccccc;&#xg;not;<\u{fffd}amp;"),
            (";", ";"),
            ("&#xD7FF;&#x80;&#xFFFE;", "\u{d7ff}\u{20ac}"),
            ("apos&#xD;&thereamp65&#xE000;&#xD7FF;&#110000;", "apos\u{d}&thereamp65\u{e000}\u{d7ff}\u{1adb0}"),
            ("&ccccccccccccccccccccccccccccccccc;&#xFF;65&#x80;X", "&ccccccccccccccccccccccccccccccccc;\u{ff}65\u{20ac}X"),
            ("quot;&#X1F;a&#X1F;&nbspb&#xg;#", "quot;a\u{a0}b&#xg;#"),
            ("&#xg;&#xFF;&amp&#xFFFE;&&&Gamma;", "&#xg;\u{ff}&&&\u{393}"),
            ("&amp&nbsp;&#10FFFF;&amp&ampxlt;amp&#4294967295;", "&\u{a0}\u{a}FFFF;&&xlt;amp\u{fffd}"),
            ("quot;a&#xFFFD;&#X1F;apos&#&#xD800;apos&#", "quot;a\u{fffd}apos&#\u{fffd}apos&#"),
            ("copy", "copy"),
            ("&nbsp;&#xD7FF;&#4294967295;quot;65&QUOT", "\u{a0}\u{d7ff}\u{fffd}quot;65\""),
            ("&#4294967295; ", "\u{fffd} "),
            ("", ""),
            ("&#xFF;&apos<notapos&gamma\u{c}<&Gamma;", "\u{ff}&apos<notapos&gamma\u{c}<\u{393}"),
            ("\u{9}&#xFF;&apos&#xE000;&#xFF;&Gamma;\u{9}", "\u{9}\u{ff}&apos\u{e000}\u{ff}\u{393}\u{9}"),
            (">&#999999999999999999999;&nbsp; ", ">\u{fffd}\u{a0} "),
            ("&&abababababababababababababababababababab&gamma&#110000;&#10FFFF;&#1&#110000;&#999999999999999999999;", "&&abababababababababababababababababababab&gamma\u{1adb0}\u{a}FFFF;\u{1adb0}\u{fffd}"),
            ("&#4294967295;abababababababababababababababababababab&#xD;", "\u{fffd}abababababababababababababababababababab\u{d}"),
            ("", ""),
            ("", ""),
            ("", ""),
            ("&#xE000;&#xB;lt;gt;", "\u{e000}lt;gt;"),
            ("copy", "copy"),
            ("&#110000;X1fa&#999999999999999999999;&there4;&nbsp;&nbsp;", "\u{1adb0}X1fa\u{fffd}\u{2234}\u{a0}\u{a0}"),
            ("not&#xa;&#xa;&#xg;\u{9}", "not\u{a}\u{a}&#xg;\u{9}"),
            ("<", "<"),
            ("not;&#x80;&#xB;&#xE000;&#X1F;\u{c}&there4;", "not;\u{20ac}\u{e000}\u{c}\u{2234}"),
            ("&#;&ampx", "&#;&x"),
            ("&#X&#xB;&there4;65&QUOT&#;00", "&#X\u{2234}65\"&#;00"),
            ("&#0;&QUOT&;ampX&&", "\u{fffd}\"&;ampX&&"),
            ("0&;&#xg;", "0&;&#xg;"),
            ("&amp\u{a}copy&gamma&#;", "&\u{a}copy&gamma&#;"),
            ("<&#;&#x80;&#110000;&#x80;", "<&#;\u{20ac}\u{1adb0}\u{20ac}"),
            ("&&&apos&#copy&#xFFFE;&#4294967295;0&Gamma;", "&&&apos&#copy\u{fffd}0\u{393}"),
            ("lt;&Gamma;&#xD800;&#X1F;&#1", "lt;\u{393}\u{fffd}"),
            ("&there4;&#X1F;\u{c}&#x&#x1f&apos&ampamp;", "\u{2234}\u{c}&#x&apos&amp;"),
            ("#a&ampx", "#a&x"),
            ("", ""),
            ("x&&0&#x;0&#110000;", "x&&0&#x;0\u{1adb0}"),
            ("&#", "&#"),
            ("lt;", "lt;"),
            ("65&#xB;", "65"),
            ("copy&#0;&#xa;", "copy\u{fffd}\u{a}"),
            ("&#xD800;&gama;&#xa;&#x;\u{9}&#xg;&#0;", "\u{fffd}&gama;\u{a}&#x;\u{9}&#xg;\u{fffd}"),
            ("Xquot;&#xFFFD;&gama;&&there1f&QUOT", "Xquot;\u{fffd}&gama;&&there1f\""),
            ("lt;&Gamma;amp &#xFF;&#xFF;\u{a}&#4294967295;", "lt;\u{393}amp \u{ff}\u{ff}\u{a}\u{fffd}"),
            ("&thereb", "&thereb"),
            ("not&#X1F;&#xB;&ampx&#110000;", "not&x\u{1adb0}"),
            ("", ""),
            ("&& &;\u{c}&#x#&apos", "&& &;\u{c}&#x#&apos"),
            ("", ""),
            ("&nbsp;gt;&#;&#xD;&#X&gammanot;&#999999999999999999999;", "\u{a0}gt;&#;\u{d}&#X&gammanot;\u{fffd}"),
            ("&nbsp&ccccccccccccccccccccccccccccccccc;copy&#x80;&#X&#110000;&#xFFFE;&#x&&", "\u{a0}&ccccccccccccccccccccccccccccccccc;copy\u{20ac}&#X\u{1adb0}&#x&&"),
            ("&nbsp;&#xE000;&#0;&#xFFFE;&#xa;1f&nbsp;copy", "\u{a0}\u{e000}\u{fffd}\u{a}1f\u{a0}copy"),
            ("aposnot;\u{9}&#X1F;&#110000;#", "aposnot;\u{9}\u{1adb0}#"),
            ("amp&nbsp&there4;", "amp\u{a0}\u{2234}"),
            ("&#4294967295;&#xFF;a&#xFF;a&#;\u{a}", "\u{fffd}\u{ff}a\u{ff}a&#;\u{a}"),
            (">&#10FFFF;apos\u{c}", ">\u{a}FFFF;apos\u{c}"),
            ("&#x&not\u{c}>0&gamma&#10FFFF;65", "&#x\u{ac}\u{c}>0&gamma\u{a}FFFF;65"),
            ("&QUOT0abababababababababababababababababababab&;amp;&#1&#xFF;", "\"0abababababababababababababababababababab&;amp;\u{ff}"),
            ("1f&#x80;not", "1f\u{20ac}not"),
            ("", ""),
            ("&#xFFFD;&#xg;a&&&#&&&#xFFFE;X", "\u{fffd}&#xg;a&&&#&&X"),
            ("&&&QUOTx&Gamma;X\u{9};&#xD800;", "&&\"x\u{393}X\u{9};\u{fffd}"),
            ("<&#x80;amp&there&nbsp&#999999999999999999999;&ampx", "<\u{20ac}amp&there\u{a0}\u{fffd}&x"),
            (" &aposampnot\u{c}&ampx&there&;&#xa;", " &aposampnot\u{c}&x&there&;\u{a}"),
            ("1f&#xD7FF;&#1&#xD;&there ", "1f\u{d7ff}\u{d}&there "),
            ("&&&#110000;&nbsp&#x;&_x000D_", "&&\u{1adb0}\u{a0}&#x;&_x000D_"),
            ("1f;\u{a}65>&#x", "1f;\u{a}65>&#x"),
            ("&#1&#xFFFE;", ""),
            ("", ""),
            ("1f65\u{82b1}gt;a<&#128;", "1f65\u{82b1}gt;a<\u{20ac}"),
            ("X&#xa;&#xB;&ccccccccccccccccccccccccccccccccc;\u{9}not", "X\u{a}&ccccccccccccccccccccccccccccccccc;\u{9}not"),
            ("&#X1F;&nbsp;", "\u{a0}"),
            ("&#xFFFD;amp&#xFFFE;&#&#4294967295;", "\u{fffd}amp&#\u{fffd}"),
            ("amp;&#xE000;&#x;&#1&#xa;&&&#x80;;&there", "amp;\u{e000}&#x;\u{a}&&\u{20ac};&there"),
            ("&ccccccccccccccccccccccccccccccccc;&#x;&ampx", "&ccccccccccccccccccccccccccccccccc;&#x;&x"),
            ("a", "a"),
            ("&;\u{82b1}&gammaabababababababababababababababababababab", "&;\u{82b1}&gammaabababababababababababababababababababab"),
            ("\u{a}&#xD;&#xD;lt;&#xD;0\u{9}&#4294967295;", "\u{a}\u{d}\u{d}lt;\u{d}0\u{9}\u{fffd}"),
            ("&#xFF;&#x;&#x;1f&Gamma;&#10FFFF;&QUOT", "\u{ff}&#x;&#x;1f\u{393}\u{a}FFFF;\""),
            ("&_x000D_", "&_x000D_"),
            ("&#999999999999999999999;x", "\u{fffd}x"),
            ("&#xE000;b&#x;\u{a}<&&amp&Gamma;", "\u{e000}b&#x;\u{a}<&&\u{393}"),
            ("&Gamma;b&#X", "\u{393}b&#X"),
            ("X&aposgt;&#xFFFE;&#X\u{9}&&&thereamp;", "X&aposgt;&#X\u{9}&&&thereamp;"),
            ("&#xD;&#xFFFD;", "\u{d}\u{fffd}"),
            ("gt;\u{a}&#X1F;<&#xFFFE;&#x&#xa;", "gt;\u{a}<&#x\u{a}"),
            (">&#xE000;&#4294967295;&#x;aposgt;\u{a}&#xFFFE;", ">\u{e000}\u{fffd}&#x;aposgt;\u{a}"),
            (";&nbsp&gama;&#xFFFD;&#xFFFD;&amp&#0;", ";\u{a0}&gama;\u{fffd}\u{fffd}&\u{fffd}"),
            ("&#xFFFD;&#128;< &#x;&#128;&#xFF;", "\u{fffd}\u{20ac}< &#x;\u{20ac}\u{ff}"),
            ("", ""),
            ("apos&ampx&#128;&there&#;", "apos&x\u{20ac}&there&#;"),
            ("x&#4294967295;<&_x000D_", "x\u{fffd}<&_x000D_"),
            ("abababababababababababababababababababab&#xD800;apos", "abababababababababababababababababababab\u{fffd}apos"),
            (";&#999999999999999999999;&&&#xD800;&#999999999999999999999;x&there4;", ";\u{fffd}&&\u{fffd}\u{fffd}x\u{2234}"),
            ("&#xFF;bcopy&#xFF;<X65>", "\u{ff}bcopy\u{ff}<X65>"),
            ("&apos", "&apos"),
            ("", ""),
        ];
        for (s, esperado) in casos {
            assert_eq!(&unescape(s), esperado, "unescape({s:?})");
        }
    }
}
