# Changelog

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
