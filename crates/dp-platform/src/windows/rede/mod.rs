//! A rede do Windows: proxy do sistema, pedido HTTP e redirecionamento seguros.
//!
//! É o porto do caminho que o app usa para baixar catálogos e páginas: `_url_valida`,
//! `urlopen_seguro` (com o `_RedirecionamentoSeguro`), `http_get` (3 tentativas, 404 sem nova
//! tentativa) e as funções de proxy do `urllib.request` (`getproxies_environment`,
//! `getproxies_registry`, `proxy_bypass_environment`, `proxy_bypass_registry`, `_parse_proxy`).
//! O `urllib` fala HTTP/1.1 com `Connection: close`, `Accept-Encoding: identity` e sem seguir
//! redirecionamento sozinho; aqui o transporte é uma trait, e a implementação de verdade fica
//! atrás de `#[cfg(windows)]` (usa o `ureq`).

pub mod glob;
pub mod url;

use std::collections::HashMap;
use std::time::Duration;

use dp_core::Erro;

use super::registro::{Raiz, Registro, Valor};
use super::texto;

/// A chave do registro onde o Windows guarda o proxy e a lista de exceções.
pub const INTERNET_SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

/// O `User-agent` padrão do `urllib` (`OpenerDirector.addheaders`). O app sempre manda o dele;
/// este só entra num pedido montado sem `User-Agent`.
const AGENTE_PADRAO: &str = "Python-urllib/3.12.3";

/// Um proxy já resolvido: sempre um túnel `CONNECT` por HTTP em texto puro, que é o que o
/// `urllib` faz para `https` (mesmo quando o proxy vem de uma chave `socks` do registro).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proxy {
    pub host: String,
    pub porta: u16,
    pub usuario: Option<String>,
    pub senha: Option<String>,
}

/// O resultado do `_parse_proxy`: o esquema (quando a URL tem um), as credenciais e o host:porta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyAnalisado {
    pub tipo: Option<String>,
    pub usuario: Option<String>,
    pub senha: Option<String>,
    pub hostporta: String,
}

/// Um pedido pronto para o transporte: já com os cabeçalhos que o `urllib` manda e o proxy
/// escolhido para este salto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pedido {
    pub metodo: String,
    /// A URL sem o fragmento (o que vai na conexão).
    pub url: String,
    /// O caminho do pedido (`/`, `/?q=...`).
    pub caminho: String,
    /// O host do cabeçalho `Host` (com a porta, se a URL tiver).
    pub host: String,
    pub cabecalhos: Vec<(String, String)>,
    pub corpo: Option<Vec<u8>>,
    pub proxy: Option<Proxy>,
    pub timeout: Duration,
}

/// A resposta do transporte, já com o corpo lido inteiro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resposta {
    pub estado: u16,
    pub motivo: String,
    pub cabecalhos: Vec<(String, String)>,
    pub corpo: Vec<u8>,
}

impl Resposta {
    pub fn nova(
        estado: u16,
        motivo: impl Into<String>,
        cabecalhos: Vec<(String, String)>,
        corpo: Vec<u8>,
    ) -> Self {
        Resposta {
            estado,
            motivo: motivo.into(),
            cabecalhos,
            corpo,
        }
    }

    /// O primeiro valor do cabeçalho (nomes sem diferença de caixa), como o
    /// `headers["location"]` do `email.message`.
    pub fn cabecalho(&self, nome: &str) -> Option<&str> {
        self.cabecalhos
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(nome))
            .map(|(_, v)| v.as_str())
    }
}

/// Quem faz o pedido de verdade (ou o falso dos testes).
pub trait Transporte {
    fn pedir(&self, pedido: &Pedido) -> Result<Resposta, Erro>;

    /// O mesmo pedido, mas gravando o corpo direto no arquivo (sem passar pela memória).
    /// O padrão lê para a memória; o transporte real sobrescreve com o fluxo do `ureq`.
    fn pedir_para(&self, pedido: &Pedido, destino: &std::path::Path) -> Result<Resposta, Erro> {
        let resposta = self.pedir(pedido)?;
        std::fs::write(destino, &resposta.corpo).map_err(Erro::from)?;
        Ok(Resposta {
            corpo: Vec::new(),
            ..resposta
        })
    }
}

// ------------------------------------------------------------------------------------ globais

/// `getproxies_environment`: as variáveis `<esquema>_proxy`, em duas passadas para a minúscula
/// ganhar, e o `REQUEST_METHOD` que descarta o `HTTP_PROXY` de um script CGI.
///
/// No Windows o `os.environ` entrega todas as chaves em MAIÚSCULA (o `_createenviron` do `os.py`
/// aplica `upper`); quem monta o mapa a partir do `std::env::vars` precisa fazer o mesmo, senão
/// a segunda passada (que procura `_proxy` exato) passa a valer onde o Python não a aplica.
pub fn proxies_do_ambiente(ambiente: &HashMap<String, String>) -> HashMap<String, String> {
    let mut proxies: HashMap<String, String> = HashMap::new();
    let mut encontrados: Vec<(String, String, String)> = Vec::new();
    for (nome, valor) in ambiente {
        let chars: Vec<char> = nome.chars().collect();
        if chars.len() > 5 && chars[chars.len() - 6] == '_' {
            let final_nome: String = chars[chars.len() - 5..].iter().collect();
            if final_nome.to_lowercase() == "proxy" {
                let prefixo: String = chars[..chars.len() - 6].iter().collect();
                let proxy_nome = prefixo.to_lowercase();
                encontrados.push((nome.clone(), valor.clone(), proxy_nome.clone()));
                if !valor.is_empty() {
                    proxies.insert(proxy_nome, valor.clone());
                }
            }
        }
    }
    if ambiente.contains_key("REQUEST_METHOD") {
        proxies.remove("http");
    }
    for (nome, valor, proxy_nome) in encontrados {
        let chars: Vec<char> = nome.chars().collect();
        let final_nome: String = chars[chars.len() - 6..].iter().collect();
        if final_nome == "_proxy" {
            if !valor.is_empty() {
                proxies.insert(proxy_nome, valor);
            } else {
                proxies.remove(&proxy_nome);
            }
        }
    }
    proxies
}

/// `getproxies_registry`: o proxy do painel do Windows. Qualquer erro no meio devolve o que já
/// foi montado (o Python engole `OSError`, `ValueError` e `TypeError`).
pub fn proxies_do_registro(registro: &dyn Registro) -> HashMap<String, String> {
    let Some(habilitado) = registro.get(Raiz::Hkcu, INTERNET_SETTINGS, "ProxyEnable") else {
        return HashMap::new();
    };
    let Some(servidor) = registro.get(Raiz::Hkcu, INTERNET_SETTINGS, "ProxyServer") else {
        return HashMap::new();
    };
    if !verdadeiro(&habilitado) {
        return HashMap::new();
    }
    let mut servidor = texto_do_valor(&servidor);
    if !servidor.contains('=') && !servidor.contains(';') {
        servidor = format!("http={0};https={0};ftp={0}", servidor);
    }
    // O dicionário do Python guarda a chave como veio (o `ProxyHandler` é quem baixa a caixa
    // depois, e o preenchimento do `socks` procura a chave exata).
    let mut pares: Vec<(String, String)> = Vec::new();
    let mut inesperado = false;
    for parte in servidor.split(';') {
        let Some((protocolo, endereco)) = parte.split_once('=') else {
            // `p.split('=', 1)` levanta ValueError: o `except` do Python devolve o que já foi
            // montado e pula o preenchimento do `socks`.
            inesperado = true;
            break;
        };
        let mut endereco = endereco.to_string();
        if !tem_esquema(&endereco) {
            if matches!(protocolo, "http" | "https" | "ftp") {
                endereco = format!("http://{endereco}");
            } else if protocolo == "socks" {
                endereco = format!("socks://{endereco}");
            }
        }
        poe(&mut pares, protocolo, endereco);
    }
    if !inesperado {
        if let Some(socks) = pega(&pares, "socks")
            .filter(|socks| !socks.is_empty())
            .map(str::to_string)
        {
            let endereco = socks
                .strip_prefix("socks://")
                .map(|resto| format!("socks4://{resto}"))
                .unwrap_or(socks);
            if pega(&pares, "http").map(|v| v.is_empty()).unwrap_or(true) {
                poe(&mut pares, "http", endereco.clone());
            }
            if pega(&pares, "https").map(|v| v.is_empty()).unwrap_or(true) {
                poe(&mut pares, "https", endereco);
            }
        }
    }
    pares.into_iter().collect()
}

