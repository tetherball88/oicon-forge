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

## How OIconForge Releases Work (Hybrid Model)

Keep `MAJOR.MINOR` aligned across the SKSE plugin and Standalone Studio/CLI so Studio previews always match in-game icons, while allowing component-only patch hotfixes without forcing unnecessary Nexus Mods / MO2 / Vortex updates on players:

| Tag Format | Scope | Binaries & ZIPs Published | GitHub "Latest" | Nexus Mods Upload |
|---|---|---|---|---|
| `vX.Y.Z` (e.g. `v1.2.0`) | **Full (`all`)** | `OIconForge_SKSE_vX.Y.Z.zip` + `OIconForge_Studio_vX.Y.Z.zip` | `true` (if stable) | Main (SKSE, `update_mod_version: true`) + Optional (Studio, `update_mod_version: false`) |
| `studio-vX.Y.Z` (e.g. `studio-v1.1.1`) | **Studio-only (`studio`)** | `OIconForge_Studio_vX.Y.Z.zip` only | `false` | Optional (Studio, `update_mod_version: false`) — zero main-mod update nag |
| `skse-vX.Y.Z` (e.g. `skse-v1.1.1`) | **SKSE-only (`skse`)** | `OIconForge_SKSE_vX.Y.Z.zip` only | `true` (if stable) | Main (SKSE, `update_mod_version: true`) |

When a `v*`, `studio-v*`, or `skse-v*` tag is pushed (typically via `tag-push.bat`), `.github/workflows/main-release.yml` automatically:

1. Runs **`make-release`** on `ubuntu-latest` (fast zip-only — binaries are built locally and committed to git under `skse-plugin/dist/SKSE/Plugins/OIconForge.dll` and `bin/`):
   - Infers `release_scope` (`all`, `studio`, or `skse`) from the tag prefix.
   - Extracts the matching `## <tag>` section from `CHANGELOG.md` (e.g. `## v1.2.0`, `## studio-v1.1.1`, or `## skse-v1.1.1`, falling back to `## vX.Y.Z` if needed) as both Markdown for GitHub Releases and plain text for Nexus Mods.
   - Verifies the in-scope prebuilt binaries exist and zips only the in-scope archive(s):
     - `OIconForge_SKSE_vX.Y.Z.zip` — Mod-manager-ready SKSE plugin (`SKSE/Plugins/OIconForge.dll`, `SKSE/Plugins/OIconForge.ini`, and 6-theme `Interface/OStim/icons/OIconForge/<theme>/OStim/**/*.dds` — 160 core UI icons × 6 themes = 960 `.dds`).
     - `OIconForge_Studio_vX.Y.Z.zip` — Portable Standalone Desktop Studio & CLI (`oiconforge.exe`, `oiconforge-cli.exe`, `LICENSE`, `README.md`, `CHANGELOG.md`).
   - Creates/replaces the GitHub Release for the tag with the generated ZIP(s) attached (`make_latest: false` for `studio-v*` and prereleases).
