//! Os contratos da Otimização do Python v1.6.1, reescritos para o motor do Rust.
//!
//! Saiu de `tests/test_otimiza_jogos.py`, `tests/test_escritorio_saude.py` (a parte de Otimização)
//! e `tests/test_integridade.py` (backup transacional, corrupção e exclusividade). Tudo roda com o
//! [`SistemaFalso`](crate::windows::falso::SistemaFalso): nenhum registro, comando ou arquivo de
//! verdade é tocado.

use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};

use dp_core::windows::otimizacao::{Estado, Perfil};
use dp_core::windows::registro::{Raiz, Valor};

use super::{Motor, Sistema};
use crate::windows::falso::{exec, exec_err, SistemaFalso};
use crate::windows::trabalho::MENSAGEM_EM_ANDAMENTO;

/// A pasta base do motor nos testes (o sistema falso guarda os arquivos em memória).
const BASE: &str = "/falso";

// Saídas reais do `powercfg /a`, reduzidas ao que importa para a sonda da hibernação.
const HIBER_OK_EN: &str = "The following sleep states are available on this system:\n    Standby (S3)\n    Hibernate\n    Hybrid Sleep\n    Fast Startup\n\n\
     The following sleep states are not available on this system:\n    Standby (S1)\n\
     \x20       The system firmware does not support this standby state.\n";
const HIBER_SEM_VM_EN: &str =
    "The following sleep states are available on this system:\n    Standby (S3)\n\n\
     The following sleep states are not available on this system:\n    Standby (S1)\n\
     \x20       The system firmware does not support this standby state.\n    Hibernate\n\
     \x20       The hypervisor does not support this standby state.\n";
const HIBER_SO_DESLIGADA_EN: &str =
    "The following sleep states are available on this system:\n    Standby (S3)\n\n\
     The following sleep states are not available on this system:\n    Hibernate\n\
     \x20       Hibernation has not been enabled.\n    Hybrid Sleep\n\
     \x20       Hibernation has not been enabled.\n";
const HIBER_OK_PT: &str = "Os seguintes estados de espera estão disponíveis neste sistema:\n    Espera (S3)\n    Hibernação\n    Espera híbrida\n    Inicialização rápida\n\n\
     Os seguintes estados de espera não estão disponíveis neste sistema:\n    Espera (S1)\n\
     \x20       O firmware do sistema não dá suporte a este estado de espera.\n";
const HIBER_SEM_VM_PT: &str =
    "Os seguintes estados de espera estão disponíveis neste sistema:\n    Espera (S3)\n\n\
     Os seguintes estados de espera não estão disponíveis neste sistema:\n    Hibernação\n\
     \x20       O hipervisor não dá suporte a este estado de espera.\n    Espera híbrida\n\
     \x20       O hipervisor não dá suporte à hibernação.\n";
const HIBER_TUDO_FORA_EN: &str =
    "The following sleep states are not available on this system:\n    Standby (S1)\n\
     \x20       The system firmware does not support this standby state.\n    Hibernate\n\
     \x20       The system firmware does not support hibernation.\n";
const HIBER_SEM_VM_NL: &str =
    "De volgende slaapstanden zijn beschikbaar op dit systeem:\n    Standby (S3)\n\n\
     De volgende slaapstanden zijn niet beschikbaar op dit systeem:\n    Sluimerstand\n\
     \x20   De hypervisor ondersteunt deze slaapstand niet.\n";

fn motor(sistema: &SistemaFalso) -> Motor<'_> {
    Motor::novo(sistema, BASE)
}

fn backup(sistema: &SistemaFalso) -> Option<String> {
    sistema.arquivo(Path::new(BASE).join("otimizacao_backup.json"))
}

fn reinicio(sistema: &SistemaFalso) -> Option<String> {
    sistema.arquivo(Path::new(BASE).join("otimizacao_reinicio.json"))
}

fn tem_powercfg(
    sistema: &SistemaFalso,
    mut f: impl FnMut(&Path, &[&str]) -> Result<crate::windows::comandos::Execucao, dp_core::Erro>
        + Send
        + 'static,
) {
    sistema.com_comandos(move |programa, args| {
        assert_eq!(programa, Path::new("powercfg"));
        f(programa, args)
    });
}

#[test]
fn aplicar_e_desfazer_volta_ao_original() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    let mm = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile";
    sistema
        .registro_falso()
        .definir(Raiz::Hklm, mm, "SystemResponsiveness", Valor::Dword(20));
    m.aplicar("mmcss").unwrap();
    assert_eq!(
        m.estado(dp_core::windows::otimizacao::por_id("mmcss").unwrap())
            .unwrap(),
        Estado::Ativo
    );
    assert_eq!(
        sistema
            .registro()
            .get(Raiz::Hklm, mm, "SystemResponsiveness"),
        Some(Valor::Dword(0))
    );
    m.desfazer("mmcss").unwrap();
    // inclusive apagou o que não existia
    assert_eq!(
        sistema
            .registro()
            .get(Raiz::Hklm, mm, "SystemResponsiveness"),
        Some(Valor::Dword(20))
    );
    let games = format!(r"{mm}\Tasks\Games");
    for nome in [
        "GPU Priority",
        "Priority",
        "Scheduling Category",
        "SFIO Priority",
    ] {
        assert_eq!(
            sistema.registro().get(Raiz::Hklm, &games, nome),
            None,
            "{nome}"
        );
    }
    assert!(m.aplicados().is_empty());
}

#[test]
fn aplicar_duas_vezes_preserva_backup_original() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    let p = r"SYSTEM\CurrentControlSet\Control\PriorityControl";
    sistema
        .registro_falso()
        .definir(Raiz::Hklm, p, "Win32PrioritySeparation", Valor::Dword(2));
    m.aplicar("prio_sep").unwrap();
    m.aplicar("prio_sep").unwrap();
    m.desfazer("prio_sep").unwrap();
    assert_eq!(
        sistema
            .registro()
            .get(Raiz::Hklm, p, "Win32PrioritySeparation"),
        Some(Valor::Dword(2))
    );
}

