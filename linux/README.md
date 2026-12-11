# DriverPrecision para Linux (Rust)

Reescrita do DriverPrecision em Rust, começando pelo Linux (Ubuntu 24.04, `.deb`). A janela tem a
mesma identidade visual do app do Windows: tema escuro, menu lateral com a logo, tabela com
cabeçalho e categorias expansíveis, msg colorida no topo e os botões na base — sem a área de
área de "Reparos": os reparos de Saúde e as otimizações ficam no botão do próprio item (desde a 0.3.0).

**Última release: 0.2.2** (`linux-v0.2.2`). A **0.3.0 está pronta para publicar** e acrescenta, além do
[SMART de verdade](#verificações-v030): reparos na **Saúde** (limpar cache DNS, destravar impressão,
limpar temporários, limpar cache do apt), **Otimização que aplica** (swappiness 10, TRIM do SSD agora,
limpar cache do apt) e a saúde real dos discos. A **leitura é sempre livre**; o que muda o sistema
pede a senha via `pkexec`, e os reparos e otimizações só rodam depois de um diálogo de confirmação.
Os botões *Instalar* e *Desfazer*, que não funcionavam na 0.2.1, foram
[corrigidos na 0.2.2](#o-defeito-da-021-nos-botões-instalar-e-desfazer-corrigido-na-022) — mas
**nenhuma ação com senha foi validada em uso** (nem as da 0.2.2, nem as novas da 0.3.0).

```
cargo run --                             # abre a janela
cargo run -- saude [--json]              # as 17 verificações de Saúde
cargo run -- drivers [--json]            # firmware (LVFS) e drivers proprietários
cargo run -- jogos [--json]              # Vulkan, GameMode, MangoHud, GameScope, Wine, Steam
cargo run -- otimiza [--json]            # boot, energia, inicialização, swappiness, TRIM e caches
cargo test                               # 83 testes (85 com a janela): regras, parsers, cada verificação com fonte falsa e o helper
```

### Páginas e ações (modelo de privilégio)

A **leitura é sempre livre**. O que muda o sistema vai pelo binário privilegiado
`driverprecision-priv` (crate `dp-priv`), que a janela chama por `pkexec` — o polkit pede a senha
do usuário (política `pacote/com.driverprecision.policy`). O helper aceita uma lista fechada de
ações (`instalar`, `remover`, `firmware`, `trim`, `swappiness`, `apt-limpar`, `dns-limpar`,
`tmp-limpar`, `impressao-destravar`, `desfazer`), valida os nomes de pacote (sem
shell, sem opções), e **registra toda ação em `/var/lib/driverprecision/acoes.json` antes de
executar**: se não conseguiu registrar, não executa — vale para todas as ações. Se o programa chamado
devolver erro (pacote inexistente, sem rede…), a entrada é tirada do registro: nada foi feito, não há
o que desfazer. O botão **Desfazer** reverte na ordem inversa (instalar vira remover, e vice-versa;
o swappiness volta ao valor anterior e o arquivo `/etc/sysctl.d/99-driverprecision.conf` é
removido), uma única vez; o que foi desfeito sai do registro e a etapa que falha fica nele, para a próxima
tentativa repetir só ela.

A linha de comando **continua somente leitura**: `saude` e `otimiza` só avisam (`⚙ ação disponível na
janela`) quando um item tem o que fazer, e o `--json` traz o campo `"acao"`.

### Reparos e otimizações que o app faz (0.3.0)

Um item de **Saúde** ou de **Otimização** pode trazer uma ação (`Resultado.acao`, enum `Acao` em
`dp-core`). A janela mostra, para o item selecionado, um botão azul com o nome da ação; o clique abre o
diálogo *Confirmar ação* com o que será feito; só o **Continuar** chama o helper — e o polkit pede a
senha. Quando dá certo, a página é verificada de novo e o item aparece atualizado. A janela não monta
comando: cada `Acao` vira um dos verbetes da lista fechada (`comando_privilegiado`, em
`dp-platform/src/linux/mod.rs`), e a lista é conferida por teste.

| Ação (botão) | Onde aparece | Quando |
|---|---|---|
| Limpar cache DNS | Saúde › DNS | o DNS não respondeu e o `systemd-resolved` é quem resolve |
| Destravar impressão | Saúde › Impressão | alguma fila do CUPS está parada (cancela os trabalhos presos e só religa as filas paradas) |
| Limpar temporários | Saúde › Arquivos temporários | `/tmp` com 1 GB ou mais (ou a limpeza diária desativada) |
| Limpar cache do apt | Saúde › Cache de pacotes; Otimização › Cache de pacotes (apt) | cache do apt com 100 MB ou mais; nenhum programa é removido |
| Aplicar swappiness 10 | Otimização › Troca de memória | swappiness acima de 10; dá para desfazer |
| Fazer TRIM agora | Otimização › TRIM do SSD agora | há SSD (item de informação; o TRIM semanal continua sendo o do sistema) |

Regra dos reparos (a mesma do Windows): a ação só aparece quando há o que fazer — item em **OK** não
oferece reparo. Os itens novos de Saúde são *Impressão* e *Arquivos temporários* (17 no total);
Otimização passou a ter 7 itens (entrou *TRIM do SSD agora* e *Cache de pacotes (apt)*).

**Não testado:** os botões com a senha de verdade (precisam de root) e a fila de impressão parada de
verdade — a leitura da linha parada do `lpstat` segue o formato do fonte do CUPS 2.4.11
**[hipótese]**; a linha de fila liberada é a desta máquina.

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
real em modo simulação): `bash ferramentas/reproducao_dp_priv.sh`. No fim o script compara tudo com o
esperado e sai com código 1 se algum passo divergir. Detalhe em
[TROUBLESHOOTING.md](../TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam).

