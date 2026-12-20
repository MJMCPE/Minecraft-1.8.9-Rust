#!/usr/bin/env bash
# bench.sh BINARY [label]: mine-rs FPS on the real GPU, without showing on screen.
#
# Starts the parity local server (view-distance 10, like minigame servers), opens the client
# in an Xvfb only for the window and events, with MINE_RS_FORA_DA_TELA=1 (draws on the high-performance GPU
# into an off-screen texture, without presenting) and MINE_RS_STATS=1. Each scene is a fixed position, flying in
# creative; the client rejoins already there, waits for the chunks and averages the frames/s.
# Output: one line per scene and the log in $LOGS/bench-<label>.log. Never uses display :0.
set -euo pipefail
export LC_ALL=C  # awk with a decimal point
DIR=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$DIR/../.." && pwd)
P="$REPO/scripts/paridade/paridade.sh"
BIN=$(readlink -f "$1"); ROT=${2:-$(basename "$BIN")}
DISPLAY_BENCH=${BENCH_DISPLAY:-:141}
ESPERA=${BENCH_ESPERA:-40}   # s to load and build the chunks of each scene
MEDE=${BENCH_MEDE:-30}       # s of measurement per scene
LOGS=/tmp/paridade-logs; mkdir -p "$LOGS"
SERVIDOR=${PARIDADE_SERVIDOR:-$HOME/mine-rs-servidor-teste}
NOME=Bench
# Scenes: x y z yaw pitch (seed 1 world). Open horizon, looking down at the terrain, and a high view.
CENAS=("horizonte 200 90 200 45 0" "terreno 200 80 200 135 30" "alto 0 140 0 -45 15")

[[ "$DISPLAY_BENCH" == ":0" ]] && { echo "não uso o display :0"; exit 1; }
PARIDADE_VD=10 "$P" servidor >/dev/null 2>&1
cmd() { timeout 5 bash -c 'printf "%s\n" "$1" > "$2"' _ "$1" "$SERVIDOR/server.stdin"; }
conta() { grep -c "$NOME $1 the game" "$LOGS/servidor.log" || true; }
n=${DISPLAY_BENCH#:}
# Outside the script's tree (subshell): a child Xvfb would hold up the end of the script.
[[ -S /tmp/.X11-unix/X$n ]] || (setsid nohup Xvfb "$DISPLAY_BENCH" -screen 0 1600x900x24 -nolisten tcp -noreset >/dev/null 2>&1 </dev/null &)
# Waits for Xvfb to accept connections; with the PC loaded it takes longer than a few seconds.
for _ in $(seq 30); do DISPLAY=$DISPLAY_BENCH xdpyinfo >/dev/null 2>&1 && break; sleep 1; done
DISPLAY=$DISPLAY_BENCH xdpyinfo >/dev/null 2>&1 || { echo "Xvfb $DISPLAY_BENCH não respondeu"; exit 1; }
CFG=$(mktemp -d /tmp/bench-cfg.XXXX); cp -r /tmp/mrs-cfg/. "$CFG/"
LOG="$LOGS/bench-$ROT.log"; : > "$LOG"
CP=
trap 'kill $CP 2>/dev/null; rm -rf "$CFG"' EXIT

entrar() {
  local j0; j0=$(conta joined)
  DISPLAY=$DISPLAY_BENCH MINE_RS_CONFIG=$CFG MINE_RS_FORA_DA_TELA=1 MINE_RS_STATS=1 \
    "$BIN" 127.0.0.1:25577 --offline --name $NOME >>"$LOG" 2>&1 &
  CP=$!
  for _ in $(seq 60); do (( $(conta joined) > j0 )) && break; kill -0 $CP 2>/dev/null || break; sleep 1; done
  kill -0 $CP 2>/dev/null && (( $(conta joined) > j0 )) || { echo "o cliente não entrou:"; tail -3 "$LOG"; exit 1; }
}
sair() {
  local l0; l0=$(conta left)
  kill $CP 2>/dev/null
  for _ in $(seq 50); do kill -0 $CP 2>/dev/null || break; sleep 0.2; done
  for _ in $(seq 20); do (( $(conta left) > l0 )) && break; sleep 0.5; done
}

entrar
grep -m1 "GPU:" "$LOG" || true
for c in "${CENAS[@]}"; do
  read -r nome x y z yaw pitch <<<"$c"
  [[ -n ${BENCH_SO:-} && $nome != "$BENCH_SO" ]] && continue  # BENCH_SO=scene measures only one
  # The vanilla 1.8 server does not send the destination's chunks after a long /tp (the Java client ends up
  # in the void the same way): /tp only stores the position, and the client rejoins already there.
  # Spectator and back to creative leaves flight on, and flight is saved with the player.
  cmd "gamemode 3 $NOME"; sleep 1; cmd "gamemode 1 $NOME"; sleep 1
  cmd "tp $NOME $x $y $z $yaw $pitch"; sleep 2
  sair
  entrar
  sleep "$ESPERA"
  kill -0 $CP 2>/dev/null || { echo "o cliente morreu:"; tail -3 "$LOG"; exit 1; }
  ini=$(wc -l <"$LOG")
  sleep "$MEDE"
  # Only the [stats] lines (the [prof] ones also mention frames/s). mawk has no asort: min/max by hand.
  tail -n +"$((ini + 1))" "$LOG" | grep '^\[stats\]' | grep -o '[0-9.]* quadros/s' | awk -v n="$nome" -v r="$ROT" \
    'NR==1 {lo=$1; hi=$1} {s+=$1; if ($1<lo) lo=$1; if ($1>hi) hi=$1} END {if (NR==0) {print r, n, "sem amostras"; exit}; printf "%s %-10s média %.0f  mín %.0f  máx %.0f  (%d amostras)\n", r, n, s/NR, lo, hi, NR}' || true
  # A scene is valid only with the world loaded: columns and sections drawn, and the average profile of the measurement.
  grep '^\[stats\]' "$LOG" | tail -1 | grep -o 'colunas: [0-9]*\|desenhadas: [0-9]*\|jogador: .*' | paste -sd' ' | sed 's/^/    /' || true
  tail -n +"$((ini + 1))" "$LOG" | grep '^\[prof\]' | sed 's/.*ms\/quadro: //' | awk \
    '{for (i=1; i<NF; i+=2) {s[$i]+=$(i+1); if (NR==1) o[++k]=$i}} END {if (NR) {printf "   "; for (j=1; j<=k; j++) printf " %s %.2f", o[j], s[o[j]]/NR; print ""}}' || true
done
