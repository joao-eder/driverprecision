//! `urllib.parse` do Python 3.12.3, na parte que o app usa.
//!
//! É o porto das funções do `urllib.parse` que o DriverPrecision chama (ou que o caminho do
//! redirecionamento / da URL passam): `urlsplit`, `urlparse`, `urlunsplit`, `urlunparse`,
//! `urljoin`, `unwrap`, os `_split*`, `quote`/`quote_from_bytes`, `unquote` e os acessos de
//! `hostname`/`port`/credenciais. Os detalhes estranhos são os do Python, não os do RFC: eles
//! estão comentados onde aparecem.

use dp_core::Erro;

use crate::windows::texto;

/// O resultado do `urlsplit`: esquema, netloc, caminho, consulta e fragmento.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Partes {
    pub esquema: String,
    pub netloc: String,
    pub caminho: String,
    pub consulta: String,
    pub fragmento: String,
}

/// O resultado do `urlparse`: o do `urlsplit` mais os parâmetros do caminho.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parse {
    pub esquema: String,
    pub netloc: String,
    pub caminho: String,
    pub parametros: String,
    pub consulta: String,
    pub fragmento: String,
}

const USES_RELATIVE: &[&str] = &[
    "", "ftp", "http", "gopher", "nntp", "imap", "wais", "file", "https", "shttp", "mms",
    "prospero", "rtsp", "rtsps", "rtspu", "sftp", "svn", "svn+ssh", "ws", "wss",
];

const USES_NETLOC: &[&str] = &[
    "",
    "ftp",
    "http",
    "gopher",
    "nntp",
    "telnet",
    "imap",
    "wais",
    "file",
    "mms",
    "https",
    "shttp",
    "snews",
    "prospero",
    "rtsp",
    "rtsps",
    "rtspu",
    "rsync",
    "svn",
    "svn+ssh",
    "sftp",
    "nfs",
    "git",
    "git+ssh",
    "ws",
    "wss",
    "itms-services",
];

const USES_PARAMS: &[&str] = &[
    "", "ftp", "hdl", "prospero", "http", "imap", "https", "shttp", "rtsp", "rtsps", "rtspu",
    "sip", "sips", "mms", "sftp", "tel",
];

fn usa(relacao: &[&str], esquema: &str) -> bool {
    relacao.contains(&esquema)
}

/// O que o `urlsplit` tira das pontas de uma URL: C0 + espaço (no começo) e `\t\r\n` (em toda a
/// URL), como o padrão do WHATWG que o Python 3.12 segue.
fn limpa(url: &str) -> String {
    let sem_pontas = url.trim_start_matches(|c: char| c <= ' ');
    sem_pontas
        .chars()
        .filter(|&c| !matches!(c, '\t' | '\r' | '\n'))
        .collect()
}

fn limpa_esquema(esquema: &str) -> String {
    esquema
        .trim_matches(|c: char| c <= ' ')
        .chars()
        .filter(|&c| !matches!(c, '\t' | '\r' | '\n'))
        .collect()
}

fn char_do_esquema(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')
}

/// `_splitnetloc(url, start)`: o netloc e o resto, cortando no primeiro `/`, `?` ou `#`.
fn splitnetloc(url: &str, inicio: usize) -> (&str, &str) {
    let mut fim = url.len();
    for delimitador in ['/', '?', '#'] {
        if let Some(posicao) = url[inicio..].find(delimitador) {
            fim = fim.min(inicio + posicao);
        }
    }
    (&url[inicio..fim], &url[fim..])
}

/// `_checknetloc`: netloc não ASCII que a normalização NFKC transforma em algo com `/?#@:`
/// (IDNA faria a mesma troca) é recusado.
fn check_netloc(netloc: &str) -> Result<(), Erro> {
    if netloc.is_empty() || netloc.is_ascii() {
        return Ok(());
    }
    let limpo: String = netloc
        .chars()
        .filter(|c| !matches!(c, '@' | ':' | '#' | '?'))
        .collect();
    if limpo.chars().any(texto::separador_nfkc) {
        return Err(Erro::novo(format!(
            "ValueError: netloc '{netloc}' contains invalid characters under NFKC normalization"
        )));
    }
    Ok(())
}

/// `_check_bracketed_netloc`: valida o que está entre colchetes (IPv6 ou IPvFuture).
fn check_bracketed_netloc(netloc: &str) -> Result<(), Erro> {
    let hostname_e_porta = netloc.rsplit_once('@').map(|(_, h)| h).unwrap_or(netloc);
    let (antes, abriu, entre) = particiona(hostname_e_porta, '[');
    let hostname = if abriu {
        if !antes.is_empty() {
            return Err(Erro::novo("ValueError: Invalid IPv6 URL"));
        }
        let (host, _, depois) = particiona(entre, ']');
        if !depois.is_empty() && !depois.starts_with(':') {
            return Err(Erro::novo("ValueError: Invalid IPv6 URL"));
        }
        host
    } else {
        particiona(hostname_e_porta, ':').0
    };
    check_bracketed_host(hostname)
}

