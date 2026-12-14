//! A tela Jogos: a leitura da máquina e a decisão de estado de cada componente.
//!
//! O catálogo e as decisões puras estão em `dp_core::windows::jogos`; aqui ficam o registro de
//! verdade (via [`Sistema`]), os arquivos do Windows, a lista de programas instalados e o
//! PowerShell. A instalação (download, assinatura e execução) entra na etapa 6 do port.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dp_core::windows::drivers::vtuple;
use dp_core::windows::jogos::{
    desinstalador, desktop, directplay, directx, dll, net35, net48, openal, por_id, vc14, vulkan,
    webview2, xna, Checagem, Componente, Item, Pasta, Status, Tipo, CATALOGO,
};
use dp_core::Erro;

use super::fontes::Acesso;
use super::otimizacao::Sistema;
use super::registro::{Raiz, Valor};

/// As pastas fixas que as verificações olham, com as mesmas regras do Python.
struct Pastas {
    sys64: PathBuf,
    sys32: PathBuf,
    pf: PathBuf,
    pf86: PathBuf,
}

impl Pastas {
    fn do_sistema(s: &dyn Sistema) -> Self {
        let win = s
            .ambiente("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        // Processo 32 bits enxerga SysWOW64 em System32: Sysnative dá o System32 real.
        let sys64 = if s.existe(&win.join("Sysnative")) {
            win.join("Sysnative")
        } else {
            win.join("System32")
        };
        let pf = s
            .ambiente("ProgramW6432")
            .or_else(|| s.ambiente("ProgramFiles"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
        let pf86 = s
            .ambiente("ProgramFiles(x86)")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
        Pastas {
            sys64,
            sys32: win.join("SysWOW64"),
            pf,
            pf86,
        }
    }

    fn caminho(&self, p: Pasta) -> &Path {
        match p {
            Pasta::Sys64 => &self.sys64,
            Pasta::Sys32 => &self.sys32,
            Pasta::Pf => &self.pf,
            Pasta::Pf86 => &self.pf86,
        }
    }
}

fn dword(s: &dyn Sistema, raiz: Raiz, caminho: &str, nome: &str) -> Option<i64> {
    match s.registro().get(raiz, caminho, nome) {
        Some(Valor::Dword(v)) => Some(i64::from(v)),
        Some(Valor::Qword(v)) => i64::try_from(v).ok(),
        _ => None,
    }
}

fn texto(s: &dyn Sistema, raiz: Raiz, caminho: &str, nome: &str) -> Option<String> {
    match s.registro().get(raiz, caminho, nome) {
        Some(Valor::Sz(v)) | Some(Valor::ExpandSz(v)) => Some(v),
        Some(Valor::Dword(v)) => Some(v.to_string()),
        _ => None,
    }
}

/// Os nomes em `DisplayName` das duas chaves de desinstalação (64 bits e WOW64).
fn desinstaladores(s: &dyn Sistema) -> Vec<String> {
    let mut nomes = Vec::new();
    for base in [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        for sub in s.registro().subkeys(Raiz::Hklm, base) {
            let caminho = format!("{base}\\{sub}");
            if let Some(nome) = texto(s, Raiz::Hklm, &caminho, "DisplayName") {
                if !nome.is_empty() {
                    nomes.push(nome);
                }
            }
        }
    }
    nomes
}

fn versoes(caminho: &Path, s: &dyn Sistema) -> Vec<String> {
    let mut nomes = s.subpastas(caminho);
    nomes.sort_by_key(|n| vtuple(Some(n)));
    nomes
}

fn faltando(pasta: &Path, nomes: &[&str], s: &dyn Sistema) -> Vec<String> {
    nomes
        .iter()
        .filter(|n| !s.existe(&pasta.join(n)))
        .map(|n| (*n).to_string())
        .collect()
}

fn checar(s: &dyn Sistema, checagem: Checagem) -> Result<(Status, String), dp_core::Erro> {
    let pastas = Pastas::do_sistema(s);
    Ok(match checagem {
        Checagem::Vc14(arch) => {
            let base = format!(r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\{arch}");
            let wow = base.replacen("SOFTWARE\\", "SOFTWARE\\WOW6432Node\\", 1);
            let mut resultado = (Status::Falta, "não instalado".to_string());
            for caminho in [base, wow] {
                if dword(s, Raiz::Hklm, &caminho, "Installed") == Some(1) {
                    resultado = vc14(
                        Some(1),
                        dword(s, Raiz::Hklm, &caminho, "Major"),
                        dword(s, Raiz::Hklm, &caminho, "Minor"),
                        dword(s, Raiz::Hklm, &caminho, "Bld"),
                    );
                    break;
                }
            }
            resultado
        }
        Checagem::Dll(pasta, nomes) => dll(&faltando(pastas.caminho(pasta), nomes, s)),
        Checagem::Desinstalador(padrao) => desinstalador(&desinstaladores(s), padrao),
        Checagem::Directx => {
            let nomes = [
                "d3dx9_43.dll",
                "d3dx10_43.dll",
                "d3dx11_43.dll",
                "d3dcompiler_43.dll",
                "xinput1_3.dll",
                "xaudio2_7.dll",
            ];
            let mut falta = faltando(&pastas.sys64, &nomes, s);
            falta.extend(
                faltando(&pastas.sys32, &nomes, s)
                    .into_iter()
                    .map(|n| format!("{n} (32 bits)")),
            );
            directx(&falta)
        }
        Checagem::Net35 => net35(dword(
            s,
            Raiz::Hklm,
            r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.5",
            "Install",
        )),
        Checagem::Net48 => net48(dword(
            s,
            Raiz::Hklm,
            r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full",
            "Release",
        )),
        Checagem::Desktop(maior, x86) => {
            let raiz = if x86 { &pastas.pf86 } else { &pastas.pf };
            let pasta = raiz
                .join("dotnet")
                .join("shared")
                .join("Microsoft.WindowsDesktop.App");
            desktop(&versoes(&pasta, s), maior)
        }
        Checagem::Xna => xna(dword(
            s,
            Raiz::Hklm,
            r"SOFTWARE\WOW6432Node\Microsoft\XNA\Framework\v4.0",
            "Installed",
        )),
        Checagem::Openal => {
            let mut falta = faltando(&pastas.sys64, &["OpenAL32.dll"], s);
            falta.extend(faltando(&pastas.sys32, &["OpenAL32.dll"], s));
            openal(&falta)
        }
        Checagem::Webview2 => {
            let g = r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
            let v = texto(s, Raiz::Hklm, g, "pv")
                .or_else(|| texto(s, Raiz::Hkcu, &g.replacen("WOW6432Node\\", "", 1), "pv"));
            webview2(v.as_deref())
        }
        Checagem::Vulkan => vulkan(s.existe(&pastas.sys64.join("vulkan-1.dll"))),
        Checagem::Directplay => {
            let saida = s
                .powershell(
                    "(Get-WindowsOptionalFeature -Online -FeatureName DirectPlay).State",
                    Duration::from_secs(120),
                )
                .unwrap_or_default();
            directplay(&saida)
        }
    })
}

/// `verificar`: a lista da tela Jogos, com o estado de cada componente lido na máquina.
///
/// Uma verificação que falha vira `INFO` com a mensagem do Python ("não foi possível verificar:
/// …"), sem derrubar as outras.
pub fn verificar(s: &dyn Sistema) -> Vec<Item> {
    CATALOGO
        .iter()
        .map(|c| {
            let (status, detalhe) = checar(s, c.checagem)
                .unwrap_or_else(|ex| (Status::Info, format!("não foi possível verificar: {ex}")));
            item_ok(c, status, detalhe)
        })
        .collect()
}

/// O item de um componente com o estado lido (o `verificar` do Python).
fn item_ok(c: &'static Componente, status: Status, detalhe: String) -> Item {
    Item {
        id: c.id,
        nome: c.nome,
        grupo: c.grupo,
        status,
        detalhe,
        desc: c.desc,
        opcional: c.opcional,
        instalavel: c.tipo != dp_core::windows::jogos::Tipo::Info,
    }
}

// --------------------------------------------------------------------------- instalação

/// `RC_OK` dos componentes de jogos (o mesmo do resto do app).
const RC_OK: [i64; 5] = [0, 1638, 1641, 3010, 5100];
const RC_REBOOT: [i64; 2] = [3010, 1641];

/// O resumo de uma instalação de componentes.
#[derive(Debug, Clone, Default)]
pub struct Resumo {
    pub ok: Vec<(String, String)>,
    pub falha: Vec<(String, String)>,
    pub reboot: bool,
}

/// `_baixar`: baixa o pacote do componente para `dl/<id>/`.
pub fn baixar(acesso: &dyn Acesso, c: &Componente, dl: &Path) -> Result<PathBuf, Erro> {
    fs::create_dir_all(dl).map_err(Erro::from)?;
    let pasta = dl.join(c.id);
    if pasta.exists() {
        let _ = fs::remove_dir_all(&pasta);
    }
    fs::create_dir_all(&pasta).map_err(Erro::from)?;
    let url = c
        .url
        .ok_or_else(|| Erro::novo(format!("componente sem URL: {}", c.id)))?;
    let tmp = pasta.join(c.id);
    let final_url = acesso.baixar_para(url, &tmp, Duration::from_secs(300))?;
    let nome = nome_do_download(&final_url, c.id);
    if nome.is_empty() || nome == "." || nome == ".." || nome.contains(['/', '\\']) {
        let _ = fs::remove_file(&tmp);
        return Err(Erro::novo("nome de download fora da pasta de destino"));
    }
    let arq = pasta.join(&nome);
    fs::rename(&tmp, &arq).map_err(Erro::from)?;
    Ok(arq)
}

/// O `Path(urlparse(geturl()).path).name` do Python, com o `.exe` quando não tem ponto.
fn nome_do_download(url: &str, id: &str) -> String {
    let caminho = url.split(['?', '#']).next().unwrap_or(url);
    let nome = caminho.rsplit('/').next().unwrap_or("");
    if nome.is_empty() {
        return format!("{id}.exe");
    }
    if !nome.contains('.') {
        return format!("{nome}.exe");
    }
    nome.to_string()
}

/// `_assinatura_ok`: assinatura válida e do signatário esperado; apaga o que não passar.
fn assinatura_ok(
    sistema: &dyn Sistema,
    acesso: &dyn Acesso,
    arq: &Path,
    assinante: &str,
) -> Result<(), Erro> {
    let (estado, assunto) = acesso.assinatura(arq)?;
    if estado != "Valid" || !assunto.to_lowercase().contains(&assinante.to_lowercase()) {
        let _ = fs::remove_file(arq);
        return Err(Erro::novo(format!(
            "assinatura não confere ({estado}, {}) - arquivo apagado",
            if assunto.is_empty() {
                "sem assinante"
            } else {
                &assunto
            }
        )));
    }
    let curto = assunto.split(',').next().unwrap_or("");
    sistema.log(&format!("  assinatura válida: {curto}"));
    Ok(())
}

fn rodar(sistema: &dyn Sistema, programa: &Path, args: &[String], pasta: Option<&Path>) -> i64 {
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let resultado = match pasta {
        Some(p) => sistema.rodar_em(programa, &refs, p, Duration::from_secs(3600)),
        None => sistema.rodar_com(programa, &refs, Duration::from_secs(3600)),
    };
    resultado.map(|e| e.codigo).unwrap_or(-1)
}

/// `_extrair_zip_seguro`: extrai conferindo caminho, link simbólico, tamanho e CRC.
pub fn extrair_zip(arq: &Path, destino: &Path, max_mb: u64) -> Result<(), Erro> {
    super::zip::extrair_seguro(arq, destino, max_mb)
}

/// Os arquivos com um nome, recursivo (`rglob`).
fn achar(pasta: &Path, nome: &str) -> Option<PathBuf> {
    let mut pilha = vec![pasta.to_path_buf()];
    while let Some(dir) = pilha.pop() {
        let entradas = fs::read_dir(&dir).ok()?;
        for entrada in entradas.flatten() {
            let caminho = entrada.path();
            match entrada.file_type() {
                Ok(t) if t.is_dir() => pilha.push(caminho),
                Ok(_)
                    if caminho
                        .file_name()
                        .is_some_and(|n| n.eq_ignore_ascii_case(nome)) =>
                {
                    return Some(caminho)
                }
                _ => {}
            }
        }
    }
    None
}

/// `instalar_um(cid)`: instala um componente e devolve (sucesso, reiniciar, mensagem).
pub fn instalar_um(
    sistema: &dyn Sistema,
    acesso: &dyn Acesso,
    cid: &str,
    dl: &Path,
) -> Result<(bool, bool, String), Erro> {
    let c = por_id(cid)?;
    if c.tipo == Tipo::Info {
        return Ok((false, false, "não instalável por aqui".into()));
    }
    if c.tipo == Tipo::Dism {
        let dism = sistema.sys32().join("dism.exe");
        let feature = c.feature.unwrap_or("");
        let mut args = vec![
            "/Online".to_string(),
            "/Enable-Feature".to_string(),
            format!("/FeatureName:{feature}"),
            "/All".to_string(),
            "/NoRestart".to_string(),
            "/Quiet".to_string(),
        ];
        let mut rc = rodar(sistema, &dism, &args, None);
        if cid == "directplay" && !RC_OK.contains(&rc) {
            // DirectPlay depende de LegacyComponents.
            args[2] = "/FeatureName:LegacyComponents".to_string();
            let _ = rodar(sistema, &dism, &args, None);
            args[2] = format!("/FeatureName:{feature}");
            rc = rodar(sistema, &dism, &args, None);
        }
        return Ok((
            RC_OK.contains(&rc),
            RC_REBOOT.contains(&rc),
            format!("DISM código {rc}"),
        ));
    }
    sistema.log(&format!("  baixando {}", c.url.unwrap_or("")));
    let arq = baixar(acesso, c, dl)?;
    if c.tipo == Tipo::Openal {
        let pasta = arq.parent().unwrap_or(dl).to_path_buf();
        extrair_zip(&arq, &pasta, 512)?;
        let exe = achar(&pasta, "oalinst.exe")
            .ok_or_else(|| Erro::novo("o oalinst.exe não está no ZIP"))?;
        assinatura_ok(sistema, acesso, &exe, c.signer.unwrap_or(""))?;
        let rc = rodar(sistema, &exe, &["/s".to_string()], exe.parent());
        return Ok((RC_OK.contains(&rc), false, format!("código {rc}")));
    }
    assinatura_ok(sistema, acesso, &arq, c.signer.unwrap_or(""))?;
    if c.tipo == Tipo::Msi {
        let msiexec = sistema.sys32().join("msiexec.exe");
        let args = vec![
            "/i".to_string(),
            arq.to_string_lossy().into_owned(),
            "/qn".to_string(),
            "/norestart".to_string(),
        ];
        let rc = rodar(sistema, &msiexec, &args, None);
        return Ok((
            RC_OK.contains(&rc),
            RC_REBOOT.contains(&rc),
            format!("código {rc}"),
        ));
    }
    if c.tipo == Tipo::Directx {
        let x = arq.parent().unwrap_or(dl).join("x");
        fs::create_dir_all(&x).map_err(Erro::from)?;
        let args = vec!["/Q".to_string(), format!("/T:{}", x.display())];
        let _ = rodar(sistema, &arq, &args, None);
        let setup = x.join("DXSETUP.exe");
        if !setup.exists() {
            return Ok((false, false, "falha ao extrair o DirectX".into()));
        }
        assinatura_ok(sistema, acesso, &setup, "Microsoft")?;
        let rc = rodar(sistema, &setup, &["/silent".to_string()], Some(&x));
        return Ok((
            RC_OK.contains(&rc),
            RC_REBOOT.contains(&rc),
            format!("código {rc}"),
        ));
    }
    let args: Vec<String> = c.args.split_whitespace().map(str::to_string).collect();
    let rc = rodar(sistema, &arq, &args, arq.parent());
    Ok((
        RC_OK.contains(&rc),
        RC_REBOOT.contains(&rc),
        format!("código {rc}"),
    ))
}

/// `instalar(ids)`: instala em sequência e devolve o resumo.
pub fn instalar(sistema: &dyn Sistema, acesso: &dyn Acesso, ids: &[&str], dl: &Path) -> Resumo {
    let mut res = Resumo::default();
    for (n, cid) in ids.iter().enumerate() {
        let nome = por_id(cid).map(|c| c.nome).unwrap_or(cid);
        sistema.log(&format!("\n[{}/{}] {nome}", n + 1, ids.len()));
        let (ok, rb, msg) = match instalar_um(sistema, acesso, cid, dl) {
            Ok(r) => r,
            Err(ex) => (false, false, ex.to_string()),
        };
        sistema.log(&format!("  {}: {}", if ok { "OK" } else { "FALHOU" }, msg));
        if ok {
            res.ok.push((nome.to_string(), msg));
        } else {
            res.falha.push((nome.to_string(), msg));
        }
        res.reboot = res.reboot || rb;
    }
    res
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::{exec, AcessoFalso, SistemaFalso};
    use dp_core::windows::jogos::pendentes;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    /// Os comandos que o `SistemaFalso` registrou: programa e argumentos.
    type Vistas = Arc<Mutex<Vec<(PathBuf, Vec<String>)>>>;

    fn vistas() -> Vistas {
        Arc::new(Mutex::new(Vec::new()))
    }

    fn sys() -> PathBuf {
        Path::new(r"C:\Windows").join("System32")
    }

    fn sys32() -> PathBuf {
        Path::new(r"C:\Windows").join("SysWOW64")
    }

    fn sistema() -> SistemaFalso {
        let s = SistemaFalso::novo();
        s.definir_ambiente("SystemRoot", r"C:\Windows");
        s.definir_ambiente("ProgramFiles", r"C:\Program Files");
        s.definir_ambiente("ProgramFiles(x86)", r"C:\Program Files (x86)");
        s
    }

    fn item<'a>(itens: &'a [Item], id: &str) -> &'a Item {
        itens.iter().find(|i| i.id == id).unwrap()
    }

    #[test]
    fn verifica_registro_arquivos_e_lista_de_programas() {
        let s = sistema();
        // VC++ 2022 x64 desatualizado e x86 atualizado.
        s.registro_falso().definir(
            Raiz::Hklm,
            r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64",
            "Installed",
            Valor::Dword(1),
        );
        for (nome, valor) in [("Major", 14), ("Minor", 38), ("Bld", 33104)] {
            s.registro_falso().definir(
                Raiz::Hklm,
                r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64",
                nome,
                Valor::Dword(valor),
            );
        }
        s.registro_falso().definir(
            Raiz::Hklm,
            r"SOFTWARE\WOW6432Node\Microsoft\VisualStudio\14.0\VC\Runtimes\x86",
            "Installed",
            Valor::Dword(1),
        );
        for (nome, valor) in [("Major", 14), ("Minor", 44), ("Bld", 0)] {
            s.registro_falso().definir(
                Raiz::Hklm,
                r"SOFTWARE\WOW6432Node\Microsoft\VisualStudio\14.0\VC\Runtimes\x86",
                nome,
                Valor::Dword(valor),
            );
        }
        // DirectX: tudo menos um arquivo de 32 bits.
        for nome in [
            "d3dx9_43.dll",
            "d3dx10_43.dll",
            "d3dx11_43.dll",
            "d3dcompiler_43.dll",
            "xinput1_3.dll",
            "xaudio2_7.dll",
        ] {
            s.criar_arquivo(sys().join(nome));
            if nome != "xaudio2_7.dll" {
                s.criar_arquivo(sys32().join(nome));
            }
        }
        // .NET 4.8 e 3.5.
        s.registro_falso().definir(
            Raiz::Hklm,
            r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full",
            "Release",
            Valor::Dword(528372),
        );
        s.registro_falso().definir(
            Raiz::Hklm,
            r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.5",
            "Install",
            Valor::Dword(1),
        );
        // .NET Desktop Runtime 8: a versão maior fica na última pasta (ordem numérica).
        let desktop = Path::new(r"C:\Program Files")
            .join("dotnet")
            .join("shared")
            .join("Microsoft.WindowsDesktop.App");
        s.definir_subpastas(&desktop, &["8.0.9", "8.0.10", "9.0.0", "7.0.1"]);
        // WebView2 no HKCU (sem WOW6432Node).
        s.registro_falso().definir(
            Raiz::Hkcu,
            r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
            "pv",
            Valor::Sz("120.0.0.0".into()),
        );
        // Lista de programas instalados: os dois Visual C++ antigos.
        s.registro_falso().definir_subchaves(
            Raiz::Hklm,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            &["{1}", "{2}"],
        );
        s.registro_falso().definir(
            Raiz::Hklm,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{1}",
            "DisplayName",
            Valor::Sz("Microsoft Visual C++ 2008 Redistributable - x64 9.0.30729".into()),
        );
        s.registro_falso().definir(
            Raiz::Hklm,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{2}",
            "DisplayName",
            Valor::Sz("Microsoft Visual C++ 2005 Redistributable".into()),
        );
        // Vulkan presente; OpenAL só em 64 bits (falta o de 32).
        s.criar_arquivo(sys().join("vulkan-1.dll"));
        s.criar_arquivo(sys().join("OpenAL32.dll"));
        s.com_powershell(|script, _| {
            if script.contains("DirectPlay") {
                Ok("Disabled".to_string())
            } else {
                Ok(String::new())
            }
        });

        let itens = verificar(&s);
        assert_eq!(itens.len(), 23);
        let esperado = [
            ("vc2022x64", Status::Desatualizado),
            ("vc2022x86", Status::Ok),
            ("vc2013x64", Status::Falta),
            ("directx", Status::Falta),
            ("net35", Status::Ok),
            ("net48", Status::Ok),
            ("wdr8x64", Status::Ok),
            ("wdr8x86", Status::Falta),
            ("wdr10x64", Status::Falta),
            ("vc2008x64", Status::Ok),
            ("vc2005x86", Status::Ok),
            ("webview2", Status::Ok),
            ("vulkan", Status::Ok),
            ("openal", Status::Falta),
            ("directplay", Status::Falta),
        ];
        for (id, st) in esperado {
            assert_eq!(item(&itens, id).status, st, "{id}");
        }
        assert_eq!(item(&itens, "directx").detalhe, "xaudio2_7.dll (32 bits)");
        assert_eq!(item(&itens, "wdr8x64").detalhe, "8.0.10");
        assert_eq!(
            item(&itens, "vc2022x64").detalhe,
            "14.38.33104 (jogos novos exigem 14.40+)"
        );
        assert_eq!(
            pendentes(&itens),
            [
                "vc2022x64",
                "vc2013x64",
                "vc2013x86",
                "vc2012x64",
                "vc2012x86",
                "vc2010x64",
                "vc2010x86",
                "vc2008x86",
                "vc2005x64",
                "directx",
                "wdr8x86",
                "wdr10x64",
                "xna40",
                "openal",
            ]
        );
    }

    #[test]
    fn falha_do_powershell_vira_info_sem_derrubar_os_outros() {
        let s = sistema();
        s.com_powershell(|_, _| Err(dp_core::Erro::novo("cmdlet não existe")));
        let itens = verificar(&s);
        // O `_directplay` do Python engole a exceção e responde FALTA.
        assert_eq!(item(&itens, "directplay").status, Status::Falta);
        // Vulkan ausente é só informe.
        assert_eq!(item(&itens, "vulkan").status, Status::Info);
    }

    #[test]
    fn sysnative_vence_quando_existe() {
        // O processo 32 bits usa Sysnative para chegar ao System32 real.
        let s = sistema();
        let win = Path::new(r"C:\Windows");
        s.criar_arquivo(win.join("Sysnative"));
        s.criar_arquivo(win.join("Sysnative").join("vulkan-1.dll"));
        let itens = verificar(&s);
        assert_eq!(item(&itens, "vulkan").status, Status::Ok);
        // O mesmo arquivo em System32 não é visto quando Sysnative existe.
        let s2 = sistema();
        s2.criar_arquivo(win.join("Sysnative"));
        s2.criar_arquivo(win.join("Sysnative").join("dummy"));
        s2.criar_arquivo(win.join("System32").join("vulkan-1.dll"));
        let itens2 = verificar(&s2);
        assert_eq!(item(&itens2, "vulkan").status, Status::Info);
    }

    #[test]
    fn baixa_para_a_pasta_do_componente_sem_escapar() {
        let raiz = std::env::temp_dir().join(crate::windows::texto::nome_temporario("dp_jg_dl_"));
        let a = AcessoFalso::novo();
        a.responder("vc_redist.x64.exe", b"MZ dados");
        let c = por_id("vc2022x64").unwrap();
        let arq = baixar(&a, c, &raiz).unwrap();
        assert_eq!(arq, raiz.join("vc2022x64").join("vc_redist.x64.exe"));
        assert_eq!(fs::read(&arq).unwrap(), b"MZ dados");
        let _ = fs::remove_dir_all(&raiz);
    }

    #[test]
    fn assinatura_errada_apaga_o_componente() {
        let raiz = std::env::temp_dir().join(crate::windows::texto::nome_temporario("dp_jg_ass_"));
        let a = AcessoFalso::novo();
        a.responder("vc_redist.x64.exe", b"MZ dados");
        a.powershell(
            "Get-AuthenticodeSignature",
            r#"{"st":"Valid","sub":"CN=Outra Empresa"}"#,
        );
        let s = sistema();
        let arq = baixar(&a, por_id("vc2022x64").unwrap(), &raiz).unwrap();
        let erro = instalar_um(&s, &a, "vc2022x64", &raiz).unwrap_err();
        assert!(erro.to_string().contains("assinatura não confere"));
        assert!(!arq.exists());
        let _ = fs::remove_dir_all(&raiz);
    }

    fn raiz(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(crate::windows::texto::nome_temporario(&format!(
            "dp_jg_{nome}_"
        )));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn directplay_reinstala_com_legacy_components() {
        let s = sistema();
        let vistas = vistas();
        let v = Arc::clone(&vistas);
        s.com_comandos(move |prog, args| {
            let n = {
                let mut v = v.lock().unwrap();
                v.push((
                    prog.to_path_buf(),
                    args.iter().map(|a| a.to_string()).collect(),
                ));
                v.len()
            };
            // A primeira tentativa falha; depois do LegacyComponents, o DirectPlay entra.
            let rc = if n == 1 { 1 } else { 0 };
            Ok(exec(rc, ""))
        });
        let a = AcessoFalso::novo();
        let (ok, rb, msg) = instalar_um(&s, &a, "directplay", &raiz("dism")).unwrap();
        assert!(ok);
        assert!(!rb);
        assert_eq!(msg, "DISM código 0");
        let vistas = vistas.lock().unwrap();
        assert_eq!(vistas.len(), 3);
        assert!(vistas[1].1[2].ends_with("LegacyComponents"));
        assert!(vistas[2].1[2].ends_with("DirectPlay"));
    }

    #[test]
    fn msi_roda_o_msiexec_com_o_arquivo_baixado() {
        let raiz = raiz("msi");
        let a = AcessoFalso::novo();
        a.responder("xnafx40_redist.msi", b"MZ instalador");
        a.powershell(
            "Get-AuthenticodeSignature",
            r#"{"st":"Valid","sub":"CN=Microsoft Corporation"}"#,
        );
        let s = sistema();
        let vistas = vistas();
        let v = Arc::clone(&vistas);
        s.com_comandos(move |prog, args| {
            v.lock().unwrap().push((
                prog.to_path_buf(),
                args.iter().map(|a| a.to_string()).collect(),
            ));
            Ok(exec(0, ""))
        });
        let (ok, rb, msg) = instalar_um(&s, &a, "xna40", &raiz).unwrap();
        assert!(ok);
        assert!(!rb);
        assert_eq!(msg, "código 0");
        let vistas = vistas.lock().unwrap();
        assert_eq!(vistas.len(), 1);
        assert!(vistas[0].0.ends_with("msiexec.exe"));
        assert_eq!(vistas[0].1[0], "/i");
        assert!(vistas[0].1[1].ends_with("xnafx40_redist.msi"));
        assert_eq!(&vistas[0].1[2..], ["/qn", "/norestart"]);
        let _ = fs::remove_dir_all(&raiz);
    }

    #[test]
    fn exe_roda_com_os_argumentos_do_catalogo() {
        let raiz = raiz("exe");
        let a = AcessoFalso::novo();
        a.responder("vc_redist.x64.exe", b"MZ instalador");
        a.powershell(
            "Get-AuthenticodeSignature",
            r#"{"st":"Valid","sub":"CN=Microsoft Corporation"}"#,
        );
        let s = sistema();
        let vistas = vistas();
        let v = Arc::clone(&vistas);
        s.com_comandos(move |prog, args| {
            v.lock().unwrap().push((
                prog.to_path_buf(),
                args.iter().map(|a| a.to_string()).collect(),
            ));
            Ok(exec(0, ""))
        });
        let (ok, rb, msg) = instalar_um(&s, &a, "vc2022x64", &raiz).unwrap();
        assert!(ok);
        assert!(!rb);
        assert_eq!(msg, "código 0");
        let vistas = vistas.lock().unwrap();
        assert_eq!(vistas.len(), 1);
        assert!(vistas[0].0.ends_with("vc_redist.x64.exe"));
        assert_eq!(vistas[0].1, ["/install", "/quiet", "/norestart"]);
        let _ = fs::remove_dir_all(&raiz);
    }
}
