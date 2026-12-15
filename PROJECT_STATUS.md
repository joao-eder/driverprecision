# Estado do projeto

Foto do DriverPrecision em **14/12/2026**, depois da etapa 8 do port do Windows para Rust, tirada do código, do histórico do Git, das execuções do GitHub Actions e de testes executados nessa data. Para quem vai continuar o trabalho, leia antes o [AI_HANDOFF.md](AI_HANDOFF.md).

- **[conferido]** = verificado em 14/12/2026 (ou na data indicada) no código, num comando ou num arquivo exportado do GitHub.
- **[relatado]** = vem do [CHANGELOG](CHANGELOG.md), de um pull request ou do mantenedor; não foi reexecutado nessa data.
- **[hipótese]** = ainda não confirmado.

## Resumo

| Plataforma | Versão publicada | Estado |
|---|---|---|
| Windows (Python/Tkinter) | **v1.6.1** (08/12/2026) | Completa, em produção. Correções de segurança e integridade da auditoria. **Não muda enquanto durar o port para Rust** ([D-25](DECISIONS.md#d-25)). |
| Linux (Rust/egui) | **linux-v0.4.0** (11/12/2026; PR #20, `.deb` publicado baixado e conferido sem instalar) | O mantenedor testou a 0.3.0 e relatou **botões difíceis de clicar** e uma tela *Otimização* que "só verifica". A 0.4.0 refez a janela no modelo do app do Windows: caixinha por linha, *Instalar*/*Aplicar*, *Desfazer*, os 8 ajustes da *Otimização* e confirmação antes da senha ([D-24](DECISIONS.md#d-24)). Em 11/12/2026 o mantenedor testou a 0.4.0 e aprovou a janela ("nessa você acertou") **[relatado]**, sem dizer o resultado de cada ação. **Nenhuma ação com senha ainda foi relatada como executada de verdade.** |
| Windows (Rust) | **windows-v0.4.1** (pré-release publicada em 15/12/2026; a 0.4.0 foi retirada) | **Port fechado em 14/12/2026; em validação em Windows real.** Autorizado pelo mantenedor em 11/12/2026 ([D-25](DECISIONS.md#d-25)). Etapa 1 no PR #23 (workspace do Cargo na raiz); **etapa 2 fechada em 14/12/2026** (PR #24): base da plataforma Windows em `crates/dp-platform/src/windows/` (registro, comandos sem shell, arquivos atômicos, texto do Python, `urllib.parse`, `fnmatch`, proxy/HTTP) atrás de traits com falsos ([D-26](DECISIONS.md#d-26)); **etapa 3**: as regras de driver no `dp-core` e as sete fontes (Lenovo, Dell, HP, NVIDIA, AMD, Windows Update e Catálogo) no `dp-platform`, atrás da trait `Acesso`, com paridade conferida por vetores diferenciais ([D-27](DECISIONS.md#d-27)); **etapa 4**: os 52 ajustes e as regras puras no `dp-core` e o motor com backup write-ahead e a trava de operação no `dp-platform` ([D-28](DECISIONS.md#d-28)); **etapa 5**: os 23 componentes de Jogos, a avaliação da Saúde, o diagnóstico e os 7 reparos no `dp-core`/`dp-platform`, atrás da trait `Sistema` ([D-29](DECISIONS.md#d-29)); **etapa 6**: o download com hash e assinatura, a instalação de drivers e componentes, o inventário/scan/relatório e a linha de comando `scan`, `auto`, `baixar` e `instalar` no `dp-core`/`dp-platform`, com o CLI do Windows compilado sem a janela ([D-30](DECISIONS.md#d-30)); **etapa 7**: a janela virou a crate comum `crates/dp-janela`, com as cinco páginas do Windows (Drivers, Jogos, Otimização, Escritório e Saúde) atrás da trait `Plataforma`, o binário do Windows abrindo a janela e o UAC (`--sem-elevar`), e o Linux mantendo o comportamento atual ([D-31](DECISIONS.md#d-31)); **etapa 8, que fecha o port (PR #30)**: a integração em Windows real reescrita em Rust, o workflow que a roda nos dois runners, a release própria `windows-vX.Y.Z` com portão no CI e o `.exe` com ícone, versão e manifesto `requireAdministrator` ([D-32](DECISIONS.md#d-32)). **Nada do port foi usado num PC do mantenedor**: a validação é a do GitHub Actions; **a release `windows-v0.4.1` está publicada** (a 0.4.0, que abria console, foi retirada). |
| macOS | — | Não começou. |

Em uma frase: o Windows (Python) está pronto e publicado e não muda durante o port; o Linux tem a janela refeita (0.4.0), aprovada pelo mantenedor no teste, faltando a validação em uso de tudo que pede senha; o port do Windows para Rust está **completo nas oito etapas** — base da plataforma, rede, regras de driver, sete fontes, 52 ajustes com motor e backup, 23 componentes de Jogos, Saúde com avaliação e reparos, download/instalação, relatório, linha de comando, as cinco páginas da janela, a integração em Windows real e a release própria do `.exe` —, faltando apenas o teste do mantenedor numa máquina Windows de uso.

## O que está pronto

**Windows v1.6.1** **[relatado — CHANGELOG]**

- Drivers por Hardware ID com sete fontes (Lenovo, Dell, HP, NVIDIA, AMD, Windows Update, Catálogo da Microsoft), avaliação por tipo de peça, hash e assinatura conferidos, instalação sem shell.
- Jogos (Visual C++, DirectX legado, .NET, XNA, OpenAL, WebView2…), ajustes com desfazer transacional e Saúde do PC com reparos. **Quantos, conferidos em 11/12/2026 executando o código da v1.6.1 com `tests/winreg_falso.py`: 52 ajustes no catálogo — a tela *Otimização* mostra 34 e a *Escritório* 33; 16 aparecem nas duas telas e 1 (`restauracao`) fica fora das telas, mantido só para desfazer —, 23 componentes de Jogos (22 instaláveis) e 7 reparos na Saúde.** Os documentos diziam 30 + 30 (problema 13).
- Janela própria (tema escuro, menu lateral) e linha de comando (`scan`, `auto`, `baixar`, `instalar`).

**Linux v0.4.0** **[conferido — código, testes, montagem do `.deb` e cliques na janela em X11; não validado em uso com senha]**

- Janela no modelo do app do Windows ([D-24](DECISIONS.md#d-24)): abre em *Drivers*; caixinha por linha, barra **Marcar todos / Desmarcar todos**, botões sempre no mesmo lugar na base e um diálogo de confirmação antes de qualquer coisa que muda o sistema. Tamanho mínimo 960×690.
- *Otimização* com os **8 ajustes** (swappiness 10, TRIM do SSD agora, TRIM automático toda semana, perfil de energia desempenho, tela nunca apagar, não suspender sozinho na tomada, mouse sem aceleração, limpar cache do apt), cada um com risco e o estado atual lido na máquina; **Aplicar N ajuste(s)** (uma senha só para os do sistema), **Desfazer** e **Desfazer tudo**.
- *Drivers e firmware* e *Jogos* com *Instalar N driver(es)/componente(s)* e *Atualizar firmware*; *Saúde* com 17 verificações (SMART pelo udisks2, sem senha — [D-22](DECISIONS.md#d-22)) e a área fixa de **Reparos** (cache DNS, impressão travada, temporários).
- Helper privilegiado (`driverprecision-priv`): lista fechada com `instalar`, `remover`, `firmware`, `trim`, `swappiness`, `apt-limpar`, `dns-limpar`, `tmp-limpar`, `impressao-destravar`, `trim-semanal`, `perfil-desempenho`, `lote` e `desfazer [ACAO...]`, sempre com registro antes de executar; testado com executor falso e com a reprodução de programas falsos.
- Linha de comando `saude | drivers | jogos | otimiza [--json]`, `--version` (somente leitura).
- 198 testes com a janela (170 sem ela: 13 + 114 + 43; e 28 da janela), sem precisar de display nem de root.
- `.deb` com os dois binários, atalho de menu, ícones e política do polkit.

**Windows em Rust (etapa 2)** **[conferido — 14/12/2026, Linux e Windows (`windows-latest`); não executado em máquina Windows de uso]**

- `crates/dp-platform/src/windows/`: registro (`Registro` + `RegistroReal`/`RegistroFalso`), comandos sem shell (`Comandos`), arquivos atômicos, texto do Python (`repr`, `strip`, NFKC), `urllib.parse` (`urlsplit`, `urljoin`, `quote`/`unquote`, `url_valida`), `fnmatch` e o proxy/HTTP do `urllib` (ambiente e registro, `no_proxy`, redirecionamento seguro, `http_get` com 3 tentativas). Os motores usam as traits; as implementações reais são `#[cfg(windows)]` e o módulo inteiro compila no Linux.
- 61 testes novos na base (`dp-platform` foi de 53 para 114) e `dp-core` ganhou `Erro` com `http_com` (de 9 para 13).
- **54.618 vetores diferenciais** iguais ao Python 3.12.3: 3.945 de `urllib.parse`/`url_valida`, 31.500 de fuzz de URL, 15.000 de `fnmatch` e 4.173 de proxy/registro/`_parse_proxy`. Os geradores ficam fora do repositório.
- CI novo `Rust (Windows)` (`windows-latest`): fmt, clippy e testes de `dp-core`/`dp-platform`.

**Windows em Rust (etapa 3)** **[conferido — 14/12/2026, Linux e Windows (`windows-latest`); não executado em máquina Windows de uso]**

- `crates/dp-core/src/windows/drivers.rs`: as regras de decisão da v1.6.1, sem I/O — `avaliar` e as 11 classificações, prioridade OEM/NV/AMD/WU/CAT, `especificidade`/`especificidade_pacote`, `versoes`, `estavel`, `classe_pelos_ids`, `fabricante_peca` e `fabricante`, `nv_norm`/`nv_produto`, `amd_sku` e os links (`links_nvidia`/`links_amd`).
- `crates/dp-platform/src/windows/fontes/`: as sete fontes com a interpretação dos catálogos (Lenovo por Machine Type, Dell por `CatalogPC.cab`/SKU, HP por `platformList.cab`/Platform ID, NVIDIA pelo `AjaxDriverService`, AMD pelo `version.json`/detalhes WHQL, Windows Update pelo PowerShell e o Catálogo da Microsoft com a busca textual confirmada pela lista oficial de Hardware IDs). `id_match`, `no_dominio`, os helpers de XML e a trait `Acesso` (cache, download, `.cab`, PowerShell) ficam em `fontes/mod.rs`; `AcessoReal` só no Windows e `AcessoFalso` nos testes.
- **2.214 vetores diferenciais do núcleo** e **908 das fontes**, mais **6 cenários completos de fonte** (Lenovo, Dell, HP, NVIDIA, AMD e Windows Update) com o I/O falso: todos iguais ao Python 3.12.3.
- **63 testes novos** em relação à etapa 2: 32 no `dp-core` (31 das regras em `drivers.rs` + 1 diferencial de `avaliar`) e 31 nas fontes (4 de `id_match`/Catálogo, 6 de cenário e os sintéticos de cada fonte).
- 261 testes no workspace; fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc`.

**Windows em Rust (etapa 4)** **[conferido — 14/12/2026, Linux e Windows (`windows-latest`); não executado em máquina Windows de uso]**

- `crates/dp-core/src/windows/otimizacao/catalogo.rs`: os **52 ajustes** como dados (34 na tela *Otimização* e 33 na *Escritório*, 16 nas duas, 1 só para desfazer), com risco, perfis, requisito de bateria, `reg`, `pc`/`pcs`, PowerShell, boot, hibernação, `guardar`/`depois` e `nao_desfaz`; o `verifica` da hibernação preservado.
- `crates/dp-core/src/windows/otimizacao/mod.rs`: as regras puras — `por_id`, `do_perfil`, `ordem_cats`, `controlado_pela_ti`/`bloqueado`, a sonda de hibernação, `ps_ativo`, `bcd_ligado`, `Ambiente` e `Estado`. `Raiz`/`Valor` passaram de `dp-platform/src/windows/registro.rs` para `crates/dp-core/src/windows/registro.rs` e são reexportados.
- `crates/dp-platform/src/windows/otimizacao/`: o `Motor` (backup write-ahead no formato do Python, `estado`, `aplicar`/`desfazer`, `original`, `mudancas`, `restaurar_original`, `listar`, `aplicados`, `aguardando_reinicio`), o backup (`Backup`/`Entrada`/`RegOriginal`/`EnergiaOriginal`) e a trait `Sistema` (`SistemaReal` só no Windows); `SistemaFalso` com registro em memória, comandos encomendados, arquivos em memória e relógio/dormidas injetáveis.
- `crates/dp-platform/src/windows/trabalho.rs`: a trava de **uma operação por vez**, reentrante na mesma thread (os lotes da interface) e exclusiva entre threads.
- **49 testes novos** em relação à etapa 3 (310 no workspace, 0 falhas), reescrevendo os contratos de `test_integridade.py` (backup transacional, corrupção, exclusividade), de `test_otimiza_jogos.py` (hibernação, energia em todos os planos, reinício, `_cmd` com stderr) e da Otimização de `test_escritorio_saude.py` (perfis, PowerShell, PC de empresa).
- fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc`.

**Windows em Rust (etapa 5)** **[conferido — 14/12/2026, Linux e Windows (`windows-latest`); não executado em máquina Windows de uso]**

- `crates/dp-core/src/windows/jogos.rs`: os **23 componentes** como dados (22 instaláveis e o `vulkan` só informe), `por_id`, `pendentes` e as verificações puras — `vc14` (corte 14.40), `dll`, `desinstalador`, `directx` (6 arquivos nas duas pastas), `net35`, `net48` (release 528040), `desktop`, `xna`, `openal`, `webview2`, `vulkan` e `directplay`.
- `crates/dp-core/src/windows/saude.rs`: o `PS_DIAG` copiado do Python, a avaliação pura `avaliar` (Segurança, BIOS só informativa, Integridade, Memória e desempenho, Rede e Ambiente, com `Situacao` `OK`/`ATENÇÃO`/`PROBLEMA`/`INFO`), os **7 reparos** (`dns`, `spooler`, `temp`, `chkdsk`, `sfc`, `dism`, `rede_reset`), `ultima_frase` e `sfc_nao_corrigiu`.
- `crates/dp-platform/src/windows/jogos.rs`: lê o registro, os arquivos (`Sysnative`/`System32`/`SysWOW64`/`Program Files`), a lista de desinstalação, as versões do .NET Desktop e o `DirectPlay` pelo PowerShell, e devolve a lista da tela. `.../saude.rs`: `diagnostico` (PowerShell, 300 s), `executar` (os 7 reparos, com os prazos do Python) e `limpa_temp` (só arquivos com mais de um dia). A trait `Sistema` ganhou `rodar_com`, `ambiente`, `existe`, `subpastas` e `sys32`.
- **27 testes novos** em relação à etapa 4 (337 no workspace, 0 falhas), reescrevendo os contratos de `test_otimiza_jogos.py` (Jogos: `pendentes`, catálogo e fontes oficiais) e da Saúde de `test_escritorio_saude.py` (avaliação completa, PC saudável, dados faltando, reparos, SFC/DISM, `_ultima_frase` e a limpeza de temporários).
- fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc`.


**Windows em Rust (etapa 6)** **[conferido — 14/12/2026, Linux e Windows (`windows-latest`); não executado em máquina Windows de uso]**

- `crates/dp-core/src/windows/inventario.rs`: o `PS_INVENTARIO` copiado byte a byte, `inventario_de_json` e a normalização do Python, inclusive os `null` que o PowerShell devolve.
- `crates/dp-core/src/windows/relatorio.rs`: `DataHora`, `Estado`, `resumo_console`, o mesmo `relatorio_html` do Python, `recomendados`, `avisos_site_fabricante` e `achar_cands`; as `fontes` são gravadas como o objeto do Python (e lidas também no formato antigo).
- `crates/dp-core/src/windows/instalacao.rs`: `RC_OK`/`RC_REBOOT`, `codigos`, `comando_do`, `argv_bruto`, `exe_sistema`, `comando_catalogo`, `PS_WU_INSTALL`/`script_wu`/`ler_resultado_wu`, `conferir_versao` e `assinatura_invalida`.
- `crates/dp-platform/src/windows/`: `hash.rs` (SHA-256 e MD5), `zip.rs` (ZIP seguro sobre `flate2` + `crc32fast`), `download.rs` (`url_download_catalogo`, nome confinado, `baixar_um` com hash e Authenticode), `inventario.rs`, `scan.rs` (sete fontes, ordem, `ultimo_scan.json`, HTML e `ShellExecuteW`), `instalacao.rs` (`argv_seguro`, ponto de restauração, `instalar_um` por fonte e `instalar_lista`), `relogio.rs` (`GetLocalTime`) e o download/assinatura/instalação dos jogos.
- `crates/driverprecision/src/cli.rs`: o `main()` do Python para o Windows (`scan`, `auto`, `baixar`, `instalar`, `--version`, `--help`, confirmação SIM, ponto de restauração e resumo final); `main.rs` escolhe `linux.rs` ou `cli.rs` por `cfg`.
- **49 testes novos** em relação à etapa 5 (386 no workspace, 0 falhas): 89 no `dp-core` (88 de unidade + 1 diferencial), 225 no `dp-platform`, 43 no `driverprecision` e 28 no `dp-priv`.
- fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc`, inclusive `driverprecision --no-default-features`.

**Windows em Rust (etapas 7 e 8)** **[conferido — 14/12/2026, Linux, `windows-latest` e `windows-2022`/`windows-2025`; não executado em máquina Windows de uso]**

- `crates/dp-janela`: a janela é uma só para os dois sistemas. A tela comum (menu, cabeçalho, tabela com caixinhas, botões, "Detalhes" e confirmação) fica em `lib.rs`/`janela.rs`/`tabela.rs`, e o que muda por sistema fica atrás da trait `Plataforma`; o backend Windows tem as cinco páginas (Drivers, Jogos, Otimização, Escritório e Saúde) e o binário sem argumentos abre a janela e reabre elevado pelo UAC (`--sem-elevar`) ([D-31](DECISIONS.md#d-31)).
- `crates/dp-platform/tests/integracao_windows.rs`: a `tests/integracao_windows.py` reescrita em Rust, com os dez grupos (`otimiza`, `jogos`, `links`, `drivers`, `oem`, `pecas`, `nvidia`, `amd`, `sites`, `saude`), `#[ignore]` e `--test-threads=1`.
- `.github/workflows/integracao-rust.yml`: roda a integração em `windows-2022`/`windows-2025`, um grupo por passo, e compila/abre o `.exe` (print do `.exe` como artefato). **Verde nos dois runners no commit `0af1ec2` (run 49399711797)**: dez grupos passando e o smoke vendo a janela (`processos: 1 | janela: DriverPrecision — Seu PC em dia`).
- `.github/workflows/release-windows-rust.yml`: release própria `windows-vX.Y.Z`, só depois do **Rust (Windows)** e da **Integração** verdes no mesmo commit, com `DriverPrecision.exe` + `SHA256SUMS.txt` e notas do CHANGELOG.
- `crates/driverprecision/build.rs` + `driverprecision.exe.manifest`: ícone, versão e manifesto `requireAdministrator` embutidos (só no Windows, com `winres`).

**Infraestrutura** **[conferido — workflows e execuções, até 14/12/2026]**

- Oito workflows: CI (qualidade + testes), Integração em Windows real (Python), Integração em Windows real (Rust), Rust (Linux), Rust (Windows), Release, Release (Linux) e Release (Windows, Rust).
- 30 pull requests abertos/mergeados por merge commit até a etapa 8 (o #24 é o da etapa 2, o #25 da etapa 3, o #26 da etapa 4, o #27 da etapa 5, o #28 da etapa 6, o #29 da etapa 7 e o #30 da etapa 8 do port).
- CI, Integração e Release com sucesso no commit publicado de cada plataforma **[relatado — execuções do workflow]** (`47817a5` para a v1.6.1; `5717420` para a linux-v0.3.0).

## O que está incompleto

Linux:

- **Validação em uso de todas as ações com senha** — instalar, *Atualizar firmware*, aplicar e desfazer os ajustes do sistema (*swappiness*, TRIM agora, TRIM semanal, perfil de energia, cache do apt) e os três reparos da Saúde: nenhuma foi executada de verdade (problema 9). Também não foram executados os `gsettings set` dos três ajustes da sessão (sem senha).
- **A janela nova não foi aberta no Wayland nativo** nem com a tela acesa por uma pessoa: os cliques reais foram em X11 (XWayland), com o monitor apagado (problema 11).
- **Itens que continuam só medindo** (fora de escopo por decisão do mantenedor): programas que abrem com a sessão, cache do usuário (`~/.cache`), revisões antigas de snap, sincronização do relógio, `autoremove`. Perfil de energia deixou de ser só leitura na 0.4.0 e virou ajuste.
- **Os três ajustes da sessão são do GNOME** (`gsettings`): em outro ambiente de área de trabalho aparecem como "não se aplica".
- **Impressão travada não foi reproduzida**: a linha de fila parada do `lpstat` é **[hipótese]** (formato do fonte do CUPS 2.4.11); só a fila liberada foi lida numa impressora de verdade.
- O tamanho do cache DNS não é medido (`resolvectl statistics` pede root): o reparo aparece quando o DNS não resolve e o `systemd-resolved` está ativo.
- O helper aceita `remover`, mas a janela não tem botão para ele (só pelo *Desfazer*).
- A tela *Escritório* do Windows (33 ajustes) não existe no Linux.

Geral:

- Port do Windows para Rust **fechado nas oito etapas** e **publicado como pré-release `windows-v0.4.1`**; falta o teste do mantenedor numa máquina Windows de uso; macOS.
- Validação em uso do Linux pelo mantenedor (a da 0.3.0 aconteceu e rendeu os problemas 10 e 11; a da 0.4.0 ainda não).

## Problemas conhecidos

Ordenados por gravidade. "Estado" diz se a correção já existe.

| nº | Problema | Gravidade | Estado |
|---|---|---|---|
| 10 | **Linux 0.3.0: botões difíceis de clicar na janela.** Relatado pelo mantenedor ao testar a 0.3.0. Causa **[conferido em 11/12/2026]**: rótulos selecionáveis dentro das linhas (ficam com o clique), realce pintado depois do texto, linha de botões que só existia com seleção (a tabela saltava) e redesenho só quando o mouse se mexe. | **Bloqueante** na 0.3.0 para usar o app | **Corrigido na 0.4.0**: janela refeita ([D-24](DECISIONS.md#d-24)); 28 testes da janela e cliques reais em X11 **[conferido]**. Falta a validação em uso (problema 9). Detalhe: [TROUBLESHOOTING](TROUBLESHOOTING.md#linux-v030-botões-difíceis-de-clicar-e-otimização-que-só-verifica). |
| 11 | **Linux 0.3.0: a tela *Otimização* só verificava** — não tinha como marcar e aplicar como no app do Windows. Relatado pelo mantenedor. | **Bloqueante** na 0.3.0 (promessa falsa) | **Corrigido na 0.4.0**: 8 ajustes com caixinha, *Aplicar*, *Desfazer* e *Desfazer tudo* **[conferido — código e testes]**. Falta a validação em uso com a senha (problema 9). |
| 9 | A validação em uso do Linux com a senha **ainda não aconteceu** — nem na 0.2.1, 0.2.2, 0.3.0, nem na 0.4.0. | Média (processo) | Pendente; depende do mantenedor, que só testa quando está tudo finalizado. A 0.4.0 é a versão para esse teste. |
| 1 | **Linux 0.2.1: botões Instalar e Desfazer não funcionavam.** Na 0.2.1, o `driverprecision-priv` mandava ao `apt-get` os verbos em português (`instalar`/`remover`), que o apt recusava com código 100; o *Desfazer* invertia a direção duas vezes e não zerava o registro; `firmware` e `trim` executavam mesmo quando não conseguiam registrar. Reproduzido em 10/12/2026 com ferramentas falsas e com o `apt-get` real em modo simulação. **[conferido]** | **Bloqueante** na 0.2.1 para a ação com senha | **Corrigido na 0.2.2.** Verificada por testes de unidade com executor falso e pela reprodução com ferramentas falsas e com o `apt-get` real em simulação **[conferido]**; falta a validação em uso (problema 9). Detalhe: [TROUBLESHOOTING](TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam). |
| 2 | A dica de swappiness dizia que "o app pode aplicar por você, pedindo a senha"; não existia essa ação. **[conferido — saída de `otimiza` e lista do helper, na 0.2.2]** | Média (promessa falsa) | **Corrigido na 0.3.0** (botão do item) e **refeito na 0.4.0** (linha *Swappiness 10* da tela *Otimização*, com *Aplicar* e *Desfazer*) **[conferido — código e testes]**. Falta a validação em uso (problema 9). |
| 3 | O CI do Linux **não cobria o caminho feliz** do helper privilegiado: testava só a recusa de injeção. É por isso que o problema 1 passou. **[conferido — `rust.yml`]** | Média (causa do nº 1) | **Corrigido na 0.2.2.** O `cargo test` do CI roda os testes de unidade do helper, que executam o caminho feliz com um executor falso (43 na 0.4.0). O CI continua sem executar o `pkexec`. |
| 4 | Texto das releases Linux desatualizado: as notas de `linux-v0.2.0` e `linux-v0.2.1` dizem "prévia … somente leitura"; o título da `linux-v0.2.1` saiu como "DriverPrecision linux-v0.2.1 (Linux)"; as notas da v1.6.1 apontam para a `linux-v0.2.0`. **[conferido — texto das releases e do workflow]** | Baixa | **Corrigido no workflow da 0.2.2 em diante**: título e texto-modelo novos, e a seção "O que mudou nesta versão" sai das linhas `(vX.Y.Z)` do `CHANGELOG.md`. Na `linux-v0.2.2` o título saiu sem o número; foi corrigido à mão e no workflow (PR #15). As releases 0.2.0 e 0.2.1 continuam com o texto antigo; editá-las é decisão do mantenedor. O texto-modelo da 0.4.0 descreve os 8 ajustes, mas as notas da `linux-v0.4.0` saíram com o texto de uso do apt no lugar de uma palavra entre crases (crase não escapada no heredoc do workflow); corrigidas à mão na release e no workflow (PR #21). |
| 5 | `linux/pacote/driverprecision.desktop` se descrevia como "somente leitura". **[conferido]** | Baixa | **Corrigido na 0.2.2**; a descrição nova está no `.deb` **[conferido]**. |
| 6 | O badge de versão do `README` mostra a release mais recente do repositório, que hoje é a do Linux, numa página que fala principalmente do Windows. **[conferido — decisões de release]** | Baixa | Aceito por enquanto (decisão de releases Linux separadas: [D-15](DECISIONS.md#d-15)). |
| 7 | O `main` **não tem proteção de branch nem ruleset**: o fluxo "PR + CI verde" depende de disciplina, não é imposto pelo GitHub. **[conferido — configuração do repositório]** | Baixa | Recomendação: ativar proteção exigindo o CI. Decisão do mantenedor. |
| 8 | Artefatos de build (`linux/target/`) entraram num commit e foram removidos do índice no PR #4, mas **os objetos continuam no histórico**. **[relatado — PR #3 e #4; presença no histórico conferida]** | Baixa | Reescrever histórico só com autorização do mantenedor. |
| 12 | **Mudança sem compatibilidade na linha de comando:** `driverprecision otimiza --json` da 0.4.0 devolve `{"ajustes": [...8...], "informacoes": {...}}`; até a 0.3.0 devolvia `{"resultados": [...7...]}`. | Baixa (ninguém além do CI é conhecido por ler esse JSON) | Aceito: o CI já foi ajustado e o formato novo é o da tela. |
| 13 | A documentação dizia que o Windows tem **30 ajustes de Otimização e 30 de Escritório**; o código da v1.6.1 tem **34 e 33** (52 no catálogo). Os documentos repetiam o número do CHANGELOG da v1.4.0, mas na própria v1.4.0 o código já tinha 33 + 33 (categoria *Tampa, botões e tela*); a v1.4.2 chegou a 34 + 34 e a v1.4.5 retirou a *Proteção do sistema* da tela *Escritório*. **[conferido em 11/12/2026, executando `do_perfil` no código das tags v1.1.0 (18 ajustes), v1.2.0 (30), v1.4.0, v1.4.2, v1.4.4 e v1.6.1]** | Baixa | **Corrigido em 11/12/2026** em `PROJECT_STATUS.md` e `AI_HANDOFF.md`. O `CHANGELOG.md` não muda: cada versão registra o que valia na época. |

## Testes executados

Tudo abaixo foi **executado em 11/12/2026**, em Ubuntu 24.04.5 LTS, kernel 7.0.0-44-generic, Python 3.12.3, cargo 1.100.1, no ramo `linux-04-janela` (código da 0.4.0). **[conferido]**

| Verificação | Resultado |
|---|---|
| Python: `python3 -X utf8 -m unittest discover -s tests` | **129 testes, OK** (o Python não mudou em 11/12/2026) |
| Tamanho do app do Windows, contado no código da v1.6.1 (`tests/winreg_falso.py`, `do_perfil`, `COMPONENTES`, `REPAROS`) | **52 ajustes no catálogo**: 34 na tela *Otimização* (31 recomendados) e 33 na *Escritório* (28 recomendados), 16 nas duas telas, 1 fora das telas (`restauracao`); por tipo: 34 de registro, 5 por PowerShell, 4 de plano de energia, 3 dos dois planos, 1 de plano, 1 de `bcdedit`, 1 de MSI, 1 de Nagle, 1 de hibernação, 1 de placa de rede. **23 componentes de Jogos** (22 instaláveis) e **7 reparos** na Saúde |
| Rust: `cargo test --workspace` sem a janela (`--no-default-features`) | **105 testes, 0 falhas** (`dp-core` 9, `dp-platform` 53, `dp-priv` 43) |
| Rust: `cargo test --workspace` com a janela (feature `gui`) | **133 testes, 0 falhas** (os 105 + 28 da janela, desenhada num `egui::Context` de teste, sem abrir janela) |
| `cargo fmt --all --check` | sem diferença |
| `cargo clippy --workspace --all-targets -- -D warnings` | sem aviso, com e sem a feature `gui` |
| `cargo build -p driverprecision --no-default-features` | compila (só a linha de comando) |
| Helper `dp-priv`: testes de unidade com executor falso | **43 testes, OK** — os 32 de antes e, novos: TRIM semanal (desligado → liga, registra e o desfazer desliga; já ligado nada faz; parado só inicia; recusado ou sem o agendador não fica no registro), perfil de energia (guarda o anterior, o desfazer devolve; o primeiro anterior é o que vale; etapa que falha continua no registro; perfil desconhecido recusa), `lote` (roda na ordem, uma falha não para as outras; mal formado não roda nada), `desfazer` filtrado (só o pedido, na ordem inversa; etapa que falha mantém a própria e as outras; ação sem reverso recusada) |
| `linux/ferramentas/reproducao_dp_priv.sh` | **`CONFERÊNCIA OK`: os 78 itens do passo 13 batem com o esperado** — os 42 da 0.3.0 e os passos novos 9g a 9p (TRIM semanal, perfil de energia, lote e desfazer só do pedido) com `systemctl` e `powerprofilesctl` falsos; inclui os passos com o `apt-get` real em modo simulação |
| Janela do Linux (binário da 0.4.0, aberta em X11/XWayland) | **cliques de verdade (XTest), conferidos pelo log do binário**: menu das 4 páginas; *Marcar todos* (8) / *Desmarcar todos* (0) / *Marcar recomendados* (2); clique na linha desmarca e seleciona; *Desfazer*, *Desfazer tudo*, *Aplicar* e o reparo de DNS abrem a confirmação com as etapas certas; *Cancelar* fecha sem fazer nada; *Detalhes* abre e fecha; *Verificar de novo* relê; *Atualizar firmware* desabilitado sem firmware pendente. **Nenhum *Continuar* foi clicado.** O monitor estava apagado (DPMS off) |
| Testes da janela sem abrir janela (`cargo test --features gui -p driverprecision`) | **28 testes, OK** — menu, caixinhas, barra de seleção, botões da base, diálogo de confirmação (só *Continuar* executa; senha cancelada ou recusada não tenta o resto), área de Reparos, janela *Detalhes*, as oito linhas cabendo na janela mínima 960×690 |
| `driverprecision saude --json` / `otimiza --json` (0.4.0) | **17 resultados e 8 ajustes + 3 informações**; nesta máquina: swappiness 60 (○ Padrão), TRIM agora ● (último há 4 dias), TRIM semanal ●, perfil ● (desempenho), os três da sessão ●, cache do apt 132 MB (○ Padrão); 1 atenção em Saúde (erros do boot, `iwlwifi`). Leitura apenas |
| `linux/pacote.sh` com a 0.4.0 (montagem local, sem instalar) | `driverprecision_0.4.0-1_amd64.deb`, `Version: 0.4.0-1`; dois binários, `.desktop`, ícones e a política do polkit; depende de `libc6 (>= 2.39)`, `libgcc-s1`, `libx11-6`, `libxcb1`, `libxkbcommon0`, `libxkbcommon-x11-0`, `libwayland-client0`, `libfontconfig1`, `polkitd` e `procps` |
| Workspace do Cargo na raiz do repositório (PR #23, mesma data, repetido no lugar novo) | `cargo fmt --check` sem diferença; clippy sem aviso; **133 testes, 0 falhas**; `cargo build --release` + `linux/pacote.sh` chamado da raiz → `driverprecision_0.4.0-1_amd64.deb` com os 8 arquivos; build só da linha de comando; as 4 páginas no binário de release e o `--json` com as mesmas contagens; injeção no helper recusada; `reproducao_dp_priv.sh` com `CONFERÊNCIA OK`. Com a toolchain isolada: `cargo check -p dp-core --target x86_64-pc-windows-msvc` compila; `-p dp-platform` não (`libc::statvfs`). **[conferido]** |

**Etapa 2 do port do Windows (14/12/2026, ramo `rust-base-windows`)** **[conferido]**

| Verificação | Resultado |
|---|---|
| `cargo test` (workspace com a janela) | **198 testes, 0 falhas**: `dp-core` 13, `dp-platform` 114, `dp-priv` 43 e 28 da janela |
| `cargo test --no-default-features` (sem a janela) | **170 testes, 0 falhas** |
| `cargo fmt --all -- --check` e `cargo clippy --all-targets -- -D warnings` | sem diferença e sem aviso |
| Clippy/check cruzado `x86_64-pc-windows-msvc` de `dp-core`/`dp-platform` | limpo (`RUSTUP_HOME=/tmp/opencode/rustup`, `CARGO_TARGET_DIR=/tmp/opencode/target-windows`); sem link, não precisa do MSVC instalado |
| Vetores diferenciais contra o Python 3.12.3 | **54.618 iguais, 0 diferenças**: 3.945 de `urllib.parse`/`url_valida`, 31.500 de fuzz de URL, 15.000 de `fnmatch`, 4.173 de proxy/registro/`_parse_proxy` |
| Python do Windows intocado | `git diff --stat v1.6.1 -- '*.py' tests` vazio |
| CI `Rust (Windows)` | **verde em 14/12/2026, 59 s**: fmt, clippy e os testes de `dp-core`/`dp-platform` no `windows-latest` do PR #24 |

**Etapa 3 do port do Windows (14/12/2026, ramo `rust-drivers-core`)** **[conferido]**

| Verificação | Resultado |
|---|---|
| `cargo test --workspace` | **261 testes, 0 falhas**: `dp-core` 45 (44 de unidade + 1 diferencial), `dp-platform` 145, `dp-priv` 43 e 28 da janela |
| `cargo fmt --all -- --check` e `cargo clippy -p dp-core -p dp-platform --all-targets -- -D warnings` | sem diferença e sem aviso no Linux |
| Clippy cruzado `x86_64-pc-windows-msvc` de `dp-core`/`dp-platform` | limpo (`RUSTUP_HOME=/tmp/opencode/rustup`, `CARGO_TARGET_DIR=/tmp/opencode/target-windows`) |
| Vetores diferenciais contra o Python 3.12.3 | **2.214 do núcleo iguais** (1.142 versões, 300 especificidade de pacote, 200 `avaliar` inteiro, 155 classe, 120 fabricante, 78 estabilidade, 80 SKU AMD, 75 especificidade, 16 de links e os de `nv_norm`/`nv_produto`/séries/produtos) e **908 das fontes** (400 `id_match`, 500 `_alvo_catalogo`, 4 busca e 4 detalhe do Catálogo), 0 diferenças; os 6 cenários de fonte dão a mesma mensagem e os mesmos candidatos do Python |
| Python do Windows intocado | `git diff --stat v1.6.1 -- '*.py' tests` vazio |
| CI `Rust (Windows)` | verde no PR da etapa 3 (fmt, clippy e testes no `windows-latest`) |

**Etapa 4 do port do Windows (14/12/2026, ramo `rust-otimizacao`)** **[conferido]**

| Verificação | Resultado |
|---|---|
| `cargo test --workspace` | **310 testes, 0 falhas**: `dp-core` 54 (53 de unidade + 1 diferencial), `dp-platform` 184, `dp-priv` 43 e 28 da janela |
| `cargo fmt --all -- --check` e `cargo clippy -p dp-core -p dp-platform --all-targets -- -D warnings` | sem diferença e sem aviso no Linux |
| Clippy cruzado `x86_64-pc-windows-msvc` de `dp-core`/`dp-platform` | limpo (`RUSTUP_HOME=/tmp/opencode/rustup`, `CARGO_TARGET_DIR=/tmp/opencode/target-windows`) |
| Contratos do Python reescritos | catálogo dos 52 ajustes, perfis, hibernação, energia, boot, reinício, backup write-ahead, corrupção e exclusividade, com o `SistemaFalso` |
| Python do Windows intocado | `git diff --stat v1.6.1 -- '*.py' tests` vazio |
| CI `Rust (Windows)` | verde no PR da etapa 4 (fmt, clippy e testes no `windows-latest`) |

**Etapa 5 do port do Windows (14/12/2026, ramo `rust-jogos-saude`)** **[conferido]**

| Verificação | Resultado |
|---|---|
| `cargo test --workspace` | **337 testes, 0 falhas**: `dp-core` 69 (68 de unidade + 1 diferencial), `dp-platform` 196, `dp-priv` 43 e 28 da janela |
| `cargo fmt --all -- --check` e `cargo clippy -p dp-core -p dp-platform --all-targets -- -D warnings` | sem diferença e sem aviso no Linux |
| Clippy cruzado `x86_64-pc-windows-msvc` de `dp-core`/`dp-platform` | limpo (`RUSTUP_HOME=/tmp/opencode/rustup`, `CARGO_TARGET_DIR=/tmp/opencode/target-windows`) |
| Contratos do Python reescritos | Jogos (`pendentes`, catálogo, fontes oficiais, `vc14`, `directx`, .NET, WebView2, Vulkan, DirectPlay) e Saúde (avaliação, PC saudável, dados faltando, SFC/DISM, `_ultima_frase`, limpeza de temporários, exclusividade do reparo), com o `SistemaFalso` |
| Python do Windows intocado | `git diff --stat v1.6.1 -- '*.py' tests` vazio |
| CI `Rust (Windows)` | verde no PR da etapa 5 (fmt, clippy e testes no `windows-latest`) |

**Etapa 7 do port do Windows (14/12/2026, ramo `rust-janela-windows`)** **[conferido]**

| Verificação | Resultado |
|---|---|
| `cargo test --workspace` | **400 testes, 0 falhas**: `dp-core` 90 (89 de unidade + 1 diferencial), `dp-platform` 225, `dp-janela` 41 (28 da tela comuns ao Linux + 13 puros do backend Windows), `dp-priv` 43 e 1 do manifesto do `.exe` (XML bem formado) |
| `cargo fmt --all -- --check` e `cargo clippy --workspace --all-targets -- -D warnings` | sem diferença e sem aviso no Linux |
| Clippy/check cruzado `x86_64-pc-windows-msvc` | limpo em `dp-janela` e `driverprecision` **com as features padrão (a janela)** e em `driverprecision --no-default-features` (o CLI) (`RUSTUP_HOME=/tmp/opencode/rustup`, `CARGO_TARGET_DIR=/tmp/opencode/target-windows`) |
| Testes puros do backend Windows | `windows/dados.rs` (o que fica marcado, contagem, "Desfazer tudo", pedidos e extras) e `windows/paginas.rs` (origem do driver, colunas/linhas, ordem da Saúde e botões) rodam no Linux e no Windows |
| Testes da tela | os 28 da janela comum continuam rodando no Linux (menu, caixinhas, confirmação, "Detalhes" e o tamanho mínimo 960×690) |
| Python do Windows intocado | `git diff --stat v1.6.1 -- '*.py' tests` vazio |
| CI `Rust (Windows)` | passou a compilar e testar o binário com as features padrão (a janela) e a manter o clippy/teste do CLI com `--no-default-features` |

**Etapa 8 do port do Windows (14/12/2026, ramo `rust-integracao-windows`, PR #30)** **[conferido]**

| Verificação | Resultado |
|---|---|
| `cargo test --workspace` | **400 testes, 0 falhas** (o teste de integração é `#[ignore]` e não entra na contagem) |
| `cargo fmt --all -- --check` e `cargo clippy --workspace --all-targets -- -D warnings` | sem diferença e sem aviso no Linux |
| Clippy/check cruzado `x86_64-pc-windows-msvc` | limpo em `dp-core`/`dp-platform`/`dp-janela`/`driverprecision`, inclusive `driverprecision --no-default-features` |
| Python do Windows intocado | `git diff --stat v1.6.1 -- '*.py' tests` vazio |
| Teste de integração | `crates/dp-platform/tests/integracao_windows.rs`, com os 10 grupos do Python, `#![cfg(windows)]`, `#[ignore]` e `--test-threads=1`; compila e passa no clippy cruzado |
| Workflows novos | `integracao-rust.yml` (matriz 2022/2025, um grupo por passo, smoke do `.exe` e artefato dos prints) e `release-windows-rust.yml` (tag `windows-v*`, portão no mesmo commit, `DriverPrecision.exe` + `SHA256SUMS.txt`, notas do CHANGELOG, pré-release) |
| Recursos do `.exe` | `build.rs` + `winres` (só no Windows): ícone, versão e manifesto `requireAdministrator`, Windows 10/11 e caminhos longos (o DPI por monitor é ligado pelo `winit`); subsistema GUI, sem console (o CLI continua console) |

**Não executado** (não contar como validado):

- `ruff`, `mypy`, `bandit`, `pip-audit` e cobertura — não estão instalados na máquina do teste; só rodaram no CI.
- A integração em Windows real (a `tests/integracao_windows.py` e o `crates/dp-platform/tests/integracao_windows.rs`), o `scan` e a janela do Windows só existem no GitHub Actions. A do Rust **já rodou** no PR #30 (run 49399711797, verde nos dois runners, janela aberta; ver [D-32](DECISIONS.md#d-32)), mas nunca num PC do mantenedor.
- A release `windows-v0.4.0` foi **retirada** (a tag continua em `17f153a`): as duas primeiras execuções do workflow falharam por `$t:` inválido no PowerShell (PRs #31 e #32) e, quando publicou, o `.exe` abria uma janela de console. A `windows-v0.4.1` (run 49534442723) corrige o subsistema GUI e é a release publicada; `SHA256SUMS.txt` conferido no download.
- **Qualquer ação com senha no Linux:** instalar, *Atualizar firmware*, *Aplicar* e *Desfazer* dos ajustes do sistema (swappiness, TRIM agora, TRIM semanal, perfil de energia, cache do apt) e os três reparos da Saúde. Também os `gsettings set` dos ajustes da sessão e `fwupdmgr update`.
- A janela nova no Wayland nativo, e com a tela acesa sendo usada por uma pessoa.
- Instalar o `.deb` da 0.4.0 numa máquina (o da 0.3.0 está instalado na do mantenedor); só a montagem local foi conferida.
- O CI do PR #21 (correção só de texto do workflow e da documentação) — rodou ao abrir o pull request.
- **Nada do Rust em máquina Windows de uso** (as etapas 2 a 8 foram compiladas de forma cruzada no Linux e os testes rodaram no `windows-latest` do GitHub Actions, não nesta máquina nem num PC do mantenedor). Em especial, a **janela do Windows** nunca foi aberta num Windows de verdade: os cliques e o desenho foram exercitados só pelos testes da tela comum, no Linux.
- **Os comandos reais dos ajustes** (`powercfg`, `bcdedit`, `manage-bde`, PowerShell e o registro do Windows): a etapa 4 foi exercitada só com o `SistemaFalso`. O backup e o formato JSON foram conferidos contra o Python 3.12.3, mas nenhum ajuste foi aplicado de verdade.
- **Os componentes de jogos e os reparos da Saúde no Windows real**: a etapa 5 foi exercitada só com o `SistemaFalso`; o PowerShell do `PS_DIAG`/`DirectPlay`, `ipconfig`, `netsh`, `chkdsk`, `sfc`, `DISM` e a limpeza de `%TEMP%` nunca rodaram nesta máquina. A etapa 6 acrescentou o download/instalação, mas também só com `AcessoFalso`/`SistemaFalso`: nenhum componente ou driver foi baixado ou instalado de verdade, e `expand.exe`, `pnputil`, `msiexec` e o transporte HTTP real nunca rodaram aqui.
- **As sete fontes contra os sites reais**: a etapa 3 foi exercitada só com respostas e XML sintéticos (`AcessoFalso`); nenhuma chamada de rede a Lenovo, Dell, HP, NVIDIA, AMD, Windows Update ou Catálogo foi feita nesta máquina.
- **O UAC e o `ShellExecuteW` do Windows** (reabrir elevado, abrir o relatório e o site da AMD): implementados na etapa 7, nunca chamados num Windows real. **A janela do Windows** também não foi aberta: a tela comum tem testes no Linux, mas o backend do Windows (leituras, `NaoLido`, extras, etapas) só compilou de forma cruzada.
- Os testes diferenciais de proxy usam um `winreg` falso executando o fonte real do Python 3.12.3; nenhuma chamada ao registro do Windows de verdade.

## Repositório

- A tag `linux-v0.3.0` aponta para `5717420` (PR #19); a 0.4.0 entrou pelo PR #20 (merge `38f6f20`) e a tag `linux-v0.4.0` foi criada pela execução de release nesse commit **[conferido]**. 21 tags (`v1.0.0`…`v1.6.1`, `linux-v0.2.0`…`linux-v0.4.0`); 27 pull requests, todos mergeados (o #21 corrigiu as crases do workflow de release, o #22 registrou a decisão do port e a contagem dos ajustes, o #23 levou o workspace do Cargo à raiz, o #24 fez a etapa 2 do port, o #25 a etapa 3, o #26 a etapa 4 e o #27 a etapa 5). **[conferido em 14/12/2026 com `gh pr list`]**
- Branches remotas: 21, entre elas a `linux` (versão antiga em Python/Tkinter, não mesclada — [D-09](DECISIONS.md#d-09)) e a `rust-base-windows` (etapa 2, mergeada no #24); a `rust-drivers-core` (etapa 3), a `rust-otimizacao` (etapa 4) e a `rust-jogos-saude` (etapa 5) podem ser apagadas depois do merge, se o mantenedor quiser. **[conferido]**
- Sem stash, submódulo ou worktree em uso. **[conferido]**

## Próximos objetivos

Na ordem combinada com o mantenedor **[relatado]**:

1. ~~Corrigir o helper privilegiado do Linux e publicar a `linux-v0.2.2`.~~ **Feito em 10/12/2026** (PR #14).
2. ~~Fechar o que falta no Linux (0.3.0)~~ — **feito em 11/12/2026** (PR #16 a #19): SMART real, reparos da Saúde, ações novas no helper.
3. ~~Refazer a janela no modelo do Windows (0.4.0), depois do teste do mantenedor com a 0.3.0.~~ **Código pronto em 11/12/2026** ([D-24](DECISIONS.md#d-24)).
4. **Validar o Linux 0.4.0 em uso**: o mantenedor testou a janela e aprovou (11/12/2026) **[relatado]**. Continuam sem relato as ações com senha — instalar um componente, *Atualizar firmware*, aplicar e desfazer os 8 ajustes da Otimização e os três reparos da Saúde — e a janela no Wayland nativo. O mantenedor só testa quando está tudo finalizado.
5. **Port do Windows para Rust**, autorizado pelo mantenedor em 11/12/2026 ([D-25](DECISIONS.md#d-25)): mesmo comportamento do app Python v1.6.1; `tests/test_integridade.py` é a especificação ([D-18](DECISIONS.md#d-18)). Em etapas, cada uma num pull request com CI verde:
   1. ~~Um workspace só, na raiz do repositório: `linux/crates/` passa a ser `crates/` (só mudança de caminho; o `.deb` do Linux continua montado por `linux/pacote.sh`).~~ **Feito em 11/12/2026** (PR #23): `Cargo.toml`, `Cargo.lock` e `crates/` na raiz; no código mudaram só o caminho da logo embutida (`include_bytes!`) e um comentário; os workflows do Rust rodam o cargo na raiz e a versão publicada é lida pelo nome do pacote `driverprecision`.
   2. ~~Base do Windows em `dp-platform`, atrás de traits (registro, comandos sem shell, arquivos atômicos, HTTP restrito), com implementação falsa para os testes — e o CI do Rust rodando também no Windows.~~ **Feito em 14/12/2026** (PR #24): `crates/dp-platform/src/windows/` com `Registro`, `Comandos`, `Arquivos` e `Transporte` (falsos em `falso.rs`), texto do Python, `urllib.parse`, `fnmatch` e proxy/HTTP; `serde` ficou só no alvo Linux e `libc::statvfs` também; clippy cruzado para `x86_64-pc-windows-msvc` limpo; CI `Rust (Windows)` verde no `windows-latest` ([D-26](DECISIONS.md#d-26)). **Não testado em máquina Windows de uso.**
   3. ~~Regras dos drivers em `dp-core` (Hardware ID, versões, classificação, fontes Lenovo, Dell, HP, NVIDIA, AMD, Windows Update e Catálogo da Microsoft), com os testes de `test_core`, `test_nvidia` e `test_amd` reescritos.~~ **Feito em 14/12/2026** (PR #25): `crates/dp-core/src/windows/drivers.rs` e as sete fontes em `crates/dp-platform/src/windows/fontes/` atrás da trait `Acesso`, com 2.214 + 908 vetores diferenciais e 6 cenários completos de fonte iguais ao Python 3.12.3 ([D-27](DECISIONS.md#d-27)). **Não testado contra os sites reais nem em máquina Windows de uso.**
   4. ~~Os 52 ajustes (catálogo e motor com backup transacional, bloqueio em PC de empresa, uma operação por vez), com os contratos de `test_integridade.py`, `test_otimiza_jogos.py` e `test_escritorio_saude.py` reescritos.~~ **Feito em 14/12/2026** (PR #26): catálogo e regras puras em `crates/dp-core/src/windows/otimizacao/`, motor com backup write-ahead e a trava de operação em `crates/dp-platform/src/windows/`, com 49 testes novos ([D-28](DECISIONS.md#d-28)). **Não testado em máquina Windows de uso nem com os comandos reais.**
   5. ~~Jogos (23 componentes) e Saúde do PC (diagnóstico, avaliação e 7 reparos).~~ **Feito em 14/12/2026** (PR #27): catálogo e verificações puras de Jogos no `dp-core`, avaliação, reparos e leitura da máquina no `dp-core`/`dp-platform`, atrás da trait `Sistema` ([D-29](DECISIONS.md#d-29)). **Não testado em máquina Windows de uso nem com o PowerShell/programas de reparo reais.**
   6. ~~Download (hash e assinatura), instalação, relatório e a linha de comando `scan`, `auto`, `baixar` e `instalar`.~~ **Feito em 14/12/2026** (PR #28): `hash.rs`, `zip.rs`, `download.rs`, `inventario.rs`, `scan.rs`, `instalacao.rs` e `relogio.rs` no `dp-platform`, as regras puras no `dp-core` e o CLI do Windows em `crates/driverprecision/src/cli.rs`; o CI `Rust (Windows)` passou a rodar o clippy e os testes do CLI ([D-30](DECISIONS.md#d-30)). **Não testado em máquina Windows de uso, com a rede real nem com `expand.exe`/PowerShell/`pnputil`/`msiexec` reais.**
   7. ~~A janela: a da 0.4.0 do Linux vira biblioteca comum e passa a ter as cinco páginas do Windows.~~ **Feito em 14/12/2026** (PR #29): a janela saiu de `crates/driverprecision/src/gui/` e virou a crate `crates/dp-janela`, com o backend Linux preservado e o backend Windows (as cinco páginas, leituras, extra do relatório/site, UAC e execução dos pedidos) atrás da trait `Plataforma`; o CI `Rust (Windows)` passou a compilar e testar o binário com a janela ([D-31](DECISIONS.md#d-31)). **Não testado em máquina Windows de uso nem no Wayland nativo.**
   8. ~~Integração em Windows real no GitHub Actions (a `tests/integracao_windows.py` reescrita em Rust) e publicação do `.exe`.~~ **Feito em 14/12/2026** (PR #30): `crates/dp-platform/tests/integracao_windows.rs`, o workflow **Integração em Windows real (Rust)** (2022/2025, um grupo por passo, smoke do `.exe` e artefato dos prints), o workflow **Release (Windows, Rust)** (release `windows-vX.Y.Z` com portão no CI, `DriverPrecision.exe` + `SHA256SUMS.txt`, notas do CHANGELOG, pré-release) e o `.exe` com ícone/versão/manifesto `requireAdministrator` (`build.rs` + `winres`, só no Windows) ([D-32](DECISIONS.md#d-32)). **Falta publicar a `windows-v0.4.0` (tag depois do merge) e o teste do mantenedor numa máquina Windows de uso.**
6. macOS.

Recomendações e decisões que dependem do mantenedor: ativar a proteção do `main` (problema 7); corrigir o texto das releases já publicadas (problema 4); decidir se o badge de versão deve apontar só para releases do Windows (problema 6); **decidido em 14/12/2026**: o port em Rust usa a tag própria `windows-vX.Y.Z` e a release do Python continua sendo `vX.Y.Z` ([D-32](DECISIONS.md#d-32)); o que acontece com a versão em Python depois da validação em uso continua aberto ([D-25](DECISIONS.md#d-25)).
