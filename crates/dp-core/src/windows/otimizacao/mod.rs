//! Os 52 ajustes do Windows: catálogo, perfis e as regras puras que decidem o que aparece.
//!
//! O motor que lê o registro e roda os comandos fica em `dp_platform::windows::otimizacao`; aqui
//! estão só os dados e as decisões que não tocam na máquina: a ordem das categorias, o filtro de
//! cada tela, o bloqueio de PC de empresa, a leitura do texto do `powercfg /a` e a comparação do
//! valor lido com o alvo. O catálogo (`catalogo.rs`) é gerado a partir do
//! `driverprecision_otimiza.py` v1.6.1, para o texto e os valores serem os mesmos do original.

pub mod catalogo;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::windows::registro::Raiz;

pub use catalogo::AJUSTES;

// --------------------------------------------------------------------------- dados do catálogo

/// O quanto um ajuste pode incomodar se não combinar com o uso da pessoa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Risco {
    Baixo,
    Medio,
    Alto,
}

impl Risco {
    /// O nome no catálogo e na lista (`baixo`, `médio`, `alto`).
    pub fn nome(self) -> &'static str {
        match self {
            Risco::Baixo => "baixo",
            Risco::Medio => "médio",
            Risco::Alto => "alto",
        }
    }
}

/// A tela em que o ajuste aparece (`jogos` é o padrão do original).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Perfil {
    Jogos,
    Escritorio,
}

impl Perfil {
    pub fn nome(self) -> &'static str {
        match self {
            Perfil::Jogos => "jogos",
            Perfil::Escritorio => "escritorio",
        }
    }
}

/// Como o ajuste é aplicado. Só `Reg` não tem comando (`a.get("tipo")` é `None` no original).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tipo {
    Reg,
    Plano,
    Powercfg,
    Bcd,
    Hiber,
    TodosPlanos,
    Ps,
    MsiGpu,
    Nagle,
    NicPnp,
}

/// O valor que o ajuste grava (`reg`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Valor {
    Dword(u32),
    Texto(&'static str),
}

impl Valor {
    /// O valor no tipo do registro (`DWORD` ou `SZ`).
    pub fn registro(self) -> crate::windows::registro::Valor {
        match self {
            Valor::Dword(v) => crate::windows::registro::Valor::Dword(v),
            Valor::Texto(s) => crate::windows::registro::Valor::Sz(s.to_string()),
        }
    }
}

/// Um valor de registro do catálogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegValor {
    pub raiz: Raiz,
    pub caminho: &'static str,
    pub nome: &'static str,
    pub tipo: &'static str,
    pub valor: Valor,
}

/// Uma configuração do plano de energia (`pc`/`pcs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pc {
    pub sub: &'static str,
    pub setting: &'static str,
    pub ac: i64,
    pub dc: Option<i64>,
}

/// Um ajuste feito pelo PowerShell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ps {
    pub ler: &'static str,
    pub alvo: &'static str,
    /// Outros valores que contam como ativo (`ps.ok`); vazio = só `alvo`.
    pub ok: &'static [&'static str],
    pub gravar: &'static str,
}

/// Uma chave do registro que vai para o backup sem ser alterada (`guardar`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chave {
    pub raiz: Raiz,
    pub caminho: &'static str,
    pub nome: &'static str,
}

/// O que precisa existir na máquina para o ajuste se aplicar (`aplica_se`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requisito {
    Bateria,
    Chrome,
    Firefox,
    Office,
    LibreOffice,
    Hibernacao,
}

impl Requisito {
    /// O texto usado quando o ajuste não se aplica e o catálogo não tem `requisito` próprio.
    pub fn padrao(self) -> &'static str {
        match self {
            Requisito::Bateria => "só para notebook",
            Requisito::Chrome => "o Google Chrome não está instalado",
            Requisito::Firefox => "o Firefox não está instalado",
            Requisito::Office => "o Microsoft Office não está instalado",
            Requisito::LibreOffice => "o LibreOffice não está instalado",
            Requisito::Hibernacao => "este PC não tem hibernação",
        }
    }
}

/// A verificação feita ao aplicar, antes de qualquer alteração (`verifica`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verificacao {
    /// `_hibernacao_pode_religar`: tenta religar; se o Windows não suporta, não aplica.
    Hibernacao,
}

