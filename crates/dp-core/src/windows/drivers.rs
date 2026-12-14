//! Regras dos drivers do Windows, copiadas do Python 3.12.3 (v1.6.1) e sem nenhum I/O.
//!
//! O que está aqui é a **decisão**: comparar versões, dizer se um Hardware ID identifica a peça ou
//! só o chip, classificar o hardware, reconhecer fabricante de peça e escolher o melhor candidato
//! (`avaliar`). As fontes — Lenovo, Dell, HP, NVIDIA, AMD, Windows Update e Catálogo da Microsoft —
//! baixam e interpretam as respostas na plataforma (`dp-platform`), porque fazem rede e leem
//! PowerShell; elas só preenchem [`Candidato`] e chamam [`avaliar`].
//!
//! A referência é `driverprecision.py` da v1.6.1 e os testes `test_core.py`, `test_nvidia.py` e
//! `test_amd.py`. Onde o Python devolve uma tupla/lista, aqui se usa o tipo equivalente; o
//! comportamento (inclusive os casos esquisitos) é o mesmo.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

// --------------------------------------------------------------------------- tipos

/// De onde veio o pacote. A ordem define o desempate (menor vence).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Origem {
    /// Catálogo do fabricante do PC.
    #[default]
    #[serde(rename = "OEM")]
    Oem,
    /// Site oficial da NVIDIA.
    #[serde(rename = "NV")]
    Nvidia,
    /// Site oficial da AMD.
    #[serde(rename = "AMD")]
    Amd,
    /// Windows Update.
    #[serde(rename = "WU")]
    Wu,
    /// Microsoft Update Catalog.
    #[serde(rename = "CAT")]
    Catalogo,
}

impl Origem {
    /// `PRIORIDADE` do Python: OEM 0; NV/AMD/WU 1; CAT 2.
    pub fn prioridade(self) -> u8 {
        match self {
            Origem::Oem => 0,
            Origem::Nvidia | Origem::Amd | Origem::Wu => 1,
            Origem::Catalogo => 2,
        }
    }

    /// O texto da fonte no relatório (`source` do Python).
    pub fn texto(self) -> &'static str {
        match self {
            Origem::Oem => "OEM",
            Origem::Nvidia => "NV",
            Origem::Amd => "AMD",
            Origem::Wu => "WU",
            Origem::Catalogo => "CAT",
        }
    }
}

/// Quão específico é o ID: a peça/placa (`Exato`), só o chip (`Chip`), o modelo do PC (`Modelo`)
/// ou o fabricante da peça (`Fabricante`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Nivel {
    #[serde(rename = "exato")]
    Exato,
    #[default]
    #[serde(rename = "chip")]
    Chip,
    #[serde(rename = "modelo")]
    Modelo,
    #[serde(rename = "fabricante")]
    Fabricante,
}

/// Tipo de pacote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Tipo {
    #[default]
    #[serde(rename = "driver")]
    Driver,
    #[serde(rename = "firmware")]
    Firmware,
}

/// O estado de um dispositivo no relatório. A ordem é a de exibição (`ORDEM` do Python).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Status {
    #[serde(rename = "SEM DRIVER")]
    SemDriver,
    #[serde(rename = "INSTALAR")]
    Instalar,
    #[serde(rename = "SUBSTITUIR")]
    Substituir,
    #[serde(rename = "ATUALIZAR")]
    Atualizar,
    #[serde(rename = "GENÉRICO")]
    Generico,
    #[serde(rename = "VERIFICAR")]
    Verificar,
    #[default]
    #[serde(rename = "OK")]
    Ok,
}

impl Status {
    /// O texto que o relatório mostra.
    pub fn texto(self) -> &'static str {
        match self {
            Status::SemDriver => "SEM DRIVER",
            Status::Instalar => "INSTALAR",
            Status::Substituir => "SUBSTITUIR",
            Status::Atualizar => "ATUALIZAR",
            Status::Generico => "GENÉRICO",
            Status::Verificar => "VERIFICAR",
            Status::Ok => "OK",
        }
    }
}

/// Quão específico é um Hardware ID (o `especificidade` do Python).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Especificidade {
    Exato,
    Chip,
}

/// Um pacote de driver oferecido por uma fonte.
///
/// Os campos são os do dicionário `c` do Python. Nem toda fonte preenche todos: NVIDIA e AMD, por
/// exemplo, trazem `nv_version`/`amd_version`; o Lenovo usa `sha256`; o Dell, `md5`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Candidato {
    pub cid: String,
    #[serde(rename = "source")]
    pub origem: Origem,
    #[serde(rename = "source_name")]
    pub nome_fonte: String,
    #[serde(rename = "title")]
    pub titulo: String,
    #[serde(rename = "version")]
    pub versao: Option<String>,
    #[serde(rename = "pkg_version")]
    pub versao_pacote: Option<String>,
    #[serde(rename = "version_is_pkg")]
    pub versao_e_do_pacote: bool,
    #[serde(rename = "level")]
    pub nivel: Nivel,
    #[serde(rename = "provider")]
    pub provedor: Option<String>,
    pub data: Option<String>,
    #[serde(rename = "category")]
    pub categoria: Option<String>,
    /// O `classif` do Catálogo (a coluna "Classificação").
    #[serde(rename = "classif")]
    pub classificacao: Option<String>,
    #[serde(rename = "products")]
    pub produtos: Option<String>,
    pub url: Option<String>,
    #[serde(rename = "file")]
    pub arquivo: Option<String>,
    pub sha256: Option<String>,
    pub md5: Option<String>,
    #[serde(rename = "size")]
    pub tamanho: u64,
    pub manual: Option<String>,
    pub pagina: Option<String>,
    pub nv_version: Option<String>,
    pub amd_version: Option<String>,
    /// O `signer` do Python.
    #[serde(rename = "signer")]
    pub assinante: Option<String>,
    #[serde(rename = "model")]
    pub modelo: Option<String>,
    pub uid: Option<String>,
    /// Preenchido por `avaliar` (0, 1 ou 2).
    pub confianca: Option<u8>,
    /// `True` quando o driver do PC é o certo e a versão instalada é a genérica (áudio etc.).
    pub voltar_versao: bool,
    #[serde(rename = "kind")]
    pub tipo: Tipo,
    pub readme: Option<String>,
    #[serde(rename = "extract")]
    pub extrair: Option<String>,
    pub install: Option<String>,
    pub install_rc: Option<String>,
    #[serde(rename = "match_id")]
    pub id_casado: Option<String>,
    pub alvo_id: Option<String>,
    /// Usado pelas entradas "do modelo" (Dell/HP) que não casam Hardware ID: `VERIFICAR`.
    pub status: Option<String>,
    pub note: Option<String>,
}

impl Candidato {
    /// Um candidato com o mínimo obrigatório; o resto fica vazio/`None`.
    pub fn novo(origem: Origem, nome_fonte: impl Into<String>, titulo: impl Into<String>) -> Self {
        Candidato {
            cid: String::new(),
            origem,
            nome_fonte: nome_fonte.into(),
            titulo: titulo.into(),
            versao: None,
            versao_pacote: None,
            versao_e_do_pacote: false,
            nivel: Nivel::Chip,
            provedor: None,
            data: None,
            categoria: None,
            classificacao: None,
            produtos: None,
            url: None,
            arquivo: None,
            sha256: None,
            md5: None,
            tamanho: 0,
            manual: None,
            pagina: None,
            nv_version: None,
            amd_version: None,
            assinante: None,
            modelo: None,
            uid: None,
            confianca: None,
            voltar_versao: false,
            tipo: Tipo::Driver,
            readme: None,
            extrair: None,
            install: None,
            install_rc: None,
            id_casado: None,
            alvo_id: None,
            status: None,
            note: None,
        }
    }
}

/// Um dispositivo (peça) do inventário, com os candidatos que as fontes encontraram.
///
/// Os valores vêm do inventário do Python (`inventario()`); aqui ficam tipados. O `melhor`,
/// `alternativas` e `alt_nova` são **índices** em `candidatos` (o Python usa referências).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Dispositivo {
    pub id: String,
    #[serde(rename = "name")]
    pub nome: String,
    /// A classe do Windows (`cls`): `DISPLAY`, `NET`, `MEDIA`...
    #[serde(rename = "cls")]
    pub classe: String,
    /// O barramento (`bus`), tirado do Hardware ID: `PCI`, `USB`, `ACPI`...
    #[serde(rename = "bus")]
    pub barramento: String,
    pub hwids: Vec<String>,
    /// Os IDs usados no casamento (`mids`): os `hwids` mais os compatíveis com VEN/VID.
    pub mids: Vec<String>,
    pub compat: Vec<String>,
    pub inbox: bool,
    pub sem_driver: bool,
    /// O código de erro do Gerenciador de Dispositivos (0 = nenhum).
    #[serde(rename = "err")]
    pub erro: u32,
    #[serde(rename = "ver")]
    pub versao: Option<String>,
    /// O fabricante que o Windows informa (`mfr`); o mesmo campo do relatório.
    #[serde(rename = "mfr")]
    pub fabricante: String,
    /// A data do driver instalado (`date`, `yyyy-MM-dd`), quando o Windows informa.
    pub data: Option<String>,
    /// O provedor do driver instalado (`provider`).
    #[serde(rename = "provider")]
    pub provedor: Option<String>,
    pub inf: Option<String>,
    pub pc_oem: String,
    pub oem_consultado: bool,
    pub fabricante_peca: String,
    #[serde(rename = "cands")]
    pub candidatos: Vec<Candidato>,
    pub melhor: Option<usize>,
    pub alternativas: Vec<usize>,
    pub instaveis: usize,
    pub status: Status,
    pub motivo: String,
    pub amd_release: Option<String>,
    pub peca_fora_do_catalogo: bool,
    pub alt_nova: Option<usize>,
}

