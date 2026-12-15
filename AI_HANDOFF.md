# Transferência para outra IA (AI Handoff)

Este documento existe para que **outra inteligência artificial (ou pessoa) assuma o DriverPrecision sem precisar da conversa que o construiu**. Leia-o inteiro antes de mexer no projeto. Ele foi escrito em 10/12/2026 a partir do código, do histórico do Git, das notas de release e da conversa de desenvolvimento — não de memória.

- **[conferido]** = verificado em 10/12/2026 no código ou executando um comando.
- **[relatado]** = vem do CHANGELOG, de um pull request ou de uma decisão dita pelo mantenedor; não foi reexecutado nessa data.
- **[hipótese]** = ainda não confirmado.

Leitura complementar, na ordem: [PROJECT_STATUS.md](PROJECT_STATUS.md) (estado e pendências) → [ARCHITECTURE.md](ARCHITECTURE.md) (como é por dentro) → [CONTRIBUTING_AI.md](CONTRIBUTING_AI.md) (regras de trabalho) → [DECISIONS.md](DECISIONS.md) e [TROUBLESHOOTING.md](TROUBLESHOOTING.md) (consulta).

---

## 1. O que é o projeto

**DriverPrecision** é um utilitário de desktop, em português (pt-BR), que deixa o PC "em dia":

| Área | O que faz |
|---|---|
| **Drivers** (Windows) | Identifica cada peça pelo Hardware ID e instala o **driver correto** — do fabricante da peça ou do fabricante do PC —, só versão estável, de fonte oficial, com hash e assinatura conferidos. |
| **Jogos** | Instala o que os jogos precisam para abrir (Visual C++, DirectX legado, .NET etc.). No Linux, verifica/instala Vulkan, GameMode, MangoHud, GameScope, Wine e Steam. |
| **Otimização / Escritório** (Windows) | Ajustes do Windows com risco, estado atual e explicação, **todos reversíveis** (o valor original vai para o disco antes de mudar). |
| **Saúde do PC** | Diagnóstico de segurança, integridade, memória, rede e discos; no Windows, reparos com um clique. |
| **Linux** | Saúde, firmware (LVFS) e drivers do Ubuntu, componentes de jogo e medições de otimização. |

Repositório: <https://github.com/joao-eder/driverprecision> (público, licença MIT). Mantenedor: `joao-eder`.

**Objetivo original [relatado]:** um programa que encontre e instale o driver certo de cada peça em vez de um driver genérico, para qualquer marca de PC, sem telemetria e sem servidor próprio. O projeto cresceu para jogos, otimização e saúde, e agora está sendo reescrito em Rust para Windows, Linux e macOS.

## 2. Onde está o código