#[test]
fn estado_parcial() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    sistema.registro_falso().definir(
        Raiz::Hkcu,
        r"System\GameConfigStore",
        "GameDVR_Enabled",
        Valor::Dword(0),
    );
    let a = dp_core::windows::otimizacao::por_id("game_dvr").unwrap();
    assert_eq!(m.estado(a).unwrap(), Estado::Parcial);
}

#[test]
fn hibernacao_desfazer_so_religa_se_estava_ligada() {
    let sistema = SistemaFalso::novo();
    let chamadas = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
    let c = Arc::clone(&chamadas);
    tem_powercfg(&sistema, move |_, args| {
        c.lock()
            .unwrap()
            .push(args.iter().map(|a| a.to_string()).collect());
        match args[0] {
            "/a" => Ok(exec(0, HIBER_OK_EN)),
            _ => Ok(exec(0, "")),
        }
    });
    let m = motor(&sistema);
    let pwr = r"SYSTEM\CurrentControlSet\Control\Power";
    sistema
        .registro_falso()
        .definir(Raiz::Hklm, pwr, "HibernateEnabled", Valor::Dword(1));

    m.aplicar("hibernacao").unwrap(); // liga já ligada (verificação, no-op) e desliga
    sistema
        .registro_falso()
        .definir(Raiz::Hklm, pwr, "HibernateEnabled", Valor::Dword(0)); // o que o powercfg faria
    assert_eq!(
        m.estado(dp_core::windows::otimizacao::por_id("hibernacao").unwrap())
            .unwrap(),
        Estado::Ativo
    );
    m.desfazer("hibernacao").unwrap();
    let sem_sonda: Vec<Vec<String>> = chamadas
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c[0] != "/a")
        .cloned()
        .collect();
    assert_eq!(
        sem_sonda,
        vec![
            vec!["/hibernate".to_string(), "on".to_string()],
            vec!["/hibernate".to_string(), "off".to_string()],
            vec!["/hibernate".to_string(), "on".to_string()],
        ]
    );

    chamadas.lock().unwrap().clear(); // já estava desligada: sem verificação, e desfazer não liga
    m.aplicar("hibernacao").unwrap();
    m.desfazer("hibernacao").unwrap();
    let sem_sonda: Vec<Vec<String>> = chamadas
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c[0] != "/a")
        .cloned()
        .collect();
    assert_eq!(
        sem_sonda,
        vec![vec!["/hibernate".to_string(), "off".to_string()]]
    );
}

#[test]
fn hibernacao_que_o_windows_nao_religa_nao_aplica() {
    let sistema = SistemaFalso::novo();
    tem_powercfg(&sistema, |_, args| match args[0] {
        "/a" => Ok(exec(0, HIBER_OK_EN)),
        _ => Ok(exec(
            1,
            "Hibernation failed with the following error: The request is not supported.\r\n",
        )),
    });
    let m = motor(&sistema);
    let pwr = r"SYSTEM\CurrentControlSet\Control\Power";
    sistema
        .registro_falso()
        .definir(Raiz::Hklm, pwr, "HibernateEnabled", Valor::Dword(1));
    let a = dp_core::windows::otimizacao::por_id("hibernacao").unwrap();
    assert_eq!(m.estado(a).unwrap(), Estado::Padrao); // a tela não sabia ainda
    let erro = m.aplicar("hibernacao").unwrap_err();
    assert!(
        erro.mensagem()
            .contains("não consegue religar a hibernação"),
        "{erro}"
    );
    assert!(
        erro.mensagem().contains("request is not supported"),
        "{erro}"
    );
    assert!(m.aplicados().is_empty());
    assert_eq!(m.estado(a).unwrap(), Estado::Inaplicavel);
    assert!(m.bloqueado(a).contains("religar"));
    assert!(backup(&sistema).is_none());
}

#[test]
fn hibernacao_verificacao_com_outro_erro_segue_para_o_powercfg() {
    // ex.: sem elevação: não é a verificação que decide; quem aplica mostra o erro do Windows
    let sistema = SistemaFalso::novo();
    tem_powercfg(&sistema, |_, args| match args[0] {
        "/a" => Ok(exec(0, HIBER_OK_EN)),
        _ => Ok(exec(1, "You must run this command as administrator.")),
    });
    let m = motor(&sistema);
    let pwr = r"SYSTEM\CurrentControlSet\Control\Power";
    sistema
        .registro_falso()
        .definir(Raiz::Hklm, pwr, "HibernateEnabled", Valor::Dword(1));
    let erro = m.aplicar("hibernacao").unwrap_err();
    assert!(
        erro.mensagem().contains("powercfg recusou desligar"),
        "{erro}"
    );
    assert!(
        erro.mensagem()
            .contains("run this command as administrator"),
        "{erro}"
    );
}

#[test]
fn hibernacao_sem_suporte_do_firmware_nao_se_aplica() {
    // VM (runner do GitHub, por exemplo): o registro diz que a hibernação está ligada, mas o
    // Windows não consegue religá-la. Antes o ajuste aplicava e o Desfazer falhava.
    for (texto, rc) in [
        (HIBER_SEM_VM_EN, 0),
        (HIBER_SEM_VM_PT, 0),
        (HIBER_TUDO_FORA_EN, 1),
    ] {
        let sistema = SistemaFalso::novo();
        tem_powercfg(&sistema, move |_, _| Ok(exec(rc, texto)));
        let m = motor(&sistema);
        let pwr = r"SYSTEM\CurrentControlSet\Control\Power";
        sistema
            .registro_falso()
            .definir(Raiz::Hklm, pwr, "HibernateEnabled", Valor::Dword(1));
        let a = dp_core::windows::otimizacao::por_id("hibernacao").unwrap();
        assert_eq!(
            m.estado(a).unwrap(),
            Estado::Inaplicavel,
            "{}",
            &texto[..40]
        );
        assert!(m.bloqueado(a).contains("firmware"), "{}", &texto[..40]);
        assert!(m.aplicar("hibernacao").is_err());
        assert!(m.aplicados().is_empty()); // nada foi alterado nem anotado no backup
    }
}

