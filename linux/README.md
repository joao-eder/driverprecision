# DriverPrecision para Linux (Rust)

Reescrita do DriverPrecision em Rust, começando pelo Linux (Ubuntu 24.04, `.deb`). A janela tem a
mesma identidade visual do app do Windows, e desde a 0.4.0 também o mesmo jeito de usar: tema
escuro, menu lateral com a logo, tabela com cabeçalho e categorias fixas, mensagem colorida e os
botões sempre no mesmo lugar na base. Marca-se com a caixinha o que se quer e clica-se em **Aplicar**
ou **Instalar**; *Saúde* tem a área fixa de **Reparos**.

**Versão atual: 0.4.0** (release `linux-v0.4.0`), com as quatro páginas: Saúde do PC, Drivers e
firmware, Jogos e Otimização. A 0.4.0 refez a janela depois do teste do mantenedor com a 0.3.0
(botões difíceis de clicar; *Otimização* que só verificava): **Otimização** passou a ter os
[8 ajustes do app do Windows](#otimização-os-8-ajustes-v040) com *Aplicar*, *Desfazer* e *Desfazer
tudo*; *Drivers* e *Jogos* ganhham a caixinha e *Instalar N*; *Saúde* ganhou a área *Reparos*.
A **leitura é sempre livre**; o que muda o sistema pede a senha via `pkexec`, e nada roda antes de
um diálogo de confirmação.
Os botões *Instalar* e *Desfazer*, que não funcionavam na 0.2.1, foram
[corrigidos na 0.2.2](#o-defeito-da-021-nos-botões-instalar-e-desfazer-corrigido-na-022) — mas
**nenhuma ação com senha foi validada em uso** (nem as da 0.2.2, nem as das versões seguintes).

Os comandos do `cargo` valem para a **raiz do repositório**, onde está o `Cargo.toml` do workspace
(os crates ficam em `crates/`; a pasta `linux/` guarda o empacotamento, as ferramentas de conferência
e este README — desde 11/12/2026, ver *Layout*):

```
cargo run --                             # abre a janela
cargo run -- saude [--json]              # as 17 verificações de Saúde
cargo run -- drivers [--json]            # firmware (LVFS) e drivers proprietários
cargo run -- jogos [--json]              # Vulkan, GameMode, MangoHud, GameScope, Wine, Steam
cargo run -- otimiza [--json]            # os 8 ajustes (estado atual) e as leituras: boot, inicialização, cache do usuário
cargo test                               # 133 testes (105 com --no-default-features): regras, parsers, cada verificação com fonte falsa, o helper e a janela
cargo test --features gui -p driverprecision  # os 28 testes da janela, sem abrir janela
```

### Páginas e ações (modelo de privilégio)

A **leitura é sempre livre**. O que muda o sistema vai pelo binário privilegiado
`driverprecision-priv` (crate `dp-priv`), que a janela chama por `pkexec` — o polkit pede a senha
do usuário (política `pacote/com.driverprecision.policy`). O helper aceita uma lista fechada de
ações (`instalar`, `remover`, `firmware`, `trim`, `swappiness`, `apt-limpar`, `dns-limpar`,
`tmp-limpar`, `impressao-destravar`, `trim-semanal`, `perfil-desempenho`, `lote` e `desfazer
[ACAO...]`), valida os nomes de pacote (sem shell, sem opções), e **registra toda ação em
`/var/lib/driverprecision/acoes.json` antes de
executar**: se não conseguiu registrar, não executa — vale para todas as ações. Se o programa chamado
devolver erro (pacote inexistente, sem rede…), a entrada é tirada do registro: nada foi feito, não há
o que desfazer. O botão **Desfazer** reverte na ordem inversa (instalar vira remover, e vice-versa;
o swappiness volta ao valor anterior e o arquivo `/etc/sysctl.d/99-driverprecision.conf` é
removido), uma única vez; o que foi desfeito sai do registro e a etapa que falha fica nele, para a próxima
tentativa repetir só ela. O `lote` junta vários ajustes do sistema numa chamada só, para o polkit
pedir a senha **uma vez**; o pedido inteiro é conferido antes da primeira ação.

Os três ajustes da **sessão do usuário** (tela nunca apagar, não suspender sozinho na tomada, mouse
sem aceleração) são preferências do próprio usuário no GNOME: a janela as grava com `gsettings set`
— sem senha, sem passar pelo helper — só com esquema, chave e valor da lista fechada
(`AJUSTES_USUARIO`, em `dp-platform/src/linux/otimizacao.rs`), e guarda o valor de antes em
`~/.config/driverprecision/ajustes.json` **antes** de gravar; o *Desfazer* devolve esse valor.

A linha de comando **continua somente leitura**: `saude` só avisa (`⚙ ação disponível na janela`)
quando um item tem reparo, e `otimiza --json` traz `ajustes` (os 8, com o `estado` atual) e
`informacoes` (as leituras).

### Otimização: os 8 ajustes (v0.4.0)

Funciona como no app do Windows: cada linha tem a caixinha, o risco e o **estado atual**, lido de
verdade na máquina (● Ativo, ○ Padrão, ◐ Parcial, — Não se aplica). Os recomendados que ainda não
estão ativos já vêm marcados; **Marcar todos**, **Desmarcar todos** e **Marcar recomendados** mudam a
seleção. **Aplicar N ajuste(s)** só conta o que ainda dá para aplicar (○ ou ◐), mostra a lista no
diálogo e só o **Continuar** executa.

| Ajuste | Risco | Senha | Quando dá para aplicar | Desfazer |
|---|---|---|---|---|
| Swappiness 10 (menos troca em disco) | Baixo | sim | o valor está acima de 10 (o app nunca aumenta) | volta ao valor anterior |
| TRIM do SSD agora | Baixo | sim | há SSD e o último TRIM foi há mais de 7 dias (ou nunca rodou) | — (ação pontual) |
| TRIM automático toda semana | Baixo | sim | o `fstrim.timer` está desligado ou parado | desliga de novo se estava desligado |
| Perfil de energia: desempenho | **Médio** | sim | a máquina tem o perfil *performance* e não está nele (ou o sistema o está reduzindo) | volta ao perfil anterior |
| Tela nunca apagar | Baixo | não | o GNOME apagaria a tela após algum tempo | devolve o valor anterior |
| Não suspender sozinho na tomada | Baixo | não | o GNOME suspenderia ou perguntaria | devolve o valor anterior |
| Mouse sem aceleração | Baixo | não | o mouse está com aceleração | devolve o valor anterior |
| Limpar cache do apt | Baixo | sim | cache do apt com 100 MB ou mais; nenhum programa é removido | — (ação pontual) |

Ordem de execução: primeiro os ajustes do sistema marcados, **num lote só** (uma senha); se a senha
for cancelada, nada mais é tentado; depois os da sessão. Se o registro do usuário
(`~/.config/driverprecision/ajustes.json`) não pode ser lido, o ajuste da sessão não é aplicado
(sem valor de antes guardado, não há como desfazer). No fim, a página é lida de novo. *Perfil de
energia: desempenho* é risco Médio porque o notebook pode esquentar mais; é escolha de quem usa.

**Desfazer** (dos ajustes marcados que têm desfazer) e **Desfazer tudo** também pedem confirmação e, para
os do sistema, a senha; o helper responde "nada para desfazer" quando o app não tinha mudado nada.
O que o sistema já fazia sozinho (TRIM semanal já ligado, swappiness já em 10) não é desfeito.

### Reparos da Saúde e os botões de Drivers e Jogos (v0.4.0)

- **Saúde**: a área fixa **Reparos**, embaixo da tabela, tem sempre os três botões — *Limpar cache
  DNS* (o DNS não respondeu e o `systemd-resolved` é quem resolve), *Destravar impressão* (alguma
  fila do CUPS está parada: cancela os trabalhos presos e só religa as filas paradas) e *Limpar
  temporários* (`/tmp` com 1 GB ou mais, só o que já passou do prazo do próprio systemd). O botão
  só fica habilitado quando há o que fazer, e o item que não está OK mostra "→ Reparo sugerido".
  Cada reparo abre a confirmação e só então pede a senha.
- **Drivers e firmware** e **Jogos**: caixinha por linha, **Marcar todos / Desmarcar todos** e
  **Instalar N driver(es)** / **Instalar N componente(s)** (o que está pendente já vem marcado; em
  *Jogos*, só os essenciais que faltam). Sem nada marcado o botão é *Verificar de novo*.
  *Atualizar firmware* é um botão separado e só fica habilitado com atualização pendente.
- A janela não monta comando: cada ação vira um dos verbetes da lista fechada
  (`comando_privilegiado`, `comando_privilegiado_lote`, `comando_desfazer`, em
  `dp-platform/src/linux/mod.rs`), e as listas são conferidas por teste.

**Não testado:** qualquer botão com a senha de verdade (instalar, firmware, os ajustes do sistema,
*Desfazer*, os três reparos), os `gsettings set` dos ajustes da sessão e a fila de impressão parada
de verdade — a leitura da linha parada do `lpstat` segue o formato do fonte do CUPS 2.4.11
**[hipótese]**; a linha de fila liberada é a desta máquina.

### O que foi conferido na janela (v0.4.0)

- 28 testes da janela **sem abrir janela** (`cargo test --features gui -p driverprecision`): a
  interface é desenhada num `egui::Context` de teste e os cliques vão nas posições reais dos
  widgets — menu, caixinhas, barra de seleção, botões da base, diálogo de confirmação (Continuar,
  Cancelar, fechar), área de Reparos, janela *Detalhes*, e o texto de cada botão.
- Cliques de verdade na janela aberta em X11 (XTest) **[conferido em 11/12/2026, Ubuntu 24.04.5]**:
  menu, marcar/desmarcar/recomendados, linha que desmarca e seleciona, *Aplicar*, *Desfazer*,
  *Desfazer tudo* e o reparo de DNS abrindo a confirmação, *Cancelar* fechando sem mudar nada,
  *Detalhes* abrindo e fechando, *Verificar de novo*. Nenhum *Continuar* foi clicado.
- **Não conferido:** a janela nova aberta no Wayland nativo (o teste foi em X11/XWayland).

### O defeito da 0.2.1 nos botões *Instalar* e *Desfazer* (corrigido na 0.2.2)

Encontrado em auditoria (10/12/2026) e reproduzido com `apt-get` falso. Na 0.2.1:

- `instalar`/`remover` repassam ao `apt-get` o verbo em português (`apt-get instalar …`); o apt só
  aceita `install`/`remove`, e recusa com código 100 — o botão **Instalar** não instala nada.
- `desfazer` inverte a direção duas vezes (o plano já inverte e o laço inverte de novo) e não zera o
  registro, então um segundo *Desfazer* repete o mesmo plano.
- `firmware` e `trim` executam mesmo quando o registro falha.

**Corrigido na 0.2.2.** O helper chama `install`/`remove`; o *Desfazer* reverte uma única vez e tira
do registro o que desfez; `firmware` e `trim` também recusam sem registro; e o campo `quando` do
registro passou a trazer data e hora locais. O CI não executa o `pkexec`, então o caminho feliz do
helper é testado de outra forma: a função que atende recebe o executor como parâmetro, e 13 testes de
unidade (em `src/main.rs`) rodam tudo com um executor falso que só anota as chamadas — instalar e
remover chegando ao apt com os verbos do apt, desfazer na ordem inversa, etapa que falha continuando
no registro, e recusa quando não há registro — ou ação recusada pelo programa saindo do registro.
`cargo test` roda esses testes no CI.

Para conferir sem root e sem tocar no sistema (ferramentas falsas e, nos passos 5 e 6, o `apt-get`
real em modo simulação): `bash linux/ferramentas/reproducao_dp_priv.sh` (na raiz do repositório). No
fim o script compara tudo com o esperado e sai com código 1 se algum passo divergir. Detalhe em
[TROUBLESHOOTING.md](../TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam).

**Ainda não validado:** nenhuma ação com a senha de verdade foi executada — instalar, *Atualizar
firmware*, *Desfazer*, os três reparos e os cinco ajustes do sistema precisam do teste em uso pelo
mantenedor.

### Pacote `.deb`

```bash
cargo build --release                       # na raiz do repositório
linux/pacote.sh                             # gera target/debian/driverprecision_X.Y.Z-1_amd64.deb
sudo apt install ./target/debian/*.deb      # instala; o app entra no menu como "DriverPrecision"
```

O pacote leva os dois binários, o atalho de menu (`.desktop`) e os ícones para `/usr/share`; a versão vem
do `Cargo.toml` do workspace (a do pacote `driverprecision`), então nunca diverge do código. O CI ("Rust (Linux)") monta o `.deb` a cada mudança
para garantir que o empacotamento não quebra, e o workflow **Release (Linux)** publica o pacote na
release `linux-vX.Y.Z` do GitHub quando a versão do `Cargo.toml` ainda não tem release.

## Layout

O workspace do Cargo está na **raiz do repositório**: `Cargo.toml`, `Cargo.lock`, `crates/` e o
`target/` do cargo. A pasta `linux/` guarda o empacotamento (`pacote.sh`, `pacote/`), as ferramentas
de conferência (`ferramentas/`) e este README. Até 11/12/2026 o workspace ficava em `linux/`
(`linux/crates/`); mudou de lugar para o port do Windows usar os mesmos `dp-core` e `dp-platform`
([D-25](../DECISIONS.md#d-25)). Os quatro crates de hoje são os do Linux:

| Crate | O que é | O que não faz |
|---|---|---|
| `dp-core` | Níveis (`Ok`…`Atencao`), `Resultado`, `Relatorio` e as regras puras (quanto de disco livre é aviso, saúde da bateria…) | nenhuma chamada de sistema |
| `dp-platform` | A trait `Fonte` (arquivo, listagem, comando sem shell com timeout, espaço em disco) e o Linux sobre ela: Saúde, Drivers, Jogos, Otimização | nada de interface |
| `driverprecision` | O binário: a janela (`egui`/`eframe`, em `src/gui/`) e a linha de comando, os dois sobre os mesmos coletores | regras e ações privilegiadas |
| `dp-priv` | O único pedaço que roda com privilégio (`driverprecision-priv`, via pkexec): pacotes do apt, firmware, TRIM, swappiness, TRIM semanal, perfil de energia, lote e as limpezas (cache do apt, DNS, temporários, fila de impressão), com registro para desfazer | qualquer coisa além da lista fechada de ações |

Toda leitura passa por `Fonte`: os testes usam uma fonte falsa com as saídas reais das ferramentas
(`lsblk`, `systemctl`, `pro security-status`, `ubuntu-drivers devices`…), então cada verificação é
testável em qualquer máquina. Comandos rodam **sem shell**, com `LC_ALL=C` e timeout de 20 s.

A janela é a feature padrão `gui`; para compilar só a linha de comando (servidor, CI mínimo):

```
cargo build --release --no-default-features -p driverprecision
```

### Libs de desenvolvimento da janela (uma vez)

```
sudo apt install pkg-config libx11-dev libxcb1-dev libxkbcommon-dev libwayland-dev libxkbcommon-x11-dev libfontconfig1-dev
```

Para compilar a janela **sem instalar nada no sistema** (por exemplo numa máquina de trabalho):
`bash linux/ferramentas/sysroot_gui_linux.sh` baixa os `.deb` e extrai as bibliotecas numa pasta
temporária, e gera um `env.sh` a ser carregado antes do `cargo build`.

## Verificações (v0.4.0)

| Categoria | Verificações |
|---|---|
| Sistema | Kernel e reinício pendente (kernel mais novo em `/boot`, `reboot_required` do `pro`), atualizações de segurança (`pro security-status`), serviços com falha (`systemctl --failed`), erros deste boot (`journalctl -b -p err`), relógio (NTP) |
| Rede | DNS resolvendo (com timeout) e servidores em `/etc/resolv.conf` |
| Hardware | Espaço em disco (o pior ponto de montagem real), TRIM do SSD (`lsblk -D` + `fstrim.timer`), SMART (desde a 0.3.0 lido de verdade pelo udisks2, sem senha: disco falhando ou com aviso crítico é Atenção, 70 °C ou mais é Aviso; sem udisks2 ou sem disco que informe saúde é "não se aplica" — [D-22](../DECISIONS.md#d-22)), memória e swap, bateria (`/sys/class/power_supply`), impressão (filas paradas do CUPS, por `lpstat`; sem CUPS ou sem impressora é "não se aplica") |
| Drivers e firmware | Atualizações de firmware (`fwupdmgr get-updates`, LVFS), driver proprietário recomendado pelo Ubuntu (`ubuntu-drivers devices` + `dpkg-query`) |
| Jogos | Vulkan, Vulkan 32 bits, GameMode, MangoHud, GameScope, Wine, Steam (`dpkg-query`) |
| Limpeza | Cache do apt e revisões antigas de snap, arquivos temporários (`/tmp`, só o que a conta do usuário enxerga, e se a limpeza diária do sistema está ativa). O cache do apt e os temporários têm reparo (desde a 0.3.0); as revisões de snap continuam só medidas |

O que a ferramenta não existe ou não responde é **"não se aplica"**, nunca "OK": não se afirma que
está tudo bem sem ter olhado.

## Próximos passos

1. Validação em uso pelo mantenedor, na 0.4.0: instalar com a senha, atualizar firmware, aplicar
   e desfazer os ajustes da Otimização, e os três reparos da Saúde.
2. Fora de escopo por enquanto (não marcados pelo mantenedor): sincronização do relógio, `autoremove`,
   pacotes quebrados, reiniciar a rede, verificação de disco, `~/.cache` e versões antigas do snap.
3. Port do Windows para Rust — autorizado pelo mantenedor em 11/12/2026. O andamento e as etapas estão
   em [PROJECT_STATUS.md](../PROJECT_STATUS.md#próximos-objetivos). Depois, macOS.

O estado do projeto inteiro está em [PROJECT_STATUS.md](../PROJECT_STATUS.md).
