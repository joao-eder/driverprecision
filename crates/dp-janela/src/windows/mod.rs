//! A janela do Windows: as cinco páginas do app do Windows (Drivers, Jogos, Otimização,
//! Escritório e Saúde), com as leituras e os pedidos do port.
//!
//! A tela e o estado ficam na crate (comum ao Linux); aqui está o que é do Windows:
//!
//! - a leitura de cada página chama o `dp-platform` (o `scan`, o `verificar` dos jogos, o motor da
//!   Otimização e o diagnóstico da Saúde), com o log da operação indo para "Detalhes";
//! - cada pedido confirmado vira uma [`EtapaWindows`], que mexe na máquina de verdade (ponto de
//!   restauração, download, instalação, ajustes e reparos). Nada roda antes de a pessoa ler o que
//!   será feito e clicar em "Continuar".
//!
//! As regras puras (o que a tabela mostra, o que fica marcado e o que cada pedido cobre) ficam em
//! `dados.rs` e `paginas.rs`, que compilam em qualquer sistema e têm testes sem tocar na máquina.

#[cfg(any(windows, test))]
pub(crate) mod dados;
#[cfg(any(windows, test))]
pub(crate) mod paginas;

#[cfg(windows)]
mod etapas;
#[cfg(windows)]
mod threads;

#[cfg(windows)]
pub use plataforma::PlataformaWindows;
#[cfg(windows)]
pub(crate) use plataforma::{Recursos, SistemaLog};