#[test]
fn hibernacao_suportada_ou_idioma_desconhecido_segue_disponivel() {
    for texto in [
        HIBER_OK_EN,
        HIBER_OK_PT,
        HIBER_SEM_VM_NL,
        HIBER_SO_DESLIGADA_EN,
    ] {
        let sistema = SistemaFalso::novo();
        tem_powercfg(&sistema, move |_, _| Ok(exec(0, texto)));
        let m = motor(&sistema);
        let pwr = r"SYSTEM\CurrentControlSet\Control\Power";
        sistema
            .registro_falso()
            .definir(Raiz::Hklm, pwr, "HibernateEnabled", Valor::Dword(1));
        let a = dp_core::windows::otimizacao::por_id("hibernacao").unwrap();
        assert_eq!(m.estado(a).unwrap(), Estado::Padrao, "{}", &texto[..40]);
        assert_eq!(m.bloqueado(a), "", "{}", &texto[..40]);
    }
    // a sonda falhou: não escondemos o ajuste
    let sistema = SistemaFalso::novo();
    tem_powercfg(&sistema, |_, _| Ok(exec(1, "acesso negado")));
    let m = motor(&sistema);
    assert!(m.hibernacao_suportada());
}

#[test]
fn hibernacao_desligada_nao_sonda() {
    let sistema = SistemaFalso::novo();
    let chamadas = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
    let c = Arc::clone(&chamadas);
    tem_powercfg(&sistema, move |_, args| {
        c.lock()
            .unwrap()
            .push(args.iter().map(|a| a.to_string()).collect());
        Ok(exec(0, HIBER_OK_EN))
    });
    let m = motor(&sistema);
    let pwr = r"SYSTEM\CurrentControlSet\Control\Power";
    sistema
        .registro_falso()
        .definir(Raiz::Hklm, pwr, "HibernateEnabled", Valor::Dword(0));
    let a = dp_core::windows::otimizacao::por_id("hibernacao").unwrap();
    assert_eq!(m.estado(a).unwrap(), Estado::Ativo);
    assert!(chamadas.lock().unwrap().is_empty());
}

#[test]
fn erro_da_ferramenta_vem_com_a_mensagem_do_windows() {
    // powercfg/bcdedit escrevem o motivo no stderr; sem ele o Desfazer falhava com "código 1" e
    // nada mais.
    let sistema = SistemaFalso::novo();
    sistema.com_comandos(|_, _| {
        Ok(exec_err(
            1,
            "",
            "O hipervisor não dá suporte a este estado de espera.\r\n",
        ))
    });
    let m = motor(&sistema);
    let (codigo, saida) = m.cmd(&["powercfg", "/hibernate", "on"]).unwrap();
    assert_eq!(codigo, 1);
    assert!(saida.contains("hipervisor não dá suporte"), "{saida}");

    let sistema = SistemaFalso::novo();
    sistema.com_comandos(|_, _| Ok(exec(0, "OK\r\n")));
    let m = motor(&sistema);
    assert_eq!(
        m.cmd(&["powercfg", "/a"]).unwrap(),
        (0, "OK\r\n".to_string())
    );
}

#[test]
fn energia_desfaz_pelo_powercfg_sem_tocar_no_registro() {
    // as chaves dos planos são protegidas contra escrita: tudo tem de passar pelo powercfg
    #[derive(Default)]
    struct Energia {
        ac: i64,
        dc: i64,
        chamadas: Vec<Vec<String>>,
    }
    let plano = "381b4222-f694-41f0-9685-ff5bb260df2e";
    let estado = Arc::new(Mutex::new(Energia {
        ac: 10,
        dc: 5,
        chamadas: Vec::new(),
    }));
    let e = Arc::clone(&estado);
    let sistema = SistemaFalso::novo();
    tem_powercfg(&sistema, move |_, args| {
        let mut e = e.lock().unwrap();
        e.chamadas
            .push(args.iter().map(|a| a.to_string()).collect());
        match args[0] {
            "/getactivescheme" => Ok(exec(
                0,
                &format!("GUID do Esquema de Energia: {plano}  (Equilibrado)"),
            )),
            "/qh" => Ok(exec(
                0,
                &format!(
                    "Índice de Configuração de Energia de AC Atual: 0x{:08x}\r\n\
                     Índice de Configuração de Energia de DC Atual: 0x{:08x}\r\n",
                    e.ac, e.dc
                ),
            )),
            "/setacvalueindex" => {
                e.ac = args.last().unwrap().parse().unwrap();
                Ok(exec(0, ""))
            }
            "/setdcvalueindex" => {
                e.dc = args.last().unwrap().parse().unwrap();
                Ok(exec(0, ""))
            }
            _ => Ok(exec(0, "")),
        }
    });
    let m = motor(&sistema);
    let a = dp_core::windows::otimizacao::por_id("core_parking").unwrap();
    assert_eq!(m.estado(a).unwrap(), Estado::Padrao);
    m.aplicar("core_parking").unwrap();
    assert_eq!(estado.lock().unwrap().ac, 100);
    assert_eq!(m.estado(a).unwrap(), Estado::Ativo);
    m.aplicar("core_parking").unwrap();
    m.desfazer("core_parking").unwrap();
    let e = estado.lock().unwrap();
    assert_eq!((e.ac, e.dc), (10, 5));
    drop(e);
    let eventos = sistema.eventos();
    assert!(
        !eventos.iter().any(|e| e == "set" || e == "delete"),
        "{eventos:?}"
    );
}

