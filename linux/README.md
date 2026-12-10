# DriverPrecision para Linux (Rust)

Reescrita do DriverPrecision em Rust, começando pelo Linux (Ubuntu 24.04, `.deb`). A janela tem a
mesma identidade visual do app do Windows: tema escuro, menu lateral com a logo, tabela com
cabeçalho e categorias expansíveis, msg colorida no topo e os botões na base — sem a área de
"Reparos", que no Linux entra depois, com o binário privilegiado (`pkexec`).

**Versão atual: 0.2.1** (release `linux-v0.2.1`), com as quatro páginas: Saúde do PC, Drivers e
firmware, Jogos e Otimização. A **leitura é sempre livre**; o que muda o sistema (instalar pacote,
atualizar firmware, desfazer) pede a senha via `pkexec`. Há um [problema conhecido na
0.2.1](#problema-conhecido-na-021) nos botões *Instalar* e *Desfazer*.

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

### Problema conhecido na 0.2.1

Encontrado em auditoria (10/12/2026) e reproduzido com `apt-get` falso, **ainda não corrigido**:

- `instalar`/`remover` repassam ao `apt-get` o verbo em português (`apt-get instalar …`); o apt só
  aceita `install`/`remove`, e recusa com código 100 — o botão **Instalar** não instala nada.
- `desfazer` inverte a direção duas vezes (o plano já inverte e o laço inverte de novo) e não zera o
  registro, então um segundo *Desfazer* repete o mesmo plano.
- `firmware` e `trim` executam mesmo quando o registro falha.

O CI não pega esses casos porque não executa o `pkexec` (só testa a recusa de injeção). Detalhe,
reprodução e correção recomendada em [TROUBLESHOOTING.md](../TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam).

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

Para compilar a janela **sem instalar nada no sistema** (por exemplo numa máquina de trabalho):
`bash ferramentas/sysroot_gui_linux.sh` baixa os `.deb` e extrai as bibliotecas numa pasta
temporária, e gera um `env.sh` a ser carregado antes do `cargo build`.

## Verificações (v0.2.1)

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

1. Corrigir o helper privilegiado ([problema conhecido](#problema-conhecido-na-021)) com um teste
   que exercite o caminho feliz, e publicar a 0.2.2.
2. Validação em uso pelo mantenedor: menu lateral clicável, instalar com a senha, atualizar
   firmware, desfazer.
3. Otimização que aplica (hoje só mede): TRIM, limpeza de pacotes, SMART e relógio (NTP), com
   registro e desfazer.
4. SMART real (via `smartctl -j`, no binário privilegiado) e a área de Reparos da Saúde.
5. Windows e macOS em Rust, reaproveitando `dp-core` e trocando só `dp-platform` — o Windows depois
   da validação do Linux.

O estado do projeto inteiro está em [PROJECT_STATUS.md](../PROJECT_STATUS.md).
