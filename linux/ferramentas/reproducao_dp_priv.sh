#!/usr/bin/env bash
# Confere, sem tocar no sistema, o comportamento do helper privilegiado (crate dp-priv).
# Foi escrito para reproduzir o defeito da versão 0.2.1 (../../TROUBLESHOOTING.md) e passou a
# servir de conferência da correção da 0.2.2, das ações novas da 0.3.0 e dos ajustes da 0.4.0
# (TRIM semanal, perfil de energia, lote e desfazer só do pedido): cada passo mostra o que
# era esperado, e o último passo (13) compara o resultado com o esperado e faz o script sair com
# erro se algo divergir.
#
# Copia o fonte do crate para uma pasta temporária e troca SÓ os caminhos do sistema (registro
# em /var/lib, arquivos do sysctl e o swappiness em /proc) por arquivos temporários. Põe FALSOS
# no PATH: apt-get, fwupdmgr, fstrim, resolvectl, systemd-tmpfiles, lpstat, cancel, cupsenable e
# sysctl apenas anotam os argumentos recebidos (o sysctl falso, como o kernel, grava o valor no
# arquivo que faz papel de /proc/sys/vm/swappiness; os de systemctl e powerprofilesctl guardam a
# situação do fstrim.timer e do perfil de energia em arquivos). O binário de teste roda sem root.
#
# Os passos 5, 6 e 12 usam o apt-get REAL, mas em modo simulação (-s): um wrapper acrescenta o
# -s, então o apt só calcula o que faria — não instala nem remove nada e não precisa de root.
#
# Uso (na raiz do repositório): bash linux/ferramentas/reproducao_dp_priv.sh [raiz do repositório] [pasta temporária]
set -u
AQUI="$(cd "$(dirname "$0")/../.." && pwd)"
L="${1:-$AQUI}"
T="${2:-/tmp/driverprecision-priv-teste}"
ORIG="$L/crates/dp-priv/src/main.rs"

[ -f "$ORIG" ] || { echo "não achei $ORIG" >&2; exit 2; }
rm -rf "$T"; mkdir -p "$T/src" "$T/fake" "$T/sistema/etc-sysctl.d" "$T/sistema/lib-sysctl.d"
cp "$ORIG" "$T/src/main.rs"
V="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$L/Cargo.toml" | head -n 1)"
cat > "$T/Cargo.toml" <<EOF
[package]
name = "dp-priv"
version = "${V:-0}"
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
for b in apt-get fwupdmgr fstrim resolvectl systemd-tmpfiles cancel cupsenable; do
  printf '#!/bin/sh\necho "$(basename "$0") $*" >> %s/chamadas.log\nexit 0\n' "$T" > "$T/fake/$b"
  chmod +x "$T/fake/$b"
done
# lpstat falso: com DP_FILA_PARADA lista uma impressora parada (EPSON) e os trabalhos; com
# DP_LPSTAT_FALHA responde como o lpstat real quando o CUPS não está rodando.
cat > "$T/fake/lpstat" <<EOF
#!/bin/sh
echo "lpstat \$*" >> $T/chamadas.log
if [ "\${DP_LPSTAT_FALHA:-}" = 1 ]; then echo "lpstat: Scheduler is not running." >&2; exit 1; fi
if [ "\${DP_FILA_PARADA:-}" = 1 ]; then
  case "\$1" in
    -p) printf 'printer EPSON_L3250 disabled since Fri Dec 11 08:15:02 2026 -\n\tFilter failed\nprinter HP_M1536 is idle.  enabled since Fri Dec 11 08:14:58 2026\n' ;;
    -W) printf 'EPSON_L3250-12   joao   2048   Fri Dec 11 08:15:02 2026\nHP_M1536-7   maria   1024   Fri Dec 11 08:16:02 2026\n' ;;
  esac