/// O PC: o necessário para as regras (o inventário traz mais).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sistema {
    pub build: u32,
    pub arch: String,
    pub notebook: bool,
    pub model: String,
    pub sku: String,
    /// O fabricante da placa-mãe (`BaseBoard Manufacturer`), usado nos links de PC montado.
    pub bbmfr: String,
    pub bbproduct: String,
    pub display: String,
    pub mfr: String,
    pub serial: String,
}

// --------------------------------------------------------------------------- constantes

/// `PHYS_BUS` do Python.
pub const PHYS_BUS: &[&str] = &[
    "PCI",
    "USB",
    "HDAUDIO",
    "INTELAUDIO",
    "ACPI",
    "HID",
    "SD",
    "UEFI",
    "BTH",
    "USBPRINT",
    "WSDPRINT",
    "BTHLE",
    "BTHLEDEVICE",
    "BTHHFENUM",
    "BTHENUM",
    "DISPLAY",
    "SCSI",
    "NVME",
    "USBSTOR",
    "MEDIA",
];

/// Classes onde um driver genérico (inbox) significa perda de função/desempenho.
pub const CLASSES_CRITICAS: &[&str] = &[
    "DISPLAY",
    "NET",
    "MEDIA",
    "BLUETOOTH",
    "CAMERA",
    "IMAGE",
    "BIOMETRIC",
    "SMARTCARDREADER",
    "SDHOST",
    "SENSOR",
    "MTD",
    "SCSIADAPTER",
];

/// Peças em que o pacote do fabricante do PC é só o driver do fabricante da peça repassado (e
/// atrasado): vale a versão estável mais nova entre os dois.
pub const CLASSES_MAIS_NOVA_DA_PECA: &[&str] = &["NET", "BLUETOOTH", "DISPLAY"];

/// Peças em que o driver genérico do fabricante da peça perde ajustes do modelo e vale voltar para
/// o validado pelo PC (chipset, disco e térmico ficam de fora: trocar para versão mais antiga ali é
/// arriscado).
pub const CLASSES_VALIDADA_PELO_PC: &[&str] = &["MEDIA", "AUDIOENDPOINT"];

/// Um fabricante de peça: nome, IDs de VEN/VID, prefixos de ACPI e o regex do provedor.
struct PecaDef {
    nome: &'static str,
    ids: &'static [&'static str],
    acpi: &'static [&'static str],
    regex: &'static str,
}

/// `FABRICANTES_PECA` do Python, na mesma ordem.
const FABRICANTES_PECA: &[PecaDef] = &[
    PecaDef {
        nome: "Intel",
        ids: &["8086", "8087"],
        acpi: &["INT", "INTC"],
        regex: r"\bintel\b",
    },
    PecaDef {
        nome: "Realtek",
        ids: &["10EC", "0BDA"],
        acpi: &["RTK", "RTL"],
        regex: r"realtek",
    },
    PecaDef {
        nome: "AMD",
        ids: &["1022", "1002"],
        acpi: &["AMDI", "AMD", "ATI"],
        regex: r"advanced micro devices|\bamd\b|\bati\b",
    },
    PecaDef {
        nome: "NVIDIA",
        ids: &["10DE"],
        acpi: &["NVDA"],
        regex: r"nvidia",
    },
    PecaDef {
        nome: "Qualcomm",
        ids: &["168C", "17CB", "0CF3", "1969"],
        acpi: &["QCOM"],
        regex: r"qualcomm|atheros|killer|rivet",
    },
    PecaDef {
        nome: "MediaTek",
        ids: &["14C3", "0E8D", "1814"],
        acpi: &["MTK"],
        regex: r"mediatek|ralink",
    },
    PecaDef {
        nome: "Broadcom",
        ids: &["14E4", "0A5C"],
        acpi: &["BCM"],
        regex: r"broadcom",
    },
    PecaDef {
        nome: "Synaptics",
        ids: &["06CB", "138A", "14F1"],
        acpi: &["SYNA"],
        regex: r"synaptics|conexant|validity",
    },
    PecaDef {
        nome: "ELAN",
        ids: &["04F3"],
        acpi: &["ELAN"],
        regex: r"\belan\b",
    },
    PecaDef {
        nome: "Goodix",
        ids: &["27C6"],
        acpi: &["GDIX"],
        regex: r"goodix",
    },
    PecaDef {
        nome: "Cirrus Logic",
        ids: &["1013"],
        acpi: &["CLSA"],
        regex: r"cirrus",
    },
    PecaDef {
        nome: "ASMedia",
        ids: &["1B21"],
        acpi: &[],
        regex: r"asmedia",
    },
    PecaDef {
        nome: "Renesas",
        ids: &["1912"],
        acpi: &[],
        regex: r"renesas",
    },
    PecaDef {
        nome: "Marvell",
        ids: &["11AB", "1B4B"],
        acpi: &[],
        regex: r"marvell",
    },
    PecaDef {
        nome: "Microsoft",
        ids: &["045E"],
        acpi: &[],
        regex: r"microsoft",
    },
    PecaDef {
        nome: "Logitech",
        ids: &["046D"],
        acpi: &[],
        regex: r"logitech",
    },
    PecaDef {
        nome: "HP",
        ids: &["03F0"],
        acpi: &[],
        regex: r"\bhp\b|hewlett",
    },
    PecaDef {
        nome: "Epson",
        ids: &["04B8"],
        acpi: &[],
        regex: r"epson|seiko",
    },
    PecaDef {
        nome: "Canon",
        ids: &["04A9"],
        acpi: &[],
        regex: r"canon",
    },
    PecaDef {
        nome: "Brother",
        ids: &["04F9"],
        acpi: &[],
        regex: r"brother",
    },
    PecaDef {
        nome: "Samsung",
        ids: &["04E8", "144D"],
        acpi: &[],
        regex: r"samsung",
    },
    PecaDef {
        nome: "Sony",
        ids: &["054C"],
        acpi: &[],
        regex: r"\bsony\b",
    },
    PecaDef {
        nome: "Lenovo",
        ids: &["17EF"],
        acpi: &[],
        regex: r"lenovo",
    },
    PecaDef {
        nome: "Dell",
        ids: &["413C"],
        acpi: &[],
        regex: r"\bdell\b",
    },
    PecaDef {
        nome: "Apple",
        ids: &["05AC"],
        acpi: &[],
        regex: r"\bapple\b",
    },
    PecaDef {
        nome: "Google",
        ids: &["18D1"],
        acpi: &[],
        regex: r"google",
    },
    PecaDef {
        nome: "Razer",
        ids: &["1532"],
        acpi: &[],
        regex: r"razer",
    },
    PecaDef {
        nome: "Corsair",
        ids: &["1B1C", "0FD9"],
        acpi: &[],
        regex: r"corsair|elgato",
    },
    PecaDef {
        nome: "SteelSeries",
        ids: &["1038"],
        acpi: &[],
        regex: r"steelseries",
    },
    PecaDef {
        nome: "Wacom",
        ids: &["056A"],
        acpi: &[],
        regex: r"wacom",
    },
    PecaDef {
        nome: "Xerox",
        ids: &["0924"],
        acpi: &[],
        regex: r"xerox",
    },
    PecaDef {
        nome: "Lexmark",
        ids: &["043D"],
        acpi: &[],
        regex: r"lexmark",
    },
    PecaDef {
        nome: "Ricoh",
        ids: &["05CA"],
        acpi: &[],
        regex: r"ricoh",
    },
    PecaDef {
        nome: "Kyocera",
        ids: &["0482"],
        acpi: &[],
        regex: r"kyocera",
    },
    PecaDef {
        nome: "Zebra",
        ids: &["0A5F"],
        acpi: &[],
        regex: r"zebra",
    },
    PecaDef {
        nome: "DisplayLink",
        ids: &["17E9"],
        acpi: &[],
        regex: r"displaylink|synaptics",
    },
    PecaDef {
        nome: "ASIX",
        ids: &["0B95"],
        acpi: &[],
        regex: r"\basix\b",
    },
    PecaDef {
        nome: "Silicon Labs",
        ids: &["10C4"],
        acpi: &[],
        regex: r"silicon lab",
    },
    PecaDef {
        nome: "FTDI",
        ids: &["0403"],
        acpi: &[],
        regex: r"ftdi|future technology",
    },
    PecaDef {
        nome: "Prolific",
        ids: &["067B"],
        acpi: &[],
        regex: r"prolific",
    },
    PecaDef {
        nome: "WCH",
        ids: &["1A86"],
        acpi: &[],
        regex: r"\bwch\b|qinheng",
    },
    PecaDef {
        nome: "Thrustmaster",
        ids: &["044F"],
        acpi: &[],
        regex: r"thrustmaster|guillemot",
    },
    PecaDef {
        nome: "Fanatec",
        ids: &["0EB7"],
        acpi: &[],
        regex: r"fanatec|endor",
    },
    PecaDef {
        nome: "8BitDo",
        ids: &["2DC8"],
        acpi: &[],
        regex: r"8bitdo",
    },
    PecaDef {
        nome: "Huawei",
        ids: &["12D1"],
        acpi: &[],
        regex: r"huawei",
    },
    PecaDef {
        nome: "Xiaomi",
        ids: &["2717"],
        acpi: &[],
        regex: r"xiaomi",
    },
    PecaDef {
        nome: "Motorola",
        ids: &["22B8"],
        acpi: &[],
        regex: r"motorola",
    },
    PecaDef {
        nome: "Garmin",
        ids: &["091E"],
        acpi: &[],
        regex: r"garmin",
    },
    PecaDef {
        nome: "SanDisk",
        ids: &["0781"],
        acpi: &[],
        regex: r"sandisk|western digital",
    },
    PecaDef {
        nome: "ASUS",
        ids: &["0B05", "1043"],
        acpi: &["ASUS", "ATK"],
        regex: r"asus",
    },
    PecaDef {
        nome: "Acer",
        ids: &["0502", "1025"],
        acpi: &[],
        regex: r"\bacer\b",
    },
    PecaDef {
        nome: "MSI",
        ids: &["1462", "0DB0"],
        acpi: &["MSI"],
        regex: r"micro-star|\bmsi\b",
    },
    PecaDef {
        nome: "Gigabyte",
        ids: &["1458"],
        acpi: &[],
        regex: r"gigabyte",
    },
    PecaDef {
        nome: "Kingston",
        ids: &["0951"],
        acpi: &[],
        regex: r"kingston",
    },
    PecaDef {
        nome: "JMicron",
        ids: &["152D"],
        acpi: &[],
        regex: r"jmicron",
    },
    PecaDef {
        nome: "Genesys Logic",
        ids: &["05E3"],
        acpi: &[],
        regex: r"genesys",
    },
];