**Ainda não validado:** nenhuma ação com a senha de verdade foi executada — instalar, *Atualizar
firmware*, *Desfazer* e, na 0.3.0, os seis reparos e otimizações precisam do teste em uso pelo
mantenedor.

### Pacote `.deb`

```bash
cargo build --release
./pacote.sh                                  # gera target/debian/driverprecision_X.Y.Z-1_amd64.deb
sudo apt install ./target/debian/*.deb       # instala; o app entra no menu como "DriverPrecision"
```

O pacote leva os dois binários, o atalho de menu (`.desktop`) e os ícones para `/usr/share`; a versão vem
do `Cargo.toml`, então nunca diverge do código. O CI ("Rust (Linux)") monta o `.deb` a cada mudança
para garantir que o empacotamento não quebra, e o workflow **Release (Linux)** publica o pacote na
release `linux-vX.Y.Z` do GitHub quando a versão do `Cargo.toml` ainda não tem release.

## Layout

| Crate | O que é | O que não faz |
|---|---|---|
| `dp-core` | Níveis (`Ok`…`Atencao`), `Resultado`, `Relatorio` e as regras puras (quanto de disco livre é aviso, saúde da bateria…) | nenhuma chamada de sistema |
| `dp-platform` | A trait `Fonte` (arquivo, listagem, comando sem shell com timeout, espaço em disco) e o Linux sobre ela: Saúde, Drivers, Jogos, Otimização | nada de interface |
| `driverprecision` | O binário: a janela (`egui`/`eframe`) e a linha de comando, os dois sobre os mesmos coletores | regras e ações privilegiadas |
| `dp-priv` | O único pedaço que roda com privilégio (`driverprecision-priv`, via pkexec): pacotes do apt, firmware, TRIM, swappiness e as limpezas (cache do apt, DNS, temporários, fila de impressão), com registro para desfazer | qualquer coisa além da lista fechada de ações |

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
`bash ferramentas/sysroot_gui_linux.sh` baixa os `.deb` e extrai as bibliotecas numa pasta
temporária, e gera um `env.sh` a ser carregado antes do `cargo build`.

## Verificações (v0.3.0)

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

1. Publicar a `linux-v0.3.0` (versão no `Cargo.toml`, notas da release).
2. Validação em uso pelo mantenedor, na 0.3.0: menu lateral clicável, instalar com a senha,
   atualizar firmware, desfazer, e os seis reparos/otimizações com o diálogo de confirmação.
3. Fora de escopo por enquanto (não marcados pelo mantenedor): sincronização do relógio, `autoremove`,
   pacotes quebrados, reiniciar a rede, verificação de disco, `~/.cache` e versões antigas do snap.
4. Port do Windows para Rust, reaproveitando `dp-core` e trocando só `dp-platform` — depois da
   validação do Linux, quando o mantenedor mandar começar. Depois, macOS.

O estado do projeto inteiro está em [PROJECT_STATUS.md](../PROJECT_STATUS.md).
