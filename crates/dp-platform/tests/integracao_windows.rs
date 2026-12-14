//! Teste de integração em Windows **de verdade** (máquina descartável do GitHub Actions).
//!
//! Faz o que os testes unitários não podem: aplica e desfaz cada ajuste no registro real, instala
//! os componentes de jogos, roda a verificação de drivers, consulta os catálogos Lenovo/Dell/HP,
//! baixa e confere pacotes reais e roda o diagnóstico e os reparos da Saúde.
//!
//! É o `tests/integracao_windows.py` reescrito em Rust: os mesmos grupos (menos a interface, que
//! vira a checagem do `.exe` no workflow). NÃO rode no seu PC: ele altera o sistema.
//!
//! Uso (só Windows, como administrador):
//!
//! ```text
//! cargo test -p dp-platform --test integracao_windows -- --ignored --test-threads=1 --nocapture otimiza
//! ```
//!
//! Cada teste é um grupo e fica `#[ignore]` por padrão, para o CI comum (sem intenção de alterar a
//! máquina) não executá-lo. Deixe o `--test-threads=1`: os grupos mexem no mesmo sistema.

#![cfg(windows)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dp_core::windows::drivers::{
    avaliar, estavel, fabricante_peca, vcmp, Candidato, Dispositivo, Nivel, Origem,
    Status as StatusDriver, Tipo as TipoDriver,
};
use dp_core::windows::jogos::{Status as StatusJogo, Tipo as TipoJogo, CATALOGO};
use dp_core::windows::otimizacao::{Estado, AJUSTES};
use dp_core::windows::relatorio::recomendados;
use dp_core::windows::saude::avaliar as avaliar_saude;
use dp_platform::windows::arquivos::{is_admin, Pastas};
use dp_platform::windows::fontes::{
    amd::{amd_pacotes, fonte_amd},
    catalogo::fonte_catalogo,
    dell::fonte_dell,
    hp::fonte_hp,
    lenovo::fonte_lenovo,
    nvidia::fonte_nvidia,
    Acesso, AcessoReal,
};
use dp_platform::windows::instalacao::{instalar_lista, ponto_restauracao, versao_instalada};
use dp_platform::windows::jogos::{baixar, instalar, verificar};
use dp_platform::windows::otimizacao::{sistema::SistemaReal, Motor};
use dp_platform::windows::scan::{scan, Opcoes};
use dp_platform::windows::{relogio, saude};
use regex::Regex;

// --------------------------------------------------------------------------- utilidades

/// Uma checagem de um grupo: acumula falhas e avisos, como o teste do Python.
struct Checagem {
    grupo: &'static str,
    falhas: Vec<String>,
    avisos: Vec<String>,
}

impl Checagem {
    fn novo(grupo: &'static str) -> Self {
        Checagem {
            grupo,
            falhas: Vec::new(),
            avisos: Vec::new(),
        }
    }

    fn ok(&mut self, condicao: bool, mensagem: impl Into<String>) {
        let mensagem = mensagem.into();
        if condicao {
            println!("  [ OK ] {mensagem}");
        } else {
            println!("  [FALHA] {mensagem}");
            self.falhas.push(mensagem);
        }
    }

    fn aviso(&mut self, mensagem: impl Into<String>) {
        let mensagem = mensagem.into();
        println!("  [AVISO] {mensagem}");
        self.avisos.push(mensagem);
    }

    fn falhou(&mut self, mensagem: impl Into<String>) {
        let mensagem = mensagem.into();
        println!("  [FALHA] {mensagem}");
        self.falhas.push(mensagem);
    }

    fn terminar(self) {
        println!(
            "\n{}: {} falha(s), {} aviso(s)",
            self.grupo,
            self.falhas.len(),
            self.avisos.len()
        );
        for aviso in &self.avisos {
            println!("  aviso: {aviso}");
        }
        for falha in &self.falhas {
            println!("  FALHA: {falha}");
        }
        assert!(
            self.falhas.is_empty(),
            "{}: {} falha(s)",
            self.grupo,
            self.falhas.len()
        );
    }
}

fn titulo(texto: &str) {
    println!("\n{}\n{}\n{}", "=".repeat(78), texto, "=".repeat(78));
}

fn exigir_admin() {
    assert!(
        is_admin(),
        "este teste altera o sistema: rode como administrador (o runner do GitHub Actions é)"
    );
}

/// As pastas do app numa pasta temporária própria (o backup e o cache não se misturam com os do
/// app instalado). O `sys32` é o de verdade, porque os comandos são reais.
fn pastas_temp(nome: &str) -> Pastas {
    let raiz = std::env::temp_dir().join(format!("dp_integracao_{nome}_{}", std::process::id()));
    let saida = raiz.join("saida");
    let base = raiz.join("base");
    let cache = raiz.join("cache");
    for pasta in [&saida, &base, &cache] {
        std::fs::create_dir_all(pasta).expect("pasta temporária do teste");
    }
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    Pastas {
        base,
        cache,
        saida: saida.clone(),
        estado: saida.join("ultimo_scan.json"),
        sys32: Path::new(&root).join("System32"),
    }
}

/// O sistema e o acesso de verdade, com as pastas do teste.
fn ambiente(nome: &str) -> (Pastas, SistemaReal, AcessoReal) {
    let pastas = pastas_temp(nome);
    let sistema = SistemaReal::novo(&pastas);
    let acesso = AcessoReal::novo(pastas.clone());
    (pastas, sistema, acesso)
}

/// Um dispositivo de teste com os Hardware IDs dados (o primeiro é o `id`, com `\1`).
fn dispositivo(hwids: &[&str], classe: &str) -> Dispositivo {
    let hw: Vec<String> = hwids.iter().map(|h| h.to_uppercase()).collect();
    Dispositivo {
        id: format!("{}\\1", hw[0]),
        nome: hw[0].clone(),
        classe: classe.to_string(),
        barramento: hw[0].split('\\').next().unwrap_or("").to_string(),
        hwids: hw.clone(),
        mids: hw,
        ..Dispositivo::default()
    }
}

fn candidato(titulo: &str, versao: &str) -> Candidato {
    Candidato {
        titulo: titulo.to_string(),
        versao: Some(versao.to_string()),
        ..Candidato::default()
    }
}

// --------------------------------------------------------------------------- otimização

