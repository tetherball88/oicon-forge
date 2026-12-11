use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use oiconforge_lib::animobj::AnimObjMeshCache;
use oiconforge_lib::dds;
use oiconforge_lib::furniture::{autodetect_skyrim_data_dir, BsaArchive, FurnitureMeshCache};
use oiconforge_lib::hkx::{load_animation, load_skeleton, load_skeleton_bytes, QsTransform, Skeleton};
use oiconforge_lib::mesh_render::{render_skinned_scene, MeshTheme};
use oiconforge_lib::mo2::{detect_mo2_for_mods_dir, Mo2ModFilter};
use oiconforge_lib::nif::{
    compute_bind_world_poses, load_default_character_meshes_with_context, CharacterMeshSet,
};
use oiconforge_lib::pose::{
    evaluate_actor_pose, resolve_unknown_actor_sexes, ActorOffset, PosedActor, Sex,
};
use oiconforge_lib::project::{
    app_storage_dir, clean_pack_name, compute_dds_path, export_overrides_per_pack,
    forge_scene_for_themes, load_pack_overrides, scan_library_with_options, strip_bom, AppConfig,
    OverrideStore,
};
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use walkdir::WalkDir;

#[derive(Parser)]
#[command(
    name = "oiconforge-cli",
    about = "OIconForge Headless CLI — Forge 128x128 DXT5 DDS OStim pose icons from Skyrim SE HKX & NIFs"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
enum ThemeArg {
    Ostim,
    Neon,
    SkyrimGold,
    MinimalWhite,
    Parchment,
    Clay,
    Shaded,
}

