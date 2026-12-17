# OIconForge SKSE Plugin (`OIconForge.dll`)

Automatic runtime OStim pose icon generator for **Skyrim Special Edition / Anniversary Edition / VR** (CommonLibSSE-NG).

When Skyrim launches, `OIconForge.dll` scans all installed OStim scenes (`Data/SKSE/Plugins/OStim/scenes`), skips scenes that already have shipped **OIconForge** icons for the active theme, forges missing, blank, placeholder, stock, and 3rd-party pose icons as **128×128 DXT5 `.dds`** files on low-priority background CPU threads (zero GPU usage, zero stutter), and injects them live into **both** OStim Standalone's Scaleform UI (`OstimSceneMenu`) and **OStim Prism** (`OstimNG_API::Thread::IThreadInterface`) — **without modifying a single scene `.json` file**.

---

## Requirements

- **Skyrim Special Edition (1.5.97)**, **Anniversary Edition (1.6.x)**, or **Skyrim VR**
- **SKSE64** (matching your game version)
- **Address Library for SKSE Plugins** (All-in-One SE/AE, or VR Address Library for VR)
- **OStim Standalone** (and optionally **OStim Prism**)

No Visual C++ Redistributable is required (`OIconForge.dll` statically links the CRT and Rust core).

---

## How Shipped OIconForge Icons, Overrides, and Themes Work

By default (`SkipShippedOIconForgeIcons = true`, `ForgeAllScenes = true`, `ReplaceStageSymbolsWithPoses = true`, `Theme = ostim`, `SchlongScale = 1.3` in `OIconForge.ini`):

| Scene / Navigation Icon State | Behavior |
| --- | --- |
| Pre-baked OIconForge icon matching active `Theme` (`Interface/OStim/icons/OIconForge/<theme>/...` or theme-agnostic `OIconForge/<Pack>/...`) | **Skipped** — never re-forged; served directly |
| Pre-baked OIconForge icon shipped in a **different** theme (e.g. `OIconForge/ostim/...` while `Theme = neon`) | If `OIconForge/neon/...` is also installed, redirects to it; otherwise **forges** `neon` into `OIconForge/Auto/neon/` |
| Stage progression arrows (`Next` / `Back` / `Climax` / `arrow_right` / `arrow_left` / `meter_*`) when `ReplaceStageSymbolsWithPoses = true` *(default)* | Replaced with forged pose icons showing the target stage; `Return` / exit-to-hub buttons stay as utility symbols |
| Hub icons (`OIconForge/hubs/*`), OStim symbols (`OStim/symbols/*` except `placeholder` and pose-targeted `gender_*`), pack logos (`OStim/*_pack`), & Options menu icons | Never replaced with forged poses, and **automatically redirected** to `OIconForge/<theme>/...` (or `OIconForge/Themes/<theme>/...`) when themed assets are installed |
| Everything else (blank `"icon"`, `OStim/symbols/placeholder`, pose `gender_*`, stock OStim icons, and 3rd-party icons) | **Automatically forged & replaced** into `OIconForge/Auto/<theme>/` for a cohesive visual style |
| Excluded packs (`ExcludePacks = OStim`) | **Completely ignored** |

### Curated Per-Pack Camera & Visual Overrides (`overrides/*.json`)

Animation pack authors can ship hand-tuned camera angles, zoom, pan, sample time, `sosBend`, AnimObject hide lists, and badge overrides per pack without shipping large `.dds` archives or causing mod conflicts:

- Bundle a pack-named JSON inside your mod at `SKSE/Plugins/OIconForge/overrides/<PackName>.json` (e.g. `Anubs.json`, `Billyy.json`, `Leito.json`, `Nibbles.json`).
- `OIconForge.dll` automatically discovers and merges **all** `SKSE/Plugins/OIconForge/overrides/**/*.json` files across installed mods — both **loose** and **BSA-packed** (BSA first, then loose `oiconforge_overrides.json`, then loose `overrides/**/*.json` alphabetically so loose overrides always win).
- Use the **Overrides** button in OIconForge Desktop or `oiconforge-cli export-overrides --pack-dir ... --in-place` to split and export per-pack override JSONs automatically.
- Cache invalidation is **per scene** (`(json_sig, hkx_sig, override_sig)`): updating 5 scenes in an override JSON only regenerates those 5 icons.

### Using Studio Custom Styles & Pre-Forged Icons

- **Live Auto-Forging with a Studio Custom Style:** In OIconForge Studio, open **Custom**, click **Export for SKSE** to save `SKSE/Plugins/OIconForge/styles/<style-id>.json` (enable your Output Folder as a mod in MO2/Vortex), and set `Theme = <style-id>` in `OIconForge.ini`. `OIconForge.dll` automatically renders every pack in-game with your custom style into `OIconForge/Auto/<style-id>/` and invalidates its cache automatically if you edit the style JSON.
- **Using Pre-Forged Studio `.dds` Icons:** Install Studio's output folder (`forged_icons`) directly as a normal mod in MO2/Vortex with its nested `Interface/OStim/icons/OIconForge/<style-id>/...` subfolders untouched, keep `SkipShippedOIconForgeIcons = true`, and set `Theme = <style-id>`. **Do not copy or flatten icons into `OIconForge/Auto/`** — `OIconForge.dll` discovers pre-forged icons recursively across all subfolders outside `Auto/` and never overwrites them when `OIconForge.ini` changes.

### Multi-Theme Hubs & Symbols Layout