#[test]
#[ignore = "aplica e desfaz ajustes no sistema real; só na máquina descartável do CI"]
fn otimiza() {
    exigir_admin();
    titulo("OTIMIZAÇÃO: aplicar -> conferir -> desfazer -> conferir que voltou ao original");
    let (pastas, sistema, _acesso) = ambiente("otimiza");
    let motor = Motor::novo(&sistema, pastas.base.clone());
    let mut c = Checagem::novo("otimiza");

    println!("  ambiente: {:#?}", motor.ambiente());
    println!(
        "  Chrome: {} | Firefox: {} | Office: {} | LibreOffice: {}",
        motor.tem_chrome(),
        motor.tem_firefox(),
        motor.tem_office(),
        motor.tem_libreoffice()
    );
    for item in motor.listar(None) {
        println!("    estado inicial  {:<16} {}", item.id, item.estado);
    }

    // Ambientes onde o ajuste legitimamente não se aplica (VM sem GPU PCI, sem Wi-Fi...).
    // `memcomp` no Windows Server às vezes não liga na hora; o app é para Windows 10/11.
    let pode_nao_aplicar: &[&str] = &[
        "memcomp",
        "msi_gpu",
        "wifi_power",
        "pcie_aspm",
        "usb_suspend",
        "core_parking",
        "timer",
        "hibernacao",
        "nagle",
    ];

    for ajuste in AJUSTES {
        let id = ajuste.id;
        let estado_inicial = match motor.estado(ajuste) {
            Ok(estado) => estado,
            Err(ex) => {
                c.falhou(format!("{id}: não consegui ler o estado: {ex}"));
                continue;
            }
        };
        let bloqueio = motor.bloqueado(ajuste);
        if estado_inicial == Estado::Inaplicavel || !bloqueio.is_empty() {
            let motivo = if bloqueio.is_empty() {
                "recurso ausente"
            } else {
                bloqueio.as_str()
            };
            c.aviso(format!("{id}: não se aplica a esta máquina ({motivo})"));
            continue;
        }
        match motor.aplicar(id) {
            Ok(mensagem) => println!("    {id:<16} aplicado: {mensagem}"),
            Err(ex) => {
                if pode_nao_aplicar.contains(&id) {
                    c.aviso(format!("{id}: não aplicou neste ambiente: {ex}"));
                } else {
                    c.falhou(format!("{id}: não aplicou neste ambiente: {ex}"));
                }
                if motor.aplicados().iter().any(|a| a == id) {
                    c.falhou(format!("{id}: deixou backup mesmo falhando"));
                }
                continue;
            }
        }
        let estado_aplicado = motor.estado(ajuste).unwrap_or(Estado::Inaplicavel);
        if estado_aplicado != Estado::Ativo {
            let mensagem = format!(
                "{id}: aplicou mas o estado lido é {}",
                estado_aplicado.codigo()
            );
            if pode_nao_aplicar.contains(&id) {
                c.aviso(mensagem);
            } else {
                c.falhou(mensagem);
            }
        }
        // A segunda aplicação não pode estragar o backup.
        let _ = motor.aplicar(id);
        if let Err(ex) = motor.desfazer(id) {
            c.falhou(format!("{id}: desfazer falhou: {ex}"));
            continue;
        }
        let depois = motor.estado(ajuste).unwrap_or(Estado::Inaplicavel);
        if ajuste.nao_desfaz.is_some() {
            if depois != estado_inicial {
                c.ok(
                    true,
                    format!(
                        "{id:<16} {} -> {} -> mantido de propósito",
                        estado_inicial.codigo(),
                        estado_aplicado.codigo()
                    ),
                );
            } else {
                c.falhou(format!(
                    "{id}: aplicou mas não mudou o estado, mesmo sem desfazer"
                ));
            }
        } else if depois != estado_inicial {
            c.falhou(format!(
                "{id}: desfazer NÃO restaurou (antes {} depois {})",
                estado_inicial.codigo(),
                depois.codigo()
            ));
        } else if motor.aplicados().iter().any(|a| a == id) {
            c.falhou(format!("{id}: continuou no backup depois de desfazer"));
        } else {
            c.ok(
                true,
                format!(
                    "{id:<16} {} -> {} -> restaurado",
                    estado_inicial.codigo(),
                    estado_aplicado.codigo()
                ),
            );
        }
    }

    // Tudo de uma vez, na ordem da tela, e "desfazer tudo".
    let mut antes: HashMap<&str, Estado> = HashMap::new();
    for ajuste in AJUSTES {
        if let Ok(estado) = motor.estado(ajuste) {
            antes.insert(ajuste.id, estado);
        }
    }
    let mut aplicados = Vec::new();
    for ajuste in AJUSTES {
        if motor.estado(ajuste) == Ok(Estado::Inaplicavel) || !motor.bloqueado(ajuste).is_empty() {
            continue;
        }
        if motor.aplicar(ajuste.id).is_ok() {
            aplicados.push(ajuste.id);
        }
    }
    for id in motor.aplicados() {
        let _ = motor.desfazer(&id);
    }
    let mut nao_restaurou = Vec::new();
    for ajuste in AJUSTES {
        if ajuste.nao_desfaz.is_some() {
            continue;
        }
        let depois = motor.estado(ajuste).ok();
        if antes.get(ajuste.id) != depois.as_ref() {
            nao_restaurou.push(ajuste.id);
        }
    }
    if nao_restaurou.is_empty() {
        c.ok(
            true,
            format!(
                "aplicar {} juntos + desfazer tudo: sistema idêntico ao original",
                aplicados.len()
            ),
        );
    } else {
        c.falhou(format!(
            "aplicar {} juntos + desfazer tudo: NÃO restaurou {}",
            aplicados.len(),
            nao_restaurou.join(", ")
        ));
    }
    c.terminar();
}

// --------------------------------------------------------------------------- jogos

