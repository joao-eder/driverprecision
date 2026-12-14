//! As leituras e as execuções da plataforma Linux: a leitura de cada página, a chamada ao binário
//! privilegiado por `pkexec` e os ajustes da sessão do usuário. A janela chama `ler` e as etapas
//! executam estas funções; a saída dos programas chega linha a linha pelo canal do log.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;

use dp_core::Ajuste;
use dp_platform::linux::{
    aplicar_usuario, caminho_registro, desfazer_usuario, ler_registro, salvar_registro,
    sessao_grafica, DadosDrivers, EstadoJogos, Gsettings, OtimizacaoLinux, Preferencias,
    RegistroUsuario, SaudeLinux,
};
use dp_platform::{Fonte, FonteReal};

use crate::log::{Fim, LinhaLog};
use crate::Pagina;

use super::pedidos::{Dados, EstadoSessao};

/// Caminho do binário privilegiado (instalado pelo .deb; a política de polkit trata dele).
pub(super) const PRIV: &str = "/usr/bin/driverprecision-priv";

/// Lê uma página (somente leitura).
pub(crate) fn ler(pagina: Pagina) -> Dados {
    match pagina {
        Pagina::Saude => Dados::Saude(SaudeLinux::nova(FonteReal).relatorio()),
        Pagina::Drivers => Dados::Drivers(DadosDrivers::coletar(&FonteReal)),
        Pagina::Jogos => Dados::Jogos(EstadoJogos::coletar(&FonteReal)),
        Pagina::Otimiza => {
            let mut preferencias = Gsettings;
            let da_sessao = if sessao_grafica() {
                Some(&mut preferencias as &mut dyn Preferencias)
            } else {
                None
            };
            let pagina_ot = OtimizacaoLinux::nova(FonteReal).pagina(da_sessao);
            let (registro, erro) = match caminho_registro(FonteReal.home()) {
                None => (
                    RegistroUsuario::default(),
                    Some("pasta pessoal não encontrada".to_string()),
                ),
                Some(caminho) => match ler_registro(&caminho) {
                    Ok(registro) => (registro, None),
                    Err(e) => (RegistroUsuario::default(), Some(e)),
                },
            };
            Dados::Otimiza(pagina_ot, EstadoSessao { registro, erro })
        }
        Pagina::Escritorio => unreachable!("o Linux não tem a página Escritório"),
    }
}

/// Roda o binário privilegiado por `pkexec`, mandando cada linha da saída para `log`. O código de
/// saída vale para a chamada inteira; por isso os itens só contam como feitos se ela deu certo.
pub(crate) fn rodar_com_senha(args: &[String], itens: usize, log: &Sender<LinhaLog>) -> Fim {
    let _ = log.send(LinhaLog::texto(format!(
        "─ pkexec {PRIV} {}",
        args.join(" ")
    )));
    let mut comando = Command::new("pkexec");
    comando
        .arg(PRIV)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut filho = match comando.spawn() {
        Ok(filho) => filho,
        Err(e) => return Fim::erro(format!("não conseguiu rodar o pkexec ({e})")),
    };
    let t_saida = ler_linhas(filho.stdout.take().expect("stdout capturado"), false, log);
    let t_erro = ler_linhas(filho.stderr.take().expect("stderr capturado"), true, log);
    let status = filho.wait();
    let ultima_saida = t_saida.join().unwrap_or_default();
    let ultima_erro = t_erro.join().unwrap_or_default();
    match status {
        Ok(s) if s.success() => {
            // o desfazer filtrado avisa quando não havia nada registrado para devolver
            if saida_vazia(&ultima_saida) || saida_vazia(&ultima_erro) {
                Fim::ok(0, itens)
            } else {
                Fim::ok(itens, 0)
            }
        }
        Ok(s) => Fim::erro(motivo_da_falha(&ultima_erro, s.code().unwrap_or(-1))),
        Err(e) => Fim::erro(format!("não terminou ({e})")),
    }
}

/// Quantas linhas do fim da saída ficam guardadas para decidir a mensagem do fim.
const CAUDA: usize = 30;

/// Se a saída termina em "nada para desfazer" (o aviso do helper quando o desfazer filtrado não
/// tinha nada registrado para devolver).
pub(crate) fn saida_vazia(cauda: &str) -> bool {
    cauda
        .lines()
        .any(|linha| linha.trim() == "nada para desfazer")
}

/// O que dizer quando o helper terminou com erro: se a pessoa cancelou a senha, é isso; senão, o
/// código de saída e a última linha do erro (o polkit e o helper escrevem lá). O aviso de senha
/// cancelada é procurado nas últimas linhas, porque o polkit ainda escreve outras depois dele.
pub(crate) fn motivo_da_falha(cauda_erro: &str, codigo: i32) -> String {
    let texto = cauda_erro.to_lowercase();
    if [
        "dismissed",
        "canceled",
        "cancelled",
        "not authorized",
        "no session for cookie",
        "this incident has been reported",
    ]
    .iter()
    .any(|s| texto.contains(s))
    {
        "A senha não foi confirmada: nada foi mudado.".to_string()
    } else {
        let ultima = cauda_erro.trim().rsplit('\n').next().unwrap_or("").trim();
        if ultima.is_empty() {
            format!("Ação falhou (código {codigo}), sem mensagem do sistema.")
        } else {
            format!("Ação falhou (código {codigo}): {ultima}")
        }
    }
}

