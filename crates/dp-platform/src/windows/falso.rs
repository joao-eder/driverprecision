//! Implementações falsas dos traits do Windows, para os testes.
//!
//! Só existem nos testes (`#[cfg(test)]`): as regras que mexem no registro ou rodam comandos usam
//! estes falsos em vez de tocar na máquina de quem roda os testes.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dp_core::Erro;

use super::comandos::{Comandos, Execucao, Opcoes};
use super::otimizacao::Sistema;
use super::rede::{Pedido, Resposta, Transporte};
use super::registro::{self, Raiz, Registro, Valor};

/// O `RegistroFalso` do Python: valores em memória, nomes sem diferença de caixa e contagem das
/// chamadas de `set` (para simular uma falha no meio de um lote).
#[derive(Debug, Default)]
pub struct RegistroFalso {
    valores: Mutex<HashMap<(Raiz, String, String), Valor>>,
    subchaves: Mutex<HashMap<(Raiz, String), Vec<String>>>,
    chamadas: AtomicUsize,
    falhar_em: Mutex<Vec<usize>>,
    eventos: Mutex<Vec<String>>,
    /// Quando o `SistemaFalso` quer os eventos na mesma lista dos arquivos (ordem do `apply`).
    externos: Option<Arc<Mutex<Vec<String>>>>,
}

impl RegistroFalso {
    pub fn novo() -> Self {
        Self::default()
    }

    /// Um registro cujos eventos também entram na lista compartilhada (para conferir a ordem).
    pub fn com_eventos(eventos: Arc<Mutex<Vec<String>>>) -> Self {
        RegistroFalso {
            externos: Some(eventos),
            ..Self::default()
        }
    }

    fn registrar(&self, evento: &str) {
        match &self.externos {
            Some(lista) => lista
                .lock()
                .expect("eventos do sistema falso")
                .push(evento.to_string()),
            None => self
                .eventos
                .lock()
                .expect("registro falso")
                .push(evento.to_string()),
        }
    }

    /// Põe um valor sem contar chamada nem evento (o estado inicial da máquina).
    pub fn definir(&self, raiz: Raiz, caminho: &str, nome: &str, valor: Valor) {
        self.valores
            .lock()
            .expect("registro falso")
            .insert((raiz, caminho.to_lowercase(), nome.to_lowercase()), valor);
    }

    /// Subchaves que [`Registro::subkeys`] devolve (por padrão, nenhuma).
    pub fn definir_subchaves(&self, raiz: Raiz, caminho: &str, nomes: &[&str]) {
        self.subchaves.lock().expect("registro falso").insert(
            (raiz, caminho.to_lowercase()),
            nomes.iter().map(|n| n.to_string()).collect(),
        );
    }

    /// Os números de chamada de `set` que devem falhar (o Python usa `{1, 2, …}`).
    pub fn falhar_em(&self, numeros: Vec<usize>) {
        *self.falhar_em.lock().expect("registro falso") = numeros;
    }

    pub fn chamadas(&self) -> usize {
        self.chamadas.load(Ordering::Relaxed)
    }

    pub fn eventos(&self) -> Vec<String> {
        match &self.externos {
            Some(lista) => lista.lock().expect("eventos do sistema falso").clone(),
            None => self.eventos.lock().expect("registro falso").clone(),
        }
    }
}

impl Registro for RegistroFalso {
    fn get(&self, raiz: Raiz, caminho: &str, nome: &str) -> Option<Valor> {
        self.valores
            .lock()
            .expect("registro falso")
            .get(&(raiz, caminho.to_lowercase(), nome.to_lowercase()))
            .cloned()
    }

    fn set(
        &self,
        raiz: Raiz,
        caminho: &str,
        nome: &str,
        tipo: &str,
        valor: &Valor,
    ) -> Result<(), Erro> {
        let chamada = self.chamadas.fetch_add(1, Ordering::Relaxed) + 1;
        self.registrar("set");
        // O tipo errado falha antes de gravar, como no registro de verdade.
        registro::dados_do_valor(tipo, valor)?;
        if self
            .falhar_em
            .lock()
            .expect("registro falso")
            .contains(&chamada)
        {
            return Err(Erro::novo("falha simulada"));
        }
        self.valores.lock().expect("registro falso").insert(
            (raiz, caminho.to_lowercase(), nome.to_lowercase()),
            valor.clone(),
        );
        Ok(())
    }

