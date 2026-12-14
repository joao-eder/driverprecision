//! `fnmatch` do Python 3.12.3: o `*`, o `?` e as listas `[abc]` / `[!abc]` / `[a-z]`.
//!
//! O Python traduz o padrão para uma expressão regular (`fnmatch.translate`); aqui o padrão vira
//! uma lista de tokens e o casamento é feito por programação dinâmica. As regras esquisitas são
//! as do `translate`, não as do senso comum: uma faixa invertida (`[b-a]`) é removida, `[a--c]`
//! casa só `c`, um `[` sem fechar é literal e o `[!]` é literal (o `translate` não o vê como
//! lista negada). O módulo é usado pelo casamento dos IDs de driver (`driverprecision_jogos.py`)
//! e pelo `no_proxy` do Windows (`_proxy_bypass_winreg_override`).

/// Um pedaço do padrão.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// `*`: qualquer quantidade de caracteres (inclusive nenhum).
    Estrela,
    /// `?`: exatamente um caractere.
    Qualquer,
    /// Uma lista `[...]`.
    Classe(Classe),
    /// Um caractere literal.
    Literal(char),
}

/// Uma lista de caracteres, possivelmente negada.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Classe {
    negada: bool,
    itens: Vec<Item>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Um(char),
    Faixa(char, char),
}

/// `fnmatchcase(name, pat)`: casa sem mexer na caixa.
pub fn fnmatchcase(nome: &str, padrao: &str) -> bool {
    let tokens = traduzir(padrao);
    let texto: Vec<char> = nome.chars().collect();
    combina(&tokens, &texto)
}

/// `fnmatch(name, pat)` no Windows: `os.path.normcase` (troca `/` por `\` e baixa a caixa) nos
/// dois lados antes do `fnmatchcase`.
pub fn fnmatch(nome: &str, padrao: &str) -> bool {
    fnmatchcase(&normcase(nome), &normcase(padrao))
}

/// `ntpath.normcase`.
fn normcase(s: &str) -> String {
    s.replace('/', "\\").to_lowercase()
}

/// `fnmatch.translate` como tokens.
fn traduzir(padrao: &str) -> Vec<Token> {
    let p: Vec<char> = padrao.chars().collect();
    let n = p.len();
    let mut tokens: Vec<Token> = Vec::new();
    let mut i = 0;
    while i < n {
        let c = p[i];
        i += 1;
        match c {
            '*' => {
                if tokens.last() != Some(&Token::Estrela) {
                    tokens.push(Token::Estrela);
                }
            }
            '?' => tokens.push(Token::Qualquer),
            '[' => {
                let inicio = i;
                let mut j = i;
                if j < n && p[j] == '!' {
                    j += 1;
                }
                if j < n && p[j] == ']' {
                    j += 1;
                }
                while j < n && p[j] != ']' {
                    j += 1;
                }
                if j >= n {
                    // sem `]`: o `[` é literal e o resto é lido normalmente
                    tokens.push(Token::Literal('['));
                    continue;
                }
                let stuff: Vec<char> = p[inicio..j].to_vec();
                i = j + 1;
                tokens.push(token_da_lista(&stuff, &p, inicio, j));
            }
            outro => tokens.push(Token::Literal(outro)),
        }
    }
    tokens
}

