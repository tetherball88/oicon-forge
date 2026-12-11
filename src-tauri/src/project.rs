use crate::animobj::{AnimObjIndex, AnimObjMeshCache, AnimObjectMesh, AnimObjectRef};
use crate::dds;
use crate::furniture::{
    autodetect_skyrim_data_dir, normalize_furniture_type, FurnitureMesh, FurnitureMeshCache,
};
use crate::hkx::{hkx_has_ostim_climax, load_animation, AnimationClip, QsTransform, Skeleton};
use crate::mesh_render::{
    render_skinned_scene_with_props, render_skinned_scene_with_style, resolve_pack_logo_icons,
    ActivityBadge, ActivityBadgeOverride, CameraOverride, CustomStyleSpec, IntentBadge,
    IntentBadgeOverride, MeshTheme, PackBadgeIcon, PackLogoNavInput, PackLogoSceneInput,
};
use crate::mo2::{detect_mo2_for_mods_dir, Mo2LibraryInfo, Mo2ModFilter};
use crate::nif::CharacterMeshSet;
use crate::pose::{evaluate_actor_pose, resolve_unknown_actor_sexes, ActorOffset, PosedActor, Sex};
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use walkdir::WalkDir;

/// Append `.dds` without clobbering dots inside the icon stem (e.g. `Pose.1` -> `Pose.1.dds`).
fn append_dds_ext(p: PathBuf) -> PathBuf {
    let mut os = p.into_os_string();
    let lower = os.to_string_lossy().to_ascii_lowercase();
    if !lower.ends_with(".dds") {
        os.push(".dds");
    }
    PathBuf::from(os)
}

fn dir_is_writable(dir: &Path) -> bool {
    if !dir.is_dir() && fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".oif_write_probe_{}", std::process::id()));
    match fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn write_json_atomic(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create directory {}", parent.display()))?;
    }
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    if let Err(e) = fs::write(&tmp, content) {
        let _ = fs::remove_file(&tmp);
        return Err(e).with_context(|| format!("Failed to write {}", tmp.display()));
    }
    for attempt in 0..5 {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(_) if attempt < 4 => {
                std::thread::sleep(std::time::Duration::from_millis(15 * (attempt + 1) as u64));
            }
            Err(_) => break,
        }
    }
    let _ = fs::remove_file(path);
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e).with_context(|| format!("Failed to finalize {}", path.display()));
    }
    Ok(())
}

fn backup_corrupt_json(path: &Path) {
    if path.is_file() {
        let bak = path.with_extension("json.corrupt.bak");
        let _ = fs::copy(path, bak);
    }
}

fn default_true() -> bool {
    true
}

/// Persistent global GUI configuration (`oiconforge_config.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub scan_root: PathBuf,
    pub mods_root: PathBuf,
    #[serde(default)]
    pub skyrim_data_dir: Option<PathBuf>,
    pub skeleton_path: PathBuf,
    #[serde(default)]
    pub female_body_nif: Option<PathBuf>,
    #[serde(default)]
    pub male_body_nif: Option<PathBuf>,
    pub schlong_nif: Option<PathBuf>,
    pub include_schlong: bool,
    /// When true (default), only render male schlong on scenes whose OStim actions involve
    /// penis/testicles interaction (matching the SKSE runtime plugin).
    #[serde(default = "default_true")]
    pub schlong_only_on_interaction: bool,
    pub schlong_scale: f32,
    #[serde(default = "default_true")]
    pub include_anim_objects: bool,
    #[serde(default = "default_true")]
    pub include_furniture: bool,
    #[serde(default = "default_true")]
    pub include_magic_badge: bool,
    #[serde(default = "default_true")]
    pub include_climax_badge: bool,
    #[serde(default = "default_true")]
    pub include_intent_badge: bool,
    #[serde(default = "default_true")]
    pub include_activity_badge: bool,
    #[serde(default = "default_true")]
    pub include_pack_badge: bool,
    #[serde(default = "default_true")]
    pub auto_body_focus: bool,
    /// Global scene scope: `false` = All scenes (default, supports both graph-based and staged packs);
    /// `true` = First / Origin scenes only (for Next/Prev staged packs like Anubs/Billyy/NCK30).
    #[serde(default)]
    pub first_scenes_only: bool,
    /// MO2 mod filter applied when `scan_root` is an MO2 `mods/` directory.
    #[serde(default)]
    pub mo2_mod_filter: Mo2ModFilter,
    /// Optional MO2 profile override (`None` = auto-follow `selected_profile` in `ModOrganizer.ini`).
    #[serde(default)]
    pub mo2_profile: Option<String>,
    pub output_root: PathBuf,
    pub write_into_pack_dir: bool,
    /// When true (default), saving/forging a scene writes its override directly into
    /// `<pack_root>/SKSE/Plugins/OIconForge/overrides/<Pack>.json` (and removes
    /// any duplicate entry from the central `oiconforge_overrides.json`).
    #[serde(default = "default_true")]
    pub save_overrides_per_pack: bool,
    pub selected_themes: Vec<MeshTheme>,
    #[serde(default)]
    pub custom_styles: Vec<CustomStyleSpec>,
    #[serde(default)]
    pub selected_custom_styles: Vec<String>,
    pub icon_size: usize,
    pub default_time: f32,
    pub export_png: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        let storage_dir = app_storage_dir();
        let cwd = std::env::current_dir().unwrap_or_else(|_| storage_dir.clone());
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()));

        // Walk ancestors of cwd and exe_dir to find an OStim pack folder if launched inside one.
        let find_packs_dir = |start: &Path| -> Option<PathBuf> {
            for anc in start.ancestors().take(4) {
                if anc.join("SKSE").join("Plugins").join("OStim").join("scenes").is_dir() {
                    return Some(anc.to_path_buf());
                }
            }
            None
        };
        let default_scan = find_packs_dir(&cwd)
            .or_else(|| exe_dir.as_deref().and_then(find_packs_dir))
            .unwrap_or_default();

        let skyrim_data_dir = autodetect_skyrim_data_dir(Path::new(""));
        let default_mods = PathBuf::new();
        let default_skel = skyrim_data_dir
            .as_ref()
            .map(|d| d.join(r"meshes\actors\character\character assets\skeleton.hkx"))
            .filter(|p| p.is_file())
            .unwrap_or_default();

        Self {
            scan_root: default_scan,
            mods_root: default_mods,
            skyrim_data_dir,
            skeleton_path: default_skel,
            female_body_nif: None,
            male_body_nif: None,
            schlong_nif: None,
            include_schlong: true,
            schlong_only_on_interaction: true,
            schlong_scale: 1.3,
            include_anim_objects: true,
            include_furniture: true,
            include_magic_badge: true,
            include_climax_badge: true,
            include_intent_badge: true,
            include_activity_badge: true,
            include_pack_badge: true,
            auto_body_focus: true,
            first_scenes_only: false,
            mo2_mod_filter: Mo2ModFilter::EnabledOnly,
            mo2_profile: None,
            output_root: storage_dir.join("forged_icons"),
            write_into_pack_dir: false,
            save_overrides_per_pack: true,
            selected_themes: vec![MeshTheme::Ostim, MeshTheme::Neon],
            custom_styles: Vec::new(),
            selected_custom_styles: Vec::new(),
            icon_size: 128,
            default_time: 0.25,
            export_png: false,
        }
    }
}

/// Shared persistent directory for `oiconforge_config.json` and `oiconforge_overrides.json`.
/// - When running out of `.../OIconForge/src-tauri/target/{debug,release}/`, resolves to
///   `.../OIconForge/` so dev, release, and CLI always share one config/overrides pair and
///   `cargo clean` can never wipe saved overrides.
/// - When moved elsewhere as a standalone portable build, resolves to the executable's own folder
///   if writable; otherwise falls back to `%APPDATA%\OIconForge` (safe for `Program Files`).
pub fn app_storage_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for anc in dir.ancestors().take(5) {
                if anc.file_name().and_then(|n| n.to_str()) == Some("src-tauri") {
                    if let Some(repo_root) = anc.parent() {
                        if repo_root.join("package.json").is_file() {
                            return repo_root.to_path_buf();
                        }
                    }
                }
            }
            if dir_is_writable(dir) {
                return dir.to_path_buf();
            }
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA").or_else(|_| std::env::var("LOCALAPPDATA")) {
        let p = PathBuf::from(appdata).join("OIconForge");
        if dir_is_writable(&p) {
            return p;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Candidate legacy paths from older builds that stored JSON files inside `target/{debug,release}`,
/// sorted newest-modified first so one-time migration picks the user's most recent data.
fn legacy_storage_candidates(filename: &str) -> Vec<PathBuf> {
    let mut cands = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join(filename));
            for anc in dir.ancestors().take(5) {
                if anc.file_name().and_then(|n| n.to_str()) == Some("src-tauri") {
                    cands.push(anc.join("target").join("debug").join(filename));
                    cands.push(anc.join("target").join("release").join(filename));
                    break;
                }
            }
        }
    }
    let primary = app_storage_dir().join(filename);
    cands.retain(|p| p != &primary && p.is_file());
    cands.sort_by_key(|p| {
        std::cmp::Reverse(
            fs::metadata(p)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH),
        )
    });
    cands.dedup();
    cands
}

/// Normalize any scene path key (`"Anubs/manualHubs/.../AnubsDildo-4"`) or scene ID
/// (`"AnubsDildo-4"`) into its canonical pack/folder-independent OStim scene ID key
/// (`"anubsdildo-4"`), matching OStim Standalone's globally unique lowercase scene IDs.
pub fn canonical_override_key(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    let last = trimmed.rsplit('/').next().unwrap_or(&trimmed);
    let stem = last
        .strip_suffix(".json")
        .or_else(|| last.strip_suffix(".JSON"))
        .unwrap_or(last);
    stem.to_ascii_lowercase()
}

impl AppConfig {
    pub fn config_file_path() -> PathBuf {
        app_storage_dir().join("oiconforge_config.json")
    }

