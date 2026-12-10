# Estado do projeto

Foto do DriverPrecision em **10/12/2026**, tirada do código, do histórico do Git, das execuções do GitHub Actions e de testes executados nessa data. Para quem vai continuar o trabalho, leia antes o [AI_HANDOFF.md](AI_HANDOFF.md).

- **[conferido]** = verificado em 10/12/2026 no código, num comando ou num arquivo exportado do GitHub.
- **[relatado]** = vem do [CHANGELOG](CHANGELOG.md), de um pull request ou do mantenedor; não foi reexecutado nessa data.
- **[hipótese]** = ainda não confirmado.

## Resumo

| Plataforma | Versão publicada | Estado |
|---|---|---|
| Windows (Python/Tkinter) | **v1.6.1** (08/12/2026) | Completa, em produção. Correções de segurança e integridade da auditoria. |
| Linux (Rust/egui) | **linux-v0.2.1** (08/12/2026) | As quatro páginas funcionam **para leitura**. **Instalar** e **Desfazer** têm defeito conhecido e não corrigido. Ainda não validada em uso. |
| Windows (Rust) | — | Não começou. Próxima fase. |
| macOS | — | Não começou. |

Em uma frase: o Windows está pronto e publicado; o Linux está publicado com um defeito bloqueante nas ações com senha, já diagnosticado; o port do Windows para Rust espera a correção e a validação do Linux.

## O que está pronto

**Windows v1.6.1** **[relatado — CHANGELOG]**

- Drivers por Hardware ID com sete fontes (Lenovo, Dell, HP, NVIDIA, AMD, Windows Update, Catálogo da Microsoft), avaliação por tipo de peça, hash e assinatura conferidos, instalação sem shell.
- Jogos (Visual C++, DirectX legado, .NET, XNA, OpenAL, WebView2…), 30 ajustes de Otimização e 30 de Escritório com desfazer transacional, Saúde do PC com reparos.
- Janela própria (tema escuro, menu lateral) e linha de comando (`scan`, `auto`, `baixar`, `instalar`).

**Linux v0.2.1** **[conferido — código, testes, empacotamento]**

- Janela com a identidade visual do Windows e as páginas Saúde do PC (15 verificações), Drivers e firmware, Jogos e Otimização.
- Linha de comando `saude | drivers | jogos | otimiza [--json]`, `--version`.
- Toda leitura passa pela trait `Fonte` e é testada com fonte falsa: 40 testes.
- `.deb` com os dois binários, atalho de menu, ícones e política do polkit.

**Infraestrutura** **[conferido — workflows e execuções]**

- Cinco workflows: CI (qualidade + testes), Integração em Windows real, Rust (Linux), Release e Release (Linux).
- 11 pull requests, todos mergeados por merge commit; 199 execuções de Actions registradas nas últimas 200.
- CI, Integração e Release com sucesso no commit publicado de cada plataforma (`47817a5` para a v1.6.1; `aecee81` para a linux-v0.2.1).

## O que está incompleto

Linux:

- **Instalar e Desfazer na janela** — ver [Problemas conhecidos](#problemas-conhecidos).
- **Otimização só mede** (tempo de boot, programas da sessão, perfil de energia, swappiness, cache): não aplica nada.
- **Saúde sem Reparos** (o Windows tem) e sem limpeza: o cache só é medido.
- **SMART** só detecta se o `smartctl` existe; não lê os dados do disco.
- O helper aceita `remover` e `trim`, mas a janela não tem botão para eles.

Geral:

- Port do Windows para Rust; macOS.
- Validação em uso do Linux pelo mantenedor (não registrada até esta data).

## Problemas conhecidos

Ordenados por gravidade. "Estado" diz se a correção já existe.

| nº | Problema | Gravidade | Estado |
|---|---|---|---|
| 1 | **Linux 0.2.1: botões Instalar e Desfazer não funcionam.** O `driverprecision-priv` manda ao `apt-get` os verbos em português (`instalar`/`remover`), que o apt recusa com código 100; o *Desfazer* inverte a direção duas vezes e não zera o registro; `firmware` e `trim` executam mesmo quando não conseguem registrar. Reproduzido em 10/12/2026 com ferramentas falsas e com o `apt-get` real em modo simulação. **[conferido]** | **Bloqueante** para a ação com senha | **Não corrigido.** O contorno é `sudo apt install <pacote>`. Detalhe: [TROUBLESHOOTING](TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam). |
| 2 | A dica de swappiness diz que "o app pode aplicar por você, pedindo a senha"; não existe essa ação. **[conferido — saída de `otimiza` e lista do helper]** | Média (promessa falsa) | Não corrigido. |
| 3 | O CI do Linux **não cobre o caminho feliz** do helper privilegiado: testa só a recusa de injeção. É por isso que o problema 1 passou. **[conferido — `rust.yml`]** | Média (causa do nº 1) | Não corrigido; correção recomendada em [TROUBLESHOOTING](TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam). |
| 4 | Texto das releases Linux desatualizado: as notas de `linux-v0.2.0` e `linux-v0.2.1` dizem "prévia … somente leitura"; o título da `linux-v0.2.1` saiu como "DriverPrecision linux-v0.2.1 (Linux)"; as notas da v1.6.1 apontam para a `linux-v0.2.0`. O texto-modelo está fixo em `.github/workflows/release-linux.yml`. **[conferido — texto das releases e do workflow]** | Baixa | Não corrigido. O `README.md` já aponta para a 0.2.1. |
| 5 | `linux/pacote/driverprecision.desktop` se descreve como "somente leitura". **[conferido]** | Baixa | Não corrigido; muda na próxima versão do pacote. |
| 6 | O badge de versão do `README` mostra a release mais recente do repositório, que hoje é a do Linux (`linux-v0.2.1`), numa página que fala principalmente do Windows. **[conferido — `linux-v0.2.1` é a última publicada]** | Baixa | Aceito por enquanto (decisão de releases Linux separadas: [D-15](DECISIONS.md#d-15)). |
| 7 | O `main` **não tem proteção de branch nem ruleset**: o fluxo "PR + CI verde" depende de disciplina, não é imposto pelo GitHub. **[conferido — configuração do repositório]** | Baixa | Recomendação: ativar proteção exigindo o CI. Decisão do mantenedor. |
| 8 | Artefatos de build (`linux/target/`) entraram num commit e foram removidos do índice no PR #4, mas **os objetos continuam no histórico**. **[relatado — PR #3 e #4; presença no histórico conferida]** | Baixa | Reescrever histórico só com autorização do mantenedor. |
| 9 | A validação em uso do Linux 0.2.1 (menu clicável, instalar com senha, firmware, desfazer) **ainda não aconteceu**. | Média (processo) | Pendente; depende do mantenedor — e o nº 1 precisa ser corrigido antes. |

Corrigido nesta data (10/12/2026): a documentação que tinha ficado para trás — `README.md` (Download e Roadmap), `linux/README.md` ("somente leitura", título "v0.1", próximos passos já feitos) e o Roadmap de `docs/COMO-FUNCIONA.md`. Nenhum código foi alterado; os únicos arquivos executáveis acrescentados são duas ferramentas de desenvolvimento em `linux/ferramentas/` (sysroot sem `apt install`, e a reprodução do problema 1).

## Testes executados

Tudo abaixo foi **executado em 10/12/2026**, em Ubuntu 24.04.5 LTS, kernel 7.0.0-44-generic, Python 3.12.3, cargo 1.100.1, sobre o `main` daquela data. **[conferido]**

| Verificação | Resultado |
|---|---|
| Python: `python3 -X utf8 -m unittest discover -s tests` | **129 testes, OK** — test_core 39, test_integridade 38, test_escritorio_saude 19, test_otimiza_jogos 18, test_nvidia 9, test_amd 6 |
| Rust: `cargo test` sem a janela (`--no-default-features`) | **40 testes, 0 falhas** (5 + 3 + 18 + 10 + 4 por binário) |
| Rust: `cargo test` com a janela (feature `gui`) | **40 testes, 0 falhas** |
| `cargo fmt --check` | sem diferença |
| `cargo clippy --all-targets -- -D warnings` | sem aviso |
| Janela do Linux (build com a feature `gui`, em Wayland) | compilou e **abriu** (rodou até o tempo limite de 9 s; `--version` responde `DriverPrecision 0.2.1`) |
| `driverprecision otimiza` | roda e mostra os 5 itens |
| `linux/ferramentas/sysroot_gui_linux.sh` | sem argumentos: terminou com código 0, sysroot de 286 MB em `/tmp`, e com ele o build da janela passou e a janela abriu |
| `linux/ferramentas/reproducao_dp_priv.sh` | sem argumentos, a partir da raiz: saída igual à da auditoria |
| Conteúdo do `.deb` 0.2.1 da release | dois binários, `.desktop`, ícones, política do polkit, dependências declaradas |
| Helper `dp-priv` com ferramentas falsas | **defeitos do problema 1 reproduzidos** (ver [TROUBLESHOOTING](TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam)) |
| CI / Integração / Release no commit publicado | sucesso registrado para `47817a5` (v1.6.1) e `aecee81` (linux-v0.2.1) |

**Não executado em 10/12/2026** (não contar como validado):

- `ruff`, `mypy`, `bandit`, `pip-audit` e cobertura — não estão instalados na máquina do teste; só rodaram no CI (último sucesso: no `aecee81`).
- Integração em Windows real (`tests/integracao_windows.py`), `scan` e a janela do Windows — só existem no GitHub Actions.
- Qualquer ação com senha no Linux: instalar, *Atualizar firmware*, *Desfazer*. O `.deb` não foi instalado.
- Montar o `.deb` localmente (`linux/pacote.sh`); só o arquivo da release foi inspecionado.

## Repositório

- `main` em `aecee81672cd462fcd7dcc8522b0b1e7f9483f71` antes desta documentação; 79 commits; 18 tags (`v1.0.0`…`v1.6.1`, `linux-v0.2.0`, `linux-v0.2.1`); 11 pull requests, todos mergeados; 0 issues abertas. **[conferido]**
- Branches remotas: 14, entre elas a `linux` (versão antiga em Python/Tkinter, não mesclada — [D-09](DECISIONS.md#d-09)). **[conferido]**
- Sem stash, submódulo ou worktree em uso. **[conferido]**

## Próximos objetivos

Na ordem combinada com o mantenedor **[relatado]**, com o item 1 acrescentado pela auditoria:

1. **Corrigir o helper privilegiado do Linux** (verbos do apt, desfazer, zerar o registro, recusar sem registro) **com teste do caminho feliz**, e publicar a `linux-v0.2.2`. Antes dela, corrigir o texto de notas e título em `release-linux.yml` (problema 4) e o `.desktop` (problema 5).
2. **Validar o Linux em uso**: menu lateral clicável, instalar um componente com a senha, *Atualizar firmware*, *Desfazer*.
3. **Fechar o que falta no Linux** — a ordem é a decidir com o mantenedor: Otimização que aplica, Reparos da Saúde, SMART real, limpeza.
4. **Port do Windows para Rust**, reaproveitando `dp-core` e trocando só `dp-platform`; `tests/test_integridade.py` é a especificação ([D-18](DECISIONS.md#d-18)).
5. macOS.

Recomendações que dependem de decisão do mantenedor: ativar a proteção do `main` (problema 7); corrigir o texto das releases já publicadas; decidir se o badge de versão deve apontar só para releases do Windows.