/// `_check_bracketed_host`: IPvFuture (`v` + hex + `.` + algo) ou IPv6; IPv4 entre colchetes é
/// recusado.
fn check_bracketed_host(hostname: &str) -> Result<(), Erro> {
    if let Some(resto) = hostname.strip_prefix('v') {
        let valido = match resto.split_once('.') {
            Some((hex, depois)) => {
                !hex.is_empty()
                    && hex.chars().all(|c| c.is_ascii_hexdigit())
                    && !depois.is_empty()
                    && !depois.contains('\n')
            }
            None => false,
        };
        return if valido {
            Ok(())
        } else {
            Err(Erro::novo("ValueError: IPvFuture address is invalid"))
        };
    }
    match tipo_de_ip(hostname) {
        TipoDeIp::V4 => Err(Erro::novo(
            "ValueError: An IPv4 address cannot be in brackets",
        )),
        TipoDeIp::V6 => Ok(()),
        TipoDeIp::Invalido => Err(Erro::novo(format!(
            "ValueError: {} does not appear to be an IPv4 or IPv6 address",
            texto::repr_str(hostname)
        ))),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TipoDeIp {
    V4,
    V6,
    Invalido,
}

/// `ipaddress.ip_address`: IPv4 estrito primeiro, depois IPv6 (com `%zona`).
fn tipo_de_ip(endereco: &str) -> TipoDeIp {
    if ipv4_valido(endereco) {
        return TipoDeIp::V4;
    }
    if ipv6_valido(endereco) {
        return TipoDeIp::V6;
    }
    TipoDeIp::Invalido
}

/// `IPv4Address`: exatamente 4 octetos decimais, sem zero à esquerda e até 255.
fn ipv4_valido(endereco: &str) -> bool {
    let partes: Vec<&str> = endereco.split('.').collect();
    if partes.len() != 4 {
        return false;
    }
    partes.iter().all(|octeto| {
        !octeto.is_empty()
            && octeto.chars().all(|c| c.is_ascii_digit())
            && octeto.len() <= 3
            && (*octeto == "0" || !octeto.starts_with('0'))
            && octeto.parse::<u16>().map(|n| n <= 255).unwrap_or(false)
    })
}

/// `IPv6Address._ip_int_from_string`: os mesmos casos aceitos e recusados do Python
/// (`::`, um único `::`, sufixo IPv4, 8 hextetos sem `::`, `%zona`).
fn ipv6_valido(endereco: &str) -> bool {
    let (sem_zona, zona) = match endereco.split_once('%') {
        Some((a, z)) => {
            if z.is_empty() || z.contains('%') {
                return false;
            }
            (a, Some(z))
        }
        None => (endereco, None),
    };
    let _ = zona;
    if sem_zona.is_empty() {
        return false;
    }
    let mut partes: Vec<String> = sem_zona.split(':').map(String::from).collect();
    if partes.len() < 3 {
        return false;
    }
    if partes.last().map(|p| p.contains('.')).unwrap_or(false) {
        let ultima = partes.pop().unwrap();
        if !ipv4_valido(&ultima) {
            return false;
        }
        let n: u32 = ultima
            .split('.')
            .fold(0u32, |acc, o| (acc << 8) | o.parse::<u32>().unwrap());
        partes.push(format!("{:x}", (n >> 16) & 0xFFFF));
        partes.push(format!("{:x}", n & 0xFFFF));
    }
    if partes.len() > 9 {
        return false;
    }
    let mut pulo: Option<usize> = None;
    for (i, parte) in partes.iter().enumerate() {
        if i == 0 || i + 1 >= partes.len() {
            continue;
        }
        if parte.is_empty() {
            if pulo.is_some() {
                return false;
            }
            pulo = Some(i);
        }
    }
    let (hi, lo) = if let Some(pulo) = pulo {
        let mut hi = pulo;
        let mut lo = partes.len() - pulo - 1;
        if partes[0].is_empty() {
            hi -= 1;
            if hi != 0 {
                return false;
            }
        }
        if partes.last().map(|p| p.is_empty()).unwrap_or(false) {
            lo -= 1;
            if lo != 0 {
                return false;
            }
        }
        if 8 < hi + lo {
            return false;
        }
        (hi, lo)
    } else {
        if partes.len() != 8
            || partes[0].is_empty()
            || partes.last().map(|p| p.is_empty()).unwrap_or(true)
        {
            return false;
        }
        (partes.len(), 0)
    };
    let hexteto =
        |s: &str| !s.is_empty() && s.len() <= 4 && s.chars().all(|c| c.is_ascii_hexdigit());
    partes[..hi].iter().all(|p| hexteto(p))
        && partes[partes.len() - lo..].iter().all(|p| hexteto(p))
}

/// `urlsplit` (sem o esquema padrão).
pub fn urlsplit(url: &str) -> Result<Partes, Erro> {
    urlsplit_com(url, "")
}

/// `urlsplit(url, scheme)`: o esquema passado é o padrão quando a URL não tem um.
pub fn urlsplit_com(url: &str, esquema_padrao: &str) -> Result<Partes, Erro> {
    let mut resto = limpa(url);
    let mut esquema = limpa_esquema(esquema_padrao);
    let mut netloc = String::new();
    let mut consulta = String::new();
    let mut fragmento = String::new();

    if let Some(i) = resto.find(':') {
        let primeiro = resto.chars().next();
        if i > 0 && primeiro.map(|c| c.is_ascii_alphabetic()).unwrap_or(false) {
            let prefixo = &resto[..i];
            if prefixo.chars().all(char_do_esquema) {
                esquema = prefixo.to_ascii_lowercase();
                resto = resto[i + 1..].to_string();
            }
        }
    }
    if resto.starts_with("//") {
        let (nl, r) = splitnetloc(&resto, 2);
        let (nl, r) = (nl.to_string(), r.to_string());
        let abre = nl.contains('[');
        let fecha = nl.contains(']');
        if abre != fecha {
            return Err(Erro::novo("ValueError: Invalid IPv6 URL"));
        }
        if abre {
            check_bracketed_netloc(&nl)?;
        }
        netloc = nl;
        resto = r;
    }
    if let Some(p) = resto.find('#') {
        fragmento = resto[p + 1..].to_string();
        resto.truncate(p);
    }
    if let Some(p) = resto.find('?') {
        consulta = resto[p + 1..].to_string();
        resto.truncate(p);
    }
    check_netloc(&netloc)?;
    Ok(Partes {
        esquema,
        netloc,
        caminho: resto,
        consulta,
        fragmento,
    })
}

/// `urlparse` (sem o esquema padrão).
pub fn urlparse(url: &str) -> Result<Parse, Erro> {
    urlparse_com(url, "")
}

/// `urlparse(url, scheme)`: separa também os parâmetros do caminho (`;` depois da última `/`),
/// só nos esquemas que os usam.
pub fn urlparse_com(url: &str, esquema_padrao: &str) -> Result<Parse, Erro> {
    let p = urlsplit_com(url, esquema_padrao)?;
    let (caminho, parametros) = if usa(USES_PARAMS, &p.esquema) && p.caminho.contains(';') {
        let (a, b) = splitparams(&p.caminho);
        (a.to_string(), b.to_string())
    } else {
        (p.caminho.clone(), String::new())
    };
    Ok(Parse {
        esquema: p.esquema,
        netloc: p.netloc,
        caminho,
        parametros,
        consulta: p.consulta,
        fragmento: p.fragmento,
    })
}

/// `_splitparams`.
fn splitparams(url: &str) -> (&str, &str) {
    let encontrado = if let Some(barra) = url.rfind('/') {
        url[barra..].find(';').map(|p| barra + p)
    } else {
        url.find(';')
    };
    match encontrado {
        Some(i) => (&url[..i], &url[i + 1..]),
        None => (url, ""),
    }
}

/// `urlunsplit`.
pub fn urlunsplit(p: &Partes) -> String {
    let mut url = p.caminho.clone();
    if !p.netloc.is_empty()
        || (!p.esquema.is_empty() && usa(USES_NETLOC, &p.esquema) && !url.starts_with("//"))
    {
        if !url.is_empty() && !url.starts_with('/') {
            url = format!("/{url}");
        }
        url = format!("//{}{}", p.netloc, url);
    }
    if !p.esquema.is_empty() {
        url = format!("{}:{url}", p.esquema);
    }
    if !p.consulta.is_empty() {
        url.push('?');
        url.push_str(&p.consulta);
    }
    if !p.fragmento.is_empty() {
        url.push('#');
        url.push_str(&p.fragmento);
    }
    url
}

/// `urlunparse`: junta os parâmetros ao caminho antes de [`urlunsplit`].
pub fn urlunparse(p: &Parse) -> String {
    let caminho = if p.parametros.is_empty() {
        p.caminho.clone()
    } else {
        format!("{};{}", p.caminho, p.parametros)
    };
    urlunsplit(&Partes {
        esquema: p.esquema.clone(),
        netloc: p.netloc.clone(),
        caminho,
        consulta: p.consulta.clone(),
        fragmento: p.fragmento.clone(),
    })
}

/// `urljoin(base, url)`: o algoritmo completo do `urllib.parse`, com `..`, `.` e caminho absoluto.
pub fn urljoin(base: &str, url: &str) -> Result<String, Erro> {
    if base.is_empty() {
        return Ok(url.to_string());
    }
    if url.is_empty() {
        return Ok(base.to_string());
    }
    let b = urlparse(base)?;
    let u = urlparse_com(url, &b.esquema)?;
    if u.esquema != b.esquema || !usa(USES_RELATIVE, &u.esquema) {
        return Ok(url.to_string());
    }
    let mut netloc = u.netloc.clone();
    if usa(USES_NETLOC, &u.esquema) {
        if !netloc.is_empty() {
            return Ok(urlunparse(&u));
        }
        netloc = b.netloc.clone();
    }
    let mut caminho = u.caminho.clone();
    let mut parametros = u.parametros.clone();
    let mut consulta = u.consulta.clone();
    if caminho.is_empty() && parametros.is_empty() {
        caminho = b.caminho.clone();
        parametros = b.parametros.clone();
        if consulta.is_empty() {
            consulta = b.consulta.clone();
        }
        return Ok(urlunparse(&Parse {
            esquema: u.esquema,
            netloc,
            caminho,
            parametros,
            consulta,
            fragmento: u.fragmento,
        }));
    }
    let mut base_partes: Vec<String> = b.caminho.split('/').map(String::from).collect();
    if base_partes.last().map(|s| !s.is_empty()).unwrap_or(false) {
        base_partes.pop();
    }
    let mut segmentos: Vec<String> = if caminho.starts_with('/') {
        caminho.split('/').map(String::from).collect()
    } else {
        let mut s = base_partes;
        s.extend(caminho.split('/').map(String::from));
        if s.len() >= 2 {
            let meio: Vec<String> = s[1..s.len() - 1]
                .iter()
                .filter(|x| !x.is_empty())
                .cloned()
                .collect();
            s.splice(1..s.len() - 1, meio);
        }
        s
    };
    let mut resolvido: Vec<String> = Vec::new();
    for segmento in &segmentos {
        if segmento == ".." {
            resolvido.pop();
        } else if segmento == "." {
            continue;
        } else {
            resolvido.push(segmento.clone());
        }
    }
    if matches!(segmentos.last().map(String::as_str), Some(".") | Some("..")) {
        resolvido.push(String::new());
    }
    let junto = resolvido.join("/");
    let caminho_final = if junto.is_empty() {
        "/".to_string()
    } else {
        junto
    };
    segmentos.clear();
    Ok(urlunparse(&Parse {
        esquema: u.esquema,
        netloc,
        caminho: caminho_final,
        parametros,
        consulta,
        fragmento: u.fragmento,
    }))
}

/// `unwrap`: tira `<...>` e o prefixo `URL:` de um `Location` "embrulhado".
pub fn unwrap(url: &str) -> String {
    let mut u = texto::strip_python(url).to_string();
    if u.starts_with('<') && u.ends_with('>') && u.len() >= 2 {
        u = texto::strip_python(&u[1..u.len() - 1]).to_string();
    }
    if u.starts_with("URL:") {
        u = texto::strip_python(&u[4..]).to_string();
    }
    u
}

/// `partition`: o antes, se achou, e o depois.
fn particiona(s: &str, separador: char) -> (&str, bool, &str) {
    match s.split_once(separador) {
        Some((a, b)) => (a, true, b),
        None => (s, false, ""),
    }
}

/// `_splittype`: `('esquema', resto)`; o esquema em minúsculas. O esquema precisa de pelo menos
/// um caractere e não pode ter `/` (o `([^/:]+):` do Python).
pub fn splittype(url: &str) -> (Option<String>, &str) {
    for (i, c) in url.char_indices() {
        if c == ':' && i > 0 {
            return (Some(url[..i].to_lowercase()), &url[i + 1..]);
        }
        if c == '/' || c == ':' {
            break;
        }
    }
    (None, url)
}

/// `_splithost`: `('host[:porta]', caminho)` de uma URL `//...`. Quando o resto não começa com
/// `/` (é consulta ou fragmento), o Python põe uma barra na frente.
pub fn splithost(url: &str) -> (Option<&str>, String) {
    let Some(resto) = url.strip_prefix("//") else {
        return (None, url.to_string());
    };
    let fim = resto.find(['/', '#', '?']).unwrap_or(resto.len());
    let host = &resto[..fim];
    let caminho = &resto[fim..];
    if !caminho.is_empty() && !caminho.starts_with('/') {
        (Some(host), format!("/{caminho}"))
    } else {
        (Some(host), caminho.to_string())
    }
}

/// `_splituser`: `('usuário', host)`; `None` quando não há `@`.
pub fn splituser(host: &str) -> (Option<&str>, &str) {
    match host.rsplit_once('@') {
        Some((usuario, resto)) => (Some(usuario), resto),
        None => (None, host),
    }
}

/// `_splitpasswd`: `('usuário', senha)`; `None` quando não há `:`.
pub fn splitpasswd(usuario: &str) -> (&str, Option<&str>) {
    match usuario.split_once(':') {
        Some((a, b)) => (a, Some(b)),
        None => (usuario, None),
    }
}

/// `_splitport`: `('host', porta)`; porta vazia vira `None`.
pub fn splitport(host: &str) -> (&str, Option<&str>) {
    if let Some(i) = host.rfind(':') {
        let (antes, depois) = (&host[..i], &host[i + 1..]);
        if depois.chars().all(|c| c.is_ascii_digit()) {
            return if depois.is_empty() {
                (antes, None)
            } else {
                (antes, Some(depois))
            };
        }
    }
    (host, None)
}

/// `_splittag`: `('/caminho', 'tag')`; `None` quando não há `#`.
pub fn splittag(url: &str) -> (&str, Option<&str>) {
    match url.rsplit_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (url, None),
    }
}

/// `_hostinfo`: o host (sem a porta, sem credenciais) e a porta como texto.
pub fn hostinfo(netloc: &str) -> (&str, Option<&str>) {
    let hostinfo = netloc.rsplit_once('@').map(|(_, h)| h).unwrap_or(netloc);
    let (hostname, porta) = match hostinfo.split_once('[') {
        Some((antes, bracketed)) => {
            let _ = antes;
            let (host, depois) = match bracketed.split_once(']') {
                Some((h, d)) => (h, d),
                None => (bracketed, ""),
            };
            let porta = depois.split_once(':').map(|(_, p)| p).unwrap_or("");
            (host, porta)
        }
        None => match hostinfo.split_once(':') {
            Some((h, p)) => (h, p),
            None => (hostinfo, ""),
        },
    };
    (hostname, if porta.is_empty() { None } else { Some(porta) })
}

/// `_userinfo`: `(usuário, senha)` do netloc.
pub fn userinfo(netloc: &str) -> (Option<&str>, Option<&str>) {
    match netloc.rsplit_once('@') {
        Some((info, _)) => {
            let (usuario, senha) = match info.split_once(':') {
                Some((a, b)) => (a, Some(b)),
                None => (info, None),
            };
            (Some(usuario), senha)
        }
        None => (None, None),
    }
}

/// `hostname`: o host sem porta, minúsculo (a zona do IPv6 mantém a caixa).
pub fn hostname(netloc: &str) -> Option<String> {
    let (host, _) = hostinfo(netloc);
    if host.is_empty() {
        return None;
    }
    match host.split_once('%') {
        Some((antes, zona)) => Some(format!("{}%{zona}", antes.to_lowercase())),
        None => Some(host.to_lowercase()),
    }
}

/// `port`: a porta como número, com as mesmas mensagens de erro do Python.
pub fn port(netloc: &str) -> Result<Option<u16>, Erro> {
    let (_, porta) = hostinfo(netloc);
    let Some(porta) = porta else {
        return Ok(None);
    };
    if !porta.chars().all(|c| c.is_ascii_digit()) {
        return Err(Erro::novo(format!(
            "ValueError: Port could not be cast to integer value as {}",
            texto::repr_str(porta)
        )));
    }
    let numero: u32 = porta
        .parse()
        .map_err(|_| Erro::novo("ValueError: Port out of range 0-65535"))?;
    if numero > 65535 {
        return Err(Erro::novo("ValueError: Port out of range 0-65535"));
    }
    Ok(Some(numero as u16))
}

/// `_url_valida` do app: só HTTPS, com host, sem credenciais e sem caracteres de controle.
pub fn url_valida(url: &str) -> Result<String, Erro> {
    let partes = urlsplit(url).map_err(|_| Erro::novo("ValueError: URL inválida"))?;
    port(&partes.netloc).map_err(|_| Erro::novo("ValueError: URL inválida"))?;
    let (usuario, senha) = userinfo(&partes.netloc);
    if partes.esquema.to_lowercase() != "https"
        || hostname(&partes.netloc).is_none()
        || usuario.is_some()
        || senha.is_some()
    {
        return Err(Erro::novo(
            "ValueError: são permitidas somente URLs HTTPS sem credenciais",
        ));
    }
    if url.chars().any(|c| (c as u32) < 32) {
        return Err(Erro::novo("ValueError: URL contém caracteres de controle"));
    }
    Ok(url.to_string())
}

// --------------------------------------------------------------------------- quote / unquote

/// O conjunto sempre seguro do `urllib` (`_ALWAYS_SAFE`).
fn sempre_seguro(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'~')
}

