# Decisões

Decisões técnicas relevantes do DriverPrecision: o que foi decidido, por quê, o que foi deixado de lado e onde a decisão está valendo. Formato inspirado em *architecture decision records*, sem numeração de arquivo.

- **Situação:** **ativa** (vale hoje) · **substituída** (valia e foi trocada — o item que a substitui está indicado) · **pendente** (ainda não decidida).
- **Fonte:** onde a decisão está documentada. **[conferido]** = verificado em 10/12/2026 no código ou executando; **[relatado]** = vem do CHANGELOG, do PR ou da conversa com o mantenedor.

Índice: [D-01](#d-01) · [D-02](#d-02) · [D-03](#d-03) · [D-04](#d-04) · [D-05](#d-05) · [D-06](#d-06) · [D-07](#d-07) · [D-08](#d-08) · [D-09](#d-09) · [D-10](#d-10) · [D-11](#d-11) · [D-12](#d-12) · [D-13](#d-13) · [D-14](#d-14) · [D-15](#d-15) · [D-16](#d-16) · [D-17](#d-17) · [D-18](#d-18) · [D-19](#d-19) · [D-20](#d-20) · [D-21](#d-21) · [D-22](#d-22) · [D-23](#d-23) · [D-24](#d-24) · [D-25](#d-25) · [D-26](#d-26) · [D-27](#d-27) · [D-28](#d-28) · [D-29](#d-29) · [D-30](#d-30)

---

<a id="d-01"></a>
## D-01 — Precisão acima de cobertura: driver da peça, nunca genérico

- **Decisão:** um driver só é recomendado se a fonte o liga ao Hardware ID ou ao modelo exato; na dúvida o status é `VERIFICAR`, nunca `ATUALIZAR`. Pacotes da própria Microsoft, ou que casam só no chip (`VEN&DEV` sem `SUBSYS`), não são recomendados.
- **Contexto:** o programa promete "o driver correto de cada peça". Um driver errado instalado em silêncio é pior do que não recomendar.
- **Justificativa:** um falso positivo quebra a máquina do usuário; um falso negativo só deixa ele conferir na mão.
- **Alternativas consideradas:** recomendar o pacote mais novo que case com o chip (mais cobertura, menos precisão) — rejeitada.
- **Consequências:** mais trabalho por fabricante (catálogo do modelo, `SUBSYS`, lista de Hardware IDs suportados); relatório com uma categoria `VERIFICAR`.
- **Situação:** ativa. **Fonte:** [CONTRIBUTING.md](CONTRIBUTING.md), regras 1 e 2; CHANGELOG 1.4.1. **[relatado]**

<a id="d-02"></a>
## D-02 — BIOS e firmware nunca são verificados, baixados nem instalados (Windows)

- **Decisão:** o programa do Windows não verifica atualização, não baixa e não instala BIOS nem firmware de nenhuma marca, nem pela linha de comando. A versão instalada aparece só na Saúde do PC, com a orientação de atualizar pelo site do fabricante.
- **Contexto:** o risco de interromper uma atualização de BIOS (corte de energia, notebook sem carregador) é alto e irreversível.
- **Evolução (decisões substituídas):** na 1.0.0 o firmware nunca era instalado *automaticamente*; na 1.4.1 passou a "só avisar" (versão instalada × disponível); na 1.4.5 a comparação foi removida de vez. Firmwares oferecidos pelo Windows Update como "driver" (caso real de 1.4.3) seguem a mesma regra.
- **Consequências:** menos conveniência, risco zero nesse ponto. No Linux, **firmware de periférico pelo LVFS (`fwupdmgr`) é atualizado** com a senha do usuário — é um canal assinado e reversível por design, diferente de BIOS.
- **Situação:** ativa. **Fonte:** CHANGELOG 1.4.1, 1.4.3 e 1.4.5; [docs/COMO-FUNCIONA.md](docs/COMO-FUNCIONA.md#como-identifica). **[relatado]**

<a id="d-03"></a>
## D-03 — Só a biblioteca padrão do Python + ferramentas nativas do Windows

- **Decisão:** a versão Windows não usa pacote de terceiro em tempo de execução; chama PowerShell, `expand.exe`, `pnputil`, `msiexec`, `powercfg` e `bcdedit`.
- **Justificativa:** `.exe` pequeno e auditável; menos superfície de ataque e de quebra por dependência.
- **Alternativas:** bibliotecas de WMI/registro de terceiros; empacotar ferramentas externas — rejeitadas.
- **Consequências:** o código de sistema operacional é maior e específico do Windows; os testes fora do Windows precisam de um `winreg` falso (`tests/winreg_falso.py`).
- **Situação:** ativa. **Fonte:** [CONTRIBUTING.md](CONTRIBUTING.md), regra 3. **[conferido: nenhum pacote de terceiro nos imports dos 7 módulos]**

<a id="d-04"></a>
## D-04 — Nenhum comando por shell; todo download validado antes de rodar

- **Decisão:** `subprocess` só com lista de argumentos e `shell=False`; executável vem de dentro do pacote baixado (com assinatura conferida) ou de `_exe_sistema()`. Todo arquivo baixado é conferido por hash publicado pela fonte e/ou assinatura Authenticode antes de ser executado. A mesma regra vale no Rust (`std::process::Command` com argumentos, nunca shell).
- **Contexto:** nomes de arquivos e campos de catálogo vêm da rede e não são confiáveis.
- **Justificativa:** sem shell não há como um nome virar comando; com hash + assinatura, um pacote adulterado é descartado antes de rodar.
- **Alternativas:** montar a linha de comando do descritor do fabricante como texto (o que era feito antes da 1.6.1) — rejeitada.
- **Consequências:** as linhas `ExtractCommand`/`Install-Cmdline` do descritor Lenovo precisam ser interpretadas e validadas (`_argv_seguro`); pacote que dependa de helper não assinado é recusado.
- **Situação:** ativa. **Fonte:** [CONTRIBUTING.md](CONTRIBUTING.md), regras 5 e 6; [SECURITY.md](SECURITY.md#execução-de-código); CHANGELOG 1.6.1. **[conferido nos nomes das funções]**

<a id="d-05"></a>
## D-05 — Original em disco antes de mudar; uma operação por vez

- **Decisão:** todo ajuste grava o valor original em disco **antes** da primeira alteração; falha no meio devolve o que mudou; volta que falha mantém o backup para o *Desfazer*; backup corrompido é erro preservado. Instalar, otimizar e reparar são mutuamente exclusivos no programa inteiro. Arquivos de estado são gravados de forma atômica.
- **Contexto (o que havia antes, substituído):** o backup era lido como "vazio" quando corrompido (e o original se perdia); duas telas podiam rodar juntas e gravar o mesmo arquivo de backup; várias chamadas ignoravam o código de saída.
- **Justificativa:** o programa promete que tudo pode ser desfeito; a promessa só vale se o original estiver seguro antes de qualquer mudança.
- **Alternativas:** contar só com o ponto de restauração do Windows — rejeitada porque ele depende de a Proteção do sistema estar ligada, e o programa não a altera.
- **Consequências:** chamadas a `powercfg`, `bcdedit`, PowerShell e registro passam a verificar o código de saída; o usuário vê "há uma operação em andamento" se pedir duas coisas ao mesmo tempo.
- **Situação:** ativa. No Linux, a mesma ideia existe no helper `dp-priv`: toda ação é registrada antes de executar e **sem registro nada executa**. A v0.2.1 não cumpria isso em todos os caminhos; corrigido na v0.2.2 **[conferido por reprodução e por 13 testes de unidade]**, mas ainda não validado em uso com senha. **Fonte:** CHANGELOG 1.6.1; PR #1; PR #14. **[relatado; a parte Linux foi conferida por reprodução]**

<a id="d-06"></a>
## D-06 — Interface própria em Tkinter (tema escuro, menu lateral)

- **Decisão:** a interface do Windows é feita só com `tkinter`/`ttk` (tema `clam`), com paleta, menu lateral e widgets desenhados pelo projeto (`driverprecision_tema.py`).
- **Contexto:** a 1.3.0 substituiu abas pequenas por uma janela com menu lateral; a 1.3.2 acrescentou a logo.
- **Justificativa:** manter a regra D-03 (sem dependências) e ter a mesma cara entre as plataformas.
- **Consequências:** o visual é definido no código, e a versão Linux copia os mesmos valores de cor. Mudar a paleta no Windows sem avisar deixa as duas versões diferentes.
- **Situação:** ativa. **Fonte:** CHANGELOG 1.3.0 e 1.3.2. **[conferido: `driverprecision_tema.py` e a paleta em `crates/dp-janela/src/lib.rs` — hoje, na janela comum; na época, `crates/driverprecision/src/gui/mod.rs` e, antes, `linux/crates/driverprecision/src/gui.rs`]**

<a id="d-07"></a>
## D-07 — Rust puro com `egui`/`eframe`, não Tauri e não front web

- **Decisão:** a nova versão é escrita em Rust com a interface em `egui`/`eframe`. Tauri (com front em web) fica como opção só se um dia existir aplicativo mobile ou painel remoto — e, nesse caso, só a interface muda.
- **Contexto:** o mantenedor perguntou (07/12/2026) entre "Rust puro ou Tauri 2.0" e citou Rust + Next.js.
- **Justificativa:** o que lê o sistema (`smartctl`, `journalctl`, `systemd`, `fwupd`) e as regras são reaproveitáveis inteiros com qualquer interface; `egui` não traz runtime de navegador nem toolchain de Node.
- **Alternativas consideradas:** Tauri 2 + front web; Next.js com backend Rust — deixadas para o caso mobile/painel remoto.
- **Consequências:** a janela precisa das bibliotecas de desenvolvimento do X11/Wayland para compilar; a feature `gui` é opcional (`--no-default-features`) para servidores e CI mínimo.
- **Situação:** ativa. **Fonte:** conversa com o mantenedor (07/12/2026, 15:29–15:33); [README](README.md#roadmap). **[relatado]**

<a id="d-08"></a>
## D-08 — Ordem das plataformas: Linux primeiro, depois Windows, depois macOS

- **Decisão:** a reescrita em Rust começa pelo Linux (Ubuntu 24.04, `.deb`); em seguida o Windows (substituindo a versão em Python) e o macOS. As três compartilham `dp-core` e trocam só a camada de plataforma.
- **Contexto:** o mantenedor passou a trabalhar numa máquina Linux e quer o produto nas três plataformas com um só código.
- **Justificativa:** o Linux permitia começar com leitura somente (risco zero) e validar a arquitetura antes de mexer na versão que está em produção.
- **Consequências:** a versão Python do Windows continua recebendo correções até o port; os testes de integridade dela são a especificação do núcleo Rust (D-18).
- **Situação:** ativa. **Fonte:** conversa com o mantenedor (07/12/2026, 15:13 e 15:31; 08/12/2026, 10:21); [SECURITY.md](SECURITY.md#roadmap). **[relatado]**

<a id="d-09"></a>
## D-09 — Versão Linux em Python/Tkinter no branch `linux`

- **Decisão (substituída):** antes da reescrita em Rust, o próprio mantenedor havia começado uma versão Linux em Python/Tkinter, gravada no branch `linux` (3 commits de 03/12/2026 fora do `main`: "Versão para Linux: mesma janela, motor próprio e testes em Linux real", "Linux: arquivos lidos por último, Lutris pelo Flathub, só Ubuntu 24.04+", "Teste de distribuições…").
- **Situação:** **substituída por D-07/D-08.** O branch foi mantido intacto e **não foi mesclado** no `main`; o mantenedor considerou que não valia aproveitar o código em Tkinter (08/12/2026).
- **O que ele contém [conferido]:** cerca de 9.800 linhas de Python (`driverprecision_linux*.py`) e um workflow próprio (`integracao_linux.yml`); ponto de partida comum com o `main` é a tag `v1.6.0`.
- **Como consultar:** `git log origin/linux`, `git show origin/linux:driverprecision_linux.py`. Não apagar o branch sem autorização do mantenedor.
- **Fonte:** repositório Git; conversa com o mantenedor (08/12/2026, 08:47). **[conferido]**

<a id="d-10"></a>
## D-10 — Camadas do Rust: núcleo puro, plataforma atrás de uma trait, interface como função do estado

- **Decisão:** `dp-core` sem chamada de sistema; `dp-platform` com a trait `Fonte` e uma implementação por sistema operacional; a interface só desenha o estado e chama casos de uso; a ação privilegiada num binário separado.
- **Justificativa:** regras e leituras testáveis em qualquer máquina com uma fonte falsa; um sistema operacional novo = uma implementação nova de `Fonte`.
- **Alternativas:** chamar `std::fs`/`Command` direto nas verificações — rejeitada: tornaria os testes dependentes da máquina.
- **Consequências:** toda verificação nova recebe `&dyn Fonte` e vem com um caso de teste com saída falsa; a feature `gui` é opcional.
- **Situação:** ativa. **Fonte:** [linux/README.md](linux/README.md#layout); PR #2; [ARCHITECTURE.md](ARCHITECTURE.md#32-a-trait-fonte--o-ponto-de-teste-conferido). **[conferido]**

<a id="d-11"></a>
## D-11 — Privilégio no Linux: binário separado, lista fechada de ações, registro antes de executar

- **Decisão:** a janela e a linha de comando rodam como usuário comum. O que muda o sistema vai pelo `driverprecision-priv`, chamado por `pkexec` (polkit pede a senha, política `com.driverprecision.priv`, `auth_admin_keep`). O helper aceita só `instalar`, `remover`, `firmware`, `trim` e `desfazer`, valida nomes de pacote e registra cada ação em `/var/lib/driverprecision/acoes.json` antes de executar; *Desfazer* inverte `instalar` ↔ `remover` na ordem inversa.
- **Contexto:** no Windows o programa inteiro roda como administrador (UAC). No Linux isso seria `sudo` na janela inteira.
- **Justificativa:** o pedaço que roda como root fica mínimo e auditável; sem registro não há como desfazer.
- **Alternativas:** rodar a janela com `sudo`; um serviço de sistema (daemon) — rejeitadas.
- **Consequências:** o `.deb` instala dois binários e uma política do polkit; o CI não executa o `pkexec`. Para o caminho feliz do helper ainda assim ser testado, a parte que decide (`atender`) recebe o executor como parâmetro: os testes de unidade rodam com um executor falso, e o `cargo test` do CI os executa. O que o CI não cobre é a chamada pela janela, com a senha.
- **Situação:** ativa como desenho. A implementação **não cumpria** na v0.2.1 (verbos em português para o `apt-get`, inversão dupla no desfazer, registro não zerado, falha de registro ignorada em `firmware`/`trim`); corrigido na v0.2.2 (PR #14), com o desfazer deixando no registro só a etapa que falhou. **Fonte:** PR #6; PR #14; [linux/README.md](linux/README.md#páginas-e-ações-modelo-de-privilégio); reprodução em [TROUBLESHOOTING.md](TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam). **[conferido por reprodução antes e depois da correção]**

<a id="d-12"></a>
## D-12 — "Não se aplica" em vez de "OK"

- **Decisão:** ferramenta que não existe ou não responde no Linux resulta em "não se aplica", nunca em "OK".
- **Justificativa:** não se afirma que está tudo bem sem ter olhado.
- **Consequências:** a contagem do resultado geral separa o que foi verificado do que não pôde ser.
- **Situação:** ativa. **Fonte:** [linux/README.md](linux/README.md#verificações-v021). **[conferido: `dp_core::Nivel::conta_para_o_geral`]**

<a id="d-13"></a>
## D-13 — Mesma identidade visual do Windows no Linux; só sai o que não tem sentido no Linux

- **Decisão:** a janela do Linux reproduz a do Windows (paleta, menu lateral com a logo, tabela com cabeçalho e categorias, mensagem colorida, botões na base). Ficam de fora apenas as áreas que não existem no Linux (por enquanto, os "Reparos" da Saúde — que passaram a existir: os botões de reparo na 0.3.0, [D-23](#d-23), e a área fixa *Reparos* na 0.4.0, [D-24](#d-24); desde a 0.4.0 vale também o mesmo jeito de usar, com caixinha e *Aplicar*). As telas **Drivers** e **Jogos** existem, com outro conteúdo: firmware (LVFS) e drivers recomendados pelo Ubuntu; componentes de jogo como pacotes do sistema.
- **Contexto (decisões anteriores, substituídas):** o mantenedor chegou a sugerir que Drivers e Jogos "não fazem sentido" no Linux (07/12/2026) e estranhou a primeira versão da janela ("parecido mas feio", 08/12/2026); a resposta foi refazer o front olhando o do Windows.
- **Consequências:** a paleta está duplicada (`driverprecision_tema.py` e, na janela comum, `crates/dp-janela/src/lib.rs`; antes em `crates/driverprecision/src/gui/mod.rs`) e deve ser mantida em par.
- **Situação:** ativa. **Fonte:** conversa com o mantenedor (08/12/2026, 09:18 e 09:30); PR #6. **[relatado; paleta conferida]**

<a id="d-14"></a>
## D-14 — Validar o Linux em uso antes de começar o Windows em Rust

- **Decisão:** fechar o Linux inteiro, o mantenedor testar no uso ("verificando tudo"), e só então começar o port do Windows para Rust.
- **Situação:** **substituída por [D-25](#d-25).** O teste em uso aconteceu em parte: o mantenedor testou a `linux-v0.3.0` (relatou os problemas 10 e 11) e a `linux-v0.4.0` (aprovou a janela) e, em 11/12/2026, autorizou o port do Windows antes da validação das ações com senha — essa validação continua pendente (problema 9 de [PROJECT_STATUS.md](PROJECT_STATUS.md#problemas-conhecidos)).
- **Fonte:** conversa com o mantenedor (08/12/2026, 10:18 e 10:21). **[relatado]**

<a id="d-15"></a>
## D-15 — Releases Linux separadas (`linux-vX.Y.Z`) e não marcadas como prévia

- **Decisão:** a versão Linux é publicada em release própria, com nome `linux-vX.Y.Z` tirado do `Cargo.toml`, sem ser prévia.
- **Evolução:** o PR #5 criou o workflow publicando como **prévia**; o `.deb` ficou escondido e sem link. O PR #7 trocou isso: releases Linux deixam de ser criadas com `--prerelease`, o README ganhou a seção *Download* e a `linux-v0.2.0` foi editada à mão. **A decisão original (prévia) está substituída.**
- **Justificativa:** quem entra na página do repositório precisa achar o pacote.
- **Consequências:** a release "Latest" do repositório passa a ser a do Linux enquanto não sair uma versão nova do Windows; o badge de versão do README segue a Latest.
- **Situação:** ativa. **Fonte:** PR #5 e PR #7; `.github/workflows/release-linux.yml`. **[conferido]**

<a id="d-16"></a>
## D-16 — Portão de release: CI aprovado no commit, aceitando ancestral

- **Decisão atual:** nenhuma release (Windows ou Linux) é publicada sem o CI correspondente aprovado **no commit ou em um ancestral** (até 6 níveis, caminhando de verdade pelos pais). A conferência compara o `headSha` das últimas 30 execuções **localmente**, com até 6 tentativas de 30 s.
- **Justificativa:** `gh run list --commit SHA` devolve vazio neste repositório mesmo para commit com execução verde; a listagem indexa com atraso; e um commit que só muda documentação ou workflow nunca dispara o CI do Rust (filtro de caminho), o que bloquearia a release para sempre.
- **Evolução (decisões substituídas):**
  1. CI aprovado **no mesmo commit** (PR #1, v1.6.1) — regra original, mantida para código de aplicativo.
  2. Até 6 tentativas de 30 s (PR #9) — mantida.
  3. Ancestral "imediato" calculado com `head -n 6` sobre `git log` (PR #10) — **substituída**: o comando só devolvia 2 linhas, então o portão nunca passava do avô.
  4. Caminhada real pelos pais + comparação local de `headSha` (PR #11) — **vigente**.
- **Consequências:** o portão fica mais tolerante com commits de documentação, mas código de aplicativo só publica com CI verde no commit exato em que mudou.
- **Situação:** ativa. **Fonte:** PR #9, #10 e #11; `.github/workflows/release.yml` e `release-linux.yml`. **[conferido no código dos workflows]**

<a id="d-17"></a>
## D-17 — `.deb` montado com `dpkg-deb` puro

- **Decisão:** o pacote Linux é montado por `linux/pacote.sh` usando só `dpkg-deb`, sem `debhelper`/`dpkg-buildpackage`; a versão vem do `Cargo.toml` via `cargo metadata`.
- **Contexto (substituído):** o plano inicial do `linux/README.md` previa `dpkg-buildpackage`.
- **Justificativa:** menos dependências de build; a versão nunca diverge do código.
- **Consequências:** o pacote não tem scripts de maintainer (pré/pós-instalação); a pasta `/var/lib/driverprecision` é criada pelo próprio helper em tempo de execução.
- **Situação:** ativa. **Fonte:** PR #5; `linux/pacote.sh`. **[conferido]**

<a id="d-18"></a>
## D-18 — Os testes de integridade do Python são a especificação do núcleo Rust

- **Decisão:** `tests/test_integridade.py` (backup transacional, exclusividade, download confinado, HTTPS e domínios, comandos sem shell, extração de `.zip`) descreve os contratos que a reescrita em Rust tem de cumprir. Mudar um comportamento dali é decisão de projeto, não refatoração.
- **Justificativa:** o contrato fica executável, e o port não depende de ninguém lembrar da conversa.
- **Situação:** ativa. **Fonte:** [CONTRIBUTING.md](CONTRIBUTING.md), regra 8; [docs/COMO-FUNCIONA.md](docs/COMO-FUNCIONA.md#desenvolvimento). **[conferido: 38 testes no arquivo]**

<a id="d-19"></a>
## D-19 — Cadeia de build verificável: actions e dependências fixadas por hash

- **Decisão:** as actions dos workflows são referenciadas pelo hash do commit; `requirements-build.txt` e `requirements-dev.txt` trazem o hash de cada arquivo do PyPI e são instalados com `--require-hashes`; `pip-audit` roda no CI.
- **Justificativa:** a tag de uma action é móvel; um tag novo numa dependência não muda o build sem revisão.
- **Situação:** ativa. **Fonte:** PR #1; comentários nos workflows. **[conferido]**

<a id="d-20"></a>
## D-20 — Fluxo de trabalho no GitHub: branch + pull request, CI verde antes do merge

- **Decisão:** toda mudança entra por branch e pull request; o merge só acontece com o CI verde, por **merge commit** (`gh pr merge --merge`), preservando os commits do branch no histórico.
- **Justificativa:** o CI roda no pull request antes de o código chegar ao `main`; o merge commit mantém rastreável o que entrou em cada PR.
- **Consequências:** nada é enviado direto ao `main`. A 1ª a 11ª mudança do repositório entraram assim **[conferado: 11 PRs, todos mergeados com merge commit]**.
- **Situação:** ativa. **Fonte:** regra do mantecedor (conversa de desenvolvimento); histórico do repositório. **[relatado]**

<a id="d-21"></a>
## D-21 — A máquina do desenvolvedor é a máquina de trabalho

- **Decisão:** o desenvolvimento acontece no computador de trabalho/produção do mantenedor (Ubuntu 24.04). Durante o desenvolvimento **nada é instalado nem alterado no sistema**; testes em Windows real rodam no GitHub Actions; a janela do Linux é compilada contra um sysroot temporário com as bibliotecas de desenvolvimento (ver [linux/README.md](linux/README.md#libs-de-desenvolvimento-da-janela-uma-vez)).
- **Justificativa:** declarada pelo mantenedor no início do trabalho ("esta é minha máquina de produção, cuidado").
- **Consequências:** operações que peçam senha ou mudem o sistema não são testadas localmente durante o desenvolvimento; dependem do CI ou do teste em uso do mantenedor.
- **Situação:** ativa. **Fonte:** conversa com o mantenedor (07/12/2026, 14:43). **[relatado]**

<a id="d-22"></a>
## D-22 — SMART dos discos lido pelo udisks2, sem senha

- **Decisão:** a *Saúde do disco (SMART)* é lida pelo serviço do sistema udisks2 (D-Bus, através do `busctl`), e não pelo `smartctl` dentro do binário privilegiado. Disco que se declara falhando (SATA, `SmartFailing`) ou com aviso crítico (NVMe, `SmartCriticalWarning`) é **Atenção**; disco a 70 °C ou mais é **Aviso**. Medição guardada pelo udisks2 com mais de 15 minutos: o app pede a atualização (`SmartUpdate`) e relê; se o pedido é recusado, mostra a medição que existe, com a idade. Sem udisks2, ou sem nenhum disco que informe saúde (pendrives, caixas USB), é **"não se aplica"** ([D-12](#d-12)).
- **Justificativa:** escolha do mantenedor ("sem senha, pelo udisks2"): a leitura fica livre de senha como as outras verificações, e o udisks2 já resolve SATA, SAT (caixas USB) e NVMe. Não se monta linha de comando com nome de disco: o único dado que volta ao sistema é o caminho de objeto que o próprio udisks2 informou, e só depois de conferir a forma (prefixo `/org/freedesktop/UDisks2/drives/`, sem espaços nem caracteres de controle). Número de série nunca entra no que o app mostra.
- **Consequências:** menos detalhe que o `smartctl -a` (sem a tabela de atributos, sem teste de superfície) — por isso a dica de *Atenção* continua indicando o `smartmontools`, com senha, para quem quiser a tabela. O limiar de temperatura (70 °C) é do projeto, não do fabricante. A atualização depende o polkit liberar `org.freedesktop.udisks2.ata-smart-update` (liberado por padrão na sessão ativa do Ubuntu); sem isso o item funciona com a medição antiga. O parser do JSON segue o formato de `busctl --json=short`; se uma versão futura do `busctl` mudar o formato, o item vira "não se aplica" — nunca OK.
- **Situação:** ativa. **Fonte:** decisão do mantenedor (11/12/2026) **[relatado]**; leitura real nesta máquina, NVMe, sem senha, também de fora de sessão gráfica **[conferido em 11/12/2026, Ubuntu 24.04.5, udisks2 2.10.1]**; o formato das propriedades SATA vem do manual do udisks2 — não havia disco SATA na máquina **[hipótese]**; a dica de *Atenção* e a de *Aviso* não foram vistas com um disco falhando ou quente de verdade **[não testado]**.

<a id="d-23"></a>
## D-23 — Reparo e otimização são uma lista fechada (`Acao`), com confirmação antes da senha

- **Decisão:** o que o app faz por um item de Saúde ou de Otimização é um enum fechado (`dp_core::Acao`: `Swappiness`, `Trim`, `LimparCachePacotes`, `LimparDns`, `LimparTemporarios`, `DestravarImpressao`), levado no próprio `Resultado`. A janela mostra o botão só para o item selecionado, explica o que será feito num diálogo e só executa depois de **Continuar**; cada ação vira um verbete fixo do helper por `comando_privilegiado`. Um reparo só aparece quando o item **não está OK**; a otimização (swappiness, TRIM agora, cache do apt) aparece como ação opcional de um item de informação. A linha de comando continua somente leitura.
- **Justificativa:** escolhas do mantenedor (11/12/2026) sobre o que entra em cada página. A lista fechada impede a interface de pedir ao helper qualquer coisa fora do que ele valida e registra; a confirmação impede que um clique dispare algo que peça senha sem a pessoa saber o que será feito. A regra "sem reparo em item OK" é a do app do Windows e evita oferecer limpeza sem ganho.
- **Consequências:** limiar para oferecer a ação — cache do apt a partir de 100 MB, `/tmp` a partir de 1 GB, swappiness só quando acima de 10 (o app nunca aumenta). O reparo de DNS exige o `systemd-resolved` ativo (é o cache que ele limpa). `~/.cache`, revisões de snap, perfil de energia e programas da sessão continuam só medidos (fora de escopo). O que foi aplicado com sucesso refaz a verificação da página; o *Desfazer* segue sendo um único botão, do registro do helper.
- **Situação:** ativa. **Fonte:** decisão do mantenedor (11/12/2026) **[relatado]**; código e testes **[conferido em 11/12/2026, ramo `linux-03-janela`]**. **Não testado** com a senha de verdade; a fila de impressão parada é **[hipótese]**.

<a id="d-24"></a>
## D-24 — A janela do Linux segue o app do Windows: grade com caixinhas, barra de seleção e botões sempre no lugar

- **Decisão:** a janela foi refeita no modelo do app do Windows, depois do teste do mantenedor com a 0.3.0 (botões difíceis de clicar; a tela *Otimização* "só verifica"). (1) *Otimização* deixa de ser uma lista de leituras e passa a ser a tela de ajustes do Windows: **8 ajustes** com caixinha (swappiness 10, TRIM do SSD agora, TRIM automático toda semana, perfil de energia desempenho, tela nunca apagar, não suspender sozinho na tomada, mouse sem aceleração, limpar cache do apt), risco por ajuste e *estado atual* lido de verdade; barra **Marcar todos / Desmarcar todos / Marcar recomendados** e botões **Desfazer tudo / Desfazer / Aplicar N ajuste(s)**. (2) *Drivers* e *Jogos* ganham a mesma barra de seleção (o que está pendente já vem marcado) e **Instalar N driver(es) / componente(s)**. (3) *Saúde* ganha a área fixa **Reparos** (limpar cache DNS, destravar impressão, limpar temporários) e perde o *Desfazer* geral do rodapé, que ali não tinha o que desfazer. (4) As categorias da tabela **não colapsam mais**. Isto substitui, na prática, o "botão só para o item selecionado" da [D-23](#d-23); o resto da D-23 continua valendo (lista fechada `Acao`, reparo só em item que não está OK).
- **Justificativa:** escolha do mantenedor (11/12/2026): "é pra ser a versão de Linux; o intuitu é o mesmo". No app do Windows a pessoa marca o que quer e aplica de uma vez, e os botões ficam sempre no mesmo lugar — na 0.3.0 a linha de botões só existia quando havia seleção, e a tabela saltava.
- **Consequências:** a confirmação vale para tudo que muda o sistema — *Aplicar*, *Desfazer*, *Desfazer tudo*, *Instalar*, *Atualizar firmware* e cada reparo — e fechar o diálogo (botão, ESC ou clicar fora) é cancelar; só o **Continuar** pede a senha. Os ajustes do sistema marcados vão num **lote único** ao helper (uma senha só: verbete `lote`), e os três da sessão do usuário (`gsettings`, sem senha) são aplicados em seguida; os que precisam de senha não são tentados se a senha for cancelada. *Aplicar* só conta o que ainda dá para aplicar (estado ○ Padrão ou ◐ Parcial); "recomendado" é todo ajuste de risco Baixo ou Médio. **Perfil Desempenho** é o único de risco Médio (aquece mais em notebook); os outros sete são Baixo. *Desfazer* só fica habilitado com um ajuste marcado que tenha desfazer (TRIM agora e limpar cache do apt são pontuais: não há o que desfazer). A janela passa a ter tamanho mínimo de 960×690 para as oito linhas caberem sem rolar. Dentro de linhas, categorias e itens do menu não há mais widgets de texto (só retângulo clicável + pintura) e os rótulos não são selecionáveis — a causa dos cliques perdidos na 0.3.0.
- **Situação:** ativa. **Fonte:** pedido do mantenedor (11/12/2026) **[relatado]**; código, 133 testes (105 sem a janela + 28 da janela) e cliques de verdade na janela aberta em X11 **[conferido em 11/12/2026, Ubuntu 24.04.5 — menu, marcar/desmarcar, selecionar linha, abrir a confirmação e cancelar, Detalhes; com o monitor apagado, o servidor limitava os quadros]**. **Não testado:** *Continuar* com a senha de verdade (nenhum ajuste, lote, TRIM semanal, perfil de energia ou `gsettings set` foi executado); o diálogo no Wayland nativo; `fwupdmgr update`.

<a id="d-25"></a>
## D-25 — Port do Windows para Rust: mesmo comportamento, e o Python intacto até a validação

- **Decisão:** o app do Windows em Python/Tkinter (v1.6.1) é reescrito em Rust com o **mesmo comportamento**: as cinco áreas (Drivers, Jogos, Otimização, Saúde do PC, Escritório), os 52 ajustes do catálogo com desfazer transacional, os 23 componentes de Jogos, os 7 reparos da Saúde, a linha de comando (`scan`, `auto`, `baixar`, `instalar`), a regra de download (HTTPS, hash e assinatura antes de executar) e a de comando (lista de argumentos, nunca shell). Enquanto o port não é validado em uso pelo mantenedor, **a versão em Python não é alterada nem retirada**: continua sendo a versão publicada do Windows, a fonte da verdade do comportamento e a especificação ([D-18](#d-18)).
- **Justificativa:** escolha do mantenedor (11/12/2026). Depois de testar a `linux-v0.4.0` ("nessa você acertou"), ele autorizou o port ("podemos seguir com o port com o windows"), pediu que ficasse "perfeito" e que a versão do Windows não fosse mexida. A [D-14](#d-14) pedia a validação em uso do Linux inteiro antes; o mantenedor antecipou o sinal.
- **Alternativas:** manter só o Python no Windows — recusada pelo mantenedor (o plano é Rust nas três plataformas, [D-07](#d-07) e [D-08](#d-08)); portar "igual na tela" trocando regras — rejeitada: as regras são o produto ([D-01](#d-01)), e um comportamento diferente dos testes do Python é decisão de projeto, não refatoração ([D-18](#d-18)).
- **Consequências:** cada contrato de `tests/test_integridade.py` ganha um teste Rust equivalente; a parte que decide fica separada da que executa, para ser testada fora do Windows com uma implementação falsa (a lição do helper do Linux, [D-11](#d-11)); o que só roda no Windows é validado em Windows real no GitHub Actions ([D-21](#d-21)). As etapas estão em [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos). Continuam sendo decisão do mantenedor: o número da versão e o nome da release do Windows em Rust ([D-15](#d-15)) e a retirada da versão em Python. Ao conferir o tamanho do app para esta decisão, a contagem dos ajustes na documentação estava errada (30 + 30): o catálogo da v1.6.1 tem **52 ajustes — 34 na tela Otimização, 33 na Escritório, 16 nas duas, 1 fora das telas** (problema 13).
- **Situação:** ativa. **Fonte:** conversa com o mantenedor (11/12/2026) **[relatado]**; Python intacto desde a v1.6.1 (`git diff --stat v1.6.1 main` vazio para `*.py`, `tests`, `pyproject.toml` e afins) e contagem dos ajustes **[conferido em 11/12/2026, executando o código da v1.6.1 e das tags v1.4.0 a v1.4.5]**. Nenhuma linha do port foi escrita nessa data.

<a id="d-26"></a>
## D-26 — Base do Windows em Rust compila em qualquer sistema; só o I/O real é `#[cfg(windows)]`

- **Decisão:** a base do Windows desta etapa fica em `crates/dp-platform/src/windows/`, dividida em regras e I/O: texto do Python (`repr`, `unquote`, NFKC), `fnmatch`, `urllib.parse` (URL, `urljoin`, `quote`/`unquote`) e proxy/HTTP (ambiente, registro, `no_proxy`, redirecionamento, 3 tentativas) são funções puras; registro, comandos, arquivos atômicos, `IsUserAnAdmin` e o transporte HTTPS ficam atrás das traits `Registro`, `Comandos`, `Arquivos` e `Transporte`, com falsos em `windows/falso.rs`. O módulo é `pub mod windows;` em **todos** os sistemas; só as implementações reais levam `#[cfg(windows)]`. Regras que usam as traits (motores, páginas e binários) entram nas etapas seguintes; `dp-core` continua sem I/O ([D-10](#d-10)).
- **Justificativa:** o CI do Linux e a máquina do mantenedor rodam os mesmos testes de paridade que o Windows, sem depender de uma máquina Windows para cada ajuste; o que é exclusivo do Windows (registro, `CreateProcess` sem janela, SChannel) é compilado e testado no `windows-latest`. O Python 3.12.3 é a referência: as regras foram copiadas do fonte da biblioteca padrão e conferidas por vetores diferenciais, não por suposição.
- **Consequências:** (1) as versões dos testes diferenciais são registradas no código e neste documento; mudar o comportamento sem mudar o Python é decisão de projeto ([D-18](#d-18)). (2) O `User-Agent` e a versão do Rust vêm de `CARGO_PKG_VERSION` (`0.4.0` do workspace), não do `VERSION = "1.6.1"` do Python; o número da versão do Windows em Rust continua decisão do mantenedor ([D-15](#d-15)). (3) O `dp-platform` ganhou dependências por alvo: `libc`+`serde`+`serde_json` só no Linux, `windows-sys` (registro, processos, shell) e `ureq` (`native-tls-no-default`, raízes do Windows) só no Windows. (4) O mapa de ambiente precisa chegar com as chaves em maiúscula, como o `os.environ` do Windows entrega (o `std::env::vars` preserva a caixa). (5) Diferenças aceitas e registradas no PR: o proxy é sempre `CONNECT` em texto puro, o TLS usa as raízes do Windows, não há gzip nem cookies, um port de proxy fora de 0–65535 e dígitos não ASCII na porta caem em erro antes da conexão, e *lone surrogates* viram U+FFFD na conversão para UTF-8. XML, hash e assinatura ficam para as etapas de download.
- **Situação:** ativa. **Fonte:** [D-25](#d-25) e as etapas de [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos) **[relatado]**. Em 14/12/2026: `cargo test` com **198 testes** (13 + 114 + 43 + 28), clippy e fmt limpos no Linux; compilação cruzada `x86_64-pc-windows-msvc` de `dp-core`/`dp-platform` com clippy `-D warnings` limpa; **54.618 vetores diferenciais** iguais ao Python 3.12.3 no Linux **[conferido]**. **Não testado:** nada do Rust em máquina Windows de uso; os testes do CI `Rust (Windows)` passaram no `windows-latest` (59 s, PR #24).

<a id="d-27"></a>
## D-27 — Regras de driver no `dp-core`; fontes atrás da trait `Acesso`, com falsos nos testes

- **Decisão:** na etapa 3 do port, as **decisões** de driver ficam em `crates/dp-core/src/windows/drivers.rs` (sem I/O): `avaliar` e as 11 classificações, prioridade OEM/NV/AMD/WU/CAT, especificidade dos Hardware IDs, versões que não podem voltar, `estavel`, `classe_pelos_ids`, `nv_norm`/`nv_produto` e `amd_sku`. As **fontes** (Lenovo, Dell, HP, NVIDIA, AMD, Windows Update e Catálogo) ficam em `crates/dp-platform/src/windows/fontes/`, atrás da trait `Acesso` (`cache_ler`, `cache_gravar`, `cache_apagar`, `baixar`, `expandir_cab`, `powershell`, `amd_versao_instalada`), com `AcessoFalso` nos testes e `AcessoReal` só em `#[cfg(windows)]`. `id_match` fica na plataforma porque usa o `fnmatch` já portado; `especificidade_pacote` vem do núcleo.
- **Justificativa:** manter a regra pura no núcleo é o que permite testar a decisão de cada dispositivo no Linux e no Windows com o mesmo vetor; a fonte só descreve o que a fabricante publica. A trait `Acesso` (e não funções livres) deixa a fonte testável com XML e respostas gravadas, sem rede — que é como a paridade com o Python foi conferida.
- **Consequências:** (1) `Acesso` exige `Sync` porque Lenovo baixa descritores num pool de 8, o Catálogo consulta até 6 dispositivos ao mesmo tempo e NVIDIA/AMD/Catálogo rodam juntos; os falsos usam `Mutex`. (2) O XML dos catálogos é lido com `roxmltree`, recusando DTD/entidades e documento acima do tamanho esperado, e aceitando UTF-8 ou UTF-16 (BOM ou declaração). (3) `expandir_cab` usa o `expand.exe` e escolhe o maior arquivo de forma recursiva, como o `rglob` do Python. (4) O `Candidato` ganhou `status`/`note` (Dell "VERIFICAR") e `titulo` serializa como `title`. (5) Nenhuma `.py` nova no repositório: os geradores de vetores ficaram fora; a receita está no comentário dos testes. (6) Diferença aceita: o Python engole erro de fonte com `_safe` e loga; no Rust as fontes usam `.ok()`/`unwrap_or_default()` para o mesmo efeito, ainda sem log.
- **Situação:** ativa. **Fonte:** [D-25](#d-25), [D-26](#d-26), [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos) e o PR da etapa 3 **[conferido em 14/12/2026]**: **2.214 vetores diferenciais do núcleo** e **908 das fontes**, mais 6 cenários completos de fonte com I/O falso, iguais ao Python 3.12.3; `cargo test` com **261 testes** no workspace, fmt e clippy (`-D warnings`, também na compilação cruzada `x86_64-pc-windows-msvc`) limpos. **Não testado:** as fontes reais (sem rede) e nada do Rust em máquina Windows de uso.

## D-28 — Ajustes do Windows no `dp-core`; motor, backup e a trava de operação na plataforma

- **Decisão:** na etapa 4 do port, o **catálogo dos 52 ajustes** e as decisões puras ficam em `crates/dp-core/src/windows/otimizacao/`: `catalogo.rs` (gerado do Python, com `Risco`, `Perfil`, `Tipo`, `RegValor`, `Pc`, `Ajuste`, `Verificacao` e o `verifica` da hibernação) e `mod.rs` (`por_id`, `do_perfil`, `ordem_cats`, `controlado_pela_ti`, `bloqueado`, a sonda de hibernação, `ps_ativo`, `bcd_ligado`, `Ambiente`, `Estado`). O **motor com I/O** (`Motor`: backup write-ahead, `estado`, `aplicar`/`desfazer`, `original`, `mudancas`, `restaurar_original`, `cmd_restaurar`, `listar`, `aplicados`), o **backup** (JSON compatível com o `otimizacao_backup.json` do Python), a trait **`Sistema`** (registro, comandos, arquivos, relógio, dormir, log, ambiente, bateria e hibernação) e a **trava de uma operação por vez** ficam em `crates/dp-platform/src/windows/otimizacao/` e `crates/dp-platform/src/windows/trabalho.rs`. `Raiz` e `Valor` passaram de `registro.rs` para o `dp-core` e são reexportados pela plataforma. `SistemaReal` só existe em `#[cfg(windows)]`; os testes usam `SistemaFalso` (registro em memória, comandos encomendados, arquivos em memória, relógio e dormidas injetáveis).
- **Justificativa:** manter a regra longe do sistema operacional é o que permite testar cada ajuste, perfil, hibernação e estado no Linux e no Windows com os mesmos casos; o motor só descreve a ordem segura (salvar antes de escrever). É a mesma separação de [D-10](#d-10) e [D-26](#d-26).
- **Consequências:** (1) o backup é **write-ahead**: a entrada do ajuste é gravada antes da primeira alteração e o arquivo só é apagado depois de tudo aplicado/desfeito; falha no meio deixa o backup íntegro para a próxima tentativa. (2) O backup guarda os valores originais de registro (tipo e valor) e de energia, e a restauração regrava só os tipos `DWORD`/`SZ`/`MULTI_SZ`/`EXPAND_SZ` (os demais são apagados), como o Python. (3) `Trabalho` é reentrante na mesma thread (os lotes da interface rodam dentro dela) e exclusivo entre threads, com a mensagem de "operação em andamento" do Python. (4) Os *quirks* foram preservados: `todos_planos` usa o alvo do catálogo (o valor lido só decide se a configuração existe no PC), `pc` sem `dc` não grava `/setdcvalueindex`, `ps_ativo` não faz `trim`, e as mensagens de motivo e de estado continuam as do Python. (5) Nenhum `.py` novo no repositório.
- **Situação:** ativa. **Fonte:** [D-25](#d-25), [D-26](#d-26), [D-27](#d-27), [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos) e o PR da etapa 4 **[conferido em 14/12/2026]**: **49 testes novos**, **310 testes no workspace** (0 falhas), fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc`; os contratos de backup/exclusividade de `test_integridade.py`, de `test_otimiza_jogos.py` e da Otimização de `test_escritorio_saude.py` reescritos. **Não testado:** em máquina Windows de uso, e os comandos reais `powercfg`/`bcdedit`/`manage-bde`/PowerShell (o motor foi exercitado com o `SistemaFalso`).

<a id="d-29"></a>
## D-29 — Jogos e Saúde: catálogo e avaliação no `dp-core`; leitura e reparos na plataforma

- **Decisão:** na etapa 5 do port, o **catálogo dos 23 componentes de jogos** (22 instaláveis e o `vulkan`, que só informa), `por_id`, `pendentes`, `Item` e as verificações puras (`vc14`, `dll`, `desinstalador`, `directx`, `net35`, `net48`, `desktop`, `xna`, `openal`, `webview2`, `vulkan`, `directplay`) ficam em `crates/dp-core/src/windows/jogos.rs`. A **Saúde** segue a mesma separação: o `PS_DIAG`, a avaliação pura `avaliar` (com `Situacao` `OK`/`ATENÇÃO`/`PROBLEMA`/`INFO`), os **7 reparos**, `ultima_frase` e `sfc_nao_corrigiu` ficam em `crates/dp-core/src/windows/saude.rs`; a leitura da máquina e a execução ficam em `crates/dp-platform/src/windows/jogos.rs` e `.../saude.rs`, atrás da trait `Sistema`. A trait ganhou `rodar_com` (prazo por chamada: 60 s a 5400 s), `ambiente`, `existe`, `subpastas` e `sys32`; o `SistemaFalso` também as implementa.
- **Justificativa:** o estado de cada componente e cada item da Saúde é uma decisão sobre dados (registro, arquivos, JSON do PowerShell), então pode ser exercitado no Linux e no Windows com os mesmos casos. O I/O só descreve como ler e como agir. É a mesma separação de [D-10](#d-10), [D-26](#d-26) e [D-28](#d-28).
- **Consequências:** (1) o download, a conferência de assinatura e a instalação dos componentes **não** entram nesta etapa: `_baixar`, `_assinar`, `instalar_um` e `RC_OK` ficam para a etapa 6, conforme o [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos). (2) Os *quirks* do Python foram preservados: `_directplay` engole a exceção do PowerShell e responde `FALTA`; `Sysnative` vence `System32` quando existe; `DirectX` mostra no máximo 4 nomes e `...`; `desktop` pega a última versão na ordem de `vtuple`; `pendentes` exclui opcionais e `INFO`; firewall sem `ligado` conta como desligado; o SFC devolve 0 mesmo quando não conseguiu corrigir e a mensagem manda rodar o DISM; `_ultima_frase` descarta barras de progresso com `%`. (3) `executar` dos reparos entra na mesma `Trabalho` da etapa 4: um reparo por vez, reentrante na thread da interface e exclusivo entre threads. (4) Nenhum `.py` novo no repositório.
- **Situação:** ativa. **Fonte:** [D-25](#d-25), [D-26](#d-26), [D-27](#d-27), [D-28](#d-28), [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos) e o PR da etapa 5 **[conferido em 14/12/2026]**: **27 testes novos**, **337 testes no workspace** (0 falhas), fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc`; os contratos de `test_otimiza_jogos.py` (Jogos) e da Saúde de `test_escritorio_saude.py` reescritos com o `SistemaFalso`. **Não testado:** em máquina Windows de uso, o PowerShell real, `ipconfig`/`netsh`/`chkdsk`/`sfc`/`DISM` reais e a limpeza de `%TEMP%` real.

<a id="d-30"></a>
## D-30 — Download, instalação e relatório: bytes e processos na plataforma; as decisões no `dp-core`

- **Decisão:** na etapa 6 do port, as **regras puras** ficam em `crates/dp-core/src/windows/`: `inventario.rs` (o `PS_INVENTARIO` copiado byte a byte, `inventario_de_json` e a normalização do Python, inclusive os `null` do PowerShell), `relatorio.rs` (`DataHora`, `Estado`, `resumo_console`, `relatorio_html`, `recomendados`, `avisos_site_fabricante`, `achar_cands`) e `instalacao.rs` (`RC_OK`/`RC_REBOOT`, `codigos`, `comando_do`, `argv_bruto`, `exe_sistema`, `comando_catalogo`, `PS_WU_INSTALL`/`script_wu`/`ler_resultado_wu`, `conferir_versao`, `assinatura_invalida`). O **I/O** fica em `crates/dp-platform/src/windows/`: `hash.rs` (SHA-256 e MD5), `zip.rs` (leitor e extração segura de ZIP), `download.rs` (`url_download_catalogo`, nome confinado, `baixar_um` com hash e Authenticode), `inventario.rs`, `scan.rs` (as sete fontes, a ordem, o `ultimo_scan.json`, o HTML e `abrir_relatorio`), `instalacao.rs` (ponto de restauração, `instalar_um` por fonte, `instalar_lista`), `relogio.rs` (`GetLocalTime`) e o download/instalação dos jogos. A trait `Acesso` ganhou `baixar_para`, `postar`, `expandir` e `assinatura`; a trait `Sistema` ganhou `rodar_em` (pasta de trabalho).
- **Justificativa:** é a mesma separação de [D-10](#d-10), [D-26](#d-26), [D-27](#d-27), [D-28](#d-28) e [D-29](#d-29). O que decide (o hash confere? a assinatura é do fabricante? o código de saída é sucesso? qual candidato instalar?) é dado e pode ser exercitado no Linux; o que toca a máquina (bytes, ZIP, `expand.exe`, `pnputil`, `msiexec`, PowerShell e `ShellExecuteW`) fica atrás das traits, com `AcessoFalso`/`SistemaFalso` nos testes.
- **Consequências:** (1) o **ZIP é um leitor mínimo** sobre `flate2` + `crc32fast`, não o crate `zip`: mesmas recusas do Python (caminho absoluto ou com `..`, link simbólico, total acima do limite) mais a conferência de CRC, com menos dependências. O **MD5 é escrito à mão** em `hash.rs`, como o SHA-256. (2) A **linha de comando do Windows** é o binário `driverprecision` compilado com `--no-default-features` (`cli.rs`); sem argumentos ela mostra o uso até a janela entrar na etapa 7. (3) O `scan` recebe `DataHora` do chamador (Windows: `GetLocalTime`; fora: UTC). (4) O `ultimo_scan.json` grava `fontes` como o **objeto** `{"OEM": "..."}` do Python (na ordem da coleta) e o leitor aceita também a lista do primeiro formato do port. (5) Nenhum `.py` novo no repositório; a receita dos vetores fica em comentário no teste.
- **Situação:** ativa. **Fonte:** [D-25](#d-25), [D-26](#d-26), [D-27](#d-27), [D-28](#d-28), [D-29](#d-29), [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos) e o PR da etapa 6 **[conferido em 14/12/2026]**: **386 testes no workspace** (0 falhas), fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc` (inclusive `driverprecision --no-default-features`); o Python v1.6.1 segue intocado (`git diff --stat v1.6.1 -- '*.py' tests` vazio). **Não testado:** em máquina Windows de uso, o transporte real (`ureq`/SChannel), os sites das fontes, `expand.exe`/PowerShell/`pnputil`/`msiexec` reais e o download/instalação reais.

<a id="d-31"></a>
## D-31 — A janela é uma só (`dp-janela`); o que muda por sistema fica atrás de `Plataforma`

- **Decisão:** na etapa 7 do port, a janela da 0.4.0 do Linux saiu de `crates/driverprecision/src/gui/` e virou a crate comum **`crates/dp-janela`**, usada pelos dois sistemas. A tela (menu, cabeçalho, tabela com caixinhas, linha de estado, botões fixos, "Detalhes" e o diálogo de confirmação) é desenhada uma vez só; o que muda fica na trait `Plataforma`: os textos e as colunas de cada página (`info`), a leitura (`ler`), o que os botões contam (`contagem`), a confirmação de cada pedido (`pedido`) e os botões secundários (`extras`/`extra`). O Linux manteve o comportamento atual em `dp-janela/src/linux/`; o Windows ganhou `dp-janela/src/windows/` — `dados.rs` e `paginas.rs` puros (compilam em qualquer sistema, com testes) e `etapas.rs`/`threads.rs`/`PlataformaWindows` só no Windows.
- **Justificativa:** a janela é a mesma do app do Windows (`driverprecision_gui.py` + `driverprecision_abas.py`) e o Linux já a tinha reescrito no mesmo modelo ([D-24](#d-24)). Duplicar a tela para o Windows criaria duas telas que envelhecem em ritmos diferentes — o defeito que a 0.4.0 do Linux acabou de corrigir (botões que não clicavam). Com uma tela só, um clique novo é testado uma vez e vale para os dois sistemas. É a mesma separação de [D-10](#d-10), [D-26](#d-26), [D-27](#d-27), [D-28](#d-28), [D-29](#d-29) e [D-30](#d-30).
- **Consequências:** (1) `Leitura.dados` guarda o que a plataforma leu num tipo neutro (`Box<dyn Any + Send + Sync>`) — a janela não olha para dentro; `contagem` e `pedido` fazem o *downcast* para o `Dados` da plataforma. (2) `Leitura.recomendados` ficou **separado** de `pre_marcados`: no Windows a Otimização abre com tudo desmarcado, como o Python, e "Marcar recomendados" marca risco baixo/médio, estado PADRÃO/PARCIAL e `recomendado`; no Linux os dois conjuntos são iguais. (3) `Plataforma::extras` recebe a leitura: o "Ver relatório completo" e o "Abrir site da AMD" só aparecem depois do `scan` (o relatório existe / há aviso da AMD). (4) `Contagem` ganhou `desfazer_tudo`: no Windows o "Desfazer tudo" não exige marcar nada e age no que o app aplicou naquela tela. (5) No Windows, `Drivers` e `Jogos` só leem de verdade depois de o primeiro "Verificar" ser clicado (`Dados::NaoLido`), como o Python (o `scan` leva de 1 a 3 minutos); Otimização e Saúde leem ao abrir a página. (6) O binário do Windows reabre elevado pelo UAC (`reabrir_como_admin`, `--sem-elevar`) e, com a janela compilada, é a interface; `--no-default-features` continua sendo o CLI. (7) Desvios conscientes do Python: a página Drivers relê (novo `scan`) ao terminar uma instalação, em vez de manter a lista e esperar o clique em "Verificar de novo"; o "Desfazer" sempre pede confirmação (mais seguro); com linhas pendentes e nada marcado, o botão principal vira "Verificar de novo" em vez de "Nada marcado". (8) Nenhum `.py` novo no repositório.
- **Situação:** ativa. **Fonte:** [D-24](#d-24), [D-25](#d-25), [D-26](#d-26), [D-27](#d-27), [D-28](#d-28), [D-29](#d-29), [D-30](#d-30), [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos) e a etapa 7 no PR #29 **[conferido em 14/12/2026]**: **399 testes no workspace** (0 falhas: `dp-core` 90, `dp-platform` 225, `dp-janela` 41 e `dp-priv` 43), fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc` (a janela com as features padrão e o CLI com `--no-default-features`); o Python v1.6.1 segue intocado (`git diff --stat v1.6.1 -- '*.py' tests` vazio). **Não testado:** em máquina Windows de uso (a janela, o UAC/`ShellExecuteW`, as leituras, a instalação e os reparos reais), a janela no Wayland nativo e `abrir_url`/`abrir_relatorio` de verdade.

<a id="d-32"></a>
## D-32 — Integração em Windows real no CI e release própria do `.exe` (`windows-vX.Y.Z`)

- **Decisão:** na etapa 8, que fecha o port, a `tests/integracao_windows.py` foi reescrita em Rust em `crates/dp-platform/tests/integracao_windows.rs` — os mesmos grupos (`otimiza`, `jogos`, `links`, `drivers`, `oem`, `pecas`, `nvidia`, `amd`, `sites`, `saude`), todos `#[ignore]` e rodados com `--test-threads=1` na máquina descartável do GitHub Actions, um grupo por passo, com `if: always()` para nenhuma falha esconder as seguintes. O workflow **Integração em Windows real (Rust)** roda em `windows-2022` e `windows-2025` e, como a janela usa `wgpu` (no Windows, D3D12 do próprio sistema, sem depender de OpenGL), compila o `.exe` e confere que a janela aparece; o print da tela vai como artefato. O workflow **Release (Windows, Rust)** publica o `.exe` numa release **própria**, `windows-vX.Y.Z`, cuja versão vem do pacote `driverprecision` no `Cargo.toml` (hoje `0.4.1`), e só depois de o **Rust (Windows)** e a **Integração** passarem **no mesmo commit**; a release do app em Python continua sendo `vX.Y.Z` e a do Linux, `linux-vX.Y.Z`. O binário passou a ter **ícone, versão e manifesto** embutidos por `crates/driverprecision/build.rs` + `winres` (build script só no Windows): o manifesto pede `requireAdministrator`, como o `--uac-admin` do PyInstaller, e declara Windows 10/11 e caminhos longos — o mesmo manifesto do app em Python v1.6.1, sem `assemblyIdentity`; o DPI por monitor é ligado pelo `winit` na abertura. No Windows, o build com a janela é um app **de subsistema GUI** (`windows_subsystem = "windows"`, como o `--noconsole` do PyInstaller), sem janela de console atrás da interface; o build do CLI (`--no-default-features`) continua console, porque imprime a saída, e o smoke do CI confere o subsistema do `.exe`.
- **Justificativa:** o port só pode ser considerado pronto quando o código que altera um Windows de verdade (registro, jogos, drivers, downloads, reparos) é **executado** numa máquina descartável, e não apenas compilado de forma cruzada; é o que a `tests/integracao_windows.py` fazia para o Python desde a v1.5.0. A release em tag própria mantém a regra do [D-25](#d-25) — o Python v1.6.1 não muda e continua sendo a versão publicada do Windows —, ao mesmo tempo em que permite baixar e testar o `.exe` do port sem esperar a troca definitiva. O portão no mesmo commit (e não em ancestrais) impede que um `.exe` saia de um código que nunca passou pela integração. O manifesto dá ao `.exe` a mesma elevação que o PyInstaller dava ao app em Python, sem depender de o usuário abrir o programa e esperar a reabertura por `ShellExecuteW`.
- **Consequências:** (1) os testes de integração não entram na contagem do `cargo test` (são `#[ignore]`); o CI comum continua rápido e não toca na máquina. (2) No pull request, a integração só roda quando a etiqueta `integracao` é colocada (evento `labeled`), para não pesar em toda mudança; no `main` ela roda sozinha quando `crates/**`, `Cargo.toml`, `Cargo.lock` ou `assets/**` mudam. (3) `REPAROS_LONGOS=1` (que liga `chkdsk`, `sfc` e `DISM`, ~40 min) só é definido quando o diff do commit mexe na Saúde. (4) O gate da release procura uma run **verde no `headSha` do commit** (o `gh run list --commit` deste repositório devolve vazio mesmo com run verde; o workflow filtra as últimas 30 runs), tenta por até 3 minutos e, se não achar, **não publica**. (5) O `.exe` publicado é `DriverPrecision.exe` com `SHA256SUMS.txt`, em pré-release, e as notas saem das linhas marcadas `(windows-vX.Y.Z)` no CHANGELOG. (6) `winres` só é compilado quando o host é Windows; a compilação cruzada do Linux e o próprio Linux não têm `rc.exe` e continuam sem recursos embutidos (a reabertura por `ShellExecuteW`/`--sem-elevar` cobre esse caso). (7) Nenhum `.py` novo no repositório.
- **Situação:** ativa. **Fonte:** [D-25](#d-25) a [D-31](#d-31), [PROJECT_STATUS.md](PROJECT_STATUS.md#próximos-objetivos) e o PR #30.
  - **[conferido em 14/12/2026]:** **400 testes no workspace** (0 falhas), fmt e clippy `-D warnings` limpos no Linux e na compilação cruzada `x86_64-pc-windows-msvc` (o teste de integração e o binário com o `build.rs` compilam no alvo Windows), e o Python v1.6.1 intocado (`git diff --stat v1.6.1 -- '*.py' tests` vazio).
  - **[conferido em 14/12/2026, run 49399711797, commit `0af1ec2`]:** a **Integração em Windows real (Rust)** passou nos dois runners (`windows-2022` e `windows-2025`), com os dez grupos verdes — os ajustes foram aplicados e desfeitos no registro real, os componentes de jogos instalados, os catálogos Lenovo/Dell/HP consultados, os pacotes NVIDIA/AMD baixados e conferidos (hash e assinatura), os drivers lidos, e o diagnóstico e os reparos da Saúde executados. O smoke abriu o `.exe` compilado e viu a janela: `processos: 1 | janela: DriverPrecision — Seu PC em dia`.
  - **Defeitos que essa execução encontrou e corrigiu no próprio PR:** (1) o `ureq` ficava com o provedor TLS padrão (Rustls) sem a feature compilada e entrava em `panic!` em toda URL `https` — agora usa `NativeTls` com `RootCerts::PlatformVerifier`; (2) o comentário do manifesto embutido tinha `--`, que não é XML válido e fazia o Windows recusar o `.exe` com `side-by-side configuration is incorrect` — o manifesto agora é o mesmo do Python v1.6.1 e um teste (`crates/driverprecision/tests/manifesto.rs`) confere no CI que ele é XML bem formado; (3) a checagem de fabricante do grupo `pecas` comparava sem `(?i)` e reprovava todos os provedores — agora compara como o app (o `re.I` do Python).
  - **[conferido em 15/12/2026]:** a **`windows-v0.4.1` foi publicada** como pré-release (run 49534442723, tag no merge do PR #33, `97fabda`), com `DriverPrecision.exe` (13.688.320 bytes) e `SHA256SUMS.txt`; o download foi conferido com `sha256sum -c` (SHA-256 `6a8d6dcd…`) e o PE é subsistema **GUI** (2), sem console. A **`windows-v0.4.0` foi retirada** (a tag continua em `17f153a`, sem release): as duas primeiras execuções do workflow falharam por `$t:` inválido no PowerShell (PRs #31 e #32) e, quando publicou, o `.exe` abria console. O workspace subiu para `0.4.1`; o Linux publicado continua `linux-v0.4.0`. O smoke da integração passou a ler o cabeçalho PE e recusar `.exe` que não seja GUI.
  - **Não testado:** em máquina Windows de uso — nada do port foi aberto num PC do mantenedor; a janela, o UAC, o `ShellExecuteW`, as leituras, o download, a instalação, os reparos e o `abrir_url`/`abrir_relatorio` só rodaram na máquina descartável do Actions.