fi
exit 0
EOF
# sysctl falso: -p ARQUIVO aplica o valor do arquivo; -w vm.swappiness=N grava N. Com
# DP_SYSCTL_FALHA falha, como acontece onde o valor não pode ser alterado.
cat > "$T/fake/sysctl" <<EOF
#!/bin/sh
echo "sysctl \$*" >> $T/chamadas.log
if [ "\${DP_SYSCTL_FALHA:-}" = 1 ]; then echo "sysctl: permission denied on key 'vm.swappiness'" >&2; exit 255; fi
case "\$*" in
  "-q -p "*) v=\$(sed -n 's/^vm.swappiness = //p' "\$3") ;;
  "-q -w vm.swappiness="*) v=\${3#vm.swappiness=} ;;
esac
[ -n "\$v" ] && echo "\$v" > "$T/sistema/proc-swappiness"
exit 0
EOF
# systemctl falso: a situação do fstrim.timer fica em dois arquivos ("código palavra"). is-enabled
# devolve 0 (ligado) ou 1 (desligado); is-active, 0 (ativo) ou 3 (parado). Com DP_SYSTEMCTL_FALHA o
# enable falha, como acontece onde o polkit recusa.
cat > "$T/fake/systemctl" <<EOF
#!/bin/sh
echo "systemctl \$*" >> $T/chamadas.log
LIG="\$(cat $T/sistema/fstrim-ligado)"; ATIVO="\$(cat $T/sistema/fstrim-ativo)"
case "\$1" in
  is-enabled) echo "\${LIG#* }"; exit "\${LIG%% *}" ;;
  is-active) echo "\${ATIVO#* }"; exit "\${ATIVO%% *}" ;;
  start) echo "0 active" > "$T/sistema/fstrim-ativo"; exit 0 ;;
  enable) [ "\${DP_SYSTEMCTL_FALHA:-}" = 1 ] && exit 1
          echo "0 enabled" > "$T/sistema/fstrim-ligado"; echo "0 active" > "$T/sistema/fstrim-ativo"; exit 0 ;;
  disable) echo "1 disabled" > "$T/sistema/fstrim-ligado"; echo "3 inactive" > "$T/sistema/fstrim-ativo"; exit 0 ;;
esac
exit 0
EOF
# powerprofilesctl falso: get lê o arquivo; set grava (com DP_PERFIL_FALHA o set falha).
cat > "$T/fake/powerprofilesctl" <<EOF
#!/bin/sh
echo "powerprofilesctl \$*" >> $T/chamadas.log
case "\$1" in
  get) cat $T/sistema/perfil ;;
  set) [ "\${DP_PERFIL_FALHA:-}" = 1 ] && exit 1; echo "\$2" > "$T/sistema/perfil" ;;
esac
exit 0
EOF
chmod +x "$T/fake/lpstat" "$T/fake/sysctl" "$T/fake/systemctl" "$T/fake/powerprofilesctl"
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
# Os caminhos do sistema só aparecem no fonte nas linhas `const ...`.
sed -i -E "/^const /{
  s#/etc/sysctl\.conf#$T/sistema/sysctl.conf#g
  s#/etc/sysctl\.d#$T/sistema/etc-sysctl.d#g
  s#/run/sysctl\.d#$T/sistema/run-sysctl.d#g
  s#/usr/lib/sysctl\.d#$T/sistema/lib-sysctl.d#g
  s#/proc/sys/vm/swappiness#$T/sistema/proc-swappiness#g
}" "$T/src/main.rs"
echo "## diff contra o original (deve diferir só nos caminhos do sistema):"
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

# ---------------------------------------------------------------- -- ações novas da 0.3.0 (tudo com programas falsos)
SISTEMA="$T/sistema"; ARQ="$SISTEMA/etc-sysctl.d/99-driverprecision.conf"
echo 60 > "$SISTEMA/proc-swappiness"

