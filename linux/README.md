# DriverPrecision para Linux (Rust)

Reescrita do DriverPrecision em Rust, começando pelo Linux (Ubuntu 24.04, `.deb`). A janela tem a
mesma identidade visual do app do Windows: tema escuro, menu lateral com a logo, tabela com
cabeçalho e categorias expansíveis, msg colorida no topo e os botões na base — sem a área de
"Reparos", que no Linux entra depois, com o binário privilegiado (`pkexec`). Nesta fase tudo é
**somente leitura**: nada pede senha.

```
cargo run --                             # abre a janela
cargo run -- saude [--json]              # as 15 verificações de Saúde
cargo run -- drivers [--json]            # firmware (LVFS) e drivers proprietários
cargo run -- jogos [--json]              # Vulkan, GameMode, MangoHud, GameScope, Wine, Steam
cargo run -- otimiza [--json]            # boot, energia, inicialização e limpeza
cargo test                               # 40 testes: regras, parsers e cada verificação com uma fonte falsa
```

### Páginas e ações (modelo de privilégio)

A **leitura é sempre livre**. O que muda o sistema vai pelo binário privilegiado
`driverprecision-priv` (crate `dp-priv`), que a janela chama por `pkexec` — o polkit pede a senha
do usuário (política `pacote/com.driverprecision.policy`). O helper aceita uma lista fechada de
ações (`instalar`, `remover`, `firmware`, `trim`, `desfazer`), valida os nomes de pacote (sem
shell, sem opções), e **registra toda ação em `/var/lib/driverprecision/acoes.json` antes de
executar**: se não conseguiu registrar, não executa. O botão **Desfazer** reverte na ordem inversa
(instalar vira remover, e vice-versa).

### Pacote `.deb`

```bash
cargo build --release
./pacote.sh                                  # gera target/debian/driverprecision_X.Y.Z-1_amd64.deb
sudo apt install ./target/debian/*.deb       # instala; o app entra no menu como "DriverPrecision"
```

O pacote leva o binário, o atalho de menu (`.desktop`) e os ícones para `/usr/share`; a versão vem
do `Cargo.toml`, então nunca diverge do código. O CI ("Rust (Linux)") monta o `.deb` a cada mudança
para garantir que o empacotamento não quebra, e o workflow **Release (Linux)** publica o pacote na
release `linux-vX.Y.Z` do GitHub quando a versão do `Cargo.toml` ainda não tem release.

## Layout

| Crate | O que é | O que não faz |
|---|---|---|
| `dp-core` | Níveis (`Ok`…`Atencao`), `Resultado`, `Relatorio` e as regras puras (quanto de disco livre é aviso, saúde da bateria…) | nenhuma chamada de sistema |
| `dp-platform` | A trait `Fonte` (arquivo, listagem, comando sem shell com timeout, espaço em disco) e o Linux sobre ela: Saúde, Drivers, Jogos, Otimização | nada de interface |
| `driverprecision` | O binário: a janela (`egui`/`eframe`) e a linha de comando, os dois sobre os mesmos coletores | regras e ações privilegiadas |
| `dp-priv` | O único pedaço que roda com privilégio (`driverprecision-priv`, via pkexec): apt/fwupd/fstrim com registro para desfazer | qualquer coisa além da lista fechada de ações |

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

## Verificações (v0.1)

| Categoria | Verificações |
|---|---|
| Sistema | Kernel e reinício pendente (kernel mais novo em `/boot`, `reboot_required` do `pro`), atualizações de segurança (`pro security-status`), serviços com falha (`systemctl --failed`), erros deste boot (`journalctl -b -p err`), relógio (NTP) |
| Rede | DNS resolvendo (com timeout) e servidores em `/etc/resolv.conf` |
| Hardware | Espaço em disco (o pior ponto de montagem real), TRIM do SSD (`lsblk -D` + `fstrim.timer`), SMART (por enquanto só detecta o `smartctl`; a leitura exige root e entra na etapa privilegiada), memória e swap, bateria (`/sys/class/power_supply`) |
| Drivers e firmware | Atualizações de firmware (`fwupdmgr get-updates`, LVFS), driver proprietário recomendado pelo Ubuntu (`ubuntu-drivers devices` + `dpkg-query`) |
| Jogos | Vulkan, Vulkan 32 bits, GameMode, MangoHud, GameScope, Wine, Steam (`dpkg-query`) |
| Limpeza | Cache do apt e revisões antigas de snap (só mede; a limpeza entra com o `pkexec`) |

O que a ferramenta não existe ou não responde é **"não se aplica"**, nunca "OK": não se afirma que
está tudo bem sem ter olhado.

## Próximos passos

1. Otimização com o modelo de privilégio: a janela roda como usuário; um binário separado faz a ação
   privilegiada via `pkexec`/polkit, com backup transacional e desfazer. Primeiros ajustes: TRIM,
   limpeza de pacotes, fstrim/SMART, ativar NTP.
2. SMART real (via `smartctl -j`, no binário privilegiado).
3. Pacote `.deb` (`dpkg-buildpackage`), ícone e `.desktop`.
4. Windows e macOS em Rust, reaproveitando `dp-core` e trocando só `dp-platform`.
