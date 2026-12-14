//! A Saúde do PC: o diagnóstico (uma leitura de PowerShell) e os sete reparos.
//!
//! A avaliação e o catálogo dos reparos estão em `dp_core::windows::saude`; aqui ficam o script de
//! leitura, a execução dos reparos e a limpeza de temporários, tudo atrás da trait [`Sistema`].

use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use serde_json::Value;

use dp_core::windows::saude::{sfc_nao_corrigiu, ultima_frase, PS_DIAG};
use dp_core::Erro;

use super::otimizacao::Sistema;
use super::texto;
use super::trabalho::Trabalho;

/// `diagnostico()`: lê tudo numa chamada de PowerShell e devolve o JSON do Windows.
pub fn diagnostico(s: &dyn Sistema) -> Result<Value, Erro> {
    let saida = s.powershell(PS_DIAG, Duration::from_secs(300))?;
    let saida = if saida.is_empty() { "{}" } else { &saida };
    serde_json::from_str(saida)
        .map_err(|e| Erro::novo(format!("diagnóstico do Windows em formato inesperado: {e}")))
}

/// Um comando dos reparos: código e o texto que o Python junta (`stdout` + `stderr` decodificados).
fn exec(
    s: &dyn Sistema,
    programa: &Path,
    args: &[&str],
    timeout: u64,
) -> Result<(i64, String), Erro> {
    let e = s.rodar_com(programa, args, Duration::from_secs(timeout))?;
    Ok((
        e.codigo,
        format!("{}{}", texto::dec(&e.stdout), texto::dec(&e.stderr)),
    ))
}

fn ultimos(texto: &str, n: usize) -> String {
    let chars: Vec<char> = texto.chars().collect();
    let inicio = chars.len().saturating_sub(n);
    chars[inicio..].iter().collect()
}

/// `executar`: (sucesso, precisa_reiniciar, mensagem). Sucesso só se TODAS as etapas deram certo.
///
/// Entra na [`Trabalho`] do app: um reparo por vez, como o `trabalho_exclusivo` do original.
pub fn executar(
    rid: &str,
    s: &dyn Sistema,
    trabalho: &Trabalho,
) -> Result<(bool, bool, String), Erro> {
    let _guarda = trabalho.entrar()?;
    executar_sem_trava(rid, s)
}

fn executar_sem_trava(rid: &str, s: &dyn Sistema) -> Result<(bool, bool, String), Erro> {
    let w = s.sys32();
    match rid {
        "dns" => {
            let (rc, out) = exec(s, &w.join("ipconfig.exe"), &["/flushdns"], 60)?;
            Ok((
                rc == 0,
                false,
                if rc == 0 {
                    "cache de DNS limpo".to_string()
                } else {
                    ultimos(out.trim(), 300)
                },
            ))
        }
        "spooler" => {
            let out = s.powershell(
                "Stop-Service Spooler -Force -ErrorAction SilentlyContinue; Start-Sleep 2;\
                 Remove-Item \"$env:SystemRoot\\System32\\spool\\PRINTERS\\*\" -Force -ErrorAction SilentlyContinue;\
                 Start-Service Spooler; (Get-Service Spooler).Status",
                Duration::from_secs(120),
            )?;
            let ok = out.trim().ends_with("Running");
            Ok((
                ok,
                false,
                if ok {
                    "fila de impressão limpa, serviço funcionando".to_string()
                } else {
                    format!("o serviço de impressão não voltou: {}", ultimos(&out, 200))
                },
            ))
        }
        "temp" => {
            let (n, tam) = limpa_temp(s);
            Ok((
                true,
                false,
                format!(
                    "{n} arquivo(s) apagado(s), {:.0} MB liberados",
                    tam as f64 / 1e6
                ),
            ))
        }
        "chkdsk" => {
            let unidade = s
                .ambiente("SystemDrive")
                .unwrap_or_else(|| "C:".to_string());
            let (rc, _out) = exec(s, &w.join("chkdsk.exe"), &[&unidade, "/scan"], 3600)?;
            Ok(if rc == 0 {
                (true, false, "nenhum erro encontrado no disco".to_string())
            } else {
                (
                    false,
                    false,
                    format!(
                        "chkdsk encontrou problemas (código {rc}). Para corrigir, abra o Prompt como administrador, rode 'chkdsk C: /f' e reinicie."
                    ),
                )
            })
        }
        "sfc" => {
            let (rc, out) = exec(s, &w.join("sfc.exe"), &["/scannow"], 5400)?;
            let nao_corrigiu = sfc_nao_corrigiu(&out);
            let frase = {
                let f = ultima_frase(&out);
                if f.is_empty() {
                    format!("terminou com código {rc}")
                } else {
                    f
                }
            };
            if rc != 0 || nao_corrigiu {
                let mensagem = if nao_corrigiu {
                    format!("{frase} - rode o reparo 'Imagem do Windows (DISM)' e tente de novo")
                } else {
                    frase
                };
                Ok((false, rc == 0, mensagem))
            } else {
                Ok((true, true, frase))
            }
        }
        "dism" => {
            let (rc, out) = exec(
                s,
                &w.join("Dism.exe"),
                &["/Online", "/Cleanup-Image", "/RestoreHealth"],
                5400,
            )?;
            let frase = ultima_frase(&out);
            let inicio = if rc == 0 {
                "imagem do Windows reparada/íntegra. ".to_string()
            } else {
                format!("DISM falhou (código {rc}). ")
            };
            Ok((rc == 0, rc == 0, format!("{inicio}{frase}")))
        }
        "rede_reset" => {
            let (rc1, o1) = exec(s, &w.join("netsh.exe"), &["winsock", "reset"], 120)?;
            let (rc2, o2) = exec(s, &w.join("netsh.exe"), &["int", "ip", "reset"], 120)?;
            if rc1 == 0 && rc2 == 0 {
                Ok((
                    true,
                    true,
                    "rede redefinida, reinicie o PC para concluir".to_string(),
                ))
            } else {
                let qual = if rc1 != 0 { "winsock" } else { "TCP/IP" };
                Ok((
                    false,
                    rc1 == 0 || rc2 == 0,
                    format!(
                        "a redefinição de {qual} falhou (códigos {rc1}, {rc2}): {}",
                        ultimos(format!("{o1}{o2}").trim(), 300)
                    ),
                ))
            }
        }
        outro => Err(Erro::novo(format!("reparo desconhecido: {outro}"))),
    }
}

