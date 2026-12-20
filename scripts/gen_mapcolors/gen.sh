#!/bin/bash
# Generates mc-client/src/gen_mapcolors.rs by running the original forgeBin 1.8.9 code (map colors).
# Uso: scripts/gen_mapcolors/gen.sh
set -e
cd "$(dirname "$0")"
FB=$(ls ~/.gradle/caches/minecraft/net/minecraftforge/forge/1.8.9-*/stable/*/forgeBin-1.8.9-*.jar | head -1)
LIBS=$(find ~/.local/share/PrismLauncher/libraries -name '*.jar' | grep -vE 'minecraft-1.8.9-client|forge-1.8.9|natives' | tr '\n' ':')
CP="$FB:$LIBS"
OUT=$(mktemp -d)
trap "rm -rf $OUT" EXIT
javac -proc:none -nowarn -XDignore.symbol.file -cp "$CP" -d "$OUT" GenMapColors.java 2>&1 | grep -v "^Note:" || true
java -cp "$OUT:$CP" GenMapColors ../../mc-client/src/gen_mapcolors.rs
