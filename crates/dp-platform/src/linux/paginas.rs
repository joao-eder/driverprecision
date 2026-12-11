//! Dados das páginas Drivers e Jogos: o que cada uma mostra e o que a instala pede ao apt. Toda
//! leitura passa por [`Fonte`]; quem aplica é o binário privilegiado, com a senha do usuário.

use std::collections::HashSet;

use super::checks;
use crate::Fonte;
use dp_core::Relatorio;

// --------------------------------------------------------------------------- Drivers e firmware

/// Um dispositivo de firmware com atualização pendente no LVFS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmwareAtualizacao {
    pub dispositivo: String,
    pub quantidade: usize,
    /// A versão instalada agora no dispositivo (`None` se o fwupd não informa).
    pub atual: Option<String>,
    /// A versão que a atualização traz (`None` se o fwupd não informa).
    pub nova: Option<String>,
}

/// Um dispositivo que tem driver proprietário recomendado pelo Ubuntu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispositivoDriver {
    pub modelo: String,
    pub pacote: String,
    pub instalado: bool,
    /// A versão do pacote instalado (`None` se não está instalado ou não deu para ler).
    pub versao: Option<String>,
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
            .and_then(|s| checks::atualizacoes_firmware_detalhes(&s.saida))
            .unwrap_or_default()
            .into_iter()
            .map(|(dispositivo, quantidade, nova)| {
                let atual = f
                    .comando("fwupdmgr", &["get-devices", "--json"])
                    .ok()
                    .filter(|s| !s.expirou && s.codigo == 0)
                    .and_then(|s| checks::versoes_firmware(&s.saida).remove(&dispositivo));
                FirmwareAtualizacao {
                    dispositivo,
                    quantidade,
                    atual,
                    nova,
                }
            })
            .collect();

        let dispositivos = match f.comando("ubuntu-drivers", &["devices"]) {
            Ok(s) if !s.expirou && s.codigo == 0 => checks::dispositivos_drivers(&s.saida)
                .into_iter()
                .map(|d| {
                    let recomendado = d.recomendado.clone().unwrap_or_default();
                    let lido = f
                        .comando(
                            "dpkg-query",
                            &["-W", "-f=${db:Status-Status}\t${Version}", &recomendado],
                        )
                        .ok()
                        .and_then(|s| checks::pacote_instalado_e_versao(&s));
                    DispositivoDriver {
                        modelo: d.modelo.unwrap_or_else(|| "dispositivo".to_string()),
                        pacote: recomendado,
                        instalado: lido.as_ref().is_some_and(|(i, _)| *i),
                        versao: lido.filter(|(i, _)| *i).map(|(_, v)| v),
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

    /// Um resumo em texto do que a página tem (a linha "Detalhes" e a linha de comando).
    pub fn resumo(&self) -> String {
        let mut s = String::new();
        for fw in &self.firmware {
            s.push_str(&format!(
                "{} atualização(ões) de firmware para {} (de {} para {})\n",
                fw.quantidade,
                fw.dispositivo,
                fw.atual.as_deref().unwrap_or("versão não informada"),
                fw.nova.as_deref().unwrap_or("versão não informada"),
            ));
        }
        for d in &self.dispositivos {
            s.push_str(&format!(
                "{}: {} ({})\n",
                d.modelo,
                if d.instalado {
                    "instalado"
                } else {
                    "não instalado"
                },
                d.pacote,
            ));
        }
        if s.is_empty() {
            s.push_str("nenhuma atualização de firmware e nenhum driver proprietário recomendado pendente\n");
        }
        s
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
    /// Sem ele os jogos não rodam (a linha vem marcada e a situação sai em vermelho).
    pub essencial: bool,
    /// O que o componente faz, mostrado quando a linha é selecionada.
    pub desc: &'static str,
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
                essencial: c.essencial,
                desc: c.desc,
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

#[cfg(test)]
mod testes {
    use super::super::apoio::FonteFalsa;
    use super::*;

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
        assert!(!mangohud.essencial && mangohud.desc.contains("FPS"));
        let gamemode = st
            .componentes
            .iter()
            .find(|c| c.nome == "GameMode")
            .unwrap();
        assert!(gamemode.instalado);
        let vulkan = st.componentes.iter().find(|c| c.nome == "Vulkan").unwrap();
        assert!(vulkan.instalado && vulkan.essencial);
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
        assert_eq!(dados.dispositivos[0].versao, None);
        assert_eq!(dados.firmware[0].atual, None);
        assert!(dados
            .resumo()
            .contains("UEFI dbx (de versão não informada para versão não informada)"));
    }

    #[test]
    fn drivers_mostra_as_versoes_do_firmware_e_do_driver_instalado() {
        let fw = r#"{"Devices":[{"Name":"System Firmware","Updates":[{"Version":"0.1.31"}]}]}"#;
        let devs = r#"{"Devices":[{"Name":"System Firmware","Version":"0.1.30"}]}"#;
        let drv = "== /sys/devices/pci0000:00 ==\nmodel    : NVIDIA AD106 [GeForce RTX 4060 Ti]\ndriver   : nvidia-driver-580 - distro non-free recommended\n";
        let f = FonteFalsa::default()
            .cmd("fwupdmgr get-updates --json --no-metadata-check", fw)
            .cmd("fwupdmgr get-devices --json", devs)
            .cmd("ubuntu-drivers", drv)
            .cmd(
                "dpkg-query -W -f=${db:Status-Status}\t${Version} nvidia-driver-580",
                "installed\t580.82.09\n",
            );
        let dados = DadosDrivers::coletar(&f);
        assert_eq!(dados.firmware[0].atual.as_deref(), Some("0.1.30"));
        assert_eq!(dados.firmware[0].nova.as_deref(), Some("0.1.31"));
        assert!(dados.dispositivos[0].instalado);
        assert_eq!(dados.dispositivos[0].versao.as_deref(), Some("580.82.09"));
        assert!(dados
            .resumo()
            .contains("NVIDIA AD106 [GeForce RTX 4060 Ti]: instalado (nvidia-driver-580)"));
        // o fwupd demorou: a versão instalada fica em branco, a atualização continua na lista
        let dados = DadosDrivers::coletar(&FonteFalsa::default().cmd("fwupdmgr", fw));
        assert_eq!(dados.firmware[0].atual, None);
        assert_eq!(dados.firmware[0].nova.as_deref(), Some("0.1.31"));
    }
}
