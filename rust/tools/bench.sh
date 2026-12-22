#!/usr/bin/env bash
# Mide RSS, CPU y hilos de un proceso durante N segundos.
#   bash tools/bench.sh --pid <pid> [--seconds 60]
#   bash tools/bench.sh <binario> [args...] [--seconds 60]
set -euo pipefail

secs=10
modo=lanzar
pid=""

if [[ "${1:-}" == "--pid" ]]; then
    modo=adjunto
    pid="${2:?falta el pid}"
    shift 2
fi

while [[ $# -gt 0 ]]; do
    case "$1" in
        --seconds) secs="$2"; shift 2 ;;
        *) break ;;
    esac
done

if [[ "$modo" == "lanzar" ]]; then
    [[ $# -gt 0 ]] || { echo "Uso: $0 --pid <pid> | <binario> [--seconds N]" >&2; exit 2; }
    ISLA_NO_WELCOME=1 "$@" >/dev/null 2>&1 &
    pid=$!
    sleep 3
fi

stat_ticks() { awk '{print $14+$15}' "/proc/$pid/stat"; }
stat_rss() { awk '{print $24}' "/proc/$pid/stat"; }

t0=$(stat_ticks)
paginas=$(stat_rss)
hilos=$(awk '/^Threads:/{print $2}' "/proc/$pid/status")
sleep "$secs"
t1=$(stat_ticks)

awk -v t0="$t0" -v t1="$t1" -v pag="$paginas" -v h="$hilos" -v s="$secs" -v pid="$pid" \
    'BEGIN { printf "pid=%s  RSS=%.1f MB  CPU=%.2f%% (%ss)  hilos=%s\n", pid, pag*4/1024, (t1-t0)/100/s*100, s, h }'

if [[ "$modo" == "lanzar" ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
fi