#[test]
#[ignore = "instala componentes no sistema real; só na máquina descartável do CI"]
fn jogos() {
    exigir_admin();
    titulo("JOGOS: verificar -> instalar tudo o que falta (links oficiais) -> verificar de novo");
    let (pastas, sistema, acesso) = ambiente("jogos");
    let mut c = Checagem::novo("jogos");

    let antes = verificar(&sistema);
    for item in &antes {
        println!(
            "    antes   {:<12} {:<14} {}",
            item.id,
            item.status.texto(),
            item.detalhe
        );
    }
    let ids: Vec<&str> = antes
        .iter()
        .filter(|i| {
            matches!(i.status, StatusJogo::Falta | StatusJogo::Desatualizado) && i.instalavel
        })
        .map(|i| i.id)
        .collect();
    println!("  instalando: {ids:?}");
    let resultado = instalar(&sistema, &acesso, &ids, &pastas.saida);
    for (nome, mensagem) in &resultado.falha {
        c.falhou(format!("instalação de {nome}: {mensagem}"));
    }
    let depois = verificar(&sistema);
    let por_id: HashMap<&str, &dp_core::windows::jogos::Item> =
        depois.iter().map(|i| (i.id, i)).collect();
    for id in &ids {
        let Some(item) = por_id.get(id) else {
            c.falhou(format!("{id}: sumiu da verificação depois de instalar"));
            continue;
        };
        if item.status == StatusJogo::Ok {
            c.ok(
                true,
                format!("{id}: instalado e detectado ({})", item.detalhe),
            );
        } else if matches!(*id, "net35" | "directplay") && resultado.reboot {
            c.aviso(format!(
                "{id}: instalado, mas só aparece depois de reiniciar ({})",
                item.detalhe
            ));
        } else {
            c.falhou(format!(
                "{id}: depois de instalar continua {} ({})",
                item.status.texto(),
                item.detalhe
            ));
        }
    }
    for item in &depois {
        if item.status == StatusJogo::Info && item.id != "vulkan" {
            c.falhou(format!(
                "{}: verificação quebrou: {}",
                item.id, item.detalhe
            ));
        }
    }
    c.terminar();
}

#[test]
#[ignore = "baixa todos os pacotes oficiais; só na máquina descartável do CI"]
fn links() {
    exigir_admin();
    titulo("JOGOS: todos os links oficiais respondem e o arquivo tem assinatura do fabricante");
    let (pastas, _sistema, acesso) = ambiente("links");
    let mut c = Checagem::novo("links");

    for componente in &CATALOGO {
        let Some(url) = componente.url else {
            continue;
        };
        let assinante = componente.signer.unwrap_or_default();
        println!("    {:<12} {}", componente.id, url);
        let arquivo = match baixar(&acesso, componente, &pastas.saida) {
            Ok(arquivo) => arquivo,
            Err(ex) => {
                c.falhou(format!("{}: {ex}", componente.id));
                continue;
            }
        };
        let alvo = if componente.tipo == TipoJogo::Openal {
            // O instalador do OpenAL vem dentro do ZIP; a assinatura é a do `.exe` extraído.
            let destino = arquivo.parent().unwrap_or(&pastas.saida).to_path_buf();
            match dp_platform::windows::jogos::extrair_zip(&arquivo, &destino, 100) {
                Ok(()) => achar_executavel(&destino).unwrap_or(arquivo.clone()),
                Err(ex) => {
                    c.falhou(format!("{}: extrair o ZIP: {ex}", componente.id));
                    continue;
                }
            }
        } else {
            arquivo.clone()
        };
        match acesso.assinatura(&alvo) {
            Ok((estado, assunto)) => {
                let tamanho = std::fs::metadata(&arquivo)
                    .map(|m| m.len() as f64 / 1e6)
                    .unwrap_or(0.0);
                c.ok(
                    estado == "Valid" && assunto.to_lowercase().contains(&assinante.to_lowercase()),
                    format!(
                        "{:<12} {tamanho:5.1} MB  {}  [{estado}]",
                        componente.id,
                        assunto.split(',').next().unwrap_or("")
                    ),
                );
            }
            Err(ex) => c.falhou(format!("{}: assinatura: {ex}", componente.id)),
        }
    }
    c.terminar();
}

fn achar_executavel(pasta: &Path) -> Option<PathBuf> {
    let mut pilha = vec![pasta.to_path_buf()];
    while let Some(pasta) = pilha.pop() {
        for entrada in std::fs::read_dir(&pasta).ok()? {
            let caminho = entrada.ok()?.path();
            if caminho.is_dir() {
                pilha.push(caminho);
            } else if caminho
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                return Some(caminho);
            }
        }
    }
    None
}

// --------------------------------------------------------------------------- drivers

#[test]
#[ignore = "instala drivers de verdade; só na máquina descartável do CI"]
fn drivers() {
    exigir_admin();
    titulo("DRIVERS: verificação completa (inventário, Windows Update, Catálogo, relatório)");
    let (pastas, sistema, acesso) = ambiente("drivers");
    let mut c = Checagem::novo("drivers");

    let opcoes = Opcoes {
        nao_abrir: true,
        ..Opcoes::default()
    };
    let inicio = Instant::now();
    let mut estado = match scan(&sistema, &acesso, &pastas, &opcoes, relogio::agora()) {
        Ok(estado) => estado,
        Err(ex) => {
            c.falhou(format!("scan: {ex}"));
            c.terminar();
            return;
        }
    };
    c.ok(
        estado.devices.len() >= 5,
        format!("inventário: {} dispositivos", estado.devices.len()),
    );
    for fonte in &estado.fontes {
        c.ok(
            !fonte.resultado.starts_with("falhou"),
            format!("fonte {}: {}", fonte.nome, fonte.resultado),
        );
    }
    let relatorio = Path::new(&estado.relatorio);
    let tamanho = std::fs::metadata(relatorio).map(|m| m.len()).unwrap_or(0);
    c.ok(
        tamanho > 5000,
        format!(
            "relatório HTML: {} bytes ({})",
            tamanho,
            relatorio.display()
        ),
    );
    println!("  scan em {:.0} s", inicio.elapsed().as_secs_f64());

    // A versão instalada (usada para conferir a troca de driver), antes de instalar qualquer coisa.
    if let Some(d) = estado
        .devices
        .iter()
        .find(|d| d.versao.is_some() && !d.id.is_empty())
    {
        let lida = versao_instalada(&sistema, &d.id);
        c.ok(
            vcmp(Some(&lida), d.versao.as_deref()) == Some(0),
            format!(
                "leitura da versão instalada: {} = {lida} (inventário: {})",
                d.nome.chars().take(40).collect::<String>(),
                d.versao.as_deref().unwrap_or("")
            ),
        );
    }

    let recomendados = recomendados(&mut estado.devices);
    c.ok(
        true,
        format!("recomendados para instalar: {}", recomendados.len()),
    );
    for &(di, ci) in recomendados.iter().take(10) {
        let d = &estado.devices[di];
        let b = &d.candidatos[ci];
        println!(
            "      {:<10} {:<50} {:?} -> {:?} [{}]",
            d.status.texto(),
            d.nome.chars().take(50).collect::<String>(),
            d.versao.as_deref().unwrap_or(""),
            b.versao.as_deref().unwrap_or(""),
            b.cid
        );
    }
    if !recomendados.is_empty() {
        let candidatos: Vec<Candidato> = recomendados
            .iter()
            .take(3)
            .map(|&(di, ci)| estado.devices[di].candidatos[ci].clone())
            .collect();
        let resultado = instalar_lista(&sistema, &acesso, &candidatos, &pastas.saida);
        for (cand, mensagem) in &resultado.ok {
            c.ok(true, format!("instalou {}: {mensagem}", cand.cid));
        }
        for (cand, mensagem) in &resultado.falha {
            c.aviso(format!("não instalou {}: {mensagem}", cand.cid));
        }
    }
    let (criado, mensagem) = ponto_restauracao(&sistema);
    if criado {
        c.ok(true, "ponto de restauração: criado");
    } else {
        c.aviso(format!(
            "ponto de restauração: {}",
            mensagem.chars().take(150).collect::<String>()
        ));
    }
    c.terminar();
}