/// `string.punctuation` (o `safe` do redirecionamento).
pub const PONTUACAO: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";

/// `quote(s, safe, encoding="utf-8")`.
pub fn quote(s: &str) -> String {
    quote_bytes(s.as_bytes(), "/")
}

/// `quote(s, safe, encoding="iso-8859-1")` (o caso do `http_error_302`). Um caractere fora do
/// latin-1 dá o `UnicodeEncodeError` do Python, com a posição.
pub fn quote_latin1(s: &str, safe: &str) -> Result<String, Erro> {
    let bytes = latin1(s)?;
    Ok(quote_bytes(&bytes, safe))
}

fn latin1(s: &str) -> Result<Vec<u8>, Erro> {
    let chars: Vec<char> = s.chars().collect();
    if let Some(inicio) = chars.iter().position(|&c| u32::from(c) > 0xFF) {
        let mut fim = inicio;
        while fim + 1 < chars.len() && u32::from(chars[fim + 1]) > 0xFF {
            fim += 1;
        }
        let mensagem = if fim == inicio {
            format!(
                "'latin-1' codec can't encode character {} in position {inicio}: ordinal not in range(256)",
                escape_do_codec(chars[inicio])
            )
        } else {
            format!(
                "'latin-1' codec can't encode characters in position {inicio}-{fim}: ordinal not in range(256)"
            )
        };
        return Err(Erro::novo(format!("UnicodeEncodeError: {mensagem}")));
    }
    Ok(chars.into_iter().map(|c| c as u8).collect())
}

