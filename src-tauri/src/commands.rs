use crate::animobj::{AnimObjMeshCache, AnimObjectMesh};
use crate::dds;
use crate::furniture::{autodetect_skyrim_data_dir, BsaArchive, FurnitureMeshCache};
use crate::hkx::{load_skeleton, load_skeleton_bytes, AnimationClip, QsTransform, Skeleton};
use crate::mesh_render::{
    render_skinned_scene_with_props, render_skinned_scene_with_props_and_world_camera,
    render_skinned_scene_with_style, ActivityBadge, ActivityBadgeOverride, CameraOverride,
    CustomStyleSpec, IntentBadge, IntentBadgeOverride, MeshTheme, WorldCamera,
};
use crate::mo2::{detect_mo2_for_mods_dir, Mo2LibraryInfo, Mo2ModFilter};
use crate::nif::{
    compute_bind_world_poses, load_default_character_meshes_with_body_overrides, CharacterMeshSet,
};
use crate::pose::Sex;
use crate::project::{
    app_storage_dir, canonical_override_key, compute_dds_path, compute_dds_path_for_slug,
    compute_icon_ref, compute_icon_ref_for_slug, effective_show_schlong, export_contact_sheet_png,
    export_overrides_per_pack, forge_scene_for_styles, load_scene_clips, pose_scene_from_clips,
    resolve_scene_furniture_mesh, resolve_scene_prop_meshes, scan_library_with_options, AppConfig,
    ExportOverridesResult, FolderNode, OverrideStore, ScannedLibrary, SceneOverride, SceneRecord,
};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tauri::ipc::Response;
use tauri::State;

#[inline]
fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn collect_priority_mod_dirs(mods_root: &Path, mo2_profile: Option<&str>) -> Vec<PathBuf> {
    if mods_root.as_os_str().is_empty() || !mods_root.is_dir() {
        return Vec::new();
    }
    let Some(mo2) = detect_mo2_for_mods_dir(mods_root, mo2_profile) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(mods_root)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && mo2.is_mod_enabled(p))
        .collect();
    mo2.sort_by_vfs_priority(&mut dirs, true);
    dirs
}

/// Load `skeleton.hkx` portably: explicit path -> mods_root auto-detect -> loose Skyrim Data -> `Skyrim - Meshes0.bsa`.
fn load_skeleton_portable(
    cfg: &AppConfig,
    priority_mod_dirs: &[PathBuf],
    resolved_skyrim_data: Option<&Path>,
) -> anyhow::Result<Skeleton> {
    if !cfg.skeleton_path.as_os_str().is_empty() && cfg.skeleton_path.is_file() {
        return load_skeleton(&cfg.skeleton_path);
    }

    const SKEL_RELS: &[&str] = &[
        r"meshes\actors\character\character assets\skeleton.hkx",
        r"meshes\actors\character\character assets female\skeleton_female.hkx",
    ];
    let override_dir = app_storage_dir().join("meshes");
    for rel in SKEL_RELS {
        if let Some(fname) = Path::new(rel).file_name() {
            let cand = override_dir.join(fname);
            if cand.is_file() {
                return load_skeleton(&cand);
            }
        }
    }
    if !cfg.mods_root.as_os_str().is_empty() && cfg.mods_root.is_dir() {
        for rel in SKEL_RELS {
            let direct = cfg.mods_root.join(rel);
            if direct.is_file() {
                return load_skeleton(&direct);
            }
        }
    }
    for dir in priority_mod_dirs {
        for rel in SKEL_RELS {
            let cand = dir.join(rel);
            if cand.is_file() {
                return load_skeleton(&cand);
            }
        }
    }
    let mut tmp = cfg.clone();
    if tmp.try_autodetect_skeleton() && tmp.skeleton_path.is_file() {
        return load_skeleton(&tmp.skeleton_path);
    }
    if let Some(dd) = resolved_skyrim_data {
        for rel in SKEL_RELS {
            let loose = dd.join(rel);
            if loose.is_file() {
                return load_skeleton(&loose);
            }
        }
        let bsa_path = dd.join("Skyrim - Meshes0.bsa");
        if bsa_path.is_file() {
            if let Ok(bsa) = BsaArchive::open_with_exts(&bsa_path, &[".hkx"]) {
                for rel in SKEL_RELS {
                    if let Ok(Some(bytes)) = bsa.read_file(rel) {
                        return load_skeleton_bytes(&bytes, "Skyrim - Meshes0.bsa::skeleton.hkx");
                    }
                }
            }
        }
    }

    anyhow::bail!(
        "Could not locate character skeleton.hkx. Open Settings to select XPMSSE's skeleton.hkx or configure your Skyrim Data directory."
    )
}

pub struct RenderEngine {
    pub skeleton: Skeleton,
    pub female: CharacterMeshSet,
    pub male: CharacterMeshSet,
    pub bind_world: HashMap<String, QsTransform>,
}

impl RenderEngine {
    pub fn load(cfg: &AppConfig) -> anyhow::Result<Self> {
        let priority_mod_dirs = collect_priority_mod_dirs(&cfg.mods_root, cfg.mo2_profile.as_deref());
        let resolved_skyrim_data = cfg
            .skyrim_data_dir
            .clone()
            .filter(|d| !d.as_os_str().is_empty() && d.is_dir())
            .or_else(|| autodetect_skyrim_data_dir(&cfg.mods_root));
        let skeleton =
            load_skeleton_portable(cfg, &priority_mod_dirs, resolved_skyrim_data.as_deref())?;
        // Always load schlong shapes (tagged `is_schlong = true`) when available on disk so both
        // global `include_schlong` and per-scene `show_schlong` toggle instantaneously without reload.
        let custom_schlong = cfg
            .schlong_nif
            .as_deref()
            .filter(|p| !p.as_os_str().is_empty() && p.is_file());
        let override_meshes = app_storage_dir().join("meshes");
        let (female, male) = load_default_character_meshes_with_body_overrides(
            &cfg.mods_root,
            resolved_skyrim_data.as_deref(),
            &priority_mod_dirs,
            override_meshes.is_dir().then_some(override_meshes.as_path()),
            cfg.female_body_nif.as_deref(),
            cfg.male_body_nif.as_deref(),
            custom_schlong,
            true,
        )?;
        let bind_world = compute_bind_world_poses(&skeleton);
        Ok(Self {
            skeleton,
            female,
            male,
            bind_world,
        })
    }
}

struct ActiveClipsCache {
    scene_idx: usize,
    clips: Vec<AnimationClip>,
}

struct BatchJobState {
    label: String,
    job_kind: String,
    total: usize,
    done: Arc<AtomicUsize>,
    errors: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    finished_msg: Arc<Mutex<Option<String>>>,
}

struct PlaybackCameraCache {
    scene_idx: usize,
    cam_key: String,
    world_cam: WorldCamera,
    eff_cam: CameraOverride,
}

fn playback_camera_key(
    camera: Option<CameraOverride>,
    eff_schlong: bool,
    show_props: bool,
    hidden_props: &[String],
    show_furn: bool,
    auto_body_focus: bool,
    schlong_scale: f32,
) -> String {
    let norm = |v: f32| if v.abs() < 1e-6 { 0.0 } else { v };
    let mut hidden: Vec<String> = hidden_props
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    hidden.sort();
    let cam_part = match camera {
        None => "auto".to_string(),
        Some(c) if c.auto_frame => {
            format!("af:{:.3},{:.3}", norm(c.azimuth_deg), norm(c.elevation_deg))
        }
        Some(c) => format!(
            "man:{:.3},{:.3},{:.4},{:.4},{:.4}",
            norm(c.azimuth_deg),
            norm(c.elevation_deg),
            norm(c.zoom),
            norm(c.pan_x),
            norm(c.pan_y)
        ),
    };
    format!(
        "{}|{}|{}|{}|{}|{}|{:.3}",
        cam_part,
        eff_schlong as u8,
        show_props as u8,
        hidden.join(","),
        show_furn as u8,
        auto_body_focus as u8,
        norm(schlong_scale)
    )
}

