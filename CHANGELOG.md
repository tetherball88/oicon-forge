# Changelog

## v1.3.0

### Added
- **Native Custom Drawing Styles in the SKSE Plugin (`OIconForge.dll`)**: You can now use custom icon drawing styles created in Desktop Studio directly inside Skyrim without pre-forging everything by hand. Set `Theme = <style-id>` in `OIconForge.ini` and `OIconForge.dll` will load `Data/SKSE/Plugins/OIconForge/styles/<style-id>.json`, automatically forge every current and future animation pack into `OIconForge/Auto/<style-id>/`, and invalidate its cache automatically whenever the style JSON changes.
- **One-Click "Export for SKSE" in Studio**: Added **Export for SKSE** (and **To Folder...**) buttons inside the Custom Style editor to write `SKSE/Plugins/OIconForge/styles/<style-id>.json` with a one-click **Copy INI Line** (`Theme = <style-id>`) prompt.
- **Whole-Library "Forge All" & "Missing" Controls in Studio**: Added **Missing (N)** and **Forge All (N)** buttons right in the sidebar header (plus **All Library (N)** in the bottom Batch Forge strip) so you can forge your entire loaded animation library in one click instead of hovering pack-by-pack.
- **In-Game Workflow Guide**: Added a clear "How to use in-game" callout in Studio Settings and step-by-step guides in `README.md`, `skse-plugin/README.md`, and the Nexus description explaining how to export custom styles to SKSE or install Studio's output folder directly as a normal MO2/Vortex mod without touching `OIconForge/Auto/`.

### Fixed
- **Custom Style Forged Tracking & Filters (Desktop Studio)**: Fixed `All Missing`, the `Missing` / `Forged` status filters, the single-scene Forge style counter, and the sidebar forged dots/counts ignoring selected Custom Styles when no built-in themes were selected.
- **Pre-Forged Custom Style Precedence (SKSE Plugin)**: Setting `Theme = <style-id>` in `OIconForge.ini` now prioritizes pre-forged Studio icons under `Interface/OStim/icons/OIconForge/<style-id>/...` over pack-shipped `OIconForge/ostim/...` icons.
- **Exact In-Game SOS / TNG `sosBend` Bone Positioning (SKSE Plugin & Studio)**: Replaced synthetic genital bone weights in `pose.rs` with exact in-game `TngOffsetMale` / `TngErect` / `TngFlaccid` / `TngBendUp` / `TngBendDown` auxbone forward kinematics so male genital angle, length, and scaling match Skyrim in-game poses accurately.
- **Custom Style Slug Safety**: Reserved `"auto"` in custom style slug sanitization so a custom style can never collide with `OIconForge/Auto/`.

## v1.2.0

### Added
- **Forced Actor Gender & Custom Color INI Settings (`OIconForge.ini [Actors]`)**: Added `ForceGender` (`auto`, `female`, `male`, `swap`) and per-actor-index `Actor0Gender`..`Actor5Gender` overrides so you can replace a male body with a female body (or swap/force genders) globally or per actor slot. Added `MaleColor`, `FemaleColor`, and per-actor-index `Actor0Color`..`Actor5Color` (`#RRGGBB` hex) overrides across all 6 built-in themes, with automatic cache invalidation whenever `[Actors]` settings change.
- **Character Body Preset Selector (Desktop Studio)**: Added **Female Body Preset (3BA / CBBE / BHUNP)** and **Male Body Preset (HIMBO / SOS / Custom)** pickers in *Studio Settings* that discover installed MO2 body outputs in VFS priority order, let you browse to any custom `.nif`, and automatically match sibling hands/feet meshes.
- **Custom Icon Drawing Styles (Desktop Studio)**: Added the **Custom Style Studio** modal to create, live-preview, duplicate, delete, and import/export JSON drawing styles (Solid + Outline, Luminous Neon, or Vector Ink) with full control over actor/prop/furniture/background/border/outline colors, line width, 3D shading, glow intensity, and light/dark badge contrast. Custom styles preview, forge to `.dds`/`.png`, and work in the Contact Sheet grid alongside the 6 built-in themes.

### Fixed
- **Softbody Mod Crushed Female Body & Face (SKSE Plugin & Studio)**: Fixed `GT - Softbody` (and similar HDT-SMP softbody/physics mods) crushing female breasts and faces in rendered icons. Skipped shaderless invisible HDT-SMP collision proxy shapes (`shader_ref < 0`), hidden `NiAVObject` shapes, `FakeOverlay`, and `Rectum`, and upgraded unknown physics bone fallback resolution so head meshes attach unrecognized facial bones (`MouthL`/`D`/`R`/`U`, etc.) to `NPC Head [Head]`, `Soft_*` chest bones attach to `NPC Spine2 [Spn2]`, and arbitrary custom bones resolve geometrically to their nearest canonical skeleton bone via inverse-bind position.
- **Scaled Character Disconnected / Cut-Off Limbs (SKSE Plugin & Studio)**: Fixed scenes that change actor scale (`scale != 1.0`) tearing limbs apart at joints by scaling bone-local skinning transforms as well as procedural skull filler and female hair meshes by `actor.scale`.
- **INI Hex Color Parsing (`OIconForge.ini`)**: Fixed `#` inline comment stripping in the SKSE plugin INI loader so `#RRGGBB` hex color values are preserved instead of truncated.

