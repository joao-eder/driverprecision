# Contribuindo

Contribuições são bem-vindas: fabricantes novos, correções de casamento, traduções e relatórios de bug.

## Regras do projeto

1. **Precisão acima de cobertura.** Um driver só é recomendado se a fonte o liga ao Hardware ID ou ao modelo exato. Na dúvida, o status é `VERIFICAR`, nunca `ATUALIZAR`.
2. **Nada de driver genérico.** Pacotes cujo provedor é a própria Microsoft, ou que só casam no chip (`VEN&DEV` sem `SUBSYS`), não são recomendados.
3. **Somente stdlib do Python** + ferramentas nativas do Windows (PowerShell, `expand.exe`, `pnputil`). Isso mantém o `.exe` pequeno e auditável.
4. **`scan` é somente leitura.** Nada que altere o sistema pode rodar fora de `instalar`.
5. **Todo download é validado** (hash publicado pela fonte e/ou Authenticode válido) antes de ser executado.
6. **Nenhum comando por shell.** `subprocess` só com lista de argumentos e `shell=False`; executável vem de dentro do pacote baixado (com assinatura conferida) ou de `_exe_sistema()`. Nada de `os.system`, string em `subprocess.run` ou endereço HTTP.
7. **Original em disco antes de mudar.** Todo ajuste de otimização grava o valor original antes da primeira alteração (backup transacional em `driverprecision_otimiza.py`); instalação, otimização e reparo passam pela trava `dp.trabalho_exclusivo()`; arquivo de estado é gravado por `dp._gravar_atomico()`/`_texto_atomico()`.
8. **Contrato novo vira teste em `tests/test_integridade.py`.** Os testes de lá são a especificação da reescrita em Rust.

## Ambiente

```
git clone https://github.com/joao-eder/driverprecision
cd driverprecision
python -m unittest discover -s tests -v          # roda no Windows e no Linux
python driverprecision.py scan --nao-abrir       # só no Windows
python -m pip install -r requirements-dev.txt    # ruff, mypy, bandit, coverage, pip-audit (versões do CI)
ruff format . && ruff check . && mypy && bandit -c pyproject.toml -q -r .
```

## Adicionando um fabricante

Crie uma função `fonte_<nome>(sysinfo, devs, sistema) -> str` em `driverprecision.py`:

- Use `sysinfo` (modelo, SKU, placa-mãe, BIOS, build) para achar o catálogo **do modelo exato**.
- Para cada pacote com Hardware IDs, case com `id_match(d["mids"], id_do_pacote)` e adicione em `d["cands"]` um dict com pelo menos: `cid` (`"PREFIXO:id"`), `source="OEM"`, `source_name`, `title`, `version`, `date`, `url`, `match_id`, `level` e `sha256` ou `md5` quando a fonte publicar.
- Se a fonte só der a versão do pacote (e não a do driver), marque `version_is_pkg=True`.
- BIOS/firmware e pacotes sem Hardware ID vão para a lista `sistema`, com `status`.
- Retorne uma linha de resumo (`"ok - N pacotes, M associações"`).
- Registre em `fabricante()` e no dicionário de fontes dentro de `scan()`.
- Adicione testes em `tests/` com XML de exemplo (sem dados pessoais).

## Adicionando um ajuste de otimização

Acrescente um dict em `AJUSTES` (`driverprecision_otimiza.py`):

```python
{"id": "meu_ajuste", "cat": "Placa de vídeo", "nome": "Nome curto", "risco": "baixo|médio|alto",
 "reboot": True,                      # precisa reiniciar?
 "reg": [("HKLM", r"SYSTEM\...", "Valor", DW, 1)],   # DW = DWORD, SZ = texto
 "desc": "O que faz e o que o usuário ganha/perde, em português simples."}
```

O backup do valor original, o estado (Ativo/Padrão/Parcial) e o desfazer são automáticos. Para ajustes que dependem de comando (powercfg, bcdedit) ou de chaves descobertas na hora (por GPU, por placa de rede), use `"tipo"` e trate em `regs_do_ajuste`/`aplicar`/`desfazer`. Explique de onde vem o ganho no PR; ajuste que reduz segurança leva `"seguranca": True`.

## Adicionando um componente de jogos

Acrescente um dict em `COMPONENTES` (`driverprecision_jogos.py`) com `check` (função que devolve `("OK"|"FALTA"|"DESATUALIZADO", detalhe)`), `url` **oficial**, `args` silenciosos e `signer` (texto que deve aparecer no assinante da assinatura digital).

## Pull requests

- Um assunto por PR, com testes passando (`python -m unittest discover -s tests`). O CI também exige formato, lint, tipos, Bandit e cobertura (`pyproject.toml`, `ruff.toml`).
- Descreva em que máquina testou (fabricante, modelo, Windows). **Não anexe** o `ultimo_scan.json` nem o relatório completo: eles contêm o número de série do PC.
- Atualize o `CHANGELOG.md` na seção `[Não lançado]`.

## Lançando uma versão (mantenedores)

1. Atualize `VERSION` em `driverprecision.py` e o `CHANGELOG.md`.
2. Faça o push no `main`. O workflow `release.yml` espera o **CI** e a **Integração (Windows real)** terminarem com sucesso nesse commit; só então testa de novo, gera o `.exe`, o `.zip` do código-fonte e o `SHA256SUMS.txt`, cria a tag `vX.Y.Z` e publica a release. Se a integração falhar, nada é publicado.
3. Enviar uma tag `vX.Y.Z` na mão também funciona, com a mesma conferência (a tag tem que apontar para um commit aprovado).
4. Para atualizar o PyInstaller, troque a versão em `requirements-build.txt` e os hashes (PyPI, aba "Download files"). O arquivo precisa conter **toda** dependência que o Windows usa, inclusive as condicionais (`pefile`, `pywin32-ctypes`), senão `pip install --require-hashes` falha no runner; o CI testa isso no job `test`. `pip-audit` roda no CI. Para atualizar uma action, troque o hash do commit no workflow e o comentário ao lado.
