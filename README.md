🇧🇷 Leia em português: [README.pt-BR.md](README.pt-BR.md)

<div align="center">

<img src="docs/logo.png" alt="Minecraft 1.8.9 Rust logo: a voxel crafting table" width="160">

# Minecraft 1.8.9 Rust

**A Minecraft Java 1.8.9 client rewritten from scratch in Rust.**
Play on 1.8 servers with the same vanilla game, using a fraction of the memory.

### ⬇️ Baixar e jogar (sem compilar nada)

<a href="https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases/latest/download/Minecraft-1.8.9-Rust-Instalador.exe"><img src="https://img.shields.io/badge/%E2%AC%87%20Baixar%20pro%20PC-Windows-0078D6?style=for-the-badge&logo=windows&logoColor=white" alt="Baixar pro PC (Windows)" width="364"></a>
<a href="https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases/download/android-v0.1.7-toque.4/minecraft-1.8.9-rust-arm64.apk"><img src="https://img.shields.io/badge/%E2%AC%87%20Baixar%20APK-Android-3DDC84?style=for-the-badge&logo=android&logoColor=white" alt="Baixar APK Android" width="348"></a>
<br>
<a href="https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases/download/mods-v0.1.7/Minecraft-1.8.9-Rust-Mods-Instalador.exe"><img src="https://img.shields.io/badge/Vers%C3%A3o%20com%20mods-Windows-8957E5?style=for-the-badge&logo=windows&logoColor=white" alt="Baixar versão com mods (Windows)" width="380"></a>
<a href="https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases/download/mods-android-v0.1.7-toque.4/minecraft-1.8.9-rust-mods-arm64.apk"><img src="https://img.shields.io/badge/Vers%C3%A3o%20com%20mods-Android-8957E5?style=for-the-badge&logo=android&logoColor=white" alt="Baixar versão com mods (Android)" width="370"></a>
<a href="https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases"><img src="https://img.shields.io/badge/Todas%20as%20vers%C3%B5es-Releases-555555?style=for-the-badge&logo=github&logoColor=white" alt="Todas as versões (Releases)" width="408"></a>

</div>