/// O `ProxyHandler.__init__`: o tipo vai para minúsculas (e, se o mesmo tipo aparecer em duas
/// caixas, o último vence, como o `setattr` repetido).
fn como_proxy_handler(proxies: &HashMap<String, String>) -> HashMap<String, String> {
    let mut chaves: Vec<&String> = proxies.keys().collect();
    chaves.sort();
    let mut saida = HashMap::new();
    for chave in chaves {
        saida.insert(chave.to_lowercase(), proxies[chave].clone());
    }
    saida
}

/// `dicionário[chave] = valor` com a chave exata.
fn poe(pares: &mut Vec<(String, String)>, chave: &str, valor: String) {
    if let Some(item) = pares.iter_mut().find(|(c, _)| c == chave) {
        item.1 = valor;
    } else {
        pares.push((chave.to_string(), valor));
    }
}

/// `dicionário.get(chave)` com a chave exata.
fn pega<'a>(pares: &'a [(String, String)], chave: &str) -> Option<&'a str> {
    pares
        .iter()
        .find(|(c, _)| c == chave)
        .map(|(_, v)| v.as_str())
}

/// `re.match('(?:[^/:]+)://', address)`: um esquema antes de `://`.
fn tem_esquema(endereco: &str) -> bool {
    let Some((esquema, _)) = endereco.split_once("://") else {
        return false;
    };
    !esquema.is_empty() && !esquema.contains(['/', ':'])
}

/// `if proxyEnable:` do Python: o valor como booleano.
fn verdadeiro(valor: &Valor) -> bool {
    match valor {
        Valor::Dword(n) => *n != 0,
        Valor::Qword(n) => *n != 0,
        Valor::Sz(s) | Valor::ExpandSz(s) => !s.is_empty(),
        Valor::MultiSz(lista) => !lista.is_empty(),
        Valor::Outros { dados, .. } => dados.as_ref().map(|d| !d.is_empty()).unwrap_or(false),
    }
}

/// `str(valor)` do Python, para o `ProxyServer`/`ProxyOverride` que o `winreg` devolve.
fn texto_do_valor(valor: &Valor) -> String {
    match valor {
        Valor::Dword(n) => n.to_string(),
        Valor::Qword(n) => n.to_string(),
        Valor::Sz(s) | Valor::ExpandSz(s) => s.clone(),
        Valor::MultiSz(lista) => {
            let itens: Vec<&str> = lista.iter().map(String::as_str).collect();
            texto::repr_lista(&itens)
        }
        Valor::Outros { dados, .. } => match dados {
            Some(b) => texto::repr_bytes(b),
            None => "None".to_string(),
        },
    }
}

/// `getproxies()` no Windows: o ambiente, se tiver alguma variável, senão o registro.
pub fn proxies(
    ambiente: &HashMap<String, String>,
    registro: &dyn Registro,
) -> HashMap<String, String> {
    let do_ambiente = proxies_do_ambiente(ambiente);
    if do_ambiente.is_empty() {
        proxies_do_registro(registro)
    } else {
        do_ambiente
    }
}

/// `proxy_bypass_environment`: a lista `no_proxy` separada por vírgulas, com `*`, sufixos de
/// domínio e a porta ignorada.
pub fn bypass_do_ambiente(host: &str, proxies: &HashMap<String, String>) -> bool {
    let Some(no_proxy) = proxies.get("no") else {
        return false;
    };
    if no_proxy == "*" {
        return true;
    }
    let host = host.to_lowercase();
    let (hostonly, _) = url::splitport(&host);
    for nome in no_proxy.split(',') {
        let nome = texto::strip_python(nome);
        if !nome.is_empty() {
            let nome = nome.trim_start_matches('.').to_lowercase();
            if hostonly == nome || host == nome {
                return true;
            }
            let nome = format!(".{nome}");
            if hostonly.ends_with(&nome) || host.ends_with(&nome) {
                return true;
            }
        }
    }
    false
}

/// `_proxy_bypass_winreg_override`: `<local>` para hosts sem ponto e `fnmatch` para o resto.
pub fn bypass_da_lista(host: &str, lista: &str) -> bool {
    let (host, _) = url::splitport(host);
    for teste in lista.split(';') {
        let teste = texto::strip_python(teste);
        if teste == "<local>" {
            if !host.contains('.') {
                return true;
            }
        } else if glob::fnmatch(host, teste) {
            return true;
        }
    }
    false
}

/// `proxy_bypass_registry`.
pub fn bypass_do_registro(host: &str, registro: &dyn Registro) -> bool {
    let Some(habilitado) = registro.get(Raiz::Hkcu, INTERNET_SETTINGS, "ProxyEnable") else {
        return false;
    };
    let Some(excecoes) = registro.get(Raiz::Hkcu, INTERNET_SETTINGS, "ProxyOverride") else {
        return false;
    };
    if !verdadeiro(&habilitado) || !verdadeiro(&excecoes) {
        return false;
    }
    bypass_da_lista(host, &texto_do_valor(&excecoes))
}

/// `proxy_bypass(host)`: o ambiente manda quando tem qualquer variável de proxy (inclusive só o
/// `no_proxy`); senão vale o registro.
pub fn bypass(host: &str, ambiente: &HashMap<String, String>, registro: &dyn Registro) -> bool {
    let do_ambiente = proxies_do_ambiente(ambiente);
    if do_ambiente.is_empty() {
        bypass_do_registro(host, registro)
    } else {
        bypass_do_ambiente(host, &do_ambiente)
    }
}

/// `_parse_proxy`: `('tipo', usuário, senha, host:porta)` de uma URL de proxy ou de uma
/// autoridade.
pub fn parse_proxy(proxy: &str) -> Result<ProxyAnalisado, Erro> {
    let (mut tipo, resto) = url::splittype(proxy);
    let autoridade = if !resto.starts_with('/') {
        tipo = None;
        proxy.to_string()
    } else {
        if !resto.starts_with("//") {
            return Err(Erro::novo(format!(
                "ValueError: proxy URL with no authority: {}",
                texto::repr_str(proxy)
            )));
        }
        let fim = if let Some(arroba) = resto.find('@') {
            resto[arroba..].find('/').map(|p| arroba + p)
        } else {
            resto[2..].find('/').map(|p| p + 2)
        };
        let fim = fim.unwrap_or(resto.len());
        resto[2..fim].to_string()
    };
    let (info, hostporta) = url::splituser(&autoridade);
    let (usuario, senha) = match info {
        Some(info) => {
            let (usuario, senha) = url::splitpasswd(info);
            (Some(usuario.to_string()), senha.map(str::to_string))
        }
        None => (None, None),
    };
    Ok(ProxyAnalisado {
        tipo,
        usuario,
        senha,
        hostporta: hostporta.to_string(),
    })
}

/// O `Proxy` que o transporte usa, a partir de uma URL de proxy do `no_proxy`/registro.
/// Porta ausente é 443 (o `HTTPSConnection` do Python), e as credenciais só valem quando há
/// usuário e senha (o `if user and password` do `ProxyHandler`).
pub fn proxy_do_endereco(analisado: &ProxyAnalisado) -> Result<Proxy, Erro> {
    let hostporta = url::unquote(&analisado.hostporta);
    let (host, porta) = separa_hostporta(&hostporta)?;
    let (usuario, senha) = match (&analisado.usuario, &analisado.senha) {
        (Some(u), Some(s)) if !u.is_empty() && !s.is_empty() => {
            (Some(url::unquote(u)), Some(url::unquote(s)))
        }
        _ => (None, None),
    };
    Ok(Proxy {
        host,
        porta,
        usuario,
        senha,
    })
}