#[test]
fn energia_inexistente_nao_finge_que_aplicou() {
    let sistema = SistemaFalso::novo();
    sistema.com_comandos(|_, _| Ok(exec(1, "configuração inexistente")));
    let m = motor(&sistema);
    let a = dp_core::windows::otimizacao::por_id("wifi_power").unwrap();
    assert_eq!(m.estado(a).unwrap(), Estado::Inaplicavel);
    assert!(m.aplicar("wifi_power").is_err());
    assert!(m.aplicados().is_empty());
}

#[test]
fn aviso_de_reinicio_some_depois_de_reiniciar() {
    let sistema = SistemaFalso::novo();
    sistema.definir_tempo(1000.0, 0.0); // PC ligado "desde sempre"
    let m = motor(&sistema);
    m.aplicar("throttling").unwrap(); // pede reinício
    m.aplicar("prio_sep").unwrap(); // não pede
    assert_eq!(
        m.aguardando_reinicio(),
        ["throttling".to_string()].into_iter().collect()
    );
    sistema.definir_tempo(1000.0, 1060.0); // reiniciou depois de aplicar
    assert!(m.aguardando_reinicio().is_empty());
    let dados = reinicio(&sistema).unwrap();
    assert!(
        dados.contains("throttling") && !dados.contains("prio_sep"),
        "{dados}"
    );
}

#[test]
fn texto_sz_volta_ao_original() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    let k = r"Control Panel\Keyboard";
    sistema
        .registro_falso()
        .definir(Raiz::Hkcu, k, "KeyboardDelay", Valor::Sz("1".into()));
    sistema
        .registro_falso()
        .definir(Raiz::Hkcu, k, "KeyboardSpeed", Valor::Sz("31".into()));
    m.aplicar("teclado").unwrap();
    assert_eq!(
        sistema.registro().get(Raiz::Hkcu, k, "KeyboardDelay"),
        Some(Valor::Sz("0".into()))
    );
    m.desfazer("teclado").unwrap();
    assert_eq!(
        sistema.registro().get(Raiz::Hkcu, k, "KeyboardDelay"),
        Some(Valor::Sz("1".into()))
    );
    assert_eq!(
        sistema.registro().get(Raiz::Hkcu, k, "KeyboardSpeed"),
        Some(Valor::Sz("31".into()))
    );
}

// --------------------------------------------------------------------------- ajustes do PowerShell

/// Os falsos do PowerShell de cada teste; devolvem o mesmo texto que o `dp.powershell` devolveria.
fn ps_memcomp(
    estado: Arc<Mutex<String>>,
    chamadas: Arc<Mutex<Vec<String>>>,
) -> impl FnMut(&str, std::time::Duration) -> Result<String, dp_core::Erro> + Send + 'static {
    move |script, _| {
        chamadas.lock().unwrap().push(script.to_string());
        let mut e = estado.lock().unwrap();
        if script.contains("Get-MMAgent") && !script.contains("-eq") {
            return Ok(e.clone());
        }
        if script.contains("Enable-MMAgent") && script.contains("'True' -eq 'True'") {
            *e = "True".to_string();
        } else if script.contains("MMAgent") && script.contains("'False' -eq 'True'") {
            *e = "False".to_string();
        }
        Ok(String::new())
    }
}

#[test]
fn aplica_e_desfaz_pelo_powershell() {
    let sistema = SistemaFalso::novo();
    let estado = Arc::new(Mutex::new("False".to_string()));
    let chamadas = Arc::new(Mutex::new(Vec::new()));
    sistema.com_powershell(ps_memcomp(Arc::clone(&estado), Arc::clone(&chamadas)));
    let m = motor(&sistema);
    let a = dp_core::windows::otimizacao::por_id("memcomp").unwrap();
    assert_eq!(m.estado(a).unwrap(), Estado::Padrao);
    m.aplicar("memcomp").unwrap();
    assert_eq!(*estado.lock().unwrap(), "True");
    assert_eq!(m.estado(a).unwrap(), Estado::Ativo);
    m.desfazer("memcomp").unwrap();
    assert_eq!(*estado.lock().unwrap(), "False");
    assert!(m.aplicados().is_empty());
}

#[test]
fn ja_ativo_nao_mexe_e_desfazer_nao_desliga() {
    let sistema = SistemaFalso::novo();
    let estado = Arc::new(Mutex::new("True".to_string()));
    let chamadas = Arc::new(Mutex::new(Vec::new()));
    sistema.com_powershell(ps_memcomp(Arc::clone(&estado), Arc::clone(&chamadas)));
    let m = motor(&sistema);
    m.aplicar("memcomp").unwrap();
    m.desfazer("memcomp").unwrap();
    assert_eq!(*estado.lock().unwrap(), "True");
    assert!(!chamadas
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.contains("Disable-MMAgent") && c.contains("'False' -eq 'True'")));
}

#[test]
fn recurso_inexistente_vira_nao_se_aplica() {
    let sistema = SistemaFalso::novo();
    sistema.com_powershell(|_, _| Err(dp_core::Erro::novo("cmdlet não existe")));
    let m = motor(&sistema);
    let a = dp_core::windows::otimizacao::por_id("pua").unwrap();
    assert_eq!(m.estado(a).unwrap(), Estado::Inaplicavel);
    assert!(m.aplicar("pua").is_err());
    assert!(m.aplicados().is_empty());
}

