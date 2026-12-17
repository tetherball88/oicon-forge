# OIconForge

**OIconForge** is a standalone Windows desktop studio, headless batch CLI, and automatic SKSE plugin for **Skyrim SE / AE / VR OStim Standalone**. Built with **Tauri v2 + React + TypeScript + Tailwind CSS v4** and a **pure-Rust 3D rendering engine**, it forges crisp `128×128` `DXT5` (`.dds`) pose icons directly from Skyrim `.hkx` animations (both binary packfiles and Havok XML tagfiles) and skinned `.nif` character, furniture, and AnimObject meshes — with zero Blender, Python, or AI dependencies.

## Components

- **Desktop Studio (`oiconforge.exe`)** — Visual 3D Pose Icon Studio and Per-Pack Overrides Exporter.
- **Headless CLI (`oiconforge-cli.exe`)** — Scriptable Rayon-parallel batch forging, single-scene rendering, HKX inspection, and per-pack override exporting.
- **SKSE Runtime Plugin (`skse-plugin/dist/`)** — Zero-JSON-edit in-game icon generator for OStim Standalone (Scaleform) and OStim Prism (Thread API). See [skse-plugin/README.md](skse-plugin/README.md) for installation, requirements, and INI configuration.

## Desktop Studio Features

### 3D Pose Icon Studio
- **Hierarchical Folder Explorer & MO2 Integration**: Scan any single OStim pack, workspace folder, or **Mod Organizer 2** `mods/` directory. Automatically detects MO2 profiles (`ModOrganizer.ini` / `modlist.txt`), supports `Enabled` / `All` / `Disabled` pack filtering, and mirrors the `SKSE/Plugins/OStim/scenes/` tree.
- **Smart Scene Filtering**: Toggle **All Scenes** vs **First Only** (entry points with `"origin"` nav, excluding hubs), filter by `All` / `Missing` / `Forged` / `★ Custom`, and search by scene name, stem, pack, folder, tags, actor composition (`MF`, `FF`, `MM`), or activity badges.
- **Interactive 3D Rough Viewport**: Real-time skinned 3D pose preview over zero-copy binary IPC — **left-drag to orbit**, **right/middle-drag, Shift+left-drag, or `WASD` to pan**, **scroll to zoom**, **Flip 180°**, **Body Focus / Full Body** auto-framing, and a full **timeline scrubber** (`Play/Pause`, frame stepping, per-actor `sosBend` sliders).
- **Rich Scene Fidelity**:
  - **Portable Skinned Character Meshes & Body Preset Picker**: Automatically discovers modded body/head/genital NIFs and `skeleton.hkx` in MO2 priority order (CBBE/3BA, BHUNP, Softbody, HIMBO, TNG/SOS, custom overrides) and seamlessly falls back to vanilla `Skyrim - Meshes0.bsa` / `Meshes1.bsa`. Studio Settings also includes **Female Body Preset (3BA / CBBE / BHUNP)** and **Male Body Preset (HIMBO / SOS / Custom)** pickers to switch between any installed MO2 body outputs or browse to a custom `.nif` directly.
  - **Interaction-Aware Male Genitals**: Enabled by default at `1.30×` scale and automatically filtered to penile-interaction scenes (`SchlongOnlyOnInteraction`, matching SKSE defaults), with one-click per-scene visibility and `sosBend` overrides.
  - **AnimObject Props & In-Game Furniture**: Renders Skyrim AnimObject props (loose or BSA-packed) with per-prop visibility checkboxes, plus OStim furniture meshes (chairs, beds, benches, tables, walls) from `Skyrim - Meshes0.bsa` aligned to OStim markers.
  - **Corner Badges**: Automatic detection and per-scene overrides for **OStimNet Intent** (top-left: `romantic`, `lustful`, `platonic`, `transactional`, `dom`, `aggressive`), **Animation Pack Logo** (top-right, auto-detected from each pack's main hub `.dds` logo), **HKX `OStimClimax` + Magic** (bottom-left, cleanly stacked when both apply), and **Explicit Activity** (bottom-right + stacked secondary: `V`, `A`, `DP`, `BJ`, `DT`, `FJ`, `GR`, Cumshot, Vampire Bite). See [docs/INDICATORS_GUIDE.md](docs/INDICATORS_GUIDE.md) for the full visual legend.
- **Per-Scene & Per-Pack Overrides + Copy/Paste**: Camera, frame time, per-actor `sosBend`, schlong visibility, hidden props, furniture, and badge overrides automatically load from each scanned pack's `SKSE/Plugins/OIconForge/overrides/*.json` (and save directly back into each pack's `SKSE/Plugins/OIconForge/overrides/<Pack>.json` by default). You can also click **Export Overrides** (or run `oiconforge-cli export-overrides`) to export a clean standalone folder or migrate legacy central `oiconforge_overrides.json` entries. Copy & paste settings across scenes with `Ctrl+C` / `Ctrl+V`.
- **6 Built-In Themes + Custom Drawing Styles & Whole-Library Batch Forging**: Preview and forge one, several, or all 6 built-in styles — `OStim Classic`, `Neon`, `Skyrim Gold`, `Minimal White`, `Parchment`, and `Studio Clay` — or design your own **Custom Drawing Styles** (Solid + Outline, Luminous Neon, or Vector Ink; custom actor/prop/furniture/background/outline hex colors, line thickness, 3D shading, glow, JSON import/export, and 1-click **Export for SKSE**) with live or disk `.dds` `1:1 (128px)` / `1.5× (192px)` previews (`Interface/OStim/icons/OIconForge/{style}/{pack}/{rel_dir}/{stem}.dds`). Use **Forge All** or **Missing** in the sidebar to forge the entire loaded library in one click.
- **Contact Sheet Grid & PNG Export**: Review forged `.dds` icons across any folder in a lazy-loaded `128×128` grid, click any tile to edit in Studio, or export a stitched PNG contact sheet.