/// Como cada fabricante de PC assina pacotes que ele mesmo publica no Windows Update/Catálogo.
const PROVEDOR_OEM: &[(&str, &str)] = &[
    ("lenovo", r"lenovo"),
    ("dell", r"\bdell\b|alienware"),
    ("hp", r"\bhp\b|hewlett"),
    ("asus", r"asus"),
    ("acer", r"\bacer\b"),
    ("msi", r"micro-star|\bmsi\b"),
    ("gigabyte", r"gigabyte"),
    ("samsung", r"samsung"),
    ("microsoft", r"microsoft"),
    ("avell", r"avell"),
    ("positivo", r"positivo"),
];

/// O fabricante da peça (nome e regex do provedor).
#[derive(Debug, Clone, Copy)]
pub struct Peca {
    pub nome: &'static str,
    pub regex: &'static str,
}

// --------------------------------------------------------------------------- versões

fn re_num() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[0-9]+").expect("regex de números"))
}

/// `vtuple`: os até quatro primeiros números da versão, sem zeros à direita (mas mantendo um).
///
/// O `\d` do Python é Unicode; aqui ficam só os dígitos ASCII porque nenhuma fonte real produz
/// versão com outro dígito (registrado como diferença aceita).
pub fn vtuple(v: Option<&str>) -> Vec<i64> {
    let Some(v) = v else {
        return Vec::new();
    };
    if v.is_empty() {
        return Vec::new();
    }
    let mut nums: Vec<i64> = re_num()
        .find_iter(v)
        .take(4)
        .filter_map(|m| m.as_str().parse::<i64>().ok())
        .collect();
    while nums.len() > 1 && nums.last() == Some(&0) {
        nums.pop();
    }
    nums
}

/// `vcmp`: compara duas versões como o Python; `None` se alguma não tem número.
pub fn vcmp(a: Option<&str>, b: Option<&str>) -> Option<i32> {
    let ta = vtuple(a);
    let tb = vtuple(b);
    if ta.is_empty() || tb.is_empty() {
        return None;
    }
    let n = ta.len().max(tb.len());
    let mut maior = false;
    let mut menor = false;
    for i in 0..n {
        let x = ta.get(i).copied().unwrap_or(0);
        let y = tb.get(i).copied().unwrap_or(0);
        if x > y {
            maior = true;
            break;
        }
        if x < y {
            menor = true;
            break;
        }
    }
    Some(if maior {
        1
    } else if menor {
        -1
    } else {
        0
    })
}

/// `limpa_ver`: normaliza versões de catálogo.
///
/// `'a^b'` (faixa Lenovo) vira `a`; `'x/y/z'` escolhe a parte da mesma família (mesmo primeiro
/// número) da versão instalada.
pub fn limpa_ver(v: Option<&str>, instalada: Option<&str>) -> String {
    let Some(v) = v else {
        return String::new();
    };
    if v.is_empty() {
        return String::new();
    }
    let partes: Vec<String> = v
        .split(['/', ',', ';'])
        .filter(|p| !p.trim().is_empty())
        .map(|p| p.split('^').next().unwrap_or("").trim().to_string())
        .filter(|p| !vtuple(Some(p)).is_empty())
        .collect();
    if partes.is_empty() {
        return v.to_string();
    }
    let ti = vtuple(instalada);
    if !ti.is_empty() {
        for p in &partes {
            if vtuple(Some(p)).first() == ti.first() {
                return p.clone();
            }
        }
    }
    partes[0].clone()
}

/// `nv_de_windows`: versão do Windows (`32.0.15.6636`) para a da NVIDIA (`566.36`).
///
/// Se já estiver no formato da NVIDIA, devolve igual.
pub fn nv_de_windows(v: Option<&str>) -> String {
    let Some(v) = v else {
        return String::new();
    };
    let p: Vec<&str> = re_num().find_iter(v).map(|m| m.as_str()).collect();
    if p.len() == 2 {
        return format!("{}.{}", p[0].parse::<i64>().unwrap_or(0), p[1]);
    }
    if p.len() < 4 {
        return v.to_string();
    }
    let mut dig = String::new();
    dig.push_str(
        p[2].chars()
            .last()
            .map(|c| c.to_string())
            .unwrap_or_default()
            .as_str(),
    );
    dig.push_str(&format!("{:0>4}", p[3]));
    let corte = dig.len().min(3);
    let (a, b) = dig.split_at(corte);
    format!("{}.{}", a.parse::<i64>().unwrap_or(0), b)
}

/// `windows_de_nv`: `566.36` para `32.0.15.6636` (o prefixo não muda a comparação).
pub fn windows_de_nv(nv: &str, prefixo: &str) -> String {
    let mut partes = nv.split('.');
    let a = partes.next().unwrap_or("");
    let b = partes.next().unwrap_or("0");
    let mut dig = format!("{a:0>3}");
    let bb: String = format!("{b:0>2}").chars().take(2).collect();
    dig.push_str(&bb);
    let mut chars = dig.chars();
    let primeiro = chars.next().unwrap_or('0');
    let resto: String = chars.collect();
    format!("{prefixo}.1{primeiro}.{resto}")
}

/// `_amd_num`: a versão da AMD antes do `-`.
pub fn amd_num(v: Option<&str>) -> Vec<i64> {
    vtuple(Some(v.unwrap_or("").split('-').next().unwrap_or("")))
}

// --------------------------------------------------------------------------- especificidade e classes

/// `especificidade`: `Exato` quando o ID identifica o produto/placa; `Chip` quando só o chip.
pub fn especificidade(hwid: &str) -> Especificidade {
    let u = hwid.to_ascii_uppercase();
    if u.starts_with("PCI\\") || u.starts_with("HDAUDIO\\") || u.starts_with("INTELAUDIO\\") {
        return if u.contains("SUBSYS_") {
            Especificidade::Exato
        } else {
            Especificidade::Chip
        };
    }
    if u.starts_with("USB\\") || u.starts_with("HID\\") || u.starts_with("BTH") {
        return if (u.contains("VID_") && u.contains("PID_"))
            || (u.contains("VEN_") && u.contains("DEV_"))
        {
            Especificidade::Exato
        } else {
            Especificidade::Chip
        };
    }
    if u.starts_with("ACPI\\") {
        return if u.starts_with("ACPI\\PNP") || u.starts_with("ACPI\\ACPI") {
            Especificidade::Chip
        } else {
            Especificidade::Exato
        };
    }
    Especificidade::Chip
}

/// `especificidade_pacote`: como o fabricante do PC listou o ID (o casamento com o aparelho sempre
/// devolve o ID longo).
pub fn especificidade_pacote(pkg_id: &str) -> Especificidade {
    let mut u = pkg_id.trim().to_ascii_uppercase();
    u = u.trim_end_matches('*').to_string();
    if !u.contains('\\') {
        u = if u.contains("VID_") {
            format!("USB\\{u}")
        } else {
            format!("PCI\\{u}")
        };
    }
    especificidade(&u)
}

fn regexes(prefixo: &str, padroes: &[&'static str]) -> Vec<Regex> {
    padroes
        .iter()
        .map(|p| Regex::new(&format!("(?i)^{prefixo}{p}")).expect("regex de classe"))
        .collect()
}

fn class_driver_ok() -> &'static Vec<Regex> {
    static RE: OnceLock<Vec<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        regexes(
            "",
            &[
                r"USB\\CLASS_",
                r"USB\\COMPOSITE",
                r"USB\\ROOT_HUB",
                r"HID\\",
                r"HID_DEVICE",
                r"PCI\\CC_06",
                r"PCI\\CC_0C03",
                r"PCI\\CC_0108",
                r"PCI\\CC_0106",
                r"PCI\\CC_0500",
                r"ACPI\\(VEN_)?PNP",
                r"ACPI\\(VEN_)?ACPI",
                r"\*PNP",
                r"ACPI\\(VEN_MSFT|MSFT)",
                r"ACPI\\(FIXEDBUTTON|THERMALZONE|GENUINEINTEL|AUTHENTICAMD)",
                r"ACPI\\VEN_(GENUINEINTEL|AUTHENTICAMD)",
                r"SCSI\\DISK",
                r"USBSTOR\\",
                r"DISPLAY\\",
                r"MONITOR\\",
            ],
        )
    })
}

