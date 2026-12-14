//! Implementações falsas dos traits do Windows, para os testes.
//!
//! Só existem nos testes (`#[cfg(test)]`): as regras que mexem no registro ou rodam comandos usam
//! estes falsos em vez de tocar na máquina de quem roda os testes.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use dp_core::Erro;

use super::comandos::{Comandos, Execucao, Opcoes};
use super::rede::{Pedido, Resposta, Transporte};
use super::registro::{self, Raiz, Registro, Valor};

/// O `RegistroFalso` do Python: valores em memória, nomes sem diferença de caixa e contagem das
/// chamadas de `set` (para simular uma falha no meio de um lote).
#[derive(Debug, Default)]
pub struct RegistroFalso {
    valores: RefCell<HashMap<(Raiz, String, String), Valor>>,
    subchaves: RefCell<HashMap<(Raiz, String), Vec<String>>>,
    chamadas: Cell<usize>,
    falhar_em: RefCell<Vec<usize>>,
    eventos: RefCell<Vec<String>>,
}

impl RegistroFalso {
    pub fn novo() -> Self {
        Self::default()
    }

    /// Põe um valor sem contar chamada nem evento (o estado inicial da máquina).
    pub fn definir(&self, raiz: Raiz, caminho: &str, nome: &str, valor: Valor) {
        self.valores
            .borrow_mut()
            .insert((raiz, caminho.to_lowercase(), nome.to_lowercase()), valor);
    }

    /// Subchaves que [`Registro::subkeys`] devolve (por padrão, nenhuma).
    pub fn definir_subchaves(&self, raiz: Raiz, caminho: &str, nomes: &[&str]) {
        self.subchaves.borrow_mut().insert(
            (raiz, caminho.to_lowercase()),
            nomes.iter().map(|n| n.to_string()).collect(),
        );
    }

    /// Os números de chamada de `set` que devem falhar (o Python usa `{1, 2, …}`).
    pub fn falhar_em(&self, numeros: Vec<usize>) {
        *self.falhar_em.borrow_mut() = numeros;
    }

    pub fn chamadas(&self) -> usize {
        self.chamadas.get()
    }

    pub fn eventos(&self) -> Vec<String> {
        self.eventos.borrow().clone()
    }
}

impl Registro for RegistroFalso {
    fn get(&self, raiz: Raiz, caminho: &str, nome: &str) -> Option<Valor> {
        self.valores
            .borrow()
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
        self.chamadas.set(self.chamadas.get() + 1);
        self.eventos.borrow_mut().push("set".to_string());
        // O tipo errado falha antes de gravar, como no registro de verdade.
        registro::dados_do_valor(tipo, valor)?;
        if self.falhar_em.borrow().contains(&self.chamadas.get()) {
            return Err(Erro::novo("falha simulada"));
        }
        self.valores.borrow_mut().insert(
            (raiz, caminho.to_lowercase(), nome.to_lowercase()),
            valor.clone(),
        );
        Ok(())
    }

    fn delete(&self, raiz: Raiz, caminho: &str, nome: &str) -> Result<(), Erro> {
        self.eventos.borrow_mut().push("delete".to_string());
        self.valores
            .borrow_mut()
            .remove(&(raiz, caminho.to_lowercase(), nome.to_lowercase()));
        Ok(())
    }

    fn subkeys(&self, raiz: Raiz, caminho: &str) -> Vec<String> {
        self.subchaves
            .borrow()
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

#[cfg(test)]
mod testes {
    use super::*;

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

    fn powershell(&self, script: &str, _timeout: Duration) -> Result<String, Erro> {
        for (trecho, resposta) in self.scripts.lock().expect("scripts falsos").iter() {
            if script.contains(trecho) {
                return resposta.clone();
            }
        }
        Ok(String::new())
    }
}
