# Changelog

Formato baseado em [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/). Versões seguem [SemVer](https://semver.org/lang/pt-BR/).

## [Não lançado]

> **Nota (11/12/2026):** as entradas de **Linux** desta seção já foram publicadas — a `linux-v0.2.0` e a `linux-v0.2.1` em 08/12/2026, a `linux-v0.2.2` em 10/12/2026 e a `linux-v0.3.0` e a `linux-v0.4.0` em 11/12/2026. A numeração do Linux (`0.x`) é independente da do Windows, e por isso as entradas continuam aqui. A menção a "(prévia)" deixou de valer: a release Linux não é mais criada como prévia.

### Corrigido
- **Linux — botões difíceis de clicar na janela (v0.4.0)**: relatado pelo mantenedor ao testar a 0.3.0. Causa **[conferido em 11/12/2026]**: dentro das linhas da tabela e dos itens do menu os textos eram rótulos selecionáveis — widgets que ficam com o clique no meio do texto e tiram o clique da linha —, o realce da linha era pintado depois do texto, a linha de botões só existia quando havia algo selecionado (a tabela saltava de lugar) e a tela só era redesenhada quando o mouse se mexia (um clique parecia ignorado até o mouse andar). A janela foi refeita: os rótulos não são mais selecionáveis, linhas, categorias e itens do menu são um retângulo clicável com o texto pintado por cima (clique vale para a linha inteira), o fundo é pintado antes do texto, cada faixa tem altura fixa, os botões ficam sempre no mesmo lugar (desabilitados quando não cabe usar) e a tela é redesenhada sempre que o estado muda.
- **Linux — a dica de swappiness prometia uma ação que não existia (v0.3.0)**: o item de *Troca de memória* dizia que "o app pode aplicar por você, pedindo a senha", mas nem a janela nem o helper tinham essa ação. Agora o botão existe (ver *Adicionado*) e o texto diz o que ele faz e que dá para desfazer. A mensagem de resultado da janela também deixou de dizer "Ação concluído"/"Ação cancelado por você" sem dizer qual ação: passa a ser "✔ cache do apt limpo.", "⚠ Ação falhou (código N): …" e assim por diante.
- **Linux — SMART de verdade, sem senha (v0.3.0)**: o item *Saúde do disco (SMART)* só dizia se o `smartctl` estava instalado. Agora ele lê a saúde dos discos pelo serviço do sistema udisks2 (D-Bus), sem root e sem senha: disco que se declara falhando (SATA) ou com aviso crítico (NVMe) vira **Atenção**; disco a 70 °C ou mais vira **Aviso**; o detalhe mostra o modelo, a temperatura, as horas ligado e a idade da medição. Medição com mais de 15 minutos: o app pede a atualização ao udisks2 e relê; se o pedido é recusado, mostra a medição que existe, dizendo a idade. Sem udisks2 ou sem disco que informe saúde (pendrives, caixas USB) é **não se aplica**, nunca OK. Número de série não aparece. Detalhes em D-22, no `DECISIONS.md`.
- **Linux (release)**: o título da release `linux-vX.Y.Z` saía sem o número da versão quando o workflow era disparado pelo `main`; o número agora vem da própria tag (observado na `linux-v0.2.2`, cujo título foi corrigido à mão).
- **Linux**: os botões **Instalar** e **Desfazer** da janela não funcionavam. O helper privilegiado (`driverprecision-priv`) mandava ao `apt-get` os verbos em português (`instalar`/`remover`), que o apt recusa; o *Desfazer* invertia a direção duas vezes — repetiria a instalação em vez de remover — e não zerava o registro, então um segundo *Desfazer* repetia o plano; e `firmware`/`trim` executavam mesmo sem conseguir registrar a ação. Agora o helper chama `install`/`remove`; o *Desfazer* reverte uma única vez, tira do registro o que desfez e deixa nele só a etapa que falhou (a próxima tentativa repete só ela); **sem registro, nenhuma ação é executada**, inclusive firmware e TRIM; a ação que o programa recusou (pacote inexistente, sem rede…) sai do registro, para o *Desfazer* não ficar tentando reverter o que nunca foi feito; e o campo `quando` do registro saiu de `epoca:<segundos>` para data e hora locais (ISO 8601). O caminho feliz do helper passou a ter testes de unidade com um executor falso (13 no crate, 49 no workspace), que rodam no CI; a reprodução com ferramentas falsas e com o `apt-get` real em simulação passou a bater com o esperado, e o script de reprodução passou a conferir os resultados sozinho, saindo com erro se algum passo divergir (v0.2.2).
- **Linux**: itens do menu lateral (Drivers e firmware, Jogos, Otimização) não eram clicáveis — o widget foi criado com `Sense::hover()` da época em que eram itens decorativos ("Em breve"), e widget sem `Sense::click()` nunca recebe clique. Corrigido para `Sense::click()` (v0.2.1).

### Adicionado
- **Windows em Rust — a janela (etapa 7 do port, 14/12/2026)**: a janela da 0.4.0 do Linux saiu do binário e virou a crate comum **`crates/dp-janela`**, agora com as **cinco páginas do Windows** (Drivers, Jogos, Otimização, Escritório e Saúde) e o backend do Windows atrás da trait `Plataforma`: `windows/dados.rs` (o que fica marcado, o que os botões contam e o que cada pedido cobre, sem I/O), `windows/paginas.rs` (menu, cabeçalho, colunas, linhas e log de "Detalhes" copiados do app do Windows, inclusive a origem do driver e a ordem de gravidade da Saúde) e `windows/{etapas,threads}.rs` + `PlataformaWindows` (o `scan` com log em "Detalhes", `verificar` dos Jogos, motor da Otimização, diagnóstico da Saúde, ponto de restauração, download e instalação), com o `SistemaLog` levando o log da operação para a janela e as ações na mesma trava de uma operação por vez. Sem argumentos, o binário do Windows passa a abrir a janela e a reabrir elevado pelo UAC (`--sem-elevar`), como o `_elevar_se_preciso`/`run_gui` do Python; saída em `%LOCALAPPDATA%\DriverPrecision\saida` mesmo elevado. `dp-janela` usa `Leitura.dados` (tipo neutro) para `contagem`/`pedido`, `Leitura.recomendados` separado de `pre_marcados` (a Otimização do Windows abre sem nada marcado e "Marcar recomendados" marca risco baixo/médio, PADRÃO/PARCIAL e recomendado) e `Plataforma::extras` dinâmico (o "Ver relatório completo" e o "Abrir site da AMD" só depois da leitura); **a janela é a única dona da tela** — `crates/driverprecision/src/gui/` foi removido e o Linux passou a abrir `dp_janela::abrir(Plataforma Linux)`. `ShellExecuteW` ganhou `abrir_url` (o `webbrowser.open` do Python) e `reabrir_como_admin`. O CI **Rust (Windows)** passou a compilar e testar o binário com as features padrão (a janela) e a manter o CLI sem ela. **399 testes no workspace** (0 falhas: `dp-core` 90, `dp-platform` 225, `dp-janela` 41 e `dp-priv` 43), fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc` ([D-31](DECISIONS.md#d-31)); o Python v1.6.1 segue intocado. **Não testado em máquina Windows de uso** (janela, UAC, `ShellExecuteW`, leituras, instalação e reparos reais) nem a janela no Wayland nativo. Desvios conscientes: a página Drivers relê (novo `scan`) ao terminar uma instalação, em vez de esperar o clique em "Verificar de novo" como o Python; e o "Desfazer" sempre pede confirmação.
- **Windows em Rust — download, instalação, relatório e linha de comando (etapa 6 do port, 14/12/2026)**: fecha o caminho que faltava entre o scan e a instalação. `crates/dp-core/src/windows/` ganhou `inventario.rs` (o `PS_INVENTARIO` copiado byte a byte, com a normalização do Python e a tolerância aos `null` do PowerShell), `relatorio.rs` (`DataHora`, `Estado`, `resumo_console`, o mesmo `relatorio_html` do Python, `recomendados`, `avisos_site_fabricante`, `achar_cands`) e `instalacao.rs` (`RC_OK`/`RC_REBOOT`, `codigos`, `comando_do`, `argv_bruto`, `exe_sistema`, `comando_catalogo`, `PS_WU_INSTALL`/`script_wu`/`ler_resultado_wu`, `conferir_versao`, `assinatura_invalida`). Em `crates/dp-platform/src/windows/`, `hash.rs` (SHA-256 e MD5), `zip.rs` (leitor e extração segura de ZIP sobre `flate2` + `crc32fast`, com caminho, link, tamanho e CRC conferidos), `download.rs` (`DownloadDialog.aspx`, nome confinado à pasta, `baixar_um` com SHA-256/MD5 e Authenticode), `inventario.rs`, `scan.rs` (as sete fontes, a ordem, o `ultimo_scan.json`, o HTML, o resumo e a abertura no navegador por `ShellExecuteW`), `instalacao.rs` (`argv_seguro`, ponto de restauração, `instalar_um` para Windows Update, NVIDIA, Catálogo via `pnputil`, Lenovo, Dell e HP) e o download/assinatura/instalação dos componentes de jogos; `relogio.rs` usa `GetLocalTime`. A trait `Acesso` ganhou `baixar_para`/`postar`/`expandir`/`assinatura` e a `Sistema`, `rodar_em` (pasta de trabalho). O binário do Windows passa a ser a **linha de comando** `driverprecision scan|auto|baixar|instalar` (`cli.rs`), compilada com `--no-default-features`; `main.rs` escolhe `linux.rs` ou `cli.rs` por `cfg` e o módulo da janela só existe no Linux. O CI **Rust (Windows)** passou a rodar também o clippy e os testes desse binário. **386 testes no workspace** (0 falhas), fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc` ([D-30](DECISIONS.md#d-30)); o Python v1.6.1 segue intocado. **Não testado em máquina Windows de uso** nem com o transporte real, os sites das fontes, `expand.exe`, PowerShell, `pnputil`, `msiexec` e o download/instalação reais.
- **Windows em Rust — Jogos e Saúde do PC (etapa 5 do port, 14/12/2026)**: `crates/dp-core/src/windows/jogos.rs` traz o **catálogo dos 23 componentes** de jogos copiado da v1.6.1 (22 instaláveis e o `vulkan` só informa), as verificações puras (`vc14` com o corte 14.40, `dll`, `desinstalador`, `directx`, `net35`, `net48`, `desktop`, `xna`, `openal`, `webview2`, `vulkan` e `directplay`) e `pendentes` (o que o botão "Instalar o que falta" instala: falta/desatualizado, instalável e não opcional); `crates/dp-core/src/windows/saude.rs` traz o script de diagnóstico (`PS_DIAG` copiado byte a byte do Python), a avaliação pura `avaliar` (Segurança, BIOS só informativa, Integridade, Memória e desempenho, Rede e Ambiente, com `OK`/`ATENÇÃO`/`PROBLEMA`/`INFO` e as dicas), os **7 reparos** e as saídas `ultima_frase`/`sfc_nao_corrigiu`. `crates/dp-platform/src/windows/jogos.rs` e `.../saude.rs` fazem a leitura atrás da trait `Sistema` (registro, arquivos, `Sysnative`/`SysWOW64`, programas instalados e PowerShell) e executam os reparos (`ipconfig`, spooler, `chkdsk`, `sfc`, `DISM`, `netsh` e a limpeza de `%TEMP%`) dentro da mesma trava de uma operação por vez da etapa 4. **27 testes novos** (337 no workspace, 0 falhas) reescrevem os contratos de `test_otimiza_jogos.py` (Jogos) e da Saúde de `test_escritorio_saude.py`, exercitados com o `SistemaFalso`; fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc` ([D-29](DECISIONS.md#d-29)). **Não testado em máquina Windows de uso** nem com o PowerShell, os programas de reparo ou o `%TEMP%` reais. O download, a assinatura e a instalação dos componentes ficam para a etapa 6.
- **Windows em Rust — os 52 ajustes e o motor com backup (etapa 4 do port, 14/12/2026)**: `crates/dp-core/src/windows/otimizacao/` traz o **catálogo dos 52 ajustes** copiado da v1.6.1 (34 na tela *Otimização* e 33 na *Escritório*, 16 nas duas, 1 só para desfazer) com risco, perfis, requisito de bateria, `verifica` da hibernação e as regras puras (`por_id`, `do_perfil`, `ordem_cats`, bloqueio em PC de empresa, sonda de hibernação, `ps_ativo`, `bcd_ligado`, `Ambiente`, `Estado`), sem nenhum I/O. `crates/dp-platform/src/windows/otimizacao/` traz o **motor** (`Motor`: aplicar/desfazer, estado, original, mudanças, restaurar o original) com **backup write-ahead** no formato JSON do Python, a trait `Sistema` e o `SistemaFalso`; `windows/trabalho.rs` traz a trava de **uma operação por vez**, reentrante na thread da interface e exclusiva entre threads. `Raiz`/`Valor` passaram para o `dp-core` e são reexportados. **49 testes novos** (310 no workspace, 0 falhas) reescrevem os contratos de backup e exclusividade de `test_integridade.py`, de `test_otimiza_jogos.py` (hibernação, energia, reinício) e da Otimização de `test_escritorio_saude.py` (perfis, PowerShell, PC de empresa), exercitados com o `SistemaFalso`. fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc` ([D-28](DECISIONS.md#d-28)). **Não testado em máquina Windows de uso** nem com os comandos reais (`powercfg`, `bcdedit`, `manage-bde`, PowerShell).
- **Windows em Rust — regras dos drivers e das fontes (etapa 3 do port, 14/12/2026)**: `crates/dp-core/src/windows/drivers.rs` traz as regras de decisão copiadas da v1.6.1 (`avaliar`, as 11 classificações, a ordem de prioridade OEM/NV/AMD/WU/CAT, especificidade dos Hardware IDs, versões que não podem voltar, `estavel`, `nv_norm`/`nv_produto`, `amd_sku`, `classe_pelos_ids`) **sem nenhum I/O**; `crates/dp-platform/src/windows/fontes/` traz as sete fontes (Lenovo, Dell, HP, NVIDIA, AMD, Windows Update e Catálogo da Microsoft) atrás da trait `Acesso` (cache, download, extração de `.cab` e PowerShell), com `AcessoFalso` para os testes e `AcessoReal` só no Windows. A paridade foi conferida contra o Python 3.12.3 com **2.214 vetores diferenciais do núcleo** (1.142 de versões, 300 de especificidade de pacote, 200 de `avaliar` inteiro, 155 de classe, 120 de fabricante, 78 de estabilidade, 80 de SKU AMD e os de `nv_norm`/`nv_produto`/links) e **908 das fontes** (`id_match`, `_alvo_catalogo`, busca e detalhe do Catálogo), mais **6 cenários completos de fonte** (Lenovo, Dell, HP, NVIDIA, AMD e Windows Update) rodados no Python com I/O falso e repetidos no Rust com o mesmo XML; todos iguais. O portão de qualidade (fmt, clippy `-D warnings` no Linux e na compilação cruzada `x86_64-pc-windows-msvc`, 261 testes no workspace) ficou limpo. **Não testado em máquina Windows de uso** nem contra os sites reais (sem rede): as fontes foram exercitadas só com respostas e XML sintéticos.
- **Windows em Rust — base da plataforma e da rede (etapa 2 do port, 14/12/2026)**: `crates/dp-platform/src/windows/` ganhou o registro (`Registro`, com `RegistroFalso`), os comandos sem shell (`Comandos`), os arquivos atômicos, o texto do Python (`repr`, `unquote`, NFKC), o `fnmatch` e o `urllib.parse` (`urlsplit`, `urljoin`, `quote`/`unquote`) e o proxy/HTTP do `urllib` (ambiente e registro, `no_proxy`, redirecionamento seguro, 3 tentativas, `http_get`), tudo atrás de traits com implementação falsa. O módulo compila em qualquer sistema; só o I/O real do Windows (`RegistroReal`, `ComandosReal`, `IsUserAnAdmin`, o transporte `ureq` sobre o SChannel) é `#[cfg(windows)]`, então as regras são testadas no Linux e no Windows. A paridade foi conferida contra o Python 3.12.3 com **54.618 vetores diferenciais** — 3.945 de `urllib.parse`/`url_valida`, 31.500 de fuzz de URL, 15.000 de `fnmatch` e 4.173 de proxy/registro/`_parse_proxy` —, todos iguais. O CI novo **Rust (Windows)** roda fmt, clippy e os testes de `dp-core`/`dp-platform` em `windows-latest` — **verde em 59 s no PR #24**. **Não testado em máquina Windows de uso** (a compilação cruzada e o CI passaram); o Python do Windows segue intocado.
- **Linux — a tela Otimização agora aplica ajustes, como no app do Windows (v0.4.0)**: deixou de ser uma lista que só verifica. São **8 ajustes com caixinha, risco e o estado atual lido na máquina**: *swappiness 10*, *TRIM do SSD agora*, *TRIM automático toda semana*, *perfil de energia: desempenho*, *tela nunca apagar*, *não suspender sozinho na tomada*, *mouse sem aceleração* e *limpar cache do apt*. Os recomendados que ainda não estão ativos já vêm marcados; **Marcar todos**, **Desmarcar todos** e **Marcar recomendados** mudam a seleção, e **Aplicar N ajuste(s)** mostra a lista, pede a confirmação e só então a senha — **uma senha só** para todos os ajustes do sistema marcados (helper com o verbete `lote`). Os três ajustes da sessão (tela, suspensão, mouse) são preferências do próprio usuário no GNOME e não pedem senha. **Desfazer** devolve o ajuste marcado ao valor de antes e **Desfazer tudo** devolve todos os que o app mudou; *TRIM agora* e *limpar cache do apt* são pontuais e não têm desfazer. As leituras que só informam (tempo de boot, programas da sessão, cache do usuário) continuam na linha de comando. Detalhe em [D-24](DECISIONS.md#d-24). **Não testado com a senha de verdade.**
- **Linux — Drivers, Jogos e Saúde com o mesmo modelo (v0.4.0)**: *Drivers e firmware* e *Jogos* ganham a barra **Marcar todos / Desmarcar todos** e o botão **Instalar N driver(es)** / **Instalar N componente(s)** (o que está pendente já vem marcado; *Atualizar firmware* é um botão separado). *Saúde* ganha a área fixa **Reparos** com os três botões (*Limpar cache DNS*, *Destravar impressão*, *Limpar temporários*), sempre visíveis, e perde o *Desfazer* do rodapé, que ali não tinha o que desfazer. As categorias da tabela não colapsam mais; o item que não está OK continua mostrando "→ Reparo sugerido".
- **Linux — helper privilegiado com mais ajustes (v0.4.0)**: `driverprecision-priv` passou a aceitar `trim-semanal` (liga ou desliga o `fstrim.timer` do sistema, guardando o estado de antes), `perfil-desempenho` (`powerprofilesctl set`, guardando o perfil anterior), `lote ACAO+ACAO...` (de 2 a 20 ações numa chamada só, para o polkit pedir a senha uma vez; pedido mal formado não executa nada) e `desfazer ACAO...` (desfaz só as ações pedidas, na ordem inversa). Tudo na mesma lista fechada, com registro antes de executar **[conferido — 43 testes do helper com executor falso e os passos novos de `linux/ferramentas/reproducao_dp_priv.sh` (78 itens conferidos) com programas falsos]**. **Não testado com a senha de verdade.**
- **Linux — a janela faz reparos e aplica otimizações (v0.3.0)**: os itens de Saúde e de Otimização podem trazer uma ação (campo `acao` no `--json`); a janela mostra o botão dela para o item selecionado, abre um diálogo com o que será feito e só depois de confirmado chama o helper privilegiado (que pede a senha). A ação só aparece quando há o que fazer — item em OK não oferece reparo. **Reparos da Saúde**: *Limpar cache DNS* (quando o DNS não responde e o `systemd-resolved` está ativo), *Destravar impressão* (alguma fila do CUPS parada), *Limpar temporários* (`/tmp` com 1 GB ou mais) e *Limpar cache do apt* (100 MB ou mais); entraram as verificações *Impressão* (fila parada é Atenção; sem CUPS ou sem impressora é "não se aplica") e *Arquivos temporários*, e Saúde passou de 15 para 17 itens. **Otimização que aplica**: *Aplicar swappiness 10* (quando o valor é maior; dá para desfazer), *Fazer TRIM agora* e *Limpar cache do apt*; entraram os itens *TRIM do SSD agora* e *Cache de pacotes (apt)*, e Otimização passou de 5 para 7 itens. A linha de comando continua somente leitura: ela só lista as ações disponíveis na janela. **Não testado:** nenhuma ação com a senha de verdade, nem uma fila de impressão parada de verdade.
- **Linux — ações de manutenção no helper privilegiado (v0.3.0)**: `driverprecision-priv` passou a aceitar, na mesma lista fechada e com as mesmas regras (registro antes de executar, sem registro nada roda, argumentos validados), cinco ações novas: `swappiness VALOR` (grava `/etc/sysctl.d/99-driverprecision.conf`, aplica com `sysctl`, guarda o valor anterior e o *Desfazer* o devolve e remove o arquivo; é recusada se outro arquivo de sysctl tem prioridade), `apt-limpar` (`apt-get clean`), `dns-limpar` (`resolvectl flush-caches`), `tmp-limpar` (`systemd-tmpfiles --clean`, só o que já passou do prazo do próprio systemd) e `impressao-destravar` (cancela os trabalhos presos e religa **somente** as impressoras paradas; filas rodando não são tocadas). As quatro limpezas não têm reverso e ficam no registro só como histórico (as 10 mais recentes de cada tipo). Nesta entrada a janela ainda não chama essas ações; ela passa a chamá-las nas entradas de janela abaixo. 32 testes de unidade (eram 13) e `ferramentas/reproducao_dp_priv.sh` com passos novos.
- **Versão para Linux em Rust** (pasta `linux/`), reescrita completa com a mesma cara do app do Windows (tema escuro, menu lateral com a logo, tabela com cabeçalho e categorias expansíveis, msg colorida, botões na base), agora com **as quatro páginas do Windows**:
  - **Saúde do PC** — **15 verificações**: kernel e reinício pendente, atualizações de segurança, serviços com falha, erros do boot, relógio, DNS, espaço em disco, TRIM do SSD, SMART, memória e swap, bateria, firmware pelo LVFS (`fwupdmgr`), driver proprietário recomendado (`ubuntu-drivers`), componentes de jogos e cache de pacotes.
  - **Drivers e firmware** — dispositivos com atualização de firmware (LVFS) e drivers proprietários recomendados pelo Ubuntu, com botões **Atualizar firmware** e **Instalar**.
  - **Jogos** — Vulkan (64 e 32 bits), GameMode, MangoHud, GameScope, Wine e Steam, com botão **Instalar** por componente.
  - **Otimização** — tempo até o desktop (`systemd-analyze`), programas que abrem com a sessão, perfil de energia, swappiness e cache do usuário.
  - **Modelo de privilégio**: a leitura é sempre livre; o que muda o sistema vai pelo único binário privilegiado `driverprecision-priv` (crate `dp-priv`), chamado por `pkexec`/polkit com mensagem em português. Ele aceita uma lista fechada de ações (`instalar`, `remover`, `firmware`, `trim`, `desfazer`), valida nomes de pacote (sem shell, sem opções) e **registra toda ação em `/var/lib/driverprecision/acoes.json` antes de executar** — sem registro não executa. O botão **Desfazer** reverte na ordem inversa.
  - Interface gráfica (`egui`) e linha de comando (`driverprecision saude|drivers|jogos|otimiza`, `--json`), os dois sobre os mesmos coletores. 40 testes com fontes falsas.
  - CI próprio (`Rust (Linux)`): fmt, clippy, testes, as 4 páginas rodando no próprio runner, teste de injeção recusada no helper, builds com e sem janela e o `.deb` montado e conferido a cada mudança.
  - **Pacote `.deb`** (`linux/pacote.sh`: os dois binários, atalho de menu, ícones e política de polkit; versão vem do `Cargo.toml`), publicado pelo workflow **Release (Linux)** como release `linux-vX.Y.Z` (prévia).

### Alterado
- **Linux (Rust) — o teste do TRIM deixa de depender da data (14/12/2026)**: o caso que esperava "há 4 dias" passou a calcular o estado com o relógio da execução; sem isso o CI ficaria vermelho sozinho depois de 11/12. Nenhum comportamento do app muda. No `dp-platform`, `serde`/`serde_json` passaram para a dependência só do Linux (são usados apenas pelo módulo `linux`), o que tira o aviso de dependência não usada ao compilar para o Windows.
- **Linux (Rust) — o workspace do Cargo passou à raiz do repositório (11/12/2026)**: `linux/Cargo.toml`, `linux/Cargo.lock` e `linux/crates/` viraram `Cargo.toml`, `Cargo.lock` e `crates/`; a pasta `linux/` guarda só o empacotamento (`linux/pacote.sh`, chamado a partir da raiz), as ferramentas de conferência e o README do Linux. É a primeira etapa do port do Windows para Rust ([D-25](DECISIONS.md#d-25)): os dois sistemas passam a compartilhar `dp-core` e `dp-platform`. Nenhuma regra muda — no código, só o caminho da logo embutida (`include_bytes!`) e um comentário; os workflows `Rust (Linux)` e `Release (Linux)` rodam o cargo na raiz e a versão publicada passa a ser lida **pelo nome** do pacote `driverprecision` (antes, "o primeiro da lista"). Para quem usa o app, nada muda: o `.deb` tem o mesmo conteúdo e comportamento.

### Documentação
- **Port do Windows para Rust autorizado (11/12/2026)**: [D-25](DECISIONS.md#d-25) registra a decisão do mantenedor — depois de testar a `linux-v0.4.0` —, a regra de que o app em Python v1.6.1 não muda enquanto durar o port e as etapas do trabalho em [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos). Corrigida a contagem dos ajustes do Windows nos documentos de continuidade: são **52 no catálogo — 34 na tela Otimização e 33 na Escritório, 16 nas duas telas, 1 fora das telas só para desfazer** — e não 30 + 30 como se lia desde a v1.4.0 **[conferido executando o código da v1.6.1 e das tags antigas]**. Só documentação; nenhum código.
- **Linux 0.4.0 (v0.4.0)**: [D-24](DECISIONS.md#d-24) registra a refação da janela; `linux/README.md`, `README.md`, `PROJECT_STATUS.md`, `AI_HANDOFF.md`, `ARCHITECTURE.md` e `TROUBLESHOOTING.md` descrevem a janela nova (tamanho mínimo 960×690, categorias sem colapso, confirmação para todo botão que muda o sistema) e o que **não** foi testado (nenhuma ação com senha; a janela nova no Wayland nativo).
- Documentos de continuidade na raiz do repositório, para quem assumir o projeto (pessoa ou IA): [PROJECT_STATUS.md](PROJECT_STATUS.md) (estado, testes executados, problemas conhecidos, próximos objetivos), [AI_HANDOFF.md](AI_HANDOFF.md), [ARCHITECTURE.md](ARCHITECTURE.md), [DECISIONS.md](DECISIONS.md), [TROUBLESHOOTING.md](TROUBLESHOOTING.md) e [CONTRIBUTING_AI.md](CONTRIBUTING_AI.md).
- **Problema conhecido registrado (Linux 0.2.1; corrigido na 0.2.2 — ver *Corrigido*):** na janela, os botões **Instalar** e **Desfazer** não funcionam, e `firmware`/`trim` executam mesmo sem conseguir registrar a ação. Causa, reprodução e contorno em [TROUBLESHOOTING.md](TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam); `README.md` e `linux/README.md` passam a avisar (na 0.2.2 os avisos foram retirados).
- `README.md`: o Download do Linux aponta para a `linux-v0.2.1`; o Roadmap e o de `docs/COMO-FUNCIONA.md` descrevem o estado real. `linux/README.md` não diz mais que a versão é "somente leitura". Nenhum código foi alterado.

## [1.6.1] - 2026-12-07

Versão de correções de segurança e integridade, resultado de uma auditoria do código. Sem tela nova; o que mudou é o que acontece quando algo dá errado.

### Corrigido
- **Backup da Otimização e do Escritório é transacional.** O valor original de cada chave vai para o disco de uma vez, antes da primeira alteração. Se um ajuste falhar no meio, o programa devolve na hora o que já tinha mudado; se a volta também falhar, o backup fica guardado para o botão **Desfazer**. Arquivo de backup corrompido, que antes era lido como "vazio" (e o original se perdia), agora é tratado como erro e preservado. Gravação do backup, do cache, do resultado da verificação e do relatório é atômica (sem arquivo pela metade).
- **Uma operação por vez.** Instalar drivers, aplicar ajustes e rodar reparos não rodam mais em paralelo: a segunda tela a pedir recebe "há uma operação em andamento" em vez de gravar por cima da primeira. Fechar a janela com trabalho em andamento pergunta antes.
- **Falha de comando é falha.** Ajustes que dependem de `powercfg`, `bcdedit`, PowerShell e do registro só aparecem como aplicados se **todas** as etapas tiveram sucesso (antes o código de saída de várias delas era ignorado). Reparos da Saúde do PC seguem a mesma regra: a redefinição de rede exige os dois comandos, e o `sfc` que encontra arquivos corrompidos e não consegue corrigi-los é reportado como falha, com a orientação de rodar o reparo de imagem.
- **Nenhum comando por shell.** As linhas de extração e instalação do descritor Lenovo viram uma lista de argumentos passada direto ao executável, sem `cmd.exe`. São recusados `& | < > ^`, outras variáveis de ambiente além de `%PACKAGEPATH%`, executáveis fora do pacote e executáveis dentro do pacote sem assinatura Authenticode válida; `msiexec`, `pnputil` e `shutdown` só a partir da pasta do Windows. Componentes de jogos seguem a mesma regra, e os pacotes `.zip` deles são extraídos com conferência de caminho (nada sai da pasta de destino, sem links, com limite de tamanho).
- **Rede mais restrita.** Só HTTPS (redirecionamento para HTTP é recusado, URLs com credencial ou sem host também); o nome do arquivo baixado nunca contém caminho (nada escapa da pasta de destino); links da NVIDIA e da AMD são conferidos pelo nome do host (a conferência antiga aceitava domínios como `evil-amd.com`); XML dos catálogos com DTD/entidades ou acima do tamanho esperado é recusado. Um `404` não é mais tentado três vezes, e um `404` depois de um erro de rede não é engolido.
- **Pacotes AMD sem download direto** não interrompem mais a verificação.
- **Catálogo Lenovo:** os descritores são baixados em paralelo; um erro na correção da concorrência fazia a fonte da Lenovo quebrar no Windows real (`cannot unpack non-iterable function object`). Corrigido e coberto por teste com catálogo e descritor de exemplo.
- **Hibernação em PC sem suporte (VM, alguns firmwares):** o ajuste aparecia como disponível, aplicava e o Desfazer falhava — o Windows liga o registro, mas `powercfg` não consegue religar a hibernação. Agora, ao aplicar, o programa tenta religar primeiro (no-op numa máquina sã) e, se o Windows recusa, **nada é aplicado** e o ajuste passa a "Não se aplica"; na tela, `powercfg /a` serve de aviso. Erros de `powercfg`/`bcdedit` mostram a mensagem do Windows (vinham no stderr e eram descartados: "código 1" sem explicação).
- O texto de erro mostrado na tela é sempre a mensagem do erro, sem depender de um logger global compartilhado entre telas.

### Adicionado
- `tests/test_integridade.py`: 38 testes dos contratos acima; `tests/test_otimiza_jogos.py` cobre a sonda de hibernação (backup transacional, exclusividade, download confinado, HTTPS e domínios, comandos sem shell, extração de `.zip`). A suíte roda também no Linux (`tests/winreg_falso.py`) e é a especificação para a reescrita em Rust.
- CI: etapa de qualidade no Linux (formato e lint com Ruff, tipos com mypy, Bandit, `pip-audit`, cobertura com piso de 40%) além dos testes no Windows; actions fixadas por commit; dependências de build e de qualidade fixadas com hash (`requirements-build.txt`, `requirements-dev.txt`).
- Release só é publicada depois que o CI e a Integração (Windows real) passam **no mesmo commit**; o `.zip` do código-fonte vai completo (programa, testes, documentação e configuração das ferramentas).
- Documentação: [SECURITY.md](SECURITY.md) descreve o que sai da máquina para onde (Hardware IDs para a Microsoft, modelo para Lenovo/HP, produto para a NVIDIA), como os comandos são executados e as limitações; roadmap da versão em Rust, começando pelo Linux.

### Alterado
- Pacote Lenovo que depende de helper não assinado dentro do pacote é recusado, com explicação na tela (antes era executado).
- A verificação para de vez se o PowerShell falha, em vez de seguir com resultado incompleto.

## [1.6.0] - 2026-11-23

### Adicionado
- **AMD: versão estável mais nova pelo site oficial (Adrenalin WHQL).** O programa lê a lista que a AMD publica para cada versão estável, com os chips aceitos (código do chip + revisão), e só considera a versão se a sua placa estiver nessa lista — placas mais antigas recebem a linha de driver delas. A comparação usa a versão de lançamento da AMD gravada no driver instalado. Como a AMD só libera o download pelo site dela (o download direto devolve uma página "Download Not Complete"), o programa **avisa** na tela de Drivers e o botão **"Abrir site da AMD"** abre a página oficial daquela versão; o download e a instalação ficam com a pessoa. Beta nunca é consultado.
- Arquivo baixado com assinatura inválida agora é apagado na hora.
- Tela de Drivers: avisos acima da lista (antes podiam ficar fora da tela); botão "Mostrar detalhes" virou "Detalhes".

## [1.5.0] - 2026-11-23

### Adicionado
- **Drivers da NVIDIA direto do site oficial.** Para placas GeForce, o programa encontra o produto na lista oficial da NVIDIA (notebook ou desktop), consulta o driver **Game Ready WHQL** mais novo para o seu Windows (beta e não-WHQL descartados), baixa do servidor da NVIDIA, confere que a **assinatura digital é da NVIDIA**, instala em modo silencioso e confere a versão que ficou. Compara versões pelo número da NVIDIA (ex.: 581.57), não pelo prefixo do Windows. Se o site mudar, a fonte falha sozinha e o programa segue com o Windows Update e o Catálogo. Opção `--sem-fabricantes` na linha de comando.

## [1.4.5] - 2026-11-22

### Adicionado
- Botões **"Marcar todos"** e **"Desmarcar todos"** acima das listas das telas Drivers, Jogos, Otimização e Escritório (só marcam o que tem caixinha: instalados, "não se aplica" e bloqueados pela empresa ficam de fora). "Marcar recomendados" foi para a mesma barra.
- **BIOS na Saúde do PC:** versão instalada, fabricante e data, com a orientação para conferir atualização no site oficial do fabricante.

### Alterado
- **BIOS/firmware: o programa não verifica atualização, não baixa e não instala, de nenhuma marca** (nem pela linha de comando). Saíram da tela de Drivers e do relatório as comparações de BIOS dos catálogos Lenovo, Dell e HP; firmware oferecido pelo Windows Update fica fora da lista.
- **Proteção do sistema (pontos de restauração):** o ajuste que a ligava foi retirado; o programa não muda essa configuração. A Saúde do PC só verifica e sugere como ligar.

## [1.4.4] - 2026-11-21

### Corrigido
- **Ajustes de energia conferidos na tomada e na bateria.** Caso real (ASUS M1502IA): o Wi-Fi estava sem economia na tomada mas com economia média na bateria, e o app mostrava "Ativo". Agora mostra "Parcial" quando só um dos dois bate.
- **Plano Desempenho Máximo leva os ajustes de energia já aplicados** (Wi-Fi, PCIe, USB, núcleos). Esses ajustes valem por plano; ao trocar de plano, o novo vinha com o padrão de fábrica.

## [1.4.3] - 2026-11-21

### Corrigido
- **Firmware oferecido pelo Windows Update como "driver" era instalado.** Caso real (ASUS Vivobook M1502IA, Windows 11 26H2): o firmware UEFI da ASUS veio como driver do dispositivo "Firmware do Sistema". Agora tudo do firmware do sistema (barramento UEFI, classe Firmware, pacotes de firmware) segue a regra da BIOS: nunca é instalado; se a revisão oferecida for mais nova que a instalada (`REV_` do Hardware ID), aparece só como aviso, com a versão disponível.

## [1.4.2] - 2026-11-21

### Adicionado
- Ajuste **"Windows Update não troca drivers sozinho"** (telas Otimização e Escritório, categoria Windows): política oficial do Windows que impede o Windows Update de instalar ou trocar drivers por conta própria. As atualizações de segurança continuam; o DriverPrecision passa a buscar os drivers no Catálogo da Microsoft.

### Corrigido
- **Áudio com o driver genérico do Windows Update:** quando o Windows Update põe o driver genérico do fabricante da peça (ex.: Realtek) por cima do adaptado pelo fabricante do PC, o app não diz mais "OK": propõe voltar para a versão validada pelo fabricante do PC e, depois de instalar, confere a versão que ficou de fato (o Windows costuma preferir o driver mais novo); se não trocou, explica como resolver. Chipset, disco e térmico mais novos não são rebaixados.

## [1.4.1] - 2026-11-21

### Alterado
- **Driver do fabricante da peça, não só do PC.** O app identifica quem fabricou cada peça pelo Hardware ID (Intel, Realtek, AMD, NVIDIA, Qualcomm, MediaTek, Broadcom...). O pacote do fabricante do PC só é usado quando o catálogo dele lista aquela peça exata (com `SUBSYS`). Peça trocada (ex.: Wi-Fi Realtek de fábrica substituído por Intel) recebe o driver do fabricante dela, e o relatório avisa. Pacote do PC que bate só pelo chip fica atrás do driver do fabricante da peça, e reempacotadores de terceiros são descartados.
- **Só versões estáveis:** beta, alpha, preview, pre-release, insider e release candidate são descartados; entre os válidos vale a versão estável mais nova.
- **Peça original com versão mais nova do fabricante da peça:** Wi-Fi, Bluetooth, rede e vídeo ficam com a versão estável mais nova (o pacote do fabricante do PC é o mesmo driver, repassado com atraso); áudio, chipset, controlador de disco, térmico, touchpad, câmera e afins ficam com a versão validada pelo fabricante do PC (ajustada ao modelo), e o relatório mostra a mais nova.
- **BIOS e firmware só avisam:** a tela de Drivers mostra a versão instalada, a disponível e a data, com botão para a página do fabricante. Nunca são instalados pelo programa.
- Lista de drivers ("Driver de") e relatório mostram o fabricante da peça e quem publicou o driver.
- Fabricantes de PC sem catálogo público (ASUS, Acer, MSI, Gigabyte, Samsung, Positivo, Avell...) são reconhecidos: pacotes da própria marca publicados no Catálogo da Microsoft (touchpad, controle do sistema) são aceitos.
- **Corrigido:** pacote sem versão informada vencia o de versão conhecida (caso real: Bluetooth Intel recebia um pacote de 2015 em vez do 22.200.0.2). Agora "sem versão" só vale se for o único.
- **Corrigido:** aparelho sem driver ficava sem tipo (o Windows não informa); agora o tipo e um nome legível saem dos IDs de classe ("Bluetooth Intel (sem driver)"), e a regra por tipo de peça vale para ele.
- **Corrigido (linha de comando):** o "SIM" enviado pelo PowerShell não era aceito (caractere invisível no começo); sem resposta, o programa terminava com erro do Python em vez de cancelar. Sem ponto de restauração, mostra como ligar a Proteção do sistema.
- **Aparelhos conectados:** periféricos de mais de 30 marcas (Logitech, HP, Epson, Canon, Brother, Razer, Wacom...) têm o fabricante identificado; impressoras USB/de rede e aparelhos Bluetooth LE sem driver também são procurados; aparelhos da própria Microsoft (controle Xbox, Surface) aceitam o driver da Microsoft.
- Busca no Catálogo da Microsoft também para peças que o fabricante do PC só reconhece pelo chip.

## [1.4.0] - 2026-11-16

### Adicionado
- Tela **Escritório**: 30 ajustes para trabalho com muitas abas, planilhas, rede e segurança, no mesmo motor da Otimização (backup, Desfazer, aviso de reinício).
  - Memória: compressão de memória, arquivo de paginação automático, SysMain.
  - Navegadores: Chrome (Economia de memória, fechar de verdade) e Firefox (sem agente e telemetria em segundo plano), pelas políticas oficiais.
  - Excel e Office: sem animações; sem aceleração gráfica (só com sintoma); LibreOffice com cache de imagens maior.
  - Rede: descoberta de rede, unidades mapeadas em programas de administrador, impressora padrão fixa, placa de rede sem economia de energia, DNS pela VPN.
  - Segurança: extensões visíveis, Defender contra programas indesejados (PUA), SMB1 desligado, Proteção do sistema ligada.
- Tela **Saúde do PC**: diagnóstico só de leitura (segurança, integridade, memória, rede) com dicas em ordem de gravidade, e reparos com um clique (DNS, fila de impressão, temporários, chkdsk, SFC, DISM, redefinir rede).
- **PC de empresa** (domínio, Entra ID ou Intune) detectado: o que a TI controla fica bloqueado nas telas de ajustes, nas duas telas.
- Ajustes de programas não instalados (Chrome, Firefox, Office, LibreOffice) aparecem como "Não se aplica".
- Categoria **Tampa, botões e tela**, no topo das telas Otimização e Escritório, valendo em todos os planos de energia, na bateria e na tomada:
  - Fechar a tampa não suspende nem desliga (notebook): só a tela do notebook apaga; programas, VPN e monitor externo continuam.
  - Botão de energia e de suspensão não fazem nada (segurar o botão continua desligando um PC travado).
  - Tela e PC nunca apagam nem suspendem sozinhos.
- Plano **Desempenho Máximo** com desempenho também na bateria: gráficos Intel no máximo, vídeo em qualidade máxima e mídia sem suspender. **PCIe sem economia** passa a valer também na bateria.

### Corrigido
- O plano **Desempenho Máximo** trocava a ação da tampa, do botão de energia e os tempos de tela e suspensão pelos padrões do Windows (fechar a tampa passava a suspender, e monitores em hub USB-C voltavam com resolução errada). Agora o plano novo herda essas preferências do plano anterior.
- "Efeitos visuais no mínimo" mantém o ClearType (letras nítidas) ligado.
- Ajustes via PowerShell conferem de novo por alguns segundos antes de declarar falha (a compressão de memória às vezes demora a refletir).
- Mensagens do SFC e do DISM sem as barras de progresso.

### Alterado
- "Desfazer tudo" desfaz só os ajustes da tela em que você está.

## [1.3.3] - 2026-11-16

### Alterado
- Otimização: o aviso de reinício (↻) deixou de ser uma etiqueta fixa. Agora só aparece nos ajustes aplicados ou desfeitos depois da última inicialização do Windows, e some ao reiniciar.

## [1.3.2] - 2026-11-16

### Adicionado
- Logo do app (controle + engrenagem): ícone do `.exe`, da janela e da barra de tarefas, e no menu lateral.

## [1.3.1] - 2026-11-16

Versão de correções, depois de testar tudo num Windows de verdade (Windows Server 2022 e 2025 descartáveis do GitHub, como administrador): aplicar e desfazer os 30 ajustes, baixar e instalar os componentes de jogos, consultar Lenovo/Dell/HP, verificar drivers e abrir a janela e o .exe.

### Corrigido
- **Desfazer dos ajustes de energia** (estacionamento de núcleos, USB, Wi-Fi, PCIe) falhava com "Acesso negado": o Windows protege as chaves dos planos de energia. Agora a leitura e o desfazer passam pelo `powercfg`.
- **Conferência de assinatura digital falhava** quando o programa era aberto a partir do PowerShell 7, bloqueando a instalação de componentes e drivers.
- Ajuste de energia que não existe no PC (ex.: Wi-Fi em desktop) aparecia como aplicado; agora aparece "Não se aplica".
- Drivers Lenovo: instalação falhava se a pasta do usuário tivesse espaço no nome.
- Pacotes Lenovo que reiniciam o PC sozinhos ficam fora da instalação automática.
- Texto com acento na saída de um instalador podia interromper a instalação.
- Erros do Windows no plano de energia e no `bcdedit` deixam de ser relatados como sucesso.
- Janela cabia mal em telas pequenas (1366x768 e menores): agora abre no tamanho da tela, centralizada, com os botões sempre visíveis e os textos quebrando na largura certa.

### Adicionado
- Teste de integração automático em Windows real a cada alteração do código (`tests/integracao_windows.py`).

## [1.3.0] - 2026-11-16

### Alterado
- Interface nova: tema escuro, menu lateral grande com ícones (Drivers, Jogos, Otimização) no lugar das abas pequenas, listas e botões redesenhados, barra de título escura no Windows 10/11.
- A release agora é publicada sozinha quando o `main` recebe uma versão nova: o workflow cria a tag, compila e publica o .exe.
- Na Otimização, só os ajustes de risco alto ficam em vermelho; nos Jogos, só o que falta ou está desatualizado fica colorido.

## [1.2.0] - 2026-11-12

### Adicionado
- 12 ajustes novos na aba **Otimização avançada** (agora são 30), todos com backup e desfazer:
  - Windows: desligar Inicialização rápida, telemetria (serviço DiagTrack), anúncios/dicas/apps sugeridos, busca na web (Bing) no Menu Iniciar, atraso dos programas de inicialização, hibernação.
  - Disco (categoria nova): garantir TRIM do SSD, desligar registro de último acesso (NTFS).
  - Rede: não compartilhar atualizações com outros PCs (Otimização de Entrega P2P), desligar economia de energia do Wi-Fi.
  - Placa de vídeo: desligar economia de energia do PCIe (ASPM) na tomada.
  - Mouse e teclado: repetição do teclado mais rápida.
- Desfazer da hibernação só religa se ela estava ligada antes.

## [1.1.0] - 2026-11-11

### Adicionado
- Aba **Jogos**: verifica e instala o que os jogos precisam para abrir — Visual C++ 2005 a 2022 (x86/x64), DirectX 9/10/11 legado (d3dx9, XInput 1.3, XAudio 2.7), .NET Framework 3.5/4.8, .NET Desktop Runtime 8/10, XNA 4.0, OpenAL, WebView2, DirectPlay (opcional) e checagem do Vulkan. Downloads só de links oficiais, com assinatura digital conferida.
- Detecta Visual C++ 2015-2022 abaixo de 14.40 (jogos compilados com VS 2022 17.10+ fecham ao abrir com runtime antigo).
- Aba **Otimização avançada**: 18 ajustes em 7 categorias (energia/CPU, placa de vídeo, MMCSS, rede, mouse, Windows, segurança x desempenho), cada um com risco, estado atual e explicação. Backup do valor original, ponto de restauração, "Desfazer marcados" e "Desfazer tudo".
- Ajuste de timer (BCD) bloqueado com BitLocker ativo, para não disparar pedido de chave de recuperação.

## [1.0.0] - 2026-11-11

### Adicionado
- Janela para usuário comum: **Verificar agora** → lista já marcada → **Instalar**. Pede administrador uma vez, cria ponto de restauração, baixa, valida e instala sozinho; oferece reiniciar quando necessário.
- Modo `auto` na linha de comando (verifica e instala os recomendados sem perguntas).
- Inventário de hardware via WMI: modelo, SKU, placa-mãe, BIOS, build do Windows, Hardware/Compatible IDs e driver em uso de cada dispositivo físico.
- Fonte OEM Lenovo (catálogo por Machine Type, versão do driver por Hardware ID, SHA-256).
- Fonte OEM Dell (`CatalogPC.cab` por SystemSKU e `PCIInfo`, MD5).
- Fonte OEM HP (HPIA platformList + arquivo de referência por Platform ID e SO, SHA-256).
- Fonte Windows Update (API WUA, só busca; usa o Microsoft Update quando registrado).
- Fonte Microsoft Update Catalog com verificação pela lista oficial de *Supported Hardware IDs*.
- Classificação: SEM DRIVER, INSTALAR, SUBSTITUIR, ATUALIZAR, VERIFICAR, GENÉRICO, OK.
- Relatório HTML (claro/escuro, filtros) e estado em JSON.
- Comandos `baixar` (hash + Authenticode) e `instalar` (admin, confirmação, ponto de restauração; BIOS/firmware nunca automático).
- `DriverPrecision.exe` gerado pelo GitHub Actions a cada release.

[1.6.0]: https://github.com/joao-eder/driverprecision/releases/tag/v1.6.0
[1.5.0]: https://github.com/joao-eder/driverprecision/releases/tag/v1.5.0
[1.4.5]: https://github.com/joao-eder/driverprecision/releases/tag/v1.4.5
[1.4.4]: https://github.com/joao-eder/driverprecision/releases/tag/v1.4.4
[1.4.3]: https://github.com/joao-eder/driverprecision/releases/tag/v1.4.3
[1.4.2]: https://github.com/joao-eder/driverprecision/releases/tag/v1.4.2
[1.4.1]: https://github.com/joao-eder/driverprecision/releases/tag/v1.4.1
[1.4.0]: https://github.com/joao-eder/driverprecision/releases/tag/v1.4.0
[1.3.3]: https://github.com/joao-eder/driverprecision/releases/tag/v1.3.3
[1.3.2]: https://github.com/joao-eder/driverprecision/releases/tag/v1.3.2
[1.3.1]: https://github.com/joao-eder/driverprecision/releases/tag/v1.3.1
[1.3.0]: https://github.com/joao-eder/driverprecision/releases/tag/v1.3.0
[1.2.0]: https://github.com/joao-eder/driverprecision/releases/tag/v1.2.0
[1.1.0]: https://github.com/joao-eder/driverprecision/releases/tag/v1.1.0
[1.0.0]: https://github.com/joao-eder/driverprecision/releases/tag/v1.0.0
