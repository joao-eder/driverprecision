# Segurança

## Versões suportadas

Só a versão mais recente em [Releases](https://github.com/joao-eder/driverprecision/releases/latest) recebe correções.

## Como reportar

Para vulnerabilidades (ex.: download não validado, execução de arquivo adulterado, injeção de comando), **não abra issue pública**. Use o [relatório privado de vulnerabilidade](https://github.com/joao-eder/driverprecision/security/advisories/new) do GitHub.

Inclua: versão, passos para reproduzir e impacto. A resposta inicial deve vir em até 7 dias.

## O que o programa faz no seu PC

- `scan`: lê o hardware (WMI, registro) e consulta as fontes de driver. O que sai da máquina está na seção [Rede](#rede) abaixo. Nada de telemetria: só há tráfego quando uma verificação roda, para os endereços listados.
- `baixar`: baixa o pacote por HTTPS, confere o hash publicado pela fonte e a assinatura Authenticode do fabricante. Arquivo que não confere é apagado e nada roda.
- `instalar`: só roda como administrador, depois de digitar `SIM`, e tenta criar um ponto de restauração antes. BIOS/firmware nunca são instalados automaticamente.
- `otimizar` (telas Otimização e Escritório): grava valores no registro e em opções do Windows (`powercfg`, `bcdedit`). O valor original de cada chave é salvo em disco **antes** da primeira alteração; se algo falhar no meio, o programa devolve o que mudou; se a volta também falhar, o backup é mantido para o botão **Desfazer**.
- O programa não instala serviço, não se coloca na inicialização, não liga nem desliga a Proteção do sistema (pontos de restauração) e não mexe no BitLocker. Os ajustes de Windows Update (não compartilhar atualizações) e do Defender (bloquear programas indesejidos) aparecem na tela com a descrição e podem ser desfeitos.

## Rede

Só HTTPS; redirecionamento para HTTP é recusado. O programa não abre portas nem aceita conexões.

| Destino | O que é enviado | Para quê |
|---|---|---|
| `download.lenovo.com` (endereços publicados no catálogo da Lenovo) | Machine Type (modelo) e versão do Windows | catálogo de drivers do modelo |
| `downloads.dell.com` | nada de identificador (o catálogo geral é baixado e filtrado aqui) | catálogo Dell |
| `hpia.hpcloud.hp.com` | Platform ID da placa-mãe e versão do Windows | catálogo HP |
| `www.nvidia.com` | identificadores de produto da própria lista da NVIDIA (série, produto) e versão do Windows | driver GeForce |
| `drivers.amd.com` | nada de identificador (as listas de versões são baixadas e o chip é casado aqui) | versão Adrenalin |
| `www.catalog.update.microsoft.com` | **Hardware IDs** dos dispositivos (`PCI\VEN_...`, `USB\VID_...`) | busca no Microsoft Update Catalog |
| Windows Update (serviço do próprio Windows) | **Hardware IDs**, pelo serviço do Windows, não pelo programa | drivers publicados no Windows Update |
| `download.microsoft.com`, `aka.ms`, `go.microsoft.com`, `www.openal.org` | nada de identificador | componentes de jogos |

Hardware IDs identificam o **modelo das peças**, não a pessoa: não contêm número de série, nome, IP da máquina na rede nem conta Microsoft. Quem recebe esses dados os trata conforme a política de privacidade dele (Microsoft, NVIDIA, Lenovo, HP). Use `--sem-oem --sem-fabricantes --sem-wu --sem-catalogo` para não consultar nenhuma fonte pela rede.

Única exceção feita por você: em PC montado (sem catálogo do fabricante), o relatório traz um link que abre no navegador uma busca pelo modelo da placa-mãe. O programa só abre se você clicar.

O relatório HTML, o `ultimo_scan.json` e o cache em `%LOCALAPPDATA%\DriverPrecision` ficam só no seu disco. O relatório contém o inventário e o **número de série** do PC: não o publique.

## Execução de código

- Todo programa chamado pelo DriverPrecision é chamado por uma **lista de argumentos, sem shell** (`cmd.exe` não participa): não há como um nome de arquivo ou um campo de catálogo injetar um comando.
- Executável de pacote Lenovo: a linha de comando do descritor oficial é aceita só se for `executável + argumentos`, sem `& | < > ^`, sem variáveis de ambiente além de `%PACKAGEPATH%`, apontando para um `.exe` **dentro** do pacote e **com assinatura Authenticode válida**. `msiexec` e `pnputil` são aceitos apenas a partir da pasta do Windows.
- Componentes de jogos: só links das tabelas do próprio código, assinatura conferida antes de executar; pacotes `.zip` são extraídos com checagem de caminho (nada sai da pasta de destino, sem links, com limite de tamanho).
- Respostas em XML dos catálogos são recusadas se trouxerem DTD/entidades e acima do tamanho esperado.
- Um pacote do fabricante que o programa instala é um instalador normal do fabricante, com privilégio de administrador: a confiança vem da assinatura digital dele, não do DriverPrecision. Se um fabricante for comprometido, o programa não tem como perceber.

## Uma operação por vez

Instalações, otimizações e reparos são mutuamente exclusivos: se duas telas pedirem ao mesmo tempo, a segunda recebe "há uma operação em andamento" em vez de rodar por cima da primeira (dois processos ao mesmo tempo gravavam o mesmo arquivo de backup e podiam corrompê-lo).

## Limitações conhecidas

- O `.exe` publicado **não tem assinatura de código** (certificado pago). Ele é compilado pelo GitHub Actions, com as dependências de build fixadas por hash, e só depois de o CI e a integração em Windows real passarem no mesmo commit; o `SHA256SUMS.txt` da release serve para conferir o arquivo, não para provar a origem.
- As actions do workflow são fixadas por commit, mas dependem do próprio GitHub.
- As URLs dos catálogos mudam sem aviso; quando isso acontece a fonte falha e o programa segue com as outras (não há fallback para endereço não oficial).

## Roadmap

A próxima versão majoritária será escrita em Rust para Windows, Linux e macOS — um *core* de domínio sem chamada de sistema, um módulo por plataforma e a ação privilegiada num binário separado —, partindo dos contratos que os testes desta versão descrevem. Esta versão em Python recebe correções de segurança até lá.
