//! Dados das páginas Drivers, Jogos e Otimização: coletores (com botões de ação na GUI) e as
//! verificações de Otimização, todas somente leitura e sempre por [`Fonte`].

use std::collections::HashSet;

use super::checks;
use super::Verificacao;
use crate::Fonte;
use dp_core::{Nivel, Relatorio, Resultado};

// --------------------------------------------------------------------------- Drivers e firmware

/// Um dispositivo de firmware com atualização pendente no LVFS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmwareAtualizacao {
    pub dispositivo: String,
    pub quantidade: usize,
}

/// Um dispositivo que tem driver proprietário recomendado pelo Ubuntu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispositivoDriver {
    pub modelo: String,
    pub pacote: String,
    pub instalado: bool,
}

/// O que as páginas "Drivers e firmware" mostram (e o que os botões instalam).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DadosDrivers {
    pub firmware: Vec<FirmwareAtualizacao>,
    pub dispositivos: Vec<DispositivoDriver>,
}

impl DadosDrivers {
    /// Lê tudo que a página precisa, sem root (o que pede root é o botão, via pkexec).
    pub fn coletar(f: &dyn Fonte) -> Self {
        let firmware = f
            .comando(
                "fwupdmgr",
                &["get-updates", "--json", "--no-metadata-check"],
            )
            .ok()
            .filter(|s| !s.expirou && (s.codigo == 0 || s.codigo == 2))
            .and_then(|s| checks::atualizacoes_firmware(&s.saida))
            .unwrap_or_default()
            .into_iter()
            .map(|(dispositivo, quantidade)| FirmwareAtualizacao {
                dispositivo,
                quantidade,
            })
            .collect();

        let dispositivos = match f.comando("ubuntu-drivers", &["devices"]) {
            Ok(s) if !s.expirou && s.codigo == 0 => checks::dispositivos_drivers(&s.saida)
                .into_iter()
                .map(|d| {
                    let recomendado = d.recomendado.clone().unwrap_or_default();
                    let instalado = f
                        .comando(
                            "dpkg-query",
                            &["-W", "-f=${db:Status-Status}", &recomendado],
                        )
                        .is_ok_and(|s| checks::pacote_instalado(&s));
                    DispositivoDriver {
                        modelo: d.modelo.unwrap_or_else(|| "dispositivo".to_string()),
                        pacote: recomendado,
                        instalado,
                    }
                })
                .collect(),
            _ => Vec::new(),
        };
        DadosDrivers {
            firmware,
            dispositivos,
        }
    }
}

/// A página "Drivers e firmware" rodando sobre uma [`Fonte`]: o relatório da tabela são as
/// verificações de firmware e drivers.
pub struct DriversLinux<F: Fonte> {
    pub fonte: F,
}

impl<F: Fonte> DriversLinux<F> {
    pub fn nova(fonte: F) -> Self {
        DriversLinux { fonte }
    }

    pub fn dados(&self) -> DadosDrivers {
        DadosDrivers::coletar(&self.fonte)
    }

    pub fn relatorio(&self) -> Relatorio {
        Relatorio::novo(vec![
            checks::firmware(&self.fonte),
            checks::drivers(&self.fonte),
        ])
    }
}

// --------------------------------------------------------------------------- Jogos

/// Um componente de jogos e se está instalado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstadoComponente {
    pub nome: &'static str,
    pub instalado: bool,
    /// O que o botão "Instalar" pede ao apt (o primeiro ainda não instalado).
    pub pacote: &'static str,
}

/// O que a página "Jogos" mostra.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EstadoJogos {
    pub componentes: Vec<EstadoComponente>,
}

impl EstadoJogos {
    pub fn coletar(f: &dyn Fonte) -> Self {
        let mut args = vec![
            "-W",
            "-f=${binary:Package}\t${db:Status-Status}\t${Version}\n",
        ];
        args.extend(checks::PACOTES_JOGOS.iter().copied());
        let instalados: HashSet<String> = match f.comando("dpkg-query", &args) {
            Ok(s) if !s.expirou => checks::pacotes_instalados(&s.saida),
            _ => HashSet::new(),
        };
        let componentes = checks::COMPONENTES_JOGOS
            .iter()
            .map(|c| EstadoComponente {
                nome: c.nome,
                instalado: c.pacotes.iter().any(|p| instalados.contains(*p)),
                pacote: c
                    .pacotes
                    .iter()
                    .copied()
                    .find(|p| !instalados.contains(*p))
                    .unwrap_or(c.pacotes[0]),
            })
            .collect();
        EstadoJogos { componentes }
    }
}

