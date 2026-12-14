//! Os componentes que os jogos precisam, copiados do `driverprecision_jogos.py` da v1.6.1.
//!
//! O catálogo e as decisões de estado (o que é OK, o que falta, o que está desatualizado) são
//! dados e funções puras: não leem o registro, não olham arquivos e não rodam nada. A leitura da
//! máquina fica em `dp-platform` (`windows/jogos.rs`, atrás da trait `Sistema`).

use crate::Erro;

/// O estado de um componente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Falta,
    Desatualizado,
    Info,
}

impl Status {
    /// O texto que o Python devolve (`OK`, `FALTA`, `DESATUALIZADO`, `INFO`).
    pub fn texto(self) -> &'static str {
        match self {
            Status::Ok => "OK",
            Status::Falta => "FALTA",
            Status::Desatualizado => "DESATUALIZADO",
            Status::Info => "INFO",
        }
    }
}

/// A pasta do Windows que uma verificação olha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pasta {
    /// `System32` real (via `Sysnative` quando o processo é 32 bits).
    Sys64,
    /// `SysWOW64`.
    Sys32,
    /// `Program Files`.
    Pf,
    /// `Program Files (x86)`.
    Pf86,
}

/// Como o componente é verificado. A plataforma faz a leitura e chama a decisão pura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checagem {
    /// Runtime do Visual C++ 2015-2022 (`x64` ou `x86`).
    Vc14(&'static str),
    /// Arquivos que precisam existir na pasta.
    Dll(Pasta, &'static [&'static str]),
    /// Nome na lista de programas instalados (expressão regular, sem diferenciar caixa).
    Desinstalador(&'static str),
    /// DirectX 9/10/11 legado: os seis arquivos nas duas pastas.
    Directx,
    Net35,
    Net48,
    /// `.NET Desktop Runtime` de uma versão maior, 32 ou 64 bits.
    Desktop(u32, bool),
    Xna,
    Openal,
    Webview2,
    Vulkan,
    Directplay,
}

/// Como o componente é instalado (o `tipo` do Python; sem `tipo` é `Exe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tipo {
    Exe,
    Msi,
    Directx,
    Dism,
    Openal,
    Info,
}

/// Um componente do catálogo, com tudo o que os testes do Python conferem.
#[derive(Debug, Clone, Copy)]
pub struct Componente {
    pub id: &'static str,
    pub nome: &'static str,
    pub grupo: &'static str,
    pub desc: &'static str,
    pub url: Option<&'static str>,
    pub args: &'static str,
    pub signer: Option<&'static str>,
    pub tipo: Tipo,
    pub feature: Option<&'static str>,
    pub opcional: bool,
    pub checagem: Checagem,
}

const MS: &str = "Microsoft";
const VC_ARGS: &str = "/install /quiet /norestart";