    fn delete(&self, raiz: Raiz, caminho: &str, nome: &str) -> Result<(), Erro> {
        self.registrar("delete");
        self.valores.lock().expect("registro falso").remove(&(
            raiz,
            caminho.to_lowercase(),
            nome.to_lowercase(),
        ));
        Ok(())
    }

    fn subkeys(&self, raiz: Raiz, caminho: &str) -> Vec<String> {
        self.subchaves
            .lock()
            .expect("registro falso")
            .get(&(raiz, caminho.to_lowercase()))
            .cloned()
            .unwrap_or_default()
    }
}

/// Um comando que o app rodou, com tudo o que foi passado ao filho.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chamada {
    pub programa: PathBuf,
    pub args: Vec<String>,
    pub pasta: Option<PathBuf>,
    pub timeout: Duration,
    pub sem_ambiente: Vec<String>,
}

/// O `ComandosFalso` dos testes: guarda as chamadas e devolve as respostas encomendadas (sem
/// resposta, um processo que termina com código 0 e sem saída).
#[derive(Debug, Default)]
pub struct ComandosFalso {
    chamadas: RefCell<Vec<Chamada>>,
    respostas: RefCell<VecDeque<Result<Execucao, Erro>>>,
}

impl ComandosFalso {
    pub fn novo() -> Self {
        Self::default()
    }

    /// A próxima chamada devolve esta execução.
    pub fn responder(&self, execucao: Execucao) {
        self.respostas.borrow_mut().push_back(Ok(execucao));
    }

    /// A próxima chamada falha com este erro (ex.: timeout).
    pub fn falhar(&self, erro: Erro) {
        self.respostas.borrow_mut().push_back(Err(erro));
    }

    pub fn chamadas(&self) -> Vec<Chamada> {
        self.chamadas.borrow().clone()
    }
}

impl Comandos for ComandosFalso {
    fn rodar(&self, programa: &Path, args: &[&str], opcoes: &Opcoes) -> Result<Execucao, Erro> {
        self.chamadas.borrow_mut().push(Chamada {
            programa: programa.to_path_buf(),
            args: args.iter().map(|a| a.to_string()).collect(),
            pasta: opcoes.pasta.map(Path::to_path_buf),
            timeout: opcoes.timeout,
            sem_ambiente: opcoes.sem_ambiente.iter().map(|a| a.to_string()).collect(),
        });
        self.respostas
            .borrow_mut()
            .pop_front()
            .unwrap_or(Ok(Execucao::default()))
    }
}

/// O transporte falso: guarda os pedidos e devolve as respostas encomendadas (sem resposta, uma
/// resposta 200 vazia).
#[derive(Debug, Default)]
pub struct TransporteFalso {
    chamadas: RefCell<Vec<Pedido>>,
    respostas: RefCell<VecDeque<Result<Resposta, Erro>>>,
}

impl TransporteFalso {
    pub fn novo() -> Self {
        Self::default()
    }

    /// O próximo pedido recebe esta resposta.
    pub fn responder(&self, resposta: Resposta) {
        self.respostas.borrow_mut().push_back(Ok(resposta));
    }

    /// O próximo pedido falha com este erro (ex.: conexão recusada).
    pub fn falhar(&self, erro: Erro) {
        self.respostas.borrow_mut().push_back(Err(erro));
    }

    pub fn chamadas(&self) -> Vec<Pedido> {
        self.chamadas.borrow().clone()
    }
}

impl Transporte for TransporteFalso {
    fn pedir(&self, pedido: &Pedido) -> Result<Resposta, Erro> {
        self.chamadas.borrow_mut().push(pedido.clone());
        self.respostas
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| Ok(Resposta::nova(200, "OK", Vec::new(), Vec::new())))
    }
}

type ComandoFalso = Box<dyn FnMut(&Path, &[&str]) -> Result<Execucao, Erro> + Send>;
type ScriptFalso = Box<dyn FnMut(&str, Duration) -> Result<String, Erro> + Send>;

/// O `Sistema` falso da Otimização: registro em memória, comandos e PowerShell encomendados,
/// arquivos em um mapa e o relógio controlado. Nenhum disco, processo ou registro de verdade.
pub struct SistemaFalso {
    registro: RegistroFalso,
    comandos: Mutex<ComandoFalso>,
    scripts: Mutex<ScriptFalso>,
    arquivos: Mutex<HashMap<PathBuf, String>>,
    eventos: Arc<Mutex<Vec<String>>>,
    tempos: Mutex<(f64, f64)>,
    dormidas: Mutex<Vec<u64>>,
    logs: Mutex<Vec<String>>,
    ambiente: Mutex<HashMap<String, String>>,
    pastas: Mutex<HashMap<PathBuf, Vec<String>>>,
}