/// A página "Jogos" rodando sobre uma [`Fonte`]: o relatório da tabela é a verificação de jogos.
pub struct JogosLinux<F: Fonte> {
    pub fonte: F,
}

impl<F: Fonte> JogosLinux<F> {
    pub fn nova(fonte: F) -> Self {
        JogosLinux { fonte }
    }

    pub fn dados(&self) -> EstadoJogos {
        EstadoJogos::coletar(&self.fonte)
    }

    pub fn relatorio(&self) -> Relatorio {
        Relatorio::novo(vec![checks::jogos(&self.fonte)])
    }
}

// --------------------------------------------------------------------------- Otimização

/// As verificações de Otimização, na ordem da tela.
pub const VERIFICACOES_OTIMIZACAO: &[Verificacao] = &[
    Verificacao {
        id: "boot",
        nome: "Tempo até o desktop",
        categoria: "Inicialização",
    },
    Verificacao {
        id: "autostart",
        nome: "Programas que abrem com a sessão",
        categoria: "Inicialização",
    },
    Verificacao {
        id: "power",
        nome: "Perfil de energia",
        categoria: "Energia",
    },
    Verificacao {
        id: "swappiness",
        nome: "Troca de memória (swappiness)",
        categoria: "Memória",
    },
    Verificacao {
        id: "cache_usuario",
        nome: "Cache do usuário",
        categoria: "Limpeza",
    },
];

/// Tempo total do boot, em segundos, de `systemd-analyze`
/// ("Startup finished in 2.5s (kernel) + ... = 1min 3.2s").
pub fn tempo_boot(texto: &str) -> Option<f64> {
    let parte = texto.rsplit_once('=')?.1.trim();
    let mut segundos = 0.0;
    for pedaco in parte.split_whitespace() {
        if let Some(v) = pedaco
            .strip_suffix("min")
            .and_then(|v| v.parse::<f64>().ok())
        {
            segundos += v * 60.0;
        } else if let Some(v) = pedaco.strip_suffix('s').and_then(|v| v.parse::<f64>().ok()) {
            segundos += v;
        }
    }
    (segundos > 0.0).then_some(segundos)
}

/// Quantidade de programas de inicialização: entradas .desktop do usuário e do sistema.
fn entradas_autostart(f: &dyn Fonte) -> usize {
    let mut total = 0;
    let pastas = &["/etc/xdg/autostart"];
    for pasta in pastas {
        total += f.listar(pasta).map(|l| l.len()).unwrap_or(0);
    }
    if let Some(home) = f.home() {
        let pasta = home.join(".config/autostart");
        if let Some(s) = pasta.to_str() {
            total += f.listar(s).map(|l| l.len()).unwrap_or(0);
        }
    }
    total
}

fn formatar_segundos(s: f64) -> String {
    if s >= 60.0 {
        format!("{:.0} min {:.0} s", s / 60.0, s % 60.0)
    } else {
        format!("{s:.1} s")
    }
}

/// A página "Otimização" rodando sobre uma [`Fonte`]: tudo somente leitura.
pub struct OtimizacaoLinux<F: Fonte> {
    pub fonte: F,
}

impl<F: Fonte> OtimizacaoLinux<F> {
    pub fn nova(fonte: F) -> Self {
        OtimizacaoLinux { fonte }
    }