/// `driver_de_classe`: o driver de classe do Windows é o correto para este tipo de dispositivo.
pub fn driver_de_classe(d: &Dispositivo) -> bool {
    class_driver_ok().iter().any(|rx| {
        d.hwids
            .iter()
            .chain(d.compat.iter())
            .any(|i| rx.is_match(i))
    })
}

fn classes_por_id() -> &'static Vec<(Regex, &'static str)> {
    static RE: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    RE.get_or_init(|| {
        let defs: &[(&str, &str)] = &[
            (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_E0", "BLUETOOTH"),
            (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_0E", "CAMERA"),
            (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_07", "PRINTER"),
            (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_01", "MEDIA"),
            (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_03", "HIDCLASS"),
            (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_02", "NET"),
            (r"PCI\\.*CC_02", "NET"),
            (r"PCI\\.*CC_03", "DISPLAY"),
            (r"PCI\\.*CC_040[13]", "MEDIA"),
            (r"PCI\\.*CC_01", "SCSIADAPTER"),
            (r"HDAUDIO\\", "MEDIA"),
        ];
        defs.iter()
            .map(|(p, c)| {
                (
                    Regex::new(&format!("(?i)^{p}")).expect("regex de classe"),
                    *c,
                )
            })
            .collect()
    })
}

/// `classe_pelos_ids`: a classe pelos Hardware IDs (vazio quando não reconhece).
pub fn classe_pelos_ids(ids: &[String]) -> &'static str {
    for (rx, cls) in classes_por_id() {
        if ids.iter().any(|i| rx.is_match(i)) {
            return cls;
        }
    }
    ""
}

/// O nome de exibição da classe (`NOME_CLASSE`; `"esta peça"` quando não há).
pub fn nome_classe(classe: &str) -> &'static str {
    match classe {
        "BLUETOOTH" => "Bluetooth",
        "CAMERA" => "Câmera",
        "PRINTER" => "Impressora",
        "MEDIA" => "Áudio",
        "HIDCLASS" => "Dispositivo de entrada",
        "NET" => "Placa de rede",
        "DISPLAY" => "Placa de vídeo",
        "SCSIADAPTER" => "Controlador de disco",
        _ => "esta peça",
    }
}

/// `win_major`: 11 para build 22000 ou maior; 10 caso contrário.
pub fn win_major(sysinfo: &Sistema) -> u8 {
    if sysinfo.build >= 22000 {
        11
    } else {
        10
    }
}

/// `x64`: a arquitetura é AMD64/X64.
pub fn x64(sysinfo: &Sistema) -> bool {
    matches!(sysinfo.arch.to_ascii_uppercase().as_str(), "AMD64" | "X64")
}

/// `fabricante`: a chave do fabricante do PC (a mesma de `CATALOGOS_OEM` e de `PROVEDOR_OEM`).
/// Vazio quando não é um fabricante reconhecido (PC montado).
pub fn fabricante(sysinfo: &Sistema) -> &'static str {
    let m = sysinfo.mfr.to_uppercase();
    if m.contains("LENOVO") {
        return "lenovo";
    }
    if m.contains("DELL") || m.contains("ALIENWARE") {
        return "dell";
    }
    if m.starts_with("HP") || m.contains("HEWLETT") {
        return "hp";
    }
    for (chave, padrao) in [
        ("asus", r"ASUS"),
        ("acer", r"ACER"),
        ("msi", r"MICRO-STAR|\bMSI\b"),
        ("gigabyte", r"GIGABYTE"),
        ("samsung", r"SAMSUNG"),
        ("microsoft", r"MICROSOFT CORPORATION"),
        ("avell", r"AVELL"),
        ("positivo", r"POSITIVO"),
    ] {
        if Regex::new(padrao)
            .expect("regex de fabricante")
            .is_match(&m)
        {
            return chave;
        }
    }
    ""
}

/// `urllib.parse.quote(s)` com o `safe='/'` padrão: só os bytes seguros ficam como estão.
fn quote(s: &str) -> String {
    let mut saida = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'~' | b'/') {
            saida.push(b as char);
        } else {
            saida.push('%');
            saida.push_str(&format!("{b:02X}"));
        }
    }
    saida
}

/// `links_oem`: o link de suporte do fabricante (ou a busca da placa-mãe, num PC montado).
pub fn links_oem(sysinfo: &Sistema) -> Vec<(String, String)> {
    let f = fabricante(sysinfo);
    let mut links = Vec::new();
    match f {
        "lenovo" => {
            let modelo: String = sysinfo.model.chars().take(4).collect();
            links.push((
                "Suporte Lenovo do modelo".to_string(),
                format!("https://pcsupport.lenovo.com/products/{modelo}/downloads"),
            ));
        }
        "dell" => {
            links.push((
                "Suporte Dell (pela etiqueta)".to_string(),
                format!(
                    "https://www.dell.com/support/home/product-support/servicetag/{}/drivers",
                    quote(sysinfo.serial.trim())
                ),
            ));
        }
        "hp" => links.push((
            "Suporte HP".to_string(),
            "https://support.hp.com/drivers".to_string(),
        )),
        _ => {
            let bb = format!("{} {}", sysinfo.bbmfr, sysinfo.bbproduct)
                .trim()
                .to_string();
            if !bb.is_empty() {
                links.push((
                    format!("Placa-mãe: {bb} (busque no site do fabricante da placa)"),
                    format!(
                        "https://www.google.com/search?q={}",
                        quote(&format!("{bb} drivers support"))
                    ),
                ));
            }
        }
    }
    links
}

// --------------------------------------------------------------------------- fabricante e estabilidade

fn re_ven() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?:\\|&)(?:VEN|VID)_([0-9A-F]{4})").expect("regex de VEN/VID"))
}

fn re_acpi() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // `re.match` no Python: sempre no começo do ID.
    RE.get_or_init(|| Regex::new(r"^ACPI\\(?:VEN_)?([A-Z]{3,4})").expect("regex de ACPI"))
}

/// `fabricante_peca`: quem fabricou o chip desta peça, pelos Hardware IDs.
///
/// Devolve o nome e o regex do provedor. Como no Python, o primeiro Hardware ID que casa o padrão
/// encerra a busca: se o VEN/VID é desconhecido, devolve `None` (não tenta o próximo ID).
pub fn fabricante_peca(d: &Dispositivo) -> Option<Peca> {
    let defs: &'static [PecaDef] = FABRICANTES_PECA;
    for h in &d.hwids {
        if let Some(m) = re_ven().captures(h) {
            let id = m.get(1).map(|x| x.as_str()).unwrap_or("");
            return defs
                .iter()
                .find(|p| p.ids.contains(&id))
                .map(PecaDef::nome_regex);
        }
        if let Some(m) = re_acpi().captures(h) {
            let id = m.get(1).map(|x| x.as_str()).unwrap_or("");
            return defs
                .iter()
                .find(|p| p.acpi.iter().any(|a| id.starts_with(a)))
                .map(PecaDef::nome_regex);
        }
    }
    None
}

impl PecaDef {
    fn nome_regex(&self) -> Peca {
        Peca {
            nome: self.nome,
            regex: self.regex,
        }
    }
}

fn provedor_oem(pc_oem: &str) -> &'static str {
    PROVEDOR_OEM
        .iter()
        .find(|(k, _)| *k == pc_oem)
        .map(|(_, rx)| *rx)
        .unwrap_or("$^")
}

fn re_nao_estavel() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(beta|alpha|preview|pre-?release|insider|early access|release candidate|rc\d*|eap)\b",
        )
        .expect("regex de versão instável")
    })
}

/// `estavel`: só versões finais (nada de beta, alpha, preview, insider ou release candidate).
pub fn estavel(c: &Candidato) -> bool {
    let partes = [
        c.titulo.as_str(),
        c.versao_pacote.as_deref().unwrap_or(""),
        c.versao.as_deref().unwrap_or(""),
        c.categoria.as_deref().unwrap_or(""),
        c.produtos.as_deref().unwrap_or(""),
        c.classificacao.as_deref().unwrap_or(""),
    ];
    !re_nao_estavel().is_match(&partes.join(" "))
}

fn nivel_confianca(c: &Candidato, peca: Option<Peca>, pc_oem: &str) -> Option<u8> {
    static RE_MS: OnceLock<Regex> = OnceLock::new();
    let re_ms = RE_MS
        .get_or_init(|| Regex::new(r"(?i)^microsoft( corporation)?$").expect("regex da Microsoft"));
    if c.origem == Origem::Oem {
        return Some(if c.nivel == Nivel::Exato { 0 } else { 2 });
    }
    let prov = c.provedor.as_deref().unwrap_or("");
    if re_ms.is_match(prov.trim()) && !peca.is_some_and(|p| p.nome == "Microsoft") {
        return None;
    }
    // Fabricante do chip desconhecido: vale a regra antiga (o ID exato das fontes), com confiança 1.
    let Some(peca) = peca else {
        return Some(1);
    };
    let rx = Regex::new(&format!("(?i){}", peca.regex)).ok()?;
    if rx.is_match(prov) {
        return Some(1);
    }
    if !pc_oem.is_empty() {
        let rx = Regex::new(&format!("(?i){}", provedor_oem(pc_oem))).ok()?;
        if rx.is_match(prov) {
            return Some(2);
        }
    }
    None
}

