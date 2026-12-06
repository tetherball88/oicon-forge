---
name: oiconforge-release
description: >-
  Prepare a new release of OIconForge (SKSE plugin + Standalone Desktop Studio & CLI)
  before running tag-push.bat. Use whenever the user asks to prepare a release,
  bump the version, update the changelog, audit build/packaging artifacts, or cut
  a new vX.Y.Z release tag for GitHub Releases and Nexus Mods.
---

# OIconForge Release Preparation

Prepare **OIconForge** cleanly before tagging and pushing with `tag-push.bat`.

## How OIconForge Releases Work

When a `v*` tag is pushed (typically via `tag-push.bat`), `.github/workflows/main-release.yml` automatically:

1. Runs **`make-release`** on `ubuntu-latest` (fast zip-only — binaries are built locally and committed to git under `skse-plugin/dist/SKSE/Plugins/OIconForge.dll` and `bin/`):
   - Extracts the matching `## vX.Y.Z` section from `CHANGELOG.md` (both Markdown for GitHub Releases and plain text for Nexus Mods).
   - Verifies the committed prebuilt binaries exist (`skse-plugin/dist/SKSE/Plugins/OIconForge.dll`, `skse-plugin/dist/SKSE/Plugins/OIconForge.ini`, `bin/oiconforge.exe`, `bin/oiconforge-cli.exe`) and zips them directly into two release archives:
     - `OIconForge_SKSE_<tag>.zip` — Mod-manager-ready SKSE plugin (`SKSE/Plugins/OIconForge.dll`, `SKSE/Plugins/OIconForge.ini`, and 6-theme `Interface/OStim/icons/OIconForge/<theme>/OStim/**/*.dds` — 160 core UI icons × 6 themes = 960 `.dds`).
     - `OIconForge_Studio_<tag>.zip` — Portable Standalone Desktop Studio & CLI (`oiconforge.exe`, `oiconforge-cli.exe`, `LICENSE`, `README.md`, `CHANGELOG.md`).
   - Creates/replaces the GitHub Release for the tag with both ZIPs attached.
2. Runs **`publish-nexus`** on `ubuntu-latest` (`environment: nexusmods`):
   - Renames both archives to strip the leading `v` (`OIconForge_SKSE_X.Y.Z.zip` and `OIconForge_Studio_X.Y.Z.zip`).
   - Uploads `OIconForge_SKSE_X.Y.Z.zip` as the **Main File** (`NEXUSMODS_FILE_ID`, display name `OIconForge - SKSE Plugin`, `primary_mod_manager_download: true`).
   - Uploads `OIconForge_Studio_X.Y.Z.zip` as the **Optional File** (`NEXUSMODS_TOOL_FILE_ID`, display name `OIconForge - Standalone Studio and CLI`, `category: optional`).
   - Supports manual `workflow_dispatch` with `dry_run: true` to test the full build and verify ZIP contents & changelog without publishing.

The release script in this skill automates version synchronization and pre-release hygiene checks so every build artifact, version string, INI default, license guard, and changelog entry is verified before tagging.

---

## Release Preparation Steps

Follow these steps in order whenever preparing a release (e.g., `v1.0.0`, `v1.1.0`, `v1.1.1-beta.1`):

### 1. Inspect Changes Since the Previous Tag

Run the audit script first to inspect current version alignment, git history since the last tag, and binary/package hygiene:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File ".agents/skills/oiconforge-release/scripts/prepare_release.ps1" -Version vX.Y.Z
```

If git history is initialized, review the commits and modified paths since the previous tag (or pass `-BaseTag vA.B.C` to override the base tag).

### 2. Bump Version Metadata Everywhere

Apply the new version across all **9 version files** in one pass using `-ApplyVersion`:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File ".agents/skills/oiconforge-release/scripts/prepare_release.ps1" -Version vX.Y.Z -ApplyVersion
```

This keeps all of the following synchronized:
1. `package.json` (`"version": "X.Y.Z"`)
2. `src-tauri/Cargo.toml` (`version = "X.Y.Z"`)
3. `src-tauri/tauri.conf.json` (`"version": "X.Y.Z"`)
4. `src/components/TopBar.tsx` (`vX.Y.Z` UI badge)
5. `skse-plugin/CMakeLists.txt` (`project(OIconForge VERSION X.Y.Z LANGUAGES CXX)`)
6. `skse-plugin/version.rc` (`FILEVERSION X,Y,Z,0`, `PRODUCTVERSION X,Y,Z,0`, `"FileVersion"`, `"ProductVersion"`)
7. `skse-plugin/vcpkg.json` (`"version-string": "X.Y.Z"`)
8. `skse-plugin/rust-core/Cargo.toml` (`version = "X.Y.Z"`)
9. `skse-plugin/src/OStimApiHook.cpp` (`REL::Version(X, Y, Z)`)

