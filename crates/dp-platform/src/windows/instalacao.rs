//! A instalação de verdade: baixar, extrair, rodar sem shell e conferir a versão.
//!
//! O `_argv_seguro` do Python vira [`argv_seguro`]: o descritor do catálogo só pode apontar para
//! um `.exe` dentro do pacote (assinado) ou para `msiexec`/`pnputil` do `System32`. Nada passa
//! pelo `cmd.exe`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dp_core::windows::drivers::{Candidato, Origem, Tipo};
use dp_core::windows::instalacao::{
    argv_bruto, codigos, comando_catalogo, comando_do, conferir_versao, exe_sistema,
    ler_resultado_wu, script_wu, EXES_SISTEMA,
};
use dp_core::Erro;

use super::download::baixar_um;
use super::fontes::Acesso;
use super::otimizacao::Sistema;

/// O resumo de uma instalação em lote.
#[derive(Debug, Clone, Default)]
pub struct Resumo {
    pub ok: Vec<(Candidato, String)>,
    pub falha: Vec<(Candidato, String)>,
    pub reboot: bool,
}

/// `_dec`: UTF-8 quando dá; senão a página do console, sem falhar.
fn decodifica(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let nulos = bytes.iter().filter(|&&b| b == 0).count();
    if nulos > bytes.len() / 4 {
        let texto: String = bytes
            .chunks_exact(2)
            .map(|par| u16::from_le_bytes([par[0], par[1]]))
            .map(|u| char::from_u32(u32::from(u)).unwrap_or('\u{fffd}'))
            .collect();
        return texto.replace('\0', "");
    }
    match std::str::from_utf8(bytes) {
        Ok(texto) => texto.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// O `_run` do Python: roda, registra a saída e devolve o código.
fn rodar(
    sistema: &dyn Sistema,
    programa: &Path,
    args: &[String],
    pasta: &Path,
) -> Result<i64, Erro> {
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let execucao = sistema.rodar_em(programa, &refs, pasta, Duration::from_secs(3600))?;
    let mut saida = decodifica(&execucao.stdout);
    saida.push_str(&decodifica(&execucao.stderr));
    let saida = saida.trim();
    if !saida.is_empty() {
        let inicio = saida.len().saturating_sub(800);
        sistema.log(&format!("  {}", &saida[inicio..]));
    }
    Ok(execucao.codigo)
}

/// `_argv_seguro`: valida a linha do descritor e devolve `[exe, args...]`.
pub fn argv_seguro(
    sistema: &dyn Sistema,
    acesso: &dyn Acesso,
    cmd: &str,
    pasta: &Path,
) -> Result<Vec<String>, Erro> {
    let argv = argv_bruto(cmd, pasta)?;
    let raiz = pasta
        .canonicalize()
        .map_err(|_| Erro::novo(format!("pasta do pacote não existe: {}", pasta.display())))?;
    let primeiro = argv[0].replace('\\', std::path::MAIN_SEPARATOR_STR);
    let mut exe = PathBuf::from(primeiro);
    let base = exe
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let base = base.strip_suffix(".exe").unwrap_or(&base).to_string();
    if !exe.is_absolute() && exe.components().count() == 1 && EXES_SISTEMA.contains(&base.as_str())
    {
        exe = exe_sistema(&sistema.sys32(), &base);
    } else if !exe.is_absolute() {
        exe = pasta.join(exe);
    }
    let exe = exe.canonicalize().map_err(|_| {
        Erro::novo(format!(
            "executável do catálogo não existe no pacote: {}",
            exe.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        ))
    })?;
    let nome = exe
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let nome = nome.strip_suffix(".exe").unwrap_or(&nome).to_string();
    // `_exe_sistema(nome).resolve().parent`: o System32 resolvido, com ou sem o executável presente.
    let pai_sistema = sistema.sys32().canonicalize().ok();
    let do_sistema =
        EXES_SISTEMA.contains(&nome.as_str()) && pai_sistema.as_deref() == exe.parent();
    if !do_sistema {
        if !exe.starts_with(&raiz) {
            return Err(Erro::novo("executável do catálogo fora da pasta do pacote"));
        }
        let sufixo = exe
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if sufixo != "exe" {
            return Err(Erro::novo(format!(
                "tipo de arquivo não permitido como executável: {}",
                if sufixo.is_empty() {
                    "(sem extensão)".to_string()
                } else {
                    sufixo
                }
            )));
        }
        if !exe.is_file() {
            return Err(Erro::novo(format!(
                "executável do catálogo não existe no pacote: {}",
                exe.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            )));
        }
        let (estado, _) = acesso.assinatura(&exe)?;
        if estado != "Valid" {
            return Err(Erro::novo(format!(
                "executável extraído sem assinatura válida ({}): {}",
                if estado.is_empty() {
                    "indeterminada"
                } else {
                    &estado
                },
                exe.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            )));
        }
    }
    let mut saida = vec![exe.to_string_lossy().into_owned()];
    saida.extend(argv.into_iter().skip(1));
    Ok(saida)
}

/// Os `.inf` de uma pasta, recursivo (o `rglob("*.inf")`).
fn infs(pasta: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut pilha = vec![pasta.to_path_buf()];
    while let Some(dir) = pilha.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        for entrada in entradas.flatten() {
            let caminho = entrada.path();
            match entrada.file_type() {
                Ok(t) if t.is_dir() => pilha.push(caminho),
                Ok(_)
                    if caminho
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("inf")) =>
                {
                    out.push(caminho)
                }
                _ => {}
            }
        }
    }
    out
}