/// Os 23 componentes, na ordem do Python (22 instaláveis; `vulkan` só informa).
pub const CATALOGO: [Componente; 23] = [
    Componente {
        id: "vc2022x64",
        nome: "Visual C++ 2015-2022 (64 bits)",
        grupo: "Visual C++",
        desc: "Exigido por praticamente todo jogo atual. Versão antiga faz jogo novo fechar ao abrir.",
        url: Some("https://aka.ms/vs/17/release/vc_redist.x64.exe"),
        args: VC_ARGS,
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Vc14("x64"),
    },
    Componente {
        id: "vc2022x86",
        nome: "Visual C++ 2015-2022 (32 bits)",
        grupo: "Visual C++",
        desc: "Launchers e jogos 32 bits precisam dele mesmo em Windows 64 bits.",
        url: Some("https://aka.ms/vs/17/release/vc_redist.x86.exe"),
        args: VC_ARGS,
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Vc14("x86"),
    },
    Componente {
        id: "vc2013x64",
        nome: "Visual C++ 2013 (64 bits)",
        grupo: "Visual C++",
        desc: "Jogos de 2013-2016.",
        url: Some("https://aka.ms/highdpimfc2013x64enu"),
        args: VC_ARGS,
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Dll(Pasta::Sys64, &["msvcr120.dll", "msvcp120.dll"]),
    },
    Componente {
        id: "vc2013x86",
        nome: "Visual C++ 2013 (32 bits)",
        grupo: "Visual C++",
        desc: "Jogos de 2013-2016.",
        url: Some("https://aka.ms/highdpimfc2013x86enu"),
        args: VC_ARGS,
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Dll(Pasta::Sys32, &["msvcr120.dll", "msvcp120.dll"]),
    },
    Componente {
        id: "vc2012x64",
        nome: "Visual C++ 2012 (64 bits)",
        grupo: "Visual C++",
        desc: "Jogos de 2012-2015.",
        url: Some("https://download.microsoft.com/download/1/6/B/16B06F60-3B20-4FF2-B699-5E9B7962F9AE/VSU_4/vcredist_x64.exe"),
        args: VC_ARGS,
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Dll(Pasta::Sys64, &["msvcr110.dll", "msvcp110.dll"]),
    },
    Componente {
        id: "vc2012x86",
        nome: "Visual C++ 2012 (32 bits)",
        grupo: "Visual C++",
        desc: "Jogos de 2012-2015.",
        url: Some("https://download.microsoft.com/download/1/6/B/16B06F60-3B20-4FF2-B699-5E9B7962F9AE/VSU_4/vcredist_x86.exe"),
        args: VC_ARGS,
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Dll(Pasta::Sys32, &["msvcr110.dll", "msvcp110.dll"]),
    },
    Componente {
        id: "vc2010x64",
        nome: "Visual C++ 2010 (64 bits)",
        grupo: "Visual C++",
        desc: "Jogos de 2010-2013.",
        url: Some("https://download.microsoft.com/download/1/6/5/165255E7-1014-4D0A-B094-B6A430A6BFFC/vcredist_x64.exe"),
        args: "/q /norestart",
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Dll(Pasta::Sys64, &["msvcr100.dll", "msvcp100.dll"]),
    },
    Componente {
        id: "vc2010x86",
        nome: "Visual C++ 2010 (32 bits)",
        grupo: "Visual C++",
        desc: "Jogos de 2010-2013.",
        url: Some("https://download.microsoft.com/download/1/6/5/165255E7-1014-4D0A-B094-B6A430A6BFFC/vcredist_x86.exe"),
        args: "/q /norestart",
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Dll(Pasta::Sys32, &["msvcr100.dll", "msvcp100.dll"]),
    },
    Componente {
        id: "vc2008x64",
        nome: "Visual C++ 2008 (64 bits)",
        grupo: "Visual C++",
        desc: "Jogos antigos (2008-2011).",
        url: Some("https://download.microsoft.com/download/5/D/8/5D8C65CB-C849-4025-8E95-C3966CAFD8AE/vcredist_x64.exe"),
        args: "/q",
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Desinstalador(r"Visual C\+\+ 2008 .*x64"),
    },
    Componente {
        id: "vc2008x86",
        nome: "Visual C++ 2008 (32 bits)",
        grupo: "Visual C++",
        desc: "Jogos antigos (2008-2011).",
        url: Some("https://download.microsoft.com/download/5/D/8/5D8C65CB-C849-4025-8E95-C3966CAFD8AE/vcredist_x86.exe"),
        args: "/q",
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Desinstalador(r"Visual C\+\+ 2008 .*x86"),
    },
    Componente {
        id: "vc2005x64",
        nome: "Visual C++ 2005 (64 bits)",
        grupo: "Visual C++",
        desc: "Jogos clássicos (2005-2009).",
        url: Some("https://download.microsoft.com/download/8/B/4/8B42259F-5D70-43F4-AC2E-4B208FD8D66A/vcredist_x64.EXE"),
        args: "/q",
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Desinstalador(r"Visual C\+\+ 2005 .*\(x64\)"),
    },
    Componente {
        id: "vc2005x86",
        nome: "Visual C++ 2005 (32 bits)",
        grupo: "Visual C++",
        desc: "Jogos clássicos (2005-2009).",
        url: Some("https://download.microsoft.com/download/8/B/4/8B42259F-5D70-43F4-AC2E-4B208FD8D66A/vcredist_x86.EXE"),
        args: "/q",
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Desinstalador(
            r"Visual C\+\+ 2005 Redistributable$|Visual C\+\+ 2005 .*x86",
        ),
    },
    Componente {
        id: "directx",
        nome: "DirectX 9/10/11 legado (junho 2010)",
        grupo: "DirectX",
        desc: "O Windows 10/11 NÃO traz d3dx9, XInput 1.3 e XAudio 2.7. Sem eles: erro 'd3dx9_43.dll não encontrado' e controle que não funciona.",
        url: Some("https://download.microsoft.com/download/8/4/A/84A35BF1-DAFE-4AE8-82AF-AD2AE20B6B14/directx_Jun2010_redist.exe"),
        args: "",
        signer: Some(MS),
        tipo: Tipo::Directx,
        feature: None,
        opcional: false,
        checagem: Checagem::Directx,
    },
    Componente {
        id: "net35",
        nome: ".NET Framework 3.5",
        grupo: ".NET",
        desc: "Jogos e ferramentas mais antigos. Ativado pelo Windows Update.",
        url: None,
        args: "",
        signer: None,
        tipo: Tipo::Dism,
        feature: Some("NetFx3"),
        opcional: false,
        checagem: Checagem::Net35,
    },
    Componente {
        id: "net48",
        nome: ".NET Framework 4.8",
        grupo: ".NET",
        desc: "Launchers e mods.",
        url: Some("https://go.microsoft.com/fwlink/?linkid=2088631"),
        args: "/q /norestart",
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Net48,
    },
    Componente {
        id: "wdr8x64",
        nome: ".NET Desktop Runtime 8 (64 bits)",
        grupo: ".NET",
        desc: "Launchers, ferramentas de mod e alguns jogos indie.",
        url: Some("https://aka.ms/dotnet/8.0/windowsdesktop-runtime-win-x64.exe"),
        args: VC_ARGS,
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Desktop(8, false),
    },
    Componente {
        id: "wdr8x86",
        nome: ".NET Desktop Runtime 8 (32 bits)",
        grupo: ".NET",
        desc: "Versão 32 bits do anterior.",
        url: Some("https://aka.ms/dotnet/8.0/windowsdesktop-runtime-win-x86.exe"),
        args: VC_ARGS,
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Desktop(8, true),
    },
    Componente {
        id: "wdr10x64",
        nome: ".NET Desktop Runtime 10 (64 bits)",
        grupo: ".NET",
        desc: "Versão atual (LTS), usada por apps novos.",
        url: Some("https://aka.ms/dotnet/10.0/windowsdesktop-runtime-win-x64.exe"),
        args: VC_ARGS,
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Desktop(10, false),
    },
    Componente {
        id: "xna40",
        nome: "XNA Framework 4.0",
        grupo: "Outros",
        desc: "Terraria, Stardew Valley (versões antigas), Fez e outros indies.",
        url: Some("https://download.microsoft.com/download/A/C/2/AC2C903B-E6E8-42C2-9FD7-BEBAC362A930/xnafx40_redist.msi"),
        args: "",
        signer: Some(MS),
        tipo: Tipo::Msi,
        feature: None,
        opcional: false,
        checagem: Checagem::Xna,
    },
    Componente {
        id: "openal",
        nome: "OpenAL",
        grupo: "Outros",
        desc: "Áudio 3D de vários jogos clássicos e emuladores.",
        url: Some("https://www.openal.org/downloads/oalinst.zip"),
        args: "",
        signer: Some("Creative"),
        tipo: Tipo::Openal,
        feature: None,
        opcional: false,
        checagem: Checagem::Openal,
    },
    Componente {
        id: "webview2",
        nome: "Microsoft Edge WebView2",
        grupo: "Outros",
        desc: "Launchers modernos (EA app, Battle.net, Riot...) mostram tela em branco sem ele.",
        url: Some("https://go.microsoft.com/fwlink/p/?LinkId=2124703"),
        args: "/silent /install",
        signer: Some(MS),
        tipo: Tipo::Exe,
        feature: None,
        opcional: false,
        checagem: Checagem::Webview2,
    },
    Componente {
        id: "directplay",
        nome: "DirectPlay",
        grupo: "Outros",
        desc: "Só para jogos muito antigos (anos 2000) com multiplayer.",
        url: None,
        args: "",
        signer: None,
        tipo: Tipo::Dism,
        feature: Some("DirectPlay"),
        opcional: true,
        checagem: Checagem::Directplay,
    },
    Componente {
        id: "vulkan",
        nome: "Vulkan",
        grupo: "Outros",
        desc: "Instalado pelo driver de vídeo. Se faltar, atualize o driver da placa de vídeo.",
        url: None,
        args: "",
        signer: None,
        tipo: Tipo::Info,
        feature: None,
        opcional: false,
        checagem: Checagem::Vulkan,
    },
];