impl From<ThemeArg> for MeshTheme {
    fn from(t: ThemeArg) -> Self {
        match t {
            ThemeArg::Ostim => MeshTheme::Ostim,
            ThemeArg::Neon => MeshTheme::Neon,
            ThemeArg::SkyrimGold => MeshTheme::SkyrimGold,
            ThemeArg::MinimalWhite => MeshTheme::MinimalWhite,
            ThemeArg::Parchment => MeshTheme::Parchment,
            ThemeArg::Clay => MeshTheme::Clay,
            ThemeArg::Shaded => MeshTheme::Shaded,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
enum Mo2FilterArg {
    EnabledOnly,
    All,
    DisabledOnly,
}

impl From<Mo2FilterArg> for Mo2ModFilter {
    fn from(f: Mo2FilterArg) -> Self {
        match f {
            Mo2FilterArg::EnabledOnly => Mo2ModFilter::EnabledOnly,
            Mo2FilterArg::All => Mo2ModFilter::All,
            Mo2FilterArg::DisabledOnly => Mo2ModFilter::DisabledOnly,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    Batch {
        /// Optional path to `skeleton.hkx` (auto-detected from `--mods-root` / Skyrim Data / BSA when omitted)
        #[arg(long)]
        skeleton: Option<PathBuf>,
        #[arg(long)]
        pack_dir: PathBuf,
        #[arg(long)]
        out_dir: Option<PathBuf>,
        #[arg(long, default_value_t = 128)]
        size: usize,
        #[arg(long, default_value_t = 0.25)]
        time: f32,
        #[arg(long, value_enum, default_value_t = ThemeArg::Ostim)]
        theme: ThemeArg,
        #[arg(long, default_value_t = false)]
        all_themes: bool,
        /// Optional MO2 `mods/` or Skyrim `Data/` folder for modded body/head/schlong NIFs (falls back to vanilla BSA)
        #[arg(long)]
        mods_root: Option<PathBuf>,
        #[arg(long)]
        skyrim_data: Option<PathBuf>,
        #[arg(long)]
        schlong_nif: Option<PathBuf>,
        #[arg(long, default_value_t = 1.3)]
        schlong_scale: f32,
        #[arg(long, default_value_t = false)]
        no_schlong: bool,
        /// Render male schlong on every scene (disables default penile-action interaction filtering)
        #[arg(long, default_value_t = false)]
        always_schlong: bool,
        #[arg(long, default_value_t = false)]
        no_anim_objects: bool,
        #[arg(long, default_value_t = false)]
        no_furniture: bool,
        #[arg(long, default_value_t = false)]
        no_magic_badge: bool,
        #[arg(long, default_value_t = false)]
        no_climax_badge: bool,
        #[arg(long, default_value_t = false)]
        no_intent_badge: bool,
        #[arg(long, default_value_t = false)]
        no_activity_badge: bool,
        #[arg(long, default_value_t = false)]
        no_pack_badge: bool,
        #[arg(long, default_value_t = false)]
        full_body: bool,
        #[arg(long, default_value_t = false)]
        export_png: bool,
        /// Only forge first/origin entry scenes (by default all scenes are forged, matching GUI)
        #[arg(long, default_value_t = false)]
        first_scenes_only: bool,
        /// Legacy alias (now default behavior: forge all scenes)
        #[arg(long, default_value_t = false)]
        all_scenes: bool,
        #[arg(long)]
        limit: Option<usize>,
        /// Optional path to a curated `oiconforge_overrides.json` file
        #[arg(long)]
        overrides: Option<PathBuf>,
        /// Disable loading saved per-scene overrides
        #[arg(long, default_value_t = false)]
        no_overrides: bool,
        /// MO2 mod filter when --pack-dir points to an MO2 `mods/` folder
        #[arg(long, value_enum, default_value_t = Mo2FilterArg::EnabledOnly)]
        mo2_filter: Mo2FilterArg,
        /// Optional MO2 profile name override (defaults to selected_profile in ModOrganizer.ini)
        #[arg(long)]
        mo2_profile: Option<String>,
    },
    Scene {
        #[arg(long)]
        skeleton: Option<PathBuf>,
        #[arg(long)]
        scene_json: PathBuf,
        #[arg(long)]
        meshes_dir: PathBuf,
        #[arg(long)]
        out_dds: PathBuf,
        #[arg(long)]
        out_png: Option<PathBuf>,
        #[arg(long, default_value_t = 128)]
        size: usize,
        #[arg(long, default_value_t = 0.25)]
        time: f32,
        #[arg(long, value_enum, default_value_t = ThemeArg::Ostim)]
        theme: ThemeArg,
        #[arg(long)]
        mods_root: Option<PathBuf>,
        #[arg(long)]
        skyrim_data: Option<PathBuf>,
        #[arg(long)]
        schlong_nif: Option<PathBuf>,
        #[arg(long, default_value_t = 1.3)]
        schlong_scale: f32,
        #[arg(long, default_value_t = false)]
        no_schlong: bool,
    },
    Inspect {
        #[arg(long)]
        skeleton: PathBuf,
        #[arg(long, num_args = 1..)]
        hkx: Vec<PathBuf>,
        #[arg(long, default_value_t = 0.25)]
        time: f32,
    },
    /// Split/export per-scene overrides into per-pack SKSE/Plugins/OIconForge/overrides/<Pack>.json files
    ExportOverrides {
        /// Pack folder, workspace of packs, or MO2 `mods/` folder to scan
        #[arg(long)]
        pack_dir: PathBuf,
        /// Source overrides JSON file (defaults to shared oiconforge_overrides.json)
        #[arg(long)]
        overrides: Option<PathBuf>,
        /// Staging output directory (ignored when --in-place is set; writes SKSE/Plugins/OIconForge/overrides/<Pack>.json)
        #[arg(long)]
        out_dir: Option<PathBuf>,
        /// Write each `<Pack>.json` directly into `<pack_root>/SKSE/Plugins/OIconForge/overrides/`
        #[arg(long, default_value_t = false)]
        in_place: bool,
        /// Remove exported scene keys from the source overrides JSON file (unmatched keys are preserved)
        #[arg(long, default_value_t = false)]
        prune_source: bool,
        /// MO2 mod filter when --pack-dir points to an MO2 `mods/` folder
        #[arg(long, value_enum, default_value_t = Mo2FilterArg::EnabledOnly)]
        mo2_filter: Mo2FilterArg,
        /// Optional MO2 profile name override
        #[arg(long)]
        mo2_profile: Option<String>,
    },
}

#[derive(Debug, Deserialize)]
struct SceneJson {
    #[serde(default)]
    offset: Option<OffsetEntry>,
    #[serde(default)]
    speeds: Vec<SpeedEntry>,
    #[serde(default)]
    actors: Vec<ActorEntry>,
}

#[derive(Debug, Deserialize)]
struct SpeedEntry {
    #[serde(default)]
    animation: String,
}

#[derive(Debug, Deserialize)]
struct ActorEntry {
    #[serde(rename = "intendedSex", default)]
    intended_sex: String,
    #[serde(default = "default_one")]
    scale: f32,
    #[serde(rename = "animationIndex", default)]
    animation_index: Option<usize>,
    #[serde(default)]
    offset: Option<OffsetEntry>,
    #[serde(rename = "sosBend", default)]
    sos_bend: Option<i32>,
}

fn default_one() -> f32 {
    1.0
}

#[derive(Debug, Deserialize, Default)]
struct OffsetEntry {
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    z: f32,
    #[serde(default)]
    r: f32,
}

fn parse_sex(s: &str) -> Sex {
    match s.to_ascii_lowercase().as_str() {
        "female" | "f" => Sex::Female,
        "male" | "m" => Sex::Male,
        _ => Sex::Unknown,
    }
}

fn index_hkx_files(meshes_dir: &Path) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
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

#[allow(clippy::too_many_arguments)]
fn render_single_scene_file(
    skel: &Skeleton,
    female: &CharacterMeshSet,
    male: &CharacterMeshSet,
    bind_world: &HashMap<String, QsTransform>,
    scene_path: &Path,
    hkx_index: &HashMap<String, PathBuf>,
    size: usize,
    time_norm: f32,
    theme: MeshTheme,
    schlong_scale: f32,
) -> Result<Vec<u8>> {
    let raw = fs::read_to_string(scene_path)
        .with_context(|| format!("Failed to read {}", scene_path.display()))?;
    let scene: SceneJson = serde_json::from_str(strip_bom(&raw))
        .with_context(|| format!("Invalid JSON in {}", scene_path.display()))?;
    let anim_base = scene
        .speeds
        .first()
        .map(|s| s.animation.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("No speeds[0].animation in {}", scene_path.display()))?;

    let mut actor_sexes: Vec<Sex> = scene
        .actors
        .iter()
        .map(|a| parse_sex(&a.intended_sex))
        .collect();
    let has_sos: Vec<bool> = scene.actors.iter().map(|a| a.sos_bend.is_some()).collect();
    let scales: Vec<f32> = scene.actors.iter().map(|a| a.scale).collect();
    resolve_unknown_actor_sexes(&mut actor_sexes, &has_sos, &scales);

    let soff = scene.offset.as_ref();
    let mut posed: Vec<PosedActor> = Vec::with_capacity(scene.actors.len());
    for (idx, a) in scene.actors.iter().enumerate() {
        let anim_idx = a.animation_index.unwrap_or(idx);
        let key = format!("{}_{}.hkx", anim_base, anim_idx).to_ascii_lowercase();
        let hkx_path = hkx_index
            .get(&key)
            .ok_or_else(|| anyhow!("Missing HKX {} for {}", key, scene_path.display()))?;
        let clip = load_animation(hkx_path)?;
        let off = a.offset.as_ref();
        let offset = ActorOffset {
            x: off.map(|o| o.x).unwrap_or(0.0) + soff.map(|o| o.x).unwrap_or(0.0),
            y: off.map(|o| o.y).unwrap_or(0.0) + soff.map(|o| o.y).unwrap_or(0.0),
            z: off.map(|o| o.z).unwrap_or(0.0) + soff.map(|o| o.z).unwrap_or(0.0),
            r_deg: off.map(|o| o.r).unwrap_or(0.0) + soff.map(|o| o.r).unwrap_or(0.0),
            scale: a.scale,
            sos_bend: a.sos_bend.unwrap_or(0),
            schlong_scale,
        };
        posed.push(evaluate_actor_pose(
            skel,
            &clip,
            time_norm,
            idx,
            actor_sexes[idx],
            offset,
        )?);
    }
    Ok(render_skinned_scene(&posed, female, male, bind_world, size, theme))
}

fn cli_priority_mod_dirs(mods_root: &Path, mo2_profile: Option<&str>) -> Vec<PathBuf> {
    if mods_root.as_os_str().is_empty() || !mods_root.is_dir() {
        return Vec::new();
    }
    let Some(mo2) = detect_mo2_for_mods_dir(mods_root, mo2_profile) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = fs::read_dir(mods_root)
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

fn load_cli_skeleton(
    explicit: Option<&Path>,
    mods_root: &Path,
    priority_mod_dirs: &[PathBuf],
    skyrim_data: Option<&Path>,
) -> Result<Skeleton> {
    if let Some(p) = explicit {
        return load_skeleton(p);
    }
    const SKEL_RELS: &[&str] = &[
        r"meshes\actors\character\character assets\skeleton.hkx",
        r"meshes\actors\character\character assets female\skeleton_female.hkx",
    ];
    for dir in priority_mod_dirs {
        for rel in SKEL_RELS {
            let cand = dir.join(rel);
            if cand.is_file() {
                return load_skeleton(&cand);
            }
        }
    }
    let mut tmp = AppConfig::default();
    tmp.skeleton_path = PathBuf::new();
    tmp.mods_root = mods_root.to_path_buf();
    if tmp.try_autodetect_skeleton() && tmp.skeleton_path.is_file() {
        return load_skeleton(&tmp.skeleton_path);
    }
    if let Some(dd) = skyrim_data {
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
    anyhow::bail!("Could not auto-detect skeleton.hkx; pass --skeleton <PATH> or --skyrim-data <DIR>")
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Command::Batch {
            skeleton,
            pack_dir,
            out_dir,
            size,
            time,
            theme,
            all_themes,
            mods_root,
            skyrim_data,
            schlong_nif,
            schlong_scale,
            no_schlong,
            always_schlong,
            no_anim_objects,
            no_furniture,
            no_magic_badge,
            no_climax_badge,
            no_intent_badge,
            no_activity_badge,
            no_pack_badge,
            full_body,
            export_png,
            first_scenes_only,
            all_scenes,
            limit,
            overrides: overrides_path,
            no_overrides,
            mo2_filter,
            mo2_profile,
        } => {
            let t0 = Instant::now();
            let eff_mods_root = mods_root.unwrap_or_else(|| {
                if detect_mo2_for_mods_dir(&pack_dir, mo2_profile.as_deref()).is_some() {
                    pack_dir.clone()
                } else {
                    PathBuf::new()
                }
            });
            let priority_mod_dirs = cli_priority_mod_dirs(&eff_mods_root, mo2_profile.as_deref());
            let resolved_skyrim_data =
                skyrim_data.or_else(|| autodetect_skyrim_data_dir(&eff_mods_root));
            let skel = load_cli_skeleton(
                skeleton.as_deref(),
                &eff_mods_root,
                &priority_mod_dirs,
                resolved_skyrim_data.as_deref(),
            )?;
            let custom_schlong = schlong_nif
                .as_deref()
                .filter(|p| !p.as_os_str().is_empty() && p.is_file());
            let override_meshes = app_storage_dir().join("meshes");
            let (female, male) = load_default_character_meshes_with_context(
                &eff_mods_root,
                resolved_skyrim_data.as_deref(),
                &priority_mod_dirs,
                override_meshes.is_dir().then_some(override_meshes.as_path()),
                custom_schlong,
                true,
            )?;
            let bind_world = compute_bind_world_poses(&skel);
            let prop_cache =
                AnimObjMeshCache::with_skyrim_data_dir(resolved_skyrim_data.clone());
            let furn_cache =
                FurnitureMeshCache::new(resolved_skyrim_data.clone(), eff_mods_root.clone());

            let themes: Vec<MeshTheme> = if all_themes {
                MeshTheme::ALL_ICON_THEMES.to_vec()
            } else {
                vec![theme.into()]
            };
            let eff_mo2_filter: Mo2ModFilter = mo2_filter.into();
            let write_into_pack_dir = out_dir.is_none();
            let eff_first_only = first_scenes_only && !all_scenes;
            let cfg = AppConfig {
                scan_root: pack_dir.clone(),
                mods_root: eff_mods_root,
                skyrim_data_dir: resolved_skyrim_data,
                skeleton_path: skeleton.unwrap_or_default(),
                female_body_nif: None,
                male_body_nif: None,
                schlong_nif,
                include_schlong: !no_schlong,
                schlong_only_on_interaction: !always_schlong,
                schlong_scale,
                include_anim_objects: !no_anim_objects,
                include_furniture: !no_furniture,
                include_magic_badge: !no_magic_badge,
                include_climax_badge: !no_climax_badge,
                include_intent_badge: !no_intent_badge,
                include_activity_badge: !no_activity_badge,
                include_pack_badge: !no_pack_badge,
                auto_body_focus: !full_body,
                first_scenes_only: eff_first_only,
                mo2_mod_filter: eff_mo2_filter,
                mo2_profile: mo2_profile.clone(),
                output_root: out_dir.unwrap_or_else(|| pack_dir.clone()),
                write_into_pack_dir,
                save_overrides_per_pack: true,
                selected_themes: themes.clone(),
                custom_styles: Vec::new(),
                selected_custom_styles: Vec::new(),
                icon_size: size,
                default_time: time,
                export_png,
            };
            let lib = scan_library_with_options(
                &pack_dir,
                (!cfg.mods_root.as_os_str().is_empty()).then_some(cfg.mods_root.as_path()),
                eff_mo2_filter,
                mo2_profile.as_deref(),
            );
            let overrides = if no_overrides {
                OverrideStore::default()
            } else {
                let mut merged = OverrideStore::default();
                for pack in &lib.packs {
                    merged.merge_from(&load_pack_overrides(&pack.root_dir));
                }
                let central = if let Some(ref ov_p) = overrides_path {
                    OverrideStore::load_from_path(ov_p)?
                } else {
                    OverrideStore::load_or_default()
                };
                merged.merge_from(&central);
                merged
            };

            let mut target_indices: Vec<usize> = (0..lib.scenes.len())
                .filter(|&i| !eff_first_only || lib.scenes[i].is_first_scene)
                .collect();
            if let Some(lim) = limit {
                target_indices.truncate(lim);
            }

            println!(
                "OIconForge CLI: {} pack(s) [{}], forging {} scene(s) x {} theme(s)...",
                lib.packs.len(),
                lib.packs
                    .iter()
                    .map(|p| clean_pack_name(&p.root_dir))
                    .collect::<Vec<_>>()
                    .join(", "),
                target_indices.len(),
                themes.len(),
            );

            let ok_cnt = AtomicUsize::new(0);
            let err_cnt = AtomicUsize::new(0);

            target_indices.par_iter().for_each(|&si| {
                let scene = &lib.scenes[si];
                let pack_root = &lib.packs[scene.pack_index].root_dir;
                let ov = overrides.get(&scene.stem);
                match forge_scene_for_themes(
                    &skel,
                    &female,
                    &male,
                    &bind_world,
                    &prop_cache,
                    &furn_cache,
                    scene,
                    pack_root,
                    &themes,
                    &cfg,
                    ov,
                ) {
                    Ok(_) => {
                        ok_cnt.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(e) => {
                        eprintln!("Skip {}: {}", scene.key, e);
                        err_cnt.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });

            if let Some(&first_si) = target_indices.first() {
                let s = &lib.scenes[first_si];
                let p = compute_dds_path(s, &lib.packs[s.pack_index].root_dir, themes[0], &cfg);
                println!("Sample output: {}", p.display());
            }
            println!(
                "Done in {:.2}s! Forged {} scene(s) x {} theme(s) ({} errors).",
                t0.elapsed().as_secs_f32(),
                ok_cnt.load(Ordering::Relaxed),
                themes.len(),
                err_cnt.load(Ordering::Relaxed)
            );
            Ok(())
        }
        Command::Scene {
            skeleton,
            scene_json,
            meshes_dir,
            out_dds,
            out_png,
            size,
            time,
            theme,
            mods_root,
            skyrim_data,
            schlong_nif,
            schlong_scale,
            no_schlong,
        } => {
            let eff_mods_root = mods_root.unwrap_or_default();
            let priority_mod_dirs = cli_priority_mod_dirs(&eff_mods_root, None);
            let resolved_skyrim_data =
                skyrim_data.or_else(|| autodetect_skyrim_data_dir(&eff_mods_root));
            let skel = load_cli_skeleton(
                skeleton.as_deref(),
                &eff_mods_root,
                &priority_mod_dirs,
                resolved_skyrim_data.as_deref(),
            )?;
            let override_meshes = app_storage_dir().join("meshes");
            let (female, male) = load_default_character_meshes_with_context(
                &eff_mods_root,
                resolved_skyrim_data.as_deref(),
                &priority_mod_dirs,
                override_meshes.is_dir().then_some(override_meshes.as_path()),
                schlong_nif.as_deref(),
                !no_schlong,
            )?;
            let bind_world = compute_bind_world_poses(&skel);
            let hkx_index = index_hkx_files(&meshes_dir);
            let rgba = render_single_scene_file(
                &skel,
                &female,
                &male,
                &bind_world,
                &scene_json,
                &hkx_index,
                size,
                time,
                theme.into(),
                schlong_scale,
            )?;
            dds::write_dds_dxt5(&out_dds, size as u32, size as u32, &rgba)?;
            println!("Wrote DDS: {}", out_dds.display());
            if let Some(png_path) = out_png {
                dds::write_png(&png_path, size as u32, size as u32, &rgba)?;
                println!("Wrote PNG: {}", png_path.display());
            }
            Ok(())
        }
        Command::Inspect { skeleton, hkx, time } => {
            let skel = load_skeleton(&skeleton)?;
            println!("Skeleton '{}' loaded: {} bones", skel.name, skel.bone_names.len());
            for (i, path) in hkx.iter().enumerate() {
                let clip = load_animation(path)?;
                println!(
                    "Actor {} ({}): duration={:.2}s tracks={}",
                    i,
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    clip.duration,
                    clip.num_transform_tracks,
                );
                let posed = evaluate_actor_pose(
                    &skel,
                    &clip,
                    time,
                    i,
                    Sex::Female,
                    ActorOffset { scale: 1.0, ..Default::default() },
                )?;
                for b in [
                    "NPC Root [Root]",
                    "NPC Pelvis [Pelv]",
                    "NPC Spine2 [Spn2]",
                    "NPC Head [Head]",
                    "AnimObjectA",
                    "AnimObjectB",
                    "AnimObjectL",
                    "AnimObjectR",
                ] {
                    if let Some(p) = posed.bones.get(b) {
                        let q = posed.bone_rots.get(b).copied().unwrap_or_default();
                        println!(
                            "  {:20}: pos=({:7.2}, {:7.2}, {:7.2}) quat=({:6.3}, {:6.3}, {:6.3}, {:6.3})",
                            b, p.x, p.y, p.z, q.x, q.y, q.z, q.w
                        );
                    }
                }
            }
            Ok(())
        }
        Command::ExportOverrides {
            pack_dir,
            overrides: overrides_path,
            out_dir,
            in_place,
            prune_source,
            mo2_filter,
            mo2_profile,
        } => {
            let eff_mo2_filter: Mo2ModFilter = mo2_filter.into();
            let lib = scan_library_with_options(
                &pack_dir,
                None,
                eff_mo2_filter,
                mo2_profile.as_deref(),
            );
            if lib.packs.is_empty() {
                anyhow::bail!("No OStim packs found under {}", pack_dir.display());
            }

            let central_path = overrides_path
                .clone()
                .unwrap_or_else(OverrideStore::store_file_path);
            let mut merged = OverrideStore::default();
            for pack in &lib.packs {
                merged.merge_from(&load_pack_overrides(&pack.root_dir));
            }
            if central_path.is_file() {
                let central = OverrideStore::load_from_path(&central_path)?;
                merged.merge_from(&central);
            } else if overrides_path.is_some() {
                anyhow::bail!("Overrides file not found: {}", central_path.display());
            }

            let write_in_place = in_place || out_dir.is_none();
            let dest_root = out_dir.unwrap_or_else(|| app_storage_dir().join("Overrides_Export"));
            let res = export_overrides_per_pack(
                &lib,
                &merged,
                None,
                write_in_place,
                &dest_root,
                prune_source,
                Some(&central_path),
            )?;

            println!(
                "Exported {} override(s) across {} pack(s) ({} unmatched preserved, {} pruned from {}).",
                res.total_exported,
                res.packs.len(),
                res.unmatched_count,
                res.pruned_from_central,
                central_path.display()
            );
            for p in &res.packs {
                println!(
                    "  - {} ({} overrides) -> {}",
                    p.pack_name, p.override_count, p.file_path
                );
            }
            Ok(())
        }
    }
}