2. Runs **`publish-nexus`** on `ubuntu-latest` (`environment: nexusmods`):
   - Renames in-scope archive(s) to strip the leading `v` (`OIconForge_SKSE_X.Y.Z.zip` and/or `OIconForge_Studio_X.Y.Z.zip`).
   - Uploads only the in-scope file(s) with component-suffixed Nexus version strings (so each file's Nexus changelog popup links to its own version entry without collisions):
     - SKSE (`all` / `skse`): **Main File** (`NEXUSMODS_FILE_ID`, version `X.Y.Z.SKSE`, display name `OIconForge - SKSE Plugin`, `primary_mod_manager_download: true`, `update_mod_version: true`).
     - Studio (`all` / `studio`): **Optional File** (`NEXUSMODS_TOOL_FILE_ID`, version `X.Y.Z.Studio`, display name `OIconForge - Standalone Studio and CLI`, `category: optional`, `update_mod_version: false`).
   - Supports manual `workflow_dispatch` with `dry_run: true` to test any tag (`v*`, `studio-v*`, `skse-v*`) without publishing.

The release script in this skill automates version synchronization and pre-release hygiene checks for all three scopes so every in-scope binary, version string, INI default, license guard, and changelog entry is verified before tagging.

---

## Release Preparation Steps

Follow these steps in order whenever preparing a release (`<TAG>` = `vX.Y.Z` for full, `studio-vX.Y.Z` for Studio-only, or `skse-vX.Y.Z` for SKSE-only):

### 1. Inspect Changes Since the Previous Tag

Run the audit script first to inspect current version alignment, git history since the last tag, and binary/package hygiene:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File ".agents/skills/oiconforge-release/scripts/prepare_release.ps1" -Version <TAG>
```

If git history is initialized, review the commits and modified paths since the previous tag (or pass `-BaseTag vA.B.C` to override the base tag).

### 2. Bump Version Metadata for In-Scope Files

Apply the new version across the in-scope version files in one pass using `-ApplyVersion`:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File ".agents/skills/oiconforge-release/scripts/prepare_release.ps1" -Version <TAG> -ApplyVersion
```

Scope determines which files are updated:
- **Studio (`all` and `studio` — 4 files):**
  1. `package.json` (`"version": "X.Y.Z"`)
  2. `src-tauri/Cargo.toml` (`version = "X.Y.Z"`)
  3. `src-tauri/tauri.conf.json` (`"version": "X.Y.Z"`)
  4. `src/components/TopBar.tsx` (`vX.Y.Z` UI badge)
- **SKSE (`all` and `skse` — 5 files):**
  5. `skse-plugin/CMakeLists.txt` (`project(OIconForge VERSION X.Y.Z LANGUAGES CXX)`)
  6. `skse-plugin/version.rc` (`FILEVERSION X,Y,Z,0`, `PRODUCTVERSION X,Y,Z,0`, `"FileVersion"`, `"ProductVersion"`)
  7. `skse-plugin/vcpkg.json` (`"version-string": "X.Y.Z"`)
  8. `skse-plugin/rust-core/Cargo.toml` (`version = "X.Y.Z"`)
  9. `skse-plugin/src/OStimApiHook.cpp` (`REL::Version(X, Y, Z)`)

*(Pre-release suffixes like `-beta.1` are preserved in semver strings like `package.json` / `Cargo.toml` / `TopBar.tsx`, while numeric Win32 / CMake / `REL::Version` fields automatically use the `MAJOR.MINOR.PATCH` core.)*

### 3. Update `CHANGELOG.md` and Docs

- Add a new `## <TAG>` section at the top of `CHANGELOG.md` (immediately under `# Changelog` — e.g. `## v1.2.0`, `## studio-v1.1.1`, or `## skse-v1.1.1`) summarizing all player-facing / modder-facing changes since the last tag.
  - Keep bullets crisp and plain-English — `.github/workflows/main-release.yml` extracts this exact section for both GitHub Release notes (Markdown) and Nexus Mods changelog (plain text).
  - Do not use complex Markdown tables inside `CHANGELOG.md` entries (plain headings and `-` bullet points convert cleanly for Nexus Mods).
- If new INI options, themes, CLI flags, or UI controls were added, also update:
  - `skse-plugin/config/OIconForge.ini` **and** `skse-plugin/dist/SKSE/Plugins/OIconForge.ini` (keep them byte-identical)
  - `README.md`
  - `skse-plugin/README.md`
  - `NEXUS_DESCRIPTION.bbcode`

### 4. Run Tests, Rebuild In-Scope Binaries & Verify Packaging

Run the relevant checks, then rebuild and dry-package locally (`package-release.ps1` automatically skips out-of-scope builds and ZIPs based on `-Tag`):

```powershell
# TypeScript typecheck (all / studio)
npx tsc --noEmit

# Rust unit tests (Desktop/CLI core for all / studio; SKSE Rust core for all / skse)
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path skse-plugin/rust-core/Cargo.toml

# Scoped Release build + ZIP packaging (infers all / studio / skse from -Tag)
powershell -NoProfile -ExecutionPolicy Bypass -File "scripts/package-release.ps1" -Tag <TAG>
```

Verify the generated archive(s) in `out/`:
- `out/OIconForge_SKSE_vX.Y.Z.zip` (`all` / `skse`): contains `SKSE/Plugins/OIconForge.dll`, `SKSE/Plugins/OIconForge.ini`, and `Interface/OStim/icons/OIconForge/<theme>/OStim/**/*.dds` (all 6 themes × 160 core UI icons = 960 `.dds`, no `OIconForge/Auto/`, no stray `overrides/` or `.pdb` files).
- `out/OIconForge_Studio_vX.Y.Z.zip` (`all` / `studio`): contains `oiconforge.exe`, `oiconforge-cli.exe`, `LICENSE`, `README.md`, `CHANGELOG.md`.

### 5. Run Final Pre-Release Audit

Re-run the audit script without `-ApplyVersion`:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File ".agents/skills/oiconforge-release/scripts/prepare_release.ps1" -Version <TAG>
```

Ensure **zero `[FAIL]` checks** remain for all in-scope checks (version sync, `MAJOR.MINOR` alignment across components, `## <TAG>` changelog entry, required files, license hygiene, SKSE dist hygiene if SKSE is in scope, and binary freshness / SHA-256 / embedded version metadata).

### 6. Hand Off to the User (Do Not Auto-Tag or Auto-Push)

**Never automatically commit, push, or run `tag-push.bat` unless the user explicitly asks you to.**

Summarize:
- Release scope (`all` / `studio` / `skse`) and all modified files / version bumps
- Test, build, and audit results
- Exact next steps for the user:
  1. Review `git diff` and commit the release prep changes (and push to `master`).
  2. *(Optional first-time check)* Trigger `Main Release` manually in GitHub Actions with `tag = <TAG>` and `dry_run = true` to verify the cloud build.
  3. Run `tag-push.bat <TAG>` to trigger GitHub Release creation and automatic Nexus Mods upload for the in-scope ZIP(s).
  4. *(If `NEXUS_DESCRIPTION.bbcode` changed)* Copy-paste `NEXUS_DESCRIPTION.bbcode` into the Nexus Mods mod page description.