#[test]
fn protecao_do_sistema_nao_e_desligada_no_desfazer() {
    let sistema = SistemaFalso::novo();
    let estado = Arc::new(Mutex::new("0".to_string()));
    let gravados = Arc::new(Mutex::new(Vec::<String>::new()));
    let (e, g) = (Arc::clone(&estado), Arc::clone(&gravados));
    sistema.com_powershell(move |script, _| {
        if script.contains("SystemRestoreConfig") {
            return Ok(e.lock().unwrap().clone());
        }
        // o motor lê o ambiente (domínio/Entra/MDM) antes de aplicar; aqui só interessam os
        // scripts do próprio ajuste
        if script.contains("Enable-ComputerRestore") {
            g.lock().unwrap().push(script.to_string());
        }
        if script.contains("Enable-ComputerRestore") && script.contains("'1' -eq '1'") {
            *e.lock().unwrap() = "1".to_string();
        }
        Ok(String::new())
    });
    let m = motor(&sistema);
    m.aplicar("restauracao").unwrap();
    assert_eq!(*estado.lock().unwrap(), "1");
    let mensagem = m.desfazer("restauracao").unwrap();
    assert_eq!(*estado.lock().unwrap(), "1"); // desligar apagaria os pontos de restauração
    assert!(mensagem.contains("continua ligada"), "{mensagem}");
    let g = gravados.lock().unwrap();
    assert_eq!(g.len(), 1, "{g:?}");
}

#[test]
fn paginacao_guarda_e_devolve_tamanho_manual() {
    let sistema = SistemaFalso::novo();
    let estado = Arc::new(Mutex::new("False".to_string()));
    let e = Arc::clone(&estado);
    sistema.com_powershell(move |script, _| {
        if script.contains("AutomaticManagedPagefile") && !script.contains("Set-CimInstance") {
            return Ok(e.lock().unwrap().clone());
        }
        if script.contains("Set-CimInstance") {
            let mut v = e.lock().unwrap();
            if script.contains("Parse('True')") {
                *v = "True".to_string();
                drop(v);
                return Ok(String::new());
            }
            *v = "False".to_string();
        }
        Ok(String::new())
    });
    let m = motor(&sistema);
    let mem = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
    let manual = vec!["C:\\pagefile.sys 1024 2048".to_string()];
    sistema.registro_falso().definir(
        Raiz::Hklm,
        mem,
        "PagingFiles",
        Valor::MultiSz(manual.clone()),
    );
    m.aplicar("pagefile").unwrap();
    assert_eq!(*estado.lock().unwrap(), "True");
    m.desfazer("pagefile").unwrap();
    assert_eq!(*estado.lock().unwrap(), "False");
    assert_eq!(
        sistema.registro().get(Raiz::Hklm, mem, "PagingFiles"),
        Some(Valor::MultiSz(manual))
    );
}

#[test]
fn confere_de_novo_quando_o_windows_demora() {
    let sistema = SistemaFalso::novo();
    let leituras = Arc::new(Mutex::new(
        vec!["False", "False", "False", "True"].into_iter(),
    ));
    let l = Arc::clone(&leituras);
    sistema.com_powershell(move |script, _| {
        if script.contains("Get-MMAgent") && !script.contains("-eq") {
            return Ok(l.lock().unwrap().next().unwrap().to_string());
        }
        Ok(String::new())
    });
    let m = motor(&sistema);
    m.aplicar("memcomp").unwrap();
    assert_eq!(m.aplicados(), ["memcomp"]);
    assert_eq!(sistema.dormidas(), [0, 1]);
}

// --------------------------------------------------------------------------- PC de empresa e programas

#[test]
fn programa_ausente_fica_nao_se_aplica() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    let a = dp_core::windows::otimizacao::por_id("chrome_memoria").unwrap();
    assert_eq!(m.estado(a).unwrap(), Estado::Inaplicavel);
    assert!(m.bloqueado(a).contains("Chrome"));
    assert!(m.aplicar("chrome_memoria").is_err());
    sistema.registro_falso().definir(
        Raiz::Hklm,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe",
        "",
        Valor::Sz("C:\\chrome.exe".into()),
    );
    assert_eq!(m.bloqueado(a), "");
}

#[test]
fn pc_gerenciado_bloqueia_so_o_que_a_ti_controla() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    m.definir_ambiente(dp_core::windows::otimizacao::Ambiente {
        dominio: true,
        entra: false,
        mdm: false,
        nome_dominio: "EMPRESA".to_string(),
        gerenciado: true,
        descricao: "domínio EMPRESA".to_string(),
    });
    for aid in [
        "telemetria",
        "rede_descoberta",
        "unidades_admin",
        "pua",
        "smb1_off",
        "vpn_dns",
        "plano_max",
        "wifi_power",
    ] {
        let a = dp_core::windows::otimizacao::por_id(aid).unwrap();
        assert!(m.bloqueado(a).contains("empresa"), "{aid}");
    }
    for aid in ["impressora_padrao", "extensoes", "visual", "anuncios"] {
        let a = dp_core::windows::otimizacao::por_id(aid).unwrap();
        assert_eq!(m.bloqueado(a), "", "{aid}");
    }
    assert!(m.aplicar("telemetria").is_err());
    let lista = m.listar(Some(Perfil::Escritorio));
    let pua = lista.iter().find(|i| i.id == "pua").unwrap();
    assert!(!pua.bloqueado.is_empty());
    let impressora = lista.iter().find(|i| i.id == "impressora_padrao").unwrap();
    assert!(impressora.bloqueado.is_empty());
    assert!(lista.iter().all(|i| !i.nosso && !i.reiniciar));
    assert!(lista
        .iter()
        .all(|i| ["ATIVO", "PADRÃO", "PARCIAL", "N/A"].contains(&i.estado.as_str())));
}

// --------------------------------------------------------------------------- backup transacional