/// O componente de um id, como o `POR_ID` do Python.
pub fn por_id(id: &str) -> Result<&'static Componente, Erro> {
    CATALOGO
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| Erro::novo(format!("componente desconhecido: {id}")))
}

/// Um item da tela Jogos, já com o estado lido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: &'static str,
    pub nome: &'static str,
    pub grupo: &'static str,
    pub status: Status,
    pub detalhe: String,
    pub desc: &'static str,
    pub opcional: bool,
    pub instalavel: bool,
}

/// `pendentes`: o que o botão "Instalar o que falta" instala (opcionais e só-info ficam de fora).
pub fn pendentes(itens: &[Item]) -> Vec<&'static str> {
    itens
        .iter()
        .filter(|i| {
            matches!(i.status, Status::Falta | Status::Desatualizado) && i.instalavel && !i.opcional
        })
        .map(|i| i.id)
        .collect()
}

// --------------------------------------------------------------------------- decisões puras

/// `_vc14`: o runtime 2015-2022, com o corte em 14.40 dos jogos compilados no VS 2022 17.10+.
pub fn vc14(
    instalado: Option<i64>,
    maior: Option<i64>,
    menor: Option<i64>,
    build: Option<i64>,
) -> (Status, String) {
    if instalado != Some(1) {
        return (Status::Falta, "não instalado".to_string());
    }
    let maior = maior.filter(|v| *v != 0).unwrap_or(14);
    let menor = menor.filter(|v| *v != 0).unwrap_or(0);
    let build = build.filter(|v| *v != 0).unwrap_or(0);
    let versao = format!("{maior}.{menor}.{build}");
    if (maior, menor) < (14, 40) {
        (
            Status::Desatualizado,
            format!("{versao} (jogos novos exigem 14.40+)"),
        )
    } else {
        (Status::Ok, versao)
    }
}

