# DriverPrecision para Linux (Rust)

Reescrita do DriverPrecision em Rust, começando pelo Linux (Ubuntu 24.04, `.deb`). Somente leitura
nesta fase: nada aqui pede senha ou altera o sistema.

```
cargo run -- saude            # Saúde do PC na tela
cargo run -- saude --json     # o mesmo relatório em JSON
cargo test                    # 23 testes: regras, parsers e cada verificação com uma fonte falsa
```

## Layout

| Crate | O que é | O que não faz |
|---|---|---|
| `dp-core` | Níveis (`Ok`…`Atencao`), `Resultado`, `Relatorio` e as regras puras (quanto de disco livre é aviso, saúde da bateria…) | nenhuma chamada de sistema |
| `dp-platform` | A trait `Fonte` (arquivo, listagem, comando sem shell com timeout, espaço em disco) e a Saúde do Linux sobre ela | nada de interface |
| `driverprecision` | O binário: hoje CLI; a interface (`egui`) entra aqui usando o mesmo `SaudeLinux` | regras |

Toda leitura passa por `Fonte`: os testes usam uma fonte falsa com as saídas reais das ferramentas
(`lsblk`, `systemctl`, `pro security-status`…), então cada verificação é testável em qualquer máquina.

## Verificações (v0.1)

Kernel e reinício pendente, atualizações de segurança (`pro`), serviços com falha, erros deste boot
(`journalctl`), relógio (NTP), rede/DNS, espaço em disco, TRIM do SSD, SMART (por enquanto só
detecta o `smartctl`; a leitura exige root e entra na etapa privilegiada), memória e swap, bateria,
cache de pacotes (apt e revisões antigas de snap).

## Próximos passos

1. Interface gráfica (`egui`) com a lista da Saúde.
2. Firmware (`fwupdmgr`) e drivers proprietários (`ubuntu-drivers`) no lugar das telas "Drivers".
3. Otimização com o modelo de privilégio: a GUI roda como usuário; um binário separado faz a ação
   privilegiada via `pkexec`/polkit, com backup transacional e desfazer.
4. Pacote `.deb`.