## studio-v1.1.1

### Fixed
- **Desktop Studio Icon Editor Preview Crash (`DataView` TypeError)**: Fixed `TypeError: First argument to DataView constructor must be an ArrayBuffer` when opening or editing scene icons in the standalone `oiconforge.exe` Studio app. Added Tauri IPC origins (`ipc:`, `http://ipc.localhost`, `https://ipc.localhost`) to the production Content Security Policy `connect-src` directive so release builds stream 3D viewport, theme preview, and forged DDS frames over fast binary IPC instead of falling back to `postMessage`.
- **Binary IPC Fallback Resilience**: Added defensive binary payload normalization in Studio's preview and Contact Sheet API calls so binary frame decoding continues working cleanly even if a user's system forces Tauri's `postMessage` IPC fallback.

## v1.1.0

### Added
- **Animation Pack Logo Corner Badge (Top-Right)**: Automatically detects which third-party animation pack each scene belongs to from OStim's scene graph and hub-entry `.dds` icons (loose or BSA-packed, with zero hardcoded pack names) and renders the pack's own logo in a compact, theme-matched top-right corner badge. Controlled by `IncludePackBadge = true` in `OIconForge.ini`, `--no-pack-badge` in `oiconforge-cli`, and a per-scene **Pack Logo** toggle in OIconForge Studio.
- **Main Sidebar Button Theming & Static Icon API**: Automatically restyles OStim Standalone's Scaleform left sidebar buttons (`Options`, `Alignment`, `Search`) to match your active OIconForge theme with zero `.swf` edits, and exports `OIconForge_ResolveStaticIcon` in `OIconForge.dll` / `OIconForge_PublicAPI.h` so OStim Prism v2.2.0+ automatically themes its 4 sidebar buttons (`Navigation`, `Utility Options`, `Align Menu`, `Search`) across all 6 styles.
- **Corner Indicators Guide**: Added `docs/INDICATORS_GUIDE.md` documenting all corner badges, stacking order, INI toggles, and per-scene Studio overrides.

### Changed
- **Bottom-Left Stacked Climax & Magic Layout**: Moved the Magic sparkles badge from the top-right corner into a matching violet pill in the bottom-left corner, sitting at the bottom-left slot when alone or stacking cleanly directly above the Climax sunburst badge when both apply — keeping the top-right corner dedicated to the Animation Pack Logo.
- **Automatic One-Time Cache Upgrade**: Bumped the runtime cache version (`v3` to `v4`) so previously cached icons automatically regenerate once with the new corner badge layout.
- **MIT CommonLibVR Build Hygiene**: Updated the SKSE plugin build and release audit scripts to build against MIT-licensed CommonLibVR.

## v1.0.0

### Added
- **OIconForge SKSE Plugin (`OIconForge.dll`)**: Automatic runtime 128x128 DXT5 `.dds` pose icon generator for Skyrim SE (1.5.97), AE (1.6.x), and VR with live injection into both OStim Standalone (Scaleform) and OStim Prism (`IThreadInterface`), zero scene JSON edits, `prebake` and `on-demand` modes, per-theme disk caching, and all 160 themed OStim core UI icons bundled across all 6 visual themes (960 `.dds`: symbols, clothes/undress, objects, actions, detail, and positional hubs in `ostim`, `neon`, `skyrim-gold`, `minimal-white`, `parchment`, and `clay`).
- **Desktop Studio (`oiconforge.exe`) & Headless CLI (`oiconforge-cli.exe`)**: Standalone Tauri v2 + React + pure-Rust 3D HKX/NIF/BSA pose renderer, interactive 3D viewport (orbit, pan, zoom, timeline scrubber, per-actor `sosBend`, AnimObject toggles, furniture, and corner badges), one-click per-pack overrides exporter, and Contact Sheet grid & PNG export.
- **Per-Pack Curated Overrides**: Automatic discovery and merging of loose and BSA-packed `SKSE/Plugins/OIconForge/overrides/**/*.json` files across installed packs, direct per-pack override saving enabled by default in Studio, one-click standalone/in-place export in the **Export Overrides** modal, and `oiconforge-cli export-overrides`.
- **Full HKX & Asset Compatibility**: Supports both binary Havok packfiles and Havok XML `<hktagfile>` animations, MO2 profile/VFS priority resolution, loose and BSA-packed AnimObjects, vanilla Skyrim BSA furniture and fallback body/skeleton meshes, and interaction-gated male anatomy (`SchlongOnlyOnInteraction = true`, `SchlongScale = 1.3`).
- **Default Pose Stage Previews**: Ships with `Theme = ostim`, `ForgeAllScenes = true`, `ReplaceStageSymbolsWithPoses = true`, and `SchlongScale = 1.3` enabled by default.
