# Estado do projeto

Foto do DriverPrecision em **10/12/2026** (atualizada depois da correção do helper privilegiado do Linux), tirada do código, do histórico do Git, das execuções do GitHub Actions e de testes executados nessa data. Para quem vai continuar o trabalho, leia antes o [AI_HANDOFF.md](AI_HANDOFF.md).

- **[conferido]** = verificado em 10/12/2026 no código, num comando ou num arquivo exportado do GitHub.
- **[relatado]** = vem do [CHANGELOG](CHANGELOG.md), de um pull request ou do mantenedor; não foi reexecutado nessa data.
- **[hipótese]** = ainda não confirmado.

## Resumo

| Plataforma | Versão publicada | Estado |
|---|---|---|
| Windows (Python/Tkinter) | **v1.6.1** (08/12/2026) | Completa, em produção. Correções de segurança e integridade da auditoria. |
| Linux (Rust/egui) | **linux-v0.2.2** (10/12/2026); **0.3.0 pronta para publicar** (11/12/2026) | As quatro páginas funcionam **para leitura**. A 0.3.0 acrescenta SMART de verdade (lido sem senha), reparos da Saúde (DNS, impressão, temporários, cache do apt) e Otimização que aplica (swappiness 10, TRIM agora, cache do apt), com confirmação antes da senha. **Nenhuma ação com senha ainda foi executada de verdade.** |
| Windows (Rust) | — | Não começou. Próxima fase. |
| macOS | — | Não começou. |

Em uma frase: o Windows está pronto e publicado; o Linux está publicado com o defeito das ações com senha corrigido na 0.2.2, faltando a validação em uso; o port do Windows para Rust espera essa validação e o sinal do mantenedor.

## O que está pronto

**Windows v1.6.1** **[relatado — CHANGELOG]**

- Drivers por Hardware ID com sete fontes (Lenovo, Dell, HP, NVIDIA, AMD, Windows Update, Catálogo da Microsoft), avaliação por tipo de peça, hash e assinatura conferidos, instalação sem shell.
- Jogos (Visual C++, DirectX legado, .NET, XNA, OpenAL, WebView2…), 30 ajustes de Otimização e 30 de Escritório com desfazer transacional, Saúde do PC com reparos.
- Janela própria (tema escuro, menu lateral) e linha de comando (`scan`, `auto`, `baixar`, `instalar`).

**Linux v0.2.2** **[conferido — código, testes, empacotamento]**

- Janela com a identidade visual do Windows e as páginas Saúde do PC (15 verificações), Drivers e firmware, Jogos e Otimização.
- Linha de comando `saude | drivers | jogos | otimiza [--json]`, `--version`.
- Toda leitura passa pela trait `Fonte` e é testada com fonte falsa.
- Helper privilegiado (`driverprecision-priv`): instalar, remover, firmware, TRIM e desfazer, sempre com registro antes de executar; o caminho feliz é testado com um executor falso.
- 73 testes (5 + 36 + 32), sem precisar de display nem de root.

**Linux 0.3.0 (no `main`, ainda sem release)** **[conferido — código, testes, linha de comando; não validado em uso]**