: > "$T/chamadas.log"
echo; echo "## 7) limpezas  (esperado: apt-get clean; resolvectl flush-caches; systemd-tmpfiles --clean)"
"$BIN" apt-limpar; R7a=$?; echo "rc=$R7a"
"$BIN" dns-limpar; R7b=$?; echo "rc=$R7b"
"$BIN" tmp-limpar; R7c=$?; echo "rc=$R7c"
echo "chamadas:"; cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.7.log"

: > "$T/chamadas.log"
echo; echo "## 8a) impressão sem fila parada  (esperado: 'nenhuma impressora está parada; nada a fazer')"
"$BIN" impressao-destravar; R8a=$?; echo "rc=$R8a"
echo "chamadas:"; cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.8a.log"
: > "$T/chamadas.log"
echo; echo "## 8b) impressora EPSON parada com um trabalho preso  (esperado: cancel EPSON_L3250-12; cupsenable EPSON_L3250; o trabalho da HP fica)"
DP_FILA_PARADA=1 "$BIN" impressao-destravar; R8b=$?; echo "rc=$R8b"
echo "chamadas:"; cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.8b.log"
: > "$T/chamadas.log"
echo; echo "## 8c) CUPS fora do ar  (esperado: recusar, código 1; só a primeira consulta)"
DP_LPSTAT_FALHA=1 "$BIN" impressao-destravar; R8c=$?; echo "rc=$R8c"
echo "chamadas:"; cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.8c.log"

: > "$T/chamadas.log"
echo; echo "## 9a) swappiness 10 com o /etc/sysctl.conf definindo o valor  (esperado: recusar, código 1; nada alterado)"
printf 'vm.swappiness=30\n' > "$SISTEMA/sysctl.conf"
"$BIN" swappiness 10; R9a=$?; echo "rc=$R9a"
echo "chamadas (esperado: nenhuma):"; cat "$T/chamadas.log"
echo "## 9b) o sysctl falha ao aplicar  (esperado: código 255; arquivo removido; nada no registro)"
: > "$T/chamadas.log"
printf '# vm.swappiness = 30\n' > "$SISTEMA/sysctl.conf"
DP_SYSCTL_FALHA=1 "$BIN" swappiness 10; R9b=$?; echo "rc=$R9b"
echo "chamadas:"; cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9b.log"
echo "arquivo (esperado: não existe):"; ls "$ARQ" 2>&1; cp "$CAMINHO" "$T/registro.9b.json"
echo "## 9c) swappiness 10  (esperado: sysctl -q -p ARQUIVO; arquivo com 'vm.swappiness = 10'; valor 60 → 10; anterior 60 no registro)"
: > "$T/chamadas.log"
"$BIN" swappiness 10; R9c=$?; echo "rc=$R9c"
echo "chamadas:"; cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9c.log"
echo "arquivo:"; cat "$ARQ"; cp "$ARQ" "$T/arquivo.9.conf"
VALOR9="$(cat "$SISTEMA/proc-swappiness")"; echo "valor agora: $VALOR9"
cat "$CAMINHO"; cp "$CAMINHO" "$T/registro.9.json"
echo "## 9d) de novo, já em 10  (esperado: 'o swappiness já está em 10; nada a fazer'; nenhuma chamada)"
: > "$T/chamadas.log"
"$BIN" swappiness 10; R9d=$?; echo "rc=$R9d"; cat "$T/chamadas.log"
echo "## 9e) valor fora do formato  (esperado: código 2 e a linha de uso)"
"$BIN" swappiness 101; R9e=$?; echo "rc=$R9e"
echo "## 9f) desfazer  (esperado: sysctl -q -w vm.swappiness=60; arquivo removido; valor 60; registro zerado)"
: > "$T/chamadas.log"
"$BIN" desfazer; R9f=$?; echo "rc=$R9f"
cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9f.log"
ls "$ARQ" 2>&1; VALOR9F="$(cat "$SISTEMA/proc-swappiness")"; echo "valor agora: $VALOR9F"
cat "$CAMINHO"; cp "$CAMINHO" "$T/registro.9f.json"