    pub fn load_or_default() -> Self {
        let p = Self::config_file_path();
        if let Ok(raw) = fs::read_to_string(&p) {
            match serde_json::from_str::<Self>(strip_bom(&raw)) {
                Ok(cfg) => return cfg,
                Err(_) => backup_corrupt_json(&p),
            }
        }
        // One-time migration from legacy `target/{debug,release}/oiconforge_config.json`
        for legacy in legacy_storage_candidates("oiconforge_config.json") {
            if let Ok(raw) = fs::read_to_string(&legacy) {
                if let Ok(cfg) = serde_json::from_str::<Self>(strip_bom(&raw)) {
                    let _ = cfg.save();
                    return cfg;
                }
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<()> {
        let p = Self::config_file_path();
        let json = serde_json::to_string_pretty(self)?;
        write_json_atomic(&p, &json)
    }

    /// Auto-detect `skeleton.hkx` under `mods_root` (direct loose or immediate mod subdirectories).
    /// Returns `true` if a skeleton file was located.
    pub fn try_autodetect_skeleton(&mut self) -> bool {
        if self.mods_root.as_os_str().is_empty() || !self.mods_root.is_dir() {
            return false;
        }
        const SKEL_RELS: &[&str] = &[
            r"meshes\actors\character\character assets\skeleton.hkx",
            r"meshes\actors\character\character assets female\skeleton_female.hkx",
        ];
        // 1. Direct loose under mods_root (e.g. Data/ or single mod folder)
        for rel in SKEL_RELS {
            let direct = self.mods_root.join(rel);
            if direct.is_file() {
                self.skeleton_path = direct;
                return true;
            }
        }
        // 2. Named XPMSSE folder first
        let xpmsse = self
            .mods_root
            .join(r"XP32 Maximum Skeleton Special Extended\meshes\actors\character\character assets\skeleton.hkx");
        if xpmsse.is_file() {
            self.skeleton_path = xpmsse;
            return true;
        }
        // 3. Scan immediate mod subdirectories (prioritizing MO2 enabled mods & XP32/XPMSSE)
        let mut subdirs: Vec<PathBuf> = fs::read_dir(&self.mods_root)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        if let Some(mo2) = detect_mo2_for_mods_dir(&self.mods_root, self.mo2_profile.as_deref()) {
            mo2.sort_by_vfs_priority(&mut subdirs, true);
        } else {
            subdirs.sort_by(|a, b| {
                let is_xp = |p: &Path| {
                    let n = p
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    !(n.contains("xp32") || n.contains("xpmsse") || n.contains("skeleton"))
                };
                is_xp(a).cmp(&is_xp(b)).then_with(|| a.cmp(b))
            });
        }
        for dir in subdirs {
            for rel in SKEL_RELS {
                let cand = dir.join(rel);
                if cand.is_file() {
                    self.skeleton_path = cand;
                    return true;
                }
            }
        }
        false
    }
}

/// Saved per-scene overrides (frame time, custom camera orbit, custom `sosBend`, AnimObject & Furniture toggles).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sos_bend: Option<i32>,
    /// Per-actor `sosBend` overrides keyed by actor index (`0`, `1`, ...). Takes precedence over legacy `sos_bend`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub actor_sos_bends: BTreeMap<usize, i32>,
    /// Per-scene override for showing/hiding male genital meshes (`None` inherits `AppConfig::include_schlong`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_schlong: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_anim_objects: Option<bool>,
    /// Specific AnimObject EDIDs (case-insensitive) disabled from rendering for this scene.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_anim_objects: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_furniture: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_magic_badge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_climax_badge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_pack_badge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent_badge: Option<IntentBadgeOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_badge: Option<ActivityBadgeOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_activity_badge: Option<ActivityBadgeOverride>,
}

impl SceneOverride {
    pub fn is_empty(&self) -> bool {
        self.time.is_none()
            && self.camera.is_none()
            && self.sos_bend.is_none()
            && self.actor_sos_bends.is_empty()
            && self.show_schlong.is_none()
            && self.show_anim_objects.is_none()
            && self.hidden_anim_objects.is_empty()
            && self.show_furniture.is_none()
            && self.show_magic_badge.is_none()
            && self.show_climax_badge.is_none()
            && self.show_pack_badge.is_none()
            && self.intent_badge.is_none()
            && self.activity_badge.is_none()
            && self.secondary_activity_badge.is_none()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OverrideStore {
    pub scenes: BTreeMap<String, SceneOverride>,
}

impl OverrideStore {
    pub fn store_file_path() -> PathBuf {
        app_storage_dir().join("oiconforge_overrides.json")
    }

    /// Normalize all keys to canonical lowercase OStim scene IDs (`stem`).
    /// Returns `true` if any legacy path or non-canonical key was migrated.
    pub fn normalize_keys(&mut self) -> bool {
        let needs_norm = self
            .scenes
            .keys()
            .any(|k| canonical_override_key(k) != *k);
        if !needs_norm {
            return false;
        }
        let mut migrated = BTreeMap::new();
        // Insert legacy full-path keys first so any already-canonical entries win on tie
        for (k, v) in &self.scenes {
            let ck = canonical_override_key(k);
            if ck != *k && !v.is_empty() {
                migrated.insert(ck, v.clone());
            }
        }
        for (k, v) in &self.scenes {
            let ck = canonical_override_key(k);
            if ck == *k && !v.is_empty() {
                migrated.insert(ck, v.clone());
            }
        }
        self.scenes = migrated;
        true
    }

    pub fn load_or_default() -> Self {
        let p = Self::store_file_path();
        if let Ok(raw) = fs::read_to_string(&p) {
            match serde_json::from_str::<Self>(strip_bom(&raw)) {
                Ok(mut store) => {
                    if store.normalize_keys() {
                        let _ = store.save();
                    }
                    return store;
                }
                Err(_) => backup_corrupt_json(&p),
            }
        }
        // One-time migration from legacy `target/{debug,release}/oiconforge_overrides.json`
        for legacy in legacy_storage_candidates("oiconforge_overrides.json") {
            if let Ok(raw) = fs::read_to_string(&legacy) {
                if let Ok(mut store) = serde_json::from_str::<Self>(strip_bom(&raw)) {
                    store.normalize_keys();
                    let _ = store.save();
                    return store;
                }
            }
        }
        Self::default()
    }

    pub fn load_from_path(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("Failed to read overrides from {}", path.display()))?;
        let clean = strip_bom(&raw);
        let mut store: Self = if let Ok(wrapped) = serde_json::from_str::<Self>(clean) {
            wrapped
        } else if let Ok(flat) = serde_json::from_str::<BTreeMap<String, SceneOverride>>(clean) {
            Self { scenes: flat }
        } else {
            return Err(anyhow::anyhow!(
                "Invalid overrides JSON at {}",
                path.display()
            ));
        };
        store.normalize_keys();
        Ok(store)
    }

    pub fn save(&self) -> Result<()> {
        let p = Self::store_file_path();
        let json = serde_json::to_string_pretty(self)?;
        write_json_atomic(&p, &json)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        if self.scenes.is_empty() {
            if path.is_file() {
                let _ = fs::remove_file(path);
            }
            return Ok(());
        }
        let json = serde_json::to_string_pretty(self)?;
        write_json_atomic(path, &json)
    }

    pub fn merge_from(&mut self, other: &OverrideStore) {
        for (k, v) in &other.scenes {
            if !v.is_empty() {
                self.scenes.insert(canonical_override_key(k), v.clone());
            }
        }
    }

    /// Merge central `oiconforge_overrides.json` with any per-pack override JSONs under
    /// `<pack_root>/SKSE/Plugins/OIconForge/overrides/**/*.json` across all scanned packs.
    /// - When `save_overrides_per_pack == true`: pack files win over central fallback.
    /// - When `save_overrides_per_pack == false`: pack files serve as baseline and central
    ///   studio edits overlay on top without modifying mod pack directories.
    pub fn load_merged_for_library(lib: &ScannedLibrary, save_overrides_per_pack: bool) -> Self {
        let central = Self::load_or_default();
        let mut pack_merged = Self::default();
        for pack in &lib.packs {
            let pack_ov = load_pack_overrides(&pack.root_dir);
            pack_merged.merge_from(&pack_ov);
        }
        if save_overrides_per_pack {
            let mut out = central;
            out.merge_from(&pack_merged);
            out
        } else {
            let mut out = pack_merged;
            out.merge_from(&central);
            out
        }
    }

    /// Persist a single scene override edit/reset to disk respecting `save_per_pack`.
    /// When `save_per_pack` is enabled and `pack_root` is available, writes into
    /// `<pack_root>/SKSE/Plugins/OIconForge/overrides/<CleanPack>.json` and prunes
    /// any duplicate entry from the central `oiconforge_overrides.json`.
    pub fn persist_scene_override_to_disk(
        pack_root: Option<&Path>,
        scene_key: &str,
        ov: SceneOverride,
        save_per_pack: bool,
    ) -> Result<()> {
        if save_per_pack {
            if let Some(root) = pack_root {
                let pack_file = pack_override_file_path(root);
                let mut pack_store = if pack_file.is_file() {
                    Self::load_from_path(&pack_file).unwrap_or_default()
                } else {
                    Self::default()
                };
                pack_store.set(scene_key, ov.clone());
                pack_store.save_to_path(&pack_file)?;

                // Remove any stale duplicate from central store so pack file is the single source of truth
                let central_path = Self::store_file_path();
                if central_path.is_file() {
                    let mut central = Self::load_or_default();
                    let ck = canonical_override_key(scene_key);
                    let had = central.scenes.remove(&ck).is_some()
                        || (ck != scene_key && central.scenes.remove(scene_key).is_some());
                    if had {
                        central.save()?;
                    }
                }
                return Ok(());
            }
        }
        let mut central = Self::load_or_default();
        central.set(scene_key, ov);
        central.save()
    }

    pub fn get(&self, scene_id_or_key: &str) -> Option<&SceneOverride> {
        let ck = canonical_override_key(scene_id_or_key);
        self.scenes
            .get(&ck)
            .or_else(|| self.scenes.get(scene_id_or_key))
    }

    pub fn set(&mut self, scene_id_or_key: &str, ov: SceneOverride) {
        let ck = canonical_override_key(scene_id_or_key);
        if ck != scene_id_or_key {
            self.scenes.remove(scene_id_or_key);
        }
        if ov.is_empty() {
            self.scenes.remove(&ck);
        } else {
            self.scenes.insert(ck, ov);
        }
    }
}

/// Sanitize a pack directory name into a clean per-pack override JSON filename (e.g. `"Anubs.json"`).
pub fn pack_override_filename(pack_root: &Path) -> String {
    let base = clean_pack_name(pack_root);
    let mut safe: String = base
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    safe = safe.trim().trim_end_matches('.').to_string();
    if safe.is_empty() {
        safe = "Pack".to_string();
    }
    format!("{}.json", safe)
}

/// Canonical per-pack override path inside an animation pack mod directory:
/// `<pack_root>/SKSE/Plugins/OIconForge/overrides/<CleanPack>.json`.
pub fn pack_override_file_path(pack_root: &Path) -> PathBuf {
    pack_root
        .join("SKSE")
        .join("Plugins")
        .join("OIconForge")
        .join("overrides")
        .join(pack_override_filename(pack_root))
}

/// Load and merge all override JSON files shipped inside a single mod pack directory
/// (`SKSE/Plugins/OIconForge/oiconforge_overrides.json` and `overrides/**/*.json`).
pub fn load_pack_overrides(pack_root: &Path) -> OverrideStore {
    let plugin_dir = pack_root.join("SKSE").join("Plugins").join("OIconForge");
    let mut files: Vec<PathBuf> = Vec::new();
    let root_file = plugin_dir.join("oiconforge_overrides.json");
    if root_file.is_file() {
        files.push(root_file);
    }
    let overrides_dir = plugin_dir.join("overrides");
    if overrides_dir.is_dir() {
        let mut dir_files: Vec<PathBuf> = WalkDir::new(&overrides_dir)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_type().is_file()
                    && e.path()
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .map(|ext| ext.eq_ignore_ascii_case("json"))
                        == Some(true)
            })
            .map(|e| e.into_path())
            .collect();
        dir_files.sort_by(|a, b| {
            a.to_string_lossy()
                .to_ascii_lowercase()
                .cmp(&b.to_string_lossy().to_ascii_lowercase())
        });
        files.extend(dir_files);
    }
    let mut merged = OverrideStore::default();
    for fp in files {
        if let Ok(store) = OverrideStore::load_from_path(&fp) {
            merged.merge_from(&store);
        }
    }
    merged
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportedPackOverrides {
    pub pack_name: String,
    pub file_name: String,
    pub file_path: String,
    pub override_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportOverridesResult {
    pub packs: Vec<ExportedPackOverrides>,
    pub total_exported: usize,
    pub unmatched_count: usize,
    pub pruned_from_central: usize,
    pub output_dir: String,
    pub in_place: bool,
}

/// Split/export overrides from `overrides` into per-pack JSON files matching each scanned pack's
/// actual scene stems.
/// - When `in_place == true`, writes `<pack_root>/SKSE/Plugins/OIconForge/overrides/<CleanPack>.json`.
/// - When `in_place == false`, writes `<out_dir>/SKSE/Plugins/OIconForge/overrides/<CleanPack>.json`.
/// - When `prune_central == true`, removes all exported scene keys from `central_path` (or default
///   `OverrideStore::store_file_path()`), preserving any unmatched keys untouched.
pub fn export_overrides_per_pack(
    lib: &ScannedLibrary,
    overrides: &OverrideStore,
    pack_indices: Option<&[usize]>,
    in_place: bool,
    out_dir: &Path,
    prune_central: bool,
    central_path: Option<&Path>,
) -> Result<ExportOverridesResult> {
    let selected_packs: Vec<usize> = match pack_indices {
        Some(idxs) if !idxs.is_empty() => idxs
            .iter()
            .copied()
            .filter(|&i| i < lib.packs.len())
            .collect(),
        _ => (0..lib.packs.len()).collect(),
    };

    let mut matched_keys: HashSet<String> = HashSet::new();
    let mut exported_packs: Vec<ExportedPackOverrides> = Vec::new();
    let mut total_exported = 0usize;
    let mut used_out_names: HashMap<String, usize> = HashMap::new();

    for pi in selected_packs {
        let pack = &lib.packs[pi];
        let mut pack_scenes: BTreeMap<String, SceneOverride> = BTreeMap::new();
        for sc in lib.scenes.iter().filter(|s| s.pack_index == pi) {
            let ck = canonical_override_key(&sc.stem);
            if let Some(ov) = overrides.get(&sc.stem).or_else(|| overrides.get(&sc.key)) {
                if !ov.is_empty() {
                    pack_scenes.insert(ck.clone(), ov.clone());
                    matched_keys.insert(ck);
                }
            }
        }
        if pack_scenes.is_empty() {
            continue;
        }

        let base_file_name = pack_override_filename(&pack.root_dir);
        let (final_file_name, dest_path) = if in_place {
            let p = pack_override_file_path(&pack.root_dir);
            (base_file_name, p)
        } else {
            let lower = base_file_name.to_ascii_lowercase();
            let entry = used_out_names.entry(lower).or_insert(0);
            *entry += 1;
            let unique_name = if *entry == 1 {
                base_file_name
            } else {
                let stem = base_file_name
                    .strip_suffix(".json")
                    .unwrap_or(&base_file_name);
                format!("{}_{}.json", stem, *entry)
            };
            let p = out_dir
                .join("SKSE")
                .join("Plugins")
                .join("OIconForge")
                .join("overrides")
                .join(&unique_name);
            (unique_name, p)
        };

        let count = pack_scenes.len();
        let store = OverrideStore {
            scenes: pack_scenes,
        };
        store.save_to_path(&dest_path)?;

        total_exported += count;
        exported_packs.push(ExportedPackOverrides {
            pack_name: clean_pack_name(&pack.root_dir),
            file_name: final_file_name,
            file_path: dest_path.to_string_lossy().into_owned(),
            override_count: count,
        });
    }

    let unmatched_count = overrides
        .scenes
        .iter()
        .filter(|(k, v)| !v.is_empty() && !matched_keys.contains(&canonical_override_key(k)))
        .count();

    let mut pruned_from_central = 0usize;
    if prune_central && !matched_keys.is_empty() {
        let cp = central_path
            .map(|p| p.to_path_buf())
            .unwrap_or_else(OverrideStore::store_file_path);
        if cp.is_file() {
            if let Ok(mut central) = OverrideStore::load_from_path(&cp) {
                let before = central.scenes.len();
                central
                    .scenes
                    .retain(|k, _| !matched_keys.contains(&canonical_override_key(k)));
                pruned_from_central = before.saturating_sub(central.scenes.len());
                if pruned_from_central > 0 {
                    let json = serde_json::to_string_pretty(&central)?;
                    write_json_atomic(&cp, &json)?;
                }
            }
        }
    }

    Ok(ExportOverridesResult {
        packs: exported_packs,
        total_exported,
        unmatched_count,
        pruned_from_central,
        output_dir: out_dir.to_string_lossy().into_owned(),
        in_place,
    })
}

#[derive(Debug, Clone)]
pub struct SceneActorMeta {
    pub sex: Sex,
    /// True when the source scene JSON specified `"any"` (or omitted `intendedSex`) before resolution.
    pub is_any_sex: bool,
    pub scale: f32,
    pub offset: ActorOffset,
}

#[derive(Debug, Clone)]
pub struct SceneRecord {
    /// Stable key: `{pack_name}/{rel_json_path}` (forward slashes)
    pub key: String,
    pub pack_index: usize,
    pub pack_name: String,
    pub stem: String,
    pub display_name: String,
    pub json_path: PathBuf,
    /// Relative folder inside `SKSE/Plugins/OStim/scenes` (forward slashes, may be empty)
    pub rel_dir: String,
    pub is_first_scene: bool,
    pub is_hub: bool,
    pub anim_base: String,
    pub actors: Vec<SceneActorMeta>,
    pub tags: Vec<String>,
    pub hkx_paths: Vec<Option<PathBuf>>,
    pub has_all_hkx: bool,
    pub current_json_icon: Option<String>,
    /// Resolved AnimObjects per actor index (e.g. actor 0 -> [AOmagickdildo1, AOmagickdildo2]).
    pub actor_anim_objects: Vec<Vec<AnimObjectRef>>,
    /// OStim in-game `"furniture"` type (e.g. `"chair"`, `"bed"`, `"doublebed"`, `"bench"`, `"table"`, `"wall"`).
    pub furniture: Option<String>,
    /// Top-level OStim scene `"offset"` `[x, y, z, r_deg]` positioning the animation relative to furniture.
    pub scene_offset: [f32; 4],
    /// True when JSON scene or actor `tags` include `"magic"` or `"magick"`.
    pub has_magic_tag: bool,
    /// True when any scene OStim action requires `"penis"` or `"testicles"` (used by `schlong_only_on_interaction`).
    pub has_schlong_interaction: bool,
    /// True when any actor's `.hkx` animation carries an `OStimClimax` Havok annotation.
    pub has_climax_annotation: bool,
    /// Auto-detected OStimNet intent from scene JSON `tags` (`romantic`, `lustful`, `platonic`, `transactional`, `dom`, `aggressive`).
    pub detected_intent: Option<IntentBadge>,
    /// Auto-detected primary explicit activity disambiguator (bottom-right: `V`, `A`, `DP`, `BJ`, `DT`, `FJ`, `GR`, `Cumshot`, `VampireBite`).
    pub detected_activity: Option<ActivityBadge>,
    /// Auto-detected secondary activity disambiguator (stacked above bottom-right) when a scene combines 2+ distinct activities (e.g. `V` + `VampireBite` or `V` + `BJ`).
    pub detected_secondary_activity: Option<ActivityBadge>,
    /// Auto-detected owning animation pack logo key (e.g. `"OStim/anub_pack"`, `"OARE/oare"`, `"MLC/mlc"`).
    pub pack_logo_key: Option<String>,
    /// Pre-decoded owning pack logo rendered into the top-right Pack Badge corner pill.
    pub pack_badge: Option<Arc<PackBadgeIcon>>,
}

impl SceneRecord {
    pub fn anim_object_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for objs in &self.actor_anim_objects {
            for o in objs {
                if !names.iter().any(|n: &String| n.eq_ignore_ascii_case(&o.edid)) {
                    names.push(o.edid.clone());
                }
            }
        }
        names
    }
    pub fn actor_summary(&self) -> String {
        let mut s = String::new();
        for a in &self.actors {
            s.push(match a.sex {
                Sex::Male => 'M',
                Sex::Female => 'F',
                Sex::Unknown => '?',
            });
        }
        format!("{}P {}", self.actors.len(), s)
    }

    pub fn default_male_sos_bend(&self) -> i32 {
        self.actors
            .iter()
            .find(|a| a.sex == Sex::Male)
            .map(|a| a.offset.sos_bend)
            .unwrap_or(0)
    }

    pub fn has_male(&self) -> bool {
        self.actors.iter().any(|a| a.sex == Sex::Male)
    }
}

/// Recursive folder tree mirroring exact on-disk directory hierarchy under `SKSE/Plugins/OStim/scenes`.
#[derive(Debug, Clone)]
pub struct FolderNode {
    pub name: String,
    pub rel_path: String,
    pub subfolders: Vec<FolderNode>,
    pub scene_indices: Vec<usize>,
}

impl FolderNode {
    pub fn collect_all_scene_indices(&self, out: &mut Vec<usize>) {
        out.extend_from_slice(&self.scene_indices);
        for sub in &self.subfolders {
            sub.collect_all_scene_indices(out);
        }
    }
}

#[derive(Debug, Clone)]
pub struct PackInfo {
    pub name: String,
    pub root_dir: PathBuf,
    pub hkx_count: usize,
    pub root_folder: FolderNode,
    /// When `scan_root` is an MO2 `mods/` folder, `Some(true)` if enabled in the active profile,
    /// `Some(false)` if disabled/unlisted; `None` for non-MO2 folders.
    pub mo2_enabled: Option<bool>,
}

#[derive(Debug, Default)]
pub struct ScannedLibrary {
    pub packs: Vec<PackInfo>,
    pub scenes: Vec<SceneRecord>,
    pub mo2: Option<Mo2LibraryInfo>,
}

#[derive(Debug, Deserialize)]
struct RawSceneJson {
    #[serde(default)]
    name: String,
    #[serde(default, alias = "modPack", alias = "Modpack", alias = "ModPack")]
    modpack: String,
    #[serde(default)]
    origin: Option<String>,
    #[serde(default)]
    destination: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    furniture: Option<String>,
    #[serde(default)]
    offset: Option<RawOffset>,
    #[serde(default)]
    navigations: Vec<serde_json::Value>,
    #[serde(default)]
    speeds: Vec<RawSpeed>,
    #[serde(default)]
    actors: Vec<RawActor>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    actions: Vec<RawAction>,
    #[serde(rename = "noRandomSelection", default)]
    no_random_selection: bool,
}

#[derive(Debug, Deserialize)]
struct RawAction {
    #[serde(rename = "type", default)]
    action_type: String,
}

#[derive(Debug, Deserialize)]
struct RawSpeed {
    #[serde(default)]
    animation: String,
}

#[derive(Debug, Deserialize)]
struct RawActor {
    #[serde(rename = "intendedSex", default)]
    intended_sex: String,
    #[serde(default = "default_one")]
    scale: f32,
    #[serde(rename = "animationIndex", default)]
    animation_index: Option<usize>,
    #[serde(default)]
    offset: Option<RawOffset>,
    #[serde(rename = "sosBend", default)]
    sos_bend: Option<i32>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
struct RawOffset {
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    z: f32,
    #[serde(default)]
    r: f32,
}

fn default_one() -> f32 {
    1.0
}

pub fn strip_bom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

fn parse_sex(s: &str) -> Sex {
    match s.to_ascii_lowercase().as_str() {
        "female" | "f" => Sex::Female,
        "male" | "m" => Sex::Male,
        _ => Sex::Unknown,
    }
}

/// Sanitize a pack folder name into a clean folder segment (e.g. `"Anubs Deployed"` -> `"Anubs"`).
pub fn clean_pack_name(pack_dir: &Path) -> String {
    let raw = pack_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Pack");
    let trimmed = raw
        .strip_suffix(" Deployed")
        .or_else(|| raw.strip_suffix("_Deployed"))
        .unwrap_or(raw)
        .trim();
    if trimmed.is_empty() {
        raw.to_string()
    } else {
        trimmed.to_string()
    }
}

fn index_hkx_in_dir(meshes_dir: &Path) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    if !meshes_dir.is_dir() {
        return map;
    }
    for entry in WalkDir::new(meshes_dir).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file() {
            if let Some(name) = entry.file_name().to_str() {
                if name.to_ascii_lowercase().ends_with(".hkx") {
                    map.insert(name.to_ascii_lowercase(), entry.into_path());
                }
            }
        }
    }
    map
}

fn is_pack_root(dir: &Path) -> bool {
    dir.join("SKSE").join("Plugins").join("OStim").join("scenes").is_dir()
}

/// Discover all OStim animation packs under `scan_root` (works on a single pack, an MO2 `mods/`
/// directory, or a workspace like `OStim Packs/` with `<Pack>/<Pack> Deployed`).
pub fn discover_pack_roots(scan_root: &Path) -> Vec<PathBuf> {
    if !scan_root.is_dir() {
        return Vec::new();
    }
    if is_pack_root(scan_root) {
        return vec![scan_root.to_path_buf()];
    }

    let skip_names = ["release", "source", "fomod", "target", ".git", "forged_icons"];
    let mut found = Vec::new();

    if let Ok(rd1) = fs::read_dir(scan_root) {
        for e1 in rd1.flatten() {
            let p1 = e1.path();
            if !p1.is_dir() {
                continue;
            }
            let n1 = e1.file_name().to_string_lossy().to_ascii_lowercase();
            if skip_names.iter().any(|&s| n1 == s) {
                continue;
            }
            if is_pack_root(&p1) {
                found.push(p1);
                continue;
            }
            // Depth 2 (e.g. `Anubs\Anubs Deployed`)
            if let Ok(rd2) = fs::read_dir(&p1) {
                for e2 in rd2.flatten() {
                    let p2 = e2.path();
                    if !p2.is_dir() {
                        continue;
                    }
                    let n2 = e2.file_name().to_string_lossy().to_ascii_lowercase();
                    if skip_names.iter().any(|&s| n2 == s) {
                        continue;
                    }
                    if is_pack_root(&p2) {
                        found.push(p2);
                    }
                }
            }
        }
    }
    found.sort();
    found
}

/// Fast depth-1 pack discovery for an MO2 `mods/` folder (every MO2 mod mounts directly as `Data/`).
fn discover_mo2_pack_roots(mods_dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Ok(rd) = fs::read_dir(mods_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() && is_pack_root(&p) {
                found.push(p);
            }
        }
    }
    found.sort_by(|a, b| {
        let na = a
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let nb = b
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        na.cmp(&nb)
    });
    found
}