/// Como o codec do Python mostra o caractere que não coube: sempre `\uXXXX` ou `\UXXXXXXXX`
/// (o `repr` do Python 3 imprimiria o caractere, mas o erro do codec escapa).
fn escape_do_codec(c: char) -> String {
    let n = c as u32;
    if n <= 0xFFFF {
        format!("'\\u{n:04x}'")
    } else {
        format!("'\\U{n:08x}'")
    }
}

/// `quote_from_bytes`: `%XX` maiúsculo para o que não é sempre seguro nem `safe`.
pub fn quote_bytes(bytes: &[u8], safe: &str) -> String {
    let seguros: Vec<u8> = safe.bytes().filter(|&b| b < 128).collect();
    if bytes
        .iter()
        .all(|&b| sempre_seguro(b) || seguros.contains(&b))
    {
        return bytes.iter().map(|&b| b as char).collect();
    }
    let mut saida = String::new();
    for &b in bytes {
        if sempre_seguro(b) || seguros.contains(&b) {
            saida.push(b as char);
        } else {
            saida.push_str(&format!("%{b:02X}"));
        }
    }
    saida
}

/// `unquote`: `%XX` vira byte só nos trechos ASCII; o resultado é decodificado como UTF-8 com
/// `replace`, e os caracteres não ASCII da URL ficam como estão.
pub fn unquote(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let mut saida = String::new();
    let mut ascii: Vec<u8> = Vec::new();
    for c in s.chars() {
        if c.is_ascii() {
            ascii.push(c as u8);
        } else {
            if !ascii.is_empty() {
                saida.push_str(&String::from_utf8_lossy(&unquote_bytes(&ascii)));
                ascii.clear();
            }
            saida.push(c);
        }
    }
    if !ascii.is_empty() {
        saida.push_str(&String::from_utf8_lossy(&unquote_bytes(&ascii)));
    }
    saida
}