// --------------------------------------------------------------------------- NVIDIA e AMD (regras puras)

fn re_geforce() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)geforce|titan").expect("regex de série NVIDIA"))
}

fn re_max_q() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\bwith max-q design\b|\bmax-q\b").expect("regex de Max-Q"))
}

fn re_espacos() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").expect("regex de espaços"))
}

/// `_nv_norm`: o nome do produto sem marca, `(R)`, `(TM)`, `Max-Q` e espaços repetidos.
pub fn nv_norm(nome: &str) -> String {
    let mut n = nome.to_lowercase();
    for marca in ["(r)", "(tm)", "®", "™", "nvidia"] {
        n = n.replace(marca, " ");
    }
    n = re_max_q().replace_all(&n, " ").to_string();
    re_espacos().replace_all(&n, " ").trim().to_string()
}

/// `nv_produto`: acha `(psid, pfid, nome do produto)` na lista oficial da NVIDIA.
///
/// `series` é a lista de séries (nome, psid) e `produtos` devolve a lista (nome, pfid) de uma
/// série. A preferência é pela série do tipo do PC (notebook ou desktop).
pub fn nv_produto(
    nome: &str,
    notebook: bool,
    series: &[(String, String)],
    mut produtos: impl FnMut(&str) -> Vec<(String, String)>,
) -> Option<(String, String, String)> {
    let alvo = nv_norm(nome);
    let mut alvos = vec![alvo.clone()];
    if notebook && !alvo.contains("laptop") {
        alvos.push(format!("{alvo} laptop gpu"));
    }
    if alvo.contains("laptop gpu") {
        alvos.push(alvo.replace(" laptop gpu", ""));
    }
    let mut ordenadas: Vec<&(String, String)> = series
        .iter()
        .filter(|(n, _)| re_geforce().is_match(n))
        .collect();
    ordenadas.sort_by_key(|(n, _)| n.to_lowercase().contains("notebook") != notebook);
    for (_, psid) in ordenadas {
        for (nome_prod, pfid) in produtos(psid) {
            if alvos.iter().any(|a| *a == nv_norm(&nome_prod)) {
                return Some((psid.clone(), pfid, nome_prod));
            }
        }
    }
    None
}

fn re_nv() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\\VEN_10DE&").expect("regex de VEN_10DE"))
}

fn re_amd() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\\VEN_1002&").expect("regex de VEN_1002"))
}

fn re_amd_sku() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"VEN_1002&DEV_([0-9A-F]{4}).*&REV_([0-9A-F]{2})").expect("regex de SKU AMD")
    })
}

/// `eh_nvidia`: a classe é DISPLAY e há um `VEN_10DE` nos Hardware IDs.
pub fn eh_nvidia(d: &Dispositivo) -> bool {
    d.classe == "DISPLAY" && d.hwids.iter().any(|h| re_nv().is_match(h))
}

/// `eh_amd_video`: a classe é DISPLAY e há um `VEN_1002` nos Hardware IDs.
pub fn eh_amd_video(d: &Dispositivo) -> bool {
    d.classe == "DISPLAY" && d.hwids.iter().any(|h| re_amd().is_match(h))
}

/// `amd_sku`: `'1636-C7'` a partir de `PCI\VEN_1002&DEV_1636&...&REV_C7`.
pub fn amd_sku(d: &Dispositivo) -> String {
    for h in &d.hwids {
        if let Some(m) = re_amd_sku().captures(h) {
            return format!(
                "{}-{}",
                m.get(1).map(|x| x.as_str()).unwrap_or(""),
                m.get(2).map(|x| x.as_str()).unwrap_or("")
            );
        }
    }
    String::new()
}

// --------------------------------------------------------------------------- avaliação

/// O `str()` do Python para um campo opcional: `None` vira o texto "None".
fn texto_python(v: Option<&String>) -> String {
    v.cloned().unwrap_or_else(|| "None".to_string())
}

fn avaliar_firmware(d: &mut Dispositivo) {
    for c in &mut d.candidatos {
        c.tipo = Tipo::Firmware;
    }
    d.melhor = None;
    d.alternativas = (0..d.candidatos.len()).collect();
    d.instaveis = 0;
    d.status = Status::Ok;
    d.motivo = "firmware/BIOS: o programa não verifica nem instala; veja a versão na Saúde do PC"
        .to_string();
}

/// `eh_firmware`: UEFI, classe FIRMWARE ou um candidato com "firmware" no título/categoria.
pub fn eh_firmware(d: &Dispositivo) -> bool {
    if d.barramento == "UEFI" || d.classe == "FIRMWARE" {
        return true;
    }
    let re = Regex::new(r"(?i)\bfirmware\b").expect("regex de firmware");
    d.candidatos.iter().any(|c| {
        c.origem != Origem::Oem
            && re.is_match(&format!(
                "{} {}",
                c.categoria.as_deref().unwrap_or(""),
                c.titulo
            ))
    })
}

/// `_formato_comparavel`: para NVIDIA, compara pelo número da NVIDIA (566.36), não pelo prefixo do
/// Windows (31.0/32.0), que muda com o WDDM.
fn versao_formatada(d: &Dispositivo, v: Option<&str>) -> Option<String> {
    if eh_nvidia(d) {
        Some(nv_de_windows(v))
    } else {
        v.map(str::to_string)
    }
}