# --------------------------------------------- -- ajustes novos da 0.4.0 (tudo com programas falsos)
echo; echo "## 9g) TRIM semanal com o fstrim.timer desligado  (esperado: consulta; systemctl enable --now fstrim.timer; registrado como estava desligado)"
printf '1 disabled\n' > "$SISTEMA/fstrim-ligado"; printf '3 inactive\n' > "$SISTEMA/fstrim-ativo"
: > "$T/chamadas.log"
"$BIN" trim-semanal; R9g=$?; echo "rc=$R9g"
echo "chamadas:"; cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9g.log"
cat "$CAMINHO"; cp "$CAMINHO" "$T/registro.9g.json"
echo; echo "## 9h) de novo, já ligado  (esperado: 'o TRIM semanal já está ligado; nada a fazer'; só as duas consultas)"
: > "$T/chamadas.log"
"$BIN" trim-semanal; R9h=$?; echo "rc=$R9h"
cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9h.log"
cp "$CAMINHO" "$T/registro.9h.json"
echo; echo "## 9i) ligado mas parado  (esperado: as duas consultas e só systemctl start fstrim.timer; nada novo no registro)"
printf '3 inactive\n' > "$SISTEMA/fstrim-ativo"; : > "$T/chamadas.log"
"$BIN" trim-semanal; R9i=$?; echo "rc=$R9i"
cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9i.log"
cp "$CAMINHO" "$T/registro.9i.json"
echo; echo "## 9j) perfil de energia balanced → desempenho  (esperado: powerprofilesctl get; powerprofilesctl set performance; 'balanced' no registro)"
printf 'balanced\n' > "$SISTEMA/perfil"; : > "$T/chamadas.log"
"$BIN" perfil-desempenho; R9j=$?; echo "rc=$R9j"
cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9j.log"
echo "perfil agora: $(cat "$SISTEMA/perfil")"; PERFIL9J="$(cat "$SISTEMA/perfil")"; cp "$CAMINHO" "$T/registro.9j.json"
echo; echo "## 9k) de novo, já em desempenho  (esperado: só powerprofilesctl get)"
: > "$T/chamadas.log"
"$BIN" perfil-desempenho; R9k=$?; echo "rc=$R9k"
cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9k.log"
echo; echo "## 9l) lote swappiness-10+apt-limpar  (esperado, nesta ordem: sysctl -q -p ARQUIVO; apt-get clean)"
: > "$T/chamadas.log"
"$BIN" lote swappiness-10+apt-limpar; R9l=$?; echo "rc=$R9l"
cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9l.log"
echo "valor agora: $(cat "$SISTEMA/proc-swappiness")"; VALOR9L="$(cat "$SISTEMA/proc-swappiness")"
cp "$CAMINHO" "$T/registro.9l.json"
echo; echo "## 9m) lote fora da lista  (esperado: código 2 e nenhuma chamada, nem da parte válida)"
: > "$T/chamadas.log"
"$BIN" lote trim+instalar; R9m=$?; echo "rc=$R9m"
"$BIN" lote trim; R9m2=$?; echo "rc=$R9m2"
cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9m.log"
echo; echo "## 9n) desfazer só do perfil  (esperado: powerprofilesctl set balanced; TRIM semanal e swappiness continuam no registro)"
: > "$T/chamadas.log"
"$BIN" desfazer perfil-desempenho; R9n=$?; echo "rc=$R9n"
cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9n.log"
echo "perfil agora: $(cat "$SISTEMA/perfil")"; PERFIL9N="$(cat "$SISTEMA/perfil")"
cp "$CAMINHO" "$T/registro.9n.json"
echo; echo "## 9o) desfazer do TRIM semanal e do swappiness  (esperado, nesta ordem: sysctl -q -w vm.swappiness=60; systemctl disable --now fstrim.timer)"
: > "$T/chamadas.log"
"$BIN" desfazer trim-semanal swappiness; R9o=$?; echo "rc=$R9o"
cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9o.log"
echo "timer: $(cat "$SISTEMA/fstrim-ligado"), $(cat "$SISTEMA/fstrim-ativo"); valor agora: $(cat "$SISTEMA/proc-swappiness")"
VALOR9O="$(cat "$SISTEMA/proc-swappiness")"; cp "$CAMINHO" "$T/registro.9o.json"
echo; echo "## 9p) desfazer de ação sem reverso  (esperado: código 2; nenhuma chamada)"
: > "$T/chamadas.log"
"$BIN" desfazer trim; R9p=$?; echo "rc=$R9p"
cat "$T/chamadas.log"; cp "$T/chamadas.log" "$T/chamadas.9p.log"
# o estado que o passo 11 encontra: timer desligado (como ficou no 9o) e perfil em balanced