/// A lista a partir do `stuff` do `translate` (e dos índices originais, para o algoritmo das
/// faixas). Segue o `translate` linha a linha: o texto entre colchetes é reconstruído com os
/// `\` e `-` escapados, e só então o `!` inicial vira negação. Isso importa quando a remoção
/// das faixas invertidas traz um `!` para a frente (`[c-a!^]` vira `[^^]`, negada).
fn token_da_lista(stuff: &[char], p: &[char], inicio: usize, fim: usize) -> Token {
    if stuff.is_empty() {
        // `(?!)`: nunca casa
        return Token::Classe(Classe {
            negada: false,
            itens: Vec::new(),
        });
    }
    if !stuff.contains(&'-') {
        // sem faixas: o `translate` só escapa `\` e `&~|`; o conjunto casado é o mesmo de cada
        // caractere literal. O `!` inicial é a negação (e o `!` sozinho casa qualquer um).
        let negada = stuff[0] == '!';
        let inicio_conteudo = usize::from(negada);
        let itens = stuff[inicio_conteudo..]
            .iter()
            .map(|&c| Item::Um(c))
            .collect();
        return Token::Classe(Classe { negada, itens });
    }
    // O algoritmo dos `chunks` do `translate` (as faixas são pedaços separados por `-`).
    let mut chunks: Vec<Vec<char>> = Vec::new();
    let mut corte = inicio;
    let mut k = if p[inicio] == '!' {
        inicio + 2
    } else {
        inicio + 1
    };
    while let Some(pos) = (k..fim).find(|&x| p[x] == '-') {
        chunks.push(p[corte..pos].to_vec());
        corte = pos + 1;
        k = pos + 3;
    }
    let chunk: Vec<char> = p[corte..fim].to_vec();
    if !chunk.is_empty() {
        chunks.push(chunk);
    } else if let Some(ultimo) = chunks.last_mut() {
        ultimo.push('-');
    }
    // Faixas vazias/invertidas são removidas (o `for k in range(len(chunks)-1, 0, -1)`).
    let mut kk = chunks.len();
    while kk >= 2 {
        let idx = kk - 1;
        if let (Some(&anterior), Some(&seguinte)) = (chunks[idx - 1].last(), chunks[idx].first()) {
            if anterior > seguinte {
                let mut novo = chunks[idx - 1].clone();
                novo.pop();
                novo.extend_from_slice(&chunks[idx][1..]);
                chunks[idx - 1] = novo;
                chunks.remove(idx);
            }
        }
        kk -= 1;
    }
    // `stuff = '-'.join(s.replace('\\', r'\\').replace('-', r'\-') for s in chunks)`: o `-`
    // entre os pedaços é a marca de faixa; dentro deles é literal.
    let mut bruto: Vec<char> = Vec::new();
    for (posicao, parte) in chunks.iter().enumerate() {
        if posicao > 0 {
            bruto.push('-');
        }
        for &c in parte {
            if c == '\\' || c == '-' {
                bruto.push('\\');
            }
            bruto.push(c);
        }
    }
    if bruto.is_empty() {
        return Token::Classe(Classe {
            negada: false,
            itens: Vec::new(),
        });
    }
    let negada = bruto[0] == '!';
    let inicio_conteudo = usize::from(negada);
    let itens = interpreta_classes(&bruto[inicio_conteudo..]);
    Token::Classe(Classe { negada, itens })
}

/// Um átomo da lista depois de tirar os escapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Atomo {
    Lit(char),
    Hifen,
}

/// Interpreta a lista escapada como o `re` faria: `\x` é o literal `x` e um `-` solto entre dois
/// literais forma a faixa.
fn interpreta_classes(bruto: &[char]) -> Vec<Item> {
    let mut atomos: Vec<Atomo> = Vec::new();
    let mut i = 0;
    while i < bruto.len() {
        if bruto[i] == '\\' && i + 1 < bruto.len() {
            atomos.push(Atomo::Lit(bruto[i + 1]));
            i += 2;
        } else if bruto[i] == '-' {
            atomos.push(Atomo::Hifen);
            i += 1;
        } else {
            atomos.push(Atomo::Lit(bruto[i]));
            i += 1;
        }
    }
    let mut itens = Vec::new();
    let mut q = 0;
    while q < atomos.len() {
        match atomos[q] {
            Atomo::Lit(a) => {
                if q + 2 < atomos.len() && atomos[q + 1] == Atomo::Hifen {
                    if let Atomo::Lit(b) = atomos[q + 2] {
                        itens.push(Item::Faixa(a, b));
                        q += 3;
                        continue;
                    }
                }
                itens.push(Item::Um(a));
                q += 1;
            }
            Atomo::Hifen => {
                itens.push(Item::Um('-'));
                q += 1;
            }
        }
    }
    itens
}

