# Arquitetura

Como o DriverPrecision é organizado por dentro: componentes, fluxos, integrações e as decisões que explicam o formato atual. Para o estado do projeto, veja [PROJECT_STATUS.md](PROJECT_STATUS.md); para o porquê de cada escolha, [DECISIONS.md](DECISIONS.md).

Marcadores usados neste documento:

- **[conferido]** — verificado em 10/12/2026 lendo o código ou executando o comando, no `main` daquela data.
- **[relatado]** — vem do [CHANGELOG](CHANGELOG.md), dos PRs ou da conversa de desenvolvimento; não foi reexecutado nessa data.

## 1. Visão geral

O DriverPrecision existe hoje em **duas implementações no mesmo repositório**, com a mesma cara e o mesmo propósito:

| | Windows | Linux |
|---|---|---|
| Linguagem | Python 3.10+ (só biblioteca padrão) + Tkinter/ttk | Rust (edition 2021, MSRV 1.85) + `egui`/`eframe` 0.38 |
| Onde fica | raiz do repositório (`driverprecision*.py`) | raiz do repositório: `Cargo.toml` e `crates/` (empacotamento e README em [`linux/`](linux/README.md)) |
| Versão publicada | v1.6.1 (tag `v1.6.1`) | v0.4.0 (tag `linux-v0.4.0`) |
| Tamanho [conferido em 14/12/2026] | 7 módulos, 6.647 linhas; 8 arquivos de teste, 2.967 linhas | 5 crates, 68 arquivos, 43.157 linhas |
| Entrega | `DriverPrecision.exe` (PyInstaller) | `driverprecision_0.4.0-1_amd64.deb` |
| Telas | Drivers, Jogos, Otimização, Escritório, Saúde do PC | Saúde do PC, Drivers e firmware, Jogos, Otimização (as quatro com caixinha, *Aplicar*/*Instalar*, *Desfazer* e confirmação) |

As duas compartilham o visual (paleta, menu lateral, tabela com categorias) e os **princípios de segurança** (leitura livre, escrita com confirmação, original guardado antes de mudar, nenhum comando por shell), mas **não compartilham código**. A versão em Python é a que está em produção no Windows; a versão em Rust é a base da próxima versão nas três plataformas (Windows, Linux, macOS). O port do Windows para Rust começou em 11/12/2026 ([D-25](DECISIONS.md#d-25)); a base da plataforma Windows, as fontes de driver, os ajustes, os jogos, a saúde, o download/instalação, a janela e a integração/release já estão no workspace, em `crates/dp-platform/src/windows/`, `crates/dp-core/src/windows/` e `crates/dp-janela/src/windows/` (etapas 2 a 8, ver [3.5](#35-base-do-windows-em-rust-etapas-2-a-8)).

```
repositório/
├── driverprecision.py            núcleo Windows: inventário, fontes de driver, avaliação, download, instalação, CLI
├── driverprecision_gui.py        janela principal (tela Drivers)
├── driverprecision_abas.py       abas Jogos, Otimização, Escritório e Saúde
├── driverprecision_jogos.py      componentes de jogos
├── driverprecision_otimiza.py    motor de ajustes do Windows (backup transacional, aplicar, desfazer)
├── driverprecision_saude.py      diagnóstico e reparos da Saúde do PC
├── driverprecision_tema.py       tema escuro, menu lateral e widgets
├── tests/                        testes de unidade e a integração em Windows real
├── Cargo.toml, Cargo.lock        workspace do Rust (crates/, desde 11/12/2026)
├── crates/                       5 crates: dp-core, dp-platform, dp-janela, driverprecision e dp-priv
│   ├── dp-core/src/windows/      regras do Windows, sem I/O (etapas 3 a 6; drivers.rs, registro.rs, otimizacao/, jogos.rs, saude.rs, inventario.rs, relatorio.rs e instalacao.rs)
│   ├── dp-janela/src/windows/    a janela do Windows (etapa 7; dados.rs e paginas.rs puros, etapas.rs, threads.rs e PlataformaWindows)
│   └── dp-platform/src/windows/  base do port, fontes, ajustes, jogos, saúde, download/instalação e scan (etapas 2 a 6; também compila no Linux)
├── linux/                        empacotamento do .deb e ferramentas do Linux
│   └── pacote/                   .desktop e política do polkit que vão no .deb
├── docs/                         COMO-FUNCIONA.md e capturas de tela
├── assets/                       logo e ícone
└── .github/workflows/            CI, integração e releases (8 workflows)
```

## 2. Windows (Python)

### 2.1 Módulos [conferido]

| Módulo | Linhas | Responsabilidade |
|---|---|---|
| `driverprecision.py` | 2.386 | Núcleo. Inventário do hardware (PowerShell/WMI), fontes de driver (Lenovo, Dell, HP, NVIDIA, AMD, Windows Update, Catálogo da Microsoft), avaliação de cada dispositivo, download e validação (hash + assinatura), instalação, linha de comando (`scan`, `auto`, `baixar`, `instalar`), escrita atômica, rede restrita e a trava "uma operação por vez". |
| `driverprecision_gui.py` | 425 | Janela principal: elevação para administrador (`runas`), a tela **Drivers** (fluxo *Verificar agora* → lista marcada → *Instalar*) e a montagem das cinco páginas no menu lateral. |
| `driverprecision_abas.py` | 670 | As demais páginas: `AbaJogos`, `AbaOtimizacao` (usada duas vezes: perfis `jogos` e `escritorio`) e `AbaSaude`. A classe base `Aba` roda o trabalho em uma thread e devolve o resultado para a thread da interface por uma fila (`trabalhar` → `_poll`). |
| `driverprecision_jogos.py` | 551 | Componentes que os jogos precisam (Visual C++, DirectX legado, .NET, XNA, OpenAL, WebView2…): verificação no registro/arquivos, download, conferência de assinatura e instalação. |
| `driverprecision_otimiza.py` | 1.671 | Motor dos ajustes do Windows. Os ajustes são **dados** (listas `REG`, `NET_CLASS` etc.), não código espalhado; aplicar, desfazer e o estado (Ativo/Padrão/Parcial) são genéricos. Backup transacional em `%LOCALAPPDATA%\DriverPrecision\otimizacao_backup.json`. |
| `driverprecision_saude.py` | 586 | Diagnóstico só de leitura (um script PowerShell) + avaliação em itens com dica + reparos (DNS, fila de impressão, temporários, `chkdsk`, `sfc`, `DISM`, rede). |
| `driverprecision_tema.py` | 358 | Visual: paleta, menu lateral com ícones, widgets de lista/log, barra de título escura. Só `tkinter`/`ttk`. |

### 2.2 Camadas e dependências entre módulos [conferido pelos imports]

- `driverprecision.py` só importa outro módulo do projeto em um lugar: dentro do `main()`, para abrir a janela (`driverprecision_gui.run_gui`) quando é chamado sem comando. O núcleo não depende da interface.
- `driverprecision_gui` → `driverprecision`, `driverprecision_abas`, `driverprecision_tema`.
- `driverprecision_abas` → os quatro módulos de domínio + tema.
- `driverprecision_jogos`, `_otimiza`, `_saude`, `_tema` → `driverprecision` (compartilham `log`, `trabalho_exclusivo`, `_gravar_atomico`, `_run`/`_exe_sistema`, `is_admin`).

Ou seja: o núcleo é a base, os domínios (jogos, otimização, saúde) ficam sobre ele, e a interface é a última camada. A interface **não** chama PowerShell nem grava no registro diretamente: sempre passa pelas funções do domínio.

### 2.3 Fluxos principais

**Verificar e instalar drivers** [relatado em COMO-FUNCIONA; nomes conferidos no código]

1. `inventario()` — PowerShell/WMI: fabricante, modelo, SKU, placa-mãe, BIOS, build e, por dispositivo, Hardware IDs e driver em uso.
2. Fontes, em ordem de confiança: catálogo do fabricante do PC (`fonte_lenovo`, `fonte_dell`, `fonte_hp`), site oficial da peça (`fonte_nvidia`, `fonte_amd`), Windows Update (`fonte_wu`) e Catálogo da Microsoft (`fonte_catalogo`).
3. `avaliar()` classifica cada dispositivo (SEM DRIVER, INSTALAR, SUBSTITUIR, ATUALIZAR, VERIFICAR, GENÉRICO, OK) usando `id_match`, `especificidade`, `estavel` e as regras por tipo de peça.
4. `baixar_um()` baixa por HTTPS, confere hash e assinatura Authenticode; `instalar_um()` executa o instalador por **lista de argumentos, sem shell** (`_argv_seguro`), depois `conferir_versao()`.

**Ajuste de otimização (transacional)** [relatado em CHANGELOG 1.6.1 e COMO-FUNCIONA]

1. `dp.trabalho_exclusivo()` garante que só uma operação roda no programa inteiro.
2. O valor original de cada chave é gravado no backup **antes** da primeira alteração.
3. Aplica; se uma etapa falhar, devolve o que já tinha mudado; se a volta também falhar, o backup fica para o botão *Desfazer*.
4. Backup corrompido é tratado como erro e preservado (nunca sobrescrito por "vazio").

**Interface e threads** [conferido]

Cada aba roda o trabalho longo em uma thread própria (`Aba.trabalhar`) e manda eventos para uma fila; o `_poll` da thread da interface esvazia a fila e atualiza a tela. Assim a janela nunca trava esperando PowerShell ou download.

### 2.4 Estado em disco e rede [relatado em SECURITY.md e COMO-FUNCIONA.md]

- `%LOCALAPPDATA%\DriverPrecision\` — cache das fontes, última verificação, relatório e backup da otimização.
- Só HTTPS, sem redirecionamento para HTTP; domínio conferido para NVIDIA e AMD; XML dos catálogos sem DTD/entidades e com limite de tamanho.
- O que sai da máquina (Hardware IDs, modelo, identificadores de produto) está tabulado em [SECURITY.md](SECURITY.md#rede).

## 3. Rust: Linux e a base do Windows

### 3.1 Crates [conferido]

Workspace em `Cargo.toml`, na raiz do repositório, com os crates em `crates/` (desde 11/12/2026; antes ficava em `linux/`) — versão única `0.4.0`, herdada por todos; `resolver = 2`; release com LTO, `strip` e `panic = "abort"`. O empacotamento do `.deb` e as ferramentas do Linux continuam em `linux/`.

| Crate | Arquivos | Responsabilidade | O que não faz |
|---|---|---|---|
| `dp-core` | `lib.rs` (671) | `Nivel`, `Resultado`, `Acao`, `Ajuste`, `Relatorio` e regras puras (limiar de espaço em disco, de memória, saúde e ciclos de bateria). `Acao` é a lista fechada do que o app sabe fazer por um item, com o texto do botão, da confirmação e da mensagem de sucesso; `Ajuste` é a lista fechada dos 8 ajustes da tela Otimização, com risco, se pede senha, se tem reverso e o estado atual (`Ativo`, `Padrão`, `Parcial`, `Inaplicavel`). | Nenhuma chamada de sistema; não depende de `dp-platform`. |
| `dp-platform` | `lib.rs` (242), `linux/mod.rs` (437), `linux/checks.rs` (2.806), `linux/otimizacao.rs` (1.609), `linux/paginas.rs` (297), `windows/**` | A trait `Fonte` e o Linux sobre ela: as 17 verificações de Saúde (o SMART, desde a 0.3.0, pelo udisks2 — [D-22](DECISIONS.md#d-22)), os 8 ajustes e as leituras de Otimização (`OtimizacaoLinux`, `PaginaOtimizacao`) e os coletores de Drivers e Jogos. `comando_privilegiado(Acao)`, `comando_privilegiado_lote(&[Acao])` e `comando_desfazer(&[Ajuste])` são a única tradução de ação para verbete do helper. Os ajustes da sessão são gravados pela trait `Preferencias` (produção: `Gsettings`), só com esquema, chave e valor de `AJUSTES_USUARIO`, com o valor de antes guardado em `~/.config/driverprecision/ajustes.json` (`RegistroUsuario`). No Windows, a base, as regras e o I/O do port (seções 3.5 e 3.6). | Nada de interface; nada com privilégio. |
| `dp-janela` | `lib.rs`, `janela.rs` + `janela/testes.rs`, `tabela.rs`, `log.rs`, `linux/{mod,paginas,pedidos,threads}.rs`, `windows/{mod,paginas,dados,etapas,threads}.rs` | **A janela do app, uma só para os dois sistemas** ([D-31](DECISIONS.md#d-31)): menu lateral, cabeçalho, tabela com caixinhas, barra de seleção, linha de estado, botões fixos na base, a janela *Detalhes* e o diálogo de confirmação. O que muda fica atrás da trait `Plataforma` (`info`, `ler`, `contagem`, `pedido`, `extras`/`extra`); `Leitura.dados` carrega o que cada plataforma leu. O Linux preserva o comportamento da 0.4.0; o Windows tem as cinco páginas e chama o `dp-platform::windows`. | Regras de decisão (elas ficam na plataforma) e nada com privilégio. |
| `driverprecision` | `main.rs`, `linux.rs`, `cli.rs` | O binário do usuário, fino: no Linux escolhe a janela (`dp-janela` + `PlataformaLinux`) ou as páginas da linha de comando; no Windows escolhe a janela (`dp-janela` + `PlataformaWindows`, reabrindo elevado pelo UAC) ou o CLI `scan`/`auto`/`baixar`/`instalar`. A feature `gui` (padrão) liga a janela. | Regras e ações privilegiadas. |
| `dp-priv` | `main.rs` (2.453) | `driverprecision-priv`: o único binário que roda com privilégio. Lista fechada de ações: pacotes do `apt-get`, firmware (`fwupdmgr`), TRIM (`fstrim`), swappiness (`sysctl` + arquivo em `/etc/sysctl.d`), TRIM semanal (`fstrim.timer`), perfil de energia (`powerprofilesctl`), limpeza do cache do apt, do cache DNS e dos temporários, destravamento de impressão (CUPS), `lote` (várias ações, uma senha) e `desfazer [ACAO...]`, com registro para desfazer; a parte que decide é testada com um executor falso. | Qualquer coisa fora da lista fechada. |

### 3.2 A trait `Fonte` — o ponto de teste [conferido]

Toda leitura do sistema passa por `dp_platform::Fonte`:

```rust
fn ler(&self, caminho: &str) -> io::Result<String>;
fn listar(&self, diretorio: &str) -> io::Result<Vec<String>>;
fn comando(&self, programa: &str, args: &[&str]) -> io::Result<Saida>;   // sem shell, 20 s de timeout
fn espaco(&self, caminho: &str) -> io::Result<Espaco>;
fn tamanho(&self, diretorio: &str) -> u64;
fn home(&self) -> Option<PathBuf>;
```

`FonteReal` é a implementação de produção. Os testes usam uma `FonteFalsa` com as saídas reais das ferramentas gravadas como texto, então **cada verificação é testável em qualquer máquina**, sem root e sem depender do estado do computador. Para somar uma verificação nova: escreva a função recebendo `&dyn Fonte`, registre-a em `VERIFICACOES` e acrescente um caso com uma saída falsa.

Ferramentas externas invocadas pela leitura [conferido]: `dpkg-query`, `ubuntu-drivers`, `pro` (Ubuntu Pro), `timedatectl`, `systemd-analyze`, `systemctl`, `powerprofilesctl`, além de `fwupdmgr`, `lsblk`, `journalctl` e, desde a 0.3.0, `busctl` (consulta ao udisks2, que lê o SMART dos discos); desde a 0.4.0, `gsettings get` lê os três ajustes da sessão e `resolvectl`, `lpstat` e `systemd-tmpfiles` são consultados para saber se há reparo a oferecer. Ferramenta que não existe ou não responde vira **"não se aplica"**, nunca "OK".

### 3.3 Fluxos

**Leitura (livre, sem senha)** [conferido]

```
janela (dp-janela)  ou  CLI (main.rs: saude | drivers | jogos | otimiza [--json])
        │
        ▼
SaudeLinux / DriversLinux / JogosLinux / OtimizacaoLinux   (dp-platform::linux)
        │  chamam a trait Fonte
        ▼
FonteReal: arquivo, listagem, comando sem shell (20 s), espaço em disco
        │
        ▼
Resultado ──► Relatorio (dp-core: níveis e contagem do resultado geral)
```

Na janela, as verificações rodam em threads e entregam o resultado por canal (`mpsc`); a janela só desenha o estado e pede um novo quadro quando o estado muda durante o desenho (`Janela::assinatura()` comparada antes e depois de `desenhar`). O estado ativo de cada página é função dos dados, não de efeitos colaterais no desenho.

**Ação privilegiada (pede senha)** [conferido, exceto onde indicado]

```
botão "Instalar N ..." / "Atualizar firmware" / "Aplicar N ajuste(s)" / "Desfazer" / reparo da Saúde
        │  diálogo de confirmação (egui::Modal): Cancelar, ESC ou clicar fora fecha | Continuar segue
        │  std::process::Command::new("pkexec") /usr/bin/driverprecision-priv <verbete> [args...]
        ▼
polkit: ação com.driverprecision.priv (auth_admin_keep) — senha do usuário
        ▼
driverprecision-priv (dp-priv)
   instalar PACOTE... │ firmware │ lote ACAO+ACAO... │ desfazer [ACAO...] │ ajuda
   (dentro do lote ou sozinhos: trim │ swappiness VALOR │ apt-limpar │ dns-limpar │ tmp-limpar │
    impressao-destravar │ trim-semanal │ perfil-desempenho)
        │  valida os argumentos (pacotes: letras, dígitos e . + - _ :; 1 a 20; lote: 2 a 20 ações conferidas antes da primeira)
        │  registra a ação em /var/lib/driverprecision/acoes.json
        ▼
   apt-get install -y -- PACOTE...  │  fwupdmgr update  │  fstrim -av
   sysctl -q -p /etc/sysctl.d/99-driverprecision.conf  │  apt-get clean
   systemctl enable --now fstrim.timer  │  powerprofilesctl set performance
   resolvectl flush-caches  │  systemd-tmpfiles --clean  │  cancel ID... + cupsenable NOME...
```

Da marcação da tela até o verbete (0.4.0):

```
linhas marcadas (caixinha)  →  pedido_aplicar() / pedido_desfazer() …   (dp-janela::linux/pedidos.rs, funções puras, testadas)
        │  só conta o que ainda dá para aplicar (EstadoAjuste::aplicavel); ajustes do sistema primeiro, sessão depois
        ▼
Confirmacao { etapas: [Senha(args, n), Sessao(ajustes, desfazer)] }
        │  Continuar → etapa Senha: comando_privilegiado_lote(&acoes) → ["lote", "swappiness-10+trim-…"]
        │               ou comando_privilegiado(acao) / comando_desfazer(&ajustes) → ["desfazer", "trim-semanal"]
        ▼
pkexec → helper; a saída vai para a janela "Detalhes" (log ao vivo)
        ▼
etapa Sessao (sem senha): aplicar_usuario() grava com Preferencias (gsettings set) depois de guardar o valor de antes
```

A janela não sabe nenhum comando do sistema: só os enums `Acao` e `Ajuste`, traduzidos pelas três funções de `dp-platform` (conferidas por teste). Um verbete novo exige variante nova no enum, a tradução correspondente e o caso em `atender` (helper). A linha de comando não executa nada: `saude` só imprime que a ação existe na janela e `otimiza` lista os ajustes com o estado atual. Os reparos da Saúde são um caso particular: o botão fixo da área *Reparos* gera a mesma `Confirmacao` com uma etapa `Senha` de um verbete só.

Intenção do desenho: a janela e a linha de comando **nunca** têm privilégio; só o helper tem, e ele só aceita a lista fechada. O plano de desfazer inverte `instalar` ↔ `remover` em ordem inversa do registro e devolve o swappiness ao valor anterior (removendo o arquivo do DriverPrecision), religa ou desliga o `fstrim.timer` como estava e devolve o perfil de energia anterior; firmware, TRIM e as limpezas não têm reverso. Com nomes (`desfazer trim-semanal perfil-desempenho`), só essas ações são desfeitas e o resto continua no registro. **Sem registro, nada executa** — em todas as ações. A ação que o programa chamado recusou (código de saída diferente de zero) sai do registro; se o processo morrer no meio, a entrada fica. O *Desfazer* tira do registro o que desfez e deixa nele só a etapa que falhou.

Limites de cada ação nova (v0.3.0): `swappiness` só aceita 0 a 100 e é **recusada** quando um arquivo de sysctl aplicado depois do nosso (`/etc/sysctl.conf` ou um `.conf` de nome posterior, em `/etc`, `/run` ou `/usr/lib/sysctl.d`) já define o valor — a ordenação é comparada como texto **[hipótese: o systemd usa `strverscmp`, que só difere disso com sequências de dígitos]**; se o arquivo do DriverPrecision já existe sem entrada no registro, também recusa. `impressao-destravar` só cancela trabalhos de impressoras **paradas** (`lpstat -p` lido com `LC_ALL=C`) e só religa essas. `tmp-limpar` é o que o `systemd-tmpfiles-clean.timer` já roda todo dia. Na 0.4.0: `trim-semanal` guarda no registro se o `fstrim.timer` estava desligado, para o desfazer desligar de novo; `perfil-desempenho` guarda o perfil anterior e, no desfazer, só devolve ao `powerprofilesctl` um nome na forma esperada (letras minúsculas, dígitos e traço, até 32); `lote` confere o pedido inteiro antes da primeira ação. Os ajustes da sessão só gravam `esquema`, `chave` e `alvo` da lista fechada `AJUSTES_USUARIO`, ou o valor original que o próprio app guardou (`valor_valido`); se o registro do usuário não pode ser lido, o ajuste da sessão não é aplicado. As consultas cuja saída o helper lê passam pela trait `Executor::consultar` (sempre `LC_ALL=C`); as ações que a pessoa vê passam por `Executor::rodar`.

> **Histórico (achado de 10/12/2026):** a implementação de `dp-priv` na v0.2.1 **não cumpria** parte deste contrato — repassava ao `apt-get` os verbos em português, invertia a direção duas vezes no desfazer, não zerava o registro e ignorava falha de registro em `firmware`/`trim`. Corrigido na v0.2.2 **[conferido por reprodução antes e depois]**. Detalhes em [TROUBLESHOOTING.md](TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam).
>
> **Como é testado sem privilégio:** `atender_em(args, caminhos, executor)` recebe todos os caminhos do sistema (registro, pastas de sysctl, valor do swappiness) e um `Executor`; o binário real passa os caminhos de produção e `Real` (`Command` sem shell). Os 43 testes de unidade passam pastas temporárias e um executor que só anota as chamadas e devolve saídas gravadas. `ferramentas/reproducao_dp_priv.sh` faz o mesmo com o binário compilado e programas falsos no `PATH`. O CI roda esses testes, mas não executa o `pkexec` — a chamada pela janela, com a senha, só é validada em uso.

### 3.4 Linha de comando e empacotamento [conferido]

- `driverprecision` sem argumentos abre a janela (feature padrão `gui`); `--no-default-features` compila só a linha de comando, sem depender de X11/Wayland.
- `linux/pacote.sh` monta o `.deb` só com `dpkg-deb`: `usr/bin/driverprecision`, `usr/bin/driverprecision-priv`, `.desktop`, ícones, política do polkit, README e licença. A versão vem do `Cargo.toml` (`cargo metadata`), então não diverge do código.
- O `.deb` 0.4.0 declara dependência de `libc6 (>= 2.39)`, `libgcc-s1`, `libx11-6`, `libxcb1`, `libxkbcommon0`, `libxkbcommon-x11-0`, `libwayland-client0`, `libfontconfig1`, `polkitd` e `procps` **[conferido em 11/12/2026, montagem local]**.

### 3.5 Base do Windows em Rust (etapas 2 a 8) [conferido em 14/12/2026]

O port do Windows ([D-25](DECISIONS.md#d-25)) começou pela base que não muda com a tela: `crates/dp-platform/src/windows/`, com as regras copiadas do Python 3.12.3 e o I/O real atrás de traits ([D-26](DECISIONS.md#d-26)). A etapa 3 acrescentou as **regras de driver** em `crates/dp-core/src/windows/drivers.rs` (sem I/O) e as **sete fontes** em `crates/dp-platform/src/windows/fontes/`, atrás da trait `Acesso` ([D-27](DECISIONS.md#d-27)). A etapa 4 trouxe o **catálogo dos 52 ajustes e as regras de otimização** para `crates/dp-core/src/windows/otimizacao/` e o **motor com backup** para `crates/dp-platform/src/windows/otimizacao/`, com a trava de operação em `windows/trabalho.rs` ([D-28](DECISIONS.md#d-28)). A etapa 5 acrescentou os **23 componentes de jogos** e a **Saúde do PC** (diagnóstico, avaliação e os 7 reparos): as regras puras em `dp-core/src/windows/jogos.rs` e `saude.rs`, e a leitura/reparos em `dp-platform/src/windows/jogos.rs` e `saude.rs` ([D-29](DECISIONS.md#d-29)). A etapa 6 fechou o **download com hash e assinatura**, a **instalação de drivers e componentes**, o **inventário/scan/relatório** e a **linha de comando `scan`, `auto`, `baixar` e `instalar`**: as decisões puras (inventário, estado, HTML, resumo, códigos de saída, `PS_WU_INSTALL`, `conferir_versao`) ficaram no `dp-core` e os bytes/processos (ZIP, MD5/SHA-256, download, `expand.exe`, `pnputil`/`msiexec`, PowerShell e `ShellExecuteW`) no `dp-platform` ([D-30](DECISIONS.md#d-30)). A etapa 7 fechou a **janela**: `crates/dp-janela` passou a ser comum aos dois sistemas, com as cinco páginas do Windows em `windows/` — `dados.rs` e `paginas.rs` puros (marcação, contagem, pedidos, colunas, textos, origem do driver, ordem da Saúde) e `etapas.rs`/`threads.rs` só no Windows, onde a leitura chama o `scan`, o `verificar` dos Jogos, o motor da Otimização e o diagnóstico da Saúde e os pedidos executam a instalação e os reparos ([D-31](DECISIONS.md#d-31)). O binário do Windows, sem argumentos, abre a janela e reabre elevado pelo UAC; `--no-default-features` continua compilando só o CLI. A etapa 8 fecha o port com a **integração em Windows real** reescrita em Rust (`crates/dp-platform/tests/integracao_windows.rs`, dez grupos `#[ignore]`), os workflows **Integração em Windows real (Rust)** (2022/2025, smoke do `.exe`) e **Release (Windows, Rust)** (tag própria `windows-vX.Y.Z`, portão no CI), e o `.exe` com **ícone, versão e manifesto** embutidos por `crates/driverprecision/build.rs` + `winres` (só no Windows) — o manifesto pede `requireAdministrator` ([D-32](DECISIONS.md#d-32)).

| Módulo | O que tem | I/O real |
|---|---|---|
| `texto.rs` + `texto/tabelas.rs` | `repr` de `str`/`bytes`/lista, `strip`/`isspace` do Python, `unescape`, decodificação `utf-16le`/`cp850`/`base64`, normalização NFKC para a conferência do *netloc* | — |
| `registro.rs` | a trait `Registro` (`get`, `set`, `delete`, `subkeys`), `dados_do_valor`/`de_bytes` com os tipos do `winreg` e, desde a etapa 4, `Raiz`/`Valor` reexportados do `dp-core` | `RegistroReal` (`RegCreateKeyExW`/`RegQueryValueExW`/`RegDeleteValueW`, visão 64 bits) |
| `comandos.rs` | `Opcoes`, `Execucao`, a trait `Comandos` (lista de argumentos, sem shell, timeout, ambiente filtrado) | `ComandosReal` (`CreateProcess` via `std::process`, sem janela) |
| `arquivos.rs` | gravação atômica e leitura tolerante (o backup e o cache do app) | `ArquivosReal` |
| `rede/url.rs` | `urllib.parse`: `urlsplit`/`urlparse` com `_splitnetloc`, `_checknetloc` e IPv6, `urljoin`, `quote`/`quote_latin1`/`unquote`, `url_valida` | — |
| `rede/glob.rs` | `fnmatch`/`translate` (listas, faixas esquisitas, `normcase` do Windows) | — |
| `rede/mod.rs` | proxy do ambiente e do registro, `no_proxy`, `_parse_proxy`, `ProxyHandler`; pedido HTTP e redirecionamento seguro, `http_get` com 3 tentativas e pausa injetável | `TransporteReal` (`ureq` com as raízes do Windows) |
| `falso.rs` | `RegistroFalso`, `ComandosFalso`, `TransporteFalso` e `AcessoFalso` (cache, respostas por URL, `.cab` e PowerShell) para os testes | — |
| `fontes/mod.rs` | trait `Acesso` (`cache_ler`/`cache_gravar`/`cache_apagar`, `baixar`, `baixar_para`, `postar`, `expandir`, `expandir_cab`, `assinatura`, `powershell`, `amd_versao_instalada`), `cached`, `cab_xml`, `id_match`, `no_dominio`, leitura de XML (`xml_texto` recusa DTD/entidades e decodifica UTF-8/UTF-16; `documento`; helpers `filho`/`filhos`/`descendentes`/`texto_de`/`texto_ou`/`texto_filho`/`atributo`) | `AcessoReal` (`Pastas.cache`, `http_get`, `expand.exe`, PowerShell) |
| `fontes/{lenovo,dell,hp}.rs` | catálogo por Machine Type, `CatalogPC.cab` por SKU e `platformList.cab`/referência por Platform ID | — (via `Acesso`) |
| `fontes/{nvidia,amd,wu}.rs` | lista de séries/produtos e `AjaxDriverService`; `version.json` + detalhes WHQL; JSON do Windows Update | — (via `Acesso`) |
| `fontes/catalogo.rs` | busca textual no Catálogo, detalhe com a lista oficial de Hardware IDs, `alvo_catalogo` e o limite de buscas | — (via `Acesso`) |
| `../dp-core/.../otimizacao/catalogo.rs` | os 52 ajustes como dados (risco, perfis, `reg`, `pc`/`pcs`, PowerShell, boot, hibernação, `guardar`, `depois`, `nao_desfaz`) | — |
| `../dp-core/.../otimizacao/mod.rs` | `por_id`, `do_perfil`, `ordem_cats`, `controlado_pela_ti`/`bloqueado`, sonda de hibernação, `ps_ativo`, `bcd_ligado`, `Ambiente`, `Estado` | — |
| `otimizacao/mod.rs` | `Motor`: backup write-ahead, `estado`, `aplicar`/`desfazer`, `original`, `mudancas`, `restaurar_original`, `listar`, `aplicados`, `aguardando_reinicio` | `SistemaReal` (`powercfg`, `bcdedit`, `manage-bde`, registro, arquivos, relógio) |
| `otimizacao/backup.rs` | o `otimizacao_backup.json` do Python: `Backup`, `Entrada`, `RegOriginal`, `EnergiaOriginal` | — |
| `otimizacao/sistema.rs` | a trait `Sistema` (registro, comandos com `rodar_com`/`rodar_em`, arquivos, ambiente, bateria, hibernação, relógio, dormir, log) e o `SistemaFalso` | `SistemaReal` só no Windows |
| `../dp-core/.../jogos.rs` | os 23 componentes como dados, `por_id`, `pendentes`, `Item` e as decisões puras das verificações (`vc14`, `dll`, `desinstalador`, `directx`, `net35`, `net48`, `desktop`, `xna`, `openal`, `webview2`, `vulkan`, `directplay`) | — |
| `../dp-core/.../saude.rs` | o `PS_DIAG`, `avaliar` (Situação `OK`/`ATENÇÃO`/`PROBLEMA`/`INFO`), os 7 `REPAROS`, `ultima_frase` e `sfc_nao_corrigiu` | — |
| `jogos.rs` | `verificar`: registro, arquivos (`Sysnative`/`SysWOW64`/`Program Files`), lista de desinstalação, versões do .NET Desktop e DirectPlay pelo PowerShell; `baixar`, `assinatura_ok`, `extrair_zip`, `instalar_um`/`instalar` (DISM, MSI, DirectX, OpenAL e EXE) | `Sistema`/`Acesso` |
| `saude.rs` | `diagnostico` (PowerShell 300 s), `executar` (7 reparos, dentro de `Trabalho`) e `limpa_temp` | `Sistema` |
| `trabalho.rs` | `Trabalho` (uma operação por vez, reentrante na mesma thread, exclusiva entre threads), `trabalho_gui` | — |
| `../dp-core/.../inventario.rs` | o `PS_INVENTARIO` copiado byte a byte, `inventario_de_json` e a normalização do Python (inclusive os `null` que o PowerShell devolve), `Computador`/`Dispositivo` | — |
| `../dp-core/.../relatorio.rs` | `DataHora`, `Estado`, `resumo_console`, `relatorio_html`, `recomendados`, `avisos_site_fabricante`, `achar_cands`, `Fonte` | — |
| `../dp-core/.../instalacao.rs` | `RC_OK`/`RC_REBOOT`, `codigos`, `comando_do`, `argv_bruto`, `exe_sistema`, `comando_catalogo`, `PS_WU_INSTALL`/`script_wu`/`ler_resultado_wu`, `conferir_versao`, `assinatura_invalida` | — |
| `hash.rs` | SHA-256 e MD5 dos arquivos | — |
| `zip.rs` | leitor/extração segura de ZIP (`flate2` + `crc32fast`): caminho, link simbólico, tamanho e CRC | — |
| `download.rs` | `pasta_do_cid`, `urlencode`, `url_download_catalogo`, nome confinado, `baixar_um` (hash e Authenticode) | `Acesso` |
| `inventario.rs` | `inventario` pelo `PS_INVENTARIO` (180 s) | `Sistema` |
| `scan.rs` | `scan`: inventário, as sete fontes, `avaliar`, ordem, `ultimo_scan.json`, HTML, resumo e `abrir_relatorio` (`ShellExecuteW`) | `Sistema`/`Acesso` |
| `instalacao.rs` | `argv_seguro`, `ponto_restauracao`, `instalar_um` (WU, NVIDIA, Catálogo/`pnputil`, Lenovo, Dell, HP), `instalar_lista`, `conferir_versao_instalada` | `Sistema`/`Acesso` |
| `relogio.rs` | `agora()` (`GetLocalTime`; UTC fora do Windows) | — |

Regras de desenho:

- **O módulo `windows` compila em qualquer sistema.** Só `RegistroReal`, `ComandosReal`, o `IsUserAnAdmin` real e o `TransporteReal` são `#[cfg(windows)]`; por isso as regras e os vetores rodam no CI do Linux e na máquina do mantenedor.
- **A paridade vem do fonte, não da memória.** Os testes foram gerados contra o Python 3.12.3: 3.945 vetores de `urllib.parse`/`url_valida`, 31.500 de fuzz de URL, 15.000 de `fnmatch` e 4.173 de proxy/registro/`_parse_proxy` na etapa 2, mais 2.214 vetores do núcleo de drivers e 908 das fontes na etapa 3, e os contratos de backup, exclusividade, otimização e escritório reescritos na etapa 4; na etapa 5 foram reescritos os contratos de Jogos e da Saúde, com `PS_DIAG` conferido byte a byte; na etapa 6 entraram os testes do inventário, do download confinado, do ZIP seguro, da assinatura, da instalação (DISM/MSI/EXE) e do scan — todos iguais. Os geradores ficam fora do repositório (o CI Python exige só os `.py` do app); a receita está no próprio teste.
- **A versão e o `User-Agent`** vêm de `CARGO_PKG_VERSION` (`0.4.0`), não do `VERSION` do Python (`1.6.1`); o port em Rust publica na tag própria `windows-v0.4.0` e o Python continua sendo a versão publicada do Windows ([D-32](DECISIONS.md#d-32)).
- **O mapa de ambiente chega em maiúsculas**, como o `os.environ` do Windows; o `std::env::vars` do Rust preserva a caixa, então quem monta o mapa precisa aplicar `upper` (o `getproxies_environment` do Python conta com isso).
- **As fontes não decidem nada.** Elas só preenchem `Candidato`; quem escolhe é `avaliar` no `dp-core`, com os mesmos vetores no Windows e no Linux.
- **O backup é write-ahead.** A entrada do ajuste é gravada antes da primeira alteração e o arquivo só é apagado no fim; uma falha no meio deixa o backup íntegro para desfazer. É o mesmo contrato de `test_integridade.py`.
- **Uma operação por vez.** `Trabalho` é reentrante na thread que já está aplicando (os lotes da interface) e recusa outra thread com a mensagem do Python.
- **A linha de comando do Windows** é o mesmo binário `driverprecision`, compilado com `--no-default-features` (o `main.rs` escolhe `linux.rs` ou `cli.rs` por `cfg`; a janela vem de `dp-janela` e só entra com a feature `gui`, que é a padrão). Sem argumentos, no Windows, o binário reabre elevado pelo UAC e abre a janela. O `scan` recebe a hora do chamador (no Windows, `GetLocalTime`; fora dele, UTC) para o estado ser determinístico nos testes.
- **O que ainda não existe:** a validação do port numa máquina Windows de uso (a integração roda no GitHub Actions) e a publicação da `windows-v0.4.0`, feita pela tag depois do merge do PR #30.

## 4. Integração contínua e releases [conferido nos workflows]

| Workflow | Nome no GitHub | Dispara quando | O que faz |
|---|---|---|---|
| `ci.yml` | CI | push em `main` e **todo pull request** | **Ubuntu 24.04**: `ruff format --check`, `ruff check`, `mypy` (como win32), Bandit, `pip-audit`, testes com cobertura (piso 40%). **Windows**: compila os 7 módulos e roda os testes no Python 3.10, 3.12 e 3.13; no 3.12 confere os hashes do `requirements-build.txt`. |
| `integracao.yml` | Integração (Windows real) | push em `main` que toque em `driverprecision*.py`, `tests/**`, `assets/**`, `requirements-build.txt` ou nos workflows de integração/release; ou manual | Roda `tests/integracao_windows.py` em `windows-2022` e `windows-2025`: aplicar e desfazer cada ajuste, instalar componentes, consultar os catálogos, abrir a janela e o `.exe`. |
| `integracao-rust.yml` | Integração em Windows real (Rust) | push em `main` que toque em `crates/**`, `Cargo.toml`, `Cargo.lock` ou `assets/**`; PR com a etiqueta `integracao`; ou manual | Roda o `crates/dp-platform/tests/integracao_windows.rs` em `windows-2022` e `windows-2025`, um grupo por passo (`otimiza`, `jogos`, `links`, `drivers`, `oem`, `pecas`, `nvidia`, `amd`, `sites`, `saude`), com `REPAROS_LONGOS=1` só quando a Saúde mudou; no fim compila o `.exe` e confere que a janela abre, guardando o print. |
| `release.yml` | Release | depois da Integração concluída em `main`; tag `v*.*.*`; ou manual | **Portão** (CI e Integração aprovados no commit ou em até 6 ancestrais, comparando `headSha` localmente, com 6 tentativas de 30 s) → testes → PyInstaller → `.exe`, `.zip` do código-fonte e `SHA256SUMS.txt` → cria a tag `vX.Y.Z` e a release. Pula se a release já existe. |
| `rust.yml` | Rust (Linux) | push em `main` e PR que toquem em `crates/**`, `Cargo.toml`, `Cargo.lock`, `assets/**`, `linux/**` ou no próprio workflow; ou manual | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, build com e sem a janela, as 4 páginas no runner, recusa de injeção no helper, e o `.deb` montado e conferido. |
| `rust-windows.yml` | Rust (Windows) | mesmos caminhos do `Rust (Linux)` | `cargo fmt --check`, `cargo clippy --all-targets -p dp-core -p dp-platform -p dp-janela -p driverprecision -- -D warnings` (a janela com as features padrão) e o clippy/teste do CLI com `--no-default-features`; `cargo test` em `windows-latest`. |
| `release-linux.yml` | Release (Linux) | tag `linux-v*.*.*` ou manual | **Portão** (Rust aprovado no commit ou em ancestral) → `.deb` + `SHA256SUMS.txt` → release `linux-vX.Y.Z` se ainda não existir. |
| `release-windows-rust.yml` | Release (Windows, Rust) | tag `windows-v*.*.*` ou manual | **Portão** (`Rust (Windows)` e `Integração em Windows real (Rust)` verdes **no mesmo commit**) → testes e `cargo build --release` → `DriverPrecision.exe` + `SHA256SUMS.txt` → notas das linhas `(windows-vX.Y.Z)` do CHANGELOG → release prévia `windows-vX.Y.Z` se ainda não existir. |

Consequências práticas desse desenho:

- Um commit que só muda documentação **não** dispara `Integração` nem `Rust (Linux)` (filtro de caminho) — por isso os portões aceitam CI aprovado num ancestral.
- `gh run list --commit SHA` devolve vazio neste repositório; os portões comparam o `headSha` localmente. Não "corrija" isso voltando a usar `--commit`.
- Um PR que toque `crates/**`, `Cargo.toml`, `Cargo.lock`, `assets/**` ou `linux/**` (inclusive `linux/README.md`) roda o CI do Rust, no Linux e no Windows (filtro de caminhos).
- O CI do Windows compila a janela (`dp-janela`) e o binário `driverprecision` com as features padrão, e mantém o CLI com `--no-default-features`; o `dp-priv` continua sendo só do Linux.
- O `.exe` do Windows (Rust) e o `.deb` do Linux só saem depois do CI verde correspondente; cada um tem release própria (`windows-vX.Y.Z` e `linux-vX.Y.Z`) porque as versões caminham em ritmo diferente, e a release do app em Python (`vX.Y.Z`) segue sendo a versão publicada do Windows ([D-32](DECISIONS.md#d-32)).

## 5. Dependências [conferido nos arquivos de configuração]

| Onde | Dependências |
|---|---|
| Programa Windows | **Nenhuma** fora da biblioteca padrão (regra do projeto). |
| Build do `.exe` | `pyinstaller==6.11.1`, `pillow==13.0.0` e as dependências condicionais do Windows (`pefile`, `pywin32-ctypes`…), todas com hash em `requirements-build.txt` (`pip install --require-hashes`). |
| Qualidade (CI) | `ruff==0.14.14`, `mypy==2.4.1`, `bandit==1.9.4`, `coverage==7.18.0`, `pip-audit==2.10.1` (`requirements-dev.txt`). |
| Rust | `eframe 0.38` e `image 0.25` em `dp-janela` (a janela dos dois sistemas), `regex 1` em `dp-janela` (a origem do driver), `egui_system_font_provider 0.38` só em dev-dependency (os testes da janela usam as fontes do sistema, como o eframe). No `dp-platform`: `libc`, `serde` e `serde_json` só no Linux; `windows-sys 0.61` (Foundation, Security, Registry, Threading, Shell) e `ureq 3.6` (`native-tls-no-default`, raízes do Windows) só no Windows; no `dp-core`, `regex 1` (as regras de driver) e, só em dev, `serde_json`; no `dp-platform`, `regex 1`, `roxmltree 0.20`, `sha1 0.10` e `sha2 0.10` para os catálogos e o cache; em `driverprecision`, `winres 0.1` como build-dependency só do Windows (ícone, versão e manifesto do `.exe`). Versões exatas travadas em `Cargo.lock`. |
| Sistema (Linux, em tempo de execução) | `apt-get`, `pkexec`/polkit, `dpkg-query`, `systemctl`, `timedatectl`, `systemd-analyze`, `powerprofilesctl`, `sysctl`, `gsettings` (ler e gravar os três ajustes da sessão, sem senha); opcionais: `fwupdmgr`, `ubuntu-drivers`, `pro`, `resolvectl` (limpar o cache DNS), `systemd-tmpfiles` (limpar temporários), `lpstat`/`cancel`/`cupsenable` (destravar impressão). |
| Sistema (Linux, para compilar a janela) | `pkg-config`, `libx11-dev`, `libxcb1-dev`, `libxkbcommon-dev`, `libwayland-dev`, `libxkbcommon-x11-dev`, `libfontconfig1-dev`. |
| Sistema (Windows) | PowerShell, WMI, `powercfg`, `bcdedit`, `expand.exe`, `pnputil`, `msiexec`, Windows Update (API WUA). |

As ações do GitHub estão fixadas por **hash de commit** nos workflows (não por tag móvel).

## 6. Decisões arquiteturais

As decisões e as alternativas que ficaram para trás estão em [DECISIONS.md](DECISIONS.md). As que mais afetam o dia a dia:

1. **Regras fora do sistema operacional.** No Windows, os ajustes são dados e o motor é genérico; no Rust, `dp-core` não faz chamada de sistema e toda leitura passa por `Fonte`. É isso que permite testar tudo sem a máquina real.
2. **Privilégio pelo menor pedaço possível.** No Windows, o programa inteiro sobe para administrador (UAC); no Linux, só `driverprecision-priv` tem privilégio, com lista fechada de ações.
3. **Contratos viram testes.** No Windows, `tests/test_integridade.py` (38 testes) é a especificação da reescrita; no Rust, cada verificação tem um caso com `FonteFalsa`.
4. **Release com portão.** Nada é publicado sem CI aprovado no commit que mudou o código.

## 7. Onde mexer com cuidado

- `driverprecision.py` — funções de rede e de execução (`urlopen_seguro`, `_url_valida`, `_xml_seguro`, `_argv_seguro`, `_run`, `_exe_sistema`): qualquer mudança precisa de teste em `tests/test_integridade.py`.
- `driverprecision_otimiza.py` — ordem *gravar backup → aplicar → conferir*: inverter essa ordem quebra a garantia de desfazer.
- `crates/dp-priv/src/main.rs` — roda como root; qualquer ação nova entra na lista fechada de `atender`, com validação de argumento, teste de recusa e teste do caminho feliz pelo `Executor` falso. A janela mostra só a **última linha de stderr** quando a ação falha: escreva o erro inteiro nela.
- `.github/workflows/release*.yml` — o portão é a barreira que impede publicar build sem CI; os PRs #9, #10 e #11 (08/12/2026) foram correções nele. Veja [TROUBLESHOOTING.md](TROUBLESHOOTING.md#release-não-sai-o-portão-negou).
- `assets/` — `logo_88.png` é embutido no binário Linux (`include_bytes!`) e `logo*.png`/`logo.png` vão no `.deb`; `icone.ico` é o ícone do `.exe`.
