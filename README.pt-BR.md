🇺🇸 English version: [README.md](README.md)

<div align="center">

<img src="docs/logo.png" alt="Logo do Minecraft 1.8.9 Rust: uma mesa de trabalho em voxel" width="160">

# Minecraft 1.8.9 Rust

**Um cliente do Minecraft Java 1.8.9 reescrito do zero em Rust.**
Para jogar em servidores 1.8 com o jogo vanilla de sempre, mas usando uma fração da memória.

### ⬇️ Baixar e jogar (sem compilar nada)

<a href="https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases/latest/download/Minecraft-1.8.9-Rust-Instalador.exe"><img src="https://img.shields.io/badge/%E2%AC%87%20Baixar%20pro%20PC-Windows-0078D6?style=for-the-badge&logo=windows&logoColor=white" alt="Baixar pro PC (Windows)" width="364"></a>
<a href="https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases/download/android-v0.1.7-toque.4/minecraft-1.8.9-rust-arm64.apk"><img src="https://img.shields.io/badge/%E2%AC%87%20Baixar%20APK-Android-3DDC84?style=for-the-badge&logo=android&logoColor=white" alt="Baixar APK Android" width="348"></a>
<br>
<a href="https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases/download/mods-v0.1.7/Minecraft-1.8.9-Rust-Mods-Instalador.exe"><img src="https://img.shields.io/badge/Vers%C3%A3o%20com%20mods-Windows-8957E5?style=for-the-badge&logo=windows&logoColor=white" alt="Baixar versão com mods (Windows)" width="380"></a>
<a href="https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases/download/mods-android-v0.1.7-toque.4/minecraft-1.8.9-rust-mods-arm64.apk"><img src="https://img.shields.io/badge/Vers%C3%A3o%20com%20mods-Android-8957E5?style=for-the-badge&logo=android&logoColor=white" alt="Baixar versão com mods (Android)" width="370"></a>
<a href="https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases"><img src="https://img.shields.io/badge/Todas%20as%20vers%C3%B5es-Releases-555555?style=for-the-badge&logo=github&logoColor=white" alt="Todas as versões (Releases)" width="408"></a>

</div>

**Como instalar no PC (Windows):**
1. Clique em **Baixar pro PC** e abra o arquivo baixado (se o Windows avisar "O Windows protegeu o computador", clique em **Mais informações → Executar assim mesmo**).
2. Abra o atalho **Minecraft 1.8.9 Rust** na Área de Trabalho. Na primeira vez ele baixa os arquivos do jogo (alguns minutos, só uma vez).

**Android (experimental):** baixe o APK no celular, toque nele e permita "instalar apps desconhecidos" (Android 8.0+, arm64). Joga só com o dedo: arraste no canto esquerdo para andar, arraste à direita para olhar, toque para colocar e segure para quebrar; os outros botões ficam na tela. Quem já tem a versão com toque instala por cima; quem tem uma versão Android mais antiga (sem toque) precisa desinstalá-la antes. Por enquanto foi testado só no emulador do Android, ainda não em celular de verdade.