/// O `ponto_restauracao` do Python.
pub fn ponto_restauracao(sistema: &dyn Sistema) -> (bool, String) {
    let script =
        "$ErrorActionPreference='Stop';Checkpoint-Computer -Description 'DriverPrecision' \
                  -RestorePointType MODIFY_SETTINGS; 'ok'";
    match sistema.powershell(script, Duration::from_secs(600)) {
        Ok(saida) => (saida.contains("ok"), saida),
        Err(ex) => {
            let texto = ex.to_string();
            let curto: String = texto
                .split(" At line:")
                .next()
                .unwrap_or("")
                .chars()
                .take(300)
                .collect();
            (false, curto)
        }
    }
}

/// `versao_instalada`: a versão que ficou no dispositivo, ou vazio.
pub fn versao_instalada(sistema: &dyn Sistema, instance_id: &str) -> String {
    let ps = format!(
        "(Get-PnpDeviceProperty -InstanceId '{}' -KeyName DEVPKEY_Device_DriverVersion -ErrorAction Stop).Data",
        instance_id.replace('\'', "''")
    );
    match sistema.powershell(&ps, Duration::from_secs(60)) {
        Ok(saida) => saida.trim().lines().last().unwrap_or("").trim().to_string(),
        Err(_) => String::new(),
    }
}

/// `conferir_versao`: relê a versão instalada e compara com a esperada.
pub fn conferir_versao_instalada(
    sistema: &dyn Sistema,
    c: &Candidato,
    msg: &str,
) -> (bool, String) {
    let alvo = c.alvo_id.as_deref().unwrap_or("");
    let agora = versao_instalada(sistema, alvo);
    conferir_versao(&agora, c, msg)
}