/// `_unquote_impl` sobre bytes.
fn unquote_bytes(bytes: &[u8]) -> Vec<u8> {
    let partes: Vec<&[u8]> = bytes.split(|&b| b == b'%').collect();
    if partes.len() == 1 {
        return bytes.to_vec();
    }
    let mut saida = partes[0].to_vec();
    for item in &partes[1..] {
        let hex = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        };
        if let (Some(a), Some(b)) = (
            item.first().and_then(|&x| hex(x)),
            item.get(1).and_then(|&x| hex(x)),
        ) {
            saida.push(a * 16 + b);
            saida.extend_from_slice(&item[2..]);
        } else {
            saida.push(b'%');
            saida.extend_from_slice(item);
        }
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    fn partes(
        esquema: &str,
        netloc: &str,
        caminho: &str,
        consulta: &str,
        fragmento: &str,
    ) -> Partes {
        Partes {
            esquema: esquema.to_string(),
            netloc: netloc.to_string(),
            caminho: caminho.to_string(),
            consulta: consulta.to_string(),
            fragmento: fragmento.to_string(),
        }
    }

    #[test]
    fn urlsplit_como_o_python() {
        // vetores conferidos com o Python 3.12.3 (urllib.parse.urlsplit)
        assert_eq!(
            urlsplit("http://u:p@host:80/a;b?q#f").unwrap(),
            partes("http", "u:p@host:80", "/a;b", "q", "f")
        );
        assert_eq!(
            urlsplit("//host/path").unwrap(),
            partes("", "host", "/path", "", "")
        );
        assert_eq!(
            urlsplit("https://[::1]:8443/x").unwrap(),
            partes("https", "[::1]:8443", "/x", "", "")
        );
        assert_eq!(
            urlsplit("mailto:a@b").unwrap(),
            partes("mailto", "", "a@b", "", "")
        );
        // só há esquema antes do primeiro `/`
        assert_eq!(urlsplit("a/b:c").unwrap(), partes("", "", "a/b:c", "", ""));
        // C0/espaço só na frente; \t\r\n saem de qualquer posição
        assert_eq!(
            urlsplit("\u{1f} http://x\t/y\r\n").unwrap(),
            partes("http", "x", "/y", "", "")
        );
        // o fragmento é tudo depois do primeiro `#`; a consulta, do primeiro `?`
        assert_eq!(
            urlsplit("http://x/a#b#c").unwrap(),
            partes("http", "x", "/a", "", "b#c")
        );
        assert_eq!(
            urlsplit("http://x/a?b?c").unwrap(),
            partes("http", "x", "/a", "b?c", "")
        );
        assert_eq!(
            urlsplit("http://x?q").unwrap(),
            partes("http", "x", "", "q", "")
        );
        assert_eq!(
            urlsplit("http://x/%zz").unwrap(),
            partes("http", "x", "/%zz", "", "")
        );
        assert_eq!(
            urlsplit("http://ho st/").unwrap(),
            partes("http", "ho st", "/", "", "")
        );
        assert_eq!(urlsplit_com("//host/p", "HTTPS").unwrap().esquema, "HTTPS");
    }

    #[test]
    fn urlsplit_recusa_com_as_mensagens_do_python() {
        let erro = |u: &str| urlsplit(u).unwrap_err().mensagem().to_string();
        assert_eq!(
            erro("http://\u{2100}.com/"),
            "ValueError: netloc '\u{2100}.com' contains invalid characters under NFKC normalization"
        );
        assert_eq!(
            erro("http://[1.2.3.4]/"),
            "ValueError: An IPv4 address cannot be in brackets"
        );
        assert_eq!(erro("http://[::1"), "ValueError: Invalid IPv6 URL");
        assert_eq!(erro("http://[::1]x/"), "ValueError: Invalid IPv6 URL");
        assert_eq!(erro("http://a[b]c/"), "ValueError: Invalid IPv6 URL");
        assert_eq!(
            erro("http://[zz]/"),
            "ValueError: 'zz' does not appear to be an IPv4 or IPv6 address"
        );
        assert_eq!(
            erro("http://[v1]/"),
            "ValueError: IPvFuture address is invalid"
        );
    }

    #[test]
    fn urlparse_separa_parametros_so_nos_esquemas_que_usam() {
        let p = urlparse("http://x/path;param?q#f").unwrap();
        assert_eq!(
            (p.caminho.as_str(), p.parametros.as_str()),
            ("/path", "param")
        );
        let p = urlparse("mailto:a;b").unwrap();
        assert_eq!((p.caminho.as_str(), p.parametros.as_str()), ("a;b", ""));
        let p = urlparse("ftp://h/a;b;c").unwrap();
        assert_eq!((p.caminho.as_str(), p.parametros.as_str()), ("/a", "b;c"));
    }

    #[test]
    fn urljoin_como_o_python() {
        let base = "http://a/b/c/d;p?q";
        let casos = [
            ("../g", "http://a/b/g"),
            ("//g", "http://g"),
            ("?y", "http://a/b/c/d;p?y"),
            ("./", "http://a/b/c/"),
            ("g;x?y#s", "http://a/b/c/g;x?y#s"),
            ("../../../../g", "http://a/g"),
            ("./../g", "http://a/b/g"),
            ("../../../g", "http://a/g"),
        ];
        for (rel, esperado) in casos {
            assert_eq!(
                urljoin(base, rel).unwrap(),
                esperado,
                "urljoin({base:?}, {rel:?})"
            );
        }
        assert_eq!(urljoin("", "x").unwrap(), "x");
        assert_eq!(urljoin("x", "").unwrap(), "x");
    }

    #[test]
    fn splits_internos_como_o_python() {
        assert_eq!(splittype("a:b:c"), (Some("a".to_string()), "b:c"));
        assert_eq!(splittype("A:B"), (Some("a".to_string()), "B"));
        assert_eq!(splittype(":a"), (None, ":a"));
        assert_eq!(splittype("a/b:c"), (None, "a/b:c"));

        assert_eq!(splithost("//h:1/p?q"), (Some("h:1"), "/p?q".to_string()));
        assert_eq!(splithost("//h?x"), (Some("h"), "/?x".to_string()));
        assert_eq!(splithost("//h#f"), (Some("h"), "/#f".to_string()));
        assert_eq!(splithost("x"), (None, "x".to_string()));

        assert_eq!(splitport("h:80"), ("h", Some("80")));
        assert_eq!(splitport("h:"), ("h", None));
        assert_eq!(splitport("h:abc"), ("h:abc", None));
        assert_eq!(splitport("h:8_0"), ("h:8_0", None));
        assert_eq!(splitport("h:1:2"), ("h:1", Some("2")));
    }

    #[test]
    fn hostname_porta_e_credenciais_como_o_python() {
        assert_eq!(hostinfo("u:p@[::1]:8"), ("::1", Some("8")));
        assert_eq!(hostinfo("@h"), ("h", None));
        assert_eq!(hostinfo("h:"), ("h", None));
        assert_eq!(
            hostname("User@EXAMPLE.COM:8").as_deref(),
            Some("example.com")
        );
        // a zona do IPv6 não é baixada
        assert_eq!(
            hostname("[fe80::1%tESt]:1").as_deref(),
            Some("fe80::1%tESt")
        );
        assert_eq!(port("h:80").unwrap(), Some(80));
        assert_eq!(port("h:").unwrap(), None);
        assert_eq!(
            port("h:abc").unwrap_err().mensagem(),
            "ValueError: Port could not be cast to integer value as 'abc'"
        );
        assert_eq!(
            port("h:99999").unwrap_err().mensagem(),
            "ValueError: Port out of range 0-65535"
        );
        assert_eq!(userinfo("u:p@h"), (Some("u"), Some("p")));
        assert_eq!(userinfo("@h"), (Some(""), None));
    }

    #[test]
    fn unwrap_quote_e_unquote_como_o_python() {
        assert_eq!(unwrap("<x>"), "x");
        assert_eq!(unwrap("<URL:x>"), "x");
        assert_eq!(unwrap(" URL: x "), "x");
        assert_eq!(unwrap("<>"), "");
        assert_eq!(unwrap("<"), "<");

        assert_eq!(quote("a b/c?d"), "a%20b/c%3Fd");
        assert_eq!(quote("\u{20ac}"), "%E2%82%AC");
        assert_eq!(quote("a/b"), "a/b");

        assert_eq!(unquote("%C3%A9"), "\u{e9}");
        assert_eq!(unquote("%E2%82%AC"), "\u{20ac}");
        assert_eq!(unquote("%zz"), "%zz");
        assert_eq!(unquote("a%20b%"), "a b%");
        assert_eq!(unquote("\u{e9}%41"), "\u{e9}A");
        assert_eq!(unquote("%80\u{e9}"), "\u{fffd}\u{e9}");
    }

    #[test]
    fn quote_latin1_recusa_fora_do_latin1_com_a_mensagem_do_codec() {
        assert_eq!(quote_latin1("a b", PONTUACAO).unwrap(), "a%20b");
        let erro = quote_latin1("\u{20ac}", PONTUACAO).unwrap_err();
        assert_eq!(
            erro.mensagem(),
            "UnicodeEncodeError: 'latin-1' codec can't encode character '\\u20ac' in position 0: ordinal not in range(256)"
        );
        let erro = quote_latin1("a\u{100}\u{101}", "/").unwrap_err();
        assert_eq!(
            erro.mensagem(),
            "UnicodeEncodeError: 'latin-1' codec can't encode characters in position 1-2: ordinal not in range(256)"
        );
    }

    #[test]
    fn url_valida_como_o_app() {
        assert_eq!(url_valida("https://a/x").unwrap(), "https://a/x");
        assert_eq!(url_valida("HTTPS://a/x").unwrap(), "HTTPS://a/x");
        assert_eq!(
            url_valida("http://a").unwrap_err().mensagem(),
            "ValueError: são permitidas somente URLs HTTPS sem credenciais"
        );
        assert_eq!(
            url_valida("https://u:p@a/x").unwrap_err().mensagem(),
            "ValueError: são permitidas somente URLs HTTPS sem credenciais"
        );
        assert_eq!(
            url_valida("https://a:bad/").unwrap_err().mensagem(),
            "ValueError: URL inválida"
        );
        assert_eq!(
            url_valida("https://a/\u{1}").unwrap_err().mensagem(),
            "ValueError: URL contém caracteres de controle"
        );
    }
}