/// `_dll`: todos os arquivos presentes na pasta.
pub fn dll(falta: &[String]) -> (Status, String) {
    if falta.is_empty() {
        (Status::Ok, "presente".to_string())
    } else {
        (Status::Falta, format!("{} ausente", falta.join(", ")))
    }
}

/// `_directx`: os seis arquivos nas duas pastas, com a lista curta na mensagem.
pub fn directx(falta: &[String]) -> (Status, String) {
    if falta.is_empty() {
        (Status::Ok, "DirectX 9/10/11 legado presente".to_string())
    } else {
        let mut nomes = falta.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        if falta.len() > 4 {
            nomes.push_str("...");
        }
        (Status::Falta, nomes)
    }
}

/// `_net35`: o recurso `NetFx3` ativo.
pub fn net35(install: Option<i64>) -> (Status, String) {
    if install == Some(1) {
        (Status::Ok, "ativo".to_string())
    } else {
        (Status::Falta, "recurso do Windows desativado".to_string())
    }
}

/// `_net48`: o `Release` do .NET 4.x (528040 é o 4.8).
pub fn net48(release: Option<i64>) -> (Status, String) {
    let release = release.unwrap_or(0);
    if release >= 528040 {
        (Status::Ok, format!("release {release}"))
    } else if release == 0 {
        (Status::Falta, "release ausente".to_string())
    } else {
        (Status::Falta, format!("release {release}"))
    }
}

/// `_desktop`: a maior versão instalada do `.NET Desktop Runtime` daquela versão maior.
pub fn desktop(versoes: &[String], maior: u32) -> (Status, String) {
    let alvo = maior.to_string();
    // A ordem é a de `versoes_dir` (por `vtuple`, numérica): a última é a maior versão.
    match versoes
        .iter()
        .rfind(|v| v.split('.').next() == Some(alvo.as_str()))
    {
        Some(v) => (Status::Ok, v.clone()),
        None => (Status::Falta, "não instalado".to_string()),
    }
}