/// O casamento completo (o `\Z` do padrão): o texto inteiro tem que casar.
fn combina(tokens: &[Token], texto: &[char]) -> bool {
    let n = texto.len();
    // dp[j] = os tokens já processados (do fim para o começo) casam com texto[j..]
    let mut dp = vec![false; n + 1];
    dp[n] = true;
    for token in tokens.iter().rev() {
        let mut novo = vec![false; n + 1];
        match token {
            Token::Estrela => {
                let mut algum = false;
                for j in (0..=n).rev() {
                    algum = algum || dp[j];
                    novo[j] = algum;
                }
            }
            _ => {
                for j in 0..n {
                    novo[j] = casa(token, texto[j]) && dp[j + 1];
                }
            }
        }
        dp = novo;
    }
    dp[0]
}

fn casa(token: &Token, c: char) -> bool {
    match token {
        Token::Estrela => true,
        Token::Qualquer => true,
        Token::Literal(x) => *x == c,
        Token::Classe(classe) => {
            let dentro = classe.itens.iter().any(|item| match item {
                Item::Um(x) => *x == c,
                Item::Faixa(a, b) => *a <= c && c <= *b,
            });
            dentro != classe.negada
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn casos_do_python() {
        // vetores conferidos com o Python 3.12.3 (fnmatch.fnmatchcase)
        let casos: &[(&str, &str, bool)] = &[
            ("aa", "*a", true),
            ("ab", "*a", false),
            ("aab", "*a", false),
            ("ba", "*a", true),
            ("aa", "a*a", true),
            ("aaa", "a*a", true),
            ("abc", "*b*", true),
            ("abc", "*?c", true),
            ("abc", "*b", false),
            ("abc", "a*c", true),
            ("[", "[", true),
            ("a", "[!]", false),
            ("[!]", "[!]", true),
            ("]", "[]]", true),
            ("a", "[a-]", true),
            ("-", "[a-]", true),
            ("b", "[a-c]", true),
            ("d", "[!a-c]", true),
            ("\\", "[\\]", true),
            ("-", "[!--]", false),
            ("b", "[a--c]", false),
            ("c", "[a--c]", true),
            ("a", "[^]", false),
            ("^", "[^]", true),
            ("a", "[^a]", true),
            ("&", "[a&]", true),
            ("a/b", "a/b", true),
            ("", "*", true),
            ("abc", "", false),
        ];
        for &(nome, padrao, esperado) in casos {
            assert_eq!(
                fnmatchcase(nome, padrao),
                esperado,
                "fnmatchcase({nome:?}, {padrao:?})"
            );
        }
    }

    #[test]
    fn listas_esquisitas_do_translate() {
        // vetores conferidos com o Python 3.12.3 (fnmatch.fnmatchcase); as faixas invertidas
        // que trazem um `!` para a frente são o caso que o `translate` trata como negação
        let casos: &[(&str, &str, bool)] = &[
            ("[!]", "[!]", true),
            ("]", "[!]", false),
            ("]", "[c-a!^]", true),
            ("^", "[c-a!^]", false),
            ("a", "[c-b!]", true),
            ("-", "[!--]", false),
            ("^", "[!--]", true),
            ("-", "[!-]", false),
            ("a", "[!-]", true),
            ("-", "[!-a]", false),
            ("a", "[!-a]", false),
            ("b", "[!-a]", true),
            ("b", "[a-b-c]", true),
            ("-", "[a-b-c]", true),
            ("c", "[a-b-c]", true),
            ("-", "[--]", true),
            ("a", "[--]", false),
            ("]", "[]]", true),
            ("[]", "[]", true),
            ("^", "[^-]", true),
            ("-", "[^-]", true),
            ("a", "[^-]", false),
            ("^", "[^^]", true),
            ("a", "[^^]", false),
        ];
        for &(nome, padrao, esperado) in casos {
            assert_eq!(
                fnmatchcase(nome, padrao),
                esperado,
                "fnmatchcase({nome:?}, {padrao:?})"
            );
        }
    }

    #[test]
    fn fnmatch_do_windows_baixa_a_caixa_e_troca_barra() {
        assert!(fnmatch("A/B.exe", "a\\b.EXE"));
        assert!(fnmatch("C:\\Pasta\\Arquivo.TXT", "c:/pasta/*.txt"));
        assert!(!fnmatchcase("A/B.exe", "a\\b.EXE"));
    }
}