// --------------------------------------------------------------------------- catálogos OEM

#[test]
#[ignore = "consulta e baixa dos catálogos oficiais; só na máquina descartável do CI"]
fn oem() {
    exigir_admin();
    titulo("CATÁLOGOS DOS FABRICANTES: Lenovo, Dell e HP respondem e o formato continua o mesmo");
    let (pastas, _sistema, acesso) = ambiente("oem");
    let mut c = Checagem::novo("oem");
    let base = dp_core::windows::drivers::Sistema {
        build: 26100,
        arch: "AMD64".to_string(),
        display: "24H2".to_string(),
        ..Default::default()
    };

    // --- Lenovo: ThinkPad T490 (20N2); os IDs dos dispositivos saem do próprio catálogo.
    let mut devs = vec![
        dispositivo(
            &[
                r"PCI\VEN_8086&DEV_9DF0&SUBSYS_00348086&REV_30",
                r"PCI\VEN_8086&DEV_9DF0",
            ],
            "NET",
        ),
        dispositivo(
            &[
                r"PCI\VEN_8086&DEV_3EA0&SUBSYS_229217AA&REV_02",
                r"PCI\VEN_8086&DEV_3EA0",
            ],
            "DISPLAY",
        ),
        dispositivo(
            &[
                r"HDAUDIO\FUNC_01&VEN_10EC&DEV_0257&SUBSYS_17AA2292&REV_1000",
                r"HDAUDIO\FUNC_01&VEN_10EC&DEV_0257",
            ],
            "MEDIA",
        ),
        dispositivo(&[r"ACPI\VEN_INT&DEV_34BB"], "SYSTEM"),
        dispositivo(
            &[
                r"PCI\VEN_8086&DEV_15BE&SUBSYS_229217AA&REV_30",
                r"PCI\VEN_8086&DEV_15BE",
            ],
            "SYSTEM",
        ),
    ];
    let sistema_lenovo = dp_core::windows::drivers::Sistema {
        mfr: "LENOVO".to_string(),
        model: "20N2CTO1WW".to_string(),
        ..base.clone()
    };
    match fonte_lenovo(&acesso, &sistema_lenovo, &mut devs) {
        Ok(resultado) => {
            let n: usize = devs.iter().map(|d| d.candidatos.len()).sum();
            c.ok(
                resultado.starts_with("ok") && n > 0,
                format!("Lenovo 20N2: {resultado} | {n} candidatos"),
            );
            if let Some(cand) = menor_pacote(&devs) {
                let arq = dp_platform::windows::download::baixar_um(
                    &_sistema,
                    &acesso,
                    &cand,
                    &pastas.saida,
                );
                match arq {
                    Ok(Some(arquivo)) => {
                        let mb = std::fs::metadata(&arquivo)
                            .map(|m| m.len() as f64 / 1e6)
                            .unwrap_or(0.0);
                        c.ok(
                            true,
                            format!("Lenovo: baixou {mb:.1} MB, hash e assinatura conferem"),
                        );
                        if let Some(extract) = cand.extrair.as_deref() {
                            match dp_platform::windows::instalacao::argv_seguro(
                                &_sistema,
                                &acesso,
                                extract,
                                arquivo.parent().unwrap_or(&pastas.saida),
                            ) {
                                Ok(argv) => println!("      comando de extração: {argv:?}"),
                                Err(ex) => c.aviso(format!("Lenovo: argv de extração: {ex}")),
                            }
                        }
                    }
                    Ok(None) => c.aviso("Lenovo: o pacote escolhido não tem download"),
                    Err(ex) => c.falhou(format!("Lenovo: download/validação: {ex}")),
                }
            }
        }
        Err(ex) => c.falhou(format!("Lenovo: {ex}")),
    }

    // --- Dell: pega do próprio catálogo um modelo com driver para Windows 11.
    match escolher_alvo_dell(&acesso) {
        Ok((sku, hw)) => {
            let mut devs = vec![dispositivo(&[&format!("{hw}&REV_01"), &hw], "DISPLAY")];
            let sistema_dell = dp_core::windows::drivers::Sistema {
                mfr: "Dell Inc.".to_string(),
                sku: sku.clone(),
                ..base.clone()
            };
            let mut do_modelo = Vec::new();
            match fonte_dell(&acesso, &sistema_dell, &mut devs, &mut do_modelo) {
                Ok(resultado) => {
                    let n: usize = devs.iter().map(|d| d.candidatos.len()).sum();
                    c.ok(
                        resultado.starts_with("ok") && n > 0,
                        format!("Dell SKU {sku}: {resultado} | {n} candidatos"),
                    );
                    if let Some(cand) = menor_pacote(&devs) {
                        if cand.tamanho < 300_000_000 {
                            match dp_platform::windows::download::baixar_um(
                                &_sistema,
                                &acesso,
                                &cand,
                                &pastas.saida,
                            ) {
                                Ok(Some(arquivo)) => {
                                    let mb = std::fs::metadata(&arquivo)
                                        .map(|m| m.len() as f64 / 1e6)
                                        .unwrap_or(0.0);
                                    c.ok(
                                        true,
                                        format!(
                                            "Dell: baixou {mb:.1} MB, MD5 e assinatura conferem"
                                        ),
                                    );
                                }
                                Ok(None) => c.aviso("Dell: o pacote escolhido não tem download"),
                                Err(ex) => c.falhou(format!("Dell: download: {ex}")),
                            }
                        }
                    }
                }
                Err(ex) => c.falhou(format!("Dell: {ex}")),
            }
        }
        Err(ex) => c.falhou(format!("Dell: catálogo: {ex}")),
    }

    // --- HP: pega da lista uma plataforma com Windows 11.
    match escolher_plataforma_hp(&acesso) {
        Ok((plat, produto)) => {
            let mut devs = vec![dispositivo(&[r"PCI\VEN_8086&DEV_9DF0"], "NET")];
            let sistema_hp = dp_core::windows::drivers::Sistema {
                mfr: "HP".to_string(),
                bbproduct: plat.clone(),
                ..base.clone()
            };
            let mut do_modelo = Vec::new();
            match fonte_hp(&acesso, &sistema_hp, &mut devs, &mut do_modelo) {
                Ok(resultado) => c.ok(
                    resultado.starts_with("ok"),
                    format!("HP plataforma {plat} ({produto}): {resultado}"),
                ),
                Err(ex) => c.falhou(format!("HP plataforma {plat}: {ex}")),
            }
        }
        Err(ex) => c.falhou(format!("HP: lista de plataformas: {ex}")),
    }
    c.terminar();
}