# Daqui em diante o registro é impossível: onde o helper criaria a pasta existe um arquivo comum.
: > "$T/chamadas.log"; rm -f "$CAMINHO" "$ARQ"; echo 60 > "$SISTEMA/proc-swappiness"; printf 'arquivo' > "$T/bloq"
sed -i 's#/acoes.json";#/bloq/acoes.json";#' "$T/src/main.rs"
compilar_com "$T/bloq/acoes.json" || { echo "build falhou (ou o binário não trouxe o caminho bloqueado)" >&2; exit 1; }

echo; echo "## 10) registro impossível (o caminho é um arquivo): instalar  (esperado: recusar)"
"$BIN" instalar mangohud; R10=$?; echo "rc=$R10"
echo; echo "## 11) registro impossível: as demais ações  (esperado: todas recusadas com código 1; nenhuma chamada além das leituras do CUPS)"
R11=""; for a in "firmware" "trim" "apt-limpar" "dns-limpar" "tmp-limpar" "impressao-destravar" "swappiness 10" "trim-semanal" "perfil-desempenho"; do
  DP_FILA_PARADA=1 "$BIN" $a; c=$?; R11="$R11 $c"; echo "   $a → rc=$c"
done
echo "lote com duas ações válidas, sem registro  (esperado: código 1; nenhuma chamada)"
"$BIN" lote trim+apt-limpar; R11l=$?; echo "   lote trim+apt-limpar → rc=$R11l"
echo "chamadas feitas mesmo sem conseguir registrar:"; cat "$T/chamadas.log"; echo "(fim)"; cp "$T/chamadas.log" "$T/chamadas.10-11.log"
echo "arquivo de sysctl (esperado: não existe):"; ls "$ARQ" 2>&1

echo; echo "## 12) o apt-get real, em simulação (-s, não altera nada), com cada verbo (por que os verbos em português falham):"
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
existe() { [ -e "$1" ] && echo sim || echo não; }
echo; echo "## 13) conferência"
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
confere "passo 7 (limpezas): códigos de saída" "0 0 0" "$R7a $R7b $R7c"
confere "passo 7 (limpezas): chamadas" \
"apt-get clean
resolvectl flush-caches
systemd-tmpfiles --clean" "$(cat "$T/chamadas.7.log")"
confere "passo 8a (sem fila parada): código de saída" 0 "$R8a"
confere "passo 8a (sem fila parada): só a consulta das impressoras, nada é alterado" \
"lpstat -p" "$(cat "$T/chamadas.8a.log")"
confere "passo 8b (fila parada): código de saída" 0 "$R8b"
confere "passo 8b (fila parada): cancela o trabalho preso e religa a fila parada" \
"lpstat -p
lpstat -W not-completed -o
cancel EPSON_L3250-12
cupsenable EPSON_L3250" "$(cat "$T/chamadas.8b.log")"
confere "passo 8c (CUPS fora do ar): recusado" 1 "$R8c"
confere "passo 8c (CUPS fora do ar): para na primeira consulta" "lpstat -p" "$(cat "$T/chamadas.8c.log")"
confere "passo 9a (valor definido no sysctl.conf): recusado" 1 "$R9a"
confere "passo 9b (sysctl falha): código repassado" 255 "$R9b"
confere "passo 9b (sysctl falha): só a chamada do sysctl" "sysctl -q -p $ARQ" "$(cat "$T/chamadas.9b.log")"
confere "passo 9b (sysctl falha): arquivo não fica" "não" "$(existe "$ARQ")"
confere "passo 9b (sysctl falha): swappiness não fica no registro" "0" \
  "$(grep -c '"acao": "swappiness"' "$T/registro.9b.json")"