    /// Roda uma verificação pelo id. Id desconhecido é erro de programação (a lista é estática).
    pub fn rodar(&self, id: &str) -> Resultado {
        let f = &self.fonte;
        match id {
            "boot" => {
                const ID: &str = "boot";
                const NOME: &str = "Tempo até o desktop";
                const CAT: &str = "Inicialização";
                let Ok(s) = f.comando("systemd-analyze", &[]) else {
                    return Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Inaplicavel,
                        "systemd não disponível",
                        "",
                    );
                };
                if s.expirou || s.codigo != 0 {
                    return Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Inaplicavel,
                        "systemd-analyze não respondeu",
                        "",
                    );
                }
                match tempo_boot(&s.saida) {
                    None => Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Inaplicavel,
                        "não deu para medir o boot (sistema sem journal?)",
                        "",
                    ),
                    Some(t) if t < 45.0 => Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Ok,
                        format!("{} até o desktop", formatar_segundos(t)),
                        "",
                    ),
                    Some(t) => Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Aviso,
                        format!("{} até o desktop — devagar", formatar_segundos(t)),
                        "Rode `systemd-analyze blame` para ver o que mais pesa na inicialização.",
                    ),
                }
            }
            "autostart" => {
                const ID: &str = "autostart";
                const NOME: &str = "Programas que abrem com a sessão";
                const CAT: &str = "Inicialização";
                let total = entradas_autostart(f);
                if total == 0 {
                    return Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Info,
                        "nenhum programa de inicialização",
                        "",
                    );
                }
                if total <= 10 {
                    Resultado::novo(ID, NOME, CAT, Nivel::Ok, format!("{total} programa(s)"), "")
                } else {
                    Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Aviso,
                        format!("{total} programas abrem junto com a sessão — isso pesa no boot"),
                        "Desative os que você não usa todo dia em Configurações > Aplicativos de inicialização.",
                    )
                }
            }
            "power" => {
                const ID: &str = "power";
                const NOME: &str = "Perfil de energia";
                const CAT: &str = "Energia";
                let Ok(s) = f.comando("powerprofilesctl", &["get"]) else {
                    return Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Inaplicavel,
                        "power-profiles-daemon não instalado",
                        "",
                    );
                };
                if s.expirou || s.codigo != 0 {
                    return Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Inaplicavel,
                        "powerprofilesctl não respondeu",
                        "",
                    );
                }
                let perfil = s.saida.trim();
                let (nivel, detalhe, dica) = match perfil {
                    "performance" => (
                        Nivel::Ok,
                        "desempenho",
                        "Em notebook, esse perfil gasta bateria mais rápido.",
                    ),
                    "power-saver" => (
                        Nivel::Info,
                        "economia de energia",
                        "Para jogos, mude para desempenho: `powerprofilesctl set performance`.",
                    ),
                    outro => (
                        Nivel::Ok,
                        if outro.is_empty() {
                            "balanceado"
                        } else {
                            outro
                        },
                        "",
                    ),
                };
                Resultado::novo(ID, NOME, CAT, nivel, detalhe, dica)
            }
            "swappiness" => {
                const ID: &str = "swappiness";
                const NOME: &str = "Troca de memória (swappiness)";
                const CAT: &str = "Memória";
                let Ok(texto) = f.ler("/proc/sys/vm/swappiness") else {
                    return Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Inaplicavel,
                        "/proc/sys/vm/swappiness não disponível",
                        "",
                    );
                };
                let valor = texto.trim().parse::<u8>();
                match valor {
                    Ok(0..=20) => Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Ok,
                        format!("swappiness = {}", texto.trim()),
                        "",
                    ),
                    Ok(v) => Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Info,
                        format!("swappiness = {v} (o padrão do Ubuntu)"),
                        "Com pouco uso de swap, diminuir o swappiness deixa o desktop mais solto \
                         (o app pode aplicar por você, pedindo a senha).",
                    ),
                    Err(_) => Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Inaplicavel,
                        "valor de swappiness ilegível",
                        "",
                    ),
                }
            }
            "cache_usuario" => {
                const ID: &str = "cache_usuario";
                const NOME: &str = "Cache do usuário";
                const CAT: &str = "Limpeza";
                let Some(home) = f.home() else {
                    return Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Inaplicavel,
                        "pasta pessoal não encontrada",
                        "",
                    );
                };
                let pasta_cache = home.join(".cache");
                let Some(pasta) = pasta_cache.to_str() else {
                    return Resultado::novo(
                        ID,
                        NOME,
                        CAT,
                        Nivel::Inaplicavel,
                        "caminho da cache inválido",
                        "",
                    );
                };
                let gib = f.tamanho(pasta) as f64 / 1024.0 / 1024.0 / 1024.0;
                let (nivel, dica) = if gib > 5.0 {
                    (
                        Nivel::Aviso,
                        "Navegadores e programas guardam coisas velhas aí; apagar não perde nada importante.",
                    )
                } else if gib > 2.0 {
                    (Nivel::Info, "")
                } else {
                    (Nivel::Ok, "")
                };
                Resultado::novo(
                    ID,
                    NOME,
                    CAT,
                    nivel,
                    format!("{gib:.1} GB em ~/.cache"),
                    dica,
                )
            }
            outro => Resultado::novo(
                outro,
                outro,
                "?",
                Nivel::Inaplicavel,
                "verificação desconhecida",
                "",
            ),
        }
    }

    /// Roda tudo, na ordem da tela.
    pub fn relatorio(&self) -> Relatorio {
        Relatorio::novo(
            VERIFICACOES_OTIMIZACAO
                .iter()
                .map(|v| self.rodar(v.id))
                .collect(),
        )
    }
}

