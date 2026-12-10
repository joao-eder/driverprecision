#!/usr/bin/env bash
# Confere, sem tocar no sistema, o comportamento do helper privilegiado (crate dp-priv).
# Foi escrito para reproduzir o defeito da versão 0.2.1 (../../TROUBLESHOOTING.md) e passou a
# servir de conferência da correção da 0.2.2: cada passo mostra o que era esperado, e o último
# passo (10) compara o resultado com o esperado e faz o script sair com erro se algo divergir.
#
# Copia o fonte do crate para uma pasta temporária, troca SÓ o caminho do registro
# (/var/lib/driverprecision/acoes.json -> arquivo temporário) e põe apt-get, fwupdmgr e
# fstrim FALSOS no PATH: eles apenas anotam os argumentos recebidos. O binário de teste roda
# sem root.
#
# Os passos 5 e 6 usam o apt-get REAL, mas em modo simulação (-s): um wrapper acrescenta o -s,
# então o apt só calcula o que faria — não instala nem remove nada e não precisa de root.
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
version = "0.2.2"
edition = "2021"
[[bin]]
name = "driverprecision-priv"
path = "src/main.rs"
[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
# mesma versão do Cargo.lock do workspace
libc = "0.2"
EOF
for b in apt-get fwupdmgr fstrim; do
  printf '#!/bin/sh\necho "$(basename "$0") $*" >> %s/chamadas.log\nexit 0\n' "$T" > "$T/fake/$b"
  chmod +x "$T/fake/$b"
done
BIN="$T/target/debug/driverprecision-priv"
compilar() {
  (cd "$T" && CARGO_TARGET_DIR="$T/target" cargo build -q --offline 2>/dev/null) \
    || (cd "$T" && CARGO_TARGET_DIR="$T/target" cargo build -q)
}
# Compila e garante que o binário traz o caminho de registro pedido. O cargo compara datas de
# arquivo com precisão de um segundo: se a troca do caminho e a compilação anterior caírem no
# mesmo segundo, ele não recompila e o binário ficaria com o caminho antigo. Nesse caso o fonte
# é "tocado" e a compilação é repetida.
compilar_com() {
  compilar || return 1
  if ! grep -a -q -F -- "$1" "$BIN"; then
    touch "$T/src/main.rs"
    compilar || return 1
  fi
  grep -a -q -F -- "$1" "$BIN"
}
compilar || { echo "build falhou" >&2; exit 1; }

CAMINHO="$T/acoes.json"
sed -i 's#const REGISTRO: &str = "/var/lib/driverprecision/acoes.json";#const REGISTRO: \&str = "'"$CAMINHO"'";#' "$T/src/main.rs"
echo "## diff contra o original (deve diferir só o caminho do registro):"
diff "$ORIG" "$T/src/main.rs"
compilar_com "$CAMINHO" || { echo "build falhou (ou o binário não trouxe o caminho $CAMINHO)" >&2; exit 1; }
export PATH="$T/fake:$PATH"
: > "$T/chamadas.log"

echo; echo "## 1) instalar mangohud  (esperado: apt-get install -y -- mangohud)"
"$BIN" instalar mangohud; R1=$?; echo "rc=$R1"
echo; echo "## 2) desfazer  (esperado: apt-get remove -y -- mangohud; e o registro zerado)"
"$BIN" desfazer; R2=$?; echo "rc=$R2"
echo "registro depois do desfazer:"; cat "$CAMINHO"; cp "$CAMINHO" "$T/registro.2.json"
echo; echo "## 3) desfazer de novo  (esperado: 'nada para desfazer')"
"$BIN" desfazer; R3=$?; echo "rc=$R3"
echo; echo "## 4) chamadas feitas pelo helper:"
cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.1-3.log"

# Do passo 5 em diante o apt-get é o REAL, em modo simulação.
mkdir -p "$T/sim"
printf '#!/bin/sh\nexec /bin/apt-get -s "$@"\n' > "$T/sim/apt-get"; chmod +x "$T/sim/apt-get"
: > "$T/chamadas.log"; rm -f "$CAMINHO"
echo; echo "## 5) apt-get REAL em simulação: ação que o apt recusa  (esperado: código do apt; registro vazio)"
( PATH="$T/sim:$PATH" "$BIN" instalar pacote-inexistente-xyz ) 2>&1 | tail -n 1; R5x=${PIPESTATUS[0]}; echo "rc=$R5x"
echo "registro depois da ação recusada (esperado: [])"; cat "$CAMINHO"; cp "$CAMINHO" "$T/registro.5x.json"

# Pacote de teste: o primeiro pacote comum que esteja instalado e cuja remoção simulada o apt
# real aceita (pacotes essenciais, ou que arrastem essenciais, ele próprio recusa).
P=""; for c in curl wget yelp totem gnome-calculator gnome-text-editor; do
  if /bin/apt-get remove -s -y -- "$c" >/dev/null 2>&1; then P=$c; break; fi
done
echo; echo "## 6) apt-get REAL em simulação: remover $P e desfazer"
if [ -z "$P" ]; then
  echo "   (nenhum pacote de teste instalado nesta máquina; passo pulado)"
else
  echo "   (esperado: remove aceito; data legível; install aceito; registro zerado)"
  ( PATH="$T/sim:$PATH" "$BIN" remover "$P" ) 2>&1 | tail -n 1; R6a=${PIPESTATUS[0]}; echo "rc=$R6a"
  echo "registro:"; cat "$CAMINHO"; cp "$CAMINHO" "$T/registro.6.json"
  ( PATH="$T/sim:$PATH" "$BIN" desfazer ) 2>&1 | grep -v '^NOTE:\|^\s*o apt-get\|^\s*Tenha'; R6b=${PIPESTATUS[0]}; echo "rc=$R6b"
  echo "registro depois do desfazer:"; cat "$CAMINHO"; cp "$CAMINHO" "$T/registro.6d.json"
fi

# Daqui em diante o registro é impossível: onde o helper criaria a pasta existe um arquivo comum.
: > "$T/chamadas.log"; rm -f "$CAMINHO"; printf 'arquivo' > "$T/bloq"
sed -i 's#/acoes.json";#/bloq/acoes.json";#' "$T/src/main.rs"
compilar_com "$T/bloq/acoes.json" || { echo "build falhou (ou o binário não trouxe o caminho bloqueado)" >&2; exit 1; }

echo; echo "## 7) registro impossível (o caminho é um arquivo): instalar  (esperado: recusar)"
"$BIN" instalar mangohud; R7a=$?; echo "rc=$R7a"
echo; echo "## 8) registro impossível: firmware e trim  (esperado: recusar)"
"$BIN" firmware; R8a=$?; echo "rc=$R8a"
"$BIN" trim; R8b=$?; echo "rc=$R8b"
echo "chamadas feitas mesmo sem conseguir registrar:"; cat "$T/chamadas.log"; echo "(fim)"

echo; echo "## 9) o apt-get real, em simulação (-s, não altera nada), com cada verbo (por que os verbos em português falham):"
A=$(command -v -p apt-get)
for v in instalar remover install remove; do
  echo "--- $ $A $v -s -y -- pacote-inexistente-xyz"
  "$A" $v -s -y -- pacote-inexistente-xyz 2>&1 | head -n 2
  echo "rc=${PIPESTATUS[0]}"
done

# ------------------------------------------------------------------ conferência
# Compara o que aconteceu com o esperado e sai com erro (código 1) se algo divergir. Rodando
# contra o fonte da 0.2.1, várias linhas dão FALHA.
falhas=0
confere() {  # confere "<o que>" "<esperado>" "<obtido>"
  if [ "$2" = "$3" ]; then echo "   ok     $1"
  else echo "   FALHA  $1: esperado [$2], obtido [$3]"; falhas=$((falhas + 1)); fi
}
vazio() { tr -d '[:space:]' < "$1"; }
echo; echo "## 10) conferência"
confere "passos 1 a 3: chamadas feitas ao apt" \
"apt-get install -y -- mangohud
apt-get remove -y -- mangohud" "$(cat "$T/chamadas.1-3.log")"
confere "passo 1 (instalar): código de saída" 0 "$R1"
confere "passo 2 (desfazer): código de saída" 0 "$R2"
confere "passo 2 (desfazer): registro zerado" "[]" "$(vazio "$T/registro.2.json")"
confere "passo 3 (desfazer de novo): código de saída" 0 "$R3"
confere "passo 5 (apt recusa): código de saída do apt repassado" 100 "$R5x"
confere "passo 5 (apt recusa): registro vazio (ação que falhou não fica)" "[]" "$(vazio "$T/registro.5x.json")"
if [ -n "$P" ]; then
  confere "passo 6 (apt real, remover $P): código de saída" 0 "$R6a"
  confere "passo 6 (apt real): data e hora legíveis no registro" "sim" \
    "$(grep -Eq '"quando": "[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}[+-][0-9]{2}:[0-9]{2}"' "$T/registro.6.json" && echo sim || echo não)"
  confere "passo 6 (apt real, desfazer): código de saída" 0 "$R6b"
  confere "passo 6 (apt real, desfazer): registro zerado" "[]" "$(vazio "$T/registro.6d.json")"
fi
confere "passo 7 (sem registro, instalar): recusado" 1 "$R7a"
confere "passo 8 (sem registro, firmware): recusado" 1 "$R8a"
confere "passo 8 (sem registro, trim): recusado" 1 "$R8b"
confere "passos 7 e 8: nenhuma chamada feita sem registro" "" "$(cat "$T/chamadas.log")"
confere "fonte testado = original, salvo o caminho do registro" "" \
  "$(diff <(grep -v '^const REGISTRO:' "$ORIG") <(grep -v '^const REGISTRO:' "$T/src/main.rs"))"
echo
if [ "$falhas" -eq 0 ]; then echo "CONFERÊNCIA OK: todos os passos bateram com o esperado"
else echo "CONFERÊNCIA COM $falhas FALHA(S)"; exit 1; fi