pub struct AppState {
    initialized: AtomicBool,
    cfg: Mutex<AppConfig>,
    overrides: Mutex<OverrideStore>,
    lib: Mutex<Arc<ScannedLibrary>>,
    engine: Mutex<Option<Arc<RenderEngine>>>,
    engine_error: Mutex<Option<String>>,
    prop_cache: Mutex<Arc<AnimObjMeshCache>>,
    furn_cache: Mutex<Arc<FurnitureMeshCache>>,
    active_clips: Mutex<Option<ActiveClipsCache>>,
    playback_camera: Mutex<Option<PlaybackCameraCache>>,
    batch_job: Mutex<Option<BatchJobState>>,
}

impl AppState {
    /// Instant, non-blocking startup initialization so the desktop window opens immediately;
    /// heavy mesh loading and pack scanning execute asynchronously on the first `get_bootstrap`.
    pub fn init() -> Self {
        let cfg = AppConfig::load_or_default();
        let overrides = OverrideStore::load_or_default();
        let prop_cache = Arc::new(AnimObjMeshCache::with_skyrim_data_dir(
            cfg.skyrim_data_dir.clone(),
        ));
        let furn_cache = Arc::new(FurnitureMeshCache::new(
            cfg.skyrim_data_dir.clone(),
            cfg.mods_root.clone(),
        ));
        Self {
            initialized: AtomicBool::new(false),
            cfg: Mutex::new(cfg),
            overrides: Mutex::new(overrides),
            lib: Mutex::new(Arc::new(ScannedLibrary::default())),
            engine: Mutex::new(None),
            engine_error: Mutex::new(None),
            prop_cache: Mutex::new(prop_cache),
            furn_cache: Mutex::new(furn_cache),
            active_clips: Mutex::new(None),
            playback_camera: Mutex::new(None),
            batch_job: Mutex::new(None),
        }
    }
}

#[derive(Serialize)]
pub struct FolderNodeDto {
    pub name: String,
    pub rel_path: String,
    pub subfolders: Vec<FolderNodeDto>,
    pub scene_indices: Vec<usize>,
}