/// `avaliar`: escolhe o melhor candidato e define o status e o motivo.
pub fn avaliar(d: &mut Dispositivo) {
    if eh_firmware(d) {
        avaliar_firmware(d);
        return;
    }
    // O site da AMD tem Adrenalin estável mais novo e a placa está na lista oficial dele: ele é o
    // escolhido, e o programa manda abrir o site (a AMD não entrega o instalador por download
    // direto).
    if let Some(i) = d.candidatos.iter().position(|c| c.origem == Origem::Amd) {
        let rel = d.amd_release.clone().unwrap_or_default();
        let versao = d.candidatos[i].versao.clone();
        if !rel.is_empty() && amd_num(versao.as_deref()) > amd_num(Some(&rel)) {
            // O f-string do Python imprime `None` quando o campo não existe; é o mesmo texto.
            let amd_version = texto_python(d.candidatos[i].amd_version.as_ref());
            let versao_txt = texto_python(d.candidatos[i].versao.as_ref());
            d.melhor = Some(i);
            d.alternativas = (0..d.candidatos.len()).filter(|&j| j != i).collect();
            d.instaveis = 0;
            d.fabricante_peca = "AMD".to_string();
            d.status = Status::Atualizar;
            d.motivo = format!(
                "Adrenalin instalado {} → {} ({}) disponível no site da AMD; baixe e instale pela página oficial (botão 'Abrir site da AMD')",
                rel.split('-').next().unwrap_or(""),
                amd_version,
                versao_txt
            );
            d.alt_nova = None;
            return;
        }
        d.candidatos.retain(|x| x.origem != Origem::Amd);
    }

    let peca = fabricante_peca(d);
    d.fabricante_peca = peca
        .as_ref()
        .map(|p| p.nome.to_string())
        .unwrap_or_default();
    let pc_oem = d.pc_oem.clone();
    let mut validos: Vec<usize> = Vec::new();
    let mut atribuir: Vec<(usize, u8)> = Vec::new();
    d.instaveis = 0;
    for i in 0..d.candidatos.len() {
        let c = &d.candidatos[i];
        if c.origem == Origem::Catalogo && c.nivel != Nivel::Exato {
            continue;
        }
        if !estavel(c) {
            d.instaveis += 1;
            continue;
        }
        let mut n = nivel_confianca(c, peca, &pc_oem);
        if n == Some(0) && CLASSES_MAIS_NOVA_DA_PECA.contains(&d.classe.as_str()) {
            n = Some(1);
        }
        if let Some(n) = n {
            atribuir.push((i, n));
            validos.push(i);
        }
    }
    for (i, n) in atribuir {
        d.candidatos[i].confianca = Some(n);
    }

    let nv = eh_nvidia(d);
    let chave = |c: &Candidato| -> (u8, bool, Vec<i64>, u8) {
        let v = if nv {
            Some(nv_de_windows(c.versao.as_deref()))
        } else {
            c.versao.clone()
        };
        let t = vtuple(v.as_deref());
        (
            c.confianca.unwrap_or(u8::MAX),
            t.is_empty(),
            t.iter().map(|x| -x).collect(),
            c.origem.prioridade(),
        )
    };
    validos.sort_by(|&a, &b| chave(&d.candidatos[a]).cmp(&chave(&d.candidatos[b])));

    d.melhor = validos.first().copied();
    d.peca_fora_do_catalogo = peca.is_some()
        && !pc_oem.is_empty()
        && d.oem_consultado
        && matches!(d.barramento.as_str(), "PCI" | "USB" | "HDAUDIO" | "BTH")
        && !d
            .candidatos
            .iter()
            .any(|c| c.origem == Origem::Oem && c.nivel == Nivel::Exato);
    d.alternativas = (0..d.candidatos.len())
        .filter(|&i| Some(i) != d.melhor)
        .collect();

    let atual = d.versao.clone();
    let atual_txt = atual.clone().unwrap_or_default();
    if d.sem_driver {
        d.status = if d.melhor.is_some() {
            Status::Instalar
        } else {
            Status::SemDriver
        };
        d.motivo = if d.erro != 0 {
            format!("erro {} no Gerenciador de Dispositivos", d.erro)
        } else {
            "sem driver instalado".to_string()
        };
        if matches!(d.barramento.as_str(), "ROOT" | "SWD") && d.melhor.is_none() {
            d.motivo += " - componente de software do Windows (não é hardware); resolve por Windows Update/Recursos opcionais";
        }
    } else if let Some(bi) = d.melhor {
        let b_versao = d.candidatos[bi].versao.clone();
        let b_origem = d.candidatos[bi].origem;
        let b_nivel = d.candidatos[bi].nivel;
        let b_pkg = d.candidatos[bi].versao_e_do_pacote;
        let c = vcmp(
            versao_formatada(d, b_versao.as_deref()).as_deref(),
            versao_formatada(d, atual.as_deref()).as_deref(),
        );
        if d.inbox {
            d.status = Status::Substituir;
            d.motivo =
                "driver genérico (inbox) em uso; existe driver específico para este hardware"
                    .to_string();
        } else if c.is_none() {
            d.status = Status::Verificar;
            d.motivo = "fonte não informa versão comparável".to_string();
        } else if c == Some(1) && b_pkg {
            d.status = Status::Verificar;
            d.motivo = format!(
                "fabricante informa só a versão do pacote ({}), não a do driver ({}); confira nas notas antes de instalar",
                b_versao.as_deref().unwrap_or(""),
                atual_txt
            );
        } else if c == Some(1) {
            d.status = Status::Atualizar;
            d.motivo = format!("{} → {}", atual_txt, b_versao.as_deref().unwrap_or(""));
            if b_origem != Origem::Oem && d.peca_fora_do_catalogo {
                d.motivo += &format!(
                    " (peça não consta no catálogo do fabricante do PC — trocada ou opcional; driver do fabricante da peça, {})",
                    d.fabricante_peca
                );
            }
        } else if c == Some(-1)
            && b_origem == Origem::Oem
            && b_nivel == Nivel::Exato
            && !b_pkg
            && CLASSES_VALIDADA_PELO_PC.contains(&d.classe.as_str())
        {
            d.status = Status::Substituir;
            d.motivo = format!(
                "instalado {} é o genérico do fabricante da peça; para {} o certo é o adaptado pelo fabricante do PC ({})",
                atual_txt,
                nome_classe(&d.classe),
                b_versao.as_deref().unwrap_or("")
            );
            d.candidatos[bi].voltar_versao = true;
        } else {
            d.status = Status::Ok;
            d.motivo = "instalado é igual ou mais novo que o da fonte".to_string();
        }
    } else if d.inbox && CLASSES_CRITICAS.contains(&d.classe.as_str()) && !driver_de_classe(d) {
        d.status = Status::Generico;
        d.motivo = "driver inbox da Microsoft e nenhuma fonte publica driver específico para este Hardware ID".to_string();
    } else {
        d.status = Status::Ok;
        d.motivo = if d.inbox {
            "driver de classe do Windows (correto para este tipo de dispositivo)".to_string()
        } else {
            "nenhuma versão mais nova nas fontes".to_string()
        };
    }

    // Alternativa mais nova que o OEM não validou (o relatório mostra, mas não instala).
    d.alt_nova = None;
    if let Some(bi) = d.melhor {
        if d.candidatos[bi].origem == Origem::Oem {
            let vb = versao_formatada(d, d.candidatos[bi].versao.as_deref());
            let mut escolhido: Option<(usize, Vec<i64>)> = None;
            for &i in &d.alternativas {
                let a = &d.candidatos[i];
                if a.origem == Origem::Oem {
                    continue;
                }
                if !matches!(a.nivel, Nivel::Exato | Nivel::Fabricante) {
                    continue;
                }
                let va = versao_formatada(d, a.versao.as_deref());
                if vcmp(va.as_deref(), vb.as_deref()) != Some(1) {
                    continue;
                }
                let k = vtuple(va.as_deref());
                let melhor = match &escolhido {
                    None => true,
                    Some((_, atual_k)) => k > *atual_k,
                };
                if melhor {
                    escolhido = Some((i, k));
                }
            }
            d.alt_nova = escolhido.map(|(i, _)| i);
        }
    }
}

// --------------------------------------------------------------------------- testes

#[cfg(test)]
mod testes {
    use super::*;

    fn cand(origem: Origem, versao: &str) -> Candidato {
        let mut c = Candidato::novo(origem, "teste", "t");
        c.cid = format!("{}:{versao}", origem.prioridade());
        c.versao = Some(versao.to_string());
        c.versao_pacote = Some(versao.to_string());
        c.nivel = Nivel::Exato;
        c
    }

    fn dev(hwids: &[&str], compat: &[&str], inf: &str, classe: &str, versao: &str) -> Dispositivo {
        let hw: Vec<String> = hwids.iter().map(|h| h.to_uppercase()).collect();
        let cp: Vec<String> = compat.iter().map(|c| c.to_uppercase()).collect();
        let mut mids = hw.clone();
        for c in &cp {
            if (c.contains("VEN_") || c.contains("VID_")) && !hw.contains(c) {
                mids.push(c.clone());
            }
        }
        Dispositivo {
            id: format!("{}\\0", hw[0]),
            nome: hw[0].clone(),
            classe: classe.to_string(),
            barramento: hw[0].split('\\').next().unwrap_or("").to_string(),
            hwids: hw,
            mids,
            compat: cp,
            inbox: !inf.to_lowercase().starts_with("oem"),
            sem_driver: inf.is_empty(),
            inf: Some(inf.to_string()),
            versao: Some(versao.to_string()),
            ..Default::default()
        }
    }

    // ---- versões

    #[test]
    fn vcmp_como_o_python() {
        assert_eq!(vcmp(Some("24.40.0.4"), Some("23.110.0.5")), Some(1));
        assert_eq!(vcmp(Some("1.85"), Some("1.85.0.0")), Some(0));
        assert_eq!(vcmp(Some("10.0.1"), Some("10.0.10")), Some(-1));
        assert_eq!(vcmp(Some(""), Some("1.0")), None);
        assert_eq!(vcmp(None, Some("1.0")), None);
        assert_eq!(vcmp(Some("1.0.0"), Some("1")), Some(0));
        assert_eq!(vcmp(Some("1.0.1"), Some("1")), Some(1));
    }

    #[test]
    fn vtuple_limita_a_quatro_e_tira_zeros() {
        assert_eq!(vtuple(Some("1.2.3.4.5")), vec![1, 2, 3, 4]);
        assert_eq!(vtuple(Some("1.0.0.0")), vec![1]);
        assert_eq!(vtuple(Some("0.0")), vec![0]);
        assert_eq!(vtuple(Some("6.0.9430.1")), vec![6, 0, 9430, 1]);
        assert!(vtuple(None).is_empty());
        assert!(vtuple(Some("")).is_empty());
        assert!(vtuple(Some("abc")).is_empty());
    }

    #[test]
    fn limpa_ver_lenovo() {
        assert_eq!(limpa_ver(Some("6.0.9430.1^10.0"), None), "6.0.9430.1");
        assert_eq!(limpa_ver(Some("1.7.46.1308^"), None), "1.7.46.1308");
        assert_eq!(
            limpa_ver(Some("10.0.22000.1/10.13.1.4/5.0.18.168"), Some("5.0.1.1")),
            "5.0.18.168"
        );
        assert_eq!(limpa_ver(None, None), "");
        assert_eq!(limpa_ver(Some("sem número"), None), "sem número");
    }

    #[test]
    fn versao_nvidia() {
        assert_eq!(nv_de_windows(Some("32.0.15.6636")), "566.36");
        assert_eq!(nv_de_windows(Some("27.21.14.5749")), "457.49");
        assert_eq!(nv_de_windows(Some("566.36")), "566.36");
        assert_eq!(windows_de_nv("581.57", "32.0"), "32.0.15.8157");
        assert_eq!(
            nv_de_windows(Some(&windows_de_nv("610.05", "32.0"))),
            "610.05"
        );
        assert_eq!(nv_de_windows(None), "");
    }

    #[test]
    fn especificidade_como_o_python() {
        assert_eq!(
            especificidade("PCI\\VEN_8086&DEV_9DF0&SUBSYS_00308086"),
            Especificidade::Exato
        );
        assert_eq!(
            especificidade("PCI\\VEN_8086&DEV_9DF0"),
            Especificidade::Chip
        );
        assert_eq!(
            especificidade("USB\\VID_8087&PID_0AAA"),
            Especificidade::Exato
        );
        assert_eq!(especificidade("ACPI\\PNP0C02"), Especificidade::Chip);
        assert_eq!(especificidade("ACPI\\INT3F0D"), Especificidade::Exato);
        assert_eq!(especificidade("PCI\\CC_0300"), Especificidade::Chip);
    }

