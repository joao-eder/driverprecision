# <div align="center">DriverPrecision — Drivers, Jogos e Desempenho</div>

<p align="center">
  <img src="assets/logo.png" width="120" alt="Logo do DriverPrecision">
</p>

<p align="center">
  <a href="https://github.com/joao-eder/driverprecision/releases/latest"><img src="https://img.shields.io/github/v/release/joao-eder/driverprecision?style=for-the-badge&label=vers%C3%A3o" alt="Versão"></a>
  <a href="https://github.com/joao-eder/driverprecision/releases"><img src="https://img.shields.io/github/downloads/joao-eder/driverprecision/total?style=for-the-badge&label=downloads" alt="Downloads"></a>
  <a href="https://github.com/joao-eder/driverprecision/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/joao-eder/driverprecision/ci.yml?branch=main&style=for-the-badge&label=CI" alt="CI"></a>
  <a href="https://github.com/joao-eder/driverprecision/actions/workflows/integracao.yml"><img src="https://img.shields.io/github/actions/workflow/status/joao-eder/driverprecision/integracao.yml?branch=main&style=for-the-badge&label=Windows%20real" alt="Teste em Windows real"></a>
  <img src="https://img.shields.io/github/stars/joao-eder/driverprecision?style=for-the-badge" alt="Estrelas">
  <img src="https://img.shields.io/github/repo-size/joao-eder/driverprecision?style=for-the-badge&label=tamanho" alt="Tamanho">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/joao-eder/driverprecision?style=for-the-badge&label=licen%C3%A7a" alt="Licença MIT"></a>
</p>

<img width="100%" alt="Tela de Drivers do DriverPrecision" src="docs/janela.png" />

## Download