**Linux:** ainda não há versão pronta; siga a [Instalação](#instalação) (precisa compilar).

<div align="center">

![Rust](https://img.shields.io/badge/Rust-2021-f97316?logo=rust&logoColor=white)
![Protocolo](https://img.shields.io/badge/protocolo-47%20(1.8.x)-3fb950)
![Gráficos](https://img.shields.io/badge/gr%C3%A1ficos-wgpu%20%2F%20Vulkan-8957e5)
![RAM](https://img.shields.io/badge/RAM-~150%20MB-1f6feb)
![Licença](https://img.shields.io/badge/licen%C3%A7a-GPL--3.0-blue)

<img src="docs/tela-mundo.png" alt="Mundo do jogo com mobs, construções e a mão do jogador" width="820">

</div>

---

## Sumário

- [O que é](#o-que-é)
- [Organização do repositório](#organização-do-repositório)
- [Desempenho](#desempenho)
- [Windows](#windows)
- [Android (experimental)](#android-experimental)
- [Instalação](#instalação)
- [Primeiro uso](#primeiro-uso)
- [Conta](#conta)
- [Opções gráficas do OptiFine](#opções-gráficas-do-optifine)
- [Como funciona](#como-funciona)
- [Estrutura do código](#estrutura-do-código)
- [Testes](#testes)
- [Licença](#licença)
- [Aviso legal](#aviso-legal)

## O que é

O cliente é um port do jogo original: rede, login, mundo, física, renderização, HUD, inventários e menus foram traduzidos método por método do código do Minecraft 1.8.9, com os mesmos números. O objetivo é o comportamento do jogo vanilla com desempenho alto. Não há hacks nem mods de jogabilidade.

| | |
| --- | --- |
| 🌐 **Multiplayer** | protocolo 47, compressão, criptografia, login online (Microsoft) ou offline |
| 🧱 **Mundo** | chunks, luz, malhas com iluminação suave, água, lava, clima, céu, nuvens, borda do mundo |
| 🐄 **Entidades** | jogadores com skin e capa, todos os mobs, itens, projéteis, armor stands, hologramas |
| 🎒 **Interface** | HUD, chat com componentes, tab, placar, inventários, criativo, baús, fornos, encantamentos |
| ⚙️ **Opções** | `options.txt` do jogo, pacotes de recursos e as opções gráficas do OptiFine |

<img src="docs/tela-inventario.png" alt="Inventário criativo com o painel de efeitos de poção" width="640">

## Organização do repositório

Tudo fica neste único repositório, todo o código aberto e sob a mesma licença:

| Onde | O quê | Downloads |
| --- | --- | --- |
| [`master`](https://github.com/lzofseven/Minecraft-1.8.9-Rust/tree/master) | o cliente vanilla, **sem mods**: Linux e Windows do mesmo código | releases `vX.Y.Z` (instalador Windows) |
| [`mods`](https://github.com/lzofseven/Minecraft-1.8.9-Rust/tree/mods) | o mesmo cliente **com mods**: mods de HUD, menu de mods (Shift direito), animações de abate, auras, trilhas, pets, gravação de replay | releases `mods-vX.Y.Z` (instalador Windows) |
| `mc-android/` no `master` | versão **Android** (APK arm64), experimental, com controles de toque | releases `android-vX.Y.Z` (APK) |

O ramo `mods` é refeito em cima do `master` de tempos em tempos, então recebe todas as correções do vanilla. Nenhum dos
dois tem fast place, fast break ou outra vantagem de jogo: os mods são só visuais, de HUD e de conforto.

## Desempenho

Medido no mundo de teste do próprio cliente (`--test-world`), em 1280x720, numa GPU **integrada** (Intel Iris Xe).

<img src="docs/fps.svg" alt="Gráfico de FPS por cenário" width="760">

<img src="docs/ram.svg" alt="Gráfico de memória usada por cenário" width="760">

| Cenário | FPS | Tempo por quadro | RAM |
| --- | ---: | ---: | ---: |
| Mundo pequeno (raio 3) | 1225 | 0,8 ms | 141 MB |
| Mundo grande (raio 12) | 466 | 2,1 ms | 169 MB |
| 200 entidades | 418 | 2,4 ms | 143 MB |
| Partículas em massa | 306 | 3,3 ms | 170 MB |
| Tudo junto | 162 | 6,2 ms | 169 MB |

De onde vem o desempenho:

- **Sem JVM nem coletor de lixo:** a memória fica estável, sem os travamentos de GC.
- **Terreno em draw indirect:** cada camada de blocos sai numa chamada só, com culling por seção.
- **Partículas por instância:** uma instância por partícula, com o quadrado montado no shader.
- **Tick paralelo:** entidades e partículas atualizam em várias threads quando são muitas, na mesma ordem do jogo.
- **Lote único por quadro:** entidades, textos e GUI sobem para a GPU num upload só.

Para medir na sua máquina:

```bash
MINE_RS_STATS=1 target/release/mc-client --test-world --offline
```

Os gráficos são gerados por [`scripts/gen_docs_graficos.py`](scripts/gen_docs_graficos.py); troque os números e rode de novo.

## Windows

1. Baixe o instalador: **[Minecraft-1.8.9-Rust-Instalador.exe](https://github.com/lzofseven/Minecraft-1.8.9-Rust/releases/latest/download/Minecraft-1.8.9-Rust-Instalador.exe)**.
2. Dê dois cliques nele. Não precisa de administrador; o jogo vai para `%LOCALAPPDATA%\Minecraft 1.8.9 Rust`.
3. Abra pelo atalho **Minecraft 1.8.9 Rust** na Área de Trabalho ou no Menu Iniciar.

Na primeira vez, uma janela preta mostra o download dos arquivos do jogo direto da Mojang (alguns minutos, só uma vez) e some sozinha. Para remover, use **Configurações → Aplicativos** (ou "Adicionar ou remover programas").

Se o Windows mostrar "O Windows protegeu o computador", clique em **Mais informações → Executar assim mesmo**: o instalador não tem assinatura digital paga.

**Atualizar:** não há atualização automática. Feche o jogo e rode o instalador mais novo por cima do antigo; ele troca o jogo e mantém configurações, conta e downloads (se o jogo ainda estiver aberto, o instalador pede para fechar). Aperte **F3** no jogo para ver a versão instalada (`Rust: mine-rs 0.1.x`). As versões de Windows e Linux saem do mesmo código, então cada release leva todas as correções.

| Pasta | Conteúdo |
| --- | --- |
| `%APPDATA%\mine-rs` | `options.txt`, `servers.dat`, conta |
| `%LOCALAPPDATA%\mine-rs` | jar, sons, cache de skins e terreno guardado |

Se você já tem o Minecraft 1.8.9 no launcher oficial (`%APPDATA%\.minecraft`) ou no Prism Launcher, o jogo usa esses arquivos e não baixa nada. Para gerar o instalador a partir do código (num Linux com `mingw-w64` e `nsis`): `scripts/build-windows.sh`.

## Android (experimental)

`mc-android/` gera o mesmo cliente como APK arm64 (Android 8.0+, Vulkan ou OpenGL ES 3). É o jogo do desktop rodando
numa `NativeActivity`, com **controles de toque** (`mc-client/src/touch.rs`): analógico flutuante à esquerda
(empurrar até o fim corre), arrastar à direita para olhar, tocar no mundo para usar/colocar e segurar para
quebrar/atacar, botões de pular, agachar, correr, atacar, usar, soltar, inventário, chat, câmera (F5) e pausa, e tocar
na barra de itens para trocar de slot. Nos menus e no inventário o dedo é o mouse (segurar no inventário = clique
direito); o teclado do celular abre sozinho no chat e nos campos de texto, e o texto digitado aparece no topo. Teclado e
mouse USB/Bluetooth também funcionam. Por enquanto foi testado só no emulador do Android, ainda não em celular de
verdade. O primeiro uso baixa os arquivos do jogo da Mojang como no desktop. No PC, `MINE_RS_TOUCH=1` mostra os mesmos
controles com o mouse fazendo de dedo. Para gerar (Linux, Android SDK + NDK; `ANDROID_ABI=x86_64` gera para o
emulador):

```sh
rustup target add aarch64-linux-android
scripts/build-android.sh   # -> target/android/minecraft-1.8.9-rust-arm64.apk
```

## Instalação

O cliente é testado no **Linux**; no Windows, use o [instalador](#windows). macOS ainda não foi testado.

### 1. Dependências

Precisa de uma placa de vídeo com **Vulkan** e do **Rust 1.88** ou mais novo (é a versão mínima das crates do `Cargo.lock`).

```bash
# Debian / Ubuntu
sudo apt install build-essential pkg-config libvulkan1 mesa-vulkan-drivers libxkbcommon-x11-0

# Arch
sudo pacman -S base-devel vulkan-icd-loader libxkbcommon-x11
```

Instale o Rust pelo [rustup](https://rustup.rs):

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### 2. Compilar

```bash
git clone https://github.com/lzofseven/Minecraft-1.8.9-Rust.git
cd Minecraft-1.8.9-Rust
cargo build --release -p mc-client
```

O binário fica em `target/release/mc-client`. A primeira compilação leva alguns minutos.

### 3. Instalar (opcional)

```bash
install -Dm755 target/release/mc-client ~/.local/bin/minecraft-rust
```

Depois é só rodar `minecraft-rust`.

## Primeiro uso

```bash
target/release/mc-client                    # abre o menu
target/release/mc-client mc.exemplo.com     # entra direto num servidor
```

O jogo **não distribui nada da Mojang**. Na primeira vez ele procura o Minecraft 1.8.9 que você já tem:

1. `~/.minecraft/versions/1.8.9/1.8.9.jar` (launcher oficial)
2. a cópia do Prism Launcher
3. sem nenhum dos dois, baixa o jar e os sons dos servidores oficiais da Mojang para `~/.local/share/mine-rs`, conferindo o SHA-1 de cada arquivo

| Pasta | Conteúdo |
| --- | --- |
| `~/.config/mine-rs` | `options.txt`, `servers.dat`, conta, `optionsof.txt` |
| `~/.local/share/mine-rs` | jar e assets baixados |

`MINE_RS_CONFIG` troca a pasta de configuração.

## Conta

Sem conta salva, o jogo abre a tela **Conta** (também no botão "Conta" do menu principal):

- **Entrar com Microsoft:** o jogo mostra um link e um código. Abra o link, digite o código e aprove. A conta fica salva em `~/.config/mine-rs/conta.json`, que só o seu usuário lê, e o token é renovado sozinho.
- **Jogar offline:** escolha um nick com 3 a 16 letras, números ou `_`.

Não precisa configurar nada: o app do projeto ("Rust 1.8.9 Client") já vem no jogo, e é o nome dele que aparece na tela de login da Microsoft. Quem preferir usar um app próprio do Azure pode trocar pelo Client ID dele com a variável `MINE_RS_MS_CLIENT_ID` ou o arquivo `~/.config/mine-rs/microsoft-client-id`.

| Opção | O que faz |
| --- | --- |
| `--offline --name NICK` | joga offline com o nick |
| `--session auth.json` | usa a sessão de um launcher (JSON com `name`, `uuid` e `access_token`) |
| `--jar minecraft-1.8.9.jar` | usa outro jar do jogo |
| `--test-world --offline` | abre o mundo de teste, sem servidor |

## Opções gráficas do OptiFine

Se existir `~/.config/mine-rs/optionsof.txt` (o mesmo formato do OptiFine), o jogo lê:

| Opção | Valor | Efeito |
| --- | --- | --- |
| `ofFogType` | `3` | sem névoa de distância |
| `ofSky`, `ofStars`, `ofSunMoon` | `false` | sem céu, estrelas ou sol e lua |
| `ofClouds` | `3` | sem nuvens |
| `ofRain` | `3` | sem chuva |
| `ofWeather` | `false` | sem chuva nem trovão |
| `ofDynamicFov` | `false` | o FOV não muda com corrida e arco |
| `ofAnimatedWater`, `ofAnimatedLava` | `2` | texturas paradas |
| `ofAnimatedFire` | `false` | fogo parado |
| `ofVignette` | `1` ou `2` | vinheta desligada ou ligada |

## Como funciona

**Nada é recriado à mão.** Tudo o que o jogo tem como dado (modelos de bloco e item, texturas, sons, traduções, fonte) é lido do jar original em tempo de execução. Já o que na 1.8 só existe como código (modelos de mob, colisões, dureza, receitas, layouts das telas) é portado com os números exatos ou gerado pelos scripts em [`scripts/`](scripts), a partir de uma cópia local do código descompilado. Essa cópia fica em `.local/` e não vai para o repositório.

| | |
| --- | --- |
| <img src="docs-ceu/meiodia.png" alt="Céu ao meio-dia" width="380"> | <img src="docs-ceu/por_do_sol.png" alt="Pôr do sol" width="380"> |
| <img src="docs-ceu/noite.png" alt="Céu à noite" width="380"> | <img src="docs-ceu/nuvens_baixo.png" alt="Nuvens vistas de baixo" width="380"> |

O céu, a névoa, as nuvens e o mapa de luz foram conferidos contra o jogo original com as tabelas de `mc-render/src/sky_golden.txt`.

## Estrutura do código

<img src="docs/arquitetura.svg" alt="Diagrama das crates do projeto" width="760">

| Crate | Conteúdo |
| --- | --- |
| [`mc-protocol`](mc-protocol) | protocolo 47 (1.8): pacotes, NBT, slots |
| [`mc-net`](mc-net) | conexão, compressão e criptografia |
| [`mc-world`](mc-world) | chunks, blocos, luz e malhas |
| [`mc-render`](mc-render) | renderizador wgpu: terreno, entidades, partículas, atlas, UI |
| [`mc-client`](mc-client) | o jogo: física, entidades, HUD, inventários, menus, som |
| [`scripts`](scripts) | geradores das tabelas a partir do código do jogo descompilado |

As notas do port estão em [`PORT.pt-BR.md`](PORT.pt-BR.md).

## Testes

```bash
cargo test --release
```

São mais de 350 testes: protocolo, física, iluminação, malhas, céu, chat, inventários, receitas e renderização das entidades, quase todos comparando com valores tirados do jogo original.

## Licença

Código sob a [GPL-3.0](LICENSE): use, estude, modifique e distribua à vontade. Quem distribuir uma versão modificada precisa publicar o código dela sob a mesma licença.

## Aviso legal

Projeto independente, **sem ligação com a Mojang ou a Microsoft**. Minecraft é marca da Mojang AB. O repositório não contém nenhum arquivo do jogo: texturas, sons e modelos são lidos da sua própria cópia do Minecraft 1.8.9.