    #[test]
    fn especificidade_do_pacote() {
        assert_eq!(
            especificidade_pacote("VEN_8086&DEV_2725"),
            Especificidade::Chip
        );
        assert_eq!(
            especificidade_pacote("PCI\\VEN_8086&DEV_2725&SUBSYS_00248086"),
            Especificidade::Exato
        );
        assert_eq!(
            especificidade_pacote("USB\\VID_8087&PID_0032"),
            Especificidade::Exato
        );
        assert_eq!(
            especificidade_pacote("ven_10ec&dev_0257*"),
            Especificidade::Chip
        );
    }

    #[test]
    fn classes_pelos_ids() {
        assert_eq!(classe_pelos_ids(&["USB\\CLASS_E0".into()]), "BLUETOOTH");
        assert_eq!(
            classe_pelos_ids(&["USB\\COMPAT_VID_1234&CLASS_07".into()]),
            "PRINTER"
        );
        assert_eq!(
            classe_pelos_ids(&["PCI\\VEN_8086&DEV_9DF0&CC_0300".into()]),
            "DISPLAY"
        );
        assert_eq!(
            classe_pelos_ids(&["PCI\\VEN_8086&DEV_9DF0&CC_0401".into()]),
            "MEDIA"
        );
        assert_eq!(
            classe_pelos_ids(&["PCI\\VEN_8086&DEV_9DF0&CC_0200".into()]),
            "NET"
        );
        assert_eq!(classe_pelos_ids(&["HDAUDIO\\FUNC_01".into()]), "MEDIA");
        assert_eq!(classe_pelos_ids(&["UNKNOWN\\X".into()]), "");
    }

    #[test]
    fn driver_de_classe_e_nome() {
        let d = dev(
            &["USB\\VID_1&PID_2"],
            &["USB\\CLASS_03"],
            "input.inf",
            "HIDCLASS",
            "1.0.0.0",
        );
        assert!(driver_de_classe(&d));
        assert_eq!(nome_classe("DISPLAY"), "Placa de vídeo");
        assert_eq!(nome_classe("X"), "esta peça");
    }

    #[test]
    fn fabricante_da_peca() {
        let ax210 = [
            "PCI\\VEN_8086&DEV_2725&SUBSYS_00248086&REV_1A",
            "PCI\\VEN_8086&DEV_2725&SUBSYS_00248086",
            "PCI\\VEN_8086&DEV_2725&CC_028000",
            "PCI\\VEN_8086&DEV_2725",
        ];
        assert_eq!(
            fabricante_peca(&dev(&ax210, &[], "oem12.inf", "NET", "1"))
                .unwrap()
                .nome,
            "Intel"
        );
        assert_eq!(
            fabricante_peca(&dev(
                &["PCI\\VEN_10EC&DEV_C822&SUBSYS_C82310EC"],
                &[],
                "oem1.inf",
                "NET",
                "1"
            ))
            .unwrap()
            .nome,
            "Realtek"
        );
        assert_eq!(
            fabricante_peca(&dev(
                &["HDAUDIO\\FUNC_01&VEN_10EC&DEV_0257&SUBSYS_17AA2292"],
                &[],
                "oem1.inf",
                "MEDIA",
                "1"
            ))
            .unwrap()
            .nome,
            "Realtek"
        );
        assert_eq!(
            fabricante_peca(&dev(
                &["USB\\VID_8087&PID_0032&REV_0000"],
                &[],
                "oem1.inf",
                "USB",
                "1"
            ))
            .unwrap()
            .nome,
            "Intel"
        );
        assert_eq!(
            fabricante_peca(&dev(
                &["ACPI\\VEN_INT&DEV_34BB"],
                &[],
                "oem1.inf",
                "ACPI",
                "1"
            ))
            .unwrap()
            .nome,
            "Intel"
        );
        assert_eq!(
            fabricante_peca(&dev(&["ACPI\\ELAN0001"], &[], "oem1.inf", "ACPI", "1"))
                .unwrap()
                .nome,
            "ELAN"
        );
        assert!(fabricante_peca(&dev(
            &["PCI\\VEN_ABCD&DEV_0001"],
            &[],
            "oem1.inf",
            "PCI",
            "1"
        ))
        .is_none());
    }

    #[test]
    fn versao_instavel() {
        let mut c = cand(Origem::Catalogo, "1.0");
        assert!(estavel(&c));
        c.titulo = "Driver Beta 1.0".into();
        assert!(!estavel(&c));
        c.titulo = "Driver 1.0".into();
        c.categoria = Some("Release Candidate".into());
        assert!(!estavel(&c));
        c.categoria = None;
        c.classificacao = Some("RC1".into());
        assert!(!estavel(&c));
    }

    // ---- avaliação

    #[test]
    fn atualizar_quando_a_fonte_e_mais_nova() {
        let mut d = dev(
            &["PCI\\VEN_1&DEV_2&SUBSYS_3"],
            &[],
            "oem1.inf",
            "SYSTEM",
            "1.0.0.0",
        );
        d.candidatos = vec![cand(Origem::Oem, "2.0.0.0")];
        avaliar(&mut d);
        assert_eq!(d.status, Status::Atualizar);
        assert_eq!(d.motivo, "1.0.0.0 → 2.0.0.0");
    }

    #[test]
    fn versao_do_pacote_vira_verificar() {
        let mut d = dev(
            &["PCI\\VEN_1&DEV_2&SUBSYS_3"],
            &[],
            "oem1.inf",
            "SYSTEM",
            "1.0.0.0",
        );
        let mut c = cand(Origem::Oem, "2.0.0.0");
        c.versao_e_do_pacote = true;
        d.candidatos = vec![c];
        avaliar(&mut d);
        assert_eq!(d.status, Status::Verificar);
        assert!(d.motivo.contains("só a versão do pacote"));
    }

    #[test]
    fn oem_tem_prioridade_e_a_alternativa_mais_nova_e_a_do_catalogo() {
        let mut d = dev(
            &["PCI\\VEN_1&DEV_2&SUBSYS_3"],
            &[],
            "oem1.inf",
            "SYSTEM",
            "1.0.0.0",
        );
        d.candidatos = vec![
            cand(Origem::Catalogo, "9.0.0.0"),
            cand(Origem::Oem, "1.5.0.0"),
        ];
        avaliar(&mut d);
        assert_eq!(d.melhor, Some(1));
        assert_eq!(d.candidatos[d.melhor.unwrap()].origem, Origem::Oem);
        assert_eq!(d.alt_nova, Some(0));
    }

    #[test]
    fn catalogo_so_chip_nao_recomenda() {
        let mut d = dev(
            &["PCI\\VEN_1&DEV_2&SUBSYS_3"],
            &[],
            "oem1.inf",
            "SYSTEM",
            "1.0.0.0",
        );
        let mut c = cand(Origem::Catalogo, "9.0.0.0");
        c.nivel = Nivel::Chip;
        d.candidatos = vec![c];
        avaliar(&mut d);
        assert_eq!(d.melhor, None);
    }

    #[test]
    fn inbox_com_driver_especifico_substitui() {
        let mut d = dev(
            &["PCI\\VEN_1&DEV_2&SUBSYS_3"],
            &[],
            "netwtw.inf",
            "NET",
            "1.0.0.0",
        );
        d.candidatos = vec![cand(Origem::Oem, "2.0.0.0")];
        avaliar(&mut d);
        assert_eq!(d.status, Status::Substituir);
    }

    #[test]
    fn generico_em_classe_critica() {
        let mut d = dev(
            &["PCI\\VEN_10DE&DEV_1C8D&SUBSYS_1"],
            &["PCI\\CC_0300"],
            "display.inf",
            "DISPLAY",
            "1.0.0.0",
        );
        avaliar(&mut d);
        assert_eq!(d.status, Status::Generico);
    }

    #[test]
    fn wu_microsoft_descartado() {
        let mut d = dev(
            &["PCI\\VEN_1&DEV_2&SUBSYS_3"],
            &[],
            "oem1.inf",
            "SYSTEM",
            "1.0.0.0",
        );
        let mut c = cand(Origem::Wu, "2.0.0.0");
        c.provedor = Some("Microsoft".into());
        d.candidatos = vec![c];
        avaliar(&mut d);
        assert_eq!(d.melhor, None);
    }

    fn placa(hw: &[&str]) -> Dispositivo {
        let mut d = dev(hw, &[], "oem12.inf", "NET", "22.100.0.3");
        d.pc_oem = "lenovo".into();
        d.oem_consultado = true;
        d
    }

    fn com_cand(mut d: Dispositivo, c: Candidato) -> Dispositivo {
        d.candidatos.push(c);
        d
    }

    const AX210: &[&str] = &[
        "PCI\\VEN_8086&DEV_2725&SUBSYS_00248086&REV_1A",
        "PCI\\VEN_8086&DEV_2725&SUBSYS_00248086",
        "PCI\\VEN_8086&DEV_2725&CC_028000",
        "PCI\\VEN_8086&DEV_2725",
    ];

    #[test]
    fn realtek_trocada_por_intel_usa_driver_da_intel() {
        let mut d = placa(AX210);
        let mut wu = cand(Origem::Wu, "23.80.0.3");
        wu.provedor = Some("Intel".into());
        let mut cat = cand(Origem::Catalogo, "23.90.0.1");
        cat.provedor = Some("ReempacotadorQualquer".into());
        d = com_cand(d, wu);
        d = com_cand(d, cat);
        avaliar(&mut d);
        assert_eq!(
            d.candidatos[d.melhor.unwrap()].provedor.as_deref(),
            Some("Intel")
        );
        assert_eq!(d.status, Status::Atualizar);
        assert!(d.motivo.contains("fabricante da peça, Intel"));
    }

