# Universal Will Launcher

A native Linux mod manager for Unreal Engine 4 & 5 games inspired by [Unverum](https://github.com/TekkaGB/Unverum) and [Deadlock Mod Manager](https://docs.deadlockmods.app/). Built to run seamlessly as a standalone **AppImage** — **no Protontricks, no .NET Framework, and no Wine setup required.**

## Features

- **Instant Steam & Custom Directory Auto-Detection**
  - Automatically reads `libraryfolders.vdf` and `appmanifest_*.acf` across native Steam, Flatpak Steam, Snap Steam, and secondary drives.
  - Supports all 15 official Unverum games (Dragon Ball: Sparking! ZERO, Guilty Gear -Strive-, Dragon Ball FighterZ, Granblue Fantasy Versus: Rising & Versus, DNF Duel, KOF XV, My Hero One's Justice 2, Scarlet Nexus, Tales of Arise, Demon Slayer: Hinokami Chronicles, Kingdom Hearts III, Jump Force, THE IDOLM@STER STARLIT SEASON, Shin Megami Tensei V: Vengeance) **plus** any other Unreal Engine 4/5 game in Steam or custom directories (Heroic, Lutris, Bottles, manual paths).
- **Modern UI**
  - Dark grey & cobalt blue theme (`Graphite Cobalt`) by default, powered by CSS theme tokens (`Graphite Sky`, `Ink Navy`, and retro RPG-inspired `Materia` included; easy to add more).
  - Drag-and-drop mod load order, file/PAK conflict warnings, individual `.pak` toggle drawer, and Mod Profiles / Loadouts.
- **Native Unverum Deployment Engine**
  - Automatically builds `Content/Paks/~mods` with Unverum's priority prefixes (`a/`, `b/`, ..., `~a/`) and `_9_P` renaming.
  - Automatically duplicates base `.sig` files and companion `.utoc`/`.ucas` archives.
  - Supports `SZModLib` (`.uplugin`), `ZeroSpark` (`JsonFiles.json`), `DBColorZ` (incremental `Color#.json` renaming), `UE4SS` / `LogicMods`, and Movies/Splash/Sound replacements with automatic `.bak` backup & vanilla restore.
  - Choose between **Copy**, **Hardlink**, or **Symlink** deployment modes.
- **Built-in GameBanana Browser & 1-Click `unverum://` Links**
  - Full hierarchical Category & Character sorting (e.g., *Skins → Character*, *GUIs / UI*, *Stages*, *Gameplay*, *Music / Voices / Sounds*, *WiPs*) with searchable character pickers, cross-category Quick Character Jump, live item counts, combined Search + Category filtering, and Sparking! ZERO smart exclusion toggles (*Hide ZeroSpark JSON*, *Hide DBColorZ*).
  - Local **My Mods** filtering & sorting by Type, Character/Subcategory, Load Order, Size, and inline custom tagging.
  - One-click XDG `.desktop` registration for `unverum://` links (AppImage-aware via `$APPIMAGE`).
- **Forced Per-Game Modded Launch Helpers**
  - **Launch Modded** automatically deploys your loadout and forces required launch flags & environments per game (e.g., `-fileopenlog` for *Granblue Fantasy Versus: Rising*, *Sparking! ZERO*, *GBVS*, *DNF Duel*, *Scarlet Nexus* via `steam -applaunch`, clean Steam launch for *Guilty Gear -Strive-*, and automatic **Direct Proton** launch via Steam Linux Runtime Sniper / `umu-run` with `WINEDLLOVERRIDES` when UE4SS/ASI/hook DLLs or DBFZ's EAC-bypass binary are detected).
  - **Launch Vanilla** cleans `~mods`, restores `.bak` files, and launches cleanly without forced mod flags.
  - Optional 1-click **Sync to Steam** button writes forced launch options safely into Steam's `localconfig.vdf` (with backup) so launching straight from Steam UI also works.

## Tech Stack

- **Desktop Shell & Backend:** Tauri v2 (Rust)
- **Frontend:** React 19 + TypeScript
- **Styling:** Tailwind CSS v4
- **Runtime / Package Manager:** Bun

## Development & Building

```bash
# Install frontend dependencies
bun install

# Run in development mode
bun run tauri dev

# Build standalone Linux AppImage
bun run tauri build --bundles appimage
```

The generated AppImage is located at:
`src-tauri/target/release/bundle/appimage/`