impl From<&FolderNode> for FolderNodeDto {
    fn from(n: &FolderNode) -> Self {
        Self {
            name: n.name.clone(),
            rel_path: n.rel_path.clone(),
            subfolders: n.subfolders.iter().map(FolderNodeDto::from).collect(),
            scene_indices: n.scene_indices.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct PackDto {
    pub name: String,
    pub root_dir: String,
    pub hkx_count: usize,
    pub root_folder: FolderNodeDto,
    pub mo2_enabled: Option<bool>,
}

#[derive(Serialize)]
pub struct SceneDto {
    pub index: usize,
    pub key: String,
    pub pack_index: usize,
    pub pack_name: String,
    pub stem: String,
    pub display_name: String,
    pub rel_dir: String,
    pub is_first_scene: bool,
    pub is_hub: bool,
    pub actor_summary: String,
    pub actor_sexes: Vec<String>,
    pub actor_is_any: Vec<bool>,
    pub has_male: bool,
    pub default_sos_bend: i32,
    pub actor_default_sos_bends: Vec<i32>,
    pub tags: Vec<String>,
    pub has_all_hkx: bool,
    pub current_json_icon: Option<String>,
    pub forged_themes: Vec<MeshTheme>,
    pub forged_custom_styles: Vec<String>,
    pub anim_object_names: Vec<String>,
    pub furniture: Option<String>,
    pub has_magic_tag: bool,
    pub has_schlong_interaction: bool,
    pub has_climax_annotation: bool,
    pub detected_intent: Option<IntentBadge>,
    pub detected_activity: Option<ActivityBadge>,
    pub detected_secondary_activity: Option<ActivityBadge>,
    pub has_pack_badge: bool,
    pub pack_logo_key: Option<String>,
}

#[derive(Serialize)]
pub struct LibraryDto {
    pub packs: Vec<PackDto>,
    pub scenes: Vec<SceneDto>,
    pub mo2: Option<Mo2LibraryInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synced_config: Option<AppConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synced_overrides: Option<OverrideStore>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine_ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine_error: Option<Option<String>>,
}

#[derive(Serialize)]
pub struct BootstrapDto {
    pub config: AppConfig,
    pub overrides: OverrideStore,
    pub engine_ok: bool,
    pub engine_error: Option<String>,
    pub library: LibraryDto,
}

#[derive(Serialize)]
pub struct EngineStatusDto {
    pub engine_ok: bool,
    pub engine_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synced_overrides: Option<OverrideStore>,
}

#[derive(Serialize)]
pub struct SelectedSceneInfoDto {
    pub scene_idx: usize,
    pub duration: f32,
    pub clip_error: Option<String>,
    pub forged_themes: Vec<MeshTheme>,
    pub forged_custom_styles: Vec<String>,
    pub icon_refs: HashMap<String, String>,
    pub dds_paths: HashMap<String, String>,
}

#[derive(Serialize)]
pub struct ForgeSingleResultDto {
    pub elapsed_ms: u64,
    pub forged_themes: Vec<MeshTheme>,
    pub forged_custom_styles: Vec<String>,
}

#[derive(Serialize)]
pub struct BatchProgressDto {
    pub running: bool,
    pub label: String,
    pub job_kind: String,
    pub done: usize,
    pub total: usize,
    pub errors: usize,
    pub finished_msg: Option<String>,
}

#[derive(Serialize)]
pub struct BodyPresetDto {
    pub mod_name: String,
    pub nif_path: String,
    pub enabled: bool,
    pub is_mo2_winner: bool,
    pub tags: Vec<String>,
}

#[derive(Serialize)]
pub struct BodyPresetsDto {
    pub female: Vec<BodyPresetDto>,
    pub male: Vec<BodyPresetDto>,
}

fn forged_themes_for_scene(scene: &SceneRecord, pack_root: &std::path::Path, cfg: &AppConfig) -> Vec<MeshTheme> {
    MeshTheme::ALL_ICON_THEMES
        .iter()
        .copied()
        .filter(|&th| compute_dds_path(scene, pack_root, th, cfg).is_file())
        .collect()
}

fn forged_custom_styles_for_scene(
    scene: &SceneRecord,
    pack_root: &std::path::Path,
    cfg: &AppConfig,
) -> Vec<String> {
    cfg.custom_styles
        .iter()
        .filter(|st| compute_dds_path_for_slug(scene, pack_root, &st.id, cfg).is_file())
        .map(|st| st.id.clone())
        .collect()
}

fn active_custom_styles(cfg: &AppConfig) -> Vec<CustomStyleSpec> {
    cfg.custom_styles
        .iter()
        .filter(|st| cfg.selected_custom_styles.iter().any(|id| id == &st.id))
        .cloned()
        .collect()
}

fn resolve_style_slug(style_key: &str) -> String {
    if let Some(id) = style_key.strip_prefix("custom:") {
        return id.to_string();
    }
    match style_key {
        "Ostim" | "ostim" => MeshTheme::Ostim.slug().to_string(),
        "Neon" | "neon" => MeshTheme::Neon.slug().to_string(),
        "SkyrimGold" | "skyrim-gold" => MeshTheme::SkyrimGold.slug().to_string(),
        "MinimalWhite" | "minimal-white" => MeshTheme::MinimalWhite.slug().to_string(),
        "Parchment" | "parchment" => MeshTheme::Parchment.slug().to_string(),
        "Clay" | "clay" => MeshTheme::Clay.slug().to_string(),
        other => other.to_string(),
    }
}

fn build_library_dto(lib: &ScannedLibrary, cfg: &AppConfig) -> LibraryDto {
    let packs = lib
        .packs
        .iter()
        .map(|p| PackDto {
            name: p.name.clone(),
            root_dir: p.root_dir.to_string_lossy().into_owned(),
            hkx_count: p.hkx_count,
            root_folder: FolderNodeDto::from(&p.root_folder),
            mo2_enabled: p.mo2_enabled,
        })
        .collect();

    let scenes = lib
        .scenes
        .iter()
        .enumerate()
        .map(|(index, s)| {
            let pr = &lib.packs[s.pack_index].root_dir;
            SceneDto {
                index,
                key: s.key.clone(),
                pack_index: s.pack_index,
                pack_name: s.pack_name.clone(),
                stem: s.stem.clone(),
                display_name: s.display_name.clone(),
                rel_dir: s.rel_dir.clone(),
                is_first_scene: s.is_first_scene,
                is_hub: s.is_hub,
                actor_summary: s.actor_summary(),
                actor_sexes: s
                    .actors
                    .iter()
                    .map(|a| match a.sex {
                        Sex::Male => "male".to_string(),
                        Sex::Female => "female".to_string(),
                        Sex::Unknown => "unknown".to_string(),
                    })
                    .collect(),
                actor_is_any: s.actors.iter().map(|a| a.is_any_sex).collect(),
                has_male: s.has_male(),
                default_sos_bend: s.default_male_sos_bend(),
                actor_default_sos_bends: s.actors.iter().map(|a| a.offset.sos_bend).collect(),
                tags: s.tags.clone(),
                has_all_hkx: s.has_all_hkx,
                current_json_icon: s.current_json_icon.clone(),
                forged_themes: forged_themes_for_scene(s, pr, cfg),
                forged_custom_styles: forged_custom_styles_for_scene(s, pr, cfg),
                anim_object_names: s.anim_object_names(),
                furniture: s.furniture.clone(),
                has_magic_tag: s.has_magic_tag,
                has_schlong_interaction: s.has_schlong_interaction,
                has_climax_annotation: s.has_climax_annotation,
                detected_intent: s.detected_intent,
                detected_activity: s.detected_activity,
                detected_secondary_activity: s.detected_secondary_activity,
                has_pack_badge: s.pack_badge.is_some(),
                pack_logo_key: s.pack_logo_key.clone(),
            }
        })
        .collect();

    LibraryDto {
        packs,
        scenes,
        mo2: lib.mo2.clone(),
        synced_config: None,
        synced_overrides: None,
        engine_ok: None,
        engine_error: None,
    }
}

#[tauri::command]
pub async fn get_bootstrap(state: State<'_, AppState>) -> Result<BootstrapDto, String> {
    if !state.initialized.swap(true, Ordering::AcqRel) {
        let cfg = lock_or_recover(&state.cfg).clone();
        let (eng_res, lib, merged_ov) = tauri::async_runtime::spawn_blocking(move || {
            let eng_res = RenderEngine::load(&cfg);
            let lib = if !cfg.scan_root.as_os_str().is_empty() && cfg.scan_root.is_dir() {
                Arc::new(scan_library_with_options(
                    &cfg.scan_root,
                    (!cfg.mods_root.as_os_str().is_empty()).then_some(cfg.mods_root.as_path()),
                    cfg.mo2_mod_filter,
                    cfg.mo2_profile.as_deref(),
                ))
            } else {
                Arc::new(ScannedLibrary::default())
            };
            let merged_ov = OverrideStore::load_merged_for_library(&lib, cfg.save_overrides_per_pack);
            (eng_res, lib, merged_ov)
        })
        .await
        .map_err(|e| e.to_string())?;

        match eng_res {
            Ok(e) => {
                *lock_or_recover(&state.engine) = Some(Arc::new(e));
                *lock_or_recover(&state.engine_error) = None;
            }
            Err(err) => {
                *lock_or_recover(&state.engine) = None;
                *lock_or_recover(&state.engine_error) = Some(err.to_string());
            }
        }
        *lock_or_recover(&state.overrides) = merged_ov;
        *lock_or_recover(&state.lib) = lib;
    }

    let cfg = lock_or_recover(&state.cfg).clone();
    let overrides = lock_or_recover(&state.overrides).clone();
    let engine_ok = lock_or_recover(&state.engine).is_some();
    let engine_error = lock_or_recover(&state.engine_error).clone();
    let lib = lock_or_recover(&state.lib).clone();
    let library = build_library_dto(&lib, &cfg);
    Ok(BootstrapDto {
        config: cfg,
        overrides,
        engine_ok,
        engine_error,
        library,
    })
}

#[tauri::command]
pub async fn save_config(
    state: State<'_, AppState>,
    config: AppConfig,
    reload_engine: bool,
) -> Result<EngineStatusDto, String> {
    config
        .save()
        .map_err(|e| format!("Failed to save config: {}", e))?;
    let (furn_changed, ov_mode_changed) = {
        let prev = lock_or_recover(&state.cfg);
        (
            prev.skyrim_data_dir != config.skyrim_data_dir || prev.mods_root != config.mods_root,
            prev.save_overrides_per_pack != config.save_overrides_per_pack,
        )
    };
    *lock_or_recover(&state.cfg) = config.clone();
    if furn_changed {
        *lock_or_recover(&state.furn_cache) = Arc::new(FurnitureMeshCache::new(
            config.skyrim_data_dir.clone(),
            config.mods_root.clone(),
        ));
        *lock_or_recover(&state.prop_cache) = Arc::new(AnimObjMeshCache::with_skyrim_data_dir(
            config.skyrim_data_dir.clone(),
        ));
        *lock_or_recover(&state.playback_camera) = None;
    }
    let synced_overrides = if ov_mode_changed {
        let lib = lock_or_recover(&state.lib).clone();
        let save_per_pack = config.save_overrides_per_pack;
        let merged = tauri::async_runtime::spawn_blocking(move || {
            OverrideStore::load_merged_for_library(&lib, save_per_pack)
        })
        .await
        .map_err(|e| e.to_string())?;
        *lock_or_recover(&state.overrides) = merged.clone();
        Some(merged)
    } else {
        None
    };
    let engine_missing = lock_or_recover(&state.engine).is_none();
    if reload_engine || engine_missing {
        let cfg_clone = config.clone();
        let res = tauri::async_runtime::spawn_blocking(move || RenderEngine::load(&cfg_clone))
            .await
            .map_err(|e| e.to_string())?;
        match res {
            Ok(eng) => {
                *lock_or_recover(&state.engine) = Some(Arc::new(eng));
                *lock_or_recover(&state.engine_error) = None;
            }
            Err(e) => {
                *lock_or_recover(&state.engine) = None;
                *lock_or_recover(&state.engine_error) = Some(e.to_string());
            }
        }
    }
    Ok(EngineStatusDto {
        engine_ok: lock_or_recover(&state.engine).is_some(),
        engine_error: lock_or_recover(&state.engine_error).clone(),
        synced_overrides,
    })
}

#[tauri::command]
pub async fn scan_mods(
    state: State<'_, AppState>,
    scan_root: Option<String>,
    mo2_filter: Option<Mo2ModFilter>,
    mo2_profile: Option<String>,
) -> Result<LibraryDto, String> {
    let mut should_reload_engine = false;
    let cfg = {
        let mut guard = lock_or_recover(&state.cfg);
        let mut dirty = false;
        if let Some(sr) = scan_root {
            let next_root = PathBuf::from(sr);
            if next_root != guard.scan_root {
                guard.scan_root = next_root.clone();
                // Auto-follow the new MO2 instance's active profile unless explicitly passed.
                if mo2_profile.is_none() {
                    guard.mo2_profile = None;
                }
                // If user picked an MO2 mods/ folder and mods_root is empty/missing, auto-sync it!
                if (guard.mods_root.as_os_str().is_empty() || !guard.mods_root.is_dir())
                    && detect_mo2_for_mods_dir(&next_root, guard.mo2_profile.as_deref()).is_some()
                {
                    guard.mods_root = next_root.clone();
                    if guard.skeleton_path.as_os_str().is_empty() || !guard.skeleton_path.is_file() {
                        guard.try_autodetect_skeleton();
                    }
                    if guard.skyrim_data_dir.is_none() {
                        guard.skyrim_data_dir = autodetect_skyrim_data_dir(&guard.mods_root);
                    }
                    should_reload_engine = true;
                }
                dirty = true;
            }
        }
        if let Some(f) = mo2_filter {
            if guard.mo2_mod_filter != f {
                guard.mo2_mod_filter = f;
                dirty = true;
            }
        }
        if let Some(p) = mo2_profile {
            let trimmed = p.trim();
            let next_prof = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            };
            if guard.mo2_profile != next_prof {
                guard.mo2_profile = next_prof;
                dirty = true;
            }
        }
        if dirty {
            guard
                .save()
                .map_err(|e| format!("Failed to save config: {}", e))?;
        }
        guard.clone()
    };

    if should_reload_engine {
        *lock_or_recover(&state.furn_cache) = Arc::new(FurnitureMeshCache::new(
            cfg.skyrim_data_dir.clone(),
            cfg.mods_root.clone(),
        ));
        *lock_or_recover(&state.prop_cache) = Arc::new(AnimObjMeshCache::with_skyrim_data_dir(
            cfg.skyrim_data_dir.clone(),
        ));
    }

    let cfg_bg = cfg.clone();
    let (lib, maybe_eng, merged_ov) = tauri::async_runtime::spawn_blocking(move || {
        let lib = Arc::new(scan_library_with_options(
            &cfg_bg.scan_root,
            (!cfg_bg.mods_root.as_os_str().is_empty()).then_some(cfg_bg.mods_root.as_path()),
            cfg_bg.mo2_mod_filter,
            cfg_bg.mo2_profile.as_deref(),
        ));
        let merged_ov = OverrideStore::load_merged_for_library(&lib, cfg_bg.save_overrides_per_pack);
        let maybe_eng = if should_reload_engine {
            Some(RenderEngine::load(&cfg_bg))
        } else {
            None
        };
        (lib, maybe_eng, merged_ov)
    })
    .await
    .map_err(|e| e.to_string())?;

    let reloaded_engine = maybe_eng.is_some();
    if let Some(res) = maybe_eng {
        match res {
            Ok(eng) => {
                *lock_or_recover(&state.engine) = Some(Arc::new(eng));
                *lock_or_recover(&state.engine_error) = None;
            }
            Err(e) => {
                *lock_or_recover(&state.engine) = None;
                *lock_or_recover(&state.engine_error) = Some(e.to_string());
            }
        }
    }

    *lock_or_recover(&state.active_clips) = None;
    *lock_or_recover(&state.playback_camera) = None;
    *lock_or_recover(&state.overrides) = merged_ov.clone();
    *lock_or_recover(&state.lib) = Arc::clone(&lib);
    let mut dto = build_library_dto(&lib, &cfg);
    dto.synced_overrides = Some(merged_ov);
    if reloaded_engine {
        dto.synced_config = Some(cfg);
        dto.engine_ok = Some(lock_or_recover(&state.engine).is_some());
        dto.engine_error = Some(lock_or_recover(&state.engine_error).clone());
    }
    Ok(dto)
}

#[tauri::command]
pub async fn refresh_forged_status(state: State<'_, AppState>) -> Result<LibraryDto, String> {
    let cfg = lock_or_recover(&state.cfg).clone();
    let lib = lock_or_recover(&state.lib).clone();
    tauri::async_runtime::spawn_blocking(move || build_library_dto(&lib, &cfg))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pick_folder(initial_dir: Option<String>) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dlg = rfd::FileDialog::new();
        if let Some(d) = initial_dir {
            let p = PathBuf::from(d);
            if p.is_dir() {
                dlg = dlg.set_directory(p);
            }
        }
        dlg.pick_folder().map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pick_file(title: String, ext: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_title(&title)
            .add_filter(&title, &[ext.as_str()])
            .pick_file()
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_file_dialog(default_name: String, ext: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_file_name(&default_name)
            .add_filter("File", &[ext.as_str()])
            .save_file()
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn autodetect_skeleton_for_mods(mods_root: String) -> String {
    let mut tmp = AppConfig::default();
    tmp.skeleton_path = PathBuf::new();
    tmp.mods_root = PathBuf::from(mods_root);
    if tmp.try_autodetect_skeleton() {
        tmp.skeleton_path.to_string_lossy().into_owned()
    } else {
        String::new()
    }
}

#[tauri::command]
pub async fn select_scene(state: State<'_, AppState>, scene_idx: usize) -> Result<SelectedSceneInfoDto, String> {
    let cfg = lock_or_recover(&state.cfg).clone();
    let lib = lock_or_recover(&state.lib).clone();
    let scene = lib
        .scenes
        .get(scene_idx)
        .ok_or_else(|| format!("Invalid scene index {}", scene_idx))?;
    let pack_root = &lib.packs[scene.pack_index].root_dir;

    let (duration, clip_error) = match load_scene_clips(scene) {
        Ok(clips) => {
            let dur = clips.iter().map(|c| c.duration).fold(0.0f32, f32::max).max(0.5);
            *lock_or_recover(&state.active_clips) = Some(ActiveClipsCache {
                scene_idx,
                clips,
            });
            (dur, None)
        }
        Err(e) => {
            *lock_or_recover(&state.active_clips) = None;
            (1.0, Some(e.to_string()))
        }
    };

    let mut icon_refs = HashMap::new();
    let mut dds_paths = HashMap::new();
    for &th in &MeshTheme::ALL_ICON_THEMES {
        icon_refs.insert(th.slug().to_string(), compute_icon_ref(scene, th));
        dds_paths.insert(
            th.slug().to_string(),
            compute_dds_path(scene, pack_root, th, &cfg)
                .to_string_lossy()
                .into_owned(),
        );
    }
    for st in &cfg.custom_styles {
        icon_refs.insert(st.id.clone(), compute_icon_ref_for_slug(scene, &st.id));
        dds_paths.insert(
            st.id.clone(),
            compute_dds_path_for_slug(scene, pack_root, &st.id, &cfg)
                .to_string_lossy()
                .into_owned(),
        );
    }

    Ok(SelectedSceneInfoDto {
        scene_idx,
        duration,
        clip_error,
        forged_themes: forged_themes_for_scene(scene, pack_root, &cfg),
        forged_custom_styles: forged_custom_styles_for_scene(scene, pack_root, &cfg),
        icon_refs,
        dds_paths,
    })
}

#[tauri::command]
pub fn save_scene_override(
    state: State<'_, AppState>,
    scene_key: String,
    ov: SceneOverride,
    scene_idx: Option<usize>,
) -> Result<(), String> {
    let save_per_pack = lock_or_recover(&state.cfg).save_overrides_per_pack;
    let pack_root = if save_per_pack {
        let lib = lock_or_recover(&state.lib);
        let pi = scene_idx
            .and_then(|idx| lib.scenes.get(idx).map(|s| s.pack_index))
            .or_else(|| {
                let ck = canonical_override_key(&scene_key);
                lib.scenes
                    .iter()
                    .find(|s| canonical_override_key(&s.stem) == ck)
                    .map(|s| s.pack_index)
            });
        pi.and_then(|i| lib.packs.get(i).map(|p| p.root_dir.clone()))
    } else {
        None
    };

    OverrideStore::persist_scene_override_to_disk(
        pack_root.as_deref(),
        &scene_key,
        ov.clone(),
        save_per_pack,
    )
    .map_err(|e| format!("Failed to save overrides: {}", e))?;

    let mut store = lock_or_recover(&state.overrides);
    store.set(&scene_key, ov);
    Ok(())
}

/// Fast raw-RGBA binary render for the interactive 3D rough viewport (~2ms round-trip = 60+ FPS).
/// Payload layout: `[width: u32][height: u32][az: f32][el: f32][zoom: f32][pan_x: f32][pan_y: f32][RGBA8...]` (little-endian).
/// When `lock_camera` is `Some(true)` (during playback or timeline scrubbing), the resolved world-space
/// orthographic tripod camera is cached per `(scene_idx, camera/visibility settings)` so animation motion
/// never triggers auto-angle flips, zoom breathing, or pan wobble while live orbiting/zooming still updates immediately.
#[tauri::command]
pub async fn render_rough_preview(
    state: State<'_, AppState>,
    scene_idx: usize,
    time_norm: f32,
    camera: Option<CameraOverride>,
    actor_sos_bends: Option<BTreeMap<usize, i32>>,
    show_schlong: Option<bool>,
    show_anim_objects: Option<bool>,
    hidden_anim_objects: Option<Vec<String>>,
    show_furniture: Option<bool>,
    size: usize,
    lock_camera: Option<bool>,
) -> Result<Response, String> {
    let eng = lock_or_recover(&state.engine)
        .clone()
        .ok_or_else(|| "Skeleton/NIF meshes not loaded".to_string())?;
    let cfg = lock_or_recover(&state.cfg).clone();
    let lib = lock_or_recover(&state.lib).clone();
    let prop_cache = lock_or_recover(&state.prop_cache).clone();
    let furn_cache = lock_or_recover(&state.furn_cache).clone();
    let scene = lib
        .scenes
        .get(scene_idx)
        .ok_or_else(|| "Scene index out of bounds".to_string())?;

    // Use cached clips if already selected; otherwise load on demand
    let clips = {
        let mut cache = lock_or_recover(&state.active_clips);
        if cache.as_ref().map(|c| c.scene_idx) != Some(scene_idx) {
            let loaded = load_scene_clips(scene).map_err(|e| e.to_string())?;
            *cache = Some(ActiveClipsCache {
                scene_idx,
                clips: loaded,
            });
        }
        cache
            .as_ref()
            .map(|c| c.clips.clone())
            .ok_or_else(|| "Failed to cache animation clips".to_string())?
    };

    let posed = pose_scene_from_clips(
        &eng.skeleton,
        scene,
        &clips,
        time_norm,
        cfg.schlong_scale,
        None,
        actor_sos_bends.as_ref(),
    )
    .map_err(|e| e.to_string())?;

    let show_props = show_anim_objects.unwrap_or(cfg.include_anim_objects);
    let hidden_props = hidden_anim_objects.unwrap_or_default();
    let loaded_props = resolve_scene_prop_meshes(scene, &prop_cache, show_props, &hidden_props);
    let prop_refs: Vec<(&AnimObjectMesh, usize)> = loaded_props
        .iter()
        .map(|(m, aid)| (m.as_ref(), *aid))
        .collect();
    let show_furn = show_furniture.unwrap_or(cfg.include_furniture);
    let loaded_furn = resolve_scene_furniture_mesh(scene, &furn_cache, show_furn);
    let furn_arg = loaded_furn.as_deref().map(|f| (f, [0.0f32; 4]));
    let has_bend_ov = actor_sos_bends.as_ref().map(|m| !m.is_empty()).unwrap_or(false);
    let eff_schlong = effective_show_schlong(&cfg, scene, show_schlong, has_bend_ov);

    let cam_key = playback_camera_key(
        camera,
        eff_schlong,
        show_props,
        &hidden_props,
        show_furn,
        cfg.auto_body_focus,
        cfg.schlong_scale,
    );
    let fixed_world_cam = if lock_camera.unwrap_or(false) {
        let cache = lock_or_recover(&state.playback_camera);
        cache
            .as_ref()
            .filter(|c| c.scene_idx == scene_idx && c.cam_key == cam_key)
            .map(|c| (c.world_cam, c.eff_cam))
    } else {
        None
    };

    let sz = size.clamp(128, 512);
    let (rgba, eff_cam, world_cam) = render_skinned_scene_with_props_and_world_camera(
        &posed,
        &eng.female,
        &eng.male,
        &eng.bind_world,
        &prop_refs,
        furn_arg,
        sz,
        MeshTheme::Shaded,
        camera,
        fixed_world_cam,
        true,
        false,
        false,
        None,
        scene.detected_activity,
        scene.detected_secondary_activity,
        None,
        cfg.auto_body_focus,
        eff_schlong,
    );

    if fixed_world_cam.is_none() {
        if let Some(wc) = world_cam {
            *lock_or_recover(&state.playback_camera) = Some(PlaybackCameraCache {
                scene_idx,
                cam_key,
                world_cam: wc,
                eff_cam,
            });
        }
    }

    let mut out = Vec::with_capacity(28 + rgba.len());
    out.extend_from_slice(&(sz as u32).to_le_bytes());
    out.extend_from_slice(&(sz as u32).to_le_bytes());
    out.extend_from_slice(&eff_cam.azimuth_deg.to_le_bytes());
    out.extend_from_slice(&eff_cam.elevation_deg.to_le_bytes());
    out.extend_from_slice(&eff_cam.zoom.to_le_bytes());
    out.extend_from_slice(&eff_cam.pan_x.to_le_bytes());
    out.extend_from_slice(&eff_cam.pan_y.to_le_bytes());
    out.extend_from_slice(&rgba);
    Ok(Response::new(out))
}

/// Return raw RGBA binary for one theme preview (either decoded from forged `.dds` on disk or rendered live).
/// Payload layout: `[width: u32][height: u32][from_disk: u32][RGBA8...]`.
#[tauri::command]
pub async fn render_theme_preview(
    state: State<'_, AppState>,
    scene_idx: usize,
    theme: MeshTheme,
    time_norm: f32,
    camera: Option<CameraOverride>,
    actor_sos_bends: Option<BTreeMap<usize, i32>>,
    show_schlong: Option<bool>,
    show_anim_objects: Option<bool>,
    hidden_anim_objects: Option<Vec<String>>,
    show_furniture: Option<bool>,
    show_magic_badge: Option<bool>,
    show_climax_badge: Option<bool>,
    show_pack_badge: Option<bool>,
    intent_badge: Option<IntentBadgeOverride>,
    activity_badge: Option<ActivityBadgeOverride>,
    secondary_activity_badge: Option<ActivityBadgeOverride>,
    prefer_disk: bool,
) -> Result<Response, String> {
    let cfg = lock_or_recover(&state.cfg).clone();
    let lib = lock_or_recover(&state.lib).clone();
    let prop_cache = lock_or_recover(&state.prop_cache).clone();
    let furn_cache = lock_or_recover(&state.furn_cache).clone();
    let scene = lib
        .scenes
        .get(scene_idx)
        .ok_or_else(|| "Scene index out of bounds".to_string())?;
    let pack_root = &lib.packs[scene.pack_index].root_dir;

    if prefer_disk {
        let dds_path = compute_dds_path(scene, pack_root, theme, &cfg);
        if dds_path.is_file() {
            if let Ok((w, h, rgba)) = dds::read_dds_dxt5(&dds_path) {
                let mut out = Vec::with_capacity(12 + rgba.len());
                out.extend_from_slice(&w.to_le_bytes());
                out.extend_from_slice(&h.to_le_bytes());
                out.extend_from_slice(&1u32.to_le_bytes());
                out.extend_from_slice(&rgba);
                return Ok(Response::new(out));
            }
        }
    }

    let eng = lock_or_recover(&state.engine)
        .clone()
        .ok_or_else(|| "Skeleton/NIF meshes not loaded".to_string())?;

    let clips = {
        let mut cache = lock_or_recover(&state.active_clips);
        if cache.as_ref().map(|c| c.scene_idx) != Some(scene_idx) {
            let loaded = load_scene_clips(scene).map_err(|e| e.to_string())?;
            *cache = Some(ActiveClipsCache {
                scene_idx,
                clips: loaded,
            });
        }
        cache
            .as_ref()
            .map(|c| c.clips.clone())
            .ok_or_else(|| "Failed to cache animation clips".to_string())?
    };

    let posed = pose_scene_from_clips(
        &eng.skeleton,
        scene,
        &clips,
        time_norm,
        cfg.schlong_scale,
        None,
        actor_sos_bends.as_ref(),
    )
    .map_err(|e| e.to_string())?;

    let show_props = show_anim_objects.unwrap_or(cfg.include_anim_objects);
    let hidden_props = hidden_anim_objects.unwrap_or_default();
    let loaded_props = resolve_scene_prop_meshes(scene, &prop_cache, show_props, &hidden_props);
    let prop_refs: Vec<(&AnimObjectMesh, usize)> = loaded_props
        .iter()
        .map(|(m, aid)| (m.as_ref(), *aid))
        .collect();
    let show_furn = show_furniture.unwrap_or(cfg.include_furniture);
    let loaded_furn = resolve_scene_furniture_mesh(scene, &furn_cache, show_furn);
    let furn_arg = loaded_furn.as_deref().map(|f| (f, [0.0f32; 4]));
    let show_magic = show_magic_badge.unwrap_or(cfg.include_magic_badge && scene.has_magic_tag);
    let clips_have_climax =
        scene.has_climax_annotation || clips.iter().any(|c| c.has_ostim_climax());
    let show_climax = show_climax_badge.unwrap_or(cfg.include_climax_badge && clips_have_climax);
    let eff_intent = match intent_badge {
        Some(ov_i) => ov_i.into_badge(),
        None => {
            if cfg.include_intent_badge {
                scene.detected_intent
            } else {
                None
            }
        }
    };
    let eff_activity = match activity_badge {
        Some(ov_a) => ov_a.into_badge(),
        None => {
            if cfg.include_activity_badge {
                scene.detected_activity
            } else {
                None
            }
        }
    };
    let eff_secondary_activity = match secondary_activity_badge {
        Some(ov_a) => ov_a.into_badge(),
        None => {
            if cfg.include_activity_badge {
                scene.detected_secondary_activity
            } else {
                None
            }
        }
    };

    let has_bend_ov = actor_sos_bends.as_ref().map(|m| !m.is_empty()).unwrap_or(false);
    let eff_schlong = effective_show_schlong(&cfg, scene, show_schlong, has_bend_ov);
    let show_pack = show_pack_badge.unwrap_or(cfg.include_pack_badge);
    let pack_badge_arg = if show_pack {
        scene.pack_badge.as_deref()
    } else {
        None
    };
    let sz = cfg.icon_size;
    let (rgba, _) = render_skinned_scene_with_props(
        &posed,
        &eng.female,
        &eng.male,
        &eng.bind_world,
        &prop_refs,
        furn_arg,
        sz,
        theme,
        camera,
        false,
        show_magic,
        show_climax,
        eff_intent,
        eff_activity,
        eff_secondary_activity,
        pack_badge_arg,
        cfg.auto_body_focus,
        eff_schlong,
    );
    let mut out = Vec::with_capacity(12 + rgba.len());
    out.extend_from_slice(&(sz as u32).to_le_bytes());
    out.extend_from_slice(&(sz as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&rgba);
    Ok(Response::new(out))
}

/// Discover available female (3BA / CBBE / BHUNP / Softbody / BodySlide) and male (HIMBO / SOS / BodySlide)
/// body NIF presets inside `mods_root`, sorted by MO2 VFS priority when an MO2 instance is detected.
#[tauri::command]
pub fn list_body_presets(mods_root: String, mo2_profile: Option<String>) -> BodyPresetsDto {
    let root = PathBuf::from(&mods_root);
    if mods_root.trim().is_empty() || !root.is_dir() {
        return BodyPresetsDto {
            female: Vec::new(),
            male: Vec::new(),
        };
    }

    let mo2 = detect_mo2_for_mods_dir(&root, mo2_profile.as_deref());
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();

    if let Some(ref m) = mo2 {
        m.sort_by_vfs_priority(&mut dirs, true);
    } else {
        dirs.sort();
    }

    let detect_tags = |name: &str| -> Vec<String> {
        let l = name.to_ascii_lowercase();
        let mut tags = Vec::new();
        if l.contains("3ba") || l.contains("3bbb") {
            tags.push("3BA".to_string());
        } else if l.contains("bhunp") {
            tags.push("BHUNP".to_string());
        } else if l.contains("cbbe") {
            tags.push("CBBE".to_string());
        }
        if l.contains("himbo") {
            tags.push("HIMBO".to_string());
        }
        if l.contains("softbody") {
            tags.push("Softbody".to_string());
        }
        if l.contains("bodyslide") || l.contains("output") || l.contains("refit") {
            tags.push("BodySlide".to_string());
        }
        if l.contains("tng") || l.contains("gentleman") {
            tags.push("TNG".to_string());
        } else if l.contains("sos") {
            tags.push("SOS".to_string());
        }
        tags
    };

    const F_RELS: &[&str] = &[
        r"meshes\actors\character\character assets\femalebody_1.nif",
        r"meshes\actors\character\character assets\femalebody_0.nif",
    ];
    const M_RELS: &[&str] = &[
        r"meshes\actors\character\character assets\malebody_1.nif",
        r"meshes\actors\character\character assets\malebody_0.nif",
    ];

    let mut female = Vec::new();
    let mut male = Vec::new();
    let mut found_f_winner = false;
    let mut found_m_winner = false;

    for dir in dirs {
        let mod_name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if mod_name.is_empty() {
            continue;
        }
        let enabled = mo2
            .as_ref()
            .map(|m| m.is_mod_enabled(&dir))
            .unwrap_or(true);
        let tags = detect_tags(&mod_name);

        if let Some(nif) = F_RELS.iter().map(|r| dir.join(r)).find(|p| p.is_file()) {
            let is_winner = enabled && !found_f_winner;
            if is_winner {
                found_f_winner = true;
            }
            female.push(BodyPresetDto {
                mod_name: mod_name.clone(),
                nif_path: nif.to_string_lossy().into_owned(),
                enabled,
                is_mo2_winner: is_winner,
                tags: tags.clone(),
            });
        }
        if let Some(nif) = M_RELS.iter().map(|r| dir.join(r)).find(|p| p.is_file()) {
            let is_winner = enabled && !found_m_winner;
            if is_winner {
                found_m_winner = true;
            }
            male.push(BodyPresetDto {
                mod_name,
                nif_path: nif.to_string_lossy().into_owned(),
                enabled,
                is_mo2_winner: is_winner,
                tags,
            });
        }
    }

    BodyPresetsDto { female, male }
}

/// Return raw RGBA binary for one user-defined custom style preview (either decoded from forged `.dds`
/// on disk or rendered live using the supplied `custom_style` spec).
/// Payload layout: `[width: u32][height: u32][from_disk: u32][RGBA8...]`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn render_custom_style_preview(
    state: State<'_, AppState>,
    scene_idx: usize,
    custom_style: CustomStyleSpec,
    time_norm: f32,
    camera: Option<CameraOverride>,
    actor_sos_bends: Option<BTreeMap<usize, i32>>,
    show_schlong: Option<bool>,
    show_anim_objects: Option<bool>,
    hidden_anim_objects: Option<Vec<String>>,
    show_furniture: Option<bool>,
    show_magic_badge: Option<bool>,
    show_climax_badge: Option<bool>,
    show_pack_badge: Option<bool>,
    intent_badge: Option<IntentBadgeOverride>,
    activity_badge: Option<ActivityBadgeOverride>,
    secondary_activity_badge: Option<ActivityBadgeOverride>,
    prefer_disk: bool,
) -> Result<Response, String> {
    let cfg = lock_or_recover(&state.cfg).clone();
    let lib = lock_or_recover(&state.lib).clone();
    let prop_cache = lock_or_recover(&state.prop_cache).clone();
    let furn_cache = lock_or_recover(&state.furn_cache).clone();
    let scene = lib
        .scenes
        .get(scene_idx)
        .ok_or_else(|| "Scene index out of bounds".to_string())?;
    let pack_root = &lib.packs[scene.pack_index].root_dir;

    if prefer_disk && !custom_style.id.trim().is_empty() {
        let dds_path = compute_dds_path_for_slug(scene, pack_root, &custom_style.id, &cfg);
        if dds_path.is_file() {
            if let Ok((w, h, rgba)) = dds::read_dds_dxt5(&dds_path) {
                let mut out = Vec::with_capacity(12 + rgba.len());
                out.extend_from_slice(&w.to_le_bytes());
                out.extend_from_slice(&h.to_le_bytes());
                out.extend_from_slice(&1u32.to_le_bytes());
                out.extend_from_slice(&rgba);
                return Ok(Response::new(out));
            }
        }
    }

    let eng = lock_or_recover(&state.engine)
        .clone()
        .ok_or_else(|| "Skeleton/NIF meshes not loaded".to_string())?;

    let clips = {
        let mut cache = lock_or_recover(&state.active_clips);
        if cache.as_ref().map(|c| c.scene_idx) != Some(scene_idx) {
            let loaded = load_scene_clips(scene).map_err(|e| e.to_string())?;
            *cache = Some(ActiveClipsCache {
                scene_idx,
                clips: loaded,
            });
        }
        cache
            .as_ref()
            .map(|c| c.clips.clone())
            .ok_or_else(|| "Failed to cache animation clips".to_string())?
    };

    let posed = pose_scene_from_clips(
        &eng.skeleton,
        scene,
        &clips,
        time_norm,
        cfg.schlong_scale,
        None,
        actor_sos_bends.as_ref(),
    )
    .map_err(|e| e.to_string())?;

    let show_props = show_anim_objects.unwrap_or(cfg.include_anim_objects);
    let hidden_props = hidden_anim_objects.unwrap_or_default();
    let loaded_props = resolve_scene_prop_meshes(scene, &prop_cache, show_props, &hidden_props);
    let prop_refs: Vec<(&AnimObjectMesh, usize)> = loaded_props
        .iter()
        .map(|(m, aid)| (m.as_ref(), *aid))
        .collect();
    let show_furn = show_furniture.unwrap_or(cfg.include_furniture);
    let loaded_furn = resolve_scene_furniture_mesh(scene, &furn_cache, show_furn);
    let furn_arg = loaded_furn.as_deref().map(|f| (f, [0.0f32; 4]));
    let show_magic = show_magic_badge.unwrap_or(cfg.include_magic_badge && scene.has_magic_tag);
    let clips_have_climax =
        scene.has_climax_annotation || clips.iter().any(|c| c.has_ostim_climax());
    let show_climax = show_climax_badge.unwrap_or(cfg.include_climax_badge && clips_have_climax);
    let eff_intent = match intent_badge {
        Some(ov_i) => ov_i.into_badge(),
        None => {
            if cfg.include_intent_badge {
                scene.detected_intent
            } else {
                None
            }
        }
    };
    let eff_activity = match activity_badge {
        Some(ov_a) => ov_a.into_badge(),
        None => {
            if cfg.include_activity_badge {
                scene.detected_activity
            } else {
                None
            }
        }
    };
    let eff_secondary_activity = match secondary_activity_badge {
        Some(ov_a) => ov_a.into_badge(),
        None => {
            if cfg.include_activity_badge {
                scene.detected_secondary_activity
            } else {
                None
            }
        }
    };

    let has_bend_ov = actor_sos_bends.as_ref().map(|m| !m.is_empty()).unwrap_or(false);
    let eff_schlong = effective_show_schlong(&cfg, scene, show_schlong, has_bend_ov);
    let show_pack = show_pack_badge.unwrap_or(cfg.include_pack_badge);
    let pack_badge_arg = if show_pack {
        scene.pack_badge.as_deref()
    } else {
        None
    };
    let sz = cfg.icon_size;
    let (rgba, _, _) = render_skinned_scene_with_style(
        &posed,
        &eng.female,
        &eng.male,
        &eng.bind_world,
        &prop_refs,
        furn_arg,
        sz,
        MeshTheme::Ostim,
        Some(&custom_style),
        camera,
        None,
        false,
        show_magic,
        show_climax,
        eff_intent,
        eff_activity,
        eff_secondary_activity,
        pack_badge_arg,
        cfg.auto_body_focus,
        eff_schlong,
    );
    let mut out = Vec::with_capacity(12 + rgba.len());
    out.extend_from_slice(&(sz as u32).to_le_bytes());
    out.extend_from_slice(&(sz as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&rgba);
    Ok(Response::new(out))
}

/// Read an already-forged `.dds` icon from disk for the Contact Sheet grid.
/// `theme` may be a built-in theme name (e.g. `"Ostim"`) or `"custom:<style_id>"`.
/// Payload layout: `[width: u32][height: u32][exists: u32][RGBA8...]` (returns 12 zero bytes if not forged).
#[tauri::command]
pub async fn read_forged_dds(
    state: State<'_, AppState>,
    scene_idx: usize,
    theme: String,
) -> Result<Response, String> {
    let cfg = lock_or_recover(&state.cfg).clone();
    let lib = lock_or_recover(&state.lib).clone();
    let Some(scene) = lib.scenes.get(scene_idx) else {
        return Ok(Response::new(vec![0u8; 12]));
    };
    let pack_root = &lib.packs[scene.pack_index].root_dir;
    let slug = resolve_style_slug(&theme);
    let dds_path = compute_dds_path_for_slug(scene, pack_root, &slug, &cfg);
    if dds_path.is_file() {
        if let Ok((w, h, rgba)) = dds::read_dds_dxt5(&dds_path) {
            let mut out = Vec::with_capacity(12 + rgba.len());
            out.extend_from_slice(&w.to_le_bytes());
            out.extend_from_slice(&h.to_le_bytes());
            out.extend_from_slice(&1u32.to_le_bytes());
            out.extend_from_slice(&rgba);
            return Ok(Response::new(out));
        }
    }
    Ok(Response::new(vec![0u8; 12]))
}

#[tauri::command]
pub async fn forge_single_scene(
    state: State<'_, AppState>,
    scene_idx: usize,
    time_norm: f32,
    camera: Option<CameraOverride>,
    actor_sos_bends: Option<BTreeMap<usize, i32>>,
    show_schlong: Option<bool>,
    show_anim_objects: Option<bool>,
    hidden_anim_objects: Option<Vec<String>>,
    show_furniture: Option<bool>,
    show_magic_badge: Option<bool>,
    show_climax_badge: Option<bool>,
    show_pack_badge: Option<bool>,
    intent_badge: Option<IntentBadgeOverride>,
    activity_badge: Option<ActivityBadgeOverride>,
    secondary_activity_badge: Option<ActivityBadgeOverride>,
) -> Result<ForgeSingleResultDto, String> {
    let eng = lock_or_recover(&state.engine)
        .clone()
        .ok_or_else(|| "Skeleton/NIF meshes not loaded".to_string())?;
    let cfg = lock_or_recover(&state.cfg).clone();
    let custom_styles = active_custom_styles(&cfg);
    if cfg.selected_themes.is_empty() && custom_styles.is_empty() {
        return Err("Select at least one theme or custom style first.".to_string());
    }
    let lib = lock_or_recover(&state.lib).clone();
    let prop_cache = lock_or_recover(&state.prop_cache).clone();
    let furn_cache = lock_or_recover(&state.furn_cache).clone();
    let scene = lib
        .scenes
        .get(scene_idx)
        .ok_or_else(|| "Scene index out of bounds".to_string())?
        .clone();
    let pack_root = lib.packs[scene.pack_index].root_dir.clone();

    let ov = SceneOverride {
        time: if (time_norm - cfg.default_time).abs() > 0.002 {
            Some(time_norm)
        } else {
            None
        },
        camera,
        sos_bend: None,
        actor_sos_bends: actor_sos_bends.unwrap_or_default(),
        show_schlong,
        show_anim_objects,
        hidden_anim_objects: hidden_anim_objects.unwrap_or_default(),
        show_furniture,
        show_magic_badge,
        show_climax_badge,
        show_pack_badge,
        intent_badge,
        activity_badge,
        secondary_activity_badge,
    };
    OverrideStore::persist_scene_override_to_disk(
        Some(&pack_root),
        &scene.stem,
        ov.clone(),
        cfg.save_overrides_per_pack,
    )
    .map_err(|e| format!("Failed to save overrides: {}", e))?;
    {
        let mut store = lock_or_recover(&state.overrides);
        store.set(&scene.stem, ov.clone());
    }

    tauri::async_runtime::spawn_blocking(move || {
        let t0 = Instant::now();
        forge_scene_for_styles(
            &eng.skeleton,
            &eng.female,
            &eng.male,
            &eng.bind_world,
            &prop_cache,
            &furn_cache,
            &scene,
            &pack_root,
            &cfg.selected_themes,
            &custom_styles,
            &cfg,
            Some(&ov),
        )
        .map_err(|e| e.to_string())?;

        Ok(ForgeSingleResultDto {
            elapsed_ms: t0.elapsed().as_millis() as u64,
            forged_themes: forged_themes_for_scene(&scene, &pack_root, &cfg),
            forged_custom_styles: forged_custom_styles_for_scene(&scene, &pack_root, &cfg),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn start_batch_forge(
    state: State<'_, AppState>,
    label: String,
    scene_indices: Vec<usize>,
    missing_only: bool,
) -> Result<usize, String> {
    if lock_or_recover(&state.batch_job).is_some() {
        return Err("A batch forge job is already running.".to_string());
    }
    let eng = lock_or_recover(&state.engine)
        .clone()
        .ok_or_else(|| "Skeleton/NIF meshes not loaded (check Settings).".to_string())?;
    let cfg = lock_or_recover(&state.cfg).clone();
    let custom_styles = active_custom_styles(&cfg);
    if cfg.selected_themes.is_empty() && custom_styles.is_empty() {
        return Err("Select at least one theme or custom style first.".to_string());
    }
    let lib = lock_or_recover(&state.lib).clone();
    let overrides = lock_or_recover(&state.overrides).clone();
    let themes = cfg.selected_themes.clone();
    let total_styles = themes.len() + custom_styles.len();

    let targets: Vec<usize> = scene_indices
        .into_iter()
        .filter(|&si| {
            let Some(s) = lib.scenes.get(si) else { return false };
            if !s.has_all_hkx {
                return false;
            }
            if !missing_only {
                return true;
            }
            let pr = &lib.packs[s.pack_index].root_dir;
            themes.iter().any(|&th| !compute_dds_path(s, pr, th, &cfg).is_file())
                || custom_styles
                    .iter()
                    .any(|st| !compute_dds_path_for_slug(s, pr, &st.id, &cfg).is_file())
        })
        .collect();

    let total = targets.len();
    if total == 0 {
        return Ok(0);
    }

    let done = Arc::new(AtomicUsize::new(0));
    let errors = Arc::new(AtomicUsize::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let finished_msg = Arc::new(Mutex::new(None));

    let done_c = Arc::clone(&done);
    let errors_c = Arc::clone(&errors);
    let cancel_c = Arc::clone(&cancel);
    let fin_c = Arc::clone(&finished_msg);
    let prop_cache_c = lock_or_recover(&state.prop_cache).clone();
    let furn_cache_c = lock_or_recover(&state.furn_cache).clone();
    let lbl_c = label.clone();

    std::thread::spawn(move || {
        let t0 = Instant::now();
        targets.par_iter().for_each(|&si| {
            if cancel_c.load(Ordering::Relaxed) {
                return;
            }
            let scene = &lib.scenes[si];
            let pack_root = &lib.packs[scene.pack_index].root_dir;
            let ov = overrides.get(&scene.stem);
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                forge_scene_for_styles(
                    &eng.skeleton,
                    &eng.female,
                    &eng.male,
                    &eng.bind_world,
                    &prop_cache_c,
                    &furn_cache_c,
                    scene,
                    pack_root,
                    &themes,
                    &custom_styles,
                    &cfg,
                    ov,
                )
            }));
            if !matches!(res, Ok(Ok(_))) {
                errors_c.fetch_add(1, Ordering::Relaxed);
            }
            done_c.fetch_add(1, Ordering::Relaxed);
        });
        let cancelled = cancel_c.load(Ordering::Relaxed);
        let d = done_c.load(Ordering::Relaxed);
        let e = errors_c.load(Ordering::Relaxed);
        let msg = if cancelled {
            format!("Cancelled '{}': forged {}/{} ({} errors).", lbl_c, d, total, e)
        } else {
            format!(
                "Forged '{}': {} scene(s) × {} style(s) in {:.2}s ({} errors).",
                lbl_c,
                d,
                total_styles,
                t0.elapsed().as_secs_f32(),
                e
            )
        };
        *lock_or_recover(&fin_c) = Some(msg);
    });

    *lock_or_recover(&state.batch_job) = Some(BatchJobState {
        label,
        job_kind: "studio3d".to_string(),
        total,
        done,
        errors,
        cancel,
        finished_msg,
    });
    Ok(total)
}

#[tauri::command]
pub fn get_batch_progress(state: State<'_, AppState>) -> BatchProgressDto {
    let mut guard = lock_or_recover(&state.batch_job);
    if let Some(ref job) = *guard {
        let done = job.done.load(Ordering::Relaxed);
        let errors = job.errors.load(Ordering::Relaxed);
        let fin = lock_or_recover(&job.finished_msg).take();
        let dto = BatchProgressDto {
            running: fin.is_none(),
            label: job.label.clone(),
            job_kind: job.job_kind.clone(),
            done,
            total: job.total,
            errors,
            finished_msg: fin.clone(),
        };
        if fin.is_some() {
            *guard = None;
        }
        return dto;
    }
    BatchProgressDto {
        running: false,
        label: String::new(),
        job_kind: String::new(),
        done: 0,
        total: 0,
        errors: 0,
        finished_msg: None,
    }
}

#[tauri::command]
pub fn cancel_batch_forge(state: State<'_, AppState>) {
    if let Some(ref job) = *lock_or_recover(&state.batch_job) {
        job.cancel.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub async fn export_overrides_per_pack_cmd(
    state: State<'_, AppState>,
    pack_indices: Option<Vec<usize>>,
    in_place: bool,
    prune_central: bool,
) -> Result<ExportOverridesResult, String> {
    let cfg = lock_or_recover(&state.cfg).clone();
    let lib = lock_or_recover(&state.lib).clone();
    let overrides = lock_or_recover(&state.overrides).clone();
    let out_dir = cfg.output_root.join("Overrides_Export");
    let save_per_pack = cfg.save_overrides_per_pack;

    let (res, refreshed_ov) = tauri::async_runtime::spawn_blocking(move || {
        let res = export_overrides_per_pack(
            &lib,
            &overrides,
            pack_indices.as_deref(),
            in_place,
            &out_dir,
            prune_central,
            None,
        )
        .map_err(|e| e.to_string())?;
        let refreshed_ov = if in_place || prune_central {
            Some(OverrideStore::load_merged_for_library(&lib, save_per_pack))
        } else {
            None
        };
        Ok::<_, String>((res, refreshed_ov))
    })
    .await
    .map_err(|e| e.to_string())??;

    if let Some(ov) = refreshed_ov {
        *lock_or_recover(&state.overrides) = ov;
    }
    Ok(res)
}

#[tauri::command]
pub async fn export_contact_sheet(
    state: State<'_, AppState>,
    scene_indices: Vec<usize>,
    theme: String,
    dest_path: String,
) -> Result<usize, String> {
    let cfg = lock_or_recover(&state.cfg).clone();
    let lib = lock_or_recover(&state.lib).clone();
    let slug = resolve_style_slug(&theme);
    tauri::async_runtime::spawn_blocking(move || {
        let paths: Vec<PathBuf> = scene_indices
            .iter()
            .filter_map(|&si| lib.scenes.get(si))
            .map(|s| {
                let pr = &lib.packs[s.pack_index].root_dir;
                compute_dds_path_for_slug(s, pr, &slug, &cfg)
            })
            .collect();
        export_contact_sheet_png(&paths, cfg.icon_size as u32, 8, &PathBuf::from(dest_path))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportCustomStyleResult {
    pub file_path: String,
    pub style_id: String,
    pub ini_line: String,
}

#[tauri::command]
pub async fn export_custom_style_for_skse(
    state: State<'_, AppState>,
    style: CustomStyleSpec,
    dest_root: Option<String>,
) -> Result<ExportCustomStyleResult, String> {
    let cfg = lock_or_recover(&state.cfg).clone();
    let root = match dest_root {
        Some(raw) if !raw.trim().is_empty() => PathBuf::from(raw.trim()),
        _ => cfg.output_root.clone(),
    };
    let clean_id = crate::mesh_render::sanitize_custom_style_id(&style.id);
    let mut normalized = style;
    normalized.id = clean_id.clone();

    let styles_dir = root
        .join("SKSE")
        .join("Plugins")
        .join("OIconForge")
        .join("styles");
    std::fs::create_dir_all(&styles_dir).map_err(|e| format!("Failed to create {}: {}", styles_dir.display(), e))?;
    let file_path = styles_dir.join(format!("{}.json", clean_id));
    let json = serde_json::to_string_pretty(&normalized).map_err(|e| e.to_string())?;
    std::fs::write(&file_path, json).map_err(|e| format!("Failed to write {}: {}", file_path.display(), e))?;

    Ok(ExportCustomStyleResult {
        file_path: file_path.to_string_lossy().to_string(),
        ini_line: format!("Theme = {}", clean_id),
        style_id: clean_id,
    })
}