/// `int(texto)` do Python para a porta: espaços nas pontas, sinal opcional e `_` entre dígitos
/// (o `int()` também aceita dígitos não ASCII; aqui eles caem no `InvalidURL`, como o resto do
/// texto não numérico).
fn inteiro_do_python(texto: &str) -> Option<i128> {
    let texto = texto::strip_python(texto);
    let (negativo, resto) = if let Some(resto) = texto.strip_prefix('-') {
        (true, resto)
    } else if let Some(resto) = texto.strip_prefix('+') {
        (false, resto)
    } else {
        (false, texto)
    };
    if resto.is_empty() {
        return None;
    }
    let mut valor: i128 = 0;
    let mut depois_de_digito = false;
    for c in resto.chars() {
        if c == '_' {
            if !depois_de_digito {
                return None;
            }
            depois_de_digito = false;
            continue;
        }
        let digito = c.to_digit(10)?;
        valor = valor.checked_mul(10)?.checked_add(i128::from(digito))?;
        depois_de_digito = true;
    }
    if !depois_de_digito {
        return None;
    }
    Some(if negativo { -valor } else { valor })
}

/// O `_get_hostport` do `http.client` para o host do proxy: porta ausente ou vazia é 443, a
/// última `:` depois do `]` separa, e os colchetes do IPv6 saem.
fn separa_hostporta(hostporta: &str) -> Result<(String, u16), Erro> {
    let i = hostporta.rfind(':');
    let j = hostporta.rfind(']');
    let (mut host, porta) = match i {
        Some(i) if Some(i) > j => {
            let texto_da_porta = &hostporta[i + 1..];
            let porta = if texto_da_porta.is_empty() {
                443
            } else {
                match inteiro_do_python(texto_da_porta) {
                    Some(numero) if (0..=i128::from(u16::MAX)).contains(&numero) => numero as u16,
                    Some(_) => {
                        return Err(Erro::novo("OverflowError: port must be 0-65535"));
                    }
                    None => {
                        return Err(Erro::novo(format!(
                            "InvalidURL: nonnumeric port: '{texto_da_porta}'"
                        )));
                    }
                }
            };
            (&hostporta[..i], porta)
        }
        _ => (hostporta, 443),
    };
    if host.starts_with('[') && host.ends_with(']') && host.len() >= 2 {
        host = &host[1..host.len() - 1];
    }
    // O `_validate_host` do `http.client`: `[\x00-\x20\x7f]` no host já sem a porta e sem os
    // colchetes (CVE-2019-18348).
    if let Some(proibido) = host
        .chars()
        .find(|&c| u32::from(c) <= 0x20 || c == '\u{7f}')
    {
        return Err(Erro::novo(format!(
            "InvalidURL: URL can't contain control characters. {} (found at least {})",
            texto::repr_str(host),
            texto::repr_str(&proibido.to_string())
        )));
    }
    Ok((host.to_string(), porta))
}

// ---------------------------------------------------------------------------------- requisição

/// Uma requisição no formato do `urllib.request.Request` (a URL inteira e os cabeçalhos
/// explícitos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requisicao {
    metodo: String,
    /// `_full_url`: a URL sem o fragmento.
    base: String,
    /// O fragmento (o `urljoin` do redirecionamento usa a URL com ele).
    fragmento: String,
    /// Os cabeçalhos explícitos, com o nome já passado pelo `capitalize` do Python.
    cabecalhos: Vec<(String, String)>,
    corpo: Option<Vec<u8>>,
}

impl Requisicao {
    /// `Request(url, data, headers)`: `unwrap`, corte do fragmento pelo ÚLTIMO `#` e o
    /// `add_header` (que capitaliza o nome do cabeçalho).
    pub fn nova(url: &str, corpo: Option<Vec<u8>>, cabecalhos: &[(String, String)]) -> Self {
        let sem_embrulho = url::unwrap(url);
        let (base, fragmento) = url::splittag(&sem_embrulho);
        let mut req = Requisicao {
            metodo: if corpo.is_some() { "POST" } else { "GET" }.to_string(),
            base: base.to_string(),
            fragmento: fragmento.unwrap_or("").to_string(),
            cabecalhos: Vec::new(),
            corpo,
        };
        for (nome, valor) in cabecalhos {
            req.add_cabecalho(nome, valor);
        }
        req
    }

    /// `Request.add_header`: `key.capitalize()`.
    pub fn add_cabecalho(&mut self, nome: &str, valor: &str) {
        let nome = capitaliza(nome);
        if let Some(item) = self.cabecalhos.iter_mut().find(|(n, _)| *n == nome) {
            item.1 = valor.to_string();
        } else {
            self.cabecalhos.push((nome, valor.to_string()));
        }
    }

    /// `Request.get_method`.
    pub fn metodo(&self) -> &str {
        &self.metodo
    }

    /// `Request.full_url` (com o fragmento, quando há).
    pub fn full_url(&self) -> String {
        if self.fragmento.is_empty() {
            self.base.clone()
        } else {
            format!("{}#{}", self.base, self.fragmento)
        }
    }

    pub fn cabecalhos(&self) -> &[(String, String)] {
        &self.cabecalhos
    }

    pub fn corpo(&self) -> Option<&[u8]> {
        self.corpo.as_deref()
    }
}

/// `str.capitalize()` do Python, para os nomes de cabeçalho (ASCII).
fn capitaliza(s: &str) -> String {
    let mut saida = String::with_capacity(s.len());
    for (i, c) in s.chars().enumerate() {
        if i == 0 {
            saida.extend(c.to_uppercase());
        } else {
            saida.extend(c.to_lowercase());
        }
    }
    saida
}

/// `str.title()` do Python, para os nomes de cabeçalho (ASCII).
fn titula(s: &str) -> String {
    let mut saida = String::with_capacity(s.len());
    let mut anterior_e_letra = false;
    for c in s.chars() {
        if c.is_ascii_alphabetic() {
            if anterior_e_letra {
                saida.push(c.to_ascii_lowercase());
            } else {
                saida.push(c.to_ascii_uppercase());
            }
            anterior_e_letra = true;
        } else {
            saida.push(c);
            anterior_e_letra = false;
        }
    }
    saida
}

/// `_validate_path` do `http.client`: `[\x00-\x20\x7f]` no caminho é `InvalidURL`.
fn valida_caminho(caminho: &str) -> Result<(), Erro> {
    if let Some(c) = caminho.chars().find(|&c| c <= '\u{20}' || c == '\u{7f}') {
        return Err(Erro::novo(format!(
            "InvalidURL: URL can't contain control characters. {} (found at least {})",
            texto::repr_str(caminho),
            texto::repr_str(&c.to_string())
        )));
    }
    Ok(())
}

