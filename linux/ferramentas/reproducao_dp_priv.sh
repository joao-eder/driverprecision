#!/usr/bin/env bash
# Reproduz, sem tocar no sistema, o comportamento do helper privilegiado (crate dp-priv):
# o problema conhecido da versão 0.2.1 descrito em ../../TROUBLESHOOTING.md.
#
# Copia o fonte do crate para uma pasta temporária, troca SÓ o caminho do registro
# (/var/lib/driverprecision/acoes.json -> arquivo temporário) e põe apt-get, fwupdmgr e
# fstrim FALSOS no PATH: eles apenas anotam os argumentos recebidos. O binário de teste roda
# sem root e não executa nada de verdade.
#
# Serve também como conferência da correção: quando o defeito estiver corrigido, cada passo
# passa a mostrar o que está escrito em "esperado".
#
# Uso: bash ferramentas/reproducao_dp_priv.sh [pasta linux/ do repositório] [pasta temporária]
set -u
AQUI="$(cd "$(dirname "$0")/.." && pwd)"
L="${1:-$AQUI}"
T="${2:-/tmp/driverprecision-priv-teste}"
ORIG="$L/crates/dp-priv/src/main.rs"

[ -f "$ORIG" ] || { echo "não achei $ORIG" >&2; exit 2; }
rm -rf "$T"; mkdir -p "$T/src" "$T/fake"
cp "$ORIG" "$T/src/main.rs"
cat > "$T/Cargo.toml" <<'EOF'
[package]
name = "dp-priv"
version = "0.2.1"
edition = "2021"
[[bin]]
name = "driverprecision-priv"
path = "src/main.rs"
[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
EOF
for b in apt-get fwupdmgr fstrim; do
  printf '#!/bin/sh\necho "$(basename "$0") $*" >> %s/chamadas.log\nexit 0\n' "$T" > "$T/fake/$b"
  chmod +x "$T/fake/$b"
done
compilar() {
  (cd "$T" && CARGO_TARGET_DIR="$T/target" cargo build -q --offline 2>/dev/null) \
    || (cd "$T" && CARGO_TARGET_DIR="$T/target" cargo build -q)
}
compilar || { echo "build falhou" >&2; exit 1; }

sed -i 's#const REGISTRO: &str = "/var/lib/driverprecision/acoes.json";#const REGISTRO: \&str = "'"$T"'/acoes.json";#' "$T/src/main.rs"
echo "## diff contra o original (deve diferir só o caminho do registro):"
diff "$ORIG" "$T/src/main.rs"
compilar || { echo "build falhou" >&2; exit 1; }
BIN="$T/target/debug/driverprecision-priv"
export PATH="$T/fake:$PATH"
: > "$T/chamadas.log"

echo; echo "## 1) instalar mangohud  (esperado: apt-get install -y -- mangohud)"
"$BIN" instalar mangohud; echo "rc=$?"
echo; echo "## 2) desfazer  (esperado: apt-get remove -y -- mangohud; e o registro zerado)"
"$BIN" desfazer; echo "rc=$?"
echo "registro depois do desfazer:"; cat "$T/acoes.json"
echo; echo "## 3) desfazer de novo  (esperado: 'nada para desfazer')"
"$BIN" desfazer; echo "rc=$?"
echo; echo "## 4) chamadas feitas pelo helper:"
cat "$T/chamadas.log"

: > "$T/chamadas.log"; rm -f "$T/acoes.json"; printf 'arquivo' > "$T/bloq"
sed -i 's#/acoes.json";#/bloq/acoes.json";#' "$T/src/main.rs"
compilar || { echo "build falhou" >&2; exit 1; }
echo; echo "## 5) registro impossível (o caminho é um arquivo): instalar  (esperado: recusar)"
"$BIN" instalar mangohud; echo "rc=$?"
echo; echo "## 6) registro impossível: firmware e trim  (esperado pela regra do projeto: recusar)"
"$BIN" firmware; echo "rc=$?"
"$BIN" trim; echo "rc=$?"
echo "chamadas feitas mesmo sem conseguir registrar:"; cat "$T/chamadas.log"; echo "(fim)"

echo; echo "## 7) apt-get REAL, em modo simulação (-s, não altera nada), com cada verbo:"
A=$(command -v -p apt-get)
for v in instalar remover install remove; do
  echo "--- $ $A $v -s -y -- pacote-inexistente-xyz"
  "$A" $v -s -y -- pacote-inexistente-xyz 2>&1 | head -n 2
  echo "rc=${PIPESTATUS[0]}"
done
