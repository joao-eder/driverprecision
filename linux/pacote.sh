#!/usr/bin/env bash
# Monta o .deb do DriverPrecision Linux sem ferramentas de build Debian (só dpkg-deb).
# Uso (na raiz do repositório): linux/pacote.sh [caminho-do-binário] — o binário já tem que estar
# compilado em release; o caminho dado é relativo à raiz. O workspace do Cargo (Cargo.toml, crates/)
# está na raiz; o `target/` também. A versão vem do Cargo.toml (cargo metadata, pacote
# `driverprecision`), então nunca diverge do código.
set -euo pipefail
cd "$(dirname "$0")/.."
RAIZ="$(pwd)"
BINARIO="${1:-$RAIZ/target/release/driverprecision}"
[ -x "$BINARIO" ] || { echo "binário não encontrado: $BINARIO (rode cargo build --release antes)" >&2; exit 1; }

VERSAO=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(next((p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "driverprecision"), ""))')
[ -n "$VERSAO" ] || { echo "versão do pacote driverprecision não achada no cargo metadata" >&2; exit 1; }
ESTAGIO=$(mktemp -d)
trap 'rm -rf "$ESTAGIO"' EXIT

# ---------------------------------------------------------------- árvore do pacote
install -Dm755 "$BINARIO" "$ESTAGIO/usr/bin/driverprecision"
install -Dm755 "$RAIZ/target/release/driverprecision-priv" "$ESTAGIO/usr/bin/driverprecision-priv"
install -Dm644 linux/pacote/driverprecision.desktop "$ESTAGIO/usr/share/applications/driverprecision.desktop"
install -Dm644 linux/pacote/com.driverprecision.policy "$ESTAGIO/usr/share/polkit-1/actions/com.driverprecision.policy"
install -Dm644 assets/logo_44.png "$ESTAGIO/usr/share/icons/hicolor/64x64/apps/driverprecision.png"
install -Dm644 assets/logo.png "$ESTAGIO/usr/share/icons/hicolor/256x256/apps/driverprecision.png"
install -Dm644 README.md "$ESTAGIO/usr/share/doc/driverprecision/README.md"
install -Dm644 LICENSE "$ESTAGIO/usr/share/doc/driverprecision/copyright"

# ---------------------------------------------------------------- DEBIAN/control
mkdir "$ESTAGIO/DEBIAN"
cat > "$ESTAGIO/DEBIAN/control" <<CABECA
Package: driverprecision
Version: $VERSAO-1
Section: utils
Priority: optional
Architecture: amd64
Maintainer: joao-eder <joao70eder@gmail.com>
Depends: libc6 (>= 2.39), libgcc-s1, libx11-6, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libfontconfig1, polkitd, procps
Suggests: udisks2, smartmontools, fwupd, ubuntu-drivers-common, cups-daemon, cups-client
Homepage: https://github.com/joao-eder/driverprecision
Description: DriverPrecision — Seu PC em dia (Linux)
 Saúde do PC, drivers e firmware (LVFS), componentes de jogos e otimização
 em uma olhada só, com a mesma interface do app do Windows. A verificação é
 somente leitura; as ações (instalar pacotes, atualizar firmware, ajustar o
 swappiness, TRIM, limpezas) passam pelo driverprecision-priv via pkexec, com
 registro para desfazer.
CABECA

# ---------------------------------------------------------------- DEBIAN/conffiles? não há. md5sums:
cd "$ESTAGIO"
find . -type f ! -path "./DEBIAN/*" -exec md5sum {} + | sed 's|\./||' > DEBIAN/md5sums
chmod 644 DEBIAN/md5sums DEBIAN/control

SAIDA="$(cd "$RAIZ" && mkdir -p target/debian && cd target/debian && pwd)"
dpkg-deb --build --root-owner-group "$ESTAGIO" "$SAIDA/driverprecision_${VERSAO}-1_amd64.deb"
echo "ok: $SAIDA/driverprecision_${VERSAO}-1_amd64.deb"