fn menor_pacote(devs: &[Dispositivo]) -> Option<Candidato> {
    devs.iter()
        .flat_map(|d| d.candidatos.iter())
        .filter(|c| {
            c.tipo == TipoDriver::Driver
                && c.url.is_some()
                && (c.sha256.is_some() || c.md5.is_some())
        })
        .min_by_key(|c| c.tamanho)
        .cloned()
}

/// O primeiro `SoftwareComponent` de driver com Windows 11 no catálogo da Dell: (System ID, HW ID).
fn escolher_alvo_dell(acesso: &dyn Acesso) -> Result<(String, String), dp_core::Erro> {
    let xml = dp_platform::windows::fontes::cab_xml(
        acesso,
        "https://downloads.dell.com/catalog/CatalogPC.cab",
        "dell_CatalogPC.cab",
        24.0,
    )?;
    let texto = dp_platform::windows::fontes::xml_texto(&xml, "Dell", 64)?;
    let doc = dp_platform::windows::fontes::documento(&texto, "Dell")?;
    for sc in dp_platform::windows::fontes::descendentes(doc.root_element(), "SoftwareComponent") {
        let driver = dp_platform::windows::fontes::filho(sc, "ComponentType")
            .map(|n| dp_platform::windows::fontes::atributo(n, "value"))
            .unwrap_or_default()
            == "DRVR";
        let win11 = dp_platform::windows::fontes::descendentes(sc, "OperatingSystem")
            .iter()
            .any(|o| {
                matches!(
                    dp_platform::windows::fontes::atributo(*o, "osCode").as_str(),
                    "W21P4" | "W11TM"
                )
            });
        if !driver || !win11 {
            continue;
        }
        let pci = dp_platform::windows::fontes::descendentes(sc, "PCIInfo")
            .into_iter()
            .next();
        let modelo = dp_platform::windows::fontes::descendentes(sc, "Model")
            .into_iter()
            .next();
        let (Some(pci), Some(modelo)) = (pci, modelo) else {
            continue;
        };
        let subvendor = dp_platform::windows::fontes::atributo(pci, "subVendorID");
        if subvendor.is_empty() {
            continue;
        }
        let sku = dp_platform::windows::fontes::atributo(modelo, "systemID").to_uppercase();
        let hw = format!(
            r"PCI\VEN_{}&DEV_{}&SUBSYS_{}{}",
            dp_platform::windows::fontes::atributo(pci, "vendorID").to_uppercase(),
            dp_platform::windows::fontes::atributo(pci, "deviceID").to_uppercase(),
            dp_platform::windows::fontes::atributo(pci, "subDeviceID").to_uppercase(),
            subvendor.to_uppercase()
        );
        return Ok((sku, hw));
    }
    Err(dp_core::Erro::novo(
        "nenhum driver de Windows 11 no catálogo da Dell",
    ))
}

/// A primeira `Platform` com Windows 11 24H2/23H2: (System ID, nome do produto).
fn escolher_plataforma_hp(acesso: &dyn Acesso) -> Result<(String, String), dp_core::Erro> {
    let xml = dp_platform::windows::fontes::cab_xml(
        acesso,
        "https://hpia.hpcloud.hp.com/ref/platformList.cab",
        "hp_platformList.cab",
        72.0,
    )?;
    let texto = dp_platform::windows::fontes::xml_texto(&xml, "HP", 64)?;
    let doc = dp_platform::windows::fontes::documento(&texto, "HP")?;
    for plataforma in dp_platform::windows::fontes::descendentes(doc.root_element(), "Platform") {
        let ok = dp_platform::windows::fontes::filhos(plataforma, "OS")
            .iter()
            .any(|os| {
                let onze = dp_platform::windows::fontes::filho(*os, "IsWindows11")
                    .map(|n| dp_platform::windows::fontes::texto_do_no(n))
                    .unwrap_or_default();
                let versao = dp_platform::windows::fontes::filho(*os, "OSReleaseIdDisplay")
                    .map(|n| dp_platform::windows::fontes::texto_do_no(n))
                    .unwrap_or_default();
                onze == "true" && (versao == "24H2" || versao == "23H2")
            });
        if !ok {
            continue;
        }
        let ids = dp_platform::windows::fontes::filho(plataforma, "SystemID")
            .map(|n| dp_platform::windows::fontes::texto_do_no(n))
            .unwrap_or_default();
        let plat = ids.split(',').next().unwrap_or("").trim().to_uppercase();
        let produto = dp_platform::windows::fontes::filho(plataforma, "ProductName")
            .map(|n| dp_platform::windows::fontes::texto_do_no(n))
            .unwrap_or_default();
        if !plat.is_empty() {
            return Ok((plat, produto));
        }
    }
    Err(dp_core::Erro::novo(
        "nenhuma plataforma com Windows 11 na lista da HP",
    ))
}

// --------------------------------------------------------------------------- peças

