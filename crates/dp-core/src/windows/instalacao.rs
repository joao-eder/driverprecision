//! As regras da instalação: argumentos seguros, códigos de saída e a conferência da versão.
//!
//! É a parte pura do `instalar_um`/`_argv_seguro`/`conferir_versao` do Python. Quem cria o
//! processo e confere a assinatura é o `dp-platform` (`windows/instalacao.rs`), atrás da trait
//! `Sistema`/`Acesso`.

use std::path::{Path, PathBuf};

use regex::Regex;

use crate::Erro;

use super::drivers::{nv_de_windows, vcmp, Candidato, Origem};

/// `RC_OK` do `driverprecision.py`.
pub const RC_OK: [i64; 5] = [0, 1638, 1641, 3010, 5100];
/// `RC_REBOOT`: os códigos que pedem reinício.
pub const RC_REBOOT: [i64; 2] = [3010, 1641];
/// Os executáveis do sistema aceitos fora do pacote (`_EXES_SISTEMA`).
pub const EXES_SISTEMA: [&str; 2] = ["msiexec", "pnputil"];

/// Os códigos que contam como sucesso para um candidato.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Codigos {
    pub ok: Vec<i64>,
    pub reboot: Vec<i64>,
}

impl Codigos {
    pub fn aceita(&self, rc: i64) -> bool {
        self.ok.contains(&rc)
    }

    pub fn reinicia(&self, rc: i64) -> bool {
        self.reboot.contains(&rc)
    }
}

/// `codigos` do Python: cada fonte tem os seus códigos de sucesso/reinício.
pub fn codigos(c: &Candidato) -> Codigos {
    let cid = c.cid.as_str();
    let mut ok: Vec<i64> = RC_OK.to_vec();
    let mut reboot: Vec<i64> = RC_REBOOT.to_vec();
    if c.origem == Origem::Nvidia {
        ok.push(1); // `RC_OK or rc == 1`
    } else if cid.starts_with("DELL:") {
        ok.extend([2]);
        reboot.push(2); // o Dell pede reinício com 2
    } else if cid.starts_with("LEN:") {
        if let Some(lista) = c.install_rc.as_deref() {
            for n in Regex::new(r"-?\d+")
                .expect("regex de install_rc")
                .find_iter(lista)
            {
                if let Ok(v) = n.as_str().parse::<i64>() {
                    if !ok.contains(&v) {
                        ok.push(v);
                    }
                }
            }
        }
    }
    Codigos { ok, reboot }
}

/// O comando direto de NVIDIA/Dell/HP (o Lenovo e o Catálogo montam o argv de outro jeito).
pub fn comando_do(c: &Candidato, arq: &Path, pasta: &Path) -> Option<Vec<String>> {
    let arq = arq.to_string_lossy().into_owned();
    if c.origem == Origem::Nvidia {
        return Some(vec![arq, "-s".into(), "-noreboot".into(), "-noeula".into()]);
    }
    if c.cid.starts_with("DELL:") {
        return Some(vec![
            arq,
            "/s".into(),
            format!("/l={}", pasta.join("dup.log").display()),
        ]);
    }
    if c.origem == Origem::Oem && c.cid.starts_with("HP:") {
        return Some(vec![arq, "/s".into()]);
    }
    None
}