/// Um ajuste do catálogo.
#[derive(Debug, Clone, Copy)]
pub struct Ajuste {
    pub id: &'static str,
    pub cat: &'static str,
    pub nome: &'static str,
    pub risco: Risco,
    pub desc: &'static str,
    pub perfis: &'static [Perfil],
    pub reboot: bool,
    pub seguranca: bool,
    pub recomendado: bool,
    pub tipo: Tipo,
    pub reg: &'static [RegValor],
    pub pc: Option<Pc>,
    pub pcs: &'static [Pc],
    pub ps: Option<Ps>,
    pub guardar: &'static [Chave],
    pub depois: &'static [&'static [&'static str]],
    pub nao_desfaz: Option<&'static str>,
    /// `ti`: `Some(true)`/`Some(false)` fixa; `None` decide pelo tipo e pelas chaves.
    pub ti: Option<bool>,
    pub aplica_se: Option<Requisito>,
    pub requisito: &'static str,
    pub verifica: Option<Verificacao>,
}

impl Ajuste {
    /// Se o ajuste aparece nesta tela (`perfis` já vem com o padrão `jogos`).
    pub fn no_perfil(&self, perfil: Perfil) -> bool {
        self.perfis.contains(&perfil)
    }

    /// O motivo do catálogo quando o requisito não existe, ou o texto padrão.
    pub fn motivo_do_requisito(&self) -> &'static str {
        if self.requisito.is_empty() {
            self.aplica_se
                .map(Requisito::padrao)
                .unwrap_or("não se aplica a este PC")
        } else {
            self.requisito
        }
    }
}

/// O ajuste com este `id`, como o `POR_ID` do original.
pub fn por_id(id: &str) -> Option<&'static Ajuste> {
    AJUSTES.iter().find(|a| a.id == id)
}

/// A categoria cujo ajuste é o primeiro de cada tela (`CAT_ENERGIA` no original).
pub const CAT_ENERGIA: &str = "Tampa, botões e tela";

const ORDEM_JOGOS: &[&str] = &[
    CAT_ENERGIA,
    "Energia e CPU",
    "Placa de vídeo",
    "Agendador multimídia",
    "Rede",
    "Mouse e teclado",
    "Windows",
    "Disco",
    "Segurança x desempenho",
];

const ORDEM_ESCRITORIO: &[&str] = &[
    CAT_ENERGIA,
    "Memória e muitas abas",
    "Navegadores",
    "Excel e Office",
    "Rede",
    "Segurança",
    "Windows",
    "Disco",
    "Mouse e teclado",
];

/// A ordem das categorias de uma tela (`ORDEM_CATS`).
pub fn ordem_cats(perfil: Perfil) -> &'static [&'static str] {
    match perfil {
        Perfil::Jogos => ORDEM_JOGOS,
        Perfil::Escritorio => ORDEM_ESCRITORIO,
    }
}

/// Os ajustes de uma tela, na ordem das categorias dela. `None` = todos, na ordem do catálogo.
pub fn do_perfil(perfil: Option<Perfil>) -> Vec<&'static Ajuste> {
    let Some(perfil) = perfil else {
        return AJUSTES.iter().collect();
    };
    let ordem = ordem_cats(perfil);
    let mut lista: Vec<&'static Ajuste> = AJUSTES.iter().filter(|a| a.no_perfil(perfil)).collect();
    // `sorted` do Python é estável: dentro da mesma categoria vale a ordem do catálogo.
    lista.sort_by_key(|a| {
        ordem
            .iter()
            .position(|c| *c == a.cat)
            .unwrap_or(ordem.len())
    });
    lista
}

// --------------------------------------------------------------------------- PC de empresa

/// O `ambiente()` do original: domínio, Entra ID e Intune/MDM, lidos uma vez.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ambiente {
    pub dominio: bool,
    pub entra: bool,
    pub mdm: bool,
    pub nome_dominio: String,
    pub gerenciado: bool,
    pub descricao: String,
}

/// `bool(x)` do Python: string vazia, zero, `null` e `false` são falsos; o resto é verdadeiro.
fn verdadeiro(v: Option<&Json>) -> bool {
    match v {
        None | Some(Json::Null) => false,
        Some(Json::Bool(b)) => *b,
        Some(Json::Number(n)) => n.as_f64().unwrap_or(0.0) != 0.0,
        Some(Json::String(s)) => !s.is_empty(),
        Some(Json::Array(a)) => !a.is_empty(),
        Some(Json::Object(o)) => !o.is_empty(),
    }
}