#[test]
fn original_vai_ao_disco_antes_da_primeira_alteracao() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    m.aplicar("mmcss").unwrap();
    let eventos = sistema.eventos();
    assert_eq!(
        eventos.first().map(String::as_str),
        Some("salvar"),
        "{eventos:?}"
    );
    let texto = backup(&sistema).unwrap();
    let json: serde_json::Value = serde_json::from_str(&texto).unwrap();
    assert!(json.get("mmcss").is_some(), "{texto}");
}

#[test]
fn falha_no_meio_desfaz_e_nao_deixa_entrada() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    let k = r"Control Panel\Keyboard";
    sistema
        .registro_falso()
        .definir(Raiz::Hkcu, k, "KeyboardDelay", Valor::Sz("1".into()));
    sistema.registro_falso().falhar_em(vec![2]); // o primeiro valor entra, o segundo falha
    let erro = m.aplicar("teclado").unwrap_err();
    assert!(erro.mensagem().contains("voltou ao original"), "{erro}");
    assert_eq!(
        sistema.registro().get(Raiz::Hkcu, k, "KeyboardDelay"),
        Some(Valor::Sz("1".into()))
    );
    assert_eq!(sistema.registro().get(Raiz::Hkcu, k, "KeyboardSpeed"), None);
    assert!(m.aplicados().is_empty());
}

#[test]
fn falha_na_volta_mantem_o_backup_para_desfazer() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    let k = r"Control Panel\Keyboard";
    sistema
        .registro_falso()
        .definir(Raiz::Hkcu, k, "KeyboardDelay", Valor::Sz("1".into()));
    sistema.registro_falso().falhar_em(vec![2, 3]); // aplica o segundo falha; a volta do primeiro também
    let erro = m.aplicar("teclado").unwrap_err();
    assert!(erro.mensagem().contains("use Desfazer"), "{erro}");
    assert_eq!(m.aplicados(), ["teclado"]); // o original continua guardado
    assert_eq!(
        sistema.registro().get(Raiz::Hkcu, k, "KeyboardDelay"),
        Some(Valor::Sz("0".into())) // ficou com o valor aplicado
    );
    sistema.registro_falso().falhar_em(Vec::new());
    m.desfazer("teclado").unwrap();
    assert_eq!(
        sistema.registro().get(Raiz::Hkcu, k, "KeyboardDelay"),
        Some(Valor::Sz("1".into()))
    );
    assert!(m.aplicados().is_empty());
}

#[test]
fn backup_corrompido_e_erro_nao_vira_vazio() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    let caminho = Path::new(BASE).join("otimizacao_backup.json");
    sistema
        .gravar_atomico(&caminho, "{isso não é json")
        .unwrap();
    let erro = m.aplicar("mmcss").unwrap_err();
    assert!(erro.mensagem().contains("corrompido"), "{erro}");
    assert_eq!(
        sistema.arquivo(&caminho).as_deref(),
        Some("{isso não é json")
    ); // preservado
    assert!(m.aplicados().is_empty()); // a lista não quebra a tela
    assert!(m.desfazer("mmcss").is_err());
}

#[test]
fn backup_com_formato_desconhecido_e_recusado() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    sistema
        .gravar_atomico(&Path::new(BASE).join("otimizacao_backup.json"), "[1, 2]")
        .unwrap();
    assert!(m.aplicar("prio_sep").is_err());
    assert!(m.desfazer("prio_sep").is_err());
}

#[test]
fn desfazer_falhando_mantem_a_entrada() {
    let plano = "381b4222-f694-41f0-9685-ff5bb260df2e";
    let restaurando = Arc::new(Mutex::new(false));
    let r = Arc::clone(&restaurando);
    let sistema = SistemaFalso::novo();
    tem_powercfg(&sistema, move |_, args| match args[0] {
        "/getactivescheme" => Ok(exec(
            0,
            &format!("GUID do Esquema de Energia: {plano}  (Equilibrado)"),
        )),
        "/qh" => Ok(exec(
            0,
            "Índice de Configuração de Energia de AC Atual: 0x0000000a\r\n\
             Índice de Configuração de Energia de DC Atual: 0x00000005\r\n",
        )),
        "/setacvalueindex" if *r.lock().unwrap() => Ok(exec(1, "acesso negado")),
        _ => Ok(exec(0, "")),
    });
    let m = motor(&sistema);
    m.aplicar("core_parking").unwrap();
    *restaurando.lock().unwrap() = true;
    let erro = m.desfazer("core_parking").unwrap_err();
    assert!(erro.mensagem().contains("não consegui devolver"), "{erro}");
    assert_eq!(m.aplicados(), ["core_parking"]); // ainda dá para tentar de novo
    *restaurando.lock().unwrap() = false;
    assert!(m.desfazer("core_parking").unwrap().contains("restaurado"));
    assert!(m.aplicados().is_empty());
}

// --------------------------------------------------------------------------- uma operação por vez

#[test]
fn segunda_operacao_e_recusada_enquanto_a_primeira_rodando() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    let (parado_tx, parado_rx) = mpsc::channel();
    let (liberar_tx, liberar_rx) = mpsc::channel::<()>();
    let motor_ref = &m;
    std::thread::scope(|escopo| {
        escopo.spawn(move || {
            let _guarda = motor_ref.trabalho().entrar().unwrap();
            parado_tx.send(()).unwrap();
            liberar_rx.recv().unwrap();
        });
        parado_rx.recv().unwrap();
        let erro = m.aplicar("mmcss").unwrap_err();
        assert_eq!(erro.mensagem(), MENSAGEM_EM_ANDAMENTO);
        assert!(m.aplicados().is_empty());
        assert!(sistema
            .registro_falso()
            .eventos()
            .iter()
            .all(|e| e == "salvar"));
        liberar_tx.send(()).unwrap();
    });
    m.aplicar("mmcss").unwrap();
    assert_eq!(m.aplicados(), ["mmcss"]);
}