## Using Custom Styles, Custom Scenes & Studio Icons In-Game

There are two easy ways to use a **Custom Style** from Desktop Studio inside Skyrim — and neither requires copying files into `OIconForge/Auto/` or editing scene JSONs:

### Method 1 (Recommended): Export Your Custom Style Directly to the SKSE Plugin
Best when you want every current **and future** animation pack to automatically use your custom style in-game with zero manual forging:
1. Open **Custom** in the Studio top bar, design your style, and save it.
2. Click **Export for SKSE** (writes `SKSE/Plugins/OIconForge/styles/<style-id>.json` into your Output Folder, or click **To Folder...** to pick a mod folder / `Data/`).
3. Enable that folder as a regular mod in MO2 or Vortex (or drop the `.json` into `Data/SKSE/Plugins/OIconForge/styles/`).
4. Open `SKSE/Plugins/OIconForge.ini` and set `Theme = <style-id>` (click **Copy INI Line** in Studio).
5. Launch Skyrim — `OIconForge.dll` automatically forges all packs in-game using your custom style and your active Skyrim bodies. *(To override the body meshes used by the SKSE plugin with specific `.nif` files, drop them into `Data/SKSE/Plugins/OIconForge/meshes/`.)*

### Method 2: Install Studio's Pre-Forged Output Folder as a Regular Mod
Best when you already built specific body presets or forged icons directly in Studio:
1. In Studio Settings, set **Standalone Output Folder** to `forged_icons` (or directly to an empty MO2 mod folder like `MO2/mods/My Custom OIconForge Icons`).
2. Select your style(s) in the top bar and click **Forge All** (or **Missing**) in the sidebar to forge your entire loaded library in one click.
3. Install/enable that output folder directly as a normal mod in MO2 or Vortex — **keep all nested subfolders intact** (`Interface/OStim/icons/OIconForge/<style-id>/...`).
4. In `OIconForge.ini`, keep `SkipShippedOIconForgeIcons = true` (default) and set `Theme = <style-id>`.
5. **Never copy or flatten icons into `Interface/OStim/icons/OIconForge/Auto/`** — `Auto/` is the SKSE plugin's temporary auto-cache and gets regenerated whenever `OIconForge.ini` changes. Icons placed outside `Auto/` are found recursively across all subfolders by `OIconForge.dll` and are never overwritten.

### Applying Custom Scene Tweaks (Camera, Timing, Props, Badges)
- Any scene adjustments you make in Studio automatically save to `SKSE/Plugins/OIconForge/overrides/<Pack>.json` (or click **Export Overrides** in the top bar to export a standalone mod folder).
- Enable those override JSONs in MO2/Vortex and `OIconForge.dll` applies your exact camera angle, animation frame, `sosBend`, furniture/prop visibility, and badges automatically across every built-in theme and custom style.

## Building from Source

