# Unverum Linux

A native Linux mod manager for Unreal Engine 4 & 5 games inspired by [Unverum](https://github.com/TekkaGB/Unverum) and [Deadlock Mod Manager](https://docs.deadlockmods.app/). Built to run seamlessly as a standalone **AppImage** — **no Protontricks, no .NET Framework, and no Wine setup required.**

## Features

- **Instant Steam & Custom Directory Auto-Detection**
  - Automatically reads `libraryfolders.vdf` and `appmanifest_*.acf` across native Steam, Flatpak Steam, Snap Steam, and secondary drives.
  - Supports all 15 official Unverum games (Dragon Ball: Sparking! ZERO, Guilty Gear -Strive-, Dragon Ball FighterZ, Granblue Fantasy Versus: Rising & Versus, DNF Duel, KOF XV, My Hero One's Justice 2, Scarlet Nexus, Tales of Arise, Demon Slayer: Hinokami Chronicles, Kingdom Hearts III, Jump Force, THE IDOLM@STER STARLIT SEASON, Shin Megami Tensei V: Vengeance) **plus** any other Unreal Engine 4/5 game in Steam or custom directories (Heroic, Lutris, Bottles, manual paths).
- **Deadlock-Inspired Modern UI**
  - Dark grey & cobalt blue theme (`Slate Cobalt`) by default, powered by CSS theme tokens (`Graphite Sky` and `Abyss Navy` included; easy to add more).
  - Drag-and-drop mod load order, file/PAK conflict warnings, individual `.pak` toggle drawer, and Mod Profiles / Loadouts.
- **Native Unverum Deployment Engine**
  - Automatically builds `Content/Paks/~mods` with Unverum's priority prefixes (`a/`, `b/`, ..., `~a/`) and `_9_P` renaming.
  - Automatically duplicates base `.sig` files and companion `.utoc`/`.ucas` archives.
  - Supports `SZModLib` (`.uplugin`), `ZeroSpark` (`JsonFiles.json`), `DBColorZ` (incremental `Color#.json` renaming), `UE4SS` / `LogicMods`, and Movies/Splash/Sound replacements with automatic `.bak` backup & vanilla restore.
  - Choose between **Copy**, **Hardlink**, or **Symlink** deployment modes.
- **Built-in GameBanana Browser & 1-Click `unverum://` Links**
  - Browse, search, filter by category/sort, inspect screenshots, and install directly from GameBanana.
  - One-click XDG `.desktop` registration for `unverum://` links (AppImage-aware via `$APPIMAGE`).
- **Seamless Linux Launch Helpers**
  - **Launch Modded** (auto-deploys loadout) & **Launch Vanilla** (cleans `~mods` and restores backups) directly through `steam://rungameid/<appid>` or custom commands.
  - One-click DBFZ offline EAC bypass binary preparation (`RED-Win64-Shipping-eac-nop-loaded.exe`) and copyable Steam Proton `WINEDLLOVERRIDES` hints.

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