/// Scan all packs under `scan_root`, building the exact recursive folder hierarchy per pack
/// and resolving `.hkx` files and AnimObjects across the entire scanned MO2 virtual filesystem
/// (so patch / scenes-only mods seamlessly find `.hkx` & AnimObjects in sibling base packs).
pub fn scan_library(scan_root: &Path) -> ScannedLibrary {
    scan_library_with_options(scan_root, None, Mo2ModFilter::All, None)
}

/// Like `scan_library`, also falling back to sibling animation-only mods under `scan_root`
/// and optional `extra_mods_root` when any scenes still have unresolved `.hkx` animations.
pub fn scan_library_with_mods(scan_root: &Path, extra_mods_root: Option<&Path>) -> ScannedLibrary {
    scan_library_with_options(scan_root, extra_mods_root, Mo2ModFilter::All, None)
}

/// Full library scan with optional MO2 `modlist.txt` profile detection and enabled/disabled filtering.
pub fn scan_library_with_options(
    scan_root: &Path,
    extra_mods_root: Option<&Path>,
    mo2_filter: Mo2ModFilter,
    mo2_profile: Option<&str>,
) -> ScannedLibrary {
    use rayon::prelude::*;

    let scan_mo2 = detect_mo2_for_mods_dir(scan_root, mo2_profile);
    let all_pack_roots = if scan_mo2.is_some() {
        discover_mo2_pack_roots(scan_root)
    } else {
        discover_pack_roots(scan_root)
    };

    let mut enabled_pack_count = 0usize;
    let mut disabled_pack_count = 0usize;
    let pack_roots: Vec<PathBuf> = if let Some(ref mo2) = scan_mo2 {
        let mut filtered = Vec::with_capacity(all_pack_roots.len());
        for p in all_pack_roots {
            if mo2.is_mod_enabled(&p) {
                enabled_pack_count += 1;
            } else {
                disabled_pack_count += 1;
            }
            if mo2.matches_filter(&p, mo2_filter) {
                filtered.push(p);
            }
        }
        filtered
    } else {
        all_pack_roots
    };

    let mut animobj_index = AnimObjIndex::build(&pack_roots);

    // Index every pack's `.hkx` files in parallel, then merge into a cross-pack VFS lookup map
    // (respecting MO2 priority order when scanning an MO2 `mods/` folder).
    let pack_hkx_maps: Vec<HashMap<String, PathBuf>> = pack_roots
        .par_iter()
        .map(|root| index_hkx_in_dir(&root.join("meshes")))
        .collect();

    let mut vfs_order: Vec<usize> = (0..pack_roots.len()).collect();
    if let Some(ref mo2) = scan_mo2 {
        vfs_order.sort_by(|&a, &b| {
            let ea = mo2.is_mod_enabled(&pack_roots[a]);
            let eb = mo2.is_mod_enabled(&pack_roots[b]);
            eb.cmp(&ea)
                .then_with(|| mo2.priority_rank(&pack_roots[a]).cmp(&mo2.priority_rank(&pack_roots[b])))
        });
    }

    let mut global_hkx_index: HashMap<String, PathBuf> = HashMap::new();
    for &idx in &vfs_order {
        for (k, v) in &pack_hkx_maps[idx] {
            global_hkx_index.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }

    let schlong_actions = load_schlong_interaction_actions_for_roots(
        scan_root,
        extra_mods_root,
        &pack_roots,
    );

    let mut lib = ScannedLibrary {
        packs: Vec::with_capacity(pack_roots.len()),
        scenes: Vec::new(),
        mo2: scan_mo2
            .as_ref()
            .map(|m| m.into_library_info(mo2_filter, enabled_pack_count, disabled_pack_count)),
    };

    let mut pack_logo_inputs: Vec<PackLogoSceneInput> = Vec::new();
    let mut icon_search_roots: Vec<PathBuf> = Vec::new();
    for idx in &vfs_order {
        icon_search_roots.push(pack_roots[*idx].clone());
    }
    for (pack_index, root_dir) in pack_roots.iter().enumerate() {
        let pack_name = clean_pack_name(root_dir);
        let scenes_dir = root_dir.join("SKSE").join("Plugins").join("OStim").join("scenes");
        let hkx_index = &pack_hkx_maps[pack_index];
        let hkx_count = hkx_index.len();
        let mo2_enabled = scan_mo2.as_ref().map(|m| m.is_mod_enabled(root_dir));

        let root_folder = scan_folder_recursive(
            &scenes_dir,
            &scenes_dir,
            pack_index,
            &pack_name,
            hkx_index,
            &global_hkx_index,
            &animobj_index,
            &schlong_actions,
            &mut lib.scenes,
            &mut pack_logo_inputs,
        );

        lib.packs.push(PackInfo {
            name: pack_name,
            root_dir: root_dir.clone(),
            hkx_count,
            root_folder,
            mo2_enabled,
        });
    }

    // If any scenes STILL have missing `.hkx` files (e.g., an OStim patch mod whose base animation
    // pack has `meshes/0SA` or `meshes/actors/character/animations` without its own OStim scenes),
    // scan animation subdirs of sibling mods under `scan_root` (and `extra_mods_root`) to backfill.
    let any_missing = lib.scenes.iter().any(|s| !s.has_all_hkx);
    if any_missing {
        let pack_set: std::collections::HashSet<&PathBuf> = pack_roots.iter().collect();
        let mut sibling_anim_dirs = Vec::new();
        let mut sibling_mod_roots = Vec::new();
        let mut roots_to_check: Vec<&Path> = vec![scan_root];
        // If user scanned a single patch mod folder directly, also check its parent MO2 `mods/` folder
        if pack_roots.len() == 1 && pack_roots[0] == scan_root {
            if let Some(parent) = scan_root.parent() {
                if parent.is_dir() {
                    roots_to_check.push(parent);
                }
            }
        }
        if let Some(em) = extra_mods_root {
            if em != scan_root && em.is_dir() && !roots_to_check.contains(&em) {
                roots_to_check.push(em);
            }
        }
        for root in roots_to_check {
            let root_mo2_owned = if root == scan_root {
                None
            } else {
                detect_mo2_for_mods_dir(root, None)
            };
            let root_mo2 = if root == scan_root {
                scan_mo2.as_ref()
            } else {
                root_mo2_owned.as_ref()
            };
            let restrict_to_enabled = root == scan_root && mo2_filter == Mo2ModFilter::EnabledOnly;

            let mut candidate_dirs: Vec<PathBuf> = Vec::new();
            if let Ok(rd) = fs::read_dir(root) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if !p.is_dir() || pack_set.contains(&p) {
                        continue;
                    }
                    if restrict_to_enabled {
                        if let Some(m) = root_mo2 {
                            if !m.is_mod_enabled(&p) {
                                continue;
                            }
                        }
                    }
                    candidate_dirs.push(p);
                }
            }
            if let Some(m) = root_mo2 {
                m.sort_by_vfs_priority(&mut candidate_dirs, true);
            }

            for p in candidate_dirs {
                let meshes = p.join("meshes");
                if !meshes.is_dir() {
                    continue;
                }
                // If sibling is itself an OStim pack, index its whole `meshes/`; otherwise only animation subdirs
                if is_pack_root(&p) {
                    sibling_anim_dirs.push(meshes);
                    sibling_mod_roots.push(p);
                } else {
                    let mut matched_any = false;
                    for sub in [
                        meshes.join("0SA"),
                        meshes.join("OCR_animations"),
                        meshes.join("actors").join("character").join("animations"),
                    ] {
                        if sub.is_dir() {
                            sibling_anim_dirs.push(sub);
                            matched_any = true;
                        }
                    }
                    if matched_any {
                        sibling_mod_roots.push(p);
                    }
                }
            }
        }
        if !sibling_anim_dirs.is_empty() {
            animobj_index.extend_event_mappings_from_roots(&sibling_mod_roots);
            let extra_maps: Vec<HashMap<String, PathBuf>> = sibling_anim_dirs
                .par_iter()
                .map(|d| index_hkx_in_dir(d))
                .collect();
            for m in extra_maps {
                for (k, v) in m {
                    global_hkx_index.entry(k).or_insert(v);
                }
            }
            for scene in &mut lib.scenes {
                if scene.has_all_hkx {
                    continue;
                }
                let actor_count = scene.actors.len();
                for idx in 0..actor_count {
                    if scene.hkx_paths[idx].is_some() {
                        continue;
                    }
                    scene.hkx_paths[idx] = resolve_actor_hkx(
                        scene.pack_index,
                        &scene.anim_base,
                        idx,
                        actor_count,
                        &pack_hkx_maps[scene.pack_index],
                        &global_hkx_index,
                        &animobj_index,
                    );
                }
                scene.has_all_hkx = scene.hkx_paths.iter().all(|p| p.is_some());
            }
        }
    }

    // Detect OStimClimax Havok annotations in parallel across all unique resolved HKX files
    // (fast ASCII byte reject skips ~90% of files without parsing packfile headers).
    {
        use rayon::prelude::*;
        let mut unique_hkx: Vec<PathBuf> = lib
            .scenes
            .iter()
            .flat_map(|s| s.hkx_paths.iter().flatten().cloned())
            .collect();
        unique_hkx.sort();
        unique_hkx.dedup();
        let climax_map: HashMap<PathBuf, bool> = unique_hkx
            .into_par_iter()
            .map(|p| {
                let hit = hkx_has_ostim_climax(&p);
                (p, hit)
            })
            .collect();
        for scene in &mut lib.scenes {
            scene.has_climax_annotation = scene
                .hkx_paths
                .iter()
                .flatten()
                .any(|p| climax_map.get(p).copied().unwrap_or(false));
        }
    }

    // Detect each scene's owning animation pack main logo (.dds) across scanned packs & sibling mods
    {
        if let Some(em) = extra_mods_root {
            if em.is_dir() && !icon_search_roots.contains(&em.to_path_buf()) {
                icon_search_roots.push(em.to_path_buf());
                if let Ok(rd) = fs::read_dir(em) {
                    for ent in rd.flatten() {
                        let p = ent.path();
                        if p.is_dir()
                            && p.join("Interface").join("OStim").join("icons").is_dir()
                            && !icon_search_roots.contains(&p)
                        {
                            icon_search_roots.push(p);
                        }
                    }
                }
            }
        }
        let find_icon_dds = |icon_rel: &str| -> Option<PathBuf> {
            let clean = icon_rel.trim().replace('\\', "/");
            let trimmed = clean.trim_matches('/');
            if trimmed.is_empty() {
                return None;
            }
            for root in &icon_search_roots {
                let mut p = root.join("Interface").join("OStim").join("icons");
                for seg in trimmed.split('/') {
                    if !seg.is_empty() {
                        p.push(seg);
                    }
                }
                let p = append_dds_ext(p);
                if p.is_file() {
                    return Some(p);
                }
            }
            None
        };

        let resolved_logos =
            resolve_pack_logo_icons(&pack_logo_inputs, |ic| find_icon_dds(ic).is_some());
        let mut decoded_cache: HashMap<String, Option<Arc<PackBadgeIcon>>> = HashMap::new();
        for scene in &mut lib.scenes {
            let id_l = scene.stem.to_ascii_lowercase();
            if let Some(icon_key) = resolved_logos.get(&id_l) {
                let key_low = icon_key.to_ascii_lowercase();
                let decoded = decoded_cache
                    .entry(key_low)
                    .or_insert_with(|| {
                        let dds_path = find_icon_dds(icon_key)?;
                        let (w, h, rgba) = dds::read_dds_rgba(&dds_path).ok()?;
                        PackBadgeIcon::from_rgba(w, h, rgba).map(Arc::new)
                    })
                    .clone();
                if let Some(badge) = decoded {
                    scene.pack_logo_key = Some(icon_key.clone());
                    scene.pack_badge = Some(badge);
                }
            }
        }
    }

    lib
}

