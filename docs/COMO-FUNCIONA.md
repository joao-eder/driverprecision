# Como o DriverPrecision funciona

Detalhes técnicos de cada tela, das fontes de driver e das regras de escolha. Para o resumo, veja o [README](../README.md).

- [Jogos](#jogos-tudo-o-que-os-jogos-precisam-para-abrir)
- [Otimização avançada](#otimização-avançada)
- [Escritório](#escritório-muitas-abas-planilhas-rede-e-segurança)
- [Saúde do PC](#saúde-do-pc)
- [Linha de comando](#uso-avançado-linha-de-comando)
- [Como identifica o driver certo](#como-identifica)
- [Como a instalação é protegida](#como-a-instalação-é-protegida)
- [Limitações conhecidas](#limitações-conhecidas)
- [Desenvolvimento](#desenvolvimento)
- [Roadmap](#roadmap)
- [English](#english)

## Jogos: tudo o que os jogos precisam para abrir

Independente da potência do PC, jogos dependem de bibliotecas que o Windows não traz. Sem elas aparecem erros como *"MSVCP140.dll não encontrado"*, *"d3dx9_43.dll ausente"*, controle que não responde ou jogo que fecha sem aviso.

![Tela Jogos](jogos.png)

| Componente | Por que importa |
|---|---|
| Visual C++ 2005, 2008, 2010, 2012, 2013, 2015-2022 (32 e 64 bits) | Cada jogo usa a versão com que foi compilado; jogo 32 bits precisa da versão 32 bits mesmo no Windows 64. A 2015-2022 abaixo de **14.40** faz jogos novos fecharem ao abrir. |
| DirectX 9/10/11 legado (junho 2010) | O Windows 10/11 **não** traz d3dx9_43, XInput 1.3 e XAudio 2.7. |
| .NET Framework 3.5 e 4.8, .NET Desktop Runtime 8 e 10 | Launchers, ferramentas de mod e jogos indie. |
| XNA 4.0, OpenAL | Indies e clássicos (Terraria, Fez, emuladores...). |
| WebView2 | Launchers modernos ficam com tela branca sem ele. |
| DirectPlay (opcional), Vulkan (checagem) | Multiplayer de jogos antigos; Vulkan vem com o driver de vídeo. |

Tudo é baixado dos links oficiais (Microsoft; OpenAL da Creative) e só executa com assinatura digital válida do fabricante.

## Otimização avançada

![Tela Otimização](otimizacao.png)

Ajustes profundos que fazem diferença em jogo (não é "limpar arquivos temporários"). Cada um mostra o risco, o estado atual no seu PC e o que faz em português simples.

| Categoria | Ajustes |
|---|---|
| Energia e CPU | Plano Desempenho Máximo · estacionamento de núcleos · Power Throttling · prioridade do primeiro plano (`Win32PrioritySeparation`) · timer sem tick dinâmico (BCD) |
| Placa de vídeo | HAGS · modo MSI na GPU · otimizações de tela cheia · Game DVR · Modo de Jogo · economia de energia do PCIe (ASPM) |
| Agendador multimídia | `SystemResponsiveness` 0 e prioridade de GPU/CPU para a tarefa *Games* no MMCSS |
| Rede | `NetworkThrottlingIndex` · algoritmo de Nagle (TcpAckFrequency/TCPNoDelay) · compartilhamento P2P de atualizações · economia de energia do Wi-Fi |
| Mouse e teclado | aceleração do mouse · suspensão seletiva de USB · repetição do teclado |
| Windows | apps em segundo plano · efeitos visuais · Inicialização rápida · telemetria · anúncios e apps sugeridos · busca na web (Bing) · atraso da inicialização · hibernação |
| Disco | TRIM do SSD · registro de último acesso (NTFS) |
| Segurança x desempenho | Integridade de Memória (VBS/HVCI) — ganha FPS, mas reduz proteção; alguns anti-cheats exigem ligado |

**Segurança:** antes de aplicar qualquer ajuste, o valor original de cada chave vai para `%LOCALAPPDATA%\DriverPrecision\otimizacao_backup.json`, gravado de uma vez no disco (arquivo temporário + troca), **antes** da primeira alteração; se a Proteção do sistema estiver ligada, também é criado um ponto de restauração. Se um ajuste falhar no meio, o programa devolve na hora o que já tinha mudado; se a volta também falhar, o backup fica guardado e o botão **Desfazer** continua disponível. Um backup que não conseguiu ser lido (corrompido) é tratado como erro e **preservado**: o programa não aplica nada por cima dele, porque sem o original não há como voltar. **Desfazer** devolve exatamente o que estava antes (inclusive apaga o que não existia) e só remove a entrada do backup quando a volta é completa. O ajuste de timer é bloqueado se o BitLocker estiver ativo, para não pedir a chave de recuperação no próximo boot.

**Uma operação por vez:** instalar drivers, aplicar otimizações e rodar reparos não acontecem em paralelo. Se você pedir uma segunda operação enquanto a primeira roda (em outra tela), o programa avisa que há uma operação em andamento e não faz nada por cima dela.

Quer propor um ajuste? Ele é só um item de dados em [`driverprecision_otimiza.py`](../driverprecision_otimiza.py) — veja o [CONTRIBUTING](../CONTRIBUTING.md).

## Escritório: muitas abas, planilhas, rede e segurança

![Tela Escritório](escritorio.png)

Mesmo motor da Otimização (backup do valor original, Desfazer, aviso de reinício), com ajustes pensados para trabalho:

| Categoria | Ajustes |
|---|---|
| Tampa, botões e tela | fechar a tampa não suspende · botões de energia/suspensão sem ação · tela e PC nunca apagam sozinhos (também na tela Otimização) |
| Memória e muitas abas | compressão de memória · arquivo de paginação automático · SysMain |
| Navegadores | Chrome: Economia de memória e fechar de verdade · Firefox: sem agente e telemetria em segundo plano |
| Excel e Office | Office sem animações · Office sem aceleração gráfica (só com sintoma) · LibreOffice: cache de imagens maior |
| Rede | descoberta de rede · unidades mapeadas em programas de administrador · impressora padrão fixa · placa de rede sem economia de energia · DNS pela VPN · Wi-Fi sem economia · sem P2P de atualizações |
| Segurança | extensão dos arquivos visível · Defender contra programas indesejados (PUA) · SMB1 desligado |
| Windows e disco | os ajustes gerais compartilhados com a Otimização |

Ajustes de programas que não estão instalados aparecem como "Não se aplica".

**PC de empresa:** se o computador está num domínio, no Entra ID (Azure AD) ou no Intune, o programa detecta e bloqueia (🔒) o que a TI costuma controlar — políticas, serviços, segurança e energia — para não brigar com a configuração da empresa. O resto continua disponível.

## Saúde do PC

![Tela Saúde do PC](saude.png)

Uma verificação só de leitura: versão da BIOS instalada (o programa não verifica, não baixa e não instala BIOS), antivírus e vacinas, firewall, atualizações, UAC, SMB1, BitLocker, Inicialização Segura e TPM, pontos de restauração, saúde e espaço dos discos, memória, tempo ligado, programas de inicialização, Office 32/64 bits, rede Pública/Particular e serviço de impressão. Cada item traz a dica do que fazer, em ordem de gravidade.

Reparos com um clique: limpar DNS · destravar impressão · limpar temporários · verificar disco (`chkdsk /scan`) · reparar sistema (`sfc /scannow`) · reparar imagem (`DISM /RestoreHealth`) · redefinir rede. Um reparo só aparece como concluído se **todas** as etapas tiveram sucesso (por exemplo, os dois comandos de redefinição de rede, e não só o primeiro); `sfc` que encontra arquivos corrompidos e não consegue corrigi-los é reportado como falha, com a orientação de rodar o reparo de imagem.

## Uso avançado (linha de comando)

Com o `.zip` e Python 3.10+:
```
python driverprecision.py                     # abre a janela
python driverprecision.py scan                # somente leitura, gera relatório
python driverprecision.py auto                # verifica e instala os recomendados, sem perguntas (admin)
python driverprecision.py baixar ID [ID ...]  # baixa e valida, não instala
python driverprecision.py instalar [ID ...]   # instala os IDs dados ou os recomendados (admin; pede "SIM", ou --sim)
```

Os IDs (`LEN:...`, `DELL:...`, `HP:...`, `WU:...`, `CAT:...`) aparecem no relatório.
Na linha de comando a saída fica em `DriverPrecision_saida\` (relatório HTML + `ultimo_scan.json`) na pasta atual; pela janela, em `%LOCALAPPDATA%\DriverPrecision\saida`. Cache em `%LOCALAPPDATA%\DriverPrecision\cache`.

Opções do scan: `--sem-oem`, `--sem-wu`, `--sem-catalogo`, `--nao-abrir`.

> **Privacidade:** o relatório e o `ultimo_scan.json` contêm o inventário e o número de série do seu PC. Não publique esses arquivos. O programa não tem telemetria e não envia nada a servidores próprios; o que sai da máquina vai para as fontes de driver, quando você verifica: **Hardware IDs** das peças para a Microsoft (Windows Update e Catálogo), o modelo (Machine Type / Platform ID) e a versão do Windows para Lenovo e HP, e identificadores de produto da própria NVIDIA para o site dela. Hardware ID identifica o modelo da peça, não a pessoa. A tabela completa está em [SECURITY.md](../SECURITY.md#rede); com `--sem-oem --sem-fabricantes --sem-wu --sem-catalogo` nada é consultado pela rede.

## Como identifica

1. **Inventário (WMI):** fabricante, modelo, SKU, placa-mãe, BIOS e build do Windows. Para cada dispositivo: Hardware IDs, Compatible IDs, erro do Gerenciador de Dispositivos e driver em uso (versão, data, provedor, INF).
   - INF `oemNN.inf` = driver de fabricante. Outro nome = driver inbox (genérico) do Windows.
   - O casamento usa os Hardware IDs + os Compatible IDs que ainda identificam o chip (`VEN&DEV`, `VID&PID`). IDs só de classe (`PCI\CC_`, `USB\CLASS_`) nunca entram.

2. **Fontes, em ordem de confiança**

| # | Fonte | Chave de busca | Integridade |
|---|-------|----------------|-------------|
| 1 | Lenovo `catalog/<MT>_Win11.xml` | Machine Type + Hardware ID + versão do driver | SHA-256 do descritor e do instalador |
| 1 | Dell `CatalogPC.cab` | SystemSKU + `PCIInfo` + SO | MD5 + Authenticode |
| 1 | HP HPIA `platformList` / `ref/<plat>_64_<SO>.cab` | Platform ID (placa) + Hardware ID + SO | SHA-256 do softpaq |
| 2 | Site oficial da NVIDIA (placas GeForce) | produto na lista oficial + Windows; só Game Ready WHQL | assinatura digital da NVIDIA |
| 2 | Site oficial da AMD (placas Radeon) — só aviso | chip + revisão na lista oficial do pacote; só Adrenalin WHQL | a AMD só libera o download pelo site dela: o programa abre a página oficial |
| 2 | Windows Update (API WUA, só busca) | Hardware ID casado pelo próprio Windows | assinado pelo WU |
| 3 | Microsoft Update Catalog | Hardware ID mais específico (SUBSYS / VID&PID) | Authenticode |

   - **Catalog:** a busca do site é textual, então cada resultado é conferido na página do pacote. O Hardware ID do aparelho tem que estar **literalmente** em "Supported Hardware IDs". Se não estiver, ou se o provedor for a própria Microsoft (genérico), o pacote é descartado. Resultado que só bate no chip (`VEN&DEV` sem `SUBSYS`) não é recomendado.
   - **PC montado ou marca sem catálogo público:** usa as fontes 2 e 3 e mostra a placa-mãe para você buscar no site do fabricante dela.

   **Duas leis valem para toda verificação:**

   - **O driver é do fabricante da PEÇA, não só do PC.** O fabricante do chip sai do próprio Hardware ID (`VEN_8086` = Intel, `VEN_10EC` = Realtek, `VEN_1022` = AMD, `VEN_10DE` = NVIDIA...). O pacote do fabricante do PC só vale quando o catálogo dele lista **esta peça exata** (ID com `SUBSYS`): aí ele validou essa placa naquele modelo. Se a peça foi trocada — ex.: notebook que veio com Wi-Fi Realtek e recebeu uma placa Intel — o catálogo do PC não a reconhece, e o app usa o driver publicado pelo **fabricante da peça** (Intel), entregue pelo Windows Update ou pelo Catálogo da Microsoft. Pacote do PC que bate só pelo chip fica atrás do driver do fabricante da peça. Pacotes de terceiros que reempacotam driver de outro fabricante são descartados.
   - **Só versões estáveis.** Nada com beta, alpha, preview, pre-release, insider ou release candidate no nome, na versão ou no produto. Entre os drivers válidos, vale a versão estável mais nova.

3. **Status no relatório**

| Status | Significado |
|---|---|
| SEM DRIVER / INSTALAR | dispositivo com erro ou sem driver; INSTALAR = driver exato encontrado |
| SUBSTITUIR | está com driver inbox genérico e existe driver específico |
| ATUALIZAR | a fonte informa versão de driver mais nova que a instalada |
| VERIFICAR | a fonte só informa a versão do *pacote*, não a do driver: confira nas notas |
| GENÉRICO | inbox em classe crítica (vídeo, rede, áudio...) e nenhuma fonte publica driver específico |
| OK | igual ou mais novo, ou driver de classe padrão do Windows (USB hub, HID, NVMe padrão...) — nesses o driver de classe é o correto e o fabricante não publica outro |

Peça original (que o catálogo do fabricante do PC lista com ID exato) e o fabricante da peça tem versão mais nova:

| Tipo de peça | Vence | Por quê |
|---|---|---|
| Wi-Fi, Bluetooth, rede, vídeo | a versão estável mais nova (empate: a do fabricante do PC) | o pacote do PC é o mesmo driver da Intel/Realtek/NVIDIA/AMD repassado, com atraso |
| Áudio, chipset, Serial IO, Management Engine, controlador de disco, térmico, sensores, touchpad, câmera, biometria, leitor de cartão | a validada pelo fabricante do PC (o relatório mostra a mais nova) | o fabricante do PC ajusta o driver ao modelo e à BIOS |
| BIOS e firmware | nunca verificados, baixados nem instalados | a versão instalada aparece na Saúde do PC; a atualização a pessoa confere no site do fabricante |

Peça trocada ou que não consta no catálogo: o relatório avisa e recomenda o driver do fabricante da peça.

## Como a instalação é protegida

- Exige administrador. Antes de instalar, tenta criar um ponto de restauração do Windows (só funciona com a Proteção do sistema ligada, que o programa não altera); se não conseguir, pergunta se quer continuar.
- Todo arquivo baixado é validado (hash do catálogo do fabricante + assinatura digital válida). Se falhar, o arquivo é apagado e nada roda.
- **BIOS e firmware:** o programa não verifica, não baixa e não instala (nem pela linha de comando). A versão instalada aparece na Saúde do PC; a atualização é por conta da pessoa, pelo site oficial do fabricante, com o carregador conectado.
- **Sem shell.** Nenhum programa é chamado através de `cmd.exe`: o DriverPrecision monta a lista de argumentos e chama o executável direto. Um nome de arquivo com espaço, `&`, `|` ou `>` é só texto, nunca um comando.
- **Comandos do catálogo Lenovo.** O descritor oficial traz a linha de extração e de instalação (`ExtractCommand`, `Install/Cmdline`). Ela só é aceita se for `executável + argumentos`: sem `& | < > ^`, sem outras variáveis de ambiente além de `%PACKAGEPATH%` (pasta do pacote), apontando para um `.exe` que está **dentro** do pacote e tem **assinatura Authenticode válida**. `msiexec` e `pnputil` só valem a partir da pasta do Windows, nunca de outro caminho. Um pacote que dependa de helper não assinado é recusado com essa explicação.
- **Rede.** Só HTTPS (redirecionamento para HTTP é recusado); links da NVIDIA e da AMD têm que estar no domínio do fabricante (`nvidia.com`, `amd.com`, `ati.com`); o nome do arquivo baixado nunca contém caminho (nada escapa da pasta de destino).
- **XML dos catálogos.** Recusado se trouxer DTD/entidades ou passar do tamanho esperado.
- Lenovo: `ExtractCommand` + `Install` do descritor oficial (regras acima). Dell: `DUP.exe /s`. HP: `spXXXX.exe /s`. Catalog: `expand` + `pnputil /add-driver /install`. WU: API do Windows Update.
- **Arquivos de estado** (cache, resultado da verificação, backup de otimização, relatório) são gravados de uma vez: primeiro em arquivo temporário, depois na troca do arquivo final. Uma falha no meio não deixa arquivo pela metade.

## Limitações conhecidas

- A Dell não publica Hardware ID de alguns pacotes (áudio, USB etc.): eles aparecem na seção "pacotes do modelo" como VERIFICAR.
- Lenovo consumer (IdeaPad/Legion) nem sempre tem catálogo público por MT: nesse caso usa WU + Catalog.
- NVIDIA: o driver de vídeo vem do site oficial (Game Ready WHQL) e é instalado pelo programa.
- AMD: o programa detecta a versão estável mais nova compatível pelo site oficial, mas a AMD só libera o download pelo site dela; o botão "Abrir site da AMD" leva à página oficial e a instalação é feita pela pessoa.
- Intel: bloqueia acesso automático ao site; os drivers Intel vêm do Windows Update e do Catálogo da Microsoft, onde a própria Intel publica. A versão mais nova pode aparecer antes no site da Intel (ferramenta oficial: Intel Driver & Support Assistant).
- Somente Windows 10/11 x64.

## Desenvolvimento

```
python -m unittest discover -s tests -v        # roda no Windows e também no Linux (tests/winreg_falso.py dá um winreg de mentira fora do Windows)
python -m pip install -r requirements-dev.txt  # ruff, mypy, bandit, coverage, pip-audit (as mesmas versões do CI)
ruff format --check . && ruff check .          # formato e lint (ruff.toml)
mypy                                           # tipos, analisando como se fosse Windows (pyproject.toml)
bandit -c pyproject.toml -q -r .               # SAST
coverage run -m unittest discover -s tests && coverage report   # cobertura, piso de 40%
```

- `tests/test_integridade.py` cobre os contratos de segurança e integridade: backup transacional (write-ahead, volta automática, backup corrompido), exclusividade de operações, download confinado à pasta, HTTPS e domínios, comandos sem shell, extração de `.zip`. **Esses testes são a especificação para a reescrita em Rust**: um comportamento que mude ali é uma decisão de projeto, não um refator.
- `tests/integracao_windows.py` é a integração em Windows real, rodada pelo GitHub Actions a cada push no `main` (aplica e desfaz cada ajuste, instala componentes, abre a janela e o `.exe`).
- O `.exe` só é publicado quando o CI e a integração passam no mesmo commit; as dependências de build ficam em `requirements-build.txt` com hash de cada arquivo (`pip install --require-hashes`).

Veja [CONTRIBUTING.md](../CONTRIBUTING.md) para adicionar um fabricante novo. Mudanças em [CHANGELOG.md](../CHANGELOG.md).

## Roadmap

- **Rust nas três plataformas (Windows, Linux, macOS).** A próxima versão do DriverPrecision está sendo escrita em Rust, começando pelo **Linux (Ubuntu 24.04, pacote `.deb`)** — já publicado como `linux-v0.4.0`, com janela e linha de comando ([`linux/README.md`](../linux/README.md)). A interface roda como usuário normal e só a ação privilegiada passa por `pkexec`/polkit, num binário separado; desde a `linux-v0.3.0` o Linux também tem reparos da Saúde e otimizações que o app aplica, sempre com confirmação, senha e registro; na `linux-v0.4.0` a janela foi refeita no modelo do Windows, com os 8 ajustes da Otimização (caixinha, *Aplicar*, *Desfazer*). Em seguida Windows (no lugar desta versão em Python) e macOS. Estado atual em [PROJECT_STATUS.md](../PROJECT_STATUS.md).
- **Arquitetura:** um *core* de domínio sem chamada de sistema (modelo de ajuste, backup transacional, regras de escolha, status) + um módulo *platform* por OS atrás de uma trait + uma UI em `egui` que só desenha o estado e chama casos de uso. `tests/test_integridade.py` é a especificação do *core`; `tests/integracao_windows.py` vira a integração do módulo Windows. Tauri entra apenas se houver mobile ou painel remoto — aí só a UI muda.
- No Linux as telas "Drivers" e "Jogos" existem com outro conteúdo: firmware (`fwupd`/LVFS) e drivers proprietários (`ubuntu-drivers`), e os componentes de jogos viram pacotes do sistema (Vulkan 32 bits, GameMode, MangoHud, Steam/Proton).

---

## English

**DriverPrecision** inventories a Windows PC and finds the *correct* driver for each device — the one published for that exact model and Hardware ID — never a generic package.

- **Sources, in order of trust:** the PC maker's official catalog (Lenovo by Machine Type, Dell by SystemSKU, HP by Platform ID), then Windows Update (search only), then the Microsoft Update Catalog. Every Catalog hit is verified against the package's official *Supported Hardware IDs* list; generic Microsoft drivers and chip-only (`VEN&DEV` without `SUBSYS`) matches are not recommended.
- **Download:** get `DriverPrecision.exe` (no Python needed) or the source `.zip` from [Releases](https://github.com/joao-eder/driverprecision/releases/latest).
- **Use:** double-click, accept the UAC prompt, click *Verificar agora* (scan), then *Instalar* (install). It creates a restore point, downloads each driver from the vendor, verifies hash + Authenticode signature and installs silently. Only confident matches with a proven newer version are auto-installed; BIOS/firmware never is. Power users: `python driverprecision.py scan | auto | baixar | instalar`.
- The UI and report are in Portuguese (pt-BR). Translations are welcome.
- **Privacy:** no telemetry and no servers of our own. When you run a scan, the hardware IDs of your devices go to Microsoft (Windows Update and Catalog), the model and Windows version go to Lenovo/HP, and NVIDIA product IDs go to NVIDIA; see [SECURITY.md](../SECURITY.md#rede). The report contains your PC's inventory and serial number; keep it to yourself.
- **Reversibility:** every tweak records the original value on disk *before* changing anything; a failed apply is rolled back, and a corrupted backup is preserved and reported instead of being overwritten.
- **Roadmap:** the next version will be written in Rust for Windows, Linux and macOS, starting with Linux (Ubuntu 24.04, `.deb`): a system-free domain core, one platform module per OS, the privileged action in a separate binary, and an `egui` UI. The Python/Windows version keeps receiving fixes until then.

License: MIT.
