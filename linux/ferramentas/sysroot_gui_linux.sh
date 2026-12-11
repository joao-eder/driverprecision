#!/usr/bin/env bash
# Sysroot provisório com as libs de desenvolvimento da janela (X11/Wayland/fontconfig),
# SEM instalar nada no sistema. Serve para compilar e abrir a janela do DriverPrecision
# Linux (feature `gui`) numa máquina em que não se quer rodar `apt install`.
#
# Uso (na raiz do repositório, onde está o Cargo.toml):
#   bash linux/ferramentas/sysroot_gui_linux.sh [pasta-do-sysroot]   (padrão: /tmp/driverprecision-sysroot)
#   source /tmp/driverprecision-sysroot/env.sh
#   cargo build && timeout 9 ./target/debug/driverprecision     # rc=124 = a janela abriu
#
# Como funciona: baixa os .deb das dependências (apt-get download, não instala nada e não
# pede root) e extrai com `dpkg -x` para a pasta do sysroot. O env.sh aponta o pkg-config,
# o linker e o carregador dinâmico para lá.
#
# A pasta padrão fica em /tmp e se perde ao reiniciar: rode o script de novo (os .deb já
# baixados numa pasta que ainda exista são reaproveitados).
set -euo pipefail

BASE="${1:-/tmp/driverprecision-sysroot}"
mkdir -p "$BASE/debs"
cd "$BASE/debs"

pkgs=$(apt-cache depends --recurse --no-recommends --no-suggests --no-conflicts --no-breaks \
  --no-replaces --no-enhances \
  pkg-config libx11-dev libxcb1-dev libxkbcommon-dev libwayland-dev libxkbcommon-x11-dev \
  libfontconfig1-dev 2>/dev/null | grep "^\w" | awk '{print $1}' | sort -u | grep -v ":")

echo "pacotes na lista: $(echo "$pkgs" | wc -w)"
falhou=""
for p in $pkgs; do
  ls "${p}_"*.deb >/dev/null 2>&1 && continue   # já baixado numa execução anterior
  apt-get download "$p" >/dev/null 2>&1 || falhou="$falhou $p"
done
echo "baixados: $(ls *.deb | wc -l)"
[ -z "$falhou" ] || echo "não baixados:$falhou"

for f in *.deb; do
  dpkg -x "$f" "$BASE"
done

cat > "$BASE/env.sh" <<EOF
# Sysroot provisório com as libs de desenvolvimento do X11/Wayland (sem instalar nada no sistema).
export DP_SYSROOT="$BASE"
export PKG_CONFIG="\$DP_SYSROOT/usr/bin/pkg-config"
export PKG_CONFIG_LIBDIR="\$DP_SYSROOT/usr/lib/x86_64-linux-gnu/pkgconfig:\$DP_SYSROOT/usr/share/pkgconfig"
export PKG_CONFIG_SYSROOT_DIR="\$DP_SYSROOT"
export PKG_CONFIG_ALLOW_SYSTEM_CFLAGS=1
export LD_LIBRARY_PATH="\$DP_SYSROOT/usr/lib/x86_64-linux-gnu\${LD_LIBRARY_PATH:+:\$LD_LIBRARY_PATH}"
export RUSTFLAGS="-L \$DP_SYSROOT/usr/lib/x86_64-linux-gnu"
EOF

# o pkgconf do sysroot só carrega a libpkgconf dele com o LD_LIBRARY_PATH do env.sh
(
  # shellcheck disable=SC1091
  source "$BASE/env.sh"
  "$PKG_CONFIG" --modversion x11 xcb xkbcommon wayland-client fontconfig | tr '\n' ' '
  echo
)
du -sh "$BASE" | cut -f1
echo "agora: source $BASE/env.sh"