*Download the ready-to-play builds above: Windows installer, Android APK (experimental) and the Windows build with mods. Linux has no prebuilt binary yet, see [Installation](#installation).*

**Como instalar no PC (Windows):**
1. Clique em **Baixar pro PC** e abra o arquivo baixado (se o Windows avisar "O Windows protegeu o computador", clique em **Mais informações → Executar assim mesmo**).
2. Abra o atalho **Minecraft 1.8.9 Rust** na Área de Trabalho. Na primeira vez ele baixa os arquivos do jogo (alguns minutos, só uma vez).

**Android (experimental):** baixe o APK no celular, toque nele e permita "instalar apps desconhecidos" (Android 8.0+, arm64). Joga só com o dedo: arraste no canto esquerdo para andar, arraste à direita para olhar, toque para colocar e segure para quebrar; os outros botões ficam na tela. Quem já tem a versão com toque instala por cima; quem tem uma versão Android mais antiga (sem toque) precisa desinstalá-la antes. Por enquanto foi testado só no emulador do Android, ainda não em celular de verdade.

**Linux:** ainda não há versão pronta; siga a [Instalação](#installation) (precisa compilar).

<div align="center">

![Rust](https://img.shields.io/badge/Rust-2021-f97316?logo=rust&logoColor=white)
![Protocol](https://img.shields.io/badge/protocol-47%20(1.8.x)-3fb950)
![Graphics](https://img.shields.io/badge/graphics-wgpu%20%2F%20Vulkan-8957e5)
![RAM](https://img.shields.io/badge/RAM-~150%20MB-1f6feb)
![License](https://img.shields.io/badge/license-GPL--3.0-blue)

<img src="docs/tela-mundo.png" alt="In-game world with mobs, buildings and the player's hand" width="820">

</div>

---

## Table of contents

- [What it is](#what-it-is)
- [Repository layout](#repository-layout)
- [Performance](#performance)
- [Windows](#windows)
- [Android (experimental)](#android-experimental)
- [Installation](#installation)
- [First run](#first-run)
- [Account](#account)
- [OptiFine graphics options](#optifine-graphics-options)
- [How it works](#how-it-works)
- [Code structure](#code-structure)
- [Tests](#tests)
- [License](#license)
- [Legal notice](#legal-notice)

## What it is

The client is a port of the original game: networking, login, world, physics, rendering, HUD, inventories and menus were translated method by method from the Minecraft 1.8.9 code, with the same numbers. The goal is vanilla gameplay behavior with high performance. There are no hacks and no gameplay mods.

| | |
| --- | --- |
| 🌐 **Multiplayer** | protocol 47, compression, encryption, online (Microsoft) or offline login |
| 🧱 **World** | chunks, lighting, smooth-lit meshes, water, lava, weather, sky, clouds, world border |
| 🐄 **Entities** | players with skin and cape, all mobs, items, projectiles, armor stands, holograms |
| 🎒 **Interface** | HUD, chat with components, tab list, scoreboard, inventories, creative, chests, furnaces, enchanting |
| ⚙️ **Options** | the game's `options.txt`, resource packs and the OptiFine graphics options |

<img src="docs/tela-inventario.png" alt="Creative inventory with the potion effects panel" width="640">

## Repository layout

Everything lives in this one repository, all of it open source under the same license:

| Where | What | Downloads |
| --- | --- | --- |
| [`master`](https://github.com/lzofseven/Minecraft-1.8.9-Rust/tree/master) | the vanilla client, **no mods**: Linux and Windows from the same code | releases `vX.Y.Z` (Windows installer) |
| [`mods`](https://github.com/lzofseven/Minecraft-1.8.9-Rust/tree/mods) | the same client **with mods**: HUD mods, mod menu (Right Shift), kill animations, auras, trails, pets, replay recording | releases `mods-vX.Y.Z` (Windows installer) |
| `mc-android/` on `master` | **Android** build (arm64 APK), experimental, with touch controls | releases `android-vX.Y.Z` (APK) |

The `mods` branch is rebuilt on top of `master` from time to time, so it gets every vanilla fix. Neither branch has
fast place, fast break or any other gameplay advantage: the mods are visual, HUD and quality of life only.

## Performance

Measured in the client's own test world (`--test-world`), at 1280x720, on an **integrated** GPU (Intel Iris Xe).

<img src="docs/fps.svg" alt="FPS chart by scenario" width="760">

<img src="docs/ram.svg" alt="Memory usage chart by scenario" width="760">

| Scenario | FPS | Frame time | RAM |
| --- | ---: | ---: | ---: |
| Small world (radius 3) | 1225 | 0.8 ms | 141 MB |
| Large world (radius 12) | 466 | 2.1 ms | 169 MB |
| 200 entities | 418 | 2.4 ms | 143 MB |
| Mass particles | 306 | 3.3 ms | 170 MB |
| Everything combined | 162 | 6.2 ms | 169 MB |

Where the performance comes from:

- **No JVM and no garbage collector:** memory stays stable, with no GC stutter.
- **Indirect-draw terrain:** each block layer is drawn in a single call, with per-section culling.
- **Instanced particles:** one instance per particle, with the quad built in the shader.
- **Parallel tick:** entities and particles update across several threads when there are many, in the same order as the game.
- **Single batch per frame:** entities, text and GUI go to the GPU in one upload.

To measure on your machine:

```bash
MINE_RS_STATS=1 target/release/mc-client --test-world --offline
```

The charts are generated by [`scripts/gen_docs_graficos.py`](scripts/gen_docs_graficos.py); change the numbers and run it again.

## Windows

1. Download the installer: **[Minecraft-1.8.9-Rust-Instalador.exe](https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases/latest/download/Minecraft-1.8.9-Rust-Instalador.exe)**.
2. Double-click it. No administrator rights needed; the game goes to `%LOCALAPPDATA%\Minecraft 1.8.9 Rust`.
3. Open it from the **Minecraft 1.8.9 Rust** shortcut on the Desktop or in the Start menu.

The first time, a black window shows the game files downloading straight from Mojang (a few minutes, only once) and closes by itself. To uninstall, use **Settings → Apps** (or "Add or remove programs").

If Windows shows "Windows protected your PC", click **More info → Run anyway**: the installer does not have a paid digital signature.

**Updating:** there is no auto-update. Close the game and run the newest installer over the old one; it replaces the game and keeps your settings, account and downloads (if the game is still open, the installer asks you to close it). Press **F3** in-game to see the installed version (`Rust: mine-rs 0.1.x`). The Windows and Linux builds come from the same code, so each release carries every fix.

| Folder | Contents |
| --- | --- |
| `%APPDATA%\mine-rs` | `options.txt`, `servers.dat`, account |
| `%LOCALAPPDATA%\mine-rs` | jar, sounds, skin cache and saved terrain |

If you already have Minecraft 1.8.9 in the official launcher (`%APPDATA%\.minecraft`) or in Prism Launcher, the game uses those files and downloads nothing. To build the installer from source (on Linux with `mingw-w64` and `nsis`): `scripts/build-windows.sh`.

## Android (experimental)

`mc-android/` builds the same client as an arm64 APK (Android 8.0+, Vulkan or OpenGL ES 3). It is the desktop game
running in a `NativeActivity`, with **touch controls** (`mc-client/src/touch.rs`): a floating joystick on the left
(push it all the way to sprint), drag on the right to look, tap the world to use/place and hold to break/attack,
buttons for jump, sneak, sprint, attack, use, drop, inventory, chat, camera (F5) and pause, and tap the hotbar to pick
a slot. In menus and the inventory the finger is the mouse (hold in the inventory = right click); the phone keyboard
opens by itself in chat and text fields and the typed text shows at the top. A USB/Bluetooth keyboard and mouse also
work. So far it was tested on the Android emulator only, not yet on a real phone. The first run downloads the game
files from Mojang like on the desktop. On the desktop, `MINE_RS_TOUCH=1` shows the same controls with the mouse acting
as a finger. To build it (Linux, Android SDK + NDK; `ANDROID_ABI=x86_64` builds for the emulator):

```sh
rustup target add aarch64-linux-android
scripts/build-android.sh   # -> target/android/minecraft-1.8.9-rust-arm64.apk
```

## Installation

The client is tested on **Linux**; on Windows, use the [installer](#windows). macOS has not been tested yet.

### 1. Dependencies

You need a graphics card with **Vulkan** and **Rust 1.88** or newer (the minimum version required by the crates in `Cargo.lock`).

```bash
# Debian / Ubuntu
sudo apt install build-essential pkg-config libvulkan1 mesa-vulkan-drivers libxkbcommon-x11-0

# Arch
sudo pacman -S base-devel vulkan-icd-loader libxkbcommon-x11
```

Install Rust with [rustup](https://rustup.rs):

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### 2. Build

```bash
git clone https://github.com/lzofseven/Minecraft-1.8.9-Rust.git
cd Minecraft-1.8.9-Rust
cargo build --release -p mc-client
```

The binary ends up at `target/release/mc-client`. The first build takes a few minutes.

### 3. Install (optional)

```bash
install -Dm755 target/release/mc-client ~/.local/bin/minecraft-rust
```

Then just run `minecraft-rust`.

## First run

```bash
target/release/mc-client                    # opens the menu
target/release/mc-client mc.exemplo.com     # joins a server directly
```

The game **distributes nothing from Mojang**. On first run it looks for the Minecraft 1.8.9 you already have:

1. `~/.minecraft/versions/1.8.9/1.8.9.jar` (official launcher)
2. the Prism Launcher copy
3. if neither exists, it downloads the jar and sounds from Mojang's official servers to `~/.local/share/mine-rs`, checking the SHA-1 of each file

| Folder | Contents |
| --- | --- |
| `~/.config/mine-rs` | `options.txt`, `servers.dat`, account, `optionsof.txt` |
| `~/.local/share/mine-rs` | downloaded jar and assets |

`MINE_RS_CONFIG` changes the configuration folder.

## Account

With no saved account, the game opens the **Account** screen (also available from the "Conta" button on the main menu):

- **Sign in with Microsoft:** the game shows a link and a code. Open the link, enter the code and approve. The account is saved in `~/.config/mine-rs/conta.json`, readable only by your user, and the token renews itself.
- **Play offline:** pick a nick with 3 to 16 letters, digits or `_`.

Nothing to configure: the project's app ("Rust 1.8.9 Client") ships with the game, and its name is what appears on the Microsoft login screen. If you prefer your own Azure app, you can swap in its Client ID with the `MINE_RS_MS_CLIENT_ID` variable or the `~/.config/mine-rs/microsoft-client-id` file.

| Option | What it does |
| --- | --- |
| `--offline --name NICK` | plays offline with that nick |
| `--session auth.json` | uses a launcher session (JSON with `name`, `uuid` and `access_token`) |
| `--jar minecraft-1.8.9.jar` | uses a different game jar |
| `--test-world --offline` | opens the test world, no server |

## OptiFine graphics options

If `~/.config/mine-rs/optionsof.txt` exists (same format as OptiFine), the game reads:

| Option | Value | Effect |
| --- | --- | --- |
| `ofFogType` | `3` | no distance fog |
| `ofSky`, `ofStars`, `ofSunMoon` | `false` | no sky, stars, or sun and moon |
| `ofClouds` | `3` | no clouds |
| `ofRain` | `3` | no rain |
| `ofWeather` | `false` | no rain or thunder |
| `ofDynamicFov` | `false` | FOV does not change with sprinting and bow |
| `ofAnimatedWater`, `ofAnimatedLava` | `2` | static textures |
| `ofAnimatedFire` | `false` | static fire |
| `ofVignette` | `1` ou `2` | vignette off or on |

## How it works

**Nothing is recreated by hand.** Everything the game has as data (block and item models, textures, sounds, translations, font) is read from the original jar at runtime. What exists in 1.8 only as code (mob models, collisions, hardness, recipes, screen layouts) is ported with the exact numbers or generated by the scripts in [`scripts/`](scripts), from a local copy of the decompiled code. That copy lives in `.local/` and is not committed to the repository.

| | |
| --- | --- |
| <img src="docs-ceu/meiodia.png" alt="Sky at noon" width="380"> | <img src="docs-ceu/por_do_sol.png" alt="Sunset" width="380"> |
| <img src="docs-ceu/noite.png" alt="Sky at night" width="380"> | <img src="docs-ceu/nuvens_baixo.png" alt="Clouds seen from below" width="380"> |

The sky, fog, clouds and light map were checked against the original game using the tables in `mc-render/src/sky_golden.txt`.

## Code structure

<img src="docs/arquitetura.svg" alt="Diagram of the project crates" width="760">

| Crate | Contents |
| --- | --- |
| [`mc-protocol`](mc-protocol) | protocol 47 (1.8): packets, NBT, slots |
| [`mc-net`](mc-net) | connection, compression and encryption |
| [`mc-world`](mc-world) | chunks, blocks, light and meshes |
| [`mc-render`](mc-render) | wgpu renderer: terrain, entities, particles, atlas, UI |
| [`mc-client`](mc-client) | the game: physics, entities, HUD, inventories, menus, sound |
| [`scripts`](scripts) | table generators built from the decompiled game code |

The port notes are in [`PORT.md`](PORT.md).

## Tests

```bash
cargo test --release
```

There are over 350 tests: protocol, physics, lighting, meshes, sky, chat, inventories, recipes and entity rendering, almost all compared against values taken from the original game.

## License

Code under the [GPL-3.0](LICENSE): use, study, modify and distribute freely. Anyone who distributes a modified version must publish its code under the same license.

## Legal notice

Independent project, **not affiliated with Mojang or Microsoft**. Minecraft is a trademark of Mojang AB. The repository contains no game files: textures, sounds and models are read from your own copy of Minecraft 1.8.9.