#[cfg(windows)]
mod plataforma {
    use std::collections::HashSet;
    use std::path::Path;
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, Mutex};

    use dp_core::Erro;
    use dp_platform::windows::arquivos::{is_admin, Pastas};
    use dp_platform::windows::comandos::Execucao;
    use dp_platform::windows::fontes::AcessoReal;
    use dp_platform::windows::otimizacao::sistema::SistemaReal;
    use dp_platform::windows::otimizacao::Sistema;
    use dp_platform::windows::registro::Registro;
    use dp_platform::windows::trabalho::Trabalho;

    use crate::log::{Etapa, LinhaLog};
    use crate::{
        BotaoExtra, Confirmacao, Contagem, InfoPagina, Leitura, Pagina, Pedido, Plataforma,
    };

    use super::dados::{self, Dados};
    use super::etapas::EtapaWindows;

    const PAGINAS: [Pagina; 5] = [
        Pagina::Drivers,
        Pagina::Jogos,
        Pagina::Otimiza,
        Pagina::Escritorio,
        Pagina::Saude,
    ];

    /// O que as leituras e as etapas compartilham: as pastas do app, o sistema real, o acesso à
    /// rede/cache e a trava de "uma operação por vez".
    pub(crate) struct Recursos {
        pub(crate) pastas: Pastas,
        pub(crate) sistema: SistemaReal,
        pub(crate) acesso: AcessoReal,
        pub(crate) trabalho: Trabalho,
    }

    /// A plataforma Windows: lê as cinco páginas e executa os pedidos no próprio processo.
    pub struct PlataformaWindows {
        pub(crate) recursos: Arc<Recursos>,
        admin: bool,
        /// As páginas que já pediram a primeira leitura. Drivers e Jogos mostram "Clique em
        /// Verificar" antes de rodar de verdade, como o app do Windows (o `scan` leva minutos).
        pedidos: Mutex<HashSet<Pagina>>,
    }

    impl PlataformaWindows {
        /// As pastas do app com a saída na pasta fixa do usuário (o programa elevado pode iniciar
        /// em `System32`), como o `run_gui()` do original.
        pub fn novo() -> Result<Self, Erro> {
            let mut pastas = Pastas::do_ambiente()?;
            pastas.saida = pastas.base.join("saida");
            pastas.estado = pastas.saida.join("ultimo_scan.json");
            let sistema = SistemaReal::novo(&pastas);
            let acesso = AcessoReal::novo(pastas.clone());
            Ok(PlataformaWindows {
                recursos: Arc::new(Recursos {
                    pastas,
                    sistema,
                    acesso,
                    trabalho: Trabalho::novo(),
                }),
                admin: is_admin(),
                pedidos: Mutex::new(HashSet::new()),
            })
        }
    }

    impl Plataforma for PlataformaWindows {
        fn paginas(&self) -> &'static [Pagina] {
            &PAGINAS
        }

        fn info(&self, pagina: Pagina) -> InfoPagina {
            pagina_do_windows(pagina, self.admin)
        }

        fn ler(&self, pagina: Pagina, log: &Sender<LinhaLog>) -> Leitura {
            if matches!(pagina, Pagina::Drivers | Pagina::Jogos) {
                let primeira = self
                    .pedidos
                    .lock()
                    .map(|mut pedidos| pedidos.insert(pagina))
                    .unwrap_or(false);
                if primeira {
                    return super::paginas::leitura(pagina, Dados::NaoLido(pagina), self.admin);
                }
            }
            super::threads::ler(pagina, &self.recursos, self.admin, log)
        }

        fn contagem(
            &self,
            _pagina: Pagina,
            leitura: &Leitura,
            marcados: &HashSet<String>,
        ) -> Contagem {
            match leitura.dados.downcast_ref::<Dados>() {
                Some(dados) => dados::contagem(dados, marcados),
                None => Contagem::default(),
            }
        }

        fn pedido(
            &self,
            _pagina: Pagina,
            pedido: Pedido,
            leitura: &Leitura,
            marcados: &HashSet<String>,
        ) -> Result<Confirmacao, String> {
            let dados = leitura
                .dados
                .downcast_ref::<Dados>()
                .ok_or_else(|| "a página ainda não foi lida".to_string())?;
            let pronto = dados::pedido(&pedido, dados, marcados)?;
            let mut confirmacao = pronto.confirmacao;
            let etapas: Vec<Box<dyn Etapa>> = pronto
                .acoes
                .into_iter()
                .map(|acao| {
                    Box::new(EtapaWindows {
                        recursos: self.recursos.clone(),
                        acao,
                    }) as Box<dyn Etapa>
                })
                .collect();
            confirmacao.etapas = etapas;
            Ok(confirmacao)
        }

        fn extras(&self, pagina: Pagina, leitura: Option<&Leitura>) -> Vec<BotaoExtra> {
            if pagina != Pagina::Drivers {
                return Vec::new();
            }
            match leitura.and_then(|l| l.dados.downcast_ref::<Dados>()) {
                Some(dados) => dados::extras(dados),
                None => Vec::new(),
            }
        }

        fn extra(&self, _pagina: Pagina, id: &str, leitura: &Leitura) -> Option<String> {
            let Dados::Drivers(d) = leitura.dados.downcast_ref::<Dados>()? else {
                return None;
            };
            match id {
                "relatorio" => {
                    let rel = d.estado.relatorio.trim();
                    if rel.is_empty() {
                        return Some("Nenhum relatório foi gerado ainda.".to_string());
                    }
                    if !Path::new(rel).exists() {
                        return Some("O relatório não está mais na pasta de saída.".to_string());
                    }
                    dp_platform::windows::scan::abrir_relatorio(Path::new(rel));
                    None
                }
                "site" => {
                    // o mesmo endereço pode aparecer em mais de um aviso: abre uma vez só
                    let mut abertos = HashSet::new();
                    for aviso in &d.avisos {
                        if abertos.insert(aviso.pagina.as_str()) {
                            dp_platform::windows::scan::abrir_url(&aviso.pagina);
                        }
                    }
                    None
                }
                _ => None,
            }
        }
    }

    /// Os textos e as colunas de uma página (com o aviso de administrador).
    fn pagina_do_windows(pagina: Pagina, admin: bool) -> InfoPagina {
        super::paginas::info(pagina, admin)
    }

    /// O sistema real com o log da operação indo para o canal da janela.
    pub(crate) struct SistemaLog<'a> {
        sistema: &'a dyn Sistema,
        log: Mutex<Sender<LinhaLog>>,
    }

    impl<'a> SistemaLog<'a> {
        pub(crate) fn novo(sistema: &'a dyn Sistema, log: Sender<LinhaLog>) -> Self {
            SistemaLog {
                sistema,
                log: Mutex::new(log),
            }
        }

        fn mandar(&self, linha: LinhaLog) {
            if let Ok(log) = self.log.lock() {
                let _ = log.send(linha);
            }
        }
    }

    impl Sistema for SistemaLog<'_> {
        fn registro(&self) -> &dyn Registro {
            self.sistema.registro()
        }

        fn rodar_com(
            &self,
            programa: &Path,
            args: &[&str],
            timeout: std::time::Duration,
        ) -> Result<Execucao, Erro> {
            self.sistema.rodar_com(programa, args, timeout)
        }

        fn rodar_em(
            &self,
            programa: &Path,
            args: &[&str],
            pasta: &Path,
            timeout: std::time::Duration,
        ) -> Result<Execucao, Erro> {
            self.sistema.rodar_em(programa, args, pasta, timeout)
        }

        fn powershell(&self, script: &str, timeout: std::time::Duration) -> Result<String, Erro> {
            self.sistema.powershell(script, timeout)
        }

        fn ler_arquivo(&self, caminho: &Path) -> std::io::Result<String> {
            self.sistema.ler_arquivo(caminho)
        }

        fn gravar_atomico(&self, caminho: &Path, texto: &str) -> std::io::Result<()> {
            self.sistema.gravar_atomico(caminho, texto)
        }

        fn agora(&self) -> f64 {
            self.sistema.agora()
        }

        fn ligado_desde(&self) -> f64 {
            self.sistema.ligado_desde()
        }

        fn dormir(&self, segundos: u64) {
            self.sistema.dormir(segundos);
        }

        fn log(&self, mensagem: &str) {
            self.mandar(LinhaLog::texto(mensagem));
        }

        fn ambiente(&self, nome: &str) -> Option<String> {
            self.sistema.ambiente(nome)
        }

        fn existe(&self, caminho: &Path) -> bool {
            self.sistema.existe(caminho)
        }

        fn subpastas(&self, caminho: &Path) -> Vec<String> {
            self.sistema.subpastas(caminho)
        }

        fn sys32(&self) -> std::path::PathBuf {
            self.sistema.sys32()
        }
    }
}