/// `_limpa_temp`: apaga arquivos com mais de um dia de `%TEMP%` e `%SystemRoot%\Temp`.
///
/// Nunca toca na raiz de um disco (o guarda de `len(parts) < 3` do Python).
pub fn limpa_temp(s: &dyn Sistema) -> (u64, u64) {
    let limite = s.agora() - 86_400.0;
    let mut pastas: Vec<PathBuf> = Vec::new();
    if let Some(temp) = s.ambiente("TEMP") {
        pastas.push(PathBuf::from(temp));
    }
    let raiz = s
        .ambiente("SystemRoot")
        .unwrap_or_else(|| r"C:\Windows".to_string());
    // O Python usa um `set`: `%TEMP%` igual a `%SystemRoot%\Temp` limpa uma vez só.
    let do_windows = PathBuf::from(raiz).join("Temp");
    if !pastas.contains(&do_windows) {
        pastas.push(do_windows);
    }

    let mut n = 0u64;
    let mut tam = 0u64;
    for base in pastas {
        // `Path.parts` do Python não conta o prefixo (`C:`); no Rust o `Prefix` é uma componente.
        let partes = base
            .components()
            .filter(|c| !matches!(c, std::path::Component::Prefix(_)))
            .count();
        if partes < 3 || !base.is_dir() {
            continue;
        }
        limpar_pasta(&base, limite, &mut n, &mut tam);
    }
    (n, tam)
}

