#!/bin/bash
# Generates mc-world/src/gen_shapes.rs and gen_variants.txt by running the original code (forgeBin 1.8.9, MCP names).
# Needs the ForgeGradle jar in the gradle cache and the Prism libraries.
set -e
cd "$(dirname "$0")"
trap "rm -rf logs" EXIT  # the game's log4j creates logs/ here
FB=$(ls ~/.gradle/caches/minecraft/net/minecraftforge/forge/1.8.9-*/stable/*/forgeBin-1.8.9-*.jar | head -1)
LIBS=$(find ~/.local/share/PrismLauncher/libraries -name '*.jar' | grep -vE 'minecraft-1.8.9-client|forge-1.8.9|natives' | tr '\n' ':')
CP="$FB:$LIBS"
OUT=$(mktemp -d)
javac -proc:none -nowarn -XDignore.symbol.file -cp "$CP" -d "$OUT" GenShapes.java 2>&1 | grep -v "^Note:" || true
java -cp "$OUT:$CP" GenShapes ../../mc-world/src/gen_shapes.rs ../../mc-world/src/gen_variants.txt
rm -rf "$OUT"