/// `_xna`.
pub fn xna(instalado: Option<i64>) -> (Status, String) {
    if instalado == Some(1) {
        (Status::Ok, "instalado".to_string())
    } else {
        (Status::Falta, "não instalado".to_string())
    }
}

/// `_openal` (os arquivos são lidos na plataforma; esta é a mensagem).
pub fn openal(falta: &[String]) -> (Status, String) {
    if falta.is_empty() {
        (Status::Ok, "presente".to_string())
    } else {
        (Status::Falta, "OpenAL32.dll ausente".to_string())
    }
}

/// `_webview2`: `pv` presente e diferente de `0.0.0.0`.
pub fn webview2(pv: Option<&str>) -> (Status, String) {
    match pv {
        Some(v) if v != "0.0.0.0" => (Status::Ok, v.to_string()),
        _ => (Status::Falta, "não instalado".to_string()),
    }
}

/// `_vulkan`: vem com o driver de vídeo.
pub fn vulkan(presente: bool) -> (Status, String) {
    if presente {
        (Status::Ok, "presente".to_string())
    } else {
        (
            Status::Info,
            "ausente: vem junto com o driver de vídeo (aba Drivers)".to_string(),
        )
    }
}

/// `_directplay`: o `State` do recurso opcional.
pub fn directplay(saida: &str) -> (Status, String) {
    if saida.contains("Enabled") {
        (Status::Ok, "ativo".to_string())
    } else {
        (Status::Falta, "recurso do Windows desativado".to_string())
    }
}