/// `str(x)` do Python para os tipos que o JSON do PowerShell pode trazer.
fn texto_python(v: Option<&Json>) -> String {
    match v {
        None | Some(Json::Null) => "None".to_string(),
        Some(Json::Bool(true)) => "True".to_string(),
        Some(Json::Bool(false)) => "False".to_string(),
        Some(Json::String(s)) => s.clone(),
        Some(outro) => outro.to_string(),
    }
}

impl Ambiente {
    /// O ambiente de um PC sem empresa (o `{}` que o original usa quando a leitura falha).
    pub fn nenhum() -> Self {
        Ambiente::default()
    }

    /// Monta o ambiente como o `ambiente()` do Python a partir do JSON do PowerShell.
    /// JSON inválido ou que não é objeto conta como `{}` (o `except Exception` do original).
    pub fn de_json(texto: &str) -> Self {
        let d: Json = serde_json::from_str(texto).unwrap_or(Json::Null);
        let d = d.as_object();
        let campo = |nome: &str| d.and_then(|o| o.get(nome));
        let mut amb = Ambiente {
            dominio: verdadeiro(campo("dominio")),
            entra: verdadeiro(campo("entra")),
            mdm: verdadeiro(campo("mdm")),
            nome_dominio: texto_python(campo("nome_dominio")),
            gerenciado: false,
            descricao: String::new(),
        };
        // `d.get("nome_dominio") or ""`: só o valor falsamente vazio vira "".
        if !verdadeiro(campo("nome_dominio")) {
            amb.nome_dominio.clear();
        }
        let mut partes: Vec<String> = Vec::new();
        if amb.dominio {
            partes.push(format!("domínio {}", amb.nome_dominio));
        }
        if amb.entra {
            partes.push("Entra ID (Azure AD)".to_string());
        }
        if amb.mdm {
            partes.push("Intune/MDM".to_string());
        }
        amb.gerenciado = !partes.is_empty();
        amb.descricao = partes.join(", ");
        amb
    }
}

/// A `PS_AMBIENTE` do original, byte a byte.
pub const PS_AMBIENTE: &str = r#"
$cs=Get-CimInstance Win32_ComputerSystem
$ds=(& "$env:SystemRoot\System32\dsregcmd.exe" /status 2>$null) -join "`n"
$mdm=@(Get-ChildItem HKLM:\SOFTWARE\Microsoft\Enrollments -ErrorAction SilentlyContinue | Where-Object {
  (Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue).ProviderID -eq 'MS DM Server' }).Count -gt 0
[pscustomobject]@{dominio=[bool]$cs.PartOfDomain; nome_dominio=[string]$cs.Domain
  entra=[bool]($ds -match 'AzureAdJoined\s*:\s*YES'); mdm=[bool]$mdm} | ConvertTo-Json -Compress
"#;

/// Áreas que a TI de uma empresa costuma gerenciar: políticas, serviços, segurança, boot e energia.
pub fn controlado_pela_ti(a: &Ajuste) -> bool {
    if let Some(ti) = a.ti {
        return ti;
    }
    if matches!(
        a.tipo,
        Tipo::Ps
            | Tipo::Bcd
            | Tipo::MsiGpu
            | Tipo::Plano
            | Tipo::Powercfg
            | Tipo::Hiber
            | Tipo::TodosPlanos
    ) {
        return true;
    }
    a.reg.iter().any(|r| {
        let p = r.caminho.to_lowercase();
        p.contains("\\policies\\") || p.contains("\\services\\")
    })
}

/// O motivo pelo qual o ajuste não pode ser aplicado neste PC (`""` = pode).
///
/// `existe` responde ao `aplica_se` (o PC tem bateria? o programa está instalado?); é a única
/// parte que toca na máquina.
pub fn bloqueado(a: &Ajuste, ambiente: &Ambiente, existe: impl Fn(Requisito) -> bool) -> String {
    if let Some(req) = a.aplica_se {
        if !existe(req) {
            return a.motivo_do_requisito().to_string();
        }
    }
    if ambiente.gerenciado && controlado_pela_ti(a) {
        return format!(
            "PC gerenciado pela empresa ({}): a TI controla esta configuração",
            ambiente.descricao
        );
    }
    String::new()
}

