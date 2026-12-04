# Changelog

## v1.0.0

### Added
- **OIconForge SKSE Plugin (`OIconForge.dll`)**: Automatic runtime 128x128 DXT5 `.dds` pose icon generator for Skyrim SE (1.5.97), AE (1.6.x), and VR with live injection into both OStim Standalone (Scaleform) and OStim Prism (`IThreadInterface`), zero scene JSON edits, `prebake` and `on-demand` modes, per-theme disk caching, and all 160 themed OStim core UI icons bundled across all 6 visual themes (960 `.dds`: symbols, clothes/undress, objects, actions, detail, and positional hubs in `ostim`, `neon`, `skyrim-gold`, `minimal-white`, `parchment`, and `clay`).
- **Desktop Studio (`oiconforge.exe`) & Headless CLI (`oiconforge-cli.exe`)**: Standalone Tauri v2 + React + pure-Rust 3D HKX/NIF/BSA pose renderer, interactive 3D viewport (orbit, pan, zoom, timeline scrubber, per-actor `sosBend`, AnimObject toggles, furniture, and corner badges), one-click per-pack overrides exporter, and Contact Sheet grid & PNG export.
- **Per-Pack Curated Overrides**: Automatic discovery and merging of loose and BSA-packed `SKSE/Plugins/OIconForge/overrides/**/*.json` files across installed packs, direct per-pack override saving enabled by default in Studio, one-click standalone/in-place export in the **Export Overrides** modal, and `oiconforge-cli export-overrides`.
- **Full HKX & Asset Compatibility**: Supports both binary Havok packfiles and Havok XML `<hktagfile>` animations, MO2 profile/VFS priority resolution, loose and BSA-packed AnimObjects, vanilla Skyrim BSA furniture and fallback body/skeleton meshes, and interaction-gated male anatomy (`SchlongOnlyOnInteraction = true`, `SchlongScale = 1.3`).
- **Default Pose Stage Previews**: Ships with `Theme = ostim`, `ForgeAllScenes = true`, `ReplaceStageSymbolsWithPoses = true`, and `SchlongScale = 1.3` enabled by default.