#[test]
fn a_trava_do_motor_e_a_mesma_da_operacao() {
    let sistema = SistemaFalso::novo();
    let m = motor(&sistema);
    let guarda = m.trabalho().entrar().unwrap();
    assert!(m.trabalho().em_curso());
    // a mesma thread reentra (os lotes rodam dentro da trava)
    let segunda = m.trabalho().entrar().unwrap();
    drop(segunda);
    drop(guarda);
    assert!(!m.trabalho().em_curso());
}

// --------------------------------------------------------------------------- energia em todos os planos

#[test]
fn todos_planos_aplica_e_desfaz_em_cada_plano() {
    // Ajustes como "botões não fazem nada" valem por plano: o motor percorre todos os planos do PC.
    use std::collections::HashMap;
    type Planos = Arc<Mutex<HashMap<(String, String, String), (i64, i64)>>>;
    let map: Planos = Arc::new(Mutex::new(HashMap::new()));
    let m0 = Arc::clone(&map);
    let g1 = "11111111-1111-1111-1111-111111111111";
    let g2 = "22222222-2222-2222-2222-222222222222";
    for (plano, pbutton, sbutton) in [(g1, (1, 2), (3, 4)), (g2, (5, 6), (7, 8))] {
        let mut map = m0.lock().unwrap();
        map.insert(
            (
                plano.to_string(),
                "SUB_BUTTONS".to_string(),
                "PBUTTONACTION".to_string(),
            ),
            pbutton,
        );
        map.insert(
            (
                plano.to_string(),
                "SUB_BUTTONS".to_string(),
                "SBUTTONACTION".to_string(),
            ),
            sbutton,
        );
    }
    let m = Arc::clone(&map);
    let sistema = SistemaFalso::novo();
    tem_powercfg(&sistema, move |_, args| {
        let mut map = m.lock().unwrap();
        match args[0] {
            "/list" => Ok(exec(
                0,
                &format!(
                    "GUID do Esquema de Energia: {g1}  (Equilibrado)\n\
                     GUID do Esquema de Energia: {g2}  (Alto desempenho)"
                ),
            )),
            "/qh" => {
                let chave = (
                    args[1].to_string(),
                    args[2].to_string(),
                    args[3].to_string(),
                );
                match map.get(&chave) {
                    Some((ac, dc)) => Ok(exec(0, &format!("AC: 0x{ac:08x}\r\nDC: 0x{dc:08x}\r\n"))),
                    None => Ok(exec(1, "configuração inexistente")),
                }
            }
            "/setacvalueindex" | "/setdcvalueindex" => {
                let chave = (
                    args[1].to_string(),
                    args[2].to_string(),
                    args[3].to_string(),
                );
                let valor: i64 = args[4].parse().unwrap();
                let e = map.entry(chave).or_insert((0, 0));
                if args[0] == "/setacvalueindex" {
                    e.0 = valor;
                } else {
                    e.1 = valor;
                }
                Ok(exec(0, ""))
            }
            _ => Ok(exec(0, "")),
        }
    });
    let motor = motor(&sistema);
    let a = dp_core::windows::otimizacao::por_id("botoes_nada").unwrap();
    assert_eq!(motor.estado(a).unwrap(), Estado::Padrao);
    motor.aplicar("botoes_nada").unwrap();
    assert_eq!(motor.estado(a).unwrap(), Estado::Ativo);
    {
        let map = map.lock().unwrap();
        assert!(map.values().all(|v| *v == (0, 0)), "{map:?}");
    }
    motor.desfazer("botoes_nada").unwrap();
    let map = map.lock().unwrap();
    assert_eq!(
        map.get(&(
            g1.to_string(),
            "SUB_BUTTONS".to_string(),
            "PBUTTONACTION".to_string()
        )),
        Some(&(1, 2))
    );
    assert_eq!(
        map.get(&(
            g2.to_string(),
            "SUB_BUTTONS".to_string(),
            "SBUTTONACTION".to_string()
        )),
        Some(&(7, 8))
    );
    assert!(motor.aplicados().is_empty());
}

// --------------------------------------------------------------------------- plano de energia

#[test]
fn plano_maximo_herda_preferencias_e_cai_no_alto_desempenho() {
    // Equilibrado ativo; não há Desempenho Máximo, então o motor cria um (duplicatescheme) e ativa.
    // Se o Windows recusar o plano novo (Modern Standby), tenta o Alto Desempenho.
    let ativo = Arc::new(Mutex::new(
        "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
    ));
    let recusa = Arc::new(Mutex::new(false));
    let (a, r) = (Arc::clone(&ativo), Arc::clone(&recusa));
    let sistema = SistemaFalso::novo();
    tem_powercfg(&sistema, move |_, args| {
        let mut ativo = a.lock().unwrap();
        match args[0] {
            "/list" => Ok(exec(
                0,
                "GUID do Esquema de Energia: 381b4222-f694-41f0-9685-ff5bb260df2e  (Equilibrado)",
            )),
            "-duplicatescheme" => Ok(exec(
                0,
                "GUID do Esquema de Energia: 99999999-9999-9999-9999-999999999999  (Desempenho Máximo)",
            )),
            "/getactivescheme" => {
                let nome = if *ativo == super::ULTIMATE
                    || *ativo == "99999999-9999-9999-9999-999999999999"
                {
                    "Desempenho Máximo"
                } else if *ativo == super::ALTO_DESEMPENHO {
                    "Alto desempenho"
                } else {
                    "Equilibrado"
                };
                Ok(exec(
                    0,
                    &format!("GUID do Esquema de Energia: {ativo}  ({nome})"),
                ))
            }
            "/qh" => Ok(exec(
                0,
                "AC: 0x0000001e\r\nDC: 0x0000001e\r\n",
            )),
            "/setactive" => {
                if *r.lock().unwrap() && args[1] != super::ALTO_DESEMPENHO {
                    return Ok(exec(1, "não suportado"));
                }
                *ativo = args[1].to_string();
                Ok(exec(0, ""))
            }
            _ => Ok(exec(0, "")),
        }
    });
    let motor = motor(&sistema);
    let a = dp_core::windows::otimizacao::por_id("plano_max").unwrap();
    assert_eq!(motor.estado(a).unwrap(), Estado::Padrao);
    let msg = motor.aplicar("plano_max").unwrap();
    assert!(msg.contains("Desempenho Máximo ativo"), "{msg}");
    assert_eq!(motor.estado(a).unwrap(), Estado::Ativo);
    motor.desfazer("plano_max").unwrap();
    assert_eq!(
        *ativo.lock().unwrap(),
        "381b4222-f694-41f0-9685-ff5bb260df2e"
    );
    assert_eq!(motor.estado(a).unwrap(), Estado::Padrao);

    // segundo PC: o plano novo é recusado e o motor cai no Alto Desempenho
    *recusa.lock().unwrap() = true;
    *ativo.lock().unwrap() = "381b4222-f694-41f0-9685-ff5bb260df2e".to_string();
    let msg = motor.aplicar("plano_max").unwrap();
    assert!(msg.contains("Alto Desempenho ativo"), "{msg}");
    assert_eq!(*ativo.lock().unwrap(), super::ALTO_DESEMPENHO);
}