/// `instalar_um`: devolve (sucesso, precisa reiniciar, mensagem).
pub fn instalar_um(
    sistema: &dyn Sistema,
    acesso: &dyn Acesso,
    c: &Candidato,
    saida: &Path,
) -> Result<(bool, bool, String), Erro> {
    if c.tipo == Tipo::Firmware {
        return Ok((
            false,
            false,
            "BIOS/firmware não é instalado automaticamente".into(),
        ));
    }
    if let Some(manual) = c.manual.as_deref().filter(|m| !m.is_empty()) {
        return Ok((
            false,
            false,
            format!("não instalado automaticamente: {manual}"),
        ));
    }
    if c.origem == Origem::Wu {
        let out = sistema.powershell(&script_wu(&c.cid), Duration::from_secs(3600))?;
        let (ok, reboot) = ler_resultado_wu(&out);
        return Ok((
            ok,
            reboot,
            format!(
                "Windows Update: {}",
                if out.is_empty() { "sem resposta" } else { &out }
            ),
        ));
    }
    let Some(arq) = baixar_um(sistema, acesso, c, saida)? else {
        return Ok((false, false, "fonte sem download direto".into()));
    };
    let pasta = arq.parent().unwrap_or(saida).to_path_buf();
    let codigo = codigos(c);
    if c.origem == Origem::Nvidia {
        // O Python não imprime "executando" no instalador da NVIDIA (o `_run` já mostra a saída).
        let argv = comando_do(c, &arq, &pasta).expect("comando da NVIDIA");
        let rc = rodar(sistema, &PathBuf::from(&argv[0]), &argv[1..], &pasta)?;
        return Ok((
            codigo.aceita(rc),
            codigo.reinicia(rc),
            format!("instalador da NVIDIA: código {rc}"),
        ));
    }
    if c.origem == Origem::Catalogo {
        let extraido = pasta.join("extraido");
        // O Python chama o `expand` e não olha o código: o que vale é ter `.inf` no fim.
        let _ = acesso.expandir(&arq, &extraido);
        if infs(&extraido).is_empty() {
            return Ok((false, false, "pacote do Catalog sem .inf".into()));
        }
        let pnputil = exe_sistema(&sistema.sys32(), "pnputil.exe");
        let argv = comando_catalogo(&pnputil, &extraido);
        let rc = rodar(sistema, &PathBuf::from(&argv[0]), &argv[1..], &pasta)?;
        if rc == 259 {
            return Ok((
                false,
                false,
                "o Windows manteve o driver atual (já é igual ou melhor que o do pacote)".into(),
            ));
        }
        return Ok((
            codigo.aceita(rc),
            codigo.reinicia(rc),
            format!("pnputil código {rc}"),
        ));
    }
    if c.cid.starts_with("LEN:") {
        if let Some(extrair) = c.extrair.as_deref().filter(|e| !e.is_empty()) {
            let argv = argv_seguro(sistema, acesso, extrair, &pasta)?;
            let _ = rodar(sistema, Path::new(&argv[0]), &argv[1..], &pasta);
        }
        let argv = argv_seguro(sistema, acesso, c.install.as_deref().unwrap_or(""), &pasta)?;
        sistema.log(&format!("  executando: {}", argv.join(" ")));
        let rc = rodar(sistema, Path::new(&argv[0]), &argv[1..], &pasta)?;
        return Ok((
            codigo.aceita(rc),
            codigo.reinicia(rc),
            format!("código de saída {rc}"),
        ));
    }
    // O `else` do Python (HP softpaq): o pacote roda com `/s`.
    let argv = comando_do(c, &arq, &pasta)
        .unwrap_or_else(|| vec![arq.to_string_lossy().into_owned(), "/s".to_string()]);
    sistema.log(&format!("  executando: {}", argv.join(" ")));
    let rc = rodar(sistema, Path::new(&argv[0]), &argv[1..], &pasta)?;
    Ok((
        codigo.aceita(rc),
        codigo.reinicia(rc),
        format!("código de saída {rc}"),
    ))
}