// --------------------------------------------------------------------------- hibernação (texto do powercfg)

/// "Hibernação" em inglês, português, espanhol, italiano, alemão, francês, polonês, russo e chinês.
const HIBER_PALAVRAS: &[&str] = &[
    "hiberna",
    "ibernazion",
    "ruhezustand",
    "veille prolong",
    "hibernacji",
    "спящий режим",
    "休眠",
];

/// Motivo "só está desligada": religar continua possível.
const HIBER_DESLIGADA: &[&str] = &[
    "has not been enabled",
    "não foi habilitada",
    "não está habilitada",
    "no se ha habilitado",
];

/// O que o Windows diz quando o hardware/hipervisor não deixa religar a hibernação.
const HIBER_NAO_SUPORTADA: &[&str] = &[
    "not supported",
    "não é suportad",
    "não suportad",
    "sem suporte",
    "no se admite",
];

/// O requisito mostrado quando a verificação descobre que não dá para religar.
pub const REQUISITO_HIBER: &str = "este PC não consegue religar a hibernação (firmware/hipervisor): desligar aqui não teria Desfazer";

/// `_INDISPONIVEIS`: onde começa a lista dos estados que não estão disponíveis.
fn inicio_dos_indisponiveis(texto: &str) -> Option<usize> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(
            r"(?i)not\s+available|indispon|n[aã]o est[aã]o dispon|n[oó] est[aá]n dispon|nicht verf",
        )
        .expect("regex do powercfg /a")
    });
    re.find(texto).map(|m| m.start())
}

/// `_sonda_hibernacao`: a hibernação só é suportada se aparecer entre os estados disponíveis (ou se
/// estiver fora só porque alguém a desligou). Na dúvida devolve `true`.
pub fn sonda_hibernacao(codigo: i64, saida: &str) -> bool {
    let inicio = inicio_dos_indisponiveis(saida);
    if codigo != 0 && inicio.is_none() {
        return true; // sem a lista (falhou mesmo): não decidimos nada com isso
    }
    let (disponiveis, indisponiveis) = match inicio {
        Some(i) => (&saida[..i], &saida[i..]),
        None => (saida, ""),
    };
    let disponiveis = disponiveis.to_lowercase();
    if HIBER_PALAVRAS.iter().any(|p| disponiveis.contains(p)) {
        return true;
    }
    let texto = indisponiveis.to_lowercase();
    if HIBER_DESLIGADA.iter().any(|p| texto.contains(p)) {
        return true;
    }
    // citada só como indisponível: o firmware/hipervisor não suporta. Não citada em lugar nenhum:
    // idioma desconhecido, não escondemos o ajuste.
    !HIBER_PALAVRAS.iter().any(|p| texto.contains(p))
}

/// Se a mensagem do `powercfg /hibernate on` diz que o PC não suporta religar.
pub fn hibernacao_nao_suportada(mensagem: &str) -> bool {
    let texto = mensagem.to_lowercase();
    HIBER_NAO_SUPORTADA.iter().any(|p| texto.contains(p))
}

/// `_ps_ativo`: o valor lido conta como ativo?
pub fn ps_ativo(ps: &Ps, valor: Option<&str>) -> bool {
    let Some(valor) = valor else {
        return false;
    };
    let valor = valor.to_lowercase();
    if ps.ok.is_empty() {
        valor == ps.alvo.to_lowercase()
    } else {
        ps.ok.iter().any(|x| x.to_lowercase() == valor)
    }
}

/// `_bcd_restaura`: "yes"/"sim"/"on"/"true" religam; qualquer outro valor vira "no".
pub fn bcd_ligado(valor: &str) -> bool {
    matches!(valor.to_lowercase().as_str(), "yes" | "sim" | "on" | "true")
}

// --------------------------------------------------------------------------- estado e lista

/// O estado de um ajuste como o original o devolve (`ATIVO`, `PADRÃO`, `PARCIAL`, `N/A`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Estado {
    Ativo,
    Padrao,
    Parcial,
    Inaplicavel,
}