confere "passo 9c (swappiness): código de saída" 0 "$R9c"
confere "passo 9c (swappiness): chamada" "sysctl -q -p $ARQ" "$(cat "$T/chamadas.9c.log")"
confere "passo 9c (swappiness): última linha do arquivo" "vm.swappiness = 10" "$(tail -n 1 "$T/arquivo.9.conf")"
confere "passo 9c (swappiness): uma única linha além dos comentários" "1" "$(grep -vc '^#' "$T/arquivo.9.conf")"
confere "passo 9c (swappiness): valor aplicado" 10 "$VALOR9"
confere "passo 9c (swappiness): valor anterior (60) no registro" "1" "$(grep -c '"valor_anterior": 60' "$T/registro.9.json")"
confere "passo 9d (já em 10): código de saída" 0 "$R9d"
confere "passo 9e (valor inválido): recusado" 2 "$R9e"
confere "passo 9f (desfazer): código de saída" 0 "$R9f"
confere "passo 9f (desfazer): chamada" "sysctl -q -w vm.swappiness=60" "$(cat "$T/chamadas.9f.log")"
confere "passo 9f (desfazer): arquivo removido" "não" "$(existe "$ARQ")"
confere "passo 9f (desfazer): valor devolvido" 60 "$VALOR9F"
confere "passo 9f (desfazer): registro zerado (o desfazer limpa também o histórico das limpezas)" "[]" "$(vazio "$T/registro.9f.json")"
confere "passo 9g (TRIM semanal desligado): código de saída" 0 "$R9g"
confere "passo 9g (TRIM semanal desligado): consulta e liga" \
"systemctl is-enabled fstrim.timer
systemctl enable --now fstrim.timer" "$(cat "$T/chamadas.9g.log")"
confere "passo 9g (TRIM semanal desligado): uma entrada no registro" 1 \
  "$(grep -c '"acao": "trim-semanal"' "$T/registro.9g.json")"