/// `instalar_lista`: instala em sequência, sem perguntar (quem chama já confirmou).
pub fn instalar_lista(
    sistema: &dyn Sistema,
    acesso: &dyn Acesso,
    cs: &[Candidato],
    saida: &Path,
) -> Resumo {
    let mut res = Resumo::default();
    for (n, c) in cs.iter().enumerate() {
        sistema.log(&format!(
            "\n[{}/{}] {}  ({})",
            n + 1,
            cs.len(),
            c.titulo,
            c.cid
        ));
        let (mut ok, rb, mut msg) = match instalar_um(sistema, acesso, c, saida) {
            Ok(r) => r,
            Err(ex) => (false, false, ex.to_string()),
        };
        if ok && (c.voltar_versao || c.origem == Origem::Nvidia) && c.alvo_id.is_some() {
            let (ok2, msg2) = conferir_versao_instalada(sistema, c, &msg);
            ok = ok2;
            msg = msg2;
        }
        sistema.log(&format!("  {}: {}", if ok { "OK" } else { "FALHOU" }, msg));
        if ok {
            res.ok.push((c.clone(), msg));
        } else {
            res.falha.push((c.clone(), msg));
        }
        res.reboot = res.reboot || rb;
    }
    res
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::{exec, AcessoFalso, SistemaFalso};
    use dp_core::windows::drivers::Nivel;

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(crate::windows::texto::nome_temporario(&format!(
            "dp_inst_{nome}_"
        )));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn cand(cid: &str) -> Candidato {
        Candidato {
            cid: cid.into(),
            origem: Origem::Oem,
            titulo: "Driver".into(),
            versao: Some("1.0".into()),
            nivel: Nivel::Exato,
            ..Candidato::default()
        }
    }

    #[test]
    fn argv_seguro_aceita_so_o_pacote_e_os_do_sistema() {
        let p = pasta("argv");
        let exe = p.join("setup.exe");
        fs::write(&exe, b"MZ").unwrap();
        let a = AcessoFalso::novo();
        a.powershell(
            "Get-AuthenticodeSignature",
            r#"{"st":"Valid","sub":"CN=Lenovo"}"#,
        );
        let s = SistemaFalso::novo();
        let argv = argv_seguro(&s, &a, r#""setup.exe" /S"#, &p).unwrap();
        assert_eq!(argv[0], exe.canonicalize().unwrap().to_string_lossy());
        assert!(argv_seguro(&s, &a, "outro.exe /S", &p).is_err());
        let fora = p.parent().unwrap().join("fora.exe");
        fs::write(&fora, b"MZ").unwrap();
        let cmd = format!("\"{}\" /S", fora.display());
        assert!(argv_seguro(&s, &a, &cmd, &p).is_err());
        let _ = fs::remove_dir_all(&p);
        let _ = fs::remove_file(&fora);
    }

    #[test]
    fn argv_seguro_recusa_executavel_sem_assinatura() {
        let p = pasta("sem_assin");
        fs::write(p.join("setup.exe"), b"MZ").unwrap();
        let a = AcessoFalso::novo();
        a.powershell(
            "Get-AuthenticodeSignature",
            r#"{"st":"NotSigned","sub":""}"#,
        );
        let s = SistemaFalso::novo();
        let erro = argv_seguro(&s, &a, "setup.exe /S", &p).unwrap_err();
        assert!(erro.to_string().contains("sem assinatura"));
        let _ = fs::remove_dir_all(&p);
    }

    #[test]
    fn instala_nvidia_em_modo_silencioso() {
        let saida = pasta("nv");
        let a = AcessoFalso::novo();
        a.responder("pkg.exe", b"MZ dados");
        a.powershell(
            "Get-AuthenticodeSignature",
            r#"{"st":"Valid","sub":"CN=NVIDIA"}"#,
        );
        let s = SistemaFalso::novo();
        s.com_comandos(|prog, args| {
            assert!(prog.to_string_lossy().contains("pkg.exe"));
            assert_eq!(args, &["-s", "-noreboot", "-noeula"]);
            Ok(exec(0, ""))
        });
        let mut c = cand("NV:1");
        c.origem = Origem::Nvidia;
        c.url = Some("https://example.com/pkg.exe".into());
        c.arquivo = Some("pkg.exe".into());
        let (ok, rb, msg) = instalar_um(&s, &a, &c, &saida).unwrap();
        assert!(ok && !rb);
        assert!(msg.contains("NVIDIA"));
        let _ = fs::remove_dir_all(&saida);
    }

    #[test]
    fn firmware_e_manual_nao_instalam() {
        let saida = pasta("fw");
        let a = AcessoFalso::novo();
        let s = SistemaFalso::novo();
        let mut c = cand("WU:1");
        c.tipo = Tipo::Firmware;
        assert!(!instalar_um(&s, &a, &c, &saida).unwrap().0);
        let mut c = cand("AMD:1");
        c.manual = Some("use o site".into());
        let (ok, _, msg) = instalar_um(&s, &a, &c, &saida).unwrap();
        assert!(!ok);
        assert!(msg.contains("site"));
        let _ = fs::remove_dir_all(&saida);
    }

    #[test]
    fn o_windows_update_le_o_resultado() {
        let saida = pasta("wu");
        let a = AcessoFalso::novo();
        let s = SistemaFalso::novo();
        s.com_powershell(|script, _| {
            assert!(script.contains("$ids=@('abc')"));
            Ok("resultado=2 reboot=False".into())
        });
        let mut c = cand("WU:abc");
        c.origem = Origem::Wu;
        let (ok, rb, msg) = instalar_um(&s, &a, &c, &saida).unwrap();
        assert!(ok && !rb);
        assert!(msg.contains("Windows Update"));
        let _ = fs::remove_dir_all(&saida);
    }

    #[test]
    fn ponto_de_restauracao_sem_protecao_nao_derruba() {
        let s = SistemaFalso::novo();
        s.com_powershell(|_, _| Err(Erro::novo("Checkpoint-Computer : desligado At line:1")));
        let (ok, msg) = ponto_restauracao(&s);
        assert!(!ok);
        assert!(!msg.contains("At line:"));
    }
}
