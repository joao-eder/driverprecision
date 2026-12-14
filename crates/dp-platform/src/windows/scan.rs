//! O `scan` do Python: inventário, as sete fontes, a avaliação, o estado e o relatório.
//!
//! Orquestra o que já existe: `dp_core::windows::drivers::avaliar` decide, as fontes de
//! [`super::fontes`] buscam, e o [`Estado`] grava `ultimo_scan.json` + o HTML. A ordem e as
//! mensagens são as do Python.

use std::fs;
use std::path::Path;
use std::time::Instant;

use dp_core::windows::drivers::{
    avaliar, eh_amd_video, eh_nvidia, fabricante, links_oem, Candidato,
};
use dp_core::windows::relatorio::{resumo_console, Estado, Fonte};
use dp_core::Erro;

use super::arquivos::Pastas;
use super::fontes::{
    amd::fonte_amd, catalogo::fonte_catalogo, dell::fonte_dell, hp::fonte_hp, lenovo::fonte_lenovo,
    nvidia::fonte_nvidia, wu::fonte_wu, Acesso,
};
use super::inventario::inventario;
use super::otimizacao::Sistema;
use super::VERSAO;

/// As opções do `scan` (as flags do `argparse`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Opcoes {
    pub sem_oem: bool,
    pub sem_wu: bool,
    pub sem_catalogo: bool,
    pub sem_fabricantes: bool,
    pub nao_abrir: bool,
}

/// Os fabricantes que têm catálogo próprio (`CATALOGOS_OEM`).
fn tem_catalogo(f: &str) -> bool {
    matches!(f, "lenovo" | "dell" | "hp")
}

/// `inventario()` + fontes + `avaliar` + estado + relatório.
pub fn scan(
    sistema: &dyn Sistema,
    acesso: &dyn Acesso,
    pastas: &Pastas,
    opcoes: &Opcoes,
    agora: dp_core::windows::relatorio::DataHora,
) -> Result<Estado, Erro> {
    let inicio = Instant::now();
    fs::create_dir_all(&pastas.saida).map_err(Erro::from)?;
    sistema.log("[1/5] Lendo hardware (WMI/PnP)...");
    let (pc, mut devs) = inventario(sistema)?;
    sistema.log(&format!(
        "      {} {} | SKU {} | placa {} | BIOS {} | {} build {}.{}",
        pc.mfr,
        pc.model,
        pc.sku,
        pc.bbproduct,
        pc.bios,
        pc.os,
        pc.build,
        opt(pc.ubr)
    ));
    sistema.log(&format!("      {} dispositivos físicos", devs.len()));

    let sys = pc.sistema();
    let f = fabricante(&sys);
    let mut fontes: Vec<Fonte> = Vec::new();
    let mut sistema_vec: Vec<Candidato> = Vec::new();

    sistema.log("[2/5] Catálogo oficial do fabricante...");
    if tem_catalogo(f) && !opcoes.sem_oem {
        let nome = format!("OEM {}", f.to_uppercase());
        let resultado = match f {
            "lenovo" => fonte_lenovo(acesso, &sys, &mut devs),
            "dell" => fonte_dell(acesso, &sys, &mut devs, &mut sistema_vec),
            _ => fonte_hp(acesso, &sys, &mut devs, &mut sistema_vec),
        }
        .unwrap_or_else(|e| format!("falhou: {e}"));
        fontes.push(Fonte { nome, resultado });
    } else {
        fontes.push(Fonte {
            nome: "OEM".to_string(),
            resultado: "fabricante sem catálogo público (PC montado ou marca não suportada) - \
                        usando WU e Catálogo por Hardware ID"
                .to_string(),
        });
    }
    sistema.log(&format!(
        "      {}",
        fontes.last().expect("fonte OEM").resultado
    ));

    sistema.log("[3/5] Windows Update (só busca, nada é instalado)...");
    if !opcoes.sem_wu {
        let resultado = fonte_wu(acesso, &sys, &mut devs)
            .unwrap_or_else(|e| format!("falhou: {}", corta_erro(&e)));
        fontes.push(Fonte {
            nome: "Windows Update".to_string(),
            resultado,
        });
        sistema.log(&format!(
            "      {}",
            fontes.last().expect("fonte WU").resultado
        ));
    }
    if !opcoes.sem_fabricantes && devs.iter().any(eh_amd_video) {
        sistema.log("      Site oficial da AMD (Adrenalin WHQL)...");
        let resultado = fonte_amd(acesso, &sys, &mut devs)
            .unwrap_or_else(|e| format!("falhou: {}", corta_erro(&e)));
        fontes.push(Fonte {
            nome: "AMD (site oficial)".to_string(),
            resultado,
        });
        sistema.log(&format!(
            "      {}",
            fontes.last().expect("fonte AMD").resultado
        ));
    }
    if !opcoes.sem_fabricantes && devs.iter().any(eh_nvidia) {
        sistema.log("      Site oficial da NVIDIA (Game Ready WHQL)...");
        let resultado = fonte_nvidia(acesso, &sys, &mut devs)
            .unwrap_or_else(|e| format!("falhou: {}", corta_erro(&e)));
        fontes.push(Fonte {
            nome: "NVIDIA (site oficial)".to_string(),
            resultado,
        });
        sistema.log(&format!(
            "      {}",
            fontes.last().expect("fonte NVIDIA").resultado
        ));
    }

    sistema.log("[4/5] Microsoft Update Catalog por Hardware ID...");
    if !opcoes.sem_catalogo {
        let resultado =
            fonte_catalogo(acesso, &sys, &mut devs, 150).unwrap_or_else(|e| format!("falhou: {e}"));
        fontes.push(Fonte {
            nome: "MS Update Catalog".to_string(),
            resultado,
        });
        sistema.log(&format!(
            "      {}",
            fontes.last().expect("fonte catálogo").resultado
        ));
    }

    sistema.log("[5/5] Analisando...");
    let oem_ok = tem_catalogo(f)
        && fontes
            .iter()
            .any(|x| x.nome.starts_with("OEM ") && x.resultado.starts_with("ok"));
    for d in &mut devs {
        d.pc_oem = f.to_string();
        d.oem_consultado = oem_ok;
        avaliar(d);
    }
    devs.sort_by(|a, b| {
        (Estado::ordem(a.status), a.classe.as_str(), a.nome.as_str()).cmp(&(
            Estado::ordem(b.status),
            b.classe.as_str(),
            b.nome.as_str(),
        ))
    });

    let duracao = (inicio.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    let mut estado = Estado {
        gerado: agora.iso(),
        versao: VERSAO.to_string(),
        computador: pc,
        fontes,
        devices: devs,
        sistema: sistema_vec,
        links: links_oem(&sys),
        duracao_s: duracao,
        relatorio: String::new(),
    };
    let rel = pastas.saida.join(estado.nome_do_relatorio(agora));
    estado.relatorio = rel.to_string_lossy().into_owned();
    let json = serde_json::to_string_pretty(&estado)
        .map_err(|e| Erro::novo(format!("JSON do estado: {e}")))?;
    super::arquivos::texto_atomico(&pastas.estado, &json).map_err(Erro::from)?;
    super::arquivos::texto_atomico(&rel, &dp_core::windows::relatorio::relatorio_html(&estado))
        .map_err(Erro::from)?;
    sistema.log("");
    for linha in resumo_console(&estado) {
        sistema.log(&linha);
    }
    sistema.log(&format!(
        "\nRelatório: {}\nEstado:    {}",
        rel.display(),
        pastas.estado.display()
    ));
    if !opcoes.nao_abrir {
        abrir_relatorio(&rel);
    }
    Ok(estado)
}

/// O `str(e)[:200]` do Python (as fontes de site cortam a mensagem de erro).
fn corta_erro(e: &Erro) -> String {
    e.to_string().chars().take(200).collect()
}

fn opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map(|x| x.to_string())
        .unwrap_or_else(|| "None".to_string())
}