/// Monta o [`Pedido`] como o `do_request_` + `do_open` do `urllib` (cabeçalhos `Content-type`,
/// `Content-length`, `Host`, `User-agent`, `Accept-Encoding: identity`, `Connection: close`,
/// título nos nomes) e escolhe o proxy do salto.
pub fn preparar(
    requisicao: &Requisicao,
    timeout: Duration,
    proxies: &HashMap<String, String>,
    ambiente: &HashMap<String, String>,
    registro: &dyn Registro,
) -> Result<Pedido, Erro> {
    let (tipo, resto) = url::splittype(&requisicao.base);
    let Some(_esquema) = tipo else {
        return Err(Erro::novo(format!(
            "ValueError: unknown url type: {}",
            texto::repr_str(&requisicao.full_url())
        )));
    };
    let (host_bruto, caminho) = url::splithost(resto);
    let Some(host_bruto) = host_bruto else {
        return Err(Erro::novo("URLError: <urlopen error no host given>"));
    };
    if host_bruto.is_empty() {
        return Err(Erro::novo("URLError: <urlopen error no host given>"));
    }
    let host = url::unquote(host_bruto);
    let caminho = if caminho.is_empty() {
        "/".to_string()
    } else {
        caminho
    };
    valida_caminho(&caminho)?;

    let mut nao_redirecionados: Vec<(String, String)> = Vec::new();
    let tem = |lista: &[(String, String)], nome: &str| lista.iter().any(|(n, _)| n == nome);
    if let Some(corpo) = requisicao.corpo() {
        if !tem(&requisicao.cabecalhos, "Content-type") {
            nao_redirecionados.push((
                "Content-type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            ));
        }
        if !tem(&requisicao.cabecalhos, "Content-length")
            && !tem(&requisicao.cabecalhos, "Transfer-encoding")
        {
            nao_redirecionados.push(("Content-length".to_string(), corpo.len().to_string()));
        }
    }
    if !tem(&requisicao.cabecalhos, "Host") {
        nao_redirecionados.push(("Host".to_string(), host.clone()));
    }
    if !tem(&requisicao.cabecalhos, "User-agent") {
        nao_redirecionados.push(("User-agent".to_string(), AGENTE_PADRAO.to_string()));
    }

    // dict(unredirected); update(req.headers só para chaves novas); nomes no título
    let mut juntos: Vec<(String, String)> = Vec::new();
    for (nome, valor) in &nao_redirecionados {
        let nome = titula(nome);
        if let Some(item) = juntos.iter_mut().find(|(n, _)| *n == nome) {
            item.1 = valor.clone();
        } else {
            juntos.push((nome, valor.clone()));
        }
    }
    // O `update` do `urllib` só deixa entrar o cabeçalho explícito que ainda não existe (o
    // não redirecionado vence), e o `title()` junta os nomes.
    for (nome, valor) in &requisicao.cabecalhos {
        let nome = titula(nome);
        if !juntos.iter().any(|(n, _)| *n == nome) {
            juntos.push((nome, valor.clone()));
        }
    }
    // O `Connection: close` é sempre do `urllib` (mesmo que o chamador tenha mandado outro).
    if let Some(item) = juntos
        .iter_mut()
        .find(|(n, _)| n.eq_ignore_ascii_case("connection"))
    {
        item.1 = "close".to_string();
    } else {
        juntos.push(("Connection".to_string(), "close".to_string()));
    }
    // O `putrequest` do `http.client` acrescenta `Accept-Encoding: identity`.
    if !juntos
        .iter()
        .any(|(n, _)| n.eq_ignore_ascii_case("accept-encoding"))
    {
        juntos.push(("Accept-Encoding".to_string(), "identity".to_string()));
    }

    let proxy = proxy_para(proxies, &host, ambiente, registro)?;

    Ok(Pedido {
        metodo: requisicao.metodo.clone(),
        url: requisicao.base.clone(),
        caminho,
        host,
        cabecalhos: juntos,
        corpo: requisicao.corpo.clone(),
        proxy,
        timeout,
    })
}

/// O proxy `https` desta conexão, se houver, respeitando o `proxy_bypass`.
fn proxy_para(
    proxies: &HashMap<String, String>,
    host: &str,
    ambiente: &HashMap<String, String>,
    registro: &dyn Registro,
) -> Result<Option<Proxy>, Erro> {
    let Some(endereco) = proxies.get("https") else {
        return Ok(None);
    };
    if !host.is_empty() && bypass(host, ambiente, registro) {
        return Ok(None);
    }
    Ok(Some(proxy_do_endereco(&parse_proxy(endereco)?)?))
}

// ---------------------------------------------------------------------------------- resposta

/// `urlopen_seguro`: valida, faz o pedido e segue os redirecionamentos como o
/// `_RedirecionamentoSeguro`, conferindo cada destino com [`url::url_valida`].
pub fn abrir(
    transporte: &dyn Transporte,
    requisicao: Requisicao,
    timeout: Duration,
    ambiente: &HashMap<String, String>,
    registro: &dyn Registro,
) -> Result<Resposta, Erro> {
    abrir_com(transporte, requisicao, timeout, ambiente, registro, None)
        .map(|(resposta, _)| resposta)
}

/// O mesmo [`abrir`], mas o corpo do destino final vai direto para o arquivo.
/// Devolve a URL final (depois dos redirecionamentos), como o `r.geturl()` do Python.
pub fn abrir_para(
    transporte: &dyn Transporte,
    requisicao: Requisicao,
    timeout: Duration,
    ambiente: &HashMap<String, String>,
    registro: &dyn Registro,
    destino: &std::path::Path,
) -> Result<String, Erro> {
    let resposta = abrir_com(
        transporte,
        requisicao,
        timeout,
        ambiente,
        registro,
        Some(destino),
    )?;
    Ok(resposta.1)
}

fn abrir_com(
    transporte: &dyn Transporte,
    requisicao: Requisicao,
    timeout: Duration,
    ambiente: &HashMap<String, String>,
    registro: &dyn Registro,
    destino: Option<&std::path::Path>,
) -> Result<(Resposta, String), Erro> {
    // O `ProxyHandler` é montado uma vez por `urlopen_seguro`: a configuração de proxy é um
    // retrato; o `proxy_bypass` de cada salto relê o ambiente/registro.
    let proxies = como_proxy_handler(&proxies(ambiente, registro));
    let mut requisicao = requisicao;
    let mut visitados: HashMap<String, usize> = HashMap::new();
    loop {
        let pedido = preparar(&requisicao, timeout, &proxies, ambiente, registro)?;
        let resposta = match destino {
            // Cada salto escreve o corpo no mesmo arquivo; um redirecionamento é sobrescrito
            // pelo salto seguinte e o corpo do erro não é usado (o Python só mostra o motivo).
            Some(destino) => transporte.pedir_para(&pedido, destino)?,
            None => transporte.pedir(&pedido)?,
        };
        if (200..300).contains(&resposta.estado) {
            return Ok((resposta, requisicao.full_url()));
        }
        if matches!(resposta.estado, 301 | 302 | 303 | 307 | 308) {
            if let Some(novo) = redireciona(&requisicao, &resposta, &mut visitados)? {
                requisicao = novo;
                continue;
            }
        }
        return Err(Erro::http(resposta.estado, &resposta.motivo));
    }
}

/// O `http_error_302`: `Location` (ou `URI`), só http/https/ftp, `quote` em latin-1, `urljoin`,
/// checagem do destino, método permitido e detecção de laço.
fn redireciona(
    requisicao: &Requisicao,
    resposta: &Resposta,
    visitados: &mut HashMap<String, usize>,
) -> Result<Option<Requisicao>, Erro> {
    let Some(location) = resposta
        .cabecalho("location")
        .or_else(|| resposta.cabecalho("uri"))
    else {
        return Ok(None);
    };
    let mut partes = url::urlparse(location)?;
    if !matches!(partes.esquema.as_str(), "http" | "https" | "ftp" | "") {
        return Err(Erro::http_com(
            resposta.estado,
            format!(
                "{} - Redirection to url '{}' is not allowed",
                resposta.motivo, location
            ),
        ));
    }
    if partes.caminho.is_empty() && !partes.netloc.is_empty() {
        partes.caminho = "/".to_string();
    }
    let sem_quote = url::urlunparse(&partes);
    let novo = url::quote_latin1(&sem_quote, url::PONTUACAO)?;
    let novo = url::urljoin(&requisicao.full_url(), &novo)?;
    // `_RedirecionamentoSeguro.redirect_request` valida o destino antes de seguir.
    url::url_valida(&novo)?;

    let metodo = requisicao.metodo();
    let permitido = (matches!(resposta.estado, 301 | 302 | 303 | 307 | 308)
        && matches!(metodo, "GET" | "HEAD"))
        || (matches!(resposta.estado, 301..=303) && metodo == "POST");
    if !permitido {
        return Err(Erro::http(resposta.estado, &resposta.motivo));
    }

    // laço: o `redirect_dict` conta cada URL e o total
    if visitados.get(&novo).copied().unwrap_or(0) >= 4 || visitados.len() >= 10 {
        return Err(Erro::http_com(
            resposta.estado,
            format!(
                "The HTTP server returned a redirect error that would lead to an infinite loop.\nThe last 30x error message was:\n{}",
                resposta.motivo
            ),
        ));
    }
    *visitados.entry(novo.clone()).or_insert(0) += 1;

    let cabecalhos: Vec<(String, String)> = requisicao
        .cabecalhos
        .iter()
        .filter(|(nome, _)| {
            !nome.eq_ignore_ascii_case("content-length")
                && !nome.eq_ignore_ascii_case("content-type")
        })
        .cloned()
        .collect();
    let url_novo = novo.replace(' ', "%20");
    Ok(Some(Requisicao::nova(&url_novo, None, &cabecalhos)))
}

/// O que o [`http_get`] baixa: a URL, o timeout, o corpo e os cabeçalhos extras. O `User-Agent`
/// do app entra sempre, e os extras o sobrescrevem pelo nome exato (o `h.update(headers)`).
#[derive(Debug, Clone)]
pub struct PedidoGet<'a> {
    pub url: &'a str,
    pub timeout: Duration,
    pub dados: Option<Vec<u8>>,
    pub cabecalhos: &'a [(String, String)],
}

impl<'a> PedidoGet<'a> {
    /// Um `GET` sem corpo nem cabeçalhos extras.
    pub fn nova(url: &'a str, timeout: Duration) -> Self {
        PedidoGet {
            url,
            timeout,
            dados: None,
            cabecalhos: &[],
        }
    }
}

/// `http_get`: 3 tentativas, 404 sem nova tentativa, pausa de `1.5 * (n + 1)` segundos entre
/// as falhas. O `dormir` é injetado para os testes não esperarem.
pub fn http_get_com_pausa(
    transporte: &dyn Transporte,
    ambiente: &HashMap<String, String>,
    registro: &dyn Registro,
    pedido: &PedidoGet,
    dormir: &dyn Fn(Duration),
) -> Result<Vec<u8>, Erro> {
    let mut h: Vec<(String, String)> = vec![("User-Agent".to_string(), super::ua())];
    for (nome, valor) in pedido.cabecalhos {
        if let Some(item) = h.iter_mut().find(|(n, _)| n == nome) {
            item.1 = valor.clone();
        } else {
            h.push((nome.clone(), valor.clone()));
        }
    }
    let mut ultimo: Option<Erro> = None;
    for tentativa in 0..3u64 {
        // O `_url_valida` roda dentro do `urlopen_seguro`, então uma URL recusada também é
        // tentada 3 vezes (e o último erro é o que sai).
        let resultado = url::url_valida(pedido.url).and_then(|url_valida| {
            let requisicao = Requisicao::nova(&url_valida, pedido.dados.clone(), &h);
            abrir(transporte, requisicao, pedido.timeout, ambiente, registro)
        });
        match resultado {
            Ok(resposta) => return Ok(resposta.corpo),
            Err(erro) => {
                if erro.estado_http() == Some(404) {
                    return Err(erro);
                }
                ultimo = Some(erro);
            }
        }
        if tentativa < 2 {
            dormir(Duration::from_millis(1500 * (tentativa + 1)));
        }
    }
    Err(ultimo.unwrap_or_else(|| Erro::novo(format!("Não foi possível baixar {}", pedido.url))))
}

/// `http_get` com a pausa de verdade (`time.sleep`).
pub fn http_get(
    transporte: &dyn Transporte,
    ambiente: &HashMap<String, String>,
    registro: &dyn Registro,
    pedido: &PedidoGet,
) -> Result<Vec<u8>, Erro> {
    http_get_com_pausa(transporte, ambiente, registro, pedido, &std::thread::sleep)
}

/// `urlopen_seguro` gravando o corpo direto no arquivo (o `shutil.copyfileobj` do Python),
/// com as mesmas 3 tentativas do [`http_get`]. Devolve a URL final.
pub fn http_get_para(
    transporte: &dyn Transporte,
    ambiente: &HashMap<String, String>,
    registro: &dyn Registro,
    pedido: &PedidoGet,
    destino: &std::path::Path,
) -> Result<String, Erro> {
    let mut h: Vec<(String, String)> = vec![("User-Agent".to_string(), super::ua())];
    for (nome, valor) in pedido.cabecalhos {
        if let Some(item) = h.iter_mut().find(|(n, _)| n == nome) {
            item.1 = valor.clone();
        } else {
            h.push((nome.clone(), valor.clone()));
        }
    }
    let mut ultimo: Option<Erro> = None;
    for tentativa in 0..3u64 {
        let resultado = url::url_valida(pedido.url).and_then(|url_valida| {
            let requisicao = Requisicao::nova(&url_valida, pedido.dados.clone(), &h);
            abrir_para(
                transporte,
                requisicao,
                pedido.timeout,
                ambiente,
                registro,
                destino,
            )
        });
        match resultado {
            Ok(url_final) => return Ok(url_final),
            Err(erro) => {
                if erro.estado_http() == Some(404) {
                    return Err(erro);
                }
                ultimo = Some(erro);
            }
        }
        if tentativa < 2 {
            std::thread::sleep(Duration::from_millis(1500 * (tentativa + 1)));
        }
    }
    Err(ultimo.unwrap_or_else(|| Erro::novo(format!("Não foi possível baixar {}", pedido.url))))
}

// ------------------------------------------------------------------------------- transporte real

#[cfg(windows)]
mod transporte {
    use super::*;
    use std::io::Read;

    /// O transporte de verdade: `ureq` sobre a pilha TLS do Windows (`native-tls`).
    #[derive(Debug, Default, Clone, Copy)]
    pub struct TransporteReal;

    impl Transporte for TransporteReal {
        fn pedir(&self, pedido: &Pedido) -> Result<Resposta, Erro> {
            self.pedir_em(pedido, None)
        }

        fn pedir_para(&self, pedido: &Pedido, destino: &std::path::Path) -> Result<Resposta, Erro> {
            self.pedir_em(pedido, Some(destino))
        }
    }

    impl TransporteReal {
        fn pedir_em(
            &self,
            pedido: &Pedido,
            destino: Option<&std::path::Path>,
        ) -> Result<Resposta, Erro> {
            // O `ureq` escolhe Rustls por padrão, mas o app compila só a `native-tls` (SChannel,
            // que usa a loja de certificados do Windows). Sem dizer o provedor e as raízes, o
            // `ureq` entra em `panic!` na primeira URL `https` — foi o que a integração pegou.
            let mut config = ureq::Agent::config_builder()
                .http_status_as_error(false)
                .max_redirects(0)
                .user_agent("")
                .accept("")
                .accept_encoding("")
                .timeout_global(None)
                .timeout_connect(Some(pedido.timeout))
                .timeout_send_request(Some(pedido.timeout))
                .timeout_send_body(Some(pedido.timeout))
                .timeout_recv_response(Some(pedido.timeout))
                .timeout_recv_body(Some(pedido.timeout))
                .tls_config(
                    ureq::tls::TlsConfig::builder()
                        .provider(ureq::tls::TlsProvider::NativeTls)
                        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                        .build(),
                );
            if let Some(proxy) = &pedido.proxy {
                let mut construtor = ureq::Proxy::builder(ureq::ProxyProtocol::Http)
                    .host(&proxy.host)
                    .port(proxy.porta);
                if let (Some(usuario), Some(senha)) = (&proxy.usuario, &proxy.senha) {
                    construtor = construtor.username(usuario).password(senha);
                }
                let proxy = construtor.build().map_err(erro_ureq)?;
                config = config.proxy(Some(proxy));
            }
            let agente: ureq::Agent = config.build().into();
            let resultado = if pedido.metodo == "POST" {
                let mut construtor = agente.post(pedido.url.as_str());
                for (nome, valor) in &pedido.cabecalhos {
                    construtor = construtor.header(nome.as_str(), valor.as_str());
                }
                match &pedido.corpo {
                    Some(corpo) => construtor.send(corpo.as_slice()),
                    None => construtor.send_empty(),
                }
            } else {
                let mut construtor = agente.get(pedido.url.as_str());
                for (nome, valor) in &pedido.cabecalhos {
                    construtor = construtor.header(nome.as_str(), valor.as_str());
                }
                construtor.call()
            };
            let mut resposta = resultado.map_err(erro_ureq)?;
            let estado = resposta.status().as_u16();
            let motivo = resposta
                .status()
                .canonical_reason()
                .unwrap_or("")
                .to_string();
            let mut cabecalhos = Vec::new();
            let mut comprimento: Option<usize> = None;
            for (nome, valor) in resposta.headers() {
                let texto = valor
                    .as_bytes()
                    .iter()
                    .map(|&b| b as char)
                    .collect::<String>();
                if nome.as_str().eq_ignore_ascii_case("content-length") {
                    if let Ok(n) = texto.trim().parse::<i64>() {
                        if n >= 0 {
                            comprimento = Some(n as usize);
                        }
                    }
                }
                cabecalhos.push((nome.as_str().to_string(), texto));
            }
            if let Some(destino) = destino {
                let mut arquivo = std::fs::File::create(destino).map_err(Erro::from)?;
                let mut leitor = resposta.body_mut().as_reader();
                let copiado = std::io::copy(&mut leitor, &mut arquivo);
                let lidos = std::fs::metadata(destino)
                    .map(|m| m.len() as usize)
                    .unwrap_or(0);
                match copiado {
                    Ok(_) => {
                        if let Some(esperado) = comprimento {
                            if lidos < esperado {
                                return Err(incompleto(lidos, Some(esperado - lidos)));
                            }
                        }
                    }
                    Err(e) => {
                        if let Some(esperado) = comprimento {
                            if lidos < esperado {
                                return Err(incompleto(lidos, Some(esperado - lidos)));
                            }
                        }
                        if let std::io::ErrorKind::UnexpectedEof = e.kind() {
                            return Err(incompleto(lidos, None));
                        }
                        return Err(Erro::novo(format!("URLError: <urlopen error {e}>")));
                    }
                }
                return Ok(Resposta {
                    estado,
                    motivo,
                    cabecalhos,
                    corpo: Vec::new(),
                });
            }
            let mut corpo = Vec::new();
            let leitura = resposta.body_mut().as_reader().read_to_end(&mut corpo);
            if let Err(e) = leitura {
                // corpo truncado: o `Content-Length` manda no erro do Python
                if let Some(esperado) = comprimento {
                    if corpo.len() < esperado {
                        return Err(incompleto(corpo.len(), Some(esperado - corpo.len())));
                    }
                }
                if let std::io::ErrorKind::UnexpectedEof = e.kind() {
                    return Err(incompleto(corpo.len(), None));
                }
                return Err(Erro::novo(format!("URLError: <urlopen error {e}>")));
            }
            if let Some(esperado) = comprimento {
                if corpo.len() < esperado {
                    return Err(incompleto(corpo.len(), Some(esperado - corpo.len())));
                }
            }
            Ok(Resposta {
                estado,
                motivo,
                cabecalhos,
                corpo,
            })
        }
    }

    /// O `IncompleteRead(partial, expected)` do `http.client`, como o `erro_texto` o mostra.
    fn incompleto(lidos: usize, faltam: Option<usize>) -> Erro {
        let extra = match faltam {
            Some(n) => format!(", {n} more expected"),
            None => String::new(),
        };
        Erro::novo(format!("IncompleteRead({lidos} bytes read{extra})"))
    }

    /// O erro do `ureq` como o Python o mostraria (o `urllib` embrulha em `URLError`).
    fn erro_ureq(erro: ureq::Error) -> Erro {
        match erro {
            ureq::Error::Timeout(_) => Erro::novo("TimeoutError: timed out"),
            ureq::Error::HostNotFound => {
                Erro::novo("URLError: <urlopen error [WinError 11001] getaddrinfo failed>")
            }
            ureq::Error::Io(e) => Erro::novo(format!("URLError: <urlopen error {e}>")),
            outro => Erro::novo(format!("URLError: <urlopen error {outro}>")),
        }
    }
}

#[cfg(windows)]
pub use transporte::TransporteReal;

// --------------------------------------------------------------------------------------- testes

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::{RegistroFalso, TransporteFalso};

    fn ambiente(pares: &[(&str, &str)]) -> HashMap<String, String> {
        pares
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    /// Entrada e saída esperada de um caso de proxy do ambiente.
    type CasoProxies = (
        &'static [(&'static str, &'static str)],
        &'static [(&'static str, &'static str)],
    );

    #[test]
    fn proxies_do_ambiente_como_o_python() {
        // vetores conferidos com o Python 3.12.3 (urllib.request.getproxies_environment)
        let casos: &[CasoProxies] = &[
            (
                &[("https_proxy", "http://p:1"), ("no_proxy", "a,b")],
                &[("https", "http://p:1"), ("no", "a,b")],
            ),
            (
                &[("HTTPS_PROXY", "http://p:1"), ("NO_PROXY", "a")],
                &[("https", "http://p:1"), ("no", "a")],
            ),
            (
                &[("HTTP_PROXY", "http://p:1"), ("REQUEST_METHOD", "GET")],
                &[],
            ),
            (
                &[("http_proxy", "http://p:1"), ("REQUEST_METHOD", "GET")],
                &[("http", "http://p:1")],
            ),
            (
                &[("http_proxy", ""), ("https_proxy", "http://p:2")],
                &[("https", "http://p:2")],
            ),
            (&[("x", "1")], &[]),
            (
                &[("ftp_proxy", "http://p:3"), ("no_proxy", "*")],
                &[("ftp", "http://p:3"), ("no", "*")],
            ),
        ];
        for (entrada, saida) in casos {
            let obtido = proxies_do_ambiente(&ambiente(entrada));
            let esperado: HashMap<String, String> = ambiente(saida);
            assert_eq!(obtido, esperado, "entrada {entrada:?}");
        }
    }

    #[test]
    fn proxies_do_registro_como_o_python() {
        let reg = RegistroFalso::novo();
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyEnable",
            Valor::Dword(1),
        );
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyServer",
            Valor::Sz("proxy:8080".to_string()),
        );
        let p = proxies_do_registro(&reg);
        assert_eq!(p.get("http").unwrap(), "http://proxy:8080");
        assert_eq!(p.get("https").unwrap(), "http://proxy:8080");
        assert_eq!(p.get("ftp").unwrap(), "http://proxy:8080");

        let reg = RegistroFalso::novo();
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyEnable",
            Valor::Dword(1),
        );
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyServer",
            Valor::Sz("http=p1:1;HTTPS=p2:2".to_string()),
        );
        let p = proxies_do_registro(&reg);
        // `protocol in ('http', 'https', 'ftp')` é sensível à caixa: o "HTTPS" fica sem o
        // prefixo e a chave guarda a caixa do registro (o `ProxyHandler` baixa depois)
        assert_eq!(p.get("http").unwrap(), "http://p1:1");
        assert_eq!(p.get("HTTPS").unwrap(), "p2:2");
        let handler = como_proxy_handler(&p);
        assert_eq!(handler.get("https").unwrap(), "p2:2");
        assert!(!handler.contains_key("HTTPS"));

        // socks vira socks4 e preenche http/https que faltam
        let reg = RegistroFalso::novo();
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyEnable",
            Valor::Dword(1),
        );
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyServer",
            Valor::Sz("socks=p:1080".to_string()),
        );
        let p = proxies_do_registro(&reg);
        assert_eq!(p.get("socks").unwrap(), "socks://p:1080");
        assert_eq!(p.get("http").unwrap(), "socks4://p:1080");
        assert_eq!(p.get("https").unwrap(), "socks4://p:1080");

        // socks vazio não preenche nada (o `if proxies.get('socks')` do Python)
        let reg = RegistroFalso::novo();
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyEnable",
            Valor::Dword(1),
        );
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyServer",
            Valor::Sz("socks=".to_string()),
        );
        let p = proxies_do_registro(&reg);
        assert_eq!(p.get("socks").unwrap(), "socks://");
        assert_eq!(p.get("http").unwrap(), "socks4://");
        assert_eq!(p.get("https").unwrap(), "socks4://");

        // sem ProxyEnable (ou zero) não há proxy
        let reg = RegistroFalso::novo();
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyEnable",
            Valor::Dword(0),
        );
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyServer",
            Valor::Sz("p:1".to_string()),
        );
        assert!(proxies_do_registro(&reg).is_empty());

        // servidor inesperado: o ValueError do `split('=', 1)` devolve o que já foi montado
        let reg = RegistroFalso::novo();
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyEnable",
            Valor::Dword(1),
        );
        reg.definir(
            Raiz::Hkcu,
            INTERNET_SETTINGS,
            "ProxyServer",
            Valor::Sz("a=1;lixo".to_string()),
        );
        let p = proxies_do_registro(&reg);
        assert_eq!(p.get("a").unwrap(), "1");
        assert_eq!(p.len(), 1);
    }

    #[test]
    fn bypass_do_ambiente_como_o_python() {
        let casos: &[(&str, &str, bool)] = &[
            ("example.com", "*", true),
            ("example.com", "example.com", true),
            ("www.example.com", "example.com", true),
            ("notexample.com", "example.com", false),
            ("example.com:8080", "example.com", true),
            ("EXAMPLE.com", ".Example.COM", true),
            ("a.b", "x, a.b ,y", true),
            ("example.com", "example.org", false),
        ];
        for (host, no, esperado) in casos {
            let proxies = ambiente(&[("no", no)]);
            assert_eq!(
                bypass_do_ambiente(host, &proxies),
                *esperado,
                "host {host:?} no_proxy {no:?}"
            );
        }
        assert!(!bypass_do_ambiente("example.com", &HashMap::new()));
    }

    #[test]
    fn bypass_da_lista_do_registro() {
        assert!(bypass_da_lista("intranet", "<local>"));
        assert!(!bypass_da_lista("intranet.local", "<local>"));
        assert!(bypass_da_lista("www.example.com", "*.example.com"));
        assert!(bypass_da_lista("WWW.EXAMPLE.COM", "*.example.com"));
        assert!(!bypass_da_lista("example.org", "*.example.com"));
        assert!(bypass_da_lista("example.com:443", "example.com"));
    }

    #[test]
    fn parse_proxy_como_o_python() {
        let p = parse_proxy("http://usuario:senha@proxy:8080").unwrap();
        assert_eq!(p.tipo.as_deref(), Some("http"));
        assert_eq!(p.usuario.as_deref(), Some("usuario"));
        assert_eq!(p.senha.as_deref(), Some("senha"));
        assert_eq!(p.hostporta, "proxy:8080");

        let p = parse_proxy("proxy:8080").unwrap();
        assert_eq!(p.tipo, None);
        assert_eq!(p.hostporta, "proxy:8080");

        let p = parse_proxy("socks4://p:1080").unwrap();
        assert_eq!(p.tipo.as_deref(), Some("socks4"));

        let p = parse_proxy("http://u:p@proxy").unwrap();
        assert_eq!(p.hostporta, "proxy");

        let erro = parse_proxy("http:/sem-autoridade").unwrap_err();
        assert!(erro
            .mensagem()
            .starts_with("ValueError: proxy URL with no authority"));
    }

    #[test]
    fn proxy_do_endereco_usa_443_sem_porta_e_so_credenciais_completas() {
        let p = proxy_do_endereco(&parse_proxy("http://proxy").unwrap()).unwrap();
        assert_eq!((p.host.as_str(), p.porta), ("proxy", 443));
        assert_eq!((p.usuario, p.senha), (None, None));

        let p = proxy_do_endereco(&parse_proxy("http://u:%20@proxy:1").unwrap()).unwrap();
        assert_eq!(p.usuario.as_deref(), Some("u"));
        assert_eq!(p.senha.as_deref(), Some(" "));

        let p = proxy_do_endereco(&parse_proxy("http://u@proxy:1").unwrap()).unwrap();
        assert_eq!((p.usuario, p.senha), (None, None));

        let p = proxy_do_endereco(&parse_proxy("http://[::1]:8").unwrap()).unwrap();
        assert_eq!((p.host.as_str(), p.porta), ("::1", 8));
    }

    #[test]
    fn proxy_do_endereco_aceita_o_int_do_python_e_valida_o_host() {
        // `int()` do Python: espaços, sinal e `_` entre dígitos
        for (endereco, esperado) in [
            ("http://proxy: 8", 8),
            ("http://proxy:+80", 80),
            ("http://proxy:8_0", 80),
        ] {
            let p = proxy_do_endereco(&parse_proxy(endereco).unwrap()).unwrap();
            assert_eq!(p.porta, esperado, "{endereco:?}");
        }
        let erro = proxy_do_endereco(&parse_proxy("http://proxy:abc").unwrap()).unwrap_err();
        assert_eq!(erro.mensagem(), "InvalidURL: nonnumeric port: 'abc'");
        let erro = proxy_do_endereco(&parse_proxy("http://proxy:99999").unwrap()).unwrap_err();
        assert_eq!(erro.mensagem(), "OverflowError: port must be 0-65535");
        // o `_validate_host` do `http.client` depois de tirar a porta e os colchetes
        let erro = proxy_do_endereco(&parse_proxy("http://ho st:8").unwrap()).unwrap_err();
        assert_eq!(
            erro.mensagem(),
            "InvalidURL: URL can't contain control characters. 'ho st' (found at least ' ')"
        );
        // os dois-pontos do IPv6 não são caractere de controle
        let p = proxy_do_endereco(&parse_proxy("http://[::1]").unwrap()).unwrap();
        assert_eq!((p.host.as_str(), p.porta), ("::1", 443));
    }

    #[test]
    fn preparar_monta_o_pedido_como_o_urllib() {
        let reg = RegistroFalso::novo();
        let req = Requisicao::nova(
            "https://exemplo.com/caminho?x=1#frag",
            None,
            &[("User-Agent".to_string(), "Teste/1".to_string())],
        );
        let pedido = preparar(
            &req,
            Duration::from_secs(60),
            &HashMap::new(),
            &HashMap::new(),
            &reg,
        )
        .unwrap();
        assert_eq!(pedido.metodo, "GET");
        assert_eq!(pedido.url, "https://exemplo.com/caminho?x=1");
        assert_eq!(pedido.caminho, "/caminho?x=1");
        assert_eq!(pedido.host, "exemplo.com");
        let cab = |nome: &str| {
            pedido
                .cabecalhos
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(nome))
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(cab("Host"), Some("exemplo.com"));
        assert_eq!(cab("User-Agent"), Some("Teste/1"));
        assert_eq!(cab("Connection"), Some("close"));
        assert_eq!(cab("Accept-Encoding"), Some("identity"));
        assert_eq!(cab("Content-Length"), None);

        let req = Requisicao::nova(
            "https://exemplo.com",
            Some(b"a=1".to_vec()),
            &[("user-agent".to_string(), "Teste/2".to_string())],
        );
        let pedido = preparar(
            &req,
            Duration::from_secs(60),
            &HashMap::new(),
            &HashMap::new(),
            &reg,
        )
        .unwrap();
        assert_eq!(pedido.metodo, "POST");
        assert_eq!(pedido.caminho, "/");
        let cab = |nome: &str| {
            pedido
                .cabecalhos
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(nome))
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(
            cab("Content-Type"),
            Some("application/x-www-form-urlencoded")
        );
        assert_eq!(cab("Content-Length"), Some("3"));
        assert_eq!(cab("User-Agent"), Some("Teste/2"));
    }

    #[test]
    fn preparar_escolhe_o_proxy_https_e_respeita_o_no_proxy() {
        let reg = RegistroFalso::novo();
        let mut proxies = HashMap::new();
        proxies.insert("https".to_string(), "http://proxy:8080".to_string());
        let req = Requisicao::nova("https://exemplo.com/x", None, &[]);
        let pedido = preparar(
            &req,
            Duration::from_secs(5),
            &proxies,
            &HashMap::new(),
            &reg,
        )
        .unwrap();
        let proxy = pedido.proxy.unwrap();
        assert_eq!((proxy.host.as_str(), proxy.porta), ("proxy", 8080));

        let amb = ambiente(&[("no_proxy", "exemplo.com")]);
        let pedido = preparar(&req, Duration::from_secs(5), &proxies, &amb, &reg).unwrap();
        assert_eq!(pedido.proxy, None);
    }

    #[test]
    fn redirecionamento_segue_301_302_303_307_308() {
        let reg = RegistroFalso::novo();
        let transporte = TransporteFalso::novo();
        transporte.responder(Resposta::nova(
            302,
            "Found",
            vec![("location".to_string(), "/novo".to_string())],
            Vec::new(),
        ));
        transporte.responder(Resposta::nova(200, "OK", Vec::new(), b"conteudo".to_vec()));
        let req = Requisicao::nova("https://exemplo.com/velho", None, &[]);
        let r = abrir(
            &transporte,
            req,
            Duration::from_secs(5),
            &HashMap::new(),
            &reg,
        )
        .unwrap();
        assert_eq!(r.corpo, b"conteudo");
        let chamadas = transporte.chamadas();
        assert_eq!(chamadas.len(), 2);
        assert_eq!(chamadas[1].url, "https://exemplo.com/novo");
        assert_eq!(chamadas[1].metodo, "GET");
    }

    #[test]
    fn redirecionamento_sem_location_vira_http_error() {
        let reg = RegistroFalso::novo();
        let transporte = TransporteFalso::novo();
        transporte.responder(Resposta::nova(302, "Found", Vec::new(), Vec::new()));
        let req = Requisicao::nova("https://exemplo.com/x", None, &[]);
        let erro = abrir(
            &transporte,
            req,
            Duration::from_secs(5),
            &HashMap::new(),
            &reg,
        )
        .unwrap_err();
        assert_eq!(erro.mensagem(), "HTTPError: HTTP Error 302: Found");
        assert_eq!(erro.estado_http(), Some(302));
    }

    #[test]
    fn redirecionamento_para_esquema_nao_permitido_e_recusado() {
        let reg = RegistroFalso::novo();
        let transporte = TransporteFalso::novo();
        transporte.responder(Resposta::nova(
            302,
            "Found",
            vec![("location".to_string(), "file:///etc/passwd".to_string())],
            Vec::new(),
        ));
        let req = Requisicao::nova("https://exemplo.com/x", None, &[]);
        let erro = abrir(
            &transporte,
            req,
            Duration::from_secs(5),
            &HashMap::new(),
            &reg,
        )
        .unwrap_err();
        assert_eq!(
            erro.mensagem(),
            "HTTPError: HTTP Error 302: Found - Redirection to url 'file:///etc/passwd' is not allowed"
        );
    }

    #[test]
    fn redirecionamento_para_http_e_recusado_pela_url_valida() {
        let reg = RegistroFalso::novo();
        let transporte = TransporteFalso::novo();
        transporte.responder(Resposta::nova(
            302,
            "Found",
            vec![("location".to_string(), "http://exemplo.com/x".to_string())],
            Vec::new(),
        ));
        let req = Requisicao::nova("https://exemplo.com/x", None, &[]);
        let erro = abrir(
            &transporte,
            req,
            Duration::from_secs(5),
            &HashMap::new(),
            &reg,
        )
        .unwrap_err();
        assert_eq!(
            erro.mensagem(),
            "ValueError: são permitidas somente URLs HTTPS sem credenciais"
        );
    }

    #[test]
    fn redirecionamento_em_laco_para_com_http_error() {
        let reg = RegistroFalso::novo();
        let transporte = TransporteFalso::novo();
        for _ in 0..5 {
            transporte.responder(Resposta::nova(
                302,
                "Found",
                vec![("location".to_string(), "/laco".to_string())],
                Vec::new(),
            ));
        }
        let req = Requisicao::nova("https://exemplo.com/laco", None, &[]);
        let erro = abrir(
            &transporte,
            req,
            Duration::from_secs(5),
            &HashMap::new(),
            &reg,
        )
        .unwrap_err();
        assert_eq!(erro.estado_http(), Some(302));
        assert!(erro.mensagem().contains("infinite loop"));
        // 5 pedidos: o laço só é detectado na resposta que já viu a URL 4 vezes
        assert_eq!(transporte.chamadas().len(), 5);
    }

    #[test]
    fn post_307_nao_redireciona() {
        let reg = RegistroFalso::novo();
        let transporte = TransporteFalso::novo();
        transporte.responder(Resposta::nova(
            307,
            "Temporary Redirect",
            vec![("location".to_string(), "/x".to_string())],
            Vec::new(),
        ));
        let req = Requisicao::nova("https://exemplo.com/x", Some(b"a".to_vec()), &[]);
        let erro = abrir(
            &transporte,
            req,
            Duration::from_secs(5),
            &HashMap::new(),
            &reg,
        )
        .unwrap_err();
        assert_eq!(
            erro.mensagem(),
            "HTTPError: HTTP Error 307: Temporary Redirect"
        );
    }

    #[test]
    fn http_get_tenta_tres_vezes_e_nao_repete_o_404() {
        let reg = RegistroFalso::novo();
        let transporte = TransporteFalso::novo();
        transporte.responder(Resposta::nova(500, "Erro", Vec::new(), Vec::new()));
        transporte.responder(Resposta::nova(500, "Erro", Vec::new(), Vec::new()));
        transporte.responder(Resposta::nova(200, "OK", Vec::new(), b"ok".to_vec()));
        let pausas = std::cell::RefCell::new(Vec::new());
        let pedido = PedidoGet::nova("https://exemplo.com/x", Duration::from_secs(5));
        let r = http_get_com_pausa(&transporte, &HashMap::new(), &reg, &pedido, &|d| {
            pausas.borrow_mut().push(d)
        })
        .unwrap();
        assert_eq!(r, b"ok");
        assert_eq!(transporte.chamadas().len(), 3);
        assert_eq!(
            *pausas.borrow(),
            [Duration::from_millis(1500), Duration::from_millis(3000)]
        );

        let transporte = TransporteFalso::novo();
        transporte.responder(Resposta::nova(404, "Not Found", Vec::new(), Vec::new()));
        let erro = http_get_com_pausa(&transporte, &HashMap::new(), &reg, &pedido, &|_| {
            panic!("404 não espera")
        })
        .unwrap_err();
        assert_eq!(erro.estado_http(), Some(404));
        assert_eq!(transporte.chamadas().len(), 1);
    }

    #[test]
    fn http_get_devolve_o_ultimo_erro_das_tres_tentativas() {
        let reg = RegistroFalso::novo();
        let transporte = TransporteFalso::novo();
        for _ in 0..3 {
            transporte.responder(Resposta::nova(503, "Indisponível", Vec::new(), Vec::new()));
        }
        let pedido = PedidoGet::nova("https://exemplo.com/x", Duration::from_secs(5));
        let erro =
            http_get_com_pausa(&transporte, &HashMap::new(), &reg, &pedido, &|_| {}).unwrap_err();
        assert_eq!(erro.estado_http(), Some(503));
        assert_eq!(transporte.chamadas().len(), 3);
    }

    #[test]
    fn http_get_manda_o_user_agent_do_app_e_o_cabecalho_do_chamador() {
        let reg = RegistroFalso::novo();
        let transporte = TransporteFalso::novo();
        transporte.responder(Resposta::nova(200, "OK", Vec::new(), Vec::new()));
        let extras = [("Accept-Language".to_string(), "pt-BR".to_string())];
        let pedido = PedidoGet {
            url: "https://exemplo.com/x",
            timeout: Duration::from_secs(5),
            dados: None,
            cabecalhos: &extras,
        };
        http_get_com_pausa(&transporte, &HashMap::new(), &reg, &pedido, &|_| {}).unwrap();
        let pedido = &transporte.chamadas()[0];
        let cab = |nome: &str| {
            pedido
                .cabecalhos
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(nome))
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(cab("User-Agent"), Some(super::super::ua().as_str()));
        assert_eq!(cab("Accept-Language"), Some("pt-BR"));
    }

    #[test]
    fn http_get_valida_a_url_antes_de_pedir() {
        let reg = RegistroFalso::novo();
        let transporte = TransporteFalso::novo();
        let pausas = std::cell::RefCell::new(Vec::new());
        let pedido = PedidoGet::nova("http://exemplo.com/x", Duration::from_secs(5));
        let erro = http_get_com_pausa(&transporte, &HashMap::new(), &reg, &pedido, &|d| {
            pausas.borrow_mut().push(d)
        })
        .unwrap_err();
        assert_eq!(
            erro.mensagem(),
            "ValueError: são permitidas somente URLs HTTPS sem credenciais"
        );
        // a URL inválida é tentada 3 vezes, como o `http_get` do Python
        assert!(transporte.chamadas().is_empty());
        assert_eq!(pausas.borrow().len(), 2);
    }
}