confere "passo 9g (TRIM semanal desligado): a entrada guarda 'desligado'" 1 "$(grep -c 'desligado' "$T/registro.9g.json")"
confere "passo 9h (já ligado): código de saída" 0 "$R9h"
confere "passo 9h (já ligado): só as consultas" \
"systemctl is-enabled fstrim.timer
systemctl is-active fstrim.timer" "$(cat "$T/chamadas.9h.log")"
confere "passo 9h (já ligado): registro não muda" "$(vazio "$T/registro.9g.json")" "$(vazio "$T/registro.9h.json")"
confere "passo 9i (ligado mas parado): código de saída" 0 "$R9i"
confere "passo 9i (ligado mas parado): as duas consultas e só iniciar o timer (não liga de novo)" \
"systemctl is-enabled fstrim.timer
systemctl is-active fstrim.timer
systemctl start fstrim.timer" "$(cat "$T/chamadas.9i.log")"
confere "passo 9i (ligado mas parado): registro não muda (nada a desfazer)" "$(vazio "$T/registro.9h.json")" "$(vazio "$T/registro.9i.json")"
confere "passo 9j (perfil): código de saída" 0 "$R9j"
confere "passo 9j (perfil): lê o perfil atual e troca" \
"powerprofilesctl get
powerprofilesctl set performance" "$(cat "$T/chamadas.9j.log")"
confere "passo 9j (perfil): perfil agora" performance "$PERFIL9J"
confere "passo 9j (perfil): uma entrada no registro" 1 "$(grep -c '"acao": "perfil-desempenho"' "$T/registro.9j.json")"
confere "passo 9j (perfil): o perfil de antes (balanced) no registro" 1 "$(grep -c 'balanced' "$T/registro.9j.json")"
confere "passo 9k (já em desempenho): código de saída" 0 "$R9k"
confere "passo 9k (já em desempenho): só a leitura" "powerprofilesctl get" "$(cat "$T/chamadas.9k.log")"
confere "passo 9l (lote): código de saída" 0 "$R9l"
confere "passo 9l (lote): as duas ações, na ordem dada" \
"sysctl -q -p $ARQ
apt-get clean" "$(cat "$T/chamadas.9l.log")"
confere "passo 9l (lote): swappiness aplicado" 10 "$VALOR9L"
confere "passo 9m (lote fora da lista): recusado, nada roda" "2 2" "$R9m $R9m2"
confere "passo 9m (lote fora da lista): nenhuma chamada" "" "$(cat "$T/chamadas.9m.log")"
confere "passo 9n (desfazer só do perfil): código de saída" 0 "$R9n"
confere "passo 9n (desfazer só do perfil): devolve o perfil de antes" "powerprofilesctl set balanced" "$(cat "$T/chamadas.9n.log")"
confere "passo 9n (desfazer só do perfil): perfil agora" balanced "$PERFIL9N"
confere "passo 9n (desfazer só do perfil): a entrada do perfil sai do registro" 0 "$(grep -c '"acao": "perfil-desempenho"' "$T/registro.9n.json")"
confere "passo 9n (desfazer só do perfil): o TRIM semanal continua no registro" 1 \
  "$(grep -c '"acao": "trim-semanal"' "$T/registro.9n.json")"
confere "passo 9n (desfazer só do perfil): swappiness continua no registro" 1 "$(grep -c '"acao": "swappiness"' "$T/registro.9n.json")"
confere "passo 9o (desfazer do TRIM semanal e do swappiness): código de saída" 0 "$R9o"
confere "passo 9o (desfazer do TRIM semanal e do swappiness): na ordem inversa" \
"sysctl -q -w vm.swappiness=60
systemctl disable --now fstrim.timer" "$(cat "$T/chamadas.9o.log")"
confere "passo 9o (desfazer do TRIM semanal e do swappiness): valor devolvido" 60 "$VALOR9O"
confere "passo 9o (desfazer do TRIM semanal e do swappiness): arquivo removido" "não" "$(existe "$ARQ")"
confere "passo 9o (desfazer do TRIM semanal e do swappiness): timer desligado de novo" "1 disabled" "$(cat "$SISTEMA/fstrim-ligado")"
confere "passo 9p (desfazer de ação sem reverso): recusado" 2 "$R9p"
confere "passo 9p (desfazer de ação sem reverso): nenhuma chamada" "" "$(cat "$T/chamadas.9p.log")"
confere "passo 10 (sem registro, instalar): recusado" 1 "$R10"
confere "passo 11 (sem registro): todas as ações recusadas com código 1" " 1 1 1 1 1 1 1 1 1" "$R11"
confere "passo 11 (sem registro): lote recusado" 1 "$R11l"
confere "passos 10 e 11: sem registro nenhuma chamada além das leituras do CUPS, do timer e do perfil" \
"lpstat -p
lpstat -W not-completed -o
systemctl is-enabled fstrim.timer
powerprofilesctl get" "$(cat "$T/chamadas.10-11.log")"
confere "passo 11 (sem registro): arquivo de swappiness não é gravado" "não" "$(existe "$ARQ")"
confere "fonte testado = original, salvo os caminhos do sistema" "" \
  "$(diff <(grep -v '^const ' "$ORIG") <(grep -v '^const ' "$T/src/main.rs"))"
echo
if [ "$falhas" -eq 0 ]; then echo "CONFERÊNCIA OK: todos os passos bateram com o esperado"
else echo "CONFERÊNCIA COM $falhas FALHA(S)"; exit 1; fi