fn resolve_actor_hkx(
    pack_index: usize,
    anim_base: &str,
    actor_idx: usize,
    actor_count: usize,
    pack_hkx: &HashMap<String, PathBuf>,
    global_hkx: &HashMap<String, PathBuf>,
    animobj_index: &AnimObjIndex,
) -> Option<PathBuf> {
    let event_with_idx = format!("{}_{}", anim_base, actor_idx).to_ascii_lowercase();
    let direct_with_idx = format!("{}.hkx", event_with_idx);
    let mapped_with_idx = animobj_index.resolve_event_hkx_filename(pack_index, &event_with_idx);
    let base_lower = anim_base.to_ascii_lowercase();
    let direct_solo = if actor_count == 1 || actor_idx == 0 {
        Some(format!("{}.hkx", base_lower))
    } else {
        None
    };
    let mapped_solo = if actor_count == 1 || actor_idx == 0 {
        animobj_index.resolve_event_hkx_filename(pack_index, &base_lower)
    } else {
        None
    };

    // 1. Prefer the owning pack's own meshes first
    if let Some(p) = pack_hkx.get(&direct_with_idx) {
        return Some(p.clone());
    }
    if let Some(mf) = mapped_with_idx {
        if let Some(p) = pack_hkx.get(mf) {
            return Some(p.clone());
        }
    }
    if let Some(ref solo) = direct_solo {
        if let Some(p) = pack_hkx.get(solo) {
            return Some(p.clone());
        }
    }
    if let Some(ms) = mapped_solo {
        if let Some(p) = pack_hkx.get(ms) {
            return Some(p.clone());
        }
    }

    // 2. Fall back to cross-pack global VFS index (for MO2 patch/scenes-only/addon mods)
    if let Some(p) = global_hkx.get(&direct_with_idx) {
        return Some(p.clone());
    }
    if let Some(mf) = mapped_with_idx {
        if let Some(p) = global_hkx.get(mf) {
            return Some(p.clone());
        }
    }
    if let Some(ref solo) = direct_solo {
        if let Some(p) = global_hkx.get(solo) {
            return Some(p.clone());
        }
    }
    if let Some(ms) = mapped_solo {
        if let Some(p) = global_hkx.get(ms) {
            return Some(p.clone());
        }
    }
    None
}