/// Lê um canal do processo linha a linha (quebra também no `\r`, que o apt usa para o andamento) e
/// manda cada uma para o log. Devolve as últimas linhas não vazias, separadas por `\n`.
fn ler_linhas<R: Read + Send + 'static>(
    leitura: R,
    erro: bool,
    log: &Sender<LinhaLog>,
) -> std::thread::JoinHandle<String> {
    let log = log.clone();
    std::thread::spawn(move || {
        let mut leitor = BufReader::new(leitura);
        let mut ultimas: VecDeque<String> = VecDeque::new();
        let mut bruto = String::new();
        loop {
            bruto.clear();
            match leitor.read_line(&mut bruto) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            for linha in bruto.split(['\n', '\r']) {
                let linha = linha.trim();
                if linha.is_empty() {
                    continue;
                }
                if ultimas.len() == CAUDA {
                    ultimas.pop_front();
                }
                ultimas.push_back(linha.to_string());
                let _ = log.send(if erro {
                    LinhaLog::erro(linha)
                } else {
                    LinhaLog::texto(linha)
                });
            }
        }
        ultimas.into_iter().collect::<Vec<_>>().join("\n")
    })
}

/// Aplica ou desfaz ajustes da sessão do usuário (preferências do GNOME, sem senha), um de cada
/// vez; um que falha não impede os outros, e a mensagem do fim diz quais ficaram para depois.
pub(crate) fn rodar_sessao(ajustes: &[Ajuste], desfazer: bool, log: &Sender<LinhaLog>) -> Fim {
    let mut fim = Fim::ok(0, 0);
    let mut falharam: Vec<&str> = Vec::new();
    if !sessao_grafica() {
        return Fim::erro(
            "fora da sessão gráfica: as preferências da sessão não podem ser mudadas daqui",
        );
    }
    let Some(caminho) = caminho_registro(FonteReal.home()) else {
        return Fim::erro("pasta pessoal não encontrada: nada foi mudado");
    };
    // sem o registro o app não sabe o que devolver: não mexe em nenhum
    let mut registro = match ler_registro(&caminho) {
        Ok(registro) => registro,
        Err(e) => {
            return Fim::erro(format!(
                "não consegui ler o registro dos ajustes ({e}): nada foi mudado"
            ))
        }
    };
    let mut preferencias = Gsettings;
    let mut salvar = |registro: &RegistroUsuario| salvar_registro(&caminho, registro);
    for ajuste in ajustes {
        let _ = log.send(LinhaLog::texto(format!(
            "─ {} {}",
            if desfazer { "desfazendo" } else { "aplicando" },
            ajuste.nome()
        )));
        let resultado = if desfazer {
            desfazer_usuario(*ajuste, &mut preferencias, &mut registro, &mut salvar)
        } else {
            aplicar_usuario(*ajuste, &mut preferencias, &mut registro, &mut salvar)
        };
        match resultado {
            Ok(msg) => {
                let _ = log.send(LinhaLog::texto(format!("  {msg}")));
                let sem_mudanca =
                    msg.contains("já estava aplicado") || msg.contains("não foi aplicado");
                if sem_mudanca {
                    fim.ignorados += 1;
                } else {
                    fim.feitos += 1;
                }
            }
            Err(e) => {
                let _ = log.send(LinhaLog::erro(format!("  {e}")));
                falharam.push(ajuste.nome());
            }
        }
    }
    if !falharam.is_empty() {
        fim.ok = false;
        fim.msg = format!("Não mudaram: {}.", falharam.join(", "));
    }
    fim
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn senha_cancelada_nao_e_tratada_como_falha_do_sistema() {
        // o que o polkit escreve quando a pessoa fecha a janela da senha
        for texto in [
            "Error executing command as another user: Not authorized\n\nThis incident has been reported.",
            "pkexec.c:748: main() error: pkexec dismissed",
            "Not authorized\nThis incident has been reported.",
        ] {
            let msg = motivo_da_falha(texto, 126);
            assert!(msg.contains("senha não foi confirmada"), "{msg}");
            assert!(!msg.contains("código"), "{msg}");
        }
        // qualquer outro erro mostra o código e a última linha
        let msg = motivo_da_falha("apt-get returned 100", 1);
        assert_eq!(msg, "Ação falhou (código 1): apt-get returned 100");
        // sem mensagem: ainda diz o código
        assert!(motivo_da_falha("   ", 127).contains("código 127"));
        // muitas linhas depois do motivo: a mensagem é a última
        assert_eq!(
            motivo_da_falha("linha 1\nlinha 2\nlinha 3", 5),
            "Ação falhou (código 5): linha 3"
        );
        // o aviso do helper quando não há nada registrado para devolver
        assert!(saida_vazia("ok\nnada para desfazer\n"));
        assert!(!saida_vazia("nada para desfazer agora\n"));
    }
}