To make changing `Theme = ...` in `OIconForge.ini` restyle the entire UI automatically (including OStim Prism's Options menu):

- **OStim symbols & pack logos:** `Data/Interface/OStim/icons/OIconForge/<theme>/OStim/symbols/<name>.dds` (or `.../OIconForge/<theme>/symbols/<name>.dds`) and `.../OIconForge/<theme>/OStim/<pack>_pack.dds`
- **Hub icons:** `Data/Interface/OStim/icons/OIconForge/<theme>/hubs/<name>.dds` (redirects `OIconForge/hubs/<name>.dds`)

---

## Generation Modes & Key Settings (`OIconForge.ini`)

- **`Theme`** *(default `ostim`)*: `ostim`, `neon`, `skyrim-gold`, `minimal-white`, `parchment`, `clay`, or any Studio custom style ID exported to `Data/SKSE/Plugins/OIconForge/styles/<id>.json` (or matching pre-forged icons under `Data/Interface/OStim/icons/OIconForge/<id>/`).
- **`GenerationMode = prebake`** *(default)*: Forges all missing eligible icons automatically in the background on Skyrim startup while you load your save and play, priority-boosting any visible scene if you open OStim early.
- **`GenerationMode = on-demand`**: Keeps worker threads asleep at 0% CPU on startup and forges icons **only** when an OStim menu actually displays them (persisting them to disk cache forever after).
- **`OnDemandWaitMs`** *(default `-1` = auto: `0` ms in `prebake`, `500` ms in `on-demand`)*: In `on-demand` mode, waits briefly while all visible tiles on the opened hub/menu forge in parallel across worker threads so icons appear on the very first open. Set `0` for strictly non-blocking async.
- **`ForgeAllScenes = true`** *(default)* & **`ReplaceStageSymbolsWithPoses = true`** *(default)*: Forges every non-hub pose scene and shows target-stage pose icons on Next/Back/Climax stage transitions (while keeping Return/hub buttons as symbols).
- **`SchlongOnlyOnInteraction = true`** *(default)* & **`SchlongScale = 1.3`** *(default)*: Renders auto-detected TNG/SOS male anatomy at `1.3×` scale only on scenes whose OStim actions involve penile interaction.
- **`IncludeIntentBadge` / `IncludePackBadge` / `IncludeClimaxBadge` / `IncludeMagicBadge` / `IncludeActivityBadge = true`** *(default)*: Independently toggle each corner indicator — including the auto-detected top-right **Animation Pack Logo** badge and bottom-left stacked **Climax + Magic** badges. See [../docs/INDICATORS_GUIDE.md](../docs/INDICATORS_GUIDE.md) for the full visual guide.
- **`[Actors]` Gender & Color Overrides**:
  - `ForceGender = auto | female | male | swap` (global override) and `Actor0Gender`..`Actor5Gender` (per-actor-index override, e.g. `Actor0Gender = female` to render actor 0 with a female body mesh).
  - `MaleColor` / `FemaleColor` (global `#RRGGBB` hex by rendered sex) and `Actor0Color`..`Actor5Color` (exact `#RRGGBB` hex per actor index, overriding theme defaults across all 6 themes). Changing any `[Actors]` setting automatically invalidates stale cached icons.

## Output & Caching

- Generated icons are written atomically to:
  `Data/Interface/OStim/icons/OIconForge/Auto/<theme>/<scene_id>.dds`
  (in MO2, these automatically land in `Overwrite` and are visible immediately in the **same** Skyrim session).
- Per-theme cache manifest: `Data/SKSE/Plugins/OIconForge/cache_<theme>.json` (switching themes preserves each theme's cache independently; legacy `cache.json` migrates automatically).
  - **First run:** forges missing pose icons in the background while you load your save; opening a scene menu boosts any still-queued visible scenes to the front of the queue.
  - **Subsequent runs:** verifies scene/HKX/override/base-mesh signatures in `< 0.3s` and re-forges only newly added or modified scenes.
- Log file: `Documents\My Games\Skyrim Special Edition\SKSE\OIconForge.log`

---

## Installation

1. Install the contents of `dist/` as a mod in MO2 / Vortex (or extract into your Skyrim `Data/` folder):
   - `SKSE/Plugins/OIconForge.dll`
   - `SKSE/Plugins/OIconForge.ini`
   - `Interface/OStim/icons/OIconForge/<theme>/OStim/**/*.dds` *(160 themed OStim core UI icons per theme × 6 themes = 960 `.dds`: symbols, clothes/undress, objects, actions, detail, positional)*
   - *(Individual animation packs can ship their own `SKSE/Plugins/OIconForge/overrides/<PackName>.json` files, merged automatically.)*
2. *(Optional)* Drop custom reference body/head/genital `.nif` files or `skeleton.hkx` into `Data/SKSE/Plugins/OIconForge/meshes/` to override auto-detected game meshes.
3. Launch Skyrim via SKSE.

---

## Building From Source

Prerequisites: **Visual Studio 2022** (C++23 toolchain), **CMake**, **vcpkg**, and **Rust 1.85+** (`x86_64-pc-windows-msvc`). MIT-licensed **CommonLibSSE-NG v4.14.0** is tracked as a git submodule at `extern/CommonLibSSE-NG` — clone with `git clone --recurse-submodules` or run `git submodule update --init --recursive` before building (you may also override with `COMMONLIB_SSE_FOLDER` pointing to an MIT-licensed CommonLibSSE-NG checkout).

```powershell
cd path\to\OIconForge\skse-plugin
.\build-all.ps1 -Configuration Release

# Optional auto-deploy to an MO2 mod folder:
.\build-all.ps1 -Configuration Release -DeployDir "C:\Games\MO2\mods\OIconForge SKSE"
```

---

## License

Source-available under the **OIconForge Source-Available Modding License** — see [../LICENSE](../LICENSE). Copyright © 2026 `tetherball88`. All Rights Reserved. (`include/OIconForge_PublicAPI.h` is MIT-licensed; built against MIT-licensed CommonLibSSE-NG v4.14.0.)