/// `_argv_seguro`: transforma a linha de comando do descritor em argv, sem shell.
///
/// Aqui ficam só as recusas e a tokenização; o executável (confinamento ao pacote e assinatura)
/// é resolvido pela plataforma, que chama [`argv_bruto`] primeiro.
pub fn argv_bruto(cmd: &str, pasta: &Path) -> Result<Vec<String>, Erro> {
    let shell = Regex::new(r"[&|<>^\r\n]").expect("regex de shell");
    if shell.is_match(cmd) {
        return Err(Erro::novo(
            "comando do catálogo contém sintaxe de shell não permitida",
        ));
    }
    if cmd.matches('"').count() % 2 == 1 {
        return Err(Erro::novo("comando do catálogo com aspas desbalanceadas"));
    }
    let vars = Regex::new(r"%([^%]*)%").expect("regex de variáveis");
    for cap in vars.captures_iter(cmd) {
        if &cap[1] != "PACKAGEPATH" {
            return Err(Erro::novo(format!(
                "variável de ambiente não permitida no comando do catálogo: %{}%",
                &cap[1]
            )));
        }
    }
    let token = Regex::new(r#"(?:[^\s"]|"[^"]*")+"#).expect("regex de token");
    let sem_aspas = Regex::new(r#""([^"]*)""#).expect("regex de aspas");
    let argv: Vec<String> = token
        .find_iter(cmd)
        .map(|m| {
            sem_aspas
                .replace_all(m.as_str(), "$1")
                .replace("%PACKAGEPATH%", &pasta.to_string_lossy())
        })
        .filter(|a| !a.is_empty())
        .collect();
    if argv.is_empty() {
        return Err(Erro::novo("comando do catálogo vazio"));
    }
    Ok(argv)
}

/// `_exe_sistema`: o caminho no `System32`, com `.exe` quando falta.
pub fn exe_sistema(sys32: &Path, nome: &str) -> PathBuf {
    let nome = if nome.to_lowercase().ends_with(".exe") {
        nome.to_string()
    } else {
        format!("{nome}.exe")
    };
    sys32.join(nome)
}

/// O `comando_do_catalogo` do Python: `pnputil /add-driver <pasta>\*.inf /subdirs /install`.
pub fn comando_catalogo(pnputil: &Path, extraido: &Path) -> Vec<String> {
    vec![
        pnputil.to_string_lossy().into_owned(),
        "/add-driver".into(),
        extraido.join("*.inf").to_string_lossy().into_owned(),
        "/subdirs".into(),
        "/install".into(),
    ]
}

/// O `PS_WU_INSTALL` com os IDs já citados.
pub const PS_WU_INSTALL: &str = r#"
$ErrorActionPreference='Stop'
$ids=@(%IDS%)
$s=New-Object -ComObject Microsoft.Update.Session; $q=$s.CreateUpdateSearcher()
$mu=(New-Object -ComObject Microsoft.Update.ServiceManager).Services | Where-Object { $_.ServiceID -eq '7971f918-a847-4430-9279-4a52d1efe18d' }
if($mu){ $q.ServerSelection=3; $q.ServiceID=$mu.ServiceID }
$r=$q.Search("IsInstalled=0 and Type='Driver'")
$col=New-Object -ComObject Microsoft.Update.UpdateColl
foreach($u in $r.Updates){ if($ids -contains $u.Identity.UpdateID){ [void]$col.Add($u) } }
if($col.Count -eq 0){ 'nenhum'; exit }
$d=$s.CreateUpdateDownloader(); $d.Updates=$col; [void]$d.Download()
$i=$s.CreateUpdateInstaller(); $i.Updates=$col; $res=$i.Install()
"resultado=$($res.ResultCode) reboot=$($res.RebootRequired)"
"#;

/// O `PS_WU_INSTALL` para um CID `WU:<id>`.
pub fn script_wu(cid: &str) -> String {
    let id = cid.split_once(':').map(|(_, r)| r).unwrap_or(cid);
    PS_WU_INSTALL.replace("%IDS%", &format!("'{}'", id.replace('\'', "''")))
}

/// O resultado do `PS_WU_INSTALL`: `resultado=2 reboot=False`.
pub fn ler_resultado_wu(saida: &str) -> (bool, bool) {
    let re = Regex::new(r"resultado=(\d+) reboot=(\w+)").expect("regex do WU");
    match re.captures(saida) {
        Some(c) => (
            matches!(&c[1], "2" | "3"),
            c[2].eq_ignore_ascii_case("true"),
        ),
        None => (false, false),
    }
}

/// A mensagem do `conferir_versao` quando a versão não é a esperada.
pub fn conferir_versao(agora: &str, c: &Candidato, msg: &str) -> (bool, String) {
    let converte = |v: &str| {
        if c.origem == Origem::Nvidia {
            nv_de_windows(Some(v))
        } else {
            v.to_string()
        }
    };
    let alvo = c.versao.clone().unwrap_or_default();
    if !agora.is_empty() && vcmp(Some(&converte(agora)), Some(&converte(&alvo))) == Some(0) {
        return (true, format!("{msg} (conferido: {agora})"));
    }
    if c.origem == Origem::Nvidia {
        let atual = nv_de_windows(if agora.is_empty() { None } else { Some(agora) });
        return (
            false,
            format!(
                "o driver de vídeo continua {}: o instalador da NVIDIA não concluiu a troca para {}. \
                 Reinicie e verifique de novo; se continuar, instale pelo nvidia.com.",
                if atual.is_empty() { "?" } else { &atual },
                c.nv_version.clone().unwrap_or_default()
            ),
        );
    }
    (
        false,
        format!(
            "o Windows manteve o driver {} em vez do {} do fabricante do PC. \
             Para trocar: Gerenciador de Dispositivos > o aparelho > Desinstalar dispositivo (marque \
             'Tentar remover o driver') e rode a instalação de novo. Ligue também o ajuste \
             'Windows Update não troca drivers' para ele não voltar.",
            if agora.is_empty() { "?" } else { agora },
            alvo
        ),
    )
}

/// A mensagem de assinatura inválida (`baixar_um`), com o tamanho e o tipo do arquivo.
pub fn assinatura_invalida(estado: &str, tamanho: u64, inicio: &[u8]) -> String {
    let tipo = if inicio != b"MZ" {
        "não é um programa (o servidor devolveu outra coisa)"
    } else {
        "programa sem assinatura válida"
    };
    format!(
        "assinatura digital inválida ({estado}; {:.1} MB; {tipo}) - arquivo apagado",
        tamanho as f64 / 1e6
    )
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::drivers::{Nivel, Tipo};

    fn cand(cid: &str, origem: Origem) -> Candidato {
        Candidato {
            cid: cid.into(),
            origem,
            nivel: Nivel::Exato,
            tipo: Tipo::Driver,
            ..Candidato::default()
        }
    }

    #[test]
    fn argv_sem_shell_e_com_packagetype() {
        let argv = argv_bruto(
            r#""setup.exe" /S /DIR="%PACKAGEPATH%\pasta com espaço""#,
            Path::new(r"C:\x"),
        )
        .unwrap();
        assert_eq!(
            argv,
            vec!["setup.exe", "/S", r#"/DIR=C:\x\pasta com espaço"#]
        );
    }

    #[test]
    fn argv_recusa_shell_aspas_e_variaveis() {
        for cmd in ["a & b", "a | b", "a > b", "a ^ b", "a\nb", "\"a"] {
            assert!(argv_bruto(cmd, Path::new("x")).is_err(), "{cmd}");
        }
        let erro = argv_bruto("%WINDIR%\\x.exe", Path::new("x")).unwrap_err();
        assert!(erro.to_string().contains("não permitida"));
        assert!(argv_bruto("%PACKAGEPATH%\\x.exe", Path::new("C:\\p")).is_ok());
        assert!(argv_bruto("   ", Path::new("x")).is_err());
    }

    #[test]
    fn os_codigos_de_cada_fonte() {
        assert!(codigos(&cand("NV:1", Origem::Nvidia)).aceita(1));
        let dell = codigos(&cand("DELL:1", Origem::Oem));
        assert!(dell.aceita(2));
        assert!(dell.reinicia(2));
        let mut len = cand("LEN:1", Origem::Oem);
        len.install_rc = Some("0 3 -1".into());
        let len = codigos(&len);
        assert!(len.aceita(3) && len.aceita(-1));
        assert!(!len.reinicia(3));
    }

    #[test]
    fn o_script_do_windows_update_e_o_mesmo_do_python() {
        let py = include_str!("../../../../driverprecision.py");
        let inicio = py.find("PS_WU_INSTALL = r\"\"\"").expect("PS_WU_INSTALL");
        let corpo = &py[inicio + "PS_WU_INSTALL = r\"\"\"".len()..];
        let fim = corpo.find("\"\"\"").expect("fim do script");
        assert_eq!(
            PS_WU_INSTALL.trim_matches('\n'),
            corpo[..fim].trim_matches('\n')
        );
    }

    #[test]
    fn o_script_do_windows_update_cita_o_id() {
        let script = script_wu("WU:abc-123");
        assert!(script.contains("$ids=@('abc-123')"));
        assert_eq!(ler_resultado_wu("resultado=2 reboot=False"), (true, false));
        assert_eq!(ler_resultado_wu("resultado=3 reboot=True"), (true, true));
        assert_eq!(ler_resultado_wu("nenhum"), (false, false));
    }

    #[test]
    fn conferir_versao_igual_e_a_mensagem_do_python() {
        let mut c = cand("LEN:1", Origem::Oem);
        c.versao = Some("6.0.9049.1".into());
        assert!(conferir_versao("6.0.9049.1", &c, "ok").0);
        let (ok, msg) = conferir_versao("6.0.9600.1", &c, "ok");
        assert!(!ok);
        assert!(msg.contains("manteve"));
    }

    #[test]
    fn assinatura_invalida_distingue_programa_de_outra_coisa() {
        assert!(
            assinatura_invalida("NotSigned", 2_000_000, b"MZ").contains("programa sem assinatura")
        );
        assert!(assinatura_invalida("NotSigned", 2_000_000, b"<h").contains("não é um programa"));
    }
}
