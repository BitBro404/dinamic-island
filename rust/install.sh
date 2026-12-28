#!/usr/bin/env bash
# Instala el binario Rust de la isla en ~/.local/bin y lo reinicia.
#   install.sh             compila, instala de forma atómica y reinicia
#   install.sh --deps      calcula paquetes según distro/escritorio y pide confirmación
#   install.sh --help      ayuda
set -euo pipefail
cd "$(dirname "$0")"

BIN="$HOME/.local/bin/isla-dinamica"
AUTOSTART="$HOME/.config/autostart/isla-dinamica.desktop"
RUST_BIN="$PWD/target/release/isla-dinamica"
CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
CLI=()
RESTART=1

usage() {
    cat <<'USO'
Uso: ./install.sh [opción]

  (sin opciones)     Compila en release, instala el ELF Rust y reinicia la isla
  --deps             Muestra los paquetes que faltan y, si confirmas, los instala
  --gnome-extension  Instala la extensión provisional de GNOME (pregunta antes)
  --no-restart       Instala sin reiniciar la isla que esté corriendo
  --help             Muestra esta ayuda

El lanzador es un único binario; acepta `isla-dinamica --doctor` y los subcomandos
`--deps-plan`, `--deps-command`, `--autostart` y `--hint` usados por este instalador.
USO
}

build() {
    "$CARGO" build --release
    CLI=("$RUST_BIN")
}

case "${1:-}" in
    --help|-h)
        usage
        exit 0
        ;;
    --deps)
        build
        "${CLI[@]}" --deps-plan
        if [[ ! -t 0 ]]; then
            echo "La instalación de paquetes necesita una terminal interactiva." >&2
            exit 1
        fi
        read -r -p "¿Instalar estos paquetes? [s/N] " answer
        if [[ ! "$answer" =~ ^[sS]([iI])?$ ]]; then
            echo "No se ha instalado nada."
            exit 0
        fi
        mapfile -t CMD < <("${CLI[@]}" --deps-command)
        "${CMD[@]}"
        echo "Dependencias instaladas."
        exit 0
        ;;
    --gnome-extension)
        bash tools/install_gnome_extension.sh
        exit 0
        ;;
    --no-restart)
        RESTART=0
        ;;
    "")
        ;;
    *)
        echo "Opción desconocida: $1" >&2
        usage >&2
        exit 1
        ;;
esac

build
mkdir -p "$(dirname "$BIN")" "$(dirname "$AUTOSTART")"

# Copia atómica: el lanzador instalado pasa a ser el ELF de Rust, sin envoltorio Python.
cp "$RUST_BIN" "$BIN.new"
chmod 0755 "$BIN.new"
mv -f "$BIN.new" "$BIN"

"${CLI[@]}" --autostart > "$AUTOSTART.new"
mv -f "$AUTOSTART.new" "$AUTOSTART"

if hint="$("${CLI[@]}" --hint)"; [[ -n "$hint" ]]; then
    echo "Este compositor no tiene autoarranque estándar. Añade a su configuración:"
    echo "    $hint"
fi

if [[ "$RESTART" == 1 ]]; then
    # Reinicio controlado: mata el lanzador Python anterior y el ELF previo, nunca este script.
    for pid in $(pgrep -f 'python3 .*isla-dinamica' || true) $(pgrep -f "^$BIN" || true); do
        [[ "$pid" == "$$" ]] && continue
        kill "$pid" 2>/dev/null || true
    done
    sleep 0.8
    ISLA_NO_WELCOME=1 setsid "$BIN" >/dev/null 2>&1 < /dev/null &
fi

echo "Isla instalada en $BIN (ELF Rust)."