#[derive(Debug, Default, Deserialize)]
struct RawOStimActionRole {
    #[serde(default)]
    requirements: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RawOStimActionDef {
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    actor: Option<RawOStimActionRole>,
    #[serde(default)]
    target: Option<RawOStimActionRole>,
    #[serde(default)]
    performer: Option<RawOStimActionRole>,
}

/// Scan `SKSE/Plugins/OStim/actions/**/*.json` across `scan_root`, `extra_mods_root`, and scanned
/// packs to collect lowercase OStim action IDs/aliases that require `penis` or `testicles`.
/// Falls back to built-in OStim penile action names when no `OStim/actions/` directory is present.
fn load_schlong_interaction_actions_for_roots(
    scan_root: &Path,
    extra_mods_root: Option<&Path>,
    pack_roots: &[PathBuf],
) -> HashSet<String> {
    let mut action_dirs: Vec<PathBuf> = Vec::new();
    let mut push_if_dir = |root: &Path| {
        let d = root
            .join("SKSE")
            .join("Plugins")
            .join("OStim")
            .join("actions");
        if d.is_dir() && !action_dirs.contains(&d) {
            action_dirs.push(d);
        }
    };

    for pr in pack_roots {
        push_if_dir(pr);
    }
    for root in [Some(scan_root), extra_mods_root].into_iter().flatten() {
        if !root.is_dir() {
            continue;
        }
        push_if_dir(root);
        if let Ok(rd) = fs::read_dir(root) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    push_if_dir(&p);
                }
            }
        }
    }

    let mut out = HashSet::new();
    let mut def_count = 0usize;

    for actions_dir in action_dirs {
        for entry in WalkDir::new(&actions_dir).into_iter().filter_map(|e| e.ok()) {
            if !entry.file_type().is_file() {
                continue;
            }
            let p = entry.path();
            if p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("json"))
                != Some(true)
            {
                continue;
            }
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Ok(raw) = fs::read_to_string(p) else {
                continue;
            };
            let Ok(def) = serde_json::from_str::<RawOStimActionDef>(strip_bom(&raw)) else {
                continue;
            };
            def_count += 1;
            let has_penis_req = [&def.actor, &def.target, &def.performer]
                .iter()
                .filter_map(|r| r.as_ref())
                .flat_map(|r| r.requirements.iter())
                .any(|req| {
                    let rl = req.trim();
                    rl.eq_ignore_ascii_case("penis") || rl.eq_ignore_ascii_case("testicles")
                });
            if has_penis_req {
                out.insert(stem.to_ascii_lowercase());
                for alias in &def.aliases {
                    let al = alias.trim().to_ascii_lowercase();
                    if !al.is_empty() {
                        out.insert(al);
                    }
                }
            }
        }
    }

    if def_count == 0 {
        for &builtin in &[
            "vaginalsex",
            "analsex",
            "blowjob",
            "deepthroating",
            "deepthroat",
            "penilelicking",
            "lickingpenis",
            "handjob",
            "boobjob",
            "footjob",
            "thighjob",
            "buttjob",
            "tailjob",
            "grindingpenis",
            "malemasturbation",
            "facial",
            "cumonbutt",
            "cumonchest",
            "cumonvulva",
            "cumonface",
            "cumonstomach",
            "cumonback",
            "cumonfeet",
            "cumonthighs",
            "cumonmouth",
            "rubbingpenisagainstface",
            "rubbingpenisagainstvulva",
            "rubbingpenisagainstbutt",
            "rubbingpenisagainstbreasts",
            "suckingtesticles",
            "lickingtesticles",
            "fondlingtesticles",
            "penisslap",
            "gloryhole",
            "spitroast",
            "doublepenetration",
            "dp",
        ] {
            out.insert(builtin.to_string());
        }
    }
    out
}