/// Hardware IDs reais (o 1º é o mais específico); várias marcas e tipos de peça.
const PECAS: &[(&str, &str, &[&str])] = &[
    (
        "Wi-Fi Intel AX210 (placa avulsa)",
        "NET",
        &[
            r"PCI\VEN_8086&DEV_2725&SUBSYS_00248086",
            r"PCI\VEN_8086&DEV_2725",
        ],
    ),
    (
        "Wi-Fi Intel AX201 (CNVi)",
        "NET",
        &[
            r"PCI\VEN_8086&DEV_A0F0&SUBSYS_02448086",
            r"PCI\VEN_8086&DEV_A0F0",
        ],
    ),
    (
        "Wi-Fi Intel 9560 (ThinkPad T490)",
        "NET",
        &[
            r"PCI\VEN_8086&DEV_9DF0&SUBSYS_00348086",
            r"PCI\VEN_8086&DEV_9DF0",
        ],
    ),
    (
        "Wi-Fi Realtek RTL8822CE",
        "NET",
        &[
            r"PCI\VEN_10EC&DEV_C822&SUBSYS_C82210EC",
            r"PCI\VEN_10EC&DEV_C822",
        ],
    ),
    (
        "Rede Realtek RTL8111/8168 (ASUS)",
        "NET",
        &[
            r"PCI\VEN_10EC&DEV_8168&SUBSYS_86771043",
            r"PCI\VEN_10EC&DEV_8168",
        ],
    ),
    (
        "Vídeo Intel UHD 620 (ThinkPad T490)",
        "DISPLAY",
        &[
            r"PCI\VEN_8086&DEV_3EA0&SUBSYS_229217AA",
            r"PCI\VEN_8086&DEV_3EA0",
        ],
    ),
    (
        "Vídeo AMD Radeon (Ryzen 5000U, ASUS)",
        "DISPLAY",
        &[
            r"PCI\VEN_1002&DEV_164C&SUBSYS_1E121043",
            r"PCI\VEN_1002&DEV_164C",
        ],
    ),
    (
        "Vídeo NVIDIA GTX 1650 Mobile",
        "DISPLAY",
        &[
            r"PCI\VEN_10DE&DEV_1F99&SUBSYS_3A4317AA",
            r"PCI\VEN_10DE&DEV_1F99",
        ],
    ),
    (
        "Áudio Realtek ALC257 (ThinkPad T490)",
        "MEDIA",
        &[
            r"HDAUDIO\FUNC_01&VEN_10EC&DEV_0257&SUBSYS_17AA2292",
            r"HDAUDIO\FUNC_01&VEN_10EC&DEV_0257",
        ],
    ),
    (
        "Bluetooth Intel (AX210)",
        "BLUETOOTH",
        &[r"USB\VID_8087&PID_0032&REV_0000", r"USB\VID_8087&PID_0032"],
    ),
    (
        "Bluetooth Realtek",
        "BLUETOOTH",
        &[r"USB\VID_0BDA&PID_B00C&REV_0000", r"USB\VID_0BDA&PID_B00C"],
    ),
    (
        "Serial IO Intel (ThinkPad T490)",
        "SYSTEM",
        &[
            r"PCI\VEN_8086&DEV_9DE8&SUBSYS_229217AA",
            r"PCI\VEN_8086&DEV_9DE8",
        ],
    ),
    (
        "Controle Xbox (USB)",
        "XNACOMPOSITE",
        &[r"USB\VID_045E&PID_02EA&REV_0408", r"USB\VID_045E&PID_02EA"],
    ),
    (
        "Impressora HP (USB)",
        "PRINTER",
        &[r"USB\VID_03F0&PID_2B2A&MI_00", r"USB\VID_03F0&PID_2B2A"],
    ),
];

#[test]
#[ignore = "consulta o Catálogo da Microsoft ao vivo; só na máquina descartável do CI"]
fn pecas() {
    exigir_admin();
    titulo("PEÇAS: Catálogo da Microsoft ao vivo; o escolhido é do fabricante da peça, exato e estável");
    let (_pastas, _sistema, acesso) = ambiente("pecas");
    let mut c = Checagem::novo("pecas");
    let sistema = dp_core::windows::drivers::Sistema {
        build: 26100,
        arch: "AMD64".to_string(),
        ..Default::default()
    };
    let mut devs: Vec<Dispositivo> = PECAS
        .iter()
        .map(|(nome, classe, hw)| {
            let mut d = dispositivo(hw, classe);
            d.nome = (*nome).to_string();
            d.inbox = true;
            d.sem_driver = true;
            d.erro = 28;
            d.pc_oem = "lenovo".to_string();
            d.oem_consultado = true;
            d
        })
        .collect();

    match fonte_catalogo(&acesso, &sistema, &mut devs, 150) {
        Ok(resultado) => println!("  {resultado}"),
        Err(ex) => {
            c.falhou(format!("Catálogo: {ex}"));
            c.terminar();
            return;
        }
    }
    let re_lenovo = Regex::new("(?i)lenovo").expect("regex do Lenovo");
    for d in &mut devs {
        avaliar(d);
        let Some(b) = d.melhor.and_then(|i| d.candidatos.get(i)) else {
            println!(
                "    {:<38} nenhum driver aceito",
                d.nome.chars().take(38).collect::<String>()
            );
            continue;
        };
        let peca = fabricante_peca(d);
        let provedor = b.provedor.clone().unwrap_or_default();
        // O app compara sem diferenciar maiúsculas (`(?i)`, como o `re.I` do Python).
        let certa = peca.as_ref().is_none_or(|p| {
            Regex::new(&format!("(?i){}", p.regex)).is_ok_and(|re| re.is_match(&provedor))
        }) || re_lenovo.is_match(&provedor);
        println!(
            "    {:<38} peça={:<10} -> {} {} | {}",
            d.nome.chars().take(38).collect::<String>(),
            d.fabricante_peca,
            provedor,
            b.versao.as_deref().unwrap_or(""),
            b.titulo.chars().take(70).collect::<String>()
        );
        c.ok(
            certa,
            format!(
                "{}: driver de {provedor} {}",
                d.nome,
                if certa {
                    "(fabricante certo)"
                } else {
                    "NÃO é do fabricante da peça"
                }
            ),
        );
        c.ok(estavel(b), format!("{}: versão estável", d.nome));
        c.ok(
            b.nivel == Nivel::Exato,
            format!("{}: Hardware ID exato na lista oficial do pacote", d.nome),
        );
    }
    c.terminar();
}

// --------------------------------------------------------------------------- NVIDIA e AMD

