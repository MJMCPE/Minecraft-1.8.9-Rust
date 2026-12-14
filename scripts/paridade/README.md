🇧🇷 Leia em português: [README.pt-BR.md](README.pt-BR.md)

# Visual parity: mine-rs vs vanilla Minecraft 1.8.9

A harness that takes matching screenshots of the vanilla Java 1.8.9 client and of mine-rs, in the same pose,
on the same local server, and joins the two side by side. Use it to find visual differences.

## What gets started

- **Server:** official `minecraft_server.1.8.9.jar` in `~/mine-rs-servidor-teste` (or `PARIDADE_SERVIDOR`)
  (offline, 127.0.0.1:25577, `level-seed=1`, no natural mobs, `doDaylightCycle` off).
  The console receives commands through a FIFO (`server.stdin`).
- **Java client:** vanilla `minecraft-1.8.9-client.jar` from PrismLauncher, class
  `net.minecraft.client.main.Main`, no mods, on display `:124`. Game directory `/tmp/paridade-java`.
- **mine-rs:** `target/release/mc-client`, on display `:125`, `--offline`, name `Teste2`.
  Configuration in `/tmp/paridade-rs` (`MINE_RS_CONFIG`).
- Both use the same `options.txt`: render distance 8, GUI scale 2, fancy graphics,
  no resource packs, en_US language, FOV 70.
- Players: Java = `Teste`, mine-rs = `Teste2`.

Only 127.0.0.1 and only displays `:124` and `:125`. Never `:0`. No Microsoft account is used.

## Prerequisites

- Java 8 from PrismLauncher (`~/.local/share/PrismLauncher/java/jre-legacy`), the 1.8.9 jar and
  libraries in `~/.local/share/PrismLauncher/libraries`.
- `Xvfb`, `xdotool`, `xwd`, `ffmpeg`, `python3`, `timeout`.
- mine-rs build: `cargo build --release -p mc-client`.

## How to run

```sh
scripts/paridade/paridade.sh tudo                    # server + world + clients + all scenes
scripts/paridade/paridade.sh cenas 05_blocos 08_f3   # only some scenes
scripts/paridade/paridade.sh parar                   # stops clients and server
```

Other commands: `servidor`, `preparar` (rebuilds the test world), `clientes`, `spawn`.
Useful variables: `PARIDADE_SERVIDOR`, `PARIDADE_RS_BIN`, `PARIDADE_SAIDA`, `PARIDADE_ESPERA`.

Outputs:
- `~/mine-rs-prints/paridade/NN_nome.png` (or `PARIDADE_SAIDA`): Java on the left, mine-rs on the right.
- `/tmp/paridade-logs/brutas/`: the two screenshots, separate.
- `/tmp/paridade-logs/`: server and client logs.

## How each scene works

Each scene lives in `cenas.sh` as `cena_NN_nome`, with the pose `x y z yaw pitch` (the same for both),
console commands (time, weather, entities), keys to press and keys to undo them.
`SPAWN` becomes the entry point read from the server log.

To keep the two players off each other's screens, without touching the chunks:
1. both go to spectator mode, 40 blocks above the pose (`PARQUE_CENA`);
2. it waits `PARIDADE_ESPERA` seconds for the chunks to load;
3. each client descends to the pose, waits 3 s, presses the keys, takes the screenshot and returns to the park.

For Java, when focusing the window, the harness moves the mouse to the center before the screenshot.
Without that, 1.8.9 may open the pause menu (focus loss).

## Known limitations

- **mine-rs bug:** when teleporting to chunks that are not loaded yet, the client may abort
  with `fs_overlay ... expects a BindGroup` (crosshair drawn without bind group 0). The harness avoids
  this with the park above the pose. The fix is being made on master.
- Items spin and bob according to the item's age; mobs and fire animate. Frame differences in these
  elements are not render differences.
- F3 shows FPS, memory and frame time: always different.
