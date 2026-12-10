# Trabalhando com uma IA neste projeto

Como delegar trabalho no DriverPrecision a um agente de IA (ou a uma pessoa que acabou de chegar) sem perder o que o projeto já garantiu. As regras de código e o fluxo de pull request estão em [CONTRIBUTING.md](CONTRIBUTING.md); aqui fica o que é específico de trabalhar **com uma IA**. Leia antes o [AI_HANDOFF.md](AI_HANDOFF.md).

Este documento foi escrito em 10/12/2026, depois de o projeto ser construído e auditado com IAs. O que está abaixo vem de situações reais dessa história.

## 1. O que dar para a IA ler primeiro

1. [AI_HANDOFF.md](AI_HANDOFF.md) — o projeto, o estado, as regras.
2. [PROJECT_STATUS.md](PROJECT_STATUS.md) — o que está pronto, o que falta, o que quebrou.
3. [ARCHITECTURE.md](ARCHITECTURE.md) e [DECISIONS.md](DECISIONS.md) — antes de mexer em código.
4. [TROUBLESHOOTING.md](TROUBLESHOOTING.md) — antes de mexer em workflow, release ou no helper privilegiado.

Se a IA tiver acesso ao repositório, peça para ela trabalhar **a partir do `main` do GitHub**, nunca de uma cópia solta da pasta.

## 2. Comece dizendo o que a IA não pode fazer

Diga no início da conversa, com suas palavras:

- o que é a máquina (ex.: "esta é a minha máquina de produção, cuidado") e se pode instalar pacote, pedir senha ou reiniciar;
- o que não pode ser apagado ou reescrito (branch, tag, histórico, pasta de trabalho);
- o que exige a sua decisão (visual, escopo, versão, release, qualquer coisa destrutiva).

Uma IA não adivinha isso. Sem o limite declarado, ela escolhe o caminho mais curto.

## 3. Como pedir

- **Uma tarefa por conversa ou por vez**, com o critério de pronto: "quero X, terminou quando os testes passarem e o PR estiver aberto".
- **Peça o diagnóstico antes da alteração** quando a tarefa for de auditoria, limpeza ou reorganização. O inventário do que existe vem antes de qualquer mudança.
- **Peça para separar o que está verificando do que está supondo.** Neste projeto os documentos usam **[conferido]**, **[relatado]** e **[hipótese]**. Exija os três.
- **Peça o comando e a saída**, não a conclusão. "Passou" sem a saída não é resultado.
- **Diga o que fazer quando terminar** (abrir PR, esperar o CI, fazer merge ou parar e perguntar).

## 4. O que conferir antes de aceitar o trabalho

- [ ] Os testes foram **executados**, com a saída mostrada (Python: 129; Rust: 40 na data deste documento).
- [ ] O que a IA disse que **não** testou está escrito (ex.: ação com senha, Windows real).
- [ ] Nada foi instalado no sistema, nada pediu senha, nenhum arquivo fora do projeto foi tocado.
- [ ] Nenhum segredo, número de série ou `ultimo_scan.json` entrou no repositório ou em documento.
- [ ] O Git não foi reescrito: sem force push, sem rebase do `main`, sem branch ou tag apagada.
- [ ] A mudança entrou por **pull request**, com o CI verde, e o merge foi por *merge commit*.
- [ ] O `CHANGELOG.md` foi atualizado quando a mudança é de comportamento.
- [ ] Documentação que contradiz o código foi corrigida ou registrada como problema — não deixada como estava.

## 5. Armadilhas que já aconteceram neste projeto

| O que aconteceu | Como evitar |
|---|---|
| `git add -A` colocou 496 arquivos de `linux/target/` no repositório (PR #3). | Conferir `git status --short` antes de commitar; `.gitignore` antes do primeiro build. |
| O clone de trabalho, o sysroot e um arquivo de notas viviam em `/tmp` e se perderam no reinício. | Trabalho em andamento fica em pasta durável, nunca em `/tmp`. |
| Um texto de interface prometeu uma ação que não existe ("o app pode aplicar por você"). | Toda frase de interface que descreve uma ação aponta para o código que a executa. |
| O CI ficava verde e o recurso não funcionava (helper privilegiado): o CI testava a recusa, não o caminho feliz. | Pedir teste do caminho feliz, com o componente externo falsificado, não só o de recusa. |
| Três pull requests seguidos só para corrigir o portão de release. | Antes de mexer em workflow, ler [TROUBLESHOOTING.md](TROUBLESHOOTING.md#release-não-sai-o-portão-negou). |
| Tela "parecido mas feio": a primeira versão da janela do Linux não seguia a do Windows. | Mandar a IA abrir o código da interface do Windows e reproduzir a identidade visual antes de inventar. |
| Uma versão Linux em Python/Tkinter foi começada e depois descartada em favor do Rust. | Decidir a tecnologia antes de escrever a tela; a decisão está em [DECISIONS.md](DECISIONS.md#d-07). |
| Desligaram a máquina no meio do trabalho e a validação em uso nunca aconteceu. | Deixar o estado e o próximo passo escritos no repositório (este é o objetivo de [PROJECT_STATUS.md](PROJECT_STATUS.md)). |

## 6. Limites para a IA

- **Não decida pelo mantenedor.** Visual, escopo, versão, release, apagar coisa e reescrever histórico são decisões dele. Pergunte e pare.
- **Não afirme teste que não rodou.** Se não dá para rodar (falta Windows, falta senha), escreva "não testado" e diga por quê.
- **Não resuma conversa no lugar de preservar.** Se a tarefa for guardar o histórico, guarde o original e diga o que ficou de fora.
- **Não "organize" reescrevendo.** Mover e documentar, sim; refatorar, renomear ou reformatar código, só se foi pedido.
- **Não contorne o portão de release** nem force merge com CI vermelho.
- **Não gaste recurso vigiando o CI.** Abra o PR, faça uma única espera (`gh pr checks <n> --watch`) e avise o mantenedor.

## 7. Frases que funcionam bem

- "Antes de alterar qualquer coisa, me dê o diagnóstico: o que existe, o que está quebrado, o que você recomenda."
- "Marque cada afirmação como conferido, relatado ou hipótese."
- "Rode os testes e me mostre a última linha da saída."
- "Abra um PR com um assunto só e me diga o que você não testou."
- "Isso é decisão minha: pare aqui e me pergunte."