impl Default for SistemaFalso {
    fn default() -> Self {
        Self::novo()
    }
}

impl SistemaFalso {
    pub fn novo() -> Self {
        let eventos = Arc::new(Mutex::new(Vec::new()));
        SistemaFalso {
            registro: RegistroFalso::com_eventos(Arc::clone(&eventos)),
            comandos: Mutex::new(Box::new(|_, _| Ok(Execucao::default()))),
            scripts: Mutex::new(Box::new(|_, _| Ok(String::new()))),
            arquivos: Mutex::new(HashMap::new()),
            eventos,
            tempos: Mutex::new((0.0, 0.0)),
            dormidas: Mutex::new(Vec::new()),
            logs: Mutex::new(Vec::new()),
            ambiente: Mutex::new(HashMap::new()),
            pastas: Mutex::new(HashMap::new()),
        }
    }

    /// O que cada comando devolve (código, stdout, stderr).
    pub fn com_comandos<F>(&self, f: F)
    where
        F: FnMut(&Path, &[&str]) -> Result<Execucao, Erro> + Send + 'static,
    {
        *self.comandos.lock().expect("comandos falsos") = Box::new(f);
    }

    /// O que cada script do PowerShell devolve.
    pub fn com_powershell<F>(&self, f: F)
    where
        F: FnMut(&str, Duration) -> Result<String, Erro> + Send + 'static,
    {
        *self.scripts.lock().expect("scripts falsos") = Box::new(f);
    }

    /// `time.time()` e `ligado_desde()`.
    pub fn definir_tempo(&self, agora: f64, ligado_desde: f64) {
        *self.tempos.lock().expect("tempos falsos") = (agora, ligado_desde);
    }

    /// O conteúdo de um arquivo do sistema falso.
    pub fn arquivo(&self, caminho: impl AsRef<Path>) -> Option<String> {
        self.arquivos
            .lock()
            .expect("arquivos falsos")
            .get(caminho.as_ref())
            .cloned()
    }

    /// Os eventos na ordem: `salvar`, `set`, `delete`.
    pub fn eventos(&self) -> Vec<String> {
        self.eventos
            .lock()
            .expect("eventos do sistema falso")
            .clone()
    }

    pub fn dormidas(&self) -> Vec<u64> {
        self.dormidas.lock().expect("pausas falsas").clone()
    }

    pub fn logs(&self) -> Vec<String> {
        self.logs.lock().expect("logs falsos").clone()
    }

    pub fn registro_falso(&self) -> &RegistroFalso {
        &self.registro
    }

    /// Uma variável de ambiente do sistema falso.
    pub fn definir_ambiente(&self, nome: &str, valor: &str) {
        self.ambiente
            .lock()
            .expect("ambiente falso")
            .insert(nome.to_string(), valor.to_string());
    }

    /// Um arquivo que existe no sistema falso (sem passar pela escrita atômica).
    pub fn criar_arquivo(&self, caminho: impl AsRef<Path>) {
        self.arquivos
            .lock()
            .expect("arquivos falsos")
            .insert(caminho.as_ref().to_path_buf(), String::new());
    }

    /// As subpastas que [`Sistema::subpastas`] devolve.
    pub fn definir_subpastas(&self, caminho: impl AsRef<Path>, nomes: &[&str]) {
        self.pastas.lock().expect("pastas falsas").insert(
            caminho.as_ref().to_path_buf(),
            nomes.iter().map(|n| n.to_string()).collect(),
        );
    }
}

impl Sistema for SistemaFalso {
    fn registro(&self) -> &dyn Registro {
        &self.registro
    }

    fn rodar_com(
        &self,
        programa: &Path,
        args: &[&str],
        _timeout: Duration,
    ) -> Result<Execucao, Erro> {
        (self.comandos.lock().expect("comandos falsos"))(programa, args)
    }

    fn powershell(&self, script: &str, timeout: Duration) -> Result<String, Erro> {
        (self.scripts.lock().expect("scripts falsos"))(script, timeout)
    }