#[cfg(test)]
mod testes {
    use std::collections::HashMap;
    use std::io;
    use std::path::PathBuf;

    use super::*;
    use crate::Espaco;

    struct FonteFalsa {
        arquivos: HashMap<String, String>,
        comandos: HashMap<String, String>,
        pastas: HashMap<String, Vec<String>>,
        home: Option<PathBuf>,
    }

    impl Default for FonteFalsa {
        fn default() -> Self {
            FonteFalsa {
                arquivos: HashMap::new(),
                comandos: HashMap::new(),
                pastas: HashMap::new(),
                home: Some(PathBuf::from("/home/teste")),
            }
        }
    }

    impl FonteFalsa {
        fn cmd(mut self, programa: &str, saida: &str) -> Self {
            self.comandos
                .insert(programa.to_string(), saida.to_string());
            self
        }

        fn arq(mut self, caminho: &str, conteudo: &str) -> Self {
            self.arquivos
                .insert(caminho.to_string(), conteudo.to_string());
            self
        }

        fn pasta(mut self, diretorio: &[&str]) -> Self {
            for d in diretorio {
                self.pastas.insert(
                    d.to_string(),
                    (1..=3).map(|i| format!("app{i}.desktop")).collect(),
                );
            }
            self
        }
    }

    impl Fonte for FonteFalsa {
        fn ler(&self, caminho: &str) -> io::Result<String> {
            self.arquivos
                .get(caminho)
                .cloned()
                .ok_or(io::Error::new(io::ErrorKind::NotFound, "não tem"))
        }
        fn existe(&self, _caminho: &str) -> bool {
            false
        }
        fn listar(&self, diretorio: &str) -> io::Result<Vec<String>> {
            self.pastas
                .get(diretorio)
                .cloned()
                .ok_or(io::Error::new(io::ErrorKind::NotFound, "não tem"))
        }
        fn comando(&self, programa: &str, _args: &[&str]) -> io::Result<crate::Saida> {
            self.comandos
                .get(programa)
                .map(|s| crate::Saida::ok(s))
                .ok_or(io::Error::new(io::ErrorKind::NotFound, "não tem"))
        }
        fn espaco(&self, _caminho: &str) -> io::Result<Espaco> {
            Ok(Espaco { total: 1, livre: 1 })
        }
        fn tamanho(&self, _diretorio: &str) -> u64 {
            0
        }
        fn home(&self) -> Option<PathBuf> {
            self.home.clone()
        }
    }

    #[test]
    fn tempo_de_boot_em_varios_formatos() {
        assert_eq!(
            tempo_boot("Startup finished in 2.584s (kernel) + 5.341s (initrd) + 12.914s (userspace) = 20.839s"),
            Some(20.839)
        );
        assert_eq!(
            tempo_boot("Startup finished in 2.5s (kernel) + 1min 3.207s (userspace) = 1min 5.7s"),
            Some(65.7)
        );
        assert_eq!(tempo_boot("não deu"), None);
    }

    #[test]
    fn boot_rapido_e_ok_boot_lento_e_aviso() {
        let ot = OtimizacaoLinux::nova(FonteFalsa::default().cmd("systemd-analyze", "… = 20.5s"));
        assert_eq!(ot.rodar("boot").nivel, Nivel::Ok);
        let ot =
            OtimizacaoLinux::nova(FonteFalsa::default().cmd("systemd-analyze", "… = 1min 12.3s"));
        let r = ot.rodar("boot");
        assert_eq!(r.nivel, Nivel::Aviso);
        assert!(r.detalhe.contains("1 min 12 s"));
    }

    #[test]
    fn boot_sem_systemd_nao_se_aplica() {
        let ot = OtimizacaoLinux::nova(FonteFalsa::default());
        assert_eq!(ot.rodar("boot").nivel, Nivel::Inaplicavel);
    }