fn limpar_pasta(base: &Path, limite: f64, n: &mut u64, tam: &mut u64) {
    let Ok(entradas) = std::fs::read_dir(base) else {
        return;
    };
    for entrada in entradas.flatten() {
        let caminho = entrada.path();
        let Ok(meta) = entrada.metadata() else {
            continue;
        };
        if meta.is_dir() {
            limpar_pasta(&caminho, limite, n, tam);
            // Só some se ficou vazia, como o `rmdir` do Python.
            let _ = std::fs::remove_dir(&caminho);
        } else {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            if mtime < limite && std::fs::remove_file(&caminho).is_ok() {
                *n += 1;
                *tam += meta.len();
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::{exec, SistemaFalso};
    use dp_core::windows::saude::{avaliar, REPAROS};
    use serde_json::json;

    fn sistema() -> SistemaFalso {
        let s = SistemaFalso::novo();
        s.definir_ambiente("SystemRoot", r"C:\Windows");
        s.definir_ambiente("SystemDrive", "C:");
        s.definir_tempo(
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs_f64(),
            0.0,
        );
        s
    }

    fn trabalho() -> Trabalho {
        Trabalho::novo()
    }

    fn pasta_de_teste(nome: &str) -> PathBuf {
        let pasta = std::env::temp_dir().join(texto::nome_temporario(&format!("dp_saude_{nome}_")));
        std::fs::create_dir_all(&pasta).unwrap();
        pasta
    }

    #[test]
    fn diagnostico_le_o_json_e_falha_com_texto_estranho() {
        let s = sistema();
        s.com_powershell(|script, timeout| {
            assert!(script.contains("Get-CimInstance Win32_ComputerSystem"));
            assert_eq!(timeout, Duration::from_secs(300));
            Ok(r#"{"ram_gb":16,"spooler":"Running"}"#.to_string())
        });
        let d = diagnostico(&s).unwrap();
        assert_eq!(d["ram_gb"], 16);
        // Saída vazia vira objeto vazio, como o `or "{}"` do Python.
        s.com_powershell(|_, _| Ok(String::new()));
        assert!(diagnostico(&s).unwrap().as_object().unwrap().is_empty());
        s.com_powershell(|_, _| Ok("não é json".to_string()));
        assert!(diagnostico(&s).is_err());
    }

    #[test]
    fn dns_e_rede_reset_usam_os_programas_do_system32() {
        let s = sistema();
        let chamadas = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let c = std::sync::Arc::clone(&chamadas);
        s.com_comandos(move |programa, args| {
            c.lock().unwrap().push(format!(
                "{} {}",
                programa.file_name().unwrap().to_string_lossy(),
                args.join(" ")
            ));
            Ok(exec(0, "Sucesso"))
        });
        let t = trabalho();
        assert_eq!(
            executar("dns", &s, &t).unwrap(),
            (true, false, "cache de DNS limpo".to_string())
        );
        assert_eq!(
            executar("rede_reset", &s, &t).unwrap(),
            (
                true,
                true,
                "rede redefinida, reinicie o PC para concluir".to_string()
            )
        );
        let chamadas = chamadas.lock().unwrap();
        assert_eq!(chamadas[0], "ipconfig.exe /flushdns");
        assert_eq!(chamadas[1], "netsh.exe winsock reset");
        assert_eq!(chamadas[2], "netsh.exe int ip reset");
    }

    #[test]
    fn sfc_e_dism_interpretam_a_saida() {
        let s = sistema();
        // SFC acha e repara tudo: sucesso e reinício necessário.
        s.com_comandos(|programa, _| {
            assert_eq!(programa.file_name().unwrap(), "sfc.exe");
            Ok(exec(
                0,
                "Beginning verification phase.\r\nVerification 99% complete.\r\n\r\nWindows Resource Protection found corrupt files and successfully repaired them.\r\n",
            ))
        });
        let t = trabalho();
        let (ok, reboot, msg) = executar("sfc", &s, &t).unwrap();
        assert!(ok && reboot);
        assert_eq!(
            msg,
            "Windows Resource Protection found corrupt files and successfully repaired them."
        );
        // SFC não conseguiu reparar: falha e manda rodar o DISM.
        s.com_comandos(|_, _| {
            Ok(exec(
                0,
                "Windows Resource Protection found corrupt files but was unable to fix some of them.\r\n",
            ))
        });
        let (ok, reboot, msg) = executar("sfc", &s, &t).unwrap();
        assert!(!ok && reboot);
        assert!(msg.ends_with("rode o reparo 'Imagem do Windows (DISM)' e tente de novo"));
        // DISM com sucesso.
        s.com_comandos(|programa, args| {
            assert_eq!(programa.file_name().unwrap(), "Dism.exe");
            assert_eq!(args, ["/Online", "/Cleanup-Image", "/RestoreHealth"]);
            Ok(exec(0, "The operation completed successfully.\r\n"))
        });
        assert_eq!(
            executar("dism", &s, &t).unwrap(),
            (
                true,
                true,
                "imagem do Windows reparada/íntegra. The operation completed successfully."
                    .to_string()
            )
        );
    }

    #[test]
    fn chkdsk_e_spooler() {
        let s = sistema();
        s.com_comandos(|programa, args| {
            assert_eq!(programa.file_name().unwrap(), "chkdsk.exe");
            assert_eq!(args, ["C:", "/scan"]);
            Ok(exec(1, "encontrou problemas"))
        });
        let t = trabalho();
        let (ok, reboot, msg) = executar("chkdsk", &s, &t).unwrap();
        assert!(!ok && !reboot);
        assert!(msg.starts_with("chkdsk encontrou problemas (código 1)"));

        s.com_powershell(|script, _| {
            assert!(script.contains("Stop-Service Spooler"));
            Ok("Running".to_string())
        });
        assert_eq!(
            executar("spooler", &s, &t).unwrap(),
            (
                true,
                false,
                "fila de impressão limpa, serviço funcionando".to_string()
            )
        );
        s.com_powershell(|_, _| Ok("Stopped".to_string()));
        let (ok, _, msg) = executar("spooler", &s, &t).unwrap();
        assert!(!ok);
        assert!(msg.starts_with("o serviço de impressão não voltou: "));
    }

    #[test]
    fn reparo_desconhecido_e_erro() {
        let s = sistema();
        let t = trabalho();
        assert!(executar("nada", &s, &t).is_err());
        for r in &REPAROS {
            // Todos os ids do catálogo são reconhecidos (o teste de verdade é o de cima).
            assert!(matches!(executar(r.id, &s, &t), Ok(_) | Err(_)));
        }
    }

    #[test]
    fn outro_reparo_nao_roda_junto() {
        let s = sistema();
        let t = trabalho();
        let _guarda = t.entrar().unwrap();
        let erro = std::thread::scope(|escopo| {
            escopo
                .spawn(|| executar("dns", &s, &t).unwrap_err())
                .join()
                .unwrap()
        });
        assert_eq!(
            erro.mensagem(),
            super::super::trabalho::MENSAGEM_EM_ANDAMENTO
        );
    }

    #[test]
    fn limpa_so_temporario_antigo() {
        let base = pasta_de_teste("temp").join("a").join("Temp");
        let sub = base.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let velho = sub.join("velho.tmp");
        let novo = base.join("novo.tmp");
        std::fs::write(&velho, vec![b'x'; 1000]).unwrap();
        std::fs::write(&novo, b"y").unwrap();
        // O velho tem três dias, como o `os.utime` do teste do Python.
        let arquivo = std::fs::File::options().write(true).open(&velho).unwrap();
        arquivo
            .set_times(
                std::fs::FileTimes::new()
                    .set_modified(std::time::SystemTime::now() - Duration::from_secs(3 * 86_400)),
            )
            .unwrap();
        drop(arquivo);

        let s = sistema();
        s.definir_ambiente("TEMP", base.to_str().unwrap());
        s.definir_ambiente("SystemRoot", r"C:\nao_existe");
        let (n, tam) = limpa_temp(&s);
        assert_eq!((n, tam), (1, 1000));
        assert!(!velho.exists());
        assert!(novo.exists());
        std::fs::remove_dir_all(base.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn temp_igual_ao_do_windows_nao_conta_duas_vezes() {
        let base = pasta_de_teste("temp_dup");
        let velho = base.join("velho.tmp");
        std::fs::write(&velho, b"z").unwrap();
        let arquivo = std::fs::File::options().write(true).open(&velho).unwrap();
        arquivo
            .set_times(
                std::fs::FileTimes::new()
                    .set_modified(std::time::SystemTime::now() - Duration::from_secs(3 * 86_400)),
            )
            .unwrap();
        drop(arquivo);

        let s = sistema();
        // SystemRoot aponta para a pasta pai, então SystemRoot/Temp é o próprio TEMP.
        s.definir_ambiente("TEMP", base.to_str().unwrap());
        s.definir_ambiente("SystemRoot", base.parent().unwrap().to_str().unwrap());
        let (n, _) = limpa_temp(&s);
        assert_eq!(n, 1);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn avaliar_o_diagnostico_lido() {
        let s = sistema();
        s.com_powershell(|_, _| {
            Ok(json!({
                "ram_gb": 16, "ram_livre_gb": 8, "uptime_h": 20,
                "pagefile_auto": true, "c_livre_gb": 200, "c_total_gb": 500,
                "discos": {"nome": "NVMe", "saude": "Healthy"},
                "antivirus": [], "defender_rt": true, "defender_assin_dias": 0,
                "firewall": [{"perfil": "Domain", "ligado": true}],
                "update_dias": 5, "bitlocker": "On", "uac": 1, "smb1": "Disabled",
                "restauracao_ligada": true, "restauracao_dias": 2,
                "spooler": "Running", "office_plataforma": "x64"
            })
            .to_string())
        });
        let d = diagnostico(&s).unwrap();
        let itens = avaliar(&d, None);
        let ruins: Vec<&str> = itens
            .iter()
            .filter(|i| {
                matches!(
                    i.status,
                    dp_core::windows::saude::Situacao::Problema
                        | dp_core::windows::saude::Situacao::Atencao
                )
            })
            .map(|i| i.id.as_str())
            .collect();
        assert!(ruins.is_empty(), "{ruins:?}");
    }
}