/// `os.startfile(rel)`: abre o relatório no navegador padrão, sem passar por shell.
pub fn abrir_relatorio(caminho: &Path) {
    abrir_com_o_windows(&caminho.to_string_lossy());
}

/// `webbrowser.open(url)`: abre um endereço no navegador padrão, sem passar por shell.
pub fn abrir_url(url: &str) {
    abrir_com_o_windows(url);
}

fn abrir_com_o_windows(alvo: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
        let operacao = wide("open");
        let arquivo = wide(alvo);
        // SAFETY: as strings ficam vivas até a chamada terminar; o resto é nulo, como o
        // `os.startfile`/`webbrowser.open` (que usam a associação padrão do sistema).
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                operacao.as_ptr(),
                arquivo.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = alvo;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::{AcessoFalso, SistemaFalso};
    use dp_core::windows::relatorio::DataHora;

    fn pastas() -> Pastas {
        let raiz = std::env::temp_dir().join(crate::windows::texto::nome_temporario("dp_scan_"));
        let saida = raiz.join("saida");
        Pastas {
            base: raiz.join("base"),
            cache: raiz.join("cache"),
            estado: saida.join("ultimo_scan.json"),
            saida,
            sys32: Path::new(r"C:\Windows").join("System32"),
        }
    }

    fn agora() -> DataHora {
        DataHora::de_epoch(1_700_000_000.0)
    }

    #[test]
    fn scan_grava_estado_e_relatorio_e_ordena() {
        let s = SistemaFalso::novo();
        s.definir_ambiente("SystemRoot", r"C:\Windows");
        s.com_powershell(|script, _| {
            if script.contains("Win32_PnPEntity") {
                Ok(
                    r#"{"system":{"mfr":"LENOVO","model":"20XW","build":22631,"arch":"AMD64","computer":"PC"},"devices":[
                        {"id":"PCI\\VEN_8086&DEV_9DF0","name":"Video","cls":"DISPLAY","hwids":["PCI\\VEN_8086&DEV_9DF0"],"err":0,"present":true,"inf":"oem1.inf"},
                        {"id":"PCI\\VEN_8086&DEV_1234","name":"Rede","cls":"NET","hwids":["PCI\\VEN_8086&DEV_1234"],"err":0,"present":true,"inf":""}
                    ]}"#
                    .into(),
                )
            } else {
                Ok(String::new())
            }
        });
        let a = AcessoFalso::novo();
        // Nenhuma fonte consegue nada: o scan ainda tem de terminar e gravar.
        let pastas = pastas();
        let opcoes = Opcoes {
            sem_oem: true,
            sem_wu: true,
            sem_catalogo: true,
            sem_fabricantes: true,
            nao_abrir: true,
        };
        let e = scan(&s, &a, &pastas, &opcoes, agora()).unwrap();
        assert_eq!(e.devices.len(), 2);
        assert!(e.fontes.iter().any(|f| f.nome == "OEM"));
        // INSTALAR (sem driver) vem antes de OK.
        assert_eq!(e.devices[0].classe, "NET");
        assert!(
            pastas.estado.exists() && Path::new(&e.relatorio).exists(),
            "estado/relatório"
        );
        let _ = fs::remove_dir_all(&pastas.saida);
    }
}