Prerequisites: **Node.js 20+**, **Rust 1.85+**, Windows WebView2 (pre-installed on Windows 10/11).

```powershell
# 1. Install frontend dependencies
npm install

# 2. Run in development mode (Vite HMR + Tauri window)
npm run tauri dev

# 3. Build standalone release desktop app (embeds dist/ via Tauri custom-protocol)
npm run tauri build -- --no-bundle

# 4. Build headless CLI binary
cd src-tauri
cargo build --release --bin oiconforge-cli
```

Release binaries:
- `src-tauri\target\release\oiconforge.exe` — Desktop Studio GUI (portable; stores config/overrides next to the `.exe` if writable, otherwise `%APPDATA%\OIconForge\`)
- `src-tauri\target\release\oiconforge-cli.exe` — Headless Batch CLI

## Headless CLI Usage

`--skeleton`, `--mods-root`, and `--skyrim-data` are all optional — OIconForge auto-detects MO2 mod assets and falls back to vanilla Skyrim BSAs when omitted.

```powershell
# Batch-forge all scenes in a pack (or MO2 mods/ folder) across all 6 themes
.\src-tauri\target\release\oiconforge-cli.exe batch `
  --pack-dir "C:\Path\To\MyOStimPack" `
  --out-dir ".\out" `
  --all-themes `
  --export-png

# Batch-forge with explicit MO2 mods folder and curated overrides
.\src-tauri\target\release\oiconforge-cli.exe batch `
  --pack-dir "C:\Games\MO2\mods" `
  --mods-root "C:\Games\MO2\mods" `
  --out-dir ".\out" `
  --theme ostim `
  --overrides ".\oiconforge_overrides.json"

# Render a single scene JSON directly
.\src-tauri\target\release\oiconforge-cli.exe scene `
  --scene-json "C:\Path\To\Pack\SKSE\Plugins\OStim\scenes\...\MyScene.json" `
  --meshes-dir "C:\Path\To\Pack\meshes" `
  --theme neon `
  --time 0.35 `
  --out-dds ".\out\MyScene.dds" `
  --out-png ".\out\MyScene.png"

# Inspect HKX skeleton/animation bones and duration
.\src-tauri\target\release\oiconforge-cli.exe inspect `
  --skeleton "C:\Path\To\skeleton.hkx" `
  --hkx "C:\Path\To\anim_0.hkx" "C:\Path\To\anim_1.hkx"

# Split central oiconforge_overrides.json into per-pack SKSE/Plugins/OIconForge/overrides/<Pack>.json files
.\src-tauri\target\release\oiconforge-cli.exe export-overrides `
  --pack-dir "C:\Path\To\MyOStimPacksWorkspace" `
  --in-place `
  --prune-source
```

Useful `batch` flags: `--first-scenes-only`, `--schlong-scale 1.3`, `--always-schlong`, `--no-schlong`, `--no-pack-badge`, `--full-body`, `--no-overrides`, `--mo2-filter enabled-only|all|disabled-only`, `--mo2-profile <name>`. Run `oiconforge-cli.exe <subcommand> --help` for the full list.

## Keyboard Shortcuts

### 3D Scene Studio
| Key / Gesture | Action |
|---|---|
| `Space` | Play / Pause animation preview |
| `[` / `]` | Step frame backward / forward by 5% |
| `↑` / `↓` | Previous / Next visible scene |
| `F` | Forge current scene for all selected styles |
| `Ctrl+C` / `Ctrl+V` | Copy / Paste scene camera, time, `sosBend`, props & badge settings |
| `W` / `A` / `S` / `D` (+ `Shift`) | Pan camera (`Shift` for larger steps) |
| `Left-drag` (3D viewport) | Orbit camera (Azimuth & Elevation) |
| `Right/Middle-drag` or `Shift+Left-drag` | Pan camera |
| `Scroll wheel` | Zoom camera |
| `Double-click` (3D viewport) | Reset camera to Auto-Best angle |

## License

Source-available under the **OIconForge Source-Available Modding License** — see [LICENSE](LICENSE). Copyright © 2026 `tetherball88`. All Rights Reserved.

- **Generated Outputs (per-pack `overrides/*.json`, `.dds`/`.png` icons, and contact sheets)** created with OIconForge may be freely bundled and distributed in your own animation packs under any license.
- **Public API Interop Header** (`skse-plugin/include/OIconForge_PublicAPI.h`) is **MIT-licensed** for third-party SKSE plugins.