#[test]
#[ignore = "baixa um driver da NVIDIA; só na máquina descartável do CI"]
fn nvidia() {
    exigir_admin();
    titulo("NVIDIA: site oficial ao vivo — produto certo, WHQL estável, link oficial e assinatura");
    let (pastas, sistema, acesso) = ambiente("nvidia");
    let mut c = Checagem::novo("nvidia");
    let re_versao = Regex::new(r"\d{3}\.\d{2}").expect("regex da versão NVIDIA");
    let gpus: &[(&str, bool)] = &[
        ("NVIDIA GeForce GTX 1650", true),
        ("NVIDIA GeForce RTX 3060 Laptop GPU", true),
        ("NVIDIA GeForce RTX 4060", false),
        ("NVIDIA GeForce RTX 3080", false),
        ("NVIDIA GeForce GTX 1660 SUPER", false),
    ];
    let mut baixado = false;
    for (nome, notebook) in gpus {
        let mut devs = vec![dispositivo(&[r"PCI\VEN_10DE&DEV_0000"], "DISPLAY")];
        devs[0].nome = (*nome).to_string();
        devs[0].versao = Some("31.0.15.0000".to_string());
        let sistema_core = dp_core::windows::drivers::Sistema {
            build: 26100,
            notebook: *notebook,
            ..Default::default()
        };
        match fonte_nvidia(&acesso, &sistema_core, &mut devs) {
            Ok(resultado) => {
                println!(
                    "    {:<40} {:<8} {}",
                    nome,
                    if *notebook { "notebook" } else { "desktop" },
                    resultado.chars().take(120).collect::<String>()
                );
            }
            Err(ex) => {
                c.falhou(format!("{nome}: {ex}"));
                continue;
            }
        }
        let Some(cand) = devs[0]
            .candidatos
            .iter()
            .find(|x| x.origem == Origem::Nvidia)
        else {
            c.falhou(format!(
                "{nome}: nenhum driver encontrado no site da NVIDIA"
            ));
            continue;
        };
        let nv = cand.nv_version.clone().unwrap_or_default();
        let okv = re_versao.is_match(&nv)
            && nv
                .split('.')
                .next()
                .and_then(|n| n.parse::<u32>().ok())
                .is_some_and(|n| n >= 500);
        c.ok(
            okv && estavel(cand),
            format!(
                "{nome}: {nv} ({}) estável e recente",
                cand.titulo.chars().take(60).collect::<String>()
            ),
        );
        let url = cand.url.clone().unwrap_or_default();
        c.ok(
            url.starts_with("https://") && url.contains("nvidia.com/"),
            format!(
                "{nome}: link oficial {}",
                url.chars().take(90).collect::<String>()
            ),
        );
        if !baixado {
            let inicio = Instant::now();
            match dp_platform::windows::download::baixar_um(&sistema, &acesso, cand, &pastas.saida)
            {
                Ok(Some(arquivo)) => {
                    let mb = std::fs::metadata(&arquivo)
                        .map(|m| m.len() as f64 / 1e6)
                        .unwrap_or(0.0);
                    c.ok(
                        true,
                        format!(
                            "{nome}: baixou {mb:.0} MB em {:.0} s, assinatura da NVIDIA confere",
                            inicio.elapsed().as_secs_f64()
                        ),
                    );
                    baixado = true;
                }
                Ok(None) => {}
                Err(ex) => c.falhou(format!("{nome}: download/assinatura: {ex}")),
            }
        }
        if baixado {
            // A assinatura tem de ser do fabricante certo: o mesmo arquivo, esperando outro
            // assinante, é recusado.
            let errado = Candidato {
                assinante: Some("Intel Corporation".to_string()),
                ..cand.clone()
            };
            match dp_platform::windows::download::baixar_um(
                &sistema,
                &acesso,
                &errado,
                &pastas.saida,
            ) {
                Ok(_) => c.falhou("arquivo da NVIDIA aceito como se fosse da Intel"),
                Err(ex) => c.ok(
                    true,
                    format!(
                        "assinante errado é recusado: {}",
                        ex.to_string().chars().take(80).collect::<String>()
                    ),
                ),
            }
            break;
        }
    }
    c.terminar();
}

#[test]
#[ignore = "consulta o site oficial da AMD ao vivo; só na máquina descartável do CI"]
fn amd() {
    exigir_admin();
    titulo("AMD: site oficial ao vivo — só WHQL, lista de chips aceitos, link oficial");
    let (_pastas, _sistema, acesso) = ambiente("amd");
    let mut c = Checagem::novo("amd");
    let pacotes = match amd_pacotes(&acesso) {
        Ok(pacotes) => pacotes,
        Err(ex) => {
            c.falhou(format!("manifesto da AMD: {ex}"));
            c.terminar();
            return;
        }
    };
    c.ok(
        !pacotes.is_empty(),
        format!("{} pacote(s) WHQL publicados pela AMD", pacotes.len()),
    );
    let re_amd = Regex::new(r"(amd|ati)\.com/").expect("regex da AMD");
    for p in &pacotes {
        let versao = p
            .get("externalbuildversion")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let edicao = p
            .get("edition")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let fullbuild = p
            .get("fullbuild")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let skus = p
            .get("skus")
            .and_then(|v| v.as_array())
            .map(|v| v.len())
            .unwrap_or(0);
        println!(
            "    Adrenalin {versao} | {skus} chips | {}",
            fullbuild.chars().take(90).collect::<String>()
        );
        c.ok(
            estavel(&candidato(&edicao, &versao)),
            format!("{versao}: estável"),
        );
        c.ok(
            fullbuild.starts_with("https://") && re_amd.is_match(&fullbuild),
            format!("{versao}: link oficial"),
        );
    }
    let Some(sku) = pacotes
        .first()
        .and_then(|p| p.get("skus"))
        .and_then(|v| v.as_array())
        .and_then(|v| v.first())
        .and_then(|v| v.as_str())
        .map(str::to_string)
    else {
        c.aviso("a AMD não publicou chips na lista");
        c.terminar();
        return;
    };
    let (dev_id, rev) = sku.split_once('-').unwrap_or((&sku, "00"));
    let mut devs = vec![dispositivo(
        &[&format!(
            r"PCI\VEN_1002&DEV_{dev_id}&SUBSYS_00000000&REV_{rev}"
        )],
        "DISPLAY",
    )];
    devs[0].nome = format!("AMD Radeon (chip {sku})");
    let sistema = dp_core::windows::drivers::Sistema {
        build: 26100,
        ..Default::default()
    };
    match fonte_amd(&acesso, &sistema, &mut devs) {
        Ok(resultado) => println!("   {resultado}"),
        Err(ex) => c.falhou(format!("fonte AMD: {ex}")),
    }
    let Some(cand) = devs[0].candidatos.iter().find(|x| x.origem == Origem::Amd) else {
        c.falhou(format!("chip {sku} da lista não recebeu o pacote da AMD"));
        c.terminar();
        return;
    };
    c.ok(
        cand.manual.is_some()
            && cand
                .pagina
                .as_deref()
                .is_some_and(|p| p.starts_with("https://www.amd.com/")),
        format!(
            "AMD: só aviso + página oficial ({})",
            cand.pagina
                .as_deref()
                .unwrap_or("")
                .chars()
                .take(80)
                .collect::<String>()
        ),
    );
    // A AMD fica fora da instalação automática.
    let mut dev = devs[0].clone();
    avaliar(&mut dev);
    dev.status = StatusDriver::Atualizar;
    let rec = recomendados(std::slice::from_mut(&mut dev));
    c.ok(rec.is_empty(), "AMD: fora da instalação automática");
    c.terminar();
}

