# Solução de problemas

Problemas conhecidos, sintomas, causa confirmada, solução testada e como recuperar. Cada item diz se a causa e a solução foram verificadas.

- **[conferido]** — reproduzido ou verificado em 10/12/2026.
- **[relatado]** — descrito no [CHANGELOG](CHANGELOG.md) ou no pull request citado; não foi reexecutado nessa data.
- **[não corrigido]** — a causa é conhecida, mas a correção ainda não foi feita.
- **[corrigido na vX.Y.Z]** — a correção foi publicada nessa versão; o item fica para quem ainda usa uma anterior.

- [Linux v0.2.1: botão Instalar e Desfazer não funcionam](#linux-v021-botão-instalar-e-desfazer-não-funcionam)
- [Linux: "o app pode aplicar por você" (swappiness) — não existe essa ação](#linux-o-app-pode-aplicar-por-você-swappiness--não-existe-essa-ação)
- [Linux: a janela não compila (X11, xcb, Wayland, fontconfig)](#linux-a-janela-não-compila-x11-xcb-wayland-fontconfig)
- [Linux: a janela não abre / abre e fecha](#linux-a-janela-não-abre--abre-e-fecha)
- [Linux: menu lateral não clicava (v0.2.0)](#linux-menu-lateral-não-clicava-v020)
- [Linux v0.3.0: botões difíceis de clicar e Otimização que só verifica](#linux-v030-botões-difíceis-de-clicar-e-otimização-que-só-verifica)
- [Linux: onde está o .deb](#linux-onde-está-o-deb)
- [Release não sai: o portão negou](#release-não-sai-o-portão-negou)
- [Release (Linux) falhou logo depois do merge](#release-linux-falhou-logo-depois-do-merge)
- [Notas da release Linux saíram com texto de uso de um programa](#notas-da-release-linux-saíram-com-texto-de-uso-de-um-programa)
- [O workflow rodou, mas nada aparece em `gh run list --commit`](#o-workflow-rodou-mas-nada-aparece-em-gh-run-list---commit)
- [Arquivos de build entraram no Git (`linux/target`)](#arquivos-de-build-entraram-no-git-linuxtarget)
- [O pull request foi mergeado e nenhuma execução do Actions começou](#o-pull-request-foi-mergeado-e-nenhuma-execução-do-actions-começou)
- [Integração (Windows real) falha em windows-2022 na hibernação](#integração-windows-real-falha-em-windows-2022-na-hibernação)
- [Pacote Lenovo recusado por "helper não assinado"](#pacote-lenovo-recusado-por-helper-não-assinado)
- [Testes do Python no Linux](#testes-do-python-no-linux)
- [O .exe dispara "editor desconhecido" (SmartScreen)](#o-exe-dispara-editor-desconhecido-smartscreen)

---

## Linux v0.2.1: botão Instalar e Desfazer não funcionam

**[conferido por reprodução] [corrigido na v0.2.2]** — se você usa a 0.2.2, veja *Correção aplicada*, adiante.

**Sintoma (na v0.2.1).** Na janela, clicar em **Instalar \<pacote\>** (telas *Jogos* e *Drivers e firmware*) pede a senha e termina em erro, sem instalar nada. **Desfazer** não devolve o estado anterior.

**Causa confirmada** (helper `driverprecision-priv`, `crates/dp-priv/src/main.rs` na v0.2.1 — quando o workspace ficava em `linux/crates/` —; reproduzido com `apt-get`/`fwupdmgr`/`fstrim` falsos que só anotam os argumentos, e depois com o `apt-get` real em modo simulação):

1. **Verbos em português chegam ao apt.** O helper chama `apt-get instalar -y -- pacote` e `apt-get remover -y -- pacote`. O apt só aceita `install` e `remove`; com os verbos em português ele recusa a operação (código de saída 100) antes de fazer qualquer coisa.
2. **O desfazer inverte duas vezes.** O plano já troca `instalar` por `remover`; o laço do `desfazer` troca de novo. O helper imprime `desfazendo: remover mangohud` e chama `apt-get instalar ... mangohud` — ou seja, repete a direção original em vez de revertê-la.
3. **O registro não é zerado.** Depois do desfazer, as entradas antigas continuam em `acoes.json`; um segundo *Desfazer* repete o mesmo plano.
4. **`firmware` e `trim` ignoram a falha de registro** (`let _ = registrar(...)`). Só `instalar`/`remover` cumprem a regra "sem registro, não executa".
5. **O registro não é legível para humanos.** O campo `quando` sai como `epoca:1796905064` (segundos desde 1970), não como data, embora o comentário do campo prometa "ISO 8601 local, só para o humano ler".

Os itens 2 a 3 só ficam visíveis depois de corrigir o item 1. **Por que o CI não pegou:** o CI não executa o `pkexec`; ele testava apenas a recusa de injeção (`instalar 'pkg;rm'`), e os testes de unidade cobriam o plano de desfazer, não a função `desfazer`. Desde a 0.2.2 isso é coberto sem `pkexec`: a função que atende recebe o executor como parâmetro e 13 testes de unidade rodam o caminho feliz com um executor falso (ver *Correção aplicada*).

**Se você ainda usa a 0.2.1 (contorno).** Atualize para a 0.2.2, que corrige o defeito. Se não for possível: o botão mostra o nome exato do pacote. Instale e remova pelo terminal:

```bash
sudo apt install <pacote>      # o que apareceria no botão "Instalar <pacote>"
sudo apt remove  <pacote>
```

**Atualizar firmware** (`fwupdmgr update`) e o TRIM (`fstrim -av`) recebem argumentos válidos — **[conferido nos argumentos; não executados com senha em 10/12/2026]**.

**Correção aplicada na v0.2.2** — **[conferido em 10/12/2026: 13 testes de unidade, reprodução com ferramentas falsas e com o `apt-get` real em modo simulação]**:

1. O helper chama o apt com `install`/`remove` (o registro e as mensagens continuam em português).
2. O *Desfazer* usa o par (ação, pacotes) já invertido pelo plano, uma única vez.
3. O que foi desfeito sai do registro, inclusive firmware e TRIM, que não têm reverso. A etapa que falha (por exemplo, o apt recusou remover um pacote essencial) **continua no registro**, e o helper sai com código 1 e a mensagem `desfazer incompleto: N etapa(s) falharam...`; um *Desfazer* seguinte repete só ela.
4. `firmware` e `trim` tratam a falha de registro como as outras ações: não executam nada.
5. O campo `quando` traz data e hora locais no formato ISO 8601 (ex.: `2026-12-10T11:11:22-03:00`), calculadas pelo próprio sistema, sem biblioteca nova. Registros gravados pela 0.2.1 (`epoca:<segundos>`) continuam sendo lidos e desfazidos.
6. A ação que o programa chamado recusou (o `apt-get` devolveu erro: pacote inexistente, sem rede…) sai do registro. Sem isso, um *Instalar* que falhou ficaria para sempre no registro e todo *Desfazer* terminaria em "incompleto", sem o usuário ter como sair disso. O que foi feito e o que estava sendo feito quando o processo morreu continuam no registro.
6. O caminho feliz tem teste: `atender(...)` recebe o executor como parâmetro, e os testes de `crates/dp-priv/src/main.rs` rodam instalar, remover, desfazer e as recusas com um executor falso. O `cargo test` do CI roda esses testes.

**O que a correção não muda:** o CI continua sem executar o `pkexec`. A janela chamando o helper com a senha de verdade é a validação em uso do mantenedor — até esta data, não registrada.

**Como reproduzir** — **[conferido]**, sem root e sem tocar no sistema (usa `apt-get`, `fwupdmgr`, `fstrim` e, desde a 0.3.0, `resolvectl`, `systemd-tmpfiles`, `lpstat`, `cancel`, `cupsenable` e `sysctl` falsos; desde a 0.4.0, também `systemctl` e `powerprofilesctl` falsos):

```bash
bash linux/ferramentas/reproducao_dp_priv.sh     # cada passo diz o que era esperado
```

Os passos 5 e 6 usam o `apt-get` **real** em modo simulação (um wrapper acrescenta o `-s`; nada é instalado ou removido e não precisa de root): no 5, um pacote que não existe; no 6, o primeiro pacote instalado na máquina cuja remoção simulada o apt aceita. O passo 13 compara o resultado de todos os passos com o esperado e faz o script sair com código 1 se algo divergir.

- Na 0.2.1, o passo 1 mostra `apt-get instalar -y -- mangohud` (em vez de `install`), o passo 2 chama `instalar` de novo e mantém o registro, o passo 3 repete o plano, e nos passos de registro impossível `firmware` e `trim` rodam mesmo assim.
- Na 0.2.2, a saída bate com o "esperado" de cada passo **[conferido em 10/12/2026, Ubuntu 24.04.5]**: `install` no passo 1, `remove` e registro `[]` no passo 2, `nada para desfazer` no passo 3, registro vazio depois da ação que o apt recusou (passo 5), data legível e registro zerado no passo 6, nenhuma chamada feita quando não há registro (passos 7 e 8), e `CONFERÊNCIA OK` com os 16 itens na conferência (passo 13 no script atual).
- **0.3.0 (ações novas do helper) [conferido em 11/12/2026, Ubuntu 24.04.5]:** além dos passos acima, o script confere as limpezas (passo 7), a impressão sem fila parada, com fila parada e com o CUPS fora do ar (passo 8), o swappiness — recusado quando `/etc/sysctl.conf` define o valor, arquivo removido quando o `sysctl` falha, aplicado, "já está", valor inválido e *Desfazer* devolvendo 60 (passo 9) — e todas as ações recusadas quando não há registro (passos 10 e 11). `CONFERÊNCIA OK` com os 42 itens do passo 13. O `lpstat` de verdade, com uma impressora parada, **não foi executado**: precisa desabilitar a fila, o que exige administrador — a leitura da saída segue o formato do fonte do CUPS 2.4.11 e está **[hipótese]** até a validação em uso.
- **0.4.0 (ajustes novos do helper) [conferido em 11/12/2026, Ubuntu 24.04.5]:** passos 9g a 9p — TRIM semanal desligado (consulta e `enable --now`, com "desligado" no registro), já ligado (só consultas), ligado mas parado (só `start`), perfil de energia (lê, troca e guarda o de antes; já em desempenho só lê), `lote swappiness-10+apt-limpar` (as duas ações, na ordem), lote fora da lista (código 2 e nada roda), *desfazer* só do perfil (o resto continua no registro), *desfazer* do TRIM semanal e do swappiness (ordem inversa) e *desfazer* de ação sem reverso (código 2). No passo 11, sem registro, `trim-semanal`, `perfil-desempenho` e o lote também são recusados. `CONFERÊNCIA OK` com os 78 itens do passo 13. O `systemctl` e o `powerprofilesctl` de verdade **não foram executados**.

## Linux: "o app pode aplicar por você" (swappiness) — não existia essa ação

**[conferido] [corrigido na 0.3.0, falta validar em uso]**

**Sintoma.** `driverprecision otimiza` (e a tela *Otimização*) diz, no item de swappiness: "o app pode aplicar por você, pedindo a senha".

**Causa confirmada.** Nem a janela nem o helper têm ação para alterar swappiness; a lista fechada do helper é `instalar`, `remover`, `firmware`, `trim` e `desfazer`. A tela de Otimização só mede (5 itens).

**Solução (0.3.0).** A ação foi implementada: `driverprecision-priv swappiness 10` grava `/etc/sysctl.d/99-driverprecision.conf`, aplica com `sysctl` e guarda o valor anterior para o *Desfazer*. Na 0.3.0, o item *Troca de memória* mostrava o botão *Aplicar swappiness 10*; **na 0.4.0** é a linha *Swappiness 10* da tela *Otimização* (caixinha, *Aplicar*, *Desfazer*). Em ambas, o diálogo de confirmação explica e só depois o polkit pede a senha. O texto do item agora descreve o que o botão faz. Na 0.2.2 o caminho manual continua valendo: `sudo sysctl vm.swappiness=10` (só até reiniciar) ou gravar `vm.swappiness=10` em `/etc/sysctl.d/`. **O botão com a senha de verdade não foi testado.**

## Linux: a janela não compila (X11, xcb, Wayland, fontconfig)

**Sintoma.** `cargo build` para em erros de `pkg-config` / bibliotecas de X11, xcb, xkbcommon, Wayland ou fontconfig.

**Causa.** A feature padrão `gui` liga com essas bibliotecas, que precisam dos pacotes de *desenvolvimento*.

**Soluções.**

- Compilar só a linha de comando, sem a janela: `cargo build --release --no-default-features -p driverprecision` — **[conferido em 10/12/2026]**.
- Instalar as bibliotecas (máquina de desenvolvimento): o comando em [linux/README.md](linux/README.md#libs-de-desenvolvimento-da-janela-uma-vez).
- **Sem instalar nada no sistema** (o caso de uma máquina de trabalho): baixar os `.deb` e extrair para um sysroot temporário, apontando `pkg-config`, linker e carregador para lá. Foi assim que a janela foi compilada e aberta em 10/12/2026 — **[conferido]**. Na raiz do repositório (onde está o `Cargo.toml`):

  ```bash
  bash linux/ferramentas/sysroot_gui_linux.sh      # baixa ~82 .deb (sem root) e extrai em /tmp
  source /tmp/driverprecision-sysroot/env.sh
  cargo build && timeout 9 ./target/debug/driverprecision   # rc=124 = a janela abriu e ficou aberta
  ```

  O sysroot padrão fica em `/tmp` e se perde ao reiniciar: rode o script de novo.

## Linux: a janela não abre / abre e fecha

- **Mensagem "Não consegui abrir a janela (...). Sem display?"** — não há sessão gráfica (terminal puro, SSH). Use a linha de comando: `driverprecision saude`.
- **"Compilado sem a janela"** — o binário foi compilado com `--no-default-features`. Use a linha de comando ou recompile com a feature `gui`.
- **Como conferir que abre sem ficar esperando:** `timeout 9 ./target/debug/driverprecision; echo $?` — `124` significa que a janela abriu e rodou até o tempo acabar; qualquer outro código é erro. — **[conferido em 10/12/2026, em Wayland]**

## Linux: menu lateral não clicava (v0.2.0)

**[relatado — PR #8]**

**Sintoma.** Em *Drivers e firmware*, *Jogos* e *Otimização*, clicar não fazia nada.

**Causa.** O widget do item de menu foi criado com `Sense::hover()` (da época em que os itens eram decorativos, "Em breve"); no `egui`, `clicked()` só é verdadeiro quando o `Sense` inclui clique.

**Solução.** `Sense::click()` no item de menu (v0.2.1). A janela abre normalmente com a correção **[conferido]**; o teste do clique em uso, pelo mantenedor, **ainda não está registrado**.

**Regra para não repetir:** qualquer widget interativo da janela usa `Sense::click()` — menu, linha da tabela e categoria.

## Linux v0.3.0: botões difíceis de clicar e Otimização que só verifica

**[relatado pelo mantenedor — teste da 0.3.0 em 11/12/2026] [corrigido na 0.4.0; falta validar em uso]**

**Sintoma.** Na janela da 0.3.0, os botões pareciam bugados: tinha de clicar várias vezes, ou em um ponto certo do texto, para o clique valer; a tabela saltava de lugar ao selecionar uma linha. E a tela *Otimização* "não fazia nada, só verificava" — não tinha como marcar e aplicar como no app do Windows.

**Causa** **[conferido em 11/12/2026]**. Quatro coisas juntas: (1) dentro das linhas da tabela, das categorias e dos itens do menu os textos eram rótulos selecionáveis — no `egui` eles são widgets que ficam com o clique no meio do texto, e a linha só recebia o clique nas bordas; (2) o realce da linha era pintado depois do texto; (3) a linha de botões só existia quando havia algo selecionado, então a tabela mudava de altura a cada seleção; (4) a tela só era redesenhada quando o mouse se mexia, então um clique parecia ignorado até o mouse andar. *Otimização*, por sua vez, era uma lista de leituras com um botão por item, não a tela de ajustes do Windows.

**Solução (0.4.0).** A janela foi refeita ([D-24](DECISIONS.md#d-24)): rótulos não selecionáveis; linha, categoria e item do menu são um retângulo clicável (`allocate_exact_size` com `Sense::click()`) com o texto pintado por cima; fundo antes do texto; alturas fixas; barra de botões sempre presente (desabilitada quando não cabe usar); um novo quadro pedido sempre que o estado muda. *Otimização* passou a ter os 8 ajustes com caixinha, *Aplicar*, *Desfazer* e *Desfazer tudo*. **Cobertura:** 28 testes da janela sem abri-la (os cliques vão nas posições reais dos widgets) e cliques de verdade na janela aberta em X11 **[conferido em 11/12/2026]**. **Não testado:** a janela nova no Wayland nativo e qualquer botão com a senha de verdade.

**Regra para não repetir:** dentro de linha, categoria e item do menu, nenhum widget de texto — só retângulo clicável e pintor (`tabela.rs`); botão que depende de seleção fica no lugar, desabilitado, em vez de aparecer e sumir.


## Linux: onde está o .deb

- Na release da versão: <https://github.com/joao-eder/driverprecision/releases/tag/linux-v0.4.0> (`driverprecision_0.4.0-1_amd64.deb` e `SHA256SUMS.txt`). Instale com `sudo apt install ./driverprecision_0.4.0-1_amd64.deb`.
- A versão Linux tem release **própria** (`linux-vX.Y.Z`), separada da do Windows (`vX.Y.Z`). O badge de versão do README aponta para a release "Latest" do repositório, que muda conforme a última publicada.
- **Texto das releases Linux:** as notas de `linux-v0.2.0` e `linux-v0.2.1` ainda dizem "prévia … Saúde do PC, somente leitura", e o título de `linux-v0.2.1` saiu como "DriverPrecision linux-v0.2.1 (Linux)". **[conferido — texto das releases]** Da `linux-v0.2.2` em diante o texto do workflow está corrigido: o título é "DriverPrecision para Linux X.Y.Z", o texto-modelo descreve as quatro páginas e a senha, e a seção "O que mudou nesta versão" é tirada do `CHANGELOG.md` — as linhas marcadas com `(vX.Y.Z)` —, então não fica presa a uma fase. Se a versão não tiver linha marcada, as notas dizem isso. **[conferido no workflow]** A `linux-v0.2.2` foi a primeira a sair com esse texto; as notas saíram certas, mas **o título saiu sem o número** ("DriverPrecision para Linux "): a variável da versão só existia no passo das notas, não no passo que publica. O título foi corrigido à mão na página **[conferido]** e o workflow, no PR #15 — o número passa a sair da própria tag. **[não corrigido]:** os textos das releases `linux-v0.2.0` e `linux-v0.2.1` já publicadas, e as notas da `v1.6.1` apontarem para a `linux-v0.2.0` — editar uma release já publicada é decisão do mantenedor.

## Release não sai: o portão negou

As releases do Windows (`vX.Y.Z`) e do Linux (`linux-vX.Y.Z`) só são publicadas depois de o portão confirmar o CI correspondente. Quando ele nega, a execução falha no passo "Portão". Três causas já ocorreram:

| Sintoma no log | Causa confirmada | Solução |
|---|---|---|
| `ParserError` no PowerShell antes de qualquer `gh run list` | `"$wf: aprovado"` — o PowerShell lê `$wf:` como prefixo de escopo. Impediu a publicação da v1.6.1. **[relatado — PR #3]** | `"${wf}: aprovado"`. |
| "sem run verde neste commit nem nos ancestrais" segundos depois do CI terminar | a listagem de execuções indexa com atraso. **[relatado — PR #9]** | o portão tenta 6 vezes, com 30 s de intervalo. |
| Portão nunca aprova, mesmo com CI verde no avô | o cálculo de ancestrais usava `head -n 6` sobre uma saída de 2 linhas. **[relatado — PR #10 → #11]** | caminhada real pelos pais (6 níveis) e comparação do `headSha` das últimas 30 execuções, localmente. |
| Disparo manual nega, com CI verde em outro commit | o portão estava certo: foi disparado para um commit sem CI próprio. **[relatado — PR #10]** | dispare para o commit que tem CI (ou um descendente só de documentação/workflow dele). |

**Como diagnosticar.** Abra no GitHub a execução que falhou do workflow *Release* ou *Release (Linux)* e leia a saída do passo "Portão". Para conferir à mão:

```bash
gh run list --workflow ci.yml        --limit 30 --json conclusion,headSha
gh run list --workflow integracao.yml --limit 30 --json conclusion,headSha   # release do Windows
gh run list --workflow rust.yml      --limit 30 --json conclusion,headSha   # release do Linux
```

e compare o `headSha` com o commit sendo publicado e com os pais dele.

**Nunca** contorne o portão publicando a release na mão a partir de um build sem CI.

## Release (Linux) falhou logo depois do merge

**[relatado — ocorreu em 08/12/2026 nas tentativas da linux-v0.2.1]**. O disparo foi feito segundos após o merge, antes de o "Rust (Linux)" daquele commit terminar ou aparecer na listagem. **Solução:** esperar o CI do Rust terminar com sucesso no `main` e só então disparar (`gh workflow run release-linux.yml`) — ou enviar a tag `linux-vX.Y.Z`. O próprio workflow tenta por alguns minutos antes de negar.

## Notas da release Linux saíram com texto de uso de um programa

**[conferido — ocorreu na `linux-v0.4.0`, 11/12/2026]**. No lugar de "`apt-get`" entre crases, as notas publicadas trouxeram `apt 2.8.4 (amd64)` seguido do texto de uso do apt. **Causa:** as notas são gravadas num heredoc sem aspas (`cat > notas.md <<NOTAS`), onde uma crase não escapada manda o shell **executar** o que está entre elas. O `apt-get` rodou sem argumentos (só imprimiu o uso; nada foi instalado nem alterado). **Solução:** notas da release corrigidas à mão (`gh release edit --notes-file`) e crase escapada (``\` ``) no workflow. **Regra:** nesse heredoc, toda crase vai escapada, como já acontecia nas linhas antigas.

## O workflow rodou, mas nada aparece em `gh run list --commit`

**[conferido: descrito nos comentários dos workflows e no PR #11]**. `gh run list --commit SHA` devolve vazio neste repositório mesmo para commits com execução verde naquele `headSha`. **Solução:** liste as últimas execuções com `--workflow <arquivo> --json conclusion,headSha` e filtre o `headSha` localmente. É o que os portões fazem.

## Arquivos de build entraram no Git (`linux/target`)

**[relatado — PR #3 → PR #4]**. O PR #3 entrou com 496 arquivos de `linux/target/` (binários, `.d`, `.rlib`): o commit foi feito com `git add -A` em um checkout que ainda não tinha o `linux/.gitignore`. **Solução aplicada:** remoção do índice no PR #4; desde então o `target/` do cargo está no `.gitignore` **[conferido]** — `/target/` no `.gitignore` da raiz desde 11/12/2026, quando o workspace (e a pasta `target/`, com ela) saiu de `linux/` para a raiz; antes era `/target` no `linux/.gitignore`.

**Prevenção.** Antes de commitar: `git status --short | grep target` tem de voltar vazio. Se o workspace do Cargo mudar de lugar, o `.gitignore` tem de acompanhar **antes** de qualquer `git add`: a pasta `target/` do cache de build passa a ficar sem ignore no caminho novo. Os objetos daquele commit continuam no histórico do Git (o repositório ocupa cerca de 24 MB no GitHub — **[hipótese]**: em boa parte por causa disso); reescrever o histórico para removê-los só com autorização explícita do mantenedor.

## O pull request foi mergeado e nenhuma execução do Actions começou

**[relatado — 07/12/2026]**. Ocorreu uma queda global do GitHub Actions: os eventos chegaram, mas o escalonador não criava execuções. **Solução:** aguardar a normalização. Os workflows com disparo manual (`rust.yml`, `integracao.yml`, `release.yml`, `release-linux.yml`) aceitam `gh workflow run <arquivo>.yml`; o `ci.yml` e o `rust.yml` de pull request dependem de um novo push no branch. **[conferido: gatilhos dos workflows]**

## Integração (Windows real) falha em windows-2022 na hibernação

**[relatado — CHANGELOG 1.6.1]**. **Sintoma:** o ajuste de hibernação aplicava e o desfazer falhava com *"Hibernation failed: The request is not supported."*, sem que a sonda (`powercfg /a`) tivesse detectado. **Causa:** a hibernação não é suportada em algumas máquinas virtuais/firmwares. **Solução (v1.6.1):** ao aplicar, o programa tenta religar a hibernação primeiro; se o Windows recusar, nada é aplicado e o ajuste passa a "Não se aplica".

## Pacote Lenovo recusado por "helper não assinado"

**[relatado — CHANGELOG 1.6.1]**. Pacote do catálogo da Lenovo que depende de um executável interno sem assinatura Authenticode válida é recusado, com explicação na tela (antes era executado). **Solução:** instalar esse pacote pelo site da Lenovo. A regra é intencional (D-04).

## Windows em Rust: conferir a base sem uma máquina Windows

A base do port (`crates/dp-platform/src/windows/`) compila em qualquer sistema; só o I/O real é `#[cfg(windows)]`. Para conferir o alvo do Windows na máquina do mantenedor, **sem tocar no rustup dele** ([D-21](DECISIONS.md#d-21)):

```
export PATH=$HOME/.cargo/bin:$PATH
RUSTUP_HOME=/tmp/opencode/rustup CARGO_TARGET_DIR=/tmp/opencode/target-windows \
  cargo clippy --all-targets -p dp-core -p dp-platform \
  --target x86_64-pc-windows-msvc -- -D warnings
```

- A toolchain e o alvo ficam em `/tmp/opencode/rustup` (instalados com `rustup target add`, usando esse `RUSTUP_HOME`); **`/tmp/opencode` se perde no boot** e precisa ser recriado.
- `cargo check`/`clippy` não linkam, então não é preciso o link.exe do Visual Studio.
- `libc`, `serde` e `serde_json` do `dp-platform` são dependências **só do Linux** (o `serde` é usado apenas por `src/linux/`); se voltarem para `[dependencies]`, o Windows acusa dependência não usada. O `windows-sys` e o `ureq` são só do Windows.
- `ExitStatus::into_raw()` **não existe** no std desta toolchain (1.100.1); para o código de saída sem sinal do `GetExitCodeProcess`, use `status.code() as u32`.
- O CI `Rust (Windows)` roda o mesmo clippy e os testes de `dp-core`/`dp-platform` em `windows-latest`. Nesta etapa ele não compila a janela nem os binários do Linux.
- A paridade com o Python é conferida por vetores diferenciais gerados fora do repositório (para não entrarem no CI Python): scripts em `/tmp/opencode/gerar` e um crate temporário que chama o `dp-platform` por `path`. O Python 3.12.3 é a referência; os números da última conferência estão em [PROJECT_STATUS.md](PROJECT_STATUS.md#testes-executados).

## Testes do Python no Linux

```bash
python3 -X utf8 -m unittest discover -s tests
```

- Rode no Linux e no Windows: `tests/winreg_falso.py` dá um `winreg` de mentira fora do Windows. Resultado em 10/12/2026: **129 testes, OK** **[conferido]**.
- Use `-X utf8`: há textos acentuados na saída.
- Ferramentas de qualidade (não vêm com o sistema): `python -m pip install -r requirements-dev.txt` dentro de um ambiente virtual; depois `ruff format --check . && ruff check . && mypy && bandit -c pyproject.toml -q -r .`.
- O que **não** roda fora do Windows: `scan`, `tests/integracao_windows.py` e a janela. Esses rodam no workflow *Integração (Windows real)*.

## O .exe dispara "editor desconhecido" (SmartScreen)

**[relatado — README e notas de release]**. O `.exe` não tem assinatura de código (certificado pago). **Solução:** *Mais informações → Executar assim mesmo*. Para conferir o arquivo: `Get-FileHash .\DriverPrecision.exe -Algorithm SHA256` e comparar com o `SHA256SUMS.txt` da release. O hash prova a integridade, não a origem.