- *Saúde do disco (SMART)* lido de verdade pelo udisks2, sem senha ([D-22](DECISIONS.md#d-22)).
- Helper: `swappiness`, `apt-limpar`, `dns-limpar`, `tmp-limpar`, `impressao-destravar`, com registro e desfazer (o swappiness é o único com reverso).
- Itens com ação (`Resultado.acao`): Saúde com 17 verificações (entrou *Impressão* e *Arquivos temporários*) e Otimização com 7 itens (entrou *TRIM do SSD agora* e *Cache de pacotes (apt)*). Na janela, o botão do item abre um diálogo de confirmação e só então o helper pede a senha ([D-23](DECISIONS.md#d-23)).
- 83 testes sem a janela (7 + 44 + 32) e 85 com ela; a linha de comando continua somente leitura.
- `.deb` com os dois binários, atalho de menu, ícones e política do polkit.

**Infraestrutura** **[conferido — workflows e execuções]**

- Cinco workflows: CI (qualidade + testes), Integração em Windows real, Rust (Linux), Release e Release (Linux).
- 15 pull requests, todos mergeados por merge commit (o #14 é a correção do helper; o #15, o título da release Linux).
- CI, Integração e Release com sucesso no commit publicado de cada plataforma (`47817a5` para a v1.6.1; `aecee81` para a linux-v0.2.1; `450ee74` para a linux-v0.2.2 **[conferido — execução do workflow de release]**).

## O que está incompleto

Linux:

- **Validação em uso de todas as ações com senha** — instalar, *Atualizar firmware*, *Desfazer* e os seis reparos/otimizações da 0.3.0: nenhuma foi executada de verdade (problema 9).
- **Itens que continuam só medindo** (fora de escopo por decisão do mantenedor): programas que abrem com a sessão, perfil de energia, cache do usuário (`~/.cache`), revisões antigas de snap, sincronização do relógio.
- **Impressão travada não foi reproduzida**: a linha de fila parada do `lpstat` é **[hipótese]** (formato do fonte do CUPS 2.4.11); só a fila liberada foi lida numa impressora de verdade.
- O tamanho do cache DNS não é medido (`resolvectl statistics` pede root): o reparo aparece quando o DNS não resolve e o `systemd-resolved` está ativo.
- O helper aceita `remover`, mas a janela não tem botão para ele (só pelo *Desfazer*).

Geral:

- Port do Windows para Rust; macOS.
- Validação em uso do Linux pelo mantenedor (não registrada até esta data).

## Problemas conhecidos

Ordenados por gravidade. "Estado" diz se a correção já existe.

| nº | Problema | Gravidade | Estado |
|---|---|---|---|
| 1 | **Linux 0.2.1: botões Instalar e Desfazer não funcionavam.** Na 0.2.1, o `driverprecision-priv` mandava ao `apt-get` os verbos em português (`instalar`/`remover`), que o apt recusava com código 100; o *Desfazer* invertia a direção duas vezes e não zerava o registro; `firmware` e `trim` executavam mesmo quando não conseguiam registrar. Reproduzido em 10/12/2026 com ferramentas falsas e com o `apt-get` real em modo simulação. **[conferido]** | **Bloqueante** na 0.2.1 para a ação com senha | **Corrigido na 0.2.2.** Verificada por 13 testes de unidade com executor falso e pela reprodução com ferramentas falsas e com o `apt-get` real em simulação **[conferido]**; falta a validação em uso (problema 9). Detalhe: [TROUBLESHOOTING](TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam). |
| 2 | A dica de swappiness dizia que "o app pode aplicar por você, pedindo a senha"; não existia essa ação. **[conferido — saída de `otimiza` e lista do helper, na 0.2.2]** | Média (promessa falsa) | **Corrigido na 0.3.0**: o botão *Aplicar swappiness 10* existe, com confirmação, registro e desfazer; o texto diz o que ele faz **[conferido — código e testes]**. Falta a validação em uso (problema 9). |
| 3 | O CI do Linux **não cobria o caminho feliz** do helper privilegiado: testava só a recusa de injeção. É por isso que o problema 1 passou. **[conferido — `rust.yml`]** | Média (causa do nº 1) | **Corrigido na 0.2.2.** O `cargo test` do CI roda os 13 testes de unidade do helper, que executam o caminho feliz com um executor falso. O CI continua sem executar o `pkexec`. |
| 4 | Texto das releases Linux desatualizado: as notas de `linux-v0.2.0` e `linux-v0.2.1` dizem "prévia … somente leitura"; o título da `linux-v0.2.1` saiu como "DriverPrecision linux-v0.2.1 (Linux)"; as notas da v1.6.1 apontam para a `linux-v0.2.0`. **[conferido — texto das releases e do workflow]** | Baixa | **Corrigido no workflow da 0.2.2 em diante**: título e texto-modelo novos, e a seção "O que mudou nesta versão" sai das linhas `(vX.Y.Z)` do `CHANGELOG.md`. Na `linux-v0.2.2` as notas saíram certas, mas o título saiu sem o número; foi corrigido à mão e o workflow no PR #15. As releases 0.2.0 e 0.2.1 continuam com o texto antigo; editá-las é decisão do mantenedor. O `README.md` aponta para a 0.2.2. |
| 5 | `linux/pacote/driverprecision.desktop` se descrevia como "somente leitura". **[conferido]** | Baixa | **Corrigido na 0.2.2**; a descrição nova está no `.deb` **[conferido]**. |
| 6 | O badge de versão do `README` mostra a release mais recente do repositório, que hoje é a do Linux (`linux-v0.2.2`), numa página que fala principalmente do Windows. **[conferido — a última publicada até esta data foi a `linux-v0.2.1`; a 0.2.2 passa a ser]** | Baixa | Aceito por enquanto (decisão de releases Linux separadas: [D-15](DECISIONS.md#d-15)). |
| 7 | O `main` **não tem proteção de branch nem ruleset**: o fluxo "PR + CI verde" depende de disciplina, não é imposto pelo GitHub. **[conferido — configuração do repositório]** | Baixa | Recomendação: ativar proteção exigindo o CI. Decisão do mantenedor. |
| 8 | Artefatos de build (`linux/target/`) entraram num commit e foram removidos do índice no PR #4, mas **os objetos continuam no histórico**. **[relatado — PR #3 e #4; presença no histórico conferida]** | Baixa | Reescrever histórico só com autorização do mantenedor. |
| 9 | A validação em uso do Linux (menu clicável, instalar com senha, firmware, desfazer e, na 0.3.0, os seis reparos/otimizações) **ainda não aconteceu** — nem na 0.2.1, nem na 0.2.2. | Média (processo) | Pendente; depende do mantenedor. O nº 1 já foi corrigido, então a 0.2.2 já pode ser testada; a 0.3.0 será publicada para o teste de tudo de uma vez. |

Corrigido nesta data (10/12/2026): a documentação que tinha ficado para trás — `README.md` (Download e Roadmap), `linux/README.md` ("somente leitura", título "v0.1", próximos passos já feitos) e o Roadmap de `docs/COMO-FUNCIONA.md`. Nessa parte nenhum código foi alterado; os únicos arquivos executáveis acrescentados são duas ferramentas de desenvolvimento em `linux/ferramentas/` (sysroot sem `apt install`, e a reprodução do problema 1).

Corrigido também em 10/12/2026, na **v0.2.2**: os problemas 1, 3 e 5, e o problema 4 no workflow de release. O que mudou: o helper privilegiado (`linux/crates/dp-priv/src/main.rs`), a dependência `libc` nele (data e hora do registro), a versão em `linux/Cargo.toml`, o `linux/pacote/driverprecision.desktop`, o texto de notas e título em `.github/workflows/release-linux.yml` e um passo a mais no `linux/ferramentas/reproducao_dp_priv.sh`. A janela (`gui.rs`) não mudou.

## Testes executados

Tudo abaixo foi **executado em 10/12/2026**, em Ubuntu 24.04.5 LTS, kernel 7.0.0-44-generic, Python 3.12.3, cargo 1.100.1. As linhas de Rust, do helper e do `.deb` são da 0.2.2; as demais são da auditoria da manhã, sobre o `main` `2572c3c` (código de Python e da release 0.2.1, que não mudaram). **[conferido]**

| Verificação | Resultado |
|---|---|
| Python: `python3 -X utf8 -m unittest discover -s tests` | **129 testes, OK** — test_core 39, test_integridade 38, test_escritorio_saude 19, test_otimiza_jogos 18, test_nvidia 9, test_amd 6 |
| Rust: `cargo test --workspace` sem a janela (`--no-default-features`) | **83 testes, 0 falhas** (7 + 44 + 32) — conferido em 11/12/2026 no ramo `linux-03-janela` (0.3.0); na 0.2.2 eram 49 |
| Rust: `cargo test --workspace` com a janela (feature `gui`) | **85 testes, 0 falhas** (os 83 + 2 da janela: o diálogo de confirmação e cada ação com verbete no helper) — conferido em 11/12/2026 no ramo `linux-03-janela`, com o sysroot de `sysroot_gui_linux.sh`; na 0.2.2 eram 49 |
| Helper `dp-priv`: testes de unidade com executor falso | **32 testes, OK [conferido em 11/12/2026, ramo `linux-03-priv-acoes`]** — os 13 de antes e, novos: as três limpezas (programa certo, registro, sem reverso, recusa passa o código e sai do registro), corte das ações sem reverso no registro, impressão (leitura da saída do `lpstat`, linhas fora do formato e nomes perigosos ignorados, cancela só o preso e religa só a parada, sem fila parada nada faz, CUPS fora do ar recusa, `cancel` que falha não impede de religar), swappiness (grava, aplica e o desfazer devolve; ordem no desfazer; `sysctl` recusado deixa tudo como estava; arquivo alheio sem registro recusado; sem ler o valor atual recusa; valor inválido recusa) |
| `cargo fmt --check` | sem diferença |
| `cargo clippy --all-targets -- -D warnings` | sem aviso |
| Janela do Linux (binário da 0.2.2, em Wayland) | rodou até o tempo limite de 9 s sem erro na saída; `--version` responde `DriverPrecision 0.2.2`. `gui.rs` não mudou desde a 0.2.1 |
| `driverprecision saude --json` / `otimiza --json` (0.3.0) | **17 e 7 resultados [conferido em 11/12/2026, ramo `linux-03-janela`]**; nesta máquina o `acao` aparece em `cache` (Saúde), `swappiness`, `trim_agora` e `cache_apt` (Otimização); impressão com as duas filas liberadas, temporários com 442 MB e limpeza diária ativa. Leitura apenas |
| Janela do Linux (binário da 0.3.0, com o botão de ação e o diálogo de confirmação) | rodou até o tempo limite de 9 s sem erro na saída **[conferido em 11/12/2026, ramo `linux-03-janela`]**; nenhum botão foi clicado (os cliques com senha não foram testados) |
| `driverprecision otimiza` | roda e mostra os 7 itens (na 0.2.2 eram 5) |
| `linux/ferramentas/sysroot_gui_linux.sh` | sem argumentos: terminou com código 0, sysroot de 286 MB em `/tmp`, e com ele o build da janela passou e a janela abriu |
| `linux/ferramentas/reproducao_dp_priv.sh` | **no ramo da 0.3.0 (helper), `CONFERÊNCIA OK`: os 42 itens do passo 13 batem com o esperado [conferido em 11/12/2026, Ubuntu 24.04.5]** — inclui os passos novos 7 (limpezas), 8 (impressão) e 9 (swappiness) com programas falsos e arquivos temporários. Na 0.2.2, `CONFERÊNCIA OK`: os 16 itens do passo 10 batem com o esperado**, inclusive com o `apt-get` real em modo simulação (pacote inexistente recusado com registro vazio; remover `curl` aceito; data `2026-12-10T11:35:21-03:00`; instalar de volta aceito; registro `[]`). Na 0.2.1 a saída era a da auditoria (defeitos reproduzidos) |
| Conteúdo do `.deb` 0.2.1 da release | dois binários, `.desktop`, ícones, política do polkit, dependências declaradas |
| `linux/pacote.sh` com a 0.2.2 (montagem local, sem instalar) | `driverprecision_0.2.2-1_amd64.deb`, `Version: 0.2.2-1`; mesmos arquivos e dependências declaradas; o `.desktop` dentro do pacote tem a descrição nova |
| Helper `dp-priv` 0.2.1 com ferramentas falsas | **defeitos do problema 1 reproduzidos** na auditoria (ver [TROUBLESHOOTING](TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam)); ausentes na 0.2.2 |
| CI / Integração / Release no commit publicado | sucesso registrado para `47817a5` (v1.6.1), `aecee81` (linux-v0.2.1) e `450ee74` (linux-v0.2.2); o `.deb` publicado foi baixado, o `SHA256SUMS.txt` confere, e os binários extraídos dele respondem `DriverPrecision 0.2.2`, recusam `instalar 'pkg;rm'` e devolvem os 15 resultados de `saude --json` |

**Não executado em 10/12/2026** (não contar como validado):

- `ruff`, `mypy`, `bandit`, `pip-audit` e cobertura — não estão instalados na máquina do teste; só rodaram no CI (último sucesso: no `aecee81`).
- Integração em Windows real (`tests/integracao_windows.py`), `scan` e a janela do Windows — só existem no GitHub Actions.
- Qualquer ação com senha no Linux: instalar, *Atualizar firmware*, *Desfazer*. O `.deb` não foi instalado — nem o da 0.2.1, nem o da 0.2.2. A janela chamando o helper por `pkexec` nunca foi observada em execução.
- Instalar o `.deb` da 0.2.2 numa máquina; só a montagem local foi conferida.

## Repositório

- A correção do helper entrou no `main` em `450ee74` (PR #14); é esse commit que a tag `linux-v0.2.2` aponta **[conferido]**. 19 tags (`v1.0.0`…`v1.6.1`, `linux-v0.2.0`, `linux-v0.2.1`, `linux-v0.2.2`); 15 pull requests, todos mergeados. **[conferido]**
- Branches remotas: 14, entre elas a `linux` (versão antiga em Python/Tkinter, não mesclada — [D-09](DECISIONS.md#d-09)). **[conferido]**
- Sem stash, submódulo ou worktree em uso. **[conferido]**

## Próximos objetivos

Na ordem combinada com o mantenedor **[relatado]**:

1. ~~Corrigir o helper privilegiado do Linux e publicar a `linux-v0.2.2`.~~ **Feito em 10/12/2026** (PR #14), junto com o texto de notas e título em `release-linux.yml` (problema 4) e o `.desktop` (problema 5).
2. ~~Fechar o que falta no Linux (0.3.0)~~ — **código pronto em 11/12/2026** (PR #16, #17 e o da janela): Otimização que aplica (swappiness 10, TRIM agora, cache do apt), Reparos da Saúde (cache DNS, impressão travada, temporários, cache do apt) e SMART real (pelo udisks2). Falta: publicar a `linux-v0.3.0`.
3. **Validar o Linux 0.3.0 em uso**: menu lateral clicável, instalar um componente com a senha, *Atualizar firmware*, *Desfazer* e os seis reparos/otimizações com o diálogo de confirmação. O mantenedor só testa quando estiver tudo finalizado.
4. **Port do Windows para Rust**, reaproveitando `dp-core` e trocando só `dp-platform`; `tests/test_integridade.py` é a especificação ([D-18](DECISIONS.md#d-18)). Começa quando o mantenedor mandar.
5. macOS.

Recomendações que dependem de decisão do mantenedor: ativar a proteção do `main` (problema 7); corrigir o texto das releases já publicadas; decidir se o badge de versão deve apontar só para releases do Windows.