impl Estado {
    /// O texto usado na lista e na tela do Windows.
    pub fn codigo(self) -> &'static str {
        match self {
            Estado::Ativo => "ATIVO",
            Estado::Padrao => "PADRÃO",
            Estado::Parcial => "PARCIAL",
            Estado::Inaplicavel => "N/A",
        }
    }

    /// `ATIVO` quando tudo confere, `PARCIAL` quando só parte confere, `PADRÃO` quando nada.
    pub fn de_iguais(iguais: usize, total: usize) -> Estado {
        if iguais == total {
            Estado::Ativo
        } else if iguais > 0 {
            Estado::Parcial
        } else {
            Estado::Padrao
        }
    }
}

/// Um item da lista que a tela mostra (`listar` no original), com os mesmos nomes de campo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLista {
    pub id: String,
    pub nome: String,
    pub cat: String,
    pub risco: String,
    pub estado: String,
    pub desc: String,
    pub reboot: bool,
    pub seguranca: bool,
    pub nosso: bool,
    pub reiniciar: bool,
    pub bloqueado: String,
    pub recomendado: bool,
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_catalogo_tem_52_ajustes_com_ids_unicos_e_campos() {
        assert_eq!(AJUSTES.len(), 52, "o Python v1.6.1 tem 52 ajustes");
        let mut ids: Vec<&str> = AJUSTES.iter().map(|a| a.id).collect();
        ids.sort();
        let total = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), total, "ids repetidos no catálogo");
        for a in AJUSTES {
            assert!(
                matches!(a.risco, Risco::Baixo | Risco::Medio | Risco::Alto),
                "{}",
                a.id
            );
            assert!(!a.desc.is_empty() && !a.cat.is_empty() && !a.nome.is_empty());
            assert!(
                !a.reg.is_empty() || a.tipo != Tipo::Reg,
                "{} não tem reg nem tipo",
                a.id
            );
            for r in a.reg {
                assert_eq!(
                    r.tipo,
                    if matches!(r.valor, Valor::Dword(_)) {
                        "DWORD"
                    } else {
                        "SZ"
                    }
                );
                assert!(matches!(r.tipo, "DWORD" | "SZ"), "{}", a.id);
            }
            assert_eq!(por_id(a.id).map(|x| x.id), Some(a.id));
        }
        assert!(por_id("nao_existe").is_none());
    }

    #[test]
    fn cada_tela_tem_seus_ajustes_na_ordem_das_categorias() {
        let jogos = do_perfil(Some(Perfil::Jogos));
        let escritorio = do_perfil(Some(Perfil::Escritorio));
        assert_eq!(jogos.len(), 34);
        assert_eq!(escritorio.len(), 33);
        let tem = |lista: &[&Ajuste], id: &str| lista.iter().any(|a| a.id == id);
        assert!(tem(&jogos, "plano_max"));
        assert!(!tem(&escritorio, "plano_max"));
        assert!(!tem(&escritorio, "vbs"));
        assert!(!tem(&escritorio, "hibernacao"));
        assert!(tem(&escritorio, "chrome_memoria"));
        assert!(!tem(&jogos, "chrome_memoria"));
        assert!(tem(&jogos, "telemetria") && tem(&escritorio, "telemetria"));

        let cats: Vec<&str> = escritorio.iter().map(|a| a.cat).collect();
        assert_eq!(cats[0], CAT_ENERGIA);
        assert_eq!(
            cats.iter().find(|c| **c != CAT_ENERGIA),
            Some(&"Memória e muitas abas")
        );
        let ordem = ordem_cats(Perfil::Escritorio);
        let mut ordenadas = cats.clone();
        ordenadas.sort_by_key(|c| ordem.iter().position(|x| x == c).unwrap_or(ordem.len()));
        assert_eq!(cats, ordenadas);
        assert_eq!(do_perfil(None).len(), 52);
    }

    #[test]
    fn escritorio_nao_reduz_seguranca_nem_tem_risco_alto() {
        for a in do_perfil(Some(Perfil::Escritorio)) {
            assert!(!a.seguranca, "{}", a.id);
            assert_ne!(a.risco, Risco::Alto, "{}", a.id);
        }
    }

    #[test]
    fn pc_de_empresa_bloqueia_so_o_que_a_ti_controla() {
        let amb = Ambiente::de_json(
            r#"{"dominio":true,"nome_dominio":"EMPRESA","entra":false,"mdm":false}"#,
        );
        assert!(amb.gerenciado);
        assert_eq!(amb.descricao, "domínio EMPRESA");
        let sim = |_: Requisito| true;
        for id in [
            "telemetria",
            "rede_descoberta",
            "unidades_admin",
            "pua",
            "smb1_off",
            "vpn_dns",
            "plano_max",
            "wifi_power",
        ] {
            assert!(
                bloqueado(por_id(id).unwrap(), &amb, sim).contains("empresa"),
                "{id}"
            );
        }
        for id in ["impressora_padrao", "extensoes", "visual", "anuncios"] {
            assert_eq!(bloqueado(por_id(id).unwrap(), &amb, sim), "", "{id}");
        }
    }

    #[test]
    fn ambiente_do_powershell_com_as_regras_do_python() {
        let amb =
            Ambiente::de_json(r#"{"dominio":false,"entra":true,"mdm":true,"nome_dominio":""}"#);
        assert_eq!(amb.descricao, "Entra ID (Azure AD), Intune/MDM");
        assert!(amb.gerenciado);
        // JSON inválido vira "{}"
        assert_eq!(Ambiente::de_json("não é json"), Ambiente::nenhum());
        assert_eq!(Ambiente::de_json("[]"), Ambiente::nenhum());
        // booleano de verdade, como o ConvertTo-Json manda
        assert!(!Ambiente::de_json(r#"{"dominio":false}"#).dominio);
    }

    #[test]
    fn sonda_da_hibernacao_com_as_saidas_reais() {
        let ok = "The following sleep states are available on this system:\n    Standby (S3)\n    Hibernate\n\n\
                  The following sleep states are not available on this system:\n    Standby (S1)\n";
        assert!(sonda_hibernacao(0, ok));
        let sem_vm =
            "The following sleep states are available on this system:\n    Standby (S3)\n\n\
                      The following sleep states are not available on this system:\n    Hibernate\n\
                      \x20       The hypervisor does not support this standby state.\n";
        assert!(!sonda_hibernacao(0, sem_vm));
        let so_desligada =
            "The following sleep states are not available on this system:\n    Hibernate\n\
                            \x20       Hibernation has not been enabled.\n";
        assert!(sonda_hibernacao(0, so_desligada));
        // idioma desconhecido: não esconde o ajuste
        assert!(sonda_hibernacao(
            0,
            "De volgende slaapstanden zijn beschikbaar op dit systeem:\n    Sluimerstand\n"
        ));
        // falhou mesmo, sem lista
        assert!(sonda_hibernacao(1, "acesso negado"));
        assert!(!sonda_hibernacao(
            2,
            "The following sleep states are not available on this system:\n    Hibernate\n\
             \x20       The system firmware does not support hibernation.\n"
        ));
        assert!(hibernacao_nao_suportada(
            "Hibernation failed: The request is not supported."
        ));
        assert!(!hibernacao_nao_suportada(
            "You must run this command as administrator."
        ));
    }

    #[test]
    fn ps_ativo_e_bcd_com_o_comportamento_do_python() {
        let ps = Ps {
            ler: "x",
            alvo: "True",
            ok: &[],
            gravar: "y",
        };
        assert!(ps_ativo(&ps, Some("TRUE")));
        assert!(!ps_ativo(&ps, Some(" true ")));
        assert!(!ps_ativo(&ps, Some("False")));
        assert!(!ps_ativo(&ps, None));
        let ps = Ps {
            ok: &["1", "2"],
            ..ps
        };
        assert!(ps_ativo(&ps, Some("2")) && !ps_ativo(&ps, Some("True")));
        assert!(bcd_ligado("Sim") && bcd_ligado("ON") && !bcd_ligado("no"));
    }

    #[test]
    fn estado_de_iguais() {
        assert_eq!(Estado::de_iguais(3, 3), Estado::Ativo);
        assert_eq!(Estado::de_iguais(1, 3), Estado::Parcial);
        assert_eq!(Estado::de_iguais(0, 3), Estado::Padrao);
        assert_eq!(Estado::Padrao.codigo(), "PADRÃO");
        assert_eq!(Estado::Inaplicavel.codigo(), "N/A");
    }
}