    #[test]
    fn autostart_conta_usuario_e_sistema() {
        let ot = OtimizacaoLinux::nova(
            FonteFalsa::default()
                .pasta(&["/etc/xdg/autostart"])
                .pasta(&["/home/teste/.config/autostart"]),
        );
        let r = ot.rodar("autostart");
        assert_eq!(r.nivel, Nivel::Ok);
        assert_eq!(r.detalhe, "6 programa(s)");
    }

    #[test]
    fn autostart_cheio_e_aviso() {
        let mut f = FonteFalsa::default();
        // 12 entradas do sistema: 3 por pasta, em 4 pastas
        f.pastas.insert(
            "/etc/xdg/autostart".to_string(),
            (1..=12).map(|i| format!("a{i}.desktop")).collect(),
        );
        let ot = OtimizacaoLinux::nova(f);
        assert_eq!(ot.rodar("autostart").nivel, Nivel::Aviso);
    }

    #[test]
    fn perfil_de_energia_tem_dica_para_jogos() {
        let ot =
            OtimizacaoLinux::nova(FonteFalsa::default().cmd("powerprofilesctl", "power-saver\n"));
        let r = ot.rodar("power");
        assert_eq!(r.nivel, Nivel::Info);
        assert!(r.dica.contains("performance"));

        let ot =
            OtimizacaoLinux::nova(FonteFalsa::default().cmd("powerprofilesctl", "performance\n"));
        assert_eq!(ot.rodar("power").nivel, Nivel::Ok);
    }

    #[test]
    fn swappiness_por_faixa() {
        let ot =
            OtimizacaoLinux::nova(FonteFalsa::default().arq("/proc/sys/vm/swappiness", "10\n"));
        assert_eq!(ot.rodar("swappiness").nivel, Nivel::Ok);
        let ot =
            OtimizacaoLinux::nova(FonteFalsa::default().arq("/proc/sys/vm/swappiness", "60\n"));
        let r = ot.rodar("swappiness");
        assert_eq!(r.nivel, Nivel::Info);
        assert!(r.detalhe.contains("padrão do Ubuntu"));
    }

    #[test]
    fn jogos_mostra_pacote_que_falta() {
        // GameMode instalado, MangoHud não: o botão de MangoHud tem que apontar pro pacote dele
        let saida =
            "gamemode\tinstalled\t0.1\nmangohud\tnot-installed\t\nlibvulkan1\tinstalled\t1.3\n";
        let st = EstadoJogos::coletar(&FonteFalsa::default().cmd("dpkg-query", saida));
        let mangohud = st
            .componentes
            .iter()
            .find(|c| c.nome == "MangoHud")
            .unwrap();
        assert!(!mangohud.instalado);
        assert_eq!(mangohud.pacote, "mangohud");
        let gamemode = st
            .componentes
            .iter()
            .find(|c| c.nome == "GameMode")
            .unwrap();
        assert!(gamemode.instalado);
    }

    #[test]
    fn drivers_separa_firmware_de_dispositivos() {
        let fw = r#"{"Devices":[{"Name":"UEFI dbx","Updates":[{"Name":"dbx"},{"Name":"dbx2"}]},{"Name":"SSD","Updates":[]}]}"#;
        let drv = "== /sys/devices/pci0000:00 ==\nmodel    : NVIDIA AD106 [GeForce RTX 4060 Ti]\ndriver   : nvidia-driver-580 - distro non-free recommended\n";
        let dados = DadosDrivers::coletar(
            &FonteFalsa::default()
                .cmd("fwupdmgr", fw)
                .cmd("ubuntu-drivers", drv)
                .cmd("dpkg-query", "not-installed"),
        );
        assert_eq!(dados.firmware.len(), 1);
        assert_eq!(dados.firmware[0].quantidade, 2);
        assert_eq!(dados.dispositivos.len(), 1);
        assert!(!dados.dispositivos[0].instalado);
        assert_eq!(dados.dispositivos[0].pacote, "nvidia-driver-580");
    }

    #[test]
    fn otimiza_tem_as_cinco_verificacoes_na_ordem() {
        let ot = OtimizacaoLinux::nova(FonteFalsa::default());
        let rel = ot.relatorio();
        let ids: Vec<&str> = rel.resultados.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["boot", "autostart", "power", "swappiness", "cache_usuario"]
        );
    }
}