| Lugar | O que é | Confiar? |
|---|---|---|
| **`main` do GitHub** | A fonte da verdade. Tem o Windows em Python, o Linux em Rust, os testes, a documentação e o histórico completo. | **Sim.** Sempre parta daqui. |
| **Uma cópia local sem Git** na máquina do mantenedor, com só a parte Windows | Pasta de trabalho sem Git, só com a parte Windows: é onde as correções da auditoria da v1.6.1 foram escritas (últimas edições em 07/12/2026). Os 44 arquivos são idênticos aos do commit `c6075f1` (merge do PR #1); da tag `v1.6.1` só difere em dois arquivos de `.github/workflows/`. Não tem a pasta `linux/` nem conteúdo próprio. **[conferido por hash]** | **Não** como base de trabalho. Os documentos desta organização foram copiados para a raiz dela só para ficarem à mão. |
| **Branch `linux`** | Tentativa anterior do próprio mantenedor, em Python/Tkinter (03/12/2026), nunca mesclada. | Não usar; não apagar. |
| **Pacote de backup** (`AI_PROJECT_BACKUP/`) | Cópia completa e portátil feita em 10/12/2026: código, Git em bundle, conversas com as IAs, releases anteriores e documentos de continuidade. Não mora no repositório. | Para histórico e contexto. O estado mais recente é sempre o `main`. |

O caminho exato da cópia local e do backup, nesta máquina, está no **anexo** no fim das cópias locais deste arquivo (a cópia do repositório é genérica de propósito).

## 3. Estado atual (14/12/2026)

| | Versão publicada | Situação |
|---|---|---|
| **Windows** (Python/Tkinter) | **v1.6.1** — release de 08/12/2026 (`DriverPrecision.exe`, `.zip` do código-fonte, `SHA256SUMS.txt`) | **Completa e em produção.** Correções de segurança e integridade da auditoria. Continua recebendo correções até o port para Rust. |
| **Linux** (Rust/egui) | **linux-v0.4.0** — 11/12/2026 (`driverprecision_0.4.0-1_amd64.deb`; publicada pelo workflow logo depois do merge) | As quatro páginas no modelo do app do Windows: caixinha, *Instalar*/*Aplicar*, *Desfazer* e confirmação antes da senha ([D-24](DECISIONS.md#d-24)); *Otimização* com os 8 ajustes. A janela foi refeita depois de o mantenedor testar a 0.3.0 (botões difíceis de clicar; *Otimização* que só verificava). Em 11/12/2026 o mantenedor testou a 0.4.0 e aprovou a janela **[relatado]**. **Nenhuma ação com senha foi relatada como executada de verdade**: falta a validação em uso pelo mantenedor. |
| **Windows em Rust** | **windows-v0.4.1** — 15/12/2026 (`DriverPrecision.exe` + `SHA256SUMS.txt`; a 0.4.0 foi retirada por abrir console) | **Port completo nas oito etapas (14/12/2026)**; autorizado pelo mantenedor em 11/12/2026 ([D-25](DECISIONS.md#d-25)). Etapa 1 no PR #23 (workspace do Cargo na raiz); **etapa 2 no PR #24**: a base da plataforma Windows em `crates/dp-platform/src/windows/` — registro, comandos sem shell, arquivos atômicos, texto do Python, `urllib.parse`, `fnmatch` e proxy/HTTP —, atrás de traits com falsos, mais o CI `Rust (Windows)` ([D-26](DECISIONS.md#d-26)); **etapa 3 no PR #25**: as regras de driver no `dp-core` e as sete fontes no `dp-platform`, atrás da trait `Acesso`, com 2.214 + 908 vetores diferenciais iguais ao Python ([D-27](DECISIONS.md#d-27)); **etapa 4 no PR #26**: os 52 ajustes e as regras puras no `dp-core`, o motor com backup write-ahead e a trava de uma operação por vez no `dp-platform` ([D-28](DECISIONS.md#d-28)); **etapa 5 no PR #27**: os 23 componentes de Jogos, a avaliação da Saúde, o diagnóstico e os 7 reparos no `dp-core`/`dp-platform`, atrás da trait `Sistema` ([D-29](DECISIONS.md#d-29)); **etapa 6 no PR #28**: download com hash e assinatura, instalação de drivers e componentes, inventário/scan/relatório e a linha de comando `scan`, `auto`, `baixar` e `instalar`, com o CLI do Windows compilado sem a janela ([D-30](DECISIONS.md#d-30)); **etapa 7 no PR #29**: a janela virou a crate comum `crates/dp-janela`, com as cinco páginas do Windows atrás da trait `Plataforma`, o binário do Windows abrindo a janela e o UAC (`--sem-elevar`) e o Linux mantendo o comportamento da 0.4.0 ([D-31](DECISIONS.md#d-31)); **etapa 8 no PR #30**: a integração em Windows real reescrita em Rust, o workflow `Integração em Windows real (Rust)` (2022/2025, smoke do `.exe` e artefato dos prints), a release própria `windows-vX.Y.Z` com portão no CI e o `.exe` com ícone/versão/manifesto `requireAdministrator` ([D-32](DECISIONS.md#d-32)). **Falta o teste do mantenedor numa máquina Windows de uso.** |
| **macOS** | — | Não começou. |

Última verificação executada **[conferido, 14–15/12/2026, Ubuntu 24.04.5, `windows-2022` e `windows-2025`]**: **400 testes do Rust** passaram (`dp-core` 89 + 1 diferencial, `dp-platform` 225, `dp-janela` 41, `dp-priv` 43 e 1 do manifesto do `.exe`, mais o teste de integração `#[ignore]`, que só roda no Windows real); `cargo fmt --check` e `cargo clippy --all-targets -- -D warnings` limpos; clippy cruzado para `x86_64-pc-windows-msvc` limpo, com as features padrão (a janela) e com `driverprecision --no-default-features` (o CLI) (toolchain isolada em `/tmp/opencode/rustup`); **2.214 vetores diferenciais do núcleo de drivers e 908 das fontes** iguais ao Python 3.12.3, além dos 54.618 da etapa 2 e dos contratos de backup, exclusividade, otimização, escritório, Jogos, Saúde, inventário, download, ZIP, assinatura, instalação e scan das etapas 4 a 6. Os 129 testes do Python passaram em 10/12/2026 e o Python não mudou desde então. A **release `windows-v0.4.1` foi publicada** em 15/12/2026 (run 49534442723, tag em `97fabda`): `.exe` de subsistema GUI (sem console), `SHA256SUMS.txt` conferido e o smoke do CI vendo a janela nos dois runners; a `windows-v0.4.0` foi retirada. A **Integração em Windows real (Rust)** também passou nos dois runners no commit `0af1ec2` (run 49399711797): os dez grupos verdes e o smoke abrindo o `.exe` (`janela: DriverPrecision — Seu PC em dia`), depois de o próprio PR corrigir o provedor TLS do `ureq`, o XML do manifesto e um `(?i)` do teste de peças ([D-32](DECISIONS.md#d-32)). O que **não** foi executado: nada do Rust em **máquina Windows de uso** (só a compilação cruzada e os runners do Actions), a **janela do Windows** aberta por uma pessoa, o UAC/`ShellExecuteW`, `ruff`/`mypy`/`bandit`/`pip-audit`/cobertura (não instalados na máquina), qualquer ação com senha no Linux e os comandos reais de Jogos/Saúde (PowerShell, `ipconfig`, `netsh`, `chkdsk`, `sfc`, `DISM`, `%TEMP%`) numa máquina do mantenedor. Detalhes em [PROJECT_STATUS.md](PROJECT_STATUS.md#testes-executados).

## 4. História (o essencial)

1. **11/11–23/11/2026 — versão Windows em Python**, da 1.0.0 à 1.6.0: drivers por Hardware ID, telas Jogos, Otimização, Escritório e Saúde, tema escuro, teste em Windows real no GitHub Actions.
2. **03/12/2026 — tentativa Linux em Python/Tkinter** (branch `linux`), depois abandonada.
3. **07/12/2026 — o projeto chega a esta máquina.** O mantenedor pede uma auditoria completa (estática, testes, segurança, build). Decisões tomadas nesse dia: **Rust puro** (egui, não Tauri) para a nova versão; **Linux primeiro**; corrigir o Python do Windows antes. Resultado: **v1.6.1** (PR #1) — backup transacional, uma operação por vez, nenhum comando por shell, rede mais restrita, CI de qualidade e release com portão.
4. **08/12/2026 — Linux em Rust.** PR #2 (Saúde somente leitura), #5 (`.deb` e release Linux), #6 (as quatro páginas + ações privilegiadas via `pkexec`), #8 (menu clicável → v0.2.1), #7 (o `.deb` deixa de ficar escondido como prévia), #3/#9/#10/#11 (correções nos portões de release), #4 (limpeza de artefatos de build).
5. **10/12/2026 — backup completo, auditoria e documentação** (estes documentos). A auditoria achou defeitos no helper privilegiado do Linux.
6. **10/12/2026 — correção do helper privilegiado e linux-v0.2.2** (PR #14): verbos do `apt-get`, desfazer, registro antes de executar em todas as ações e data legível; caminho feliz testado com executor falso; texto de notas e título das releases Linux corrigido no workflow (o título da própria `linux-v0.2.2` saiu sem o número e foi corrigido à mão; o workflow, no PR #15).
7. **11/12/2026 — linux-v0.3.0** (PR #16 a #19): ações novas no helper, SMART pelo udisks2 ([D-22](DECISIONS.md#d-22)), itens com ação e diálogo de confirmação ([D-23](DECISIONS.md#d-23)). O mantenedor testou e relatou botões difíceis de clicar e uma tela *Otimização* que só verificava.
8. **11/12/2026 — linux-v0.4.0: a janela refeita no modelo do Windows** (PR #20; [D-24](DECISIONS.md#d-24)): caixinhas e barra de seleção, *Aplicar* em lote com uma senha, os 8 ajustes da Otimização, *Desfazer* por ajuste, área *Reparos* na Saúde, categorias sem colapso, botões sempre no lugar e redesenho a cada mudança de estado.
9. **11/12/2026 — o mantenedor testou a 0.4.0 e autorizou o port do Windows para Rust** ([D-25](DECISIONS.md#d-25)): aprovou a janela ("nessa você acertou"), perguntou se é correto o Linux ter bem menos ajustes que o Windows (é: 8 contra 52 no catálogo do Windows — a maioria deles só existe no Windows) e pediu o port "perfeito", sem mexer na versão do Windows.
10. **14/12/2026 — etapa 2 do port do Windows para Rust** (PR #24): a base da plataforma Windows em `crates/dp-platform/src/windows/` — registro, comandos sem shell, arquivos atômicos, texto do Python, `urllib.parse`, `fnmatch` e proxy/HTTP —, atrás de traits com implementações falsas, compilando em qualquer sistema; paridade conferida com 54.618 vetores diferenciais do Python 3.12.3 e CI novo `Rust (Windows)` ([D-26](DECISIONS.md#d-26)). O Python do Windows não foi tocado.
11. **14/12/2026 — etapa 3 do port do Windows para Rust** (PR #25): as regras de driver no `dp-core` (`avaliar`, classificações, especificidade, versões, `nv_produto`, `amd_sku`) e as sete fontes no `dp-platform` (Lenovo, Dell, HP, NVIDIA, AMD, Windows Update e Catálogo) atrás da trait `Acesso`, com `AcessoFalso` nos testes ([D-27](DECISIONS.md#d-27)); paridade conferida com 2.214 vetores do núcleo e 908 das fontes, mais 6 cenários completos de fonte, iguais ao Python 3.12.3. O Python do Windows não foi tocado.
12. **14/12/2026 — etapa 4 do port do Windows para Rust** (PR #26): o catálogo dos 52 ajustes e as regras puras no `dp-core`, o motor com backup write-ahead, a trait `Sistema` e a trava de uma operação por vez no `dp-platform`, com os contratos de `test_integridade.py`, `test_otimiza_jogos.py` e `test_escritorio_saude.py` reescritos ([D-28](DECISIONS.md#d-28)). O Python do Windows não foi tocado.
13. **14/12/2026 — etapa 5 do port do Windows para Rust** (PR #27): os 23 componentes de Jogos e as verificações puras, o `PS_DIAG`, a avaliação e os 7 reparos da Saúde no `dp-core`; a leitura da máquina (registro, arquivos, pastas do Windows, programas instalados e PowerShell) e a execução dos reparos, dentro da trava de uma operação por vez, no `dp-platform` ([D-29](DECISIONS.md#d-29)). O download/instalação dos componentes fica para a etapa 6. O Python do Windows não foi tocado.
14. **14/12/2026 — etapa 6 do port do Windows para Rust** (PR #28): download com SHA-256/MD5 e Authenticode, ZIP seguro, instalação de drivers (Windows Update, NVIDIA, Catálogo, Lenovo, Dell e HP) e componentes de jogos, inventário/scan/relatório e a linha de comando `scan`, `auto`, `baixar` e `instalar`; as regras puras no `dp-core`, os bytes/processos no `dp-platform` e o CLI do Windows compilado sem a janela ([D-30](DECISIONS.md#d-30)). O CI `Rust (Windows)` passou a rodar o clippy e os testes do CLI. O Python do Windows não foi tocado.
15. **14/12/2026 — etapa 7 do port do Windows para Rust** (PR #29): a janela saiu de `crates/driverprecision/src/gui/` e virou a crate comum `crates/dp-janela`, com as cinco páginas do Windows (Drivers, Jogos, Otimização, Escritório e Saúde) atrás da trait `Plataforma`; o backend Windows lê pelo `scan`/Jogos/motor/Saúde, mostra o "Ver relatório completo" e o "Abrir site da AMD" só depois da leitura e executa ponto de restauração, download, instalação, ajustes e reparos com o log em "Detalhes"; o binário do Windows reabre elevado pelo UAC e abre a janela sem argumentos ([D-31](DECISIONS.md#d-31)). O CI `Rust (Windows)` passou a compilar e testar o binário com a janela. O Python do Windows não foi tocado.
16. **14/12/2026 — etapa 8 do port do Windows para Rust, que fecha o port** (PR #30): a `tests/integracao_windows.py` foi reescrita em Rust (`crates/dp-platform/tests/integracao_windows.rs`, dez grupos `#[ignore]`), com o workflow **Integração em Windows real (Rust)** em `windows-2022`/`windows-2025` (um grupo por passo, smoke do `.exe` e artefato dos prints) e o **Release (Windows, Rust)** com tag própria `windows-vX.Y.Z`, portão no mesmo commit e `DriverPrecision.exe` + `SHA256SUMS.txt`; o `.exe` passou a ter ícone, versão e manifesto `requireAdministrator` ([D-32](DECISIONS.md#d-32)). A primeira execução da integração encontrou e o PR corrigiu três defeitos reais (TLS do `ureq`, comentário `--` no manifesto e um `(?i)` do teste de peças); depois disso, os dois runners ficaram verdes e o smoke viu a janela. Em 15/12/2026, a release `windows-v0.4.1` corrigiu o subsistema GUI do `.exe` (a 0.4.1 substitui a 0.4.0, retirada) e o smoke passou a conferir o cabeçalho PE. O Python do Windows não foi tocado.

O histórico completo, com datas e justificativas de cada mudança, está no [CHANGELOG.md](CHANGELOG.md) e nos pull requests do repositório.

## 5. Arquitetura e tecnologias (resumo)

Duas implementações independentes no mesmo repositório, sem código compartilhado:

- **Windows — Python 3.10+ só com biblioteca padrão + Tkinter.** 7 módulos na raiz (6.647 linhas): `driverprecision.py` é o núcleo (inventário, fontes de driver, avaliação, download, instalação, linha de comando); `driverprecision_gui.py`/`_abas.py`/`_tema.py` são a interface; `_jogos.py`, `_otimiza.py` e `_saude.py` são os domínios. Vira `DriverPrecision.exe` com PyInstaller.
- **Linux — Rust + `egui`/`eframe`.** Workspace na raiz (`Cargo.toml`, `crates/`, desde 11/12/2026) com 5 crates (43.157 linhas em 14/12/2026): `dp-core` (regras puras, sem chamada de sistema), `dp-platform` (leitura do sistema atrás da trait `Fonte`, mais a base do Windows em `src/windows/` desde 14/12/2026), `dp-janela` (a janela dos dois sistemas, com os backends Linux e Windows atrás da trait `Plataforma`), `driverprecision` (a escolha entre janela e linha de comando) e `dp-priv` (o único binário com privilégio). Vira `.deb` com `linux/pacote.sh`.
- **Ferramentas:** GitHub Actions (8 workflows: CI, Integração em Windows real (Python), Integração em Windows real (Rust), Rust (Linux), Rust (Windows), Release, Release (Linux) e Release (Windows, Rust)), Ruff, mypy, Bandit, coverage, pip-audit, PyInstaller, `winres` (recursos do `.exe`), `dpkg-deb`, polkit/`pkexec`.

O desenho em detalhe, os fluxos e as dependências estão em [ARCHITECTURE.md](ARCHITECTURE.md).

## 6. Decisões importantes

As 32 decisões, com alternativas e estado, estão em [DECISIONS.md](DECISIONS.md). As seis que você não pode deixar de saber:

1. **Precisão acima de cobertura.** Na dúvida, `VERIFICAR` — nunca `ATUALIZAR`. Nada de driver genérico.
2. **Reversível ou não se faz.** O valor original vai para o disco **antes** de qualquer alteração; uma operação por vez.
3. **Segurança por construção:** só HTTPS, download com hash + assinatura, **nenhum comando por shell**, XML de catálogo sem DTD.
4. **Rust puro com egui, em camadas** (núcleo puro / plataforma atrás de trait / binário privilegiado separado). Tauri só se houver mobile ou painel remoto.
5. **Linux primeiro, validado em uso, depois Windows, depois macOS.**
6. **Nada é publicado sem CI verde**, e toda mudança entra por pull request.

## 7. Regras que não devem ser violadas

1. **Leia antes de alterar.** Não modifique um arquivo sem entender a finalidade dele. Organizar não é reescrever.
2. **Regras do código** (detalhadas em [CONTRIBUTING.md](CONTRIBUTING.md#regras-do-projeto)): `scan` é somente leitura; todo download é validado; `subprocess`/`Command` sempre com lista de argumentos, nunca shell; executável só de dentro do pacote validado ou das pastas do sistema; ajuste novo entra como dado, nunca furando o motor.
3. **Privilégio no Linux:** a janela e a linha de comando nunca têm privilégio. Ação que muda o sistema entra na **lista fechada** do `dp-priv`, com validação de argumento, registro antes de executar e teste de recusa.
4. **Contrato novo vira teste.** `tests/test_integridade.py` é a especificação da reescrita; comportamento que muda ali é decisão de projeto.
5. **Não invente.** Não declare teste passado sem ter executado. Não descreva funcionalidade que não está no código. Marque o que é hipótese.
6. **Git é histórico: não se apaga.** Sem force push, sem rebase do `main`, sem reescrever histórico, sem apagar branch ou tag (inclusive o branch `linux`). Sem `git add -A` às cegas: artefatos de build já entraram no repositório uma vez por isso.
7. **Fluxo:** branch novo a partir do `main` → um assunto por pull request → testes passando → **CI verde** → `gh pr merge --merge`. Nada vai direto para o `main`.
8. **Release só pelo portão.** Não publique release à mão a partir de build sem CI.
9. **Máquina do mantenedor é a máquina de trabalho dele.** Durante o desenvolvimento, não instale nem altere nada no sistema; teste em Windows no GitHub Actions; compile a janela do Linux contra um sysroot temporário ([TROUBLESHOOTING.md](TROUBLESHOOTING.md#linux-a-janela-não-compila-x11-xcb-wayland-fontconfig)).
10. **Privacidade:** não anexe nem commite `ultimo_scan.json`, relatório HTML ou número de série de PC. Nenhum segredo no repositório.
11. **Aparencia e jeito de usar importam.** A interface do Linux deve manter a identidade visual da do Windows (paleta, menu lateral, tabela) e, desde a 0.4.0, o mesmo modelo de uso: caixinha por linha, *Aplicar*/*Instalar*, botões sempre no mesmo lugar ([D-24](DECISIONS.md#d-24)). Mudança visual é decisão do mantenedor.
12. **Idioma:** interface, mensagens e documentação em português do Brasil.

## 8. Implementações concluídas, incompletas e problemas conhecidos

**Concluído e publicado**

- Windows v1.6.1: drivers por peça com sete fontes, jogos, ajustes com desfazer transacional (**52 no catálogo: 34 na tela Otimização e 33 na Escritório, 16 nas duas, 1 fora das telas só para desfazer — conferido em 11/12/2026 executando o código; os documentos diziam 30 + 30**), Saúde com reparos, interface própria, linha de comando, `.exe` publicado com CI + teste em Windows real. **[relatado — CHANGELOG; contagem conferida]**
- Linux v0.4.0: as quatro páginas lendo a máquina real, no modelo do app do Windows (marcação por caixinha, *Instalar*/*Aplicar*, *Desfazer*, confirmação antes da senha); *Otimização* com os 8 ajustes ([D-24](DECISIONS.md#d-24)); linha de comando `saude|drivers|jogos|otimiza [--json]`; `.deb` com dois binários, atalho de menu, ícones e política do polkit; CI próprio; helper privilegiado com registro para desfazer, testado com executor falso. **[conferido — código, testes, empacotamento e cliques na janela em X11; não validado em uso com senha]**
- Base do Windows em Rust (etapa 2, 14/12/2026): `crates/dp-platform/src/windows/` com registro, comandos sem shell, arquivos atômicos, texto do Python, `urllib.parse`, `fnmatch` e proxy/HTTP, atrás de traits com falsos; o módulo compila no Linux e no Windows; **61 testes novos na base** e 54.618 vetores diferenciais iguais ao Python 3.12.3; CI `Rust (Windows)` verde em 59 s no PR #24. **[conferido — Linux e `windows-latest`; não executado em máquina Windows de uso]**
- Regras de driver e fontes em Rust (etapa 3, 14/12/2026): `crates/dp-core/src/windows/drivers.rs` sem I/O e as sete fontes em `crates/dp-platform/src/windows/fontes/` atrás da trait `Acesso`; **63 testes novos** (31 das regras + 1 diferencial no núcleo e 31 nas fontes), 2.214 + 908 vetores diferenciais e 6 cenários completos de fonte iguais ao Python 3.12.3; fmt/clippy limpos no Linux e no alvo `x86_64-pc-windows-msvc`. **Não executado contra os sites reais (sem rede) nem em máquina Windows de uso.** **[conferido — Linux e `windows-latest`]**
- Ajustes do Windows em Rust (etapa 4, 14/12/2026): catálogo dos 52 ajustes e regras puras em `crates/dp-core/src/windows/otimizacao/`, motor com backup write-ahead, trait `Sistema` e trava de uma operação por vez em `crates/dp-platform/src/windows/` (`otimizacao/` e `trabalho.rs`), com `SistemaFalso`; **49 testes novos** (310 no workspace) reescrevendo os contratos de backup/exclusividade, otimização e escritório; fmt/clippy limpos no Linux e no alvo `x86_64-pc-windows-msvc`. **Não executado em máquina Windows de uso nem com os comandos reais (`powercfg`, `bcdedit`, `manage-bde`, PowerShell).** **[conferido — Linux e `windows-latest`]**
- Janela do Windows em Rust (etapa 7, 14/12/2026): a janela da 0.4.0 virou a crate comum `crates/dp-janela`; as cinco páginas do Windows (Drivers, Jogos, Otimização, Escritório e Saúde) ficam em `windows/{dados,paginas}.rs` (puros e testados) e `windows/{etapas,threads}.rs` + `PlataformaWindows` executam as leituras e os pedidos no Windows, atrás da trait `Plataforma`; o binário sem argumentos abre a janela e reabre elevado pelo UAC; `crates/driverprecision/src/gui/` deixou de existir; **41 testes em `dp-janela`** (399 no workspace); fmt/clippy limpos no Linux e no alvo `x86_64-pc-windows-msvc`, com e sem a janela (`--no-default-features`). **Não executado em máquina Windows de uso: a janela nunca foi aberta num Windows real, nem o UAC/`ShellExecuteW`.** **[conferido — Linux e compilação cruzada]**
- Download, instalação e linha de comando em Rust (etapa 6, 14/12/2026): `hash.rs` (SHA-256/MD5), `zip.rs`, `download.rs` (hash + Authenticode), `inventario.rs`, `scan.rs`, `instalacao.rs` (WU/NVIDIA/Catálogo/Lenovo/Dell/HP) e `relogio.rs` no `dp-platform`; inventário, relatório, `codigos`/`argv`/`PS_WU_INSTALL`/`conferir_versao` no `dp-core`; o CLI do Windows em `crates/driverprecision/src/cli.rs`, compilado com `--no-default-features`; **49 testes novos** (386 no workspace); fmt/clippy limpos no Linux e no alvo `x86_64-pc-windows-msvc`, inclusive o CLI. **Não executado em máquina Windows de uso nem com a rede real, `expand.exe`, PowerShell, `pnputil` ou `msiexec`; nenhum driver ou componente foi baixado/instalado.** **[conferido — Linux e `windows-latest`]**
- Jogos e Saúde em Rust (etapa 5, 14/12/2026): catálogo dos 23 componentes e verificações puras em `crates/dp-core/src/windows/jogos.rs`, `PS_DIAG`/`avaliar`/7 reparos em `crates/dp-core/src/windows/saude.rs`; leitura e execução em `crates/dp-platform/src/windows/{jogos,saude}.rs`, atrás da trait `Sistema` e da trava de operação; **27 testes novos** (337 no workspace) reescrevendo os contratos de `test_otimiza_jogos.py` e da Saúde de `test_escritorio_saude.py`; fmt/clippy limpos no Linux e no alvo `x86_64-pc-windows-msvc`. **Não executado em máquina Windows de uso nem com PowerShell/`ipconfig`/`netsh`/`chkdsk`/`sfc`/`DISM` reais; download e instalação de componentes ficam para a etapa 6.** **[conferido — Linux e `windows-latest`]**
- Integração em Windows real e release do `.exe` em Rust (etapa 8, 14/12/2026): `crates/dp-platform/tests/integracao_windows.rs` com os dez grupos do Python (`#[ignore]`, `--test-threads=1`), o workflow **Integração em Windows real (Rust)** (2022/2025, um grupo por passo, `REPAROS_LONGOS` só quando a Saúde muda, smoke do `.exe` e artefato dos prints) e o **Release (Windows, Rust)** (tag `windows-vX.Y.Z`, portão no mesmo commit, `DriverPrecision.exe` + `SHA256SUMS.txt`, notas do CHANGELOG, pré-release); o `.exe` ganhou ícone, versão e manifesto `requireAdministrator` (`build.rs` + `winres`, só no Windows) e subsistema GUI, sem console (o CLI continua console). **Testado localmente:** compilação do teste, fmt/clippy e 400 testes verdes. **Executado no CI:** a integração em Windows real, verde nos dois runners (run 49399711797, commit `0af1ec2`), o smoke do `.exe` abrindo a janela e a release `windows-v0.4.1` publicada (run 49534442723, tag `97fabda`, `.exe` GUI conferido e `SHA256SUMS.txt` validado no download); o PR corrigiu o TLS do `ureq`, o XML do manifesto e, depois, o subsistema do `.exe`. **Não executado:** nada em máquina Windows de uso. **[conferido — Linux, compilação cruzada, runners do Actions e assets da release]**

**Incompleto (Linux)**

- **Botões *Instalar* e *Desfazer* não foram validados com a senha de verdade** — o defeito da v0.2.1 foi corrigido na 0.2.2, mas ninguém ainda clicou e viu instalar. É a pendência mais importante.
- **Na v0.4.0 (código de 11/12/2026; a release `linux-v0.4.0` sai pelo workflow depois do merge) a janela segue o modelo do Windows** **[conferido — código, testes e cliques reais em X11; não validado em uso com senha]** ([D-24](DECISIONS.md#d-24)): *Otimização* tem os 8 ajustes com caixinha, risco e estado atual (`Ajuste` em `dp-core`; leitura em `dp-platform/src/linux/otimizacao.rs`); *Aplicar N ajuste(s)* confirma e manda os ajustes do sistema num **lote só** ao helper (`comando_privilegiado_lote` → verbete `lote`), depois aplica os da sessão (`gsettings`, sem senha, valor de antes em `~/.config/driverprecision/ajustes.json`); *Desfazer* e *Desfazer tudo* também confirmam. *Drivers* e *Jogos* marcam e instalam; *Saúde* tem a área fixa *Reparos*. A janela está em `crates/dp-janela/` desde a etapa 7 do port do Windows (`janela.rs` estado e desenho, `linux/pedidos.rs` funções puras, `linux/threads.rs` leitura e execução, `tabela.rs` pintura, `janela/testes.rs` os 28 testes sem janela); o backend do Windows fica em `windows/` ([D-31](DECISIONS.md#d-31)). A D-23 continua valendo para a lista fechada `Acao` e para "reparo só em item que não está OK".
- **Causa dos botões difíceis de clicar na 0.3.0** **[conferido em 11/12/2026]**: rótulos selecionáveis dentro das linhas (ficam com o clique), realce pintado depois do texto, linha de botões que só existia com seleção e redesenho só quando o mouse se mexe. Regra para não voltar: dentro de linha, categoria e item do menu, nada de widget de texto — só `allocate_exact_size(.., Sense::click())` e pintor.
- Continuam só medindo, por decisão do mantenedor: programas da sessão, `~/.cache`, revisões de snap, relógio, `autoremove` (perfil de energia passou a ter ajuste na 0.4.0, por pedido do mantenedor).
- O helper aceita `remover`, mas a janela não tem botão para ele (só pelo *Desfazer*).

**Incompleto (geral):** Windows em Rust **completo nas oito etapas** (11/12/2026 a 14/12/2026, [D-25](DECISIONS.md#d-25) a [D-32](DECISIONS.md#d-32)); a `windows-v0.4.1` já está publicada; falta validar o port numa máquina Windows de uso e, no Linux, as ações com senha; macOS (não começado).

**Problema conhecido principal — helper privilegiado do Linux [conferido por reprodução em 10/12/2026; corrigido na v0.2.2, falta validar em uso]:** na v0.2.1, `driverprecision-priv` mandava para o `apt-get` os verbos em português (`instalar`/`remover`), que o apt recusa; o *Desfazer* invertia a direção duas vezes; o registro não era zerado após desfazer; e `firmware`/`trim` executavam mesmo quando não conseguiam registrar. O CI não pegava porque não executa o `pkexec`. Na 0.2.2: o helper chama `install`/`remove`; o *Desfazer* reverte uma única vez e tira do registro o que desfez (a etapa que falha fica para a próxima tentativa); **sem registro, nenhuma ação executa**; ação que o próprio programa recusou sai do registro (não há o que desfazer); o registro traz data e hora legíveis. Como o CI continua sem `pkexec`, o caminho feliz é testado com um executor falso passado por parâmetro (13 testes em `crates/dp-priv/src/main.rs`, que o `cargo test` do CI roda). Sintoma, causa, reprodução e correção em [TROUBLESHOOTING.md](TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam).

**Regra que valeu aprender aqui:** código que só roda com privilégio precisa ter a parte que decide *separada* da parte que executa, para ser testada sem privilégio. Se for acrescentar ação ao helper, faça ela passar por `atender(...)` e pelo `Executor`, e escreva o teste com o executor falso antes.

**Outros problemas conhecidos** (texto antigo das releases `linux-v0.2.0` e `linux-v0.2.1` já publicadas, `.desktop` da 0.2.1 dizendo "somente leitura", `main` sem proteção) estão listados em [PROJECT_STATUS.md](PROJECT_STATUS.md#problemas-conhecidos).

## 9. Próximas etapas (na ordem combinada com o mantenedor)

1. ~~Corrigir o helper privilegiado do Linux e publicar a `linux-v0.2.2`.~~ **Feito em 10/12/2026** (PR #14), com o texto de notas e título em `release-linux.yml`.
2. ~~Fechar o que falta no Linux (0.3.0)~~ — **código pronto em 11/12/2026**, em três PRs: (1) ações novas no helper (`swappiness`, `apt-limpar`, `dns-limpar`, `tmp-limpar`, `impressao-destravar`, PR #16); (2) SMART real pelo udisks2, sem senha ([D-22](DECISIONS.md#d-22), PR #17); (3) os itens com ação, o botão e o diálogo de confirmação na janela ([D-23](DECISIONS.md#d-23)). A `linux-v0.3.0` foi publicada em 11/12/2026 **[relatado — execução do workflow]**.
3. **Validar o Linux 0.4.0 em uso** (o mantenedor só testa quando estiver tudo finalizado): ele testou a 0.4.0 e aprovou a janela em 11/12/2026 **[relatado]**; falta o relato das ações com senha — instalar com a senha, *Atualizar firmware*, aplicar e desfazer os 8 ajustes da Otimização e os três reparos da Saúde — e abrir a janela no Wayland nativo (só foi clicada em X11).
4. **Port do Windows para Rust** (autorizado pelo mantenedor em 11/12/2026, [D-25](DECISIONS.md#d-25)): mesmo comportamento do app Python v1.6.1, reaproveitando `dp-core` e trocando a camada de plataforma — `tests/test_integridade.py` é a especificação. As oito etapas estão em [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos) e **foram concluídas em 14/12/2026**: a primeira (o workspace Rust na raiz, com `crates/`) em 11/12/2026 (PR #23), a segunda (a base do Windows em `crates/dp-platform/src/windows/`, com CI no Windows) em 14/12/2026 (PR #24, [D-26](DECISIONS.md#d-26)), a terceira (drivers e fontes, PR #25, [D-27](DECISIONS.md#d-27)), a quarta (os 52 ajustes, o motor e o backup, PR #26, [D-28](DECISIONS.md#d-28)), a quinta (Jogos e Saúde, PR #27, [D-29](DECISIONS.md#d-29)), a sexta (download, instalação, relatório e CLI, PR #28, [D-30](DECISIONS.md#d-30)), a sétima (a janela comum, PR #29, [D-31](DECISIONS.md#d-31)) e a oitava (integração em Windows real e release própria, PR #30, [D-32](DECISIONS.md#d-32)). O Python v1.6.1 não é alterado nem retirado enquanto o port não for validado em uso.
5. macOS.

A lista viva de tarefas está em [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos).

## 10. Como executar e testar

**Windows (do código)** — precisa de Windows 10/11 e, para instalar, de administrador:

```
python driverprecision.py                      # abre a janela (pede administrador)
python driverprecision.py scan --nao-abrir     # somente leitura
python -m unittest discover -s tests -v        # roda no Windows e no Linux (129 testes)
```

**Linux (Rust)** — Ubuntu 24.04; os comandos do `cargo` rodam na **raiz do repositório**, onde está o `Cargo.toml` do workspace (`crates/`), e para compilar a janela precisa das libs de desenvolvimento ([linux/README.md](linux/README.md#libs-de-desenvolvimento-da-janela-uma-vez)):

```
cargo test                                     # 133 testes (105 com --no-default-features); precisa das libs da janela, não de display nem root
cargo test -p driverprecision --features gui   # os 28 testes da janela, sem abrir janela (já contados nos 133)
cargo clippy --all-targets -- -D warnings && cargo fmt --check
cargo run --                                   # abre a janela
cargo run -- saude | drivers | jogos | otimiza [--json]
cargo build --release --no-default-features -p driverprecision   # só a linha de comando
linux/pacote.sh                                # monta o .deb (precisa de cargo build --release); sai em target/debian/
```

**Base do Windows em Rust** (confere sem máquina Windows, com a toolchain isolada; [TROUBLESHOOTING.md](TROUBLESHOOTING.md#windows-em-rust-conferir-a-base-sem-uma-máquina-windows)):

```
export PATH=$HOME/.cargo/bin:$PATH
RUSTUP_HOME=/tmp/opencode/rustup CARGO_TARGET_DIR=/tmp/opencode/target-windows \
  cargo clippy --all-targets -p dp-core -p dp-platform -p dp-janela -p driverprecision \
  --target x86_64-pc-windows-msvc -- -D warnings
```

O teste de integração em Windows real (`crates/dp-platform/tests/integracao_windows.rs`) só roda no Windows e como administrador: `cargo test -p dp-platform --test integracao_windows -- --ignored --test-threads=1 --nocapture <grupo>`. **Não rode no seu PC** — ele aplica ajustes e instala componentes; o lugar dele é a máquina descartável do workflow `Integração em Windows real (Rust)`.

Como usuário final: baixe da release ([Windows](https://github.com/joao-eder/driverprecision/releases/latest) ou [Linux](https://github.com/joao-eder/driverprecision/releases/tag/linux-v0.4.0)) e confira o `SHA256SUMS.txt`.

## 11. Arquivos importantes

| Arquivo | Para quê |
|---|---|
| `driverprecision.py` | Núcleo do Windows. Fontes de driver, avaliação, rede, execução, CLI. |
| `driverprecision_otimiza.py` | Motor dos ajustes (backup transacional). Ajuste novo = dado novo. |
| `tests/test_integridade.py` | Os contratos de segurança/integridade. **É a especificação do Rust.** |
| `tests/integracao_windows.py` | Integração em Windows real (roda no Actions). |
| `crates/dp-core`, `dp-platform` | Regras puras e leitura do sistema atrás da trait `Fonte`. `dp-platform/src/windows/` é a base do Windows (registro, comandos, arquivos, texto, rede) atrás de traits; só o I/O real é `#[cfg(windows)]` ([D-26](DECISIONS.md#d-26)). |
| `crates/dp-platform/tests/integracao_windows.rs` | A integração em Windows real reescrita do Python ([D-32](DECISIONS.md#d-32)): dez grupos `#[ignore]` que só rodam na máquina descartável do CI. |
| `crates/driverprecision/build.rs`, `driverprecision.exe.manifest` | Ícone, versão e manifesto `requireAdministrator` do `.exe` (só no Windows, com `winres`). |
| `Cargo.toml`, `Cargo.lock` (raiz) | O workspace do Cargo, com os crates em `crates/` (desde 11/12/2026; antes em `linux/`). |
| `crates/dp-janela/` | A janela dos dois sistemas (desde a etapa 7 do port, [D-31](DECISIONS.md#d-31)): `linux/` é o backend do Linux, `windows/` o do Windows, e a tela comum fica em `lib.rs`/`janela.rs`/`tabela.rs`. Paleta igual à do Windows e o modelo de uso também ([D-24](DECISIONS.md#d-24)). Ação nova: entra em `linux/pedidos.rs` (ou `windows/dados.rs`) e ganha teste. |
| `crates/dp-priv/src/main.rs` | O binário privilegiado. Roda como root: ação nova entra na lista fechada de `atender`, com teste usando o executor falso. |
| `linux/pacote.sh`, `linux/pacote/` | Empacotamento do `.deb`, `.desktop` e política do polkit. |
| `.github/workflows/*.yml` | CI, integração e releases. Os portões já deram muito problema: leia [TROUBLESHOOTING.md](TROUBLESHOOTING.md#release-não-sai-o-portão-negou) antes de mexer. |
| [README.md](README.md), [docs/COMO-FUNCIONA.md](docs/COMO-FUNCIONA.md), [linux/README.md](linux/README.md) | Documentação do usuário e do desenvolvedor. |
| [SECURITY.md](SECURITY.md) | O que sai da máquina para onde; como reportar vulnerabilidade. |
| [CHANGELOG.md](CHANGELOG.md) | Histórico de versões. Toda mudança relevante entra em `[Não lançado]`. |

## 12. Como continuar o desenvolvimento

1. **Atualize e confira o estado:** `git fetch origin && git switch main && git pull`; leia [PROJECT_STATUS.md](PROJECT_STATUS.md).
2. **Crie um branch** com nome descritivo (`git switch -c <assunto>`), a partir do `main` atualizado.
3. **Uma mudança por vez.** Rode os testes pertinentes antes de abrir o pull request (seção 10). Para mudança no Linux, `cargo test`, `clippy -D warnings` e `fmt --check` precisam estar limpos — o CI os trata como erro.
4. **Pull request** seguindo `.github/pull_request_template.md` (*O que muda* / *Como testei*). Atualize o `CHANGELOG.md` em `[Não lançado]`. Diga o que **não** foi testado.
5. **CI verde, então merge:** `gh pr merge <número> --merge`. Não faça squash nem rebase. O mantenedor acompanha o CI por conta própria — não gaste esforço consultando o status em loop; use uma única espera (`gh pr checks <número> --watch`) e siga trabalhando.
6. **Versão nova do Windows:** suba `VERSION` em `driverprecision.py`, crie a seção `## [X.Y.Z] - data` no `CHANGELOG.md` (as notas da release saem dali) e faça o merge. O workflow publica sozinho depois do CI e da Integração, se a release ainda não existir.
7. **Versão nova do Linux:** suba `version` em `Cargo.toml` (raiz do workspace), marque no `CHANGELOG.md` as linhas da versão com `(vX.Y.Z)` — é daí que a seção "O que mudou nesta versão" das notas da release sai —, faça o merge, espere o "Rust (Linux)" ficar verde e dispare `gh workflow run release-linux.yml` (ou envie a tag `linux-vX.Y.Z`).
8. **Documente o que mudou.** Se a mudança altera comportamento, ajuste também `docs/COMO-FUNCIONA.md`, `linux/README.md` e `PROJECT_STATUS.md`. Documentação que contradiz o código é tratada como defeito.
9. **Versão nova do Windows em Rust:** suba `version` em `Cargo.toml` (raiz do workspace), marque no `CHANGELOG.md` as linhas da versão com `(windows-vX.Y.Z)` — é daí que saem as notas da release —, faça o merge, espere o **Rust (Windows)** e a **Integração em Windows real (Rust)** ficarem verdes **no mesmo commit** e envie a tag `windows-vX.Y.Z` (ou rode `gh workflow run release-windows-rust.yml`). O workflow publica `DriverPrecision.exe` + `SHA256SUMS.txt` como pré-release; a release do app em Python (`vX.Y.Z`) continua sendo a versão publicada do Windows ([D-32](DECISIONS.md#d-32)).

Dúvida que só o mantenedor resolve (escopo, visual, prioridade, qualquer operação destrutiva): **pergunte antes**, e nunca "resolva" apagando ou reescrevendo.