| Plataforma | Onde |
|---|---|
| **Windows 10/11** | release [v1.6.1](https://github.com/joao-eder/driverprecision/releases/tag/v1.6.1): `DriverPrecision.exe` |
| **Linux (Ubuntu 24.04+)** | release [linux-v0.4.0](https://github.com/joao-eder/driverprecision/releases/tag/linux-v0.4.0): `driverprecision_0.4.0-1_amd64.deb` |

```bash
# Linux: baixe da release linux-vX.Y.Z e instale
wget https://github.com/joao-eder/driverprecision/releases/download/linux-v0.4.0/driverprecision_0.4.0-1_amd64.deb
sudo apt install ./driverprecision_0.4.0-1_amd64.deb
```

A versão Linux é uma **reescrita em Rust** com a mesma interface e o mesmo jeito de usar: Saúde do PC, Drivers e firmware, Jogos e Otimização. Marque com a caixinha e clique em **Instalar** ou **Aplicar**. A verificação é livre; o que muda o sistema (instalar, atualizar firmware, os reparos da Saúde e os ajustes da Otimização — swappiness, TRIM, perfil de energia, limpeza de caches) pede a sua senha via pkexec e só roda depois de você confirmar; os ajustes da Otimização têm **Desfazer**.

> **Se você usa a 0.2.1 ou a 0.2.0:** nelas os botões **Instalar** e **Desfazer** da janela não funcionam — instale pelo terminal (`sudo apt install <pacote>`) ou atualize para a 0.3.0 ou mais nova, que corrige isso. Detalhe em [TROUBLESHOOTING.md](TROUBLESHOOTING.md#linux-v021-botão-instalar-e-desfazer-não-funcionam). Documentação técnica em [`linux/README.md`](linux/README.md).

Programa para **Windows 10 e 11** que encontra e instala o **driver correto de cada peça** do computador, deixa o PC **pronto para jogar** e aplica **otimizações que sempre podem ser desfeitas**:

- **Drivers** do fabricante da peça (Intel, AMD, NVIDIA, Realtek...) ou do fabricante do PC (Lenovo, Dell, HP)
- **Jogos**: Visual C++, DirectX, .NET e tudo o que os jogos precisam para abrir
- **Otimização** para jogos e para **Escritório** (muitas abas, planilhas, rede)
- **Saúde do PC**: segurança, integridade do Windows e reparos com um clique

---

## Principais recursos

- **Driver da peça certa**, nunca genérico.
    - Identifica cada peça pelo Hardware ID e usa o driver de quem a fabricou.
    - Peça trocada (ex.: Wi-Fi Realtek de fábrica substituído por Intel) recebe o driver do novo fabricante.
- **Só versões estáveis**: beta, preview, insider e release candidate ficam de fora.
- **Fontes oficiais**: catálogos da Lenovo, Dell e HP, **site da NVIDIA** (Game Ready WHQL; a AMD é avisada com link para a página oficial), Windows Update e Catálogo da Microsoft, com hash e assinatura digital conferidos antes de instalar.
- **Escolha por tipo de peça**:
    - Wi-Fi, Bluetooth, rede e vídeo → a versão estável mais nova.
    - Áudio, chipset, disco, térmico, touchpad e câmera → a validada pelo fabricante do PC.
- **BIOS nunca é tocada**: o programa não verifica, não baixa e não instala BIOS ou firmware. A versão instalada aparece na Saúde do PC.
- **Tudo com desfazer**: cada ajuste guarda o valor original em disco antes de mudar qualquer coisa, e volta exatamente como estava (se algo falhar no meio, o programa mesmo devolve o que mudou).
- **PC de empresa respeitado**: em domínio, Entra ID ou Intune, o que a TI controla fica bloqueado.
- **Testado em Windows real** a cada versão, aplicando e desfazendo cada ajuste de verdade; o `.exe` só é publicado depois disso.
- **100% transparente**: código aberto em Python, sem instalador e sem serviço rodando em segundo plano.

---

## Privacidade e segurança

Sem telemetria e sem servidores próprios. Quando você verifica, o que sai da máquina vai para as fontes de driver: os **Hardware IDs** das peças para a Microsoft (Windows Update e Catálogo), o modelo e a versão do Windows para Lenovo e HP, e identificadores de produto da NVIDIA para o site dela. Hardware ID identifica o modelo da peça, não a pessoa. Todo arquivo baixado é conferido por hash e assinatura digital antes de rodar, e nenhum programa é chamado por shell. Detalhes em [Segurança](SECURITY.md).

---

## Roadmap

**Em andamento:** a reescrita em Rust (workspace do Cargo na raiz do repositório: `Cargo.toml` e `crates/`). No **Linux**, a janela e a linha de comando têm as quatro páginas (Saúde do PC, Drivers e firmware, Jogos e Otimização), com reparos e os 8 ajustes da Otimização que o app faz mediante senha (e desfazer), publicada como [`linux-v0.4.0`](https://github.com/joao-eder/driverprecision/releases/tag/linux-v0.4.0). No **Windows**, o port está completo, com as cinco páginas do app em Python e a mesma janela, publicado como **prévia para validação** [`windows-v0.4.1`](https://github.com/joao-eder/driverprecision/releases/tag/windows-v0.4.1); a versão estável do Windows continua sendo a `v1.6.1` em Python. Situação e pendências em [PROJECT_STATUS.md](PROJECT_STATUS.md).

- **Rust nas três plataformas (Windows, Linux, macOS).** A próxima versão do DriverPrecision será escrita em Rust, começando pelo **Linux (Ubuntu 24.04, `.deb`)** — Saúde do PC e Otimização — e pelo **Windows** (port completo, em validação pela prévia `windows-v0.4.1`; a versão em Python segue como estável), depois macOS. Arquitetura: um *core* de domínio sem chamada de sistema (modelo de ajuste, backup transacional, regras de escolha), um *platform* por OS atrás de uma trait, a ação privilegiada num binário separado (polkit/`pkexec` no Linux) e a UI em `egui` como função do estado — descartável se um dia entrar Tauri (mobile ou painel remoto). Os testes de integridade desta versão são a especificação do *core*.

---

## Telas

| Jogos | Otimização |
|---|---|
| <img src="docs/jogos.png" alt="Tela Jogos"> | <img src="docs/otimizacao.png" alt="Tela Otimização"> |
| **Escritório** | **Saúde do PC** |
| <img src="docs/escritorio.png" alt="Tela Escritório"> | <img src="docs/saude.png" alt="Tela Saúde do PC"> |

---

## Requisitos

- **Windows 10 ou 11, 64 bits**
- **Administrador**
    - Pedido uma vez, ao abrir. Sem ele, o programa só verifica.
- **Internet**
    - Para consultar as fontes e baixar drivers e componentes.
- **Python 3.10+** (opcional)
    - Só para rodar pelo código-fonte; o `.exe` não precisa.

---

## Download e uso

1. Baixe o **`DriverPrecision.exe`** em **[Releases](https://github.com/joao-eder/driverprecision/releases/latest)**.
2. Abra e aceite o aviso do Windows.
    - Se aparecer "editor desconhecido": **Mais informações → Executar assim mesmo** (o `.exe` é compilado pelo GitHub Actions a partir deste código, sem certificado pago).
3. Na tela **Drivers**, clique em **Verificar agora** e depois em **Instalar**.
4. Use as telas **Jogos**, **Otimização**, **Escritório** e **Saúde do PC** como quiser — tudo pode ser desfeito.

Conferir o arquivo baixado: `Get-FileHash .\DriverPrecision.exe -Algorithm SHA256` e compare com o `SHA256SUMS.txt` da release.

---

## Documentação

- **[Como funciona](docs/COMO-FUNCIONA.md)**: fontes, regras de escolha do driver, cada ajuste, linha de comando e limitações.
- **[Histórico de versões](CHANGELOG.md)**
- **[Como contribuir](CONTRIBUTING.md)** · **[Segurança](SECURITY.md)**
- **Linux (Rust)**: [`linux/README.md`](linux/README.md)
- **Para quem vai continuar o projeto (pessoa ou IA)**: **[Estado do projeto](PROJECT_STATUS.md)** · **[Transferência para outra IA](AI_HANDOFF.md)** · **[Arquitetura](ARCHITECTURE.md)** · **[Decisões](DECISIONS.md)** · **[Solução de problemas](TROUBLESHOOTING.md)** · **[Trabalhando com uma IA](CONTRIBUTING_AI.md)**

---

## Créditos

- [Microsoft](https://www.catalog.update.microsoft.com)
    - Windows Update e Microsoft Update Catalog
- [Lenovo](https://pcsupport.lenovo.com), [Dell](https://www.dell.com/support), [HP](https://support.hp.com), [Asus](https://www.asus.com/br/support/) Entre outros...
    - Catálogos públicos de drivers por modelo
- Intel, AMD, NVIDIA, Realtek e demais fabricantes
    - Drivers das peças, publicados e assinados por eles

---

## Licença

[MIT](LICENSE). Sem garantia: leia o relatório antes de instalar.

*English: Windows app that installs the correct, stable driver for each part (from the part maker or the PC maker), plus game runtimes, reversible tweaks and a PC health check. UI in Portuguese. See [docs/COMO-FUNCIONA.md](docs/COMO-FUNCIONA.md#english).*