    fn ler_arquivo(&self, caminho: &Path) -> std::io::Result<String> {
        self.arquivos
            .lock()
            .expect("arquivos falsos")
            .get(caminho)
            .cloned()
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("arquivo não encontrado: {}", caminho.display()),
                )
            })
    }

    fn gravar_atomico(&self, caminho: &Path, texto: &str) -> std::io::Result<()> {
        self.eventos
            .lock()
            .expect("eventos do sistema falso")
            .push("salvar".to_string());
        self.arquivos
            .lock()
            .expect("arquivos falsos")
            .insert(caminho.to_path_buf(), texto.to_string());
        Ok(())
    }

    fn agora(&self) -> f64 {
        self.tempos.lock().expect("tempos falsos").0
    }

    fn ligado_desde(&self) -> f64 {
        self.tempos.lock().expect("tempos falsos").1
    }

    fn dormir(&self, segundos: u64) {
        self.dormidas.lock().expect("pausas falsas").push(segundos);
    }

    fn log(&self, mensagem: &str) {
        self.logs
            .lock()
            .expect("logs falsos")
            .push(mensagem.to_string());
    }

    fn ambiente(&self, nome: &str) -> Option<String> {
        self.ambiente
            .lock()
            .expect("ambiente falso")
            .get(nome)
            .cloned()
    }

    fn existe(&self, caminho: &Path) -> bool {
        self.arquivos
            .lock()
            .expect("arquivos falsos")
            .contains_key(caminho)
    }

    fn subpastas(&self, caminho: &Path) -> Vec<String> {
        self.pastas
            .lock()
            .expect("pastas falsas")
            .get(caminho)
            .cloned()
            .unwrap_or_default()
    }

    fn sys32(&self) -> PathBuf {
        let raiz = self
            .ambiente("SystemRoot")
            .unwrap_or_else(|| r"C:\Windows".to_string());
        PathBuf::from(raiz).join("System32")
    }
}

/// Uma execução de comando pronta para os testes (`stdout` em UTF-8).
pub fn exec(codigo: i64, saida: &str) -> Execucao {
    Execucao {
        codigo,
        stdout: saida.as_bytes().to_vec(),
        stderr: Vec::new(),
    }
}