*(Pre-release suffixes like `-beta.1` are preserved in semver strings like `package.json` / `Cargo.toml` / `TopBar.tsx`, while numeric Win32 / CMake / `REL::Version` fields automatically use the `MAJOR.MINOR.PATCH` core.)*

### 3. Update `CHANGELOG.md` and Docs

- Add a new `## vX.Y.Z` section at the top of `CHANGELOG.md` (immediately under `# Changelog`) summarizing all player-facing and modder-facing changes since the last tag.
  - Keep bullets crisp and plain-English — `.github/workflows/main-release.yml` extracts this exact section for both GitHub Release notes (Markdown) and Nexus Mods changelog (plain text).
  - Do not use complex Markdown tables inside `CHANGELOG.md` entries (plain headings and `-` bullet points convert cleanly for Nexus Mods).
- If new INI options, themes, CLI flags, or UI controls were added, also update:
  - `skse-plugin/config/OIconForge.ini` **and** `skse-plugin/dist/SKSE/Plugins/OIconForge.ini` (keep them byte-identical)
  - `README.md`
  - `skse-plugin/README.md`
  - `NEXUS_DESCRIPTION.bbcode`

### 4. Run Tests, Rebuild Binaries & Verify Packaging

Run the same checks CI runs, then rebuild and dry-package locally:

```powershell
# TypeScript typecheck
npx tsc --noEmit

# Rust unit tests (Desktop/CLI core + SKSE Rust core)
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path skse-plugin/rust-core/Cargo.toml

# Full Release build (SKSE DLL + Desktop Studio GUI + Headless CLI) + 2-ZIP packaging
powershell -NoProfile -ExecutionPolicy Bypass -File "scripts/package-release.ps1" -Tag vX.Y.Z
```

Verify the generated archives in `out/`:
- `out/OIconForge_SKSE_vX.Y.Z.zip` contains `SKSE/Plugins/OIconForge.dll`, `SKSE/Plugins/OIconForge.ini`, and `Interface/OStim/icons/OIconForge/<theme>/OStim/**/*.dds` (all 6 themes × 160 core UI icons = 960 `.dds`, no `OIconForge/Auto/`, no stray `overrides/` or `.pdb` files).
- `out/OIconForge_Studio_vX.Y.Z.zip` contains `oiconforge.exe`, `oiconforge-cli.exe`, `LICENSE`, `README.md`, `CHANGELOG.md`.

### 5. Run Final Pre-Release Audit

Re-run the audit script without `-ApplyVersion`:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File ".agents/skills/oiconforge-release/scripts/prepare_release.ps1" -Version vX.Y.Z
```

Ensure **zero `[FAIL]` checks** remain:
- All 9 version files match `X.Y.Z`.
- `CHANGELOG.md` contains a non-empty `## vX.Y.Z` section.
- All required release & packaging files exist.
- `skse-plugin/extern/CommonLibSSE-NG` is strictly MIT (has `LICENSE`, zero `COPYING` / `COPYING.txt`).
- `skse-plugin/dist/SKSE/Plugins/OIconForge.ini` matches `skse-plugin/config/OIconForge.ini` byte-for-byte.
- All 6 themes (`clay`, `minimal-white`, `neon`, `ostim`, `parchment`, `skyrim-gold`) have all 6 OStim core icon subfolders (`action`, `clothes`, `detail`, `objects`, `positional`, `symbols` — 160 per theme / 960 `.dds` total) under `skse-plugin/dist/Interface/OStim/icons/OIconForge/`, and `skse-plugin/dist/` has no `Auto/`, no monolithic `overrides/`, and no `.pdb`/`.log`/`.tmp` junk.
- `skse-plugin/dist/SKSE/Plugins/OIconForge.dll` matches the Release build SHA-256, is newer than C++/Rust sources, and has embedded `FileVersion == X.Y.Z.0` and `CompanyName == tetherball88`.
- `bin/oiconforge.exe` and `bin/oiconforge-cli.exe` exist, match `src-tauri/target/release/`, are up to date with `src/` and `src-tauri/src/`, and report matching version metadata.

### 6. Hand Off to the User (Do Not Auto-Tag or Auto-Push)

**Never automatically commit, push, or run `tag-push.bat` unless the user explicitly asks you to.**

Summarize:
- All modified files and version bumps
- Test, build, and audit results
- Exact next steps for the user:
  1. Review `git diff` and commit the release prep changes (and push to `main`).
  2. *(Optional first-time check)* Trigger `Main Release` manually in GitHub Actions with `dry_run = true` to verify the cloud build.
  3. Run `tag-push.bat` and enter `vX.Y.Z` to trigger GitHub Release creation and automatic Nexus Mods upload for both ZIPs.
  4. *(If `NEXUS_DESCRIPTION.bbcode` changed)* Copy-paste `NEXUS_DESCRIPTION.bbcode` into the Nexus Mods mod page description.