/// Compute effective `show_schlong` honoring `AppConfig::include_schlong`, `schlong_only_on_interaction`,
/// explicit per-scene `show_schlong` override, and manual `sosBend` overrides (matching SKSE plugin).
pub fn effective_show_schlong(
    cfg: &AppConfig,
    scene: &SceneRecord,
    ov_show_schlong: Option<bool>,
    has_bend_override: bool,
) -> bool {
    if let Some(explicit) = ov_show_schlong {
        return explicit;
    }
    if !cfg.include_schlong {
        return false;
    }
    if cfg.schlong_only_on_interaction {
        scene.has_schlong_interaction || has_bend_override
    } else {
        true
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_folder_recursive(
    scenes_root: &Path,
    dir: &Path,
    pack_index: usize,
    pack_name: &str,
    hkx_index: &HashMap<String, PathBuf>,
    global_hkx_index: &HashMap<String, PathBuf>,
    animobj_index: &AnimObjIndex,
    schlong_actions: &HashSet<String>,
    scenes_out: &mut Vec<SceneRecord>,
    pack_logo_inputs: &mut Vec<PackLogoSceneInput>,
) -> FolderNode {
    let rel_path = dir
        .strip_prefix(scenes_root)
        .unwrap_or(Path::new(""))
        .to_string_lossy()
        .replace('\\', "/");
    let name = if rel_path.is_empty() {
        pack_name.to_string()
    } else {
        dir.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string()
    };

    let mut subdirs = Vec::new();
    let mut json_files = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                subdirs.push(p);
            } else if p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("json"))
                == Some(true)
            {
                json_files.push(p);
            }
        }
    }
    subdirs.sort();
    json_files.sort();

    let mut subfolders = Vec::new();
    for sd in subdirs {
        let node = scan_folder_recursive(
            scenes_root,
            &sd,
            pack_index,
            pack_name,
            hkx_index,
            global_hkx_index,
            animobj_index,
            schlong_actions,
            scenes_out,
            pack_logo_inputs,
        );
        if !node.scene_indices.is_empty() || !node.subfolders.is_empty() {
            subfolders.push(node);
        }
    }

    let mut scene_indices = Vec::new();
    for jp in json_files {
        if let Some(rec) = parse_scene_record(
            scenes_root,
            &jp,
            pack_index,
            pack_name,
            hkx_index,
            global_hkx_index,
            animobj_index,
            schlong_actions,
            pack_logo_inputs,
        ) {
            let idx = scenes_out.len();
            scenes_out.push(rec);
            scene_indices.push(idx);
        }
    }

    FolderNode {
        name,
        rel_path,
        subfolders,
        scene_indices,
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_scene_record(
    scenes_root: &Path,
    json_path: &Path,
    pack_index: usize,
    pack_name: &str,
    hkx_index: &HashMap<String, PathBuf>,
    global_hkx_index: &HashMap<String, PathBuf>,
    animobj_index: &AnimObjIndex,
    schlong_actions: &HashSet<String>,
    pack_logo_inputs: &mut Vec<PackLogoSceneInput>,
) -> Option<SceneRecord> {
    let raw = fs::read_to_string(json_path).ok()?;
    let scene: RawSceneJson = serde_json::from_str(strip_bom(&raw)).ok()?;
    let anim_base = scene
        .speeds
        .first()
        .map(|s| s.animation.clone())
        .unwrap_or_default();

    let stem = json_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&anim_base)
        .to_string();

    // Feed EVERY parsed JSON (including hubs/idles/transitions) into the pack-logo graph resolver
    {
        let is_hub_or_idle = scene.no_random_selection
            || scene.tags.iter().any(|t| {
                t.eq_ignore_ascii_case("idle") || t.eq_ignore_ascii_case("hub")
            })
            || stem.to_ascii_lowercase().ends_with("hub")
            || stem.to_ascii_lowercase().ends_with("idle");
        let mut navs = Vec::with_capacity(scene.navigations.len() + 1);
        let top_orig = scene.origin.clone().unwrap_or_default();
        let top_dest = scene.destination.clone().unwrap_or_default();
        if !top_orig.trim().is_empty() || !top_dest.trim().is_empty() {
            navs.push(PackLogoNavInput {
                origin: top_orig,
                destination: top_dest,
                icon: scene.icon.clone().unwrap_or_default(),
                priority: 0,
            });
        }
        for n in &scene.navigations {
            let origin = n
                .get("origin")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let destination = n
                .get("destination")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let icon = n
                .get("icon")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let priority = n
                .get("priority")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32;
            navs.push(PackLogoNavInput {
                origin,
                destination,
                icon,
                priority,
            });
        }
        pack_logo_inputs.push(PackLogoSceneInput {
            id_lower: stem.to_ascii_lowercase(),
            modpack: scene.modpack.clone(),
            is_hub_or_idle,
            navigations: navs,
        });
    }

    if anim_base.is_empty() || scene.actors.is_empty() {
        return None;
    }
    let rel_dir = json_path
        .parent()
        .and_then(|p| p.strip_prefix(scenes_root).ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    let key = if rel_dir.is_empty() {
        format!("{}/{}", pack_name, stem)
    } else {
        format!("{}/{}/{}", pack_name, rel_dir, stem)
    };

    let has_origin = scene.origin.is_some()
        || scene
            .navigations
            .iter()
            .any(|n| n.get("origin").is_some() && n.get("destination").is_none());
    let is_hub = scene.no_random_selection
        && scene.tags.iter().any(|t| t.eq_ignore_ascii_case("idle"));
    let is_first_scene = has_origin && !is_hub;

    let current_json_icon = scene
        .navigations
        .iter()
        .find(|n| n.get("origin").is_some() && n.get("destination").is_none())
        .and_then(|n| n.get("icon"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| scene.icon.clone());

    let actor_count = scene.actors.len();
    let mut actors = Vec::with_capacity(actor_count);
    let mut hkx_paths = Vec::with_capacity(actor_count);
    let mut actor_anim_objects = Vec::with_capacity(actor_count);
    let mut raw_sexes = Vec::with_capacity(actor_count);
    let mut has_sos_bend = Vec::with_capacity(actor_count);
    let mut scales = Vec::with_capacity(actor_count);
    for (idx, a) in scene.actors.iter().enumerate() {
        let anim_idx = a.animation_index.unwrap_or(idx);
        let stem_key = format!("{}_{}", anim_base, anim_idx).to_ascii_lowercase();
        let resolved_hkx = resolve_actor_hkx(
            pack_index,
            &anim_base,
            anim_idx,
            actor_count,
            hkx_index,
            global_hkx_index,
            animobj_index,
        );
        let mut objs = animobj_index.resolve_for_hkx(pack_index, &stem_key);
        if objs.is_empty() {
            if let Some(ref hp) = resolved_hkx {
                if let Some(hstem) = hp.file_stem().and_then(|s| s.to_str()) {
                    objs = animobj_index.resolve_for_hkx(pack_index, &hstem.to_ascii_lowercase());
                }
            }
        }
        hkx_paths.push(resolved_hkx);
        actor_anim_objects.push(objs);
        let off = a.offset.as_ref();
        let parsed_sex = parse_sex(&a.intended_sex);
        raw_sexes.push(parsed_sex);
        has_sos_bend.push(a.sos_bend.is_some());
        scales.push(a.scale);
        actors.push(SceneActorMeta {
            sex: parsed_sex,
            is_any_sex: parsed_sex == Sex::Unknown,
            scale: a.scale,
            offset: ActorOffset {
                x: off.map(|o| o.x).unwrap_or(0.0),
                y: off.map(|o| o.y).unwrap_or(0.0),
                z: off.map(|o| o.z).unwrap_or(0.0),
                r_deg: off.map(|o| o.r).unwrap_or(0.0),
                scale: a.scale,
                sos_bend: a.sos_bend.unwrap_or(0),
                schlong_scale: 1.3,
            },
        });
    }
    resolve_unknown_actor_sexes(&mut raw_sexes, &has_sos_bend, &scales);
    for (a, resolved_sex) in actors.iter_mut().zip(raw_sexes.into_iter()) {
        a.sex = resolved_sex;
    }
    let has_all_hkx = hkx_paths.iter().all(|p| p.is_some());
    let furniture = scene
        .furniture
        .as_deref()
        .map(normalize_furniture_type)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let scene_offset = scene
        .offset
        .as_ref()
        .map(|o| [o.x, o.y, o.z, o.r])
        .unwrap_or([0.0; 4]);
    let is_magic_kw = |t: &str| {
        let s = t.trim();
        s.eq_ignore_ascii_case("magic") || s.eq_ignore_ascii_case("magick")
    };
    let has_magic_tag = scene.tags.iter().any(|t| is_magic_kw(t))
        || scene
            .actors
            .iter()
            .any(|a| a.tags.iter().any(|t| is_magic_kw(t)));
    let detected_intent = IntentBadge::detect_from_tags(&scene.tags);
    let action_types: Vec<String> = scene
        .actions
        .iter()
        .map(|a| a.action_type.clone())
        .collect();
    let has_schlong_interaction = action_types
        .iter()
        .any(|a| schlong_actions.contains(&a.trim().to_ascii_lowercase()));
    let (detected_activity, detected_secondary_activity) =
        ActivityBadge::detect_pair_from_actions(&action_types);

    Some(SceneRecord {
        key,
        pack_index,
        pack_name: pack_name.to_string(),
        stem: stem.clone(),
        display_name: if scene.name.is_empty() { stem } else { scene.name },
        json_path: json_path.to_path_buf(),
        rel_dir,
        is_first_scene,
        is_hub,
        anim_base,
        actors,
        tags: scene.tags,
        hkx_paths,
        has_all_hkx,
        current_json_icon,
        actor_anim_objects,
        furniture,
        scene_offset,
        has_magic_tag,
        has_schlong_interaction,
        has_climax_annotation: false,
        detected_intent,
        detected_activity,
        detected_secondary_activity,
        pack_logo_key: None,
        pack_badge: None,
    })
}

/// Compute the OStim icon reference path (relative to `Interface/OStim/icons/`, no extension)
/// for any style slug (built-in theme slug or custom style ID).
pub fn compute_icon_ref_for_slug(scene: &SceneRecord, style_slug: &str) -> String {
    if scene.rel_dir.is_empty() {
        format!("OIconForge/{}/{}/{}", style_slug, scene.pack_name, scene.stem)
    } else {
        format!(
            "OIconForge/{}/{}/{}/{}",
            style_slug, scene.pack_name, scene.rel_dir, scene.stem
        )
    }
}

/// Compute the OStim icon reference path (relative to `Interface/OStim/icons/`, no extension).
pub fn compute_icon_ref(scene: &SceneRecord, theme: MeshTheme) -> String {
    compute_icon_ref_for_slug(scene, theme.slug())
}

/// Compute the target `.dds` file path on disk for a scene and style slug under `cfg`.
pub fn compute_dds_path_for_slug(
    scene: &SceneRecord,
    pack_root: &Path,
    style_slug: &str,
    cfg: &AppConfig,
) -> PathBuf {
    let icon_rel = compute_icon_ref_for_slug(scene, style_slug);
    let root = if cfg.write_into_pack_dir {
        pack_root.to_path_buf()
    } else {
        cfg.output_root.clone()
    };
    let mut base = root.join("Interface").join("OStim").join("icons");
    for part in icon_rel.split('/') {
        if !part.is_empty() {
            base.push(part);
        }
    }
    append_dds_ext(base)
}

/// Compute the target `.dds` file path on disk for a scene and theme under `cfg`.
pub fn compute_dds_path(
    scene: &SceneRecord,
    pack_root: &Path,
    theme: MeshTheme,
    cfg: &AppConfig,
) -> PathBuf {
    compute_dds_path_for_slug(scene, pack_root, theme.slug(), cfg)
}

/// Load all actor HKX clips for a single scene (cached in GUI for 60 FPS scrubbing & orbiting).
pub fn load_scene_clips(scene: &SceneRecord) -> Result<Vec<AnimationClip>> {
    let mut clips = Vec::with_capacity(scene.hkx_paths.len());
    for (idx, opt_path) in scene.hkx_paths.iter().enumerate() {
        let p = opt_path.as_ref().ok_or_else(|| {
            anyhow!("Missing HKX for actor {} ({}_{}.hkx)", idx, scene.anim_base, idx)
        })?;
        clips.push(load_animation(p)?);
    }
    Ok(clips)
}

/// Evaluate all actors in a scene from already-loaded `AnimationClip`s at `time_norm`.
pub fn pose_scene_from_clips(
    skel: &Skeleton,
    scene: &SceneRecord,
    clips: &[AnimationClip],
    time_norm: f32,
    schlong_scale: f32,
    legacy_sos_bend_override: Option<i32>,
    actor_sos_bends: Option<&BTreeMap<usize, i32>>,
) -> Result<Vec<PosedActor>> {
    let mut posed = Vec::with_capacity(scene.actors.len());
    for (idx, a) in scene.actors.iter().enumerate() {
        let clip = clips
            .get(idx)
            .ok_or_else(|| anyhow!("Missing animation clip for actor {}", idx))?;
        let mut offset = a.offset;
        // Match OStim Standalone (`Graph/Node.cpp`: `actor.offset += offset;`):
        // top-level scene `offset` is merged component-wise into every actor's `offset`
        // before `Thread::alignActor` positions them in the furniture/thread center frame.
        offset.x += scene.scene_offset[0];
        offset.y += scene.scene_offset[1];
        offset.z += scene.scene_offset[2];
        offset.r_deg += scene.scene_offset[3];
        offset.scale = a.scale;
        offset.schlong_scale = schlong_scale;
        if a.sex == Sex::Male {
            if let Some(&bend) = actor_sos_bends.and_then(|m| m.get(&idx)) {
                offset.sos_bend = bend;
            } else if let Some(bend) = legacy_sos_bend_override {
                offset.sos_bend = bend;
            }
        }
        posed.push(evaluate_actor_pose(skel, clip, time_norm, idx, a.sex, offset)?);
    }
    Ok(posed)
}

/// Load all cached AnimObject meshes for a scene when enabled, skipping any per-scene hidden EDIDs.
pub fn resolve_scene_prop_meshes(
    scene: &SceneRecord,
    cache: &AnimObjMeshCache,
    enabled: bool,
    hidden_edids: &[String],
) -> Vec<(Arc<AnimObjectMesh>, usize)> {
    if !enabled {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (actor_idx, objs) in scene.actor_anim_objects.iter().enumerate() {
        for obj in objs {
            if hidden_edids
                .iter()
                .any(|h| h.eq_ignore_ascii_case(&obj.edid))
            {
                continue;
            }
            if let Some(mesh) = cache.get_or_load(&obj.nif_path) {
                out.push((mesh, actor_idx));
            }
        }
    }
    out
}

/// Resolve optional in-game Skyrim furniture mesh for a scene when enabled.
pub fn resolve_scene_furniture_mesh(
    scene: &SceneRecord,
    cache: &FurnitureMeshCache,
    enabled: bool,
) -> Option<Arc<FurnitureMesh>> {
    if !enabled {
        return None;
    }
    let ftype = scene.furniture.as_deref()?;
    cache.get_for_type(ftype)
}

/// Render and write `.dds` (and optional `.png`) icons for one scene across all requested `themes`.
#[allow(clippy::too_many_arguments)]
pub fn forge_scene_for_themes(
    skel: &Skeleton,
    female: &CharacterMeshSet,
    male: &CharacterMeshSet,
    bind_world: &HashMap<String, QsTransform>,
    prop_cache: &AnimObjMeshCache,
    furn_cache: &FurnitureMeshCache,
    scene: &SceneRecord,
    pack_root: &Path,
    themes: &[MeshTheme],
    cfg: &AppConfig,
    ov: Option<&SceneOverride>,
) -> Result<Vec<(MeshTheme, PathBuf)>> {
    let clips = load_scene_clips(scene)?;
    let time_norm = ov.and_then(|o| o.time).unwrap_or(cfg.default_time);
    let cam_ov = ov.and_then(|o| o.camera);
    let bend_ov = ov.and_then(|o| o.sos_bend);
    let actor_bends_ov = ov.map(|o| &o.actor_sos_bends);
    let has_bend_ov = bend_ov.is_some()
        || actor_bends_ov.map(|m| !m.is_empty()).unwrap_or(false);
    let show_schlong = effective_show_schlong(cfg, scene, ov.and_then(|o| o.show_schlong), has_bend_ov);
    let show_props = ov
        .and_then(|o| o.show_anim_objects)
        .unwrap_or(cfg.include_anim_objects);
    let show_furn = ov
        .and_then(|o| o.show_furniture)
        .unwrap_or(cfg.include_furniture);
    let show_magic = ov
        .and_then(|o| o.show_magic_badge)
        .unwrap_or(cfg.include_magic_badge && scene.has_magic_tag);
    let clips_have_climax =
        scene.has_climax_annotation || clips.iter().any(|c| c.has_ostim_climax());
    let show_climax = ov
        .and_then(|o| o.show_climax_badge)
        .unwrap_or(cfg.include_climax_badge && clips_have_climax);
    let intent_badge = match ov.and_then(|o| o.intent_badge) {
        Some(ov_i) => ov_i.into_badge(),
        None => {
            if cfg.include_intent_badge {
                scene.detected_intent
            } else {
                None
            }
        }
    };
    let activity_badge = match ov.and_then(|o| o.activity_badge) {
        Some(ov_a) => ov_a.into_badge(),
        None => {
            if cfg.include_activity_badge {
                scene.detected_activity
            } else {
                None
            }
        }
    };
    let secondary_activity_badge = match ov.and_then(|o| o.secondary_activity_badge) {
        Some(ov_a) => ov_a.into_badge(),
        None => {
            if cfg.include_activity_badge {
                scene.detected_secondary_activity
            } else {
                None
            }
        }
    };
    let posed = pose_scene_from_clips(
        skel,
        scene,
        &clips,
        time_norm,
        cfg.schlong_scale,
        bend_ov,
        actor_bends_ov,
    )?;
    let hidden_props: &[String] = ov
        .map(|o| o.hidden_anim_objects.as_slice())
        .unwrap_or(&[]);
    let loaded_props = resolve_scene_prop_meshes(scene, prop_cache, show_props, hidden_props);
    let prop_refs: Vec<(&AnimObjectMesh, usize)> = loaded_props
        .iter()
        .map(|(m, aid)| (m.as_ref(), *aid))
        .collect();
    let loaded_furn = resolve_scene_furniture_mesh(scene, furn_cache, show_furn);
    // Scene `offset` is already merged into every actor in `pose_scene_from_clips`
    // (matching OStim Standalone `Graph/Node.cpp`), so furniture stays in thread-center space.
    let furn_arg = loaded_furn.as_deref().map(|f| (f, [0.0f32; 4]));

    let show_pack = ov
        .and_then(|o| o.show_pack_badge)
        .unwrap_or(cfg.include_pack_badge);
    let pack_badge_arg = if show_pack {
        scene.pack_badge.as_deref()
    } else {
        None
    };

    let mut written = Vec::with_capacity(themes.len());
    for &theme in themes {
        let (rgba, _) = render_skinned_scene_with_props(
            &posed,
            female,
            male,
            bind_world,
            &prop_refs,
            furn_arg,
            cfg.icon_size,
            theme,
            cam_ov,
            false,
            show_magic,
            show_climax,
            intent_badge,
            activity_badge,
            secondary_activity_badge,
            pack_badge_arg,
            cfg.auto_body_focus,
            show_schlong,
        );
        let dds_path = compute_dds_path(scene, pack_root, theme, cfg);
        dds::write_dds_dxt5(&dds_path, cfg.icon_size as u32, cfg.icon_size as u32, &rgba)?;
        if cfg.export_png {
            let mut png_path = dds_path.clone();
            png_path.set_extension("png");
            dds::write_png(&png_path, cfg.icon_size as u32, cfg.icon_size as u32, &rgba)?;
        }
        written.push((theme, dds_path));
    }
    Ok(written)
}

/// Render and write `.dds` (and optional `.png`) icons for one scene across both built-in `themes`
/// and user-defined `custom_styles`, posing the animation clips once for all styles.
#[allow(clippy::too_many_arguments)]
pub fn forge_scene_for_styles(
    skel: &Skeleton,
    female: &CharacterMeshSet,
    male: &CharacterMeshSet,
    bind_world: &HashMap<String, QsTransform>,
    prop_cache: &AnimObjMeshCache,
    furn_cache: &FurnitureMeshCache,
    scene: &SceneRecord,
    pack_root: &Path,
    themes: &[MeshTheme],
    custom_styles: &[CustomStyleSpec],
    cfg: &AppConfig,
    ov: Option<&SceneOverride>,
) -> Result<(Vec<(MeshTheme, PathBuf)>, Vec<(String, PathBuf)>)> {
    if custom_styles.is_empty() {
        let written = forge_scene_for_themes(
            skel,
            female,
            male,
            bind_world,
            prop_cache,
            furn_cache,
            scene,
            pack_root,
            themes,
            cfg,
            ov,
        )?;
        return Ok((written, Vec::new()));
    }

    let clips = load_scene_clips(scene)?;
    let time_norm = ov.and_then(|o| o.time).unwrap_or(cfg.default_time);
    let cam_ov = ov.and_then(|o| o.camera);
    let bend_ov = ov.and_then(|o| o.sos_bend);
    let actor_bends_ov = ov.map(|o| &o.actor_sos_bends);
    let has_bend_ov = bend_ov.is_some()
        || actor_bends_ov.map(|m| !m.is_empty()).unwrap_or(false);
    let show_schlong =
        effective_show_schlong(cfg, scene, ov.and_then(|o| o.show_schlong), has_bend_ov);
    let show_props = ov
        .and_then(|o| o.show_anim_objects)
        .unwrap_or(cfg.include_anim_objects);
    let show_furn = ov
        .and_then(|o| o.show_furniture)
        .unwrap_or(cfg.include_furniture);
    let show_magic = ov
        .and_then(|o| o.show_magic_badge)
        .unwrap_or(cfg.include_magic_badge && scene.has_magic_tag);
    let clips_have_climax =
        scene.has_climax_annotation || clips.iter().any(|c| c.has_ostim_climax());
    let show_climax = ov
        .and_then(|o| o.show_climax_badge)
        .unwrap_or(cfg.include_climax_badge && clips_have_climax);
    let intent_badge = match ov.and_then(|o| o.intent_badge) {
        Some(ov_i) => ov_i.into_badge(),
        None => {
            if cfg.include_intent_badge {
                scene.detected_intent
            } else {
                None
            }
        }
    };
    let activity_badge = match ov.and_then(|o| o.activity_badge) {
        Some(ov_a) => ov_a.into_badge(),
        None => {
            if cfg.include_activity_badge {
                scene.detected_activity
            } else {
                None
            }
        }
    };
    let secondary_activity_badge = match ov.and_then(|o| o.secondary_activity_badge) {
        Some(ov_a) => ov_a.into_badge(),
        None => {
            if cfg.include_activity_badge {
                scene.detected_secondary_activity
            } else {
                None
            }
        }
    };
    let posed = pose_scene_from_clips(
        skel,
        scene,
        &clips,
        time_norm,
        cfg.schlong_scale,
        bend_ov,
        actor_bends_ov,
    )?;
    let hidden_props: &[String] = ov
        .map(|o| o.hidden_anim_objects.as_slice())
        .unwrap_or(&[]);
    let loaded_props = resolve_scene_prop_meshes(scene, prop_cache, show_props, hidden_props);
    let prop_refs: Vec<(&AnimObjectMesh, usize)> = loaded_props
        .iter()
        .map(|(m, aid)| (m.as_ref(), *aid))
        .collect();
    let loaded_furn = resolve_scene_furniture_mesh(scene, furn_cache, show_furn);
    let furn_arg = loaded_furn.as_deref().map(|f| (f, [0.0f32; 4]));

    let show_pack = ov
        .and_then(|o| o.show_pack_badge)
        .unwrap_or(cfg.include_pack_badge);
    let pack_badge_arg = if show_pack {
        scene.pack_badge.as_deref()
    } else {
        None
    };

    let mut written_themes = Vec::with_capacity(themes.len());
    for &theme in themes {
        let (rgba, _) = render_skinned_scene_with_props(
            &posed,
            female,
            male,
            bind_world,
            &prop_refs,
            furn_arg,
            cfg.icon_size,
            theme,
            cam_ov,
            false,
            show_magic,
            show_climax,
            intent_badge,
            activity_badge,
            secondary_activity_badge,
            pack_badge_arg,
            cfg.auto_body_focus,
            show_schlong,
        );
        let dds_path = compute_dds_path(scene, pack_root, theme, cfg);
        dds::write_dds_dxt5(&dds_path, cfg.icon_size as u32, cfg.icon_size as u32, &rgba)?;
        if cfg.export_png {
            let mut png_path = dds_path.clone();
            png_path.set_extension("png");
            dds::write_png(&png_path, cfg.icon_size as u32, cfg.icon_size as u32, &rgba)?;
        }
        written_themes.push((theme, dds_path));
    }

    let mut written_custom = Vec::with_capacity(custom_styles.len());
    for spec in custom_styles {
        let (rgba, _, _) = render_skinned_scene_with_style(
            &posed,
            female,
            male,
            bind_world,
            &prop_refs,
            furn_arg,
            cfg.icon_size,
            MeshTheme::Ostim,
            Some(spec),
            cam_ov,
            None,
            false,
            show_magic,
            show_climax,
            intent_badge,
            activity_badge,
            secondary_activity_badge,
            pack_badge_arg,
            cfg.auto_body_focus,
            show_schlong,
        );
        let dds_path = compute_dds_path_for_slug(scene, pack_root, &spec.id, cfg);
        dds::write_dds_dxt5(&dds_path, cfg.icon_size as u32, cfg.icon_size as u32, &rgba)?;
        if cfg.export_png {
            let mut png_path = dds_path.clone();
            png_path.set_extension("png");
            dds::write_png(&png_path, cfg.icon_size as u32, cfg.icon_size as u32, &rgba)?;
        }
        written_custom.push((spec.id.clone(), dds_path));
    }

    Ok((written_themes, written_custom))
}

/// Export a clean contact-sheet PNG grid from a list of `(scene, dds_path)` icons for rapid QA.
pub fn export_contact_sheet_png(
    dds_paths: &[PathBuf],
    cell_size: u32,
    cols: u32,
    dest_png: &Path,
) -> Result<usize> {
    let mut tiles: Vec<Vec<u8>> = Vec::new();
    for p in dds_paths {
        if let Ok((w, h, rgba)) = dds::read_dds_dxt5(p) {
            if w == cell_size && h == cell_size {
                tiles.push(rgba);
            }
        }
    }
    if tiles.is_empty() {
        anyhow::bail!("No forged DDS icons found in this folder to build a contact sheet.");
    }
    let cols = cols.max(1).min(tiles.len() as u32);
    let rows = (tiles.len() as u32 + cols - 1) / cols;
    let pad = 4u32;
    let out_w = cols * cell_size + (cols + 1) * pad;
    let out_h = rows * cell_size + (rows + 1) * pad;
    let mut canvas = vec![0u8; (out_w * out_h * 4) as usize];
    for px in canvas.chunks_exact_mut(4) {
        px.copy_from_slice(&[18, 19, 24, 255]);
    }

    for (ti, tile) in tiles.iter().enumerate() {
        let c = (ti as u32) % cols;
        let r = (ti as u32) / cols;
        let ox = pad + c * (cell_size + pad);
        let oy = pad + r * (cell_size + pad);
        for y in 0..cell_size {
            let src_row = (y * cell_size * 4) as usize;
            let dst_row = (((oy + y) * out_w + ox) * 4) as usize;
            let len = (cell_size * 4) as usize;
            canvas[dst_row..dst_row + len].copy_from_slice(&tile[src_row..src_row + len]);
        }
    }
    dds::write_png(dest_png, out_w, out_h, &canvas)?;
    Ok(tiles.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dxt5_write_read_roundtrip() {
        let tmp = std::env::temp_dir().join("oiconforge_test_roundtrip.dds");
        let w = 16u32;
        let h = 16u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                rgba[i] = 240;
                rgba[i + 1] = 80;
                rgba[i + 2] = 140;
                rgba[i + 3] = 255;
            }
        }
        dds::write_dds_dxt5(&tmp, w, h, &rgba).unwrap();
        let (rw, rh, decoded) = dds::read_dds_dxt5(&tmp).unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!((rw, rh), (w, h));
        assert_eq!(decoded.len(), rgba.len());
        // BC3 color quantization within +/- 12 per channel on solid block
        assert!((decoded[0] as i32 - 240).abs() <= 12);
        assert!((decoded[1] as i32 - 80).abs() <= 12);
        assert!((decoded[2] as i32 - 140).abs() <= 12);
        assert_eq!(decoded[3], 255);
    }

    #[test]
    fn output_layouts_mirror_scene_folder_structure() {
        let scene = SceneRecord {
            key: "Anubs/manualHubs/TT FM/AnubsRune/AnubsRune-1".into(),
            pack_index: 0,
            pack_name: "Anubs".into(),
            stem: "AnubsRune-1".into(),
            display_name: "AnubsRune-1".into(),
            json_path: PathBuf::from("AnubsRune-1.json"),
            rel_dir: "manualHubs/TT FM/AnubsRune".into(),
            is_first_scene: true,
            is_hub: false,
            anim_base: "AnubsRune".into(),
            actors: vec![],
            tags: vec![],
            hkx_paths: vec![],
            has_all_hkx: true,
            current_json_icon: None,
            actor_anim_objects: vec![],
            furniture: None,
            scene_offset: [0.0; 4],
            has_magic_tag: false,
            has_schlong_interaction: false,
            has_climax_annotation: false,
            detected_intent: None,
            detected_activity: None,
            detected_secondary_activity: None,
            pack_logo_key: None,
            pack_badge: None,
        };
        assert_eq!(
            compute_icon_ref(&scene, MeshTheme::Neon),
            "OIconForge/neon/Anubs/manualHubs/TT FM/AnubsRune/AnubsRune-1"
        );

        let mut cfg = AppConfig::default();
        cfg.output_root = PathBuf::from(r"C:\Out");
        cfg.write_into_pack_dir = false;
        let p_direct = compute_dds_path(&scene, Path::new(r"C:\Pack"), MeshTheme::Ostim, &cfg);
        assert!(p_direct.ends_with(
            Path::new("Interface/OStim/icons/OIconForge/ostim/Anubs/manualHubs/TT FM/AnubsRune/AnubsRune-1.dds")
        ));
    }

    #[test]
    fn override_keys_normalize_across_packs_and_subfolders() {
        assert_eq!(
            canonical_override_key("Anubs/manualHubs/TT F/Regular/Anubs/AnubsDildo/AnubsDildo-4"),
            "anubsdildo-4"
        );
        assert_eq!(canonical_override_key("AnubsDildo-4.json"), "anubsdildo-4");

        let mut store = OverrideStore::default();
        store.scenes.insert(
            "Anubs/manualHubs/TT F/Regular/Anubs/AnubsDildo/AnubsDildo-4".into(),
            SceneOverride {
                time: Some(0.42),
                ..Default::default()
            },
        );
        assert!(store.normalize_keys());
        assert_eq!(store.scenes.len(), 1);
        assert!(store.scenes.contains_key("anubsdildo-4"));
        // Lookup works identically regardless of pack folder name or casing
        assert_eq!(
            store.get("Anubs Dev Pack/manualHubs/AnubsDildo-4").and_then(|o| o.time),
            Some(0.42)
        );
        assert_eq!(store.get("ANUBSDILDO-4").and_then(|o| o.time), Some(0.42));
    }

    #[test]
    fn activity_badge_detection_and_priority() {
        let s = |xs: &[&str]| xs.iter().map(|v| v.to_string()).collect::<Vec<_>>();
        assert_eq!(ActivityBadge::detect_pair_from_actions(&s(&["vaginalsex"])), (Some(ActivityBadge::Vaginal), None));
        assert_eq!(ActivityBadge::detect_pair_from_actions(&s(&["cunnilingus"])), (Some(ActivityBadge::Vaginal), None));
        assert_eq!(ActivityBadge::detect_pair_from_actions(&s(&["analsex"])), (Some(ActivityBadge::Anal), None));
        assert_eq!(ActivityBadge::detect_pair_from_actions(&s(&["rimjob"])), (Some(ActivityBadge::Anal), None));
        assert_eq!(ActivityBadge::detect_pair_from_actions(&s(&["footjob"])), (Some(ActivityBadge::Footjob), None));
        assert_eq!(
            ActivityBadge::detect_pair_from_actions(&s(&["vaginalsex", "analsex"])),
            (Some(ActivityBadge::DoublePen), None)
        );
        // Penetrative vaginal primary + non-penetrative anal secondary
        assert_eq!(
            ActivityBadge::detect_pair_from_actions(&s(&["vaginalsex", "analfingering"])),
            (Some(ActivityBadge::Vaginal), Some(ActivityBadge::Anal))
        );
        // Multi-activity combos keep core act in bottom-right & modifier/2nd act in bottom-left
        assert_eq!(
            ActivityBadge::detect_pair_from_actions(&s(&["vaginalsex", "vampirebite"])),
            (Some(ActivityBadge::Vaginal), Some(ActivityBadge::VampireBite))
        );
        assert_eq!(
            ActivityBadge::detect_pair_from_actions(&s(&["blowjob", "facial"])),
            (Some(ActivityBadge::Blowjob), Some(ActivityBadge::Cumshot))
        );
        assert_eq!(
            ActivityBadge::detect_pair_from_actions(&s(&["vaginalsex", "blowjob"])),
            (Some(ActivityBadge::Vaginal), Some(ActivityBadge::Blowjob))
        );
        assert_eq!(
            ActivityBadge::detect_pair_from_actions(&s(&["vaginalsex", "footjob"])),
            (Some(ActivityBadge::Vaginal), Some(ActivityBadge::Footjob))
        );
        // Deepthroat supersedes blowjob without duplicating
        assert_eq!(
            ActivityBadge::detect_pair_from_actions(&s(&["blowjob", "deepthroat"])),
            (Some(ActivityBadge::Deepthroat), None)
        );
        // Standalone modifier goes in primary slot
        assert_eq!(
            ActivityBadge::detect_pair_from_actions(&s(&["vampirebite"])),
            (Some(ActivityBadge::VampireBite), None)
        );
        assert_eq!(
            ActivityBadge::detect_pair_from_actions(&s(&["grindingpenis"])),
            (Some(ActivityBadge::Grinding), None)
        );
        assert_eq!(ActivityBadge::detect_pair_from_actions(&s(&["kissing", "handjob"])), (None, None));
    }

    #[test]
    fn per_actor_sos_bends_serde_roundtrip() {
        let mut bends = BTreeMap::new();
        bends.insert(0usize, 5i32);
        bends.insert(2usize, -3i32);
        let ov = SceneOverride {
            actor_sos_bends: bends,
            ..Default::default()
        };
        assert!(!ov.is_empty());
        let json = serde_json::to_string(&ov).unwrap();
        let back: SceneOverride = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ov);
        assert_eq!(back.actor_sos_bends.get(&0), Some(&5));
        assert_eq!(back.actor_sos_bends.get(&2), Some(&-3));
        // Legacy single `sos_bend` JSON still deserializes cleanly
        let legacy: SceneOverride = serde_json::from_str(r#"{"sos_bend":4}"#).unwrap();
        assert_eq!(legacy.sos_bend, Some(4));
        assert!(legacy.actor_sos_bends.is_empty());
        assert_eq!(legacy.show_schlong, None);
        // Per-scene `show_schlong: Some(false)` marks override non-empty and round-trips cleanly
        let hidden_schlong = SceneOverride {
            show_schlong: Some(false),
            ..Default::default()
        };
        assert!(!hidden_schlong.is_empty());
        let hs_json = serde_json::to_string(&hidden_schlong).unwrap();
        assert!(hs_json.contains(r#""show_schlong":false"#));
        let hs_back: SceneOverride = serde_json::from_str(&hs_json).unwrap();
        assert_eq!(hs_back.show_schlong, Some(false));
        // CameraOverride `auto_frame` defaults to false when omitted and round-trips when true
        let cam_locked: CameraOverride =
            serde_json::from_str(r#"{"azimuth_deg":45.0,"elevation_deg":10.0,"zoom":1.3}"#).unwrap();
        assert!(!cam_locked.auto_frame);
        let cam_auto = CameraOverride {
            azimuth_deg: 180.0,
            elevation_deg: 12.0,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            auto_frame: true,
        };
        let cam_json = serde_json::to_string(&cam_auto).unwrap();
        assert!(cam_json.contains(r#""auto_frame":true"#));
        let cam_back: CameraOverride = serde_json::from_str(&cam_json).unwrap();
        assert!(cam_back.auto_frame);
    }

    #[test]
    #[ignore = "requires local Anubs HKX assets"]
    fn hkx_ostim_climax_annotation_detection() {
        let base = Path::new(r"E:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\animations\Anubs_Human");
        let climax_hkx = base.join("AnubsAdultLs_6_0.hkx");
        let regular_hkx = base.join("AnubsAdultLs_5_0.hkx");
        if !climax_hkx.is_file() || !regular_hkx.is_file() {
            return;
        }
        assert!(hkx_has_ostim_climax(&climax_hkx));
        assert!(!hkx_has_ostim_climax(&regular_hkx));
        let c6 = load_animation(&climax_hkx).expect("load climax hkx");
        assert!(c6.has_ostim_climax());
        let c5 = load_animation(&regular_hkx).expect("load non-climax hkx");
        assert!(!c5.has_ostim_climax());
    }

    #[test]
    fn scan_library_filters_mo2_enabled_and_disabled_packs() {
        let base = std::env::temp_dir().join(format!(
            "oiconforge_mo2_scan_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let mods = base.join("mods");
        let prof_a = base.join("profiles").join("Alpha");
        let prof_b = base.join("profiles").join("Beta");

        let pack_on = mods.join("ActivePack");
        let pack_off = mods.join("InactivePack");
        fs::create_dir_all(pack_on.join(r"SKSE\Plugins\OStim\scenes")).unwrap();
        fs::create_dir_all(pack_off.join(r"SKSE\Plugins\OStim\scenes")).unwrap();
        fs::create_dir_all(&prof_a).unwrap();
        fs::create_dir_all(&prof_b).unwrap();

        let scene_json = r#"{
            "name": "Test Pose",
            "speeds": [{ "animation": "TestAnim" }],
            "actors": [{ "intendedSex": "female" }, { "intendedSex": "male" }]
        }"#;
        fs::write(
            pack_on.join(r"SKSE\Plugins\OStim\scenes\ActiveScene.json"),
            scene_json,
        )
        .unwrap();
        fs::write(
            pack_off.join(r"SKSE\Plugins\OStim\scenes\InactiveScene.json"),
            scene_json,
        )
        .unwrap();
        fs::write(
            base.join("ModOrganizer.ini"),
            "[General]\nselected_profile=@ByteArray(Alpha)\n",
        )
        .unwrap();
        fs::write(
            prof_a.join("modlist.txt"),
            "# generated\n+ActivePack\n-InactivePack\n",
        )
        .unwrap();
        fs::write(
            prof_b.join("modlist.txt"),
            "# generated\n-ActivePack\n+InactivePack\n",
        )
        .unwrap();

        let lib_en = scan_library_with_options(&mods, None, Mo2ModFilter::EnabledOnly, None);
        assert_eq!(lib_en.packs.len(), 1);
        assert_eq!(lib_en.packs[0].name, "ActivePack");
        assert_eq!(lib_en.packs[0].mo2_enabled, Some(true));
        let info = lib_en.mo2.as_ref().expect("mo2 info");
        assert_eq!(info.active_profile, "Alpha");
        assert_eq!(info.enabled_pack_count, 1);
        assert_eq!(info.disabled_pack_count, 1);
        assert_eq!(info.total_pack_count, 2);

        let lib_dis = scan_library_with_options(&mods, None, Mo2ModFilter::DisabledOnly, None);
        assert_eq!(lib_dis.packs.len(), 1);
        assert_eq!(lib_dis.packs[0].name, "InactivePack");
        assert_eq!(lib_dis.packs[0].mo2_enabled, Some(false));

        let lib_all = scan_library_with_options(&mods, None, Mo2ModFilter::All, None);
        assert_eq!(lib_all.packs.len(), 2);

        let lib_beta =
            scan_library_with_options(&mods, None, Mo2ModFilter::EnabledOnly, Some("Beta"));
        assert_eq!(lib_beta.packs.len(), 1);
        assert_eq!(lib_beta.packs[0].name, "InactivePack");
        assert_eq!(lib_beta.mo2.as_ref().unwrap().active_profile, "Beta");

        // Scanning a single pack directly must NOT filter it out
        let lib_single =
            scan_library_with_options(&pack_off, None, Mo2ModFilter::EnabledOnly, None);
        assert_eq!(lib_single.packs.len(), 1);
        assert!(lib_single.mo2.is_none());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn export_and_load_per_pack_overrides_split_and_prune_cleanly() {
        let base = std::env::temp_dir().join(format!(
            "oiconforge_per_pack_ov_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let pack_a = base.join("Alpha").join("Alpha Deployed");
        let pack_b = base.join("Beta").join("Beta Deployed");
        fs::create_dir_all(pack_a.join("SKSE/Plugins/OStim/scenes/Alpha")).unwrap();
        fs::create_dir_all(pack_b.join("SKSE/Plugins/OStim/scenes/Beta")).unwrap();
        fs::write(
            pack_a.join("SKSE/Plugins/OStim/scenes/Alpha/AlphaScene-1.json"),
            r#"{"name":"A1","speeds":[{"animation":"A1"}],"actors":[{"intendedSex":"male"},{"intendedSex":"female"}]}"#,
        )
        .unwrap();
        fs::write(
            pack_b.join("SKSE/Plugins/OStim/scenes/Beta/BetaScene-1.json"),
            r#"{"name":"B1","speeds":[{"animation":"B1"}],"actors":[{"intendedSex":"male"},{"intendedSex":"female"}]}"#,
        )
        .unwrap();

        let lib = scan_library_with_options(&base, None, Mo2ModFilter::All, None);
        assert_eq!(lib.packs.len(), 2);

        let mut central = OverrideStore::default();
        central.set(
            "AlphaScene-1",
            SceneOverride {
                time: Some(0.42),
                ..Default::default()
            },
        );
        central.set(
            "BetaScene-1",
            SceneOverride {
                time: Some(0.77),
                ..Default::default()
            },
        );
        central.set(
            "OrphanScene-9",
            SceneOverride {
                time: Some(0.15),
                ..Default::default()
            },
        );
        let central_path = base.join("central_overrides.json");
        central.save_to_path(&central_path).unwrap();

        let res = export_overrides_per_pack(
            &lib,
            &central,
            None,
            true,
            &base,
            true,
            Some(&central_path),
        )
        .unwrap();

        assert_eq!(res.packs.len(), 2);
        assert_eq!(res.total_exported, 2);
        assert_eq!(res.unmatched_count, 1);
        assert_eq!(res.pruned_from_central, 2);

        let a_ov_path = pack_override_file_path(&pack_a);
        let b_ov_path = pack_override_file_path(&pack_b);
        assert!(a_ov_path.ends_with(r"SKSE\Plugins\OIconForge\overrides\Alpha.json"));
        assert!(b_ov_path.ends_with(r"SKSE\Plugins\OIconForge\overrides\Beta.json"));
        assert!(a_ov_path.is_file());
        assert!(b_ov_path.is_file());

        let loaded_a = load_pack_overrides(&pack_a);
        assert_eq!(loaded_a.scenes.len(), 1);
        assert_eq!(loaded_a.get("AlphaScene-1").unwrap().time, Some(0.42));

        let loaded_b = load_pack_overrides(&pack_b);
        assert_eq!(loaded_b.scenes.len(), 1);
        assert_eq!(loaded_b.get("BetaScene-1").unwrap().time, Some(0.77));

        let remaining_central = OverrideStore::load_from_path(&central_path).unwrap();
        assert_eq!(remaining_central.scenes.len(), 1);
        assert!(remaining_central.get("OrphanScene-9").is_some());

        let _ = fs::remove_dir_all(&base);
    }
}