// --------------------------------------------------------------------------- sondagem dos sites

const SONDAS: &[(&str, &str)] = &[
    (
        "NVIDIA: tipos de produto",
        "https://www.nvidia.com/Download/API/lookupValueSearch.aspx?TypeID=1",
    ),
    (
        "NVIDIA: séries de GeForce",
        "https://www.nvidia.com/Download/API/lookupValueSearch.aspx?TypeID=2&ParentID=1",
    ),
    (
        "NVIDIA: sistemas",
        "https://www.nvidia.com/Download/API/lookupValueSearch.aspx?TypeID=4",
    ),
    (
        "NVIDIA: busca de driver (GTX 1650 notebook, Win11, DCH, WHQL)",
        "https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php?func=DriverManualLookup&psid=123&pfid=889&osID=135&languageCode=1033&beta=0&isWHQL=1&dch=1&upCRD=0&sort1=0&numberOfResults=2",
    ),
    (
        "AMD: manifesto do Adrenalin",
        "https://drivers.amd.com/drivers/installer/json/version.json",
    ),
    ("Intel: DSA", "https://dsadata.intel.com/"),
    (
        "Intel: centro de downloads (Wi-Fi)",
        "https://www.intel.com/content/www/us/en/download/19351/windows-10-and-windows-11-wi-fi-drivers-for-intel-wireless-adapters.html",
    ),
    (
        "Realtek: downloads",
        "https://www.realtek.com/Download/List?cate_id=593",
    ),
    (
        "AMD: detalhes do Adrenalin WHQL (Win11)",
        "https://www2.ati.com/drivers/installer/json/DrvDldDetails_Consumer_WHQL_Win11.json",
    ),
    (
        "ASUS: sistemas do modelo M1502IA",
        "https://www.asus.com/support/api/product.asmx/GetPDOS?website=global&model=M1502IA&pdhashedid=",
    ),
    (
        "ASUS: drivers do M1502IA (Win11 64)",
        "https://www.asus.com/support/api/product.asmx/GetPDDrivers?website=global&model=M1502IA&osid=52&pdhashedid=",
    ),
    (
        "ASUS: BIOS do M1502IA",
        "https://www.asus.com/support/api/product.asmx/GetPDBIOS?website=global&model=M1502IA&pdhashedid=",
    ),
];

#[test]
#[ignore = "só lê os sites oficiais; roda na máquina descartável do CI"]
fn sites() {
    titulo("SONDAGEM: o que os sites oficiais dos fabricantes respondem (só leitura)");
    let (_pastas, _sistema, acesso) = ambiente("sites");
    let re_espacos = Regex::new(r"\s+").expect("regex de espaços");
    for (nome, url) in SONDAS {
        match acesso.baixar(url, Duration::from_secs(40)) {
            Ok(dados) => {
                let texto = String::from_utf8_lossy(&dados);
                let limpo = re_espacos.replace_all(&texto, " ");
                let limite = if nome.contains("AMD") { 4000 } else { 700 };
                println!(
                    "  [{:>8} bytes] {nome}\n      {}\n      {}",
                    dados.len(),
                    url.chars().take(120).collect::<String>(),
                    limpo.chars().take(limite).collect::<String>()
                );
            }
            Err(ex) => println!(
                "  [   falhou] {nome}: {}",
                ex.to_string().chars().take(150).collect::<String>()
            ),
        }
    }
}

// --------------------------------------------------------------------------- saúde

#[test]
#[ignore = "executa reparos de verdade; só na máquina descartável do CI"]
fn saude() {
    exigir_admin();
    titulo("SAÚDE DO PC: diagnóstico real e cada reparo executado de verdade");
    let (pastas, sistema, _acesso) = ambiente("saude");
    let mut c = Checagem::novo("saude");
    let motor = Motor::novo(&sistema, pastas.base.clone());

    let inicio = Instant::now();
    let diagnostico = match saude::diagnostico(&sistema) {
        Ok(d) => d,
        Err(ex) => {
            c.falhou(format!("diagnóstico: {ex}"));
            c.terminar();
            return;
        }
    };
    println!("  diagnóstico em {:.0} s", inicio.elapsed().as_secs_f64());
    let mut faltando = Vec::new();
    for chave in [
        "ram_gb",
        "uptime_h",
        "c_livre_gb",
        "firewall",
        "update_dias",
        "uac",
        "discos",
        "spooler",
    ] {
        if diagnostico.get(chave).is_none_or(|v| v.is_null()) {
            faltando.push(chave);
        }
    }
    c.ok(
        faltando.is_empty(),
        format!(
            "diagnóstico leu tudo{}",
            if faltando.is_empty() {
                String::new()
            } else {
                format!(", menos {faltando:?}")
            }
        ),
    );
    for item in avaliar_saude(&diagnostico, Some(&motor.ambiente())) {
        println!(
            "    {:<9} {:<20} {:<32} {}",
            item.status.texto(),
            item.grupo,
            item.nome.chars().take(32).collect::<String>(),
            item.detalhe.chars().take(70).collect::<String>()
        );
    }

    let longos = std::env::var("REPAROS_LONGOS").is_ok_and(|v| v == "1");
    if !longos {
        c.aviso("chkdsk, SFC e DISM pulados: o código da Saúde do PC não mudou neste commit");
    }
    let mut ids: Vec<&str> = vec!["dns", "spooler", "temp"];
    if longos {
        ids.extend(["chkdsk", "sfc", "dism"]);
    }
    for id in ids {
        let inicio = Instant::now();
        match saude::executar(id, &sistema, motor.trabalho()) {
            Ok((ok, _reiniciar, mensagem)) => c.ok(
                ok,
                format!(
                    "reparo {id:<8} {:>5.0} s  {}",
                    inicio.elapsed().as_secs_f64(),
                    mensagem.chars().take(160).collect::<String>()
                ),
            ),
            Err(ex) => c.falhou(format!(
                "reparo {id:<8} {:>5.0} s  {}",
                inicio.elapsed().as_secs_f64(),
                ex.to_string().chars().take(160).collect::<String>()
            )),
        }
    }
    c.aviso("reparo rede_reset não executado aqui: derrubaria a rede da máquina de teste");
    c.terminar();
}