// --------------------------------------------------------------------------- boot (bcd) e rede descoberta

#[test]
fn bcd_exige_bitlocker_desligado_e_desfaz_pelo_bcdedit() {
    let bcd: Arc<Mutex<std::collections::HashMap<String, Option<String>>>> =
        Arc::new(Mutex::new(std::collections::HashMap::new()));
    bcd.lock()
        .unwrap()
        .insert("disabledynamictick".into(), Some("No".into()));
    bcd.lock()
        .unwrap()
        .insert("useplatformclock".into(), Some("Yes".into()));
    let b = Arc::clone(&bcd);
    let sistema = SistemaFalso::novo();
    sistema.com_comandos(move |programa, args| {
        let mut b = b.lock().unwrap();
        match (programa.to_string_lossy().as_ref(), args[0]) {
            ("manage-bde", "-status") => Ok(exec(0, "Status da Proteção: Desativada")),
            ("bcdedit", _) => match args[0] {
                "/enum" => {
                    let texto = b
                        .iter()
                        .filter_map(|(nome, valor)| valor.as_ref().map(|v| format!("{nome} {v}")))
                        .collect::<Vec<_>>()
                        .join("\r\n");
                    Ok(exec(0, &format!("Windows Boot Loader\r\n{texto}\r\n")))
                }
                "/set" => {
                    b.insert(args[1].to_string(), Some(args[2].to_string()));
                    Ok(exec(0, "operação concluída"))
                }
                "/deletevalue" => {
                    b.insert(args[1].to_string(), None);
                    Ok(exec(0, "operação concluída"))
                }
                _ => Ok(exec(1, "comando desconhecido")),
            },
            _ => Ok(exec(1, "comando desconhecido")),
        }
    });
    let motor = motor(&sistema);
    motor.aplicar("timer").unwrap();
    assert_eq!(
        bcd.lock().unwrap().get("disabledynamictick"),
        Some(&Some("yes".to_string()))
    );
    assert_eq!(bcd.lock().unwrap().get("useplatformclock"), Some(&None));
    motor.desfazer("timer").unwrap();
    assert_eq!(
        bcd.lock().unwrap().get("disabledynamictick"),
        Some(&Some("no".to_string()))
    );
    assert_eq!(
        bcd.lock().unwrap().get("useplatformclock"),
        Some(&Some("yes".to_string()))
    );
}

#[test]
fn nagle_encontra_as_interfaces_com_ip_e_desfaz() {
    let interfaces = super::TCPIP_INTERFACES;
    let sistema = SistemaFalso::novo();
    sistema.registro_falso().definir_subchaves(
        Raiz::Hklm,
        interfaces,
        &["{A1}", "{A2}", "{SEM-IP}"],
    );
    sistema.registro_falso().definir(
        Raiz::Hklm,
        &format!(r"{interfaces}\{{A1}}"),
        "DhcpIPAddress",
        Valor::Sz("10.0.0.2".into()),
    );
    sistema.registro_falso().definir(
        Raiz::Hklm,
        &format!(r"{interfaces}\{{A2}}"),
        "IPAddress",
        Valor::MultiSz(vec!["192.168.0.5".into()]),
    );
    let motor = motor(&sistema);
    let a = dp_core::windows::otimizacao::por_id("nagle").unwrap();
    assert_eq!(motor.estado(a).unwrap(), Estado::Padrao);
    motor.aplicar("nagle").unwrap();
    assert_eq!(motor.estado(a).unwrap(), Estado::Ativo);
    for sub in ["{A1}", "{A2}"] {
        for nome in ["TcpAckFrequency", "TCPNoDelay", "TcpDelAckTicks"] {
            assert!(
                sistema
                    .registro()
                    .get(Raiz::Hklm, &format!(r"{interfaces}\{sub}"), nome)
                    .is_some(),
                "{sub} {nome}"
            );
        }
    }
    // a interface sem IP não é tocada
    assert_eq!(
        sistema.registro().get(
            Raiz::Hklm,
            &format!(r"{interfaces}\{{SEM-IP}}"),
            "TcpAckFrequency"
        ),
        None
    );
    motor.desfazer("nagle").unwrap();
    assert_eq!(motor.estado(a).unwrap(), Estado::Padrao);
}