    #[test]
    fn mesmo_chip_com_pacote_do_pc_so_por_chip_prefere_o_fabricante_da_peca() {
        let mut d = placa(AX210);
        let mut oem = cand(Origem::Oem, "22.200.0.1");
        oem.nivel = Nivel::Chip;
        let mut cat = cand(Origem::Catalogo, "23.80.0.3");
        cat.provedor = Some("Intel".into());
        d = com_cand(d, oem);
        d = com_cand(d, cat);
        avaliar(&mut d);
        assert_eq!(d.candidatos[d.melhor.unwrap()].origem, Origem::Catalogo);
    }

    #[test]
    fn so_pacote_do_pc_por_chip_ainda_serve() {
        let mut d = placa(AX210);
        let mut oem = cand(Origem::Oem, "22.200.0.1");
        oem.nivel = Nivel::Chip;
        d = com_cand(d, oem);
        avaliar(&mut d);
        assert_eq!(d.candidatos[d.melhor.unwrap()].origem, Origem::Oem);
    }

    #[test]
    fn wifi_original_vale_a_versao_mais_nova_da_intel() {
        let mut d = placa(AX210);
        let oem = cand(Origem::Oem, "22.200.0.1");
        let mut wu = cand(Origem::Wu, "23.80.0.3");
        wu.provedor = Some("Intel".into());
        d = com_cand(d, oem);
        d = com_cand(d, wu);
        avaliar(&mut d);
        assert_eq!(
            d.candidatos[d.melhor.unwrap()].provedor.as_deref(),
            Some("Intel")
        );
        assert!(!d.peca_fora_do_catalogo);
    }

    #[test]
    fn video_empate_fica_com_o_do_fabricante_do_pc() {
        let mut d = placa(&["PCI\\VEN_8086&DEV_3EA0&SUBSYS_229217AA"]);
        d.classe = "DISPLAY".into();
        let mut wu = cand(Origem::Wu, "31.0.101.2125");
        wu.provedor = Some("Intel".into());
        let oem = cand(Origem::Oem, "31.0.101.2125");
        d = com_cand(d, wu);
        d = com_cand(d, oem);
        avaliar(&mut d);
        assert_eq!(d.candidatos[d.melhor.unwrap()].origem, Origem::Oem);
    }

    #[test]
    fn audio_chipset_e_afins_ficam_com_o_validado_pelo_pc() {
        for (classe, hw) in [
            (
                "MEDIA",
                "HDAUDIO\\FUNC_01&VEN_10EC&DEV_0257&SUBSYS_17AA2292",
            ),
            ("SYSTEM", "PCI\\VEN_8086&DEV_9DA3&SUBSYS_229217AA"),
            ("SCSIADAPTER", "PCI\\VEN_8086&DEV_9DD3&SUBSYS_229217AA"),
        ] {
            let mut d = placa(&[hw]);
            d.classe = classe.into();
            let oem = cand(Origem::Oem, "6.0.9049.1");
            let mut wu = cand(Origem::Wu, "6.0.9600.1");
            wu.provedor = Some(if hw.contains("10EC") {
                "Realtek".into()
            } else {
                "Intel".into()
            });
            d = com_cand(d, oem);
            d = com_cand(d, wu);
            avaliar(&mut d);
            assert_eq!(
                d.candidatos[d.melhor.unwrap()].origem,
                Origem::Oem,
                "{classe}"
            );
            assert_eq!(
                d.candidatos[d.alt_nova.unwrap()].versao.as_deref(),
                Some("6.0.9600.1"),
                "{classe}"
            );
        }
    }

    #[test]
    fn audio_generico_do_windows_update_volta_para_o_do_pc() {
        let mut d = placa(&["HDAUDIO\\FUNC_01&VEN_10EC&DEV_0257&SUBSYS_17AA2292"]);
        d.classe = "MEDIA".into();
        d.versao = Some("6.0.9600.1".into());
        let oem = cand(Origem::Oem, "6.0.9049.1");
        let mut wu = cand(Origem::Wu, "6.0.9600.1");
        wu.provedor = Some("Realtek".into());
        d = com_cand(d, oem);
        d = com_cand(d, wu);
        avaliar(&mut d);
        assert_eq!(d.status, Status::Substituir);
        let bi = d.melhor.unwrap();
        assert_eq!(d.candidatos[bi].versao.as_deref(), Some("6.0.9049.1"));
        assert!(d.candidatos[bi].voltar_versao);
    }

    #[test]
    fn amd_mais_novo_vence_e_manda_ao_site() {
        let mut d = placa(&["PCI\\VEN_1002&DEV_7480&SUBSYS_0E361002&REV_CF"]);
        d.classe = "DISPLAY".into();
        let mut c = cand(Origem::Amd, "26.20.29.02");
        c.amd_version = Some("26.11.2".into());
        d.candidatos = vec![c];
        d.amd_release = Some("26.10.20.01-260810a-ABC".into());
        avaliar(&mut d);
        assert_eq!(d.status, Status::Atualizar);
        assert_eq!(d.fabricante_peca, "AMD");
        assert!(d.motivo.contains("Adrenalin instalado 26.10.20.01"));
        assert!(d.motivo.contains("site da AMD"));
    }

    #[test]
    fn amd_nao_mais_novo_e_removido() {
        let mut d = placa(&["PCI\\VEN_1002&DEV_7480&SUBSYS_0E361002&REV_CF"]);
        d.classe = "DISPLAY".into();
        let mut c = cand(Origem::Amd, "26.20.29.02");
        c.amd_version = Some("26.11.2".into());
        d.candidatos = vec![c];
        d.amd_release = Some("26.20.29.02-261116a".into());
        avaliar(&mut d);
        assert!(!d.candidatos.iter().any(|c| c.origem == Origem::Amd));
    }

    #[test]
    fn firmware_nao_e_verificado_nem_instalado() {
        let mut d = dev(&["UEFI\\X"], &[], "oem1.inf", "FIRMWARE", "1.0");
        d.candidatos = vec![cand(Origem::Oem, "2.0")];
        avaliar(&mut d);
        assert_eq!(d.status, Status::Ok);
        assert_eq!(d.melhor, None);
        assert_eq!(d.candidatos.len(), d.alternativas.len());
        assert!(d.candidatos.iter().all(|c| c.tipo == Tipo::Firmware));
        assert!(d.motivo.contains("firmware/BIOS"));
    }

    #[test]
    fn sem_driver_instalado() {
        let mut d = dev(&["ROOT\\X"], &[], "", "SYSTEM", "1.0");
        d.sem_driver = true;
        avaliar(&mut d);
        assert_eq!(d.status, Status::SemDriver);
        assert!(d.motivo.starts_with("sem driver instalado"));
        assert!(d.motivo.contains("componente de software"));
    }

    #[test]
    fn win_major_e_x64() {
        let mut s = Sistema::default();
        assert_eq!(win_major(&s), 10);
        s.build = 22000;
        assert_eq!(win_major(&s), 11);
        s.arch = "amd64".into();
        assert!(x64(&s));
        s.arch = "ARM64".into();
        assert!(!x64(&s));
    }

    #[test]
    fn fabricante_do_pc_e_links() {
        let mut s = Sistema::default();
        assert_eq!(fabricante(&s), "");
        assert!(links_oem(&s).is_empty());

        s.mfr = "LENOVO".into();
        s.model = "21A3000QBR".into();
        assert_eq!(fabricante(&s), "lenovo");
        assert_eq!(
            links_oem(&s)[0].1,
            "https://pcsupport.lenovo.com/products/21A3/downloads"
        );

        s = Sistema::default();
        s.mfr = "Dell Inc.".into();
        s.serial = " ABC 123 ".into();
        assert_eq!(fabricante(&s), "dell");
        assert_eq!(
            links_oem(&s)[0].1,
            "https://www.dell.com/support/home/product-support/servicetag/ABC%20123/drivers"
        );

        s = Sistema::default();
        s.mfr = "Hewlett-Packard".into();
        assert_eq!(fabricante(&s), "hp");

        s = Sistema::default();
        s.mfr = "Micro-Star International".into();
        assert_eq!(fabricante(&s), "msi");

        s = Sistema::default();
        s.mfr = "Gigabyte Technology".into();
        s.bbmfr = "Gigabyte".into();
        s.bbproduct = "B550M DS3H".into();
        assert_eq!(fabricante(&s), "gigabyte");
        assert_eq!(
            links_oem(&s)[0].1,
            "https://www.google.com/search?q=Gigabyte%20B550M%20DS3H%20drivers%20support"
        );
    }

    #[test]
    fn fabricante_desconhecido_ainda_aceita_o_candidato() {
        // Sem VEN/VID conhecido o Python devolve confiança 1 (a regra antiga), não descarta.
        let mut d = dev(
            &["PCI\\VEN_ABCD&DEV_0001"],
            &[],
            "oem1.inf",
            "SYSTEM",
            "1.0",
        );
        let mut c = cand(Origem::Wu, "2.0");
        c.provedor = Some("Qualquer Um".into());
        d.candidatos = vec![c];
        avaliar(&mut d);
        assert_eq!(d.melhor, Some(0));
        assert_eq!(d.candidatos[0].confianca, Some(1));
        assert_eq!(d.status, Status::Atualizar);
    }
}