/// `_desinst`: algum nome de programa instalado casa com a expressão regular.
pub fn desinstalador(nomes: &[String], padrao: &str) -> (Status, String) {
    let re = match regex::Regex::new(&format!("(?i){padrao}")) {
        Ok(re) => re,
        Err(_) => return (Status::Falta, "não instalado".to_string()),
    };
    if nomes.iter().any(|n| re.is_match(n)) {
        (Status::Ok, "instalado".to_string())
    } else {
        (Status::Falta, "não instalado".to_string())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn catalogo_tem_os_23_componentes_do_python() {
        assert_eq!(CATALOGO.len(), 23);
        assert_eq!(CATALOGO.iter().filter(|c| c.tipo != Tipo::Info).count(), 22);
        assert_eq!(
            CATALOGO
                .iter()
                .filter(|c| c.opcional)
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            ["directplay"]
        );
        let mut ids: Vec<&str> = CATALOGO.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), CATALOGO.len());
        for c in &CATALOGO {
            assert!(!c.nome.is_empty() && !c.grupo.is_empty() && !c.desc.is_empty());
            if c.tipo != Tipo::Info && c.tipo != Tipo::Dism {
                assert!(c.url.is_some_and(|u| u.starts_with("https://")), "{}", c.id);
                assert!(c.signer.is_some(), "{}", c.id);
            }
            if c.tipo == Tipo::Dism {
                assert!(c.feature.is_some(), "{}", c.id);
            }
        }
        assert!(por_id("nada").is_err());
        assert_eq!(por_id("vulkan").unwrap().tipo, Tipo::Info);
    }

    #[test]
    fn vc14_marca_desatualizado_abaixo_de_14_40() {
        assert_eq!(
            vc14(Some(1), Some(14), Some(38), Some(33104)),
            (
                Status::Desatualizado,
                "14.38.33104 (jogos novos exigem 14.40+)".to_string()
            )
        );
        assert_eq!(
            vc14(Some(1), Some(14), Some(44), Some(1)),
            (Status::Ok, "14.44.1".to_string())
        );
        // major/minor/build ausentes ou zero caem no padrão do Python.
        assert_eq!(
            vc14(Some(1), Some(0), None, Some(0)),
            (
                Status::Desatualizado,
                "14.0.0 (jogos novos exigem 14.40+)".to_string()
            )
        );
        assert_eq!(
            vc14(None, None, None, None),
            (Status::Falta, "não instalado".to_string())
        );
    }

    #[test]
    fn net48_usa_o_release_528040() {
        assert_eq!(
            net48(Some(528040)),
            (Status::Ok, "release 528040".to_string())
        );
        assert_eq!(
            net48(Some(528039)),
            (Status::Falta, "release 528039".to_string())
        );
        assert_eq!(net48(None), (Status::Falta, "release ausente".to_string()));
        assert_eq!(net35(Some(1)), (Status::Ok, "ativo".to_string()));
        assert_eq!(
            net35(None),
            (Status::Falta, "recurso do Windows desativado".to_string())
        );
    }

    #[test]
    fn desktop_pega_a_maior_versao_da_serie() {
        let versoes = vec![
            "7.0.5".to_string(),
            "8.0.1".to_string(),
            "8.0.11".to_string(),
            "9.0.0".to_string(),
        ];
        assert_eq!(desktop(&versoes, 8), (Status::Ok, "8.0.11".to_string()));
        assert_eq!(
            desktop(&versoes, 10),
            (Status::Falta, "não instalado".to_string())
        );
        // A ordem recebida (por `vtuple`) manda; a última é a maior.
        assert_eq!(
            desktop(&["8.0.9".to_string(), "8.0.10".to_string()], 8),
            (Status::Ok, "8.0.10".to_string())
        );
    }

    #[test]
    fn mensagens_de_arquivos_como_o_python() {
        assert_eq!(
            dll(&["msvcr120.dll".to_string()]),
            (Status::Falta, "msvcr120.dll ausente".to_string())
        );
        assert_eq!(dll(&[]), (Status::Ok, "presente".to_string()));
        assert_eq!(
            directx(&[
                "d3dx9_43.dll".to_string(),
                "xinput1_3.dll".to_string(),
                "xaudio2_7.dll".to_string(),
                "d3dx10_43.dll".to_string(),
                "d3dx11_43.dll".to_string(),
            ]),
            (
                Status::Falta,
                "d3dx9_43.dll, xinput1_3.dll, xaudio2_7.dll, d3dx10_43.dll...".to_string()
            )
        );
        assert_eq!(
            openal(&["OpenAL32.dll".to_string()]),
            (Status::Falta, "OpenAL32.dll ausente".to_string())
        );
    }

    #[test]
    fn webview2_vulkan_e_directplay() {
        assert_eq!(
            webview2(Some("120.0.1")),
            (Status::Ok, "120.0.1".to_string())
        );
        assert_eq!(
            webview2(Some("0.0.0.0")),
            (Status::Falta, "não instalado".to_string())
        );
        assert_eq!(webview2(None), (Status::Falta, "não instalado".to_string()));
        assert_eq!(vulkan(true), (Status::Ok, "presente".to_string()));
        assert_eq!(vulkan(false).0, Status::Info);
        assert_eq!(directplay("Enabled"), (Status::Ok, "ativo".to_string()));
        assert_eq!(
            directplay("Disabled"),
            (Status::Falta, "recurso do Windows desativado".to_string())
        );
    }

    #[test]
    fn desinstalador_nao_diferencia_caixa() {
        let nomes = vec!["Microsoft Visual C++ 2008 Redistributable - x64 9.0.30729".to_string()];
        assert_eq!(
            desinstalador(&nomes, r"Visual C\+\+ 2008 .*x64"),
            (Status::Ok, "instalado".to_string())
        );
        assert_eq!(
            desinstalador(&nomes, r"Visual C\+\+ 2005 .*\(x64\)"),
            (Status::Falta, "não instalado".to_string())
        );
        // Expressão inválida não derruba a verificação.
        assert_eq!(
            desinstalador(&nomes, "("),
            (Status::Falta, "não instalado".to_string())
        );
    }

    #[test]
    fn pendentes_ignora_opcional_e_info() {
        let itens = vec![
            item("a", Status::Falta, true, false),
            item("b", Status::Desatualizado, true, false),
            item("c", Status::Falta, true, true),
            item("d", Status::Info, false, false),
            item("e", Status::Ok, true, false),
        ];
        assert_eq!(pendentes(&itens), ["a", "b"]);
    }

    fn item(id: &'static str, status: Status, instalavel: bool, opcional: bool) -> Item {
        Item {
            id,
            nome: "",
            grupo: "",
            status,
            detalhe: String::new(),
            desc: "",
            opcional,
            instalavel,
        }
    }
}