/// Uma execução com stdout e stderr separados.
pub fn exec_err(codigo: i64, saida: &str, erro: &str) -> Execucao {
    Execucao {
        codigo,
        stdout: saida.as_bytes().to_vec(),
        stderr: erro.as_bytes().to_vec(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_sistema_falso_guarda_arquivos_e_ordem_dos_eventos() {
        let sistema = SistemaFalso::novo();
        sistema.com_comandos(|programa, args| {
            assert_eq!(programa, Path::new("powercfg"));
            Ok(exec(0, &format!("ok {}", args.join(" "))))
        });
        let r = sistema.rodar(Path::new("powercfg"), &["/a"]).unwrap();
        assert_eq!(r.stdout, b"ok /a");
        assert!(sistema.ler_arquivo(Path::new("x")).is_err());
        sistema.gravar_atomico(Path::new("x"), "{}").unwrap();
        assert_eq!(sistema.arquivo("x").as_deref(), Some("{}"));
        sistema
            .registro()
            .set(Raiz::Hkcu, "A", "B", "DWORD", &Valor::Dword(1))
            .unwrap();
        assert_eq!(sistema.eventos(), ["salvar", "set"]);
    }

    #[test]
    fn comandos_falso_encomenda_respostas_e_falhas() {
        let fake = ComandosFalso::novo();
        fake.responder(Execucao {
            codigo: 3,
            stdout: b"a".to_vec(),
            stderr: b"b".to_vec(),
        });
        fake.falhar(Erro::novo("sem rede"));
        let opcoes = Opcoes::new(Duration::from_secs(5));
        let r = fake.rodar(Path::new("x.exe"), &["-a"], &opcoes).unwrap();
        assert_eq!(r.codigo, 3);
        assert!(fake.rodar(Path::new("y.exe"), &[], &opcoes).is_err());
        // Sem resposta encomendada: sucesso vazio.
        let r = fake.rodar(Path::new("z.exe"), &[], &opcoes).unwrap();
        assert_eq!(r, Execucao::default());
        let chamadas = fake.chamadas();
        assert_eq!(chamadas.len(), 3);
        assert_eq!(chamadas[0].programa, Path::new("x.exe"));
        assert_eq!(chamadas[0].args, ["-a"]);
    }
}

/// O `Acesso` falso das fontes de driver: cache em memória, respostas por trecho de URL e
/// PowerShell por trecho de script. Nenhuma rede nem disco.
///
/// Usa `Mutex` (e não `RefCell`) porque as fontes consultam o Catálogo em paralelo: o falso precisa
/// ser `Sync`. Os testes continuam sem tocar na máquina.
/// Resposta gravada por trecho de URL ou de script.
type RespostaFalsa = (String, Result<Vec<u8>, Erro>);

#[derive(Debug, Default)]
pub struct AcessoFalso {
    cache: Mutex<HashMap<String, Vec<u8>>>,
    respostas: Mutex<Vec<RespostaFalsa>>,
    cabs: Mutex<HashMap<String, Result<Vec<u8>, Erro>>>,
    scripts: Mutex<Vec<(String, Result<String, Erro>)>>,
    baixados: Mutex<Vec<String>>,
}

impl AcessoFalso {
    pub fn novo() -> Self {
        Self::default()
    }

    /// Um item já no cache.
    pub fn cache(&self, nome: &str, dados: &[u8]) {
        self.cache
            .lock()
            .expect("cache falso")
            .insert(nome.to_string(), dados.to_vec());
    }

    /// Responde qualquer URL que contenha `trecho` com `dados`.
    pub fn responder(&self, trecho: &str, dados: &[u8]) {
        self.respostas
            .lock()
            .expect("respostas falsas")
            .push((trecho.to_string(), Ok(dados.to_vec())));
    }

    /// Responde qualquer URL que contenha `trecho` com um erro.
    pub fn responder_erro(&self, trecho: &str, erro: Erro) {
        self.respostas
            .lock()
            .expect("respostas falsas")
            .push((trecho.to_string(), Err(erro)));
    }

    /// O XML que o `expand.exe` devolveria para este nome de `.cab`.
    pub fn cab(&self, nome: &str, dados: &[u8]) {
        self.cabs
            .lock()
            .expect("cabs falsos")
            .insert(nome.to_string(), Ok(dados.to_vec()));
    }

    /// A saída do PowerShell para um script que contenha `trecho`.
    pub fn powershell(&self, trecho: &str, saida: &str) {
        self.scripts
            .lock()
            .expect("scripts falsos")
            .push((trecho.to_string(), Ok(saida.to_string())));
    }

    /// As URLs pedidas (na ordem).
    pub fn baixados(&self) -> Vec<String> {
        self.baixados.lock().expect("baixados falsos").clone()
    }
}

impl super::fontes::Acesso for AcessoFalso {
    fn cache_ler(&self, nome: &str, _ttl_h: f64) -> Option<Vec<u8>> {
        self.cache.lock().expect("cache falso").get(nome).cloned()
    }

    fn cache_gravar(&self, nome: &str, dados: &[u8]) -> Result<(), Erro> {
        self.cache
            .lock()
            .expect("cache falso")
            .insert(nome.to_string(), dados.to_vec());
        Ok(())
    }

    fn cache_apagar(&self, nome: &str) {
        self.cache.lock().expect("cache falso").remove(nome);
    }

    fn baixar(&self, url: &str, _timeout: Duration) -> Result<Vec<u8>, Erro> {
        self.baixados
            .lock()
            .expect("baixados falsos")
            .push(url.to_string());
        for (trecho, resposta) in self.respostas.lock().expect("respostas falsas").iter() {
            if url.contains(trecho) {
                return resposta.clone();
            }
        }
        Err(Erro::http(404, "Not Found"))
    }

    fn expandir_cab(&self, nome: &str) -> Result<Vec<u8>, Erro> {
        self.cabs
            .lock()
            .expect("cabs falsos")
            .get(nome)
            .cloned()
            .unwrap_or_else(|| Err(Erro::novo(format!("não consegui extrair {nome}"))))
    }

    fn postar(&self, url: &str, _corpo: &[u8], _timeout: Duration) -> Result<Vec<u8>, Erro> {
        self.baixados
            .lock()
            .expect("baixados falsos")
            .push(url.to_string());
        for (trecho, resposta) in self.respostas.lock().expect("respostas falsas").iter() {
            if url.contains(trecho) {
                return resposta.clone();
            }
        }
        Err(Erro::http(404, "Not Found"))
    }

    fn expandir(&self, _arquivo: &Path, _destino: &Path) -> Result<(), Erro> {
        Ok(())
    }

    fn powershell(&self, script: &str, _timeout: Duration) -> Result<String, Erro> {
        for (trecho, resposta) in self.scripts.lock().expect("scripts falsos").iter() {
            if script.contains(trecho) {
                return resposta.clone();
            }
        }
        Ok(String::new())
    }
}
