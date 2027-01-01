#!/usr/bin/env bash
# Crea dist/isla-dinamica_<versión>_<arquitectura>.deb a partir del binario release ya compilado.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' rust/Cargo.toml | head -1)"
ARCH="$(dpkg --print-architecture)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
PKG="$WORK/debian/isla-dinamica"

install -Dm755 rust/target/release/isla-dinamica "$PKG/usr/bin/isla-dinamica"
install -Dm644 isla-dinamica.desktop "$PKG/usr/share/applications/isla-dinamica.desktop"
install -Dm644 LICENSE "$PKG/usr/share/doc/isla-dinamica/copyright"
# La presencia con cámara lanza el módulo de Python; el resto de la isla no lo usa.
git ls-files 'isla_dinamica/*.py' | while read -r f; do
    install -Dm644 "$f" "$PKG/usr/share/isla-dinamica/$f"
done

printf 'Source: isla-dinamica\n\nPackage: isla-dinamica\nArchitecture: any\n' > "$WORK/debian/control"
DEPENDS="$(cd "$WORK" && dpkg-shlibdeps -O debian/isla-dinamica/usr/bin/isla-dinamica | sed -n 's/^shlibs:Depends=//p')"
[[ -n "$DEPENDS" ]] || { echo "No se pudieron calcular las dependencias." >&2; exit 1; }

mkdir -p "$PKG/DEBIAN" dist
cat > "$PKG/DEBIAN/control" <<CONTROL
Package: isla-dinamica
Version: $VERSION
Architecture: $ARCH
Maintainer: Luis Pichón <209288003+BitBro404@users.noreply.github.com>
Installed-Size: $(du -sk "$PKG/usr" | cut -f1)
Depends: $DEPENDS
Recommends: network-manager, pulseaudio-utils, wireplumber, wl-clipboard
Suggests: gh, git, python3-opencv, opencv-data, swayidle, python3-gi-cairo, gir1.2-gtk-3.0
Section: utils
Priority: optional
Homepage: https://github.com/BitBro404/dinamic-island
Description: píldora tipo Dynamic Island para escritorios Linux
 Muestra música, avisos, red, descargas, servidores, GitHub y agentes de IA
 en una píldora en el borde de la pantalla. Funciona en Wayland y X11.
CONTROL

OUT="dist/isla-dinamica_${VERSION}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "$PKG" "$OUT"
