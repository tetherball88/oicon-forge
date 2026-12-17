use crate::animobj::{AnimObjIndex, AnimObjMeshCache, AnimObjectMesh, AnimObjectRef};
use crate::dds;
use crate::furniture::{normalize_furniture_type, BsaArchive, FurnitureMeshCache};
use crate::hkx::{load_animation_bytes, load_skeleton_bytes, AnimationClip, QsTransform, Skeleton};
use crate::mesh_render::{
    parse_hex_rgb_opt, render_skinned_scene_with_style_and_actor_colors, resolve_pack_logo_icons,
    ActivityBadge, ActivityBadgeOverride, ActorColorOverrides, CameraOverride, CustomStyleSpec,
    IntentBadge, IntentBadgeOverride, MeshTheme, PackBadgeIcon, PackLogoNavInput,
    PackLogoSceneInput,
};
use crate::nif::{
    build_character_meshes_from_bytes, compute_bind_world_poses, CharacterMeshBytes,
    CharacterMeshSet,
};
use crate::pose::{evaluate_actor_pose, resolve_unknown_actor_sexes, ActorOffset, Sex};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::thread::{self, JoinHandle};
use std::time::{Instant, UNIX_EPOCH};
use walkdir::WalkDir;

const ENGINE_CACHE_VERSION: u32 = 4;

#[inline]
fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[inline]
fn read_or_recover<T>(rw: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    rw.read().unwrap_or_else(|e| e.into_inner())
}

#[inline]
fn write_or_recover<T>(rw: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    rw.write().unwrap_or_else(|e| e.into_inner())
}

/// Append `.dds` without clobbering dots inside the icon stem (e.g. `Pack/Pose.1` -> `Pack/Pose.1.dds`).
fn append_dds_ext(p: PathBuf) -> PathBuf {
    let mut os = p.into_os_string();
    let lower = os.to_string_lossy().to_ascii_lowercase();
    if !lower.ends_with(".dds") {
        os.push(".dds");
    }
    PathBuf::from(os)
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_null_one<'de, D>(deserializer: D) -> std::result::Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<f32>::deserialize(deserializer)?.unwrap_or(1.0))
}

fn fnv1a_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThread() -> *mut core::ffi::c_void;
    fn SetThreadPriority(h_thread: *mut core::ffi::c_void, n_priority: i32) -> i32;
}

#[cfg(windows)]
fn lower_current_thread_priority() {
    const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

#[cfg(not(windows))]
fn lower_current_thread_priority() {}

pub type LogFn = Arc<dyn Fn(u8, &str) + Send + Sync>;

pub const LOG_INFO: u8 = 0;
pub const LOG_WARN: u8 = 1;
pub const LOG_ERROR: u8 = 2;
pub const LOG_DEBUG: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationMode {
    /// Forge all missing eligible icons automatically in the background on Skyrim startup
    /// (with on-demand priority boost if a scene opens before forging finishes).
    Prebake,
    /// Do NOT pre-forge scenes on startup; keep workers sleeping at 0% CPU and forge icons
    /// only when an OStim menu actually displays them (persisting them to disk cache).
    OnDemand,
}

impl GenerationMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "on-demand" | "ondemand" | "on_demand" | "lazy" | "demand" => Self::OnDemand,
            _ => Self::Prebake,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prebake => "prebake",
            Self::OnDemand => "on-demand",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GenderOverride {
    #[default]
    Auto,
    Female,
    Male,
    Swap,
}

impl GenderOverride {
    pub fn parse_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" => None,
            "auto" | "default" | "none" => Some(Self::Auto),
            "female" | "f" | "woman" => Some(Self::Female),
            "male" | "m" | "man" => Some(Self::Male),
            "swap" | "flip" | "invert" => Some(Self::Swap),
            _ => None,
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::parse_opt(s).unwrap_or(Self::Auto)
    }

    pub fn apply(self, base: Sex) -> Sex {
        match self {
            Self::Auto => base,
            Self::Female => Sex::Female,
            Self::Male => Sex::Male,
            Self::Swap => match base {
                Sex::Male => Sex::Female,
                Sex::Female | Sex::Unknown => Sex::Male,
            },
        }
    }

    fn tag_byte(self) -> u8 {
        match self {
            Self::Auto => 0,
            Self::Female => 1,
            Self::Male => 2,
            Self::Swap => 3,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeConfig {
    pub data_dir: PathBuf,
    pub theme: MeshTheme,
    /// Optional custom style slug when `Theme = <custom-slug>` is set in `OIconForge.ini`.
    /// When `Some`, icon discovery (`OIconForge/<slug>/...`) and cache folder (`Auto/<slug>/`)
    /// use this slug instead of the built-in `theme.slug()`.
    pub custom_style_slug: Option<String>,
    /// Optional loaded Studio custom style specification from
    /// `Data/SKSE/Plugins/OIconForge/styles/<slug>.json`.
    pub custom_style: Option<CustomStyleSpec>,
    /// FNV-1a hash of the loaded custom style JSON bytes for cache invalidation.
    pub custom_style_hash: u64,
    pub icon_size: usize,
    pub sample_time: f32,
    pub worker_threads: usize,
    pub generation_mode: GenerationMode,
    /// Max milliseconds a menu open may wait for newly queued visible icons to finish in parallel.
    /// `0` = strictly non-blocking async; `-1` in INI auto-selects `0` (Prebake) or `500` (OnDemand).
    pub on_demand_wait_ms: u32,
    /// Skip forging (and preserve/use) pre-baked OIconForge icons shipped with animation packs
    /// (`Interface/OStim/icons/OIconForge/...`, excluding `OIconForge/Auto/...`).
    /// Non-OIconForge 3rd-party icons and stock OStim placeholders will be forged & replaced.
    pub skip_shipped_oiconforge_icons: bool,
    pub forge_all_scenes: bool,
    pub skip_hubs: bool,
    /// Restyle OStim's built-in core UI icons (`OStim/symbols/*`, `OStim/clothes/*`,
    /// `OStim/objects/*`, `OStim/action/*`, `OStim/detail/*`, `OStim/positional/*`)
    /// using themed files under `OIconForge/<theme>/OStim/` when installed.
    pub theme_ostim_symbols: bool,
    /// Replace stage progression symbols (`next`, `previous`, `arrow_right`, `arrow_left`, `climax`,
    /// `meter_*`, etc.) with forged pose icons of the target stage (never replaces `return`/hub exits).
    pub replace_stage_symbols_with_poses: bool,
    pub exclude_packs: Vec<String>,
    pub include_schlong: bool,
    /// If true, only render male schlong on scenes whose OStim actions involve penis/testicles
    /// interaction (read from `Data/SKSE/Plugins/OStim/actions/*.json`).
    pub schlong_only_on_interaction: bool,
    pub schlong_scale: f32,
    pub include_furniture: bool,
    pub include_anim_objects: bool,
    pub auto_body_focus: bool,
    pub include_magic_badge: bool,
    pub include_climax_badge: bool,
    pub include_intent_badge: bool,
    pub include_activity_badge: bool,
    pub include_pack_badge: bool,
    /// Global rendered body gender override (`auto`, `female`, `male`, `swap`).
    pub force_gender: GenderOverride,
    /// Optional per-actor-index gender overrides (index 0..N; `None` inherits `force_gender`).
    pub actor_genders: Vec<Option<GenderOverride>>,
    /// Optional global sex-based and per-actor-index color overrides.
    pub actor_colors: ActorColorOverrides,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from("Data"),
            theme: MeshTheme::Ostim,
            custom_style_slug: None,
            custom_style: None,
            custom_style_hash: 0,
            icon_size: 128,
            sample_time: 0.25,
            worker_threads: 0,
            generation_mode: GenerationMode::Prebake,
            on_demand_wait_ms: 0,
            skip_shipped_oiconforge_icons: true,
            forge_all_scenes: true,
            skip_hubs: true,
            theme_ostim_symbols: true,
            replace_stage_symbols_with_poses: true,
            exclude_packs: Vec::new(),
            include_schlong: true,
            schlong_only_on_interaction: true,
            schlong_scale: 1.3,
            include_furniture: true,
            include_anim_objects: true,
            auto_body_focus: true,
            include_magic_badge: true,
            include_climax_badge: true,
            include_intent_badge: true,
            include_activity_badge: true,
            include_pack_badge: true,
            force_gender: GenderOverride::Auto,
            actor_genders: Vec::new(),
            actor_colors: ActorColorOverrides::default(),
        }
    }
}

impl RuntimeConfig {
    pub fn try_parse_builtin_theme(s: &str) -> Option<MeshTheme> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "ostim" | "ostim-classic" | "ostim_classic" | "classic" => Some(MeshTheme::Ostim),
            "neon" => Some(MeshTheme::Neon),
            "skyrim-gold" | "skyrim_gold" | "gold" | "nordic" => Some(MeshTheme::SkyrimGold),
            "minimal-white" | "minimal_white" | "minimal" | "white" => Some(MeshTheme::MinimalWhite),
            "parchment" | "paper" => Some(MeshTheme::Parchment),
            "clay" | "studio-clay" | "studio_clay" => Some(MeshTheme::Clay),
            "shaded" => Some(MeshTheme::Shaded),
            _ => None,
        }
    }

    pub fn parse_theme(s: &str) -> MeshTheme {
        Self::try_parse_builtin_theme(s).unwrap_or(MeshTheme::Ostim)
    }

    /// Sanitize a custom style slug to match OIconForge Studio's folder naming (`a-z`, `0-9`, `-`, `_`).
    pub fn sanitize_style_slug(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len());
        let mut prev_sep = false;
        for ch in raw.trim().chars() {
            let c = ch.to_ascii_lowercase();
            if c.is_ascii_alphanumeric() {
                out.push(c);
                prev_sep = false;
            } else if matches!(c, '-' | '_' | ' ') {
                if !out.is_empty() && !prev_sep {
                    out.push(if c == '_' { '_' } else { '-' });
                    prev_sep = true;
                }
            }
        }
        out.trim_matches(|c| c == '-' || c == '_').to_string()
    }

    /// Load a Studio-exported `CustomStyleSpec` JSON from `Data/SKSE/Plugins/OIconForge/styles/`.
    /// Matches either `<slug>.json` directly or any `.json` in that folder whose filename stem or
    /// `id` field matches `requested_slug` (case-insensitive / sanitized).
    pub fn load_custom_style_from_data_dir(
        data_dir: &Path,
        requested_slug: &str,
    ) -> Option<(CustomStyleSpec, u64, PathBuf)> {
        let styles_dir = data_dir
            .join("SKSE")
            .join("Plugins")
            .join("OIconForge")
            .join("styles");
        if !styles_dir.is_dir() {
            return None;
        }
        let target_slug = Self::sanitize_style_slug(requested_slug);
        if target_slug.is_empty() {
            return None;
        }

        let try_parse_file = |p: &Path| -> Option<(CustomStyleSpec, u64, PathBuf)> {
            let bytes = fs::read(p).ok()?;
            let text = String::from_utf8_lossy(&bytes);
            let clean = text.strip_prefix('\u{feff}').unwrap_or(&text);
            let spec: CustomStyleSpec = serde_json::from_str(clean).ok()?;
            let hash = fnv1a_bytes(clean.as_bytes());
            Some((spec, hash, p.to_path_buf()))
        };

        let direct = styles_dir.join(format!("{}.json", target_slug));
        if direct.is_file() {
            if let Some(hit) = try_parse_file(&direct) {
                return Some(hit);
            }
        }

        let mut files: Vec<PathBuf> = fs::read_dir(&styles_dir)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("json"))
                        == Some(true)
            })
            .collect();
        files.sort();

        for p in files {
            let stem_matches = p
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| Self::sanitize_style_slug(s) == target_slug)
                .unwrap_or(false);
            if let Some((spec, hash, path)) = try_parse_file(&p) {
                if stem_matches || Self::sanitize_style_slug(&spec.id) == target_slug {
                    return Some((spec, hash, path));
                }
            }
        }
        None
    }

    /// Apply raw `Theme = ...` setting from `OIconForge.ini`: resolves either a built-in theme
    /// or a Studio custom style slug (loading `Data/SKSE/Plugins/OIconForge/styles/<slug>.json` if present).
    pub fn apply_theme_setting(&mut self, raw_theme: &str, log: &Option<LogFn>) {
        if let Some(builtin) = Self::try_parse_builtin_theme(raw_theme) {
            self.theme = builtin;
            self.custom_style_slug = None;
            self.custom_style = None;
            self.custom_style_hash = 0;
            return;
        }
        let slug = Self::sanitize_style_slug(raw_theme);
        if slug.is_empty() || slug == "auto" {
            self.theme = MeshTheme::Ostim;
            self.custom_style_slug = None;
            self.custom_style = None;
            self.custom_style_hash = 0;
            return;
        }
        self.theme = MeshTheme::Ostim;
        if let Some((spec, hash, path)) =
            Self::load_custom_style_from_data_dir(&self.data_dir, &slug)
        {
            let resolved_slug = Self::sanitize_style_slug(&spec.id);
            let final_slug = if resolved_slug.is_empty() || resolved_slug == "auto" {
                slug
            } else {
                resolved_slug
            };
            if let Some(ref l) = log {
                l(
                    LOG_INFO,
                    &format!(
                        "Loaded custom style '{}' (slug='{}', mode={:?}) from {}",
                        spec.name,
                        final_slug,
                        spec.mode,
                        path.display()
                    ),
                );
            }
            self.custom_style_slug = Some(final_slug);
            self.custom_style = Some(spec);
            self.custom_style_hash = hash;
        } else {
            if let Some(ref l) = log {
                l(
                    LOG_WARN,
                    &format!(
                        "Theme '{}' is not a built-in theme and SKSE/Plugins/OIconForge/styles/{}.json was not found; pre-forged icons under OIconForge/{}/ will still be used, and missing scenes will fall back to 'ostim'.",
                        raw_theme.trim(),
                        slug,
                        slug
                    ),
                );
            }
            self.custom_style_slug = Some(slug);
            self.custom_style = None;
            self.custom_style_hash = 0;
        }
    }

    /// Active theme or custom style slug used for cache folders (`Auto/<slug>`) and icon matching.
    pub fn active_theme_slug(&self) -> &str {
        self.custom_style_slug
            .as_deref()
            .unwrap_or_else(|| self.theme.slug())
    }

    /// Resolve the effective rendered body sex for `actor_index`, applying per-actor override first,
    /// then global `force_gender`, then falling back to `base_sex`.
    pub fn effective_actor_sex(&self, actor_index: usize, base_sex: Sex) -> Sex {
        if let Some(Some(ovr)) = self.actor_genders.get(actor_index) {
            if *ovr != GenderOverride::Auto {
                return ovr.apply(base_sex);
            }
            return base_sex;
        }
        self.force_gender.apply(base_sex)
    }

    pub fn parse_actor_genders_csv(csv: &str) -> Vec<Option<GenderOverride>> {
        if csv.trim().is_empty() {
            return Vec::new();
        }
        let mut out: Vec<Option<GenderOverride>> = csv
            .split([',', ';'])
            .map(GenderOverride::parse_opt)
            .collect();
        while matches!(out.last(), Some(None)) {
            out.pop();
        }
        out
    }

    pub fn parse_actor_colors_csv(csv: &str) -> Vec<Option<[f32; 3]>> {
        if csv.trim().is_empty() {
            return Vec::new();
        }
        let mut out: Vec<Option<[f32; 3]>> = csv
            .split([',', ';'])
            .map(parse_hex_rgb_opt)
            .collect();
        while matches!(out.last(), Some(None)) {
            out.pop();
        }
        out
    }

    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= b as u64;
                *h = h.wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&mut h, &ENGINE_CACHE_VERSION.to_le_bytes());
        mix(&mut h, self.active_theme_slug().as_bytes());
        if self.custom_style.is_some() || self.custom_style_hash != 0 {
            mix(&mut h, b"CS");
            mix(&mut h, &self.custom_style_hash.to_le_bytes());
        }
        mix(&mut h, &(self.icon_size as u32).to_le_bytes());
        mix(&mut h, &self.sample_time.to_bits().to_le_bytes());
        mix(&mut h, &[self.include_schlong as u8]);
        mix(&mut h, &[self.schlong_only_on_interaction as u8]);
        mix(&mut h, &self.schlong_scale.to_bits().to_le_bytes());
        mix(&mut h, &[self.include_furniture as u8]);
        mix(&mut h, &[self.include_anim_objects as u8]);
        mix(&mut h, &[self.auto_body_focus as u8]);
        mix(&mut h, &[self.include_magic_badge as u8]);
        mix(&mut h, &[self.include_climax_badge as u8]);
        mix(&mut h, &[self.include_intent_badge as u8]);
        mix(&mut h, &[self.include_activity_badge as u8]);
        mix(&mut h, &[self.include_pack_badge as u8]);
        // Only mix non-default actor gender/color overrides so default INI keeps exact existing cache hashes
        if self.force_gender != GenderOverride::Auto || !self.actor_genders.is_empty() {
            mix(&mut h, b"AG");
            mix(&mut h, &[self.force_gender.tag_byte()]);
            for g in &self.actor_genders {
                let tag = g.map(|v| v.tag_byte() + 1).unwrap_or(0);
                mix(&mut h, &[tag]);
            }
        }
        if !self.actor_colors.is_empty() {
            mix(&mut h, b"AC");
            let mix_opt_rgb = |h: &mut u64, c: Option<[f32; 3]>| {
                if let Some(rgb) = c {
                    mix(h, &[1]);
                    for f in rgb {
                        mix(h, &f.to_bits().to_le_bytes());
                    }
                } else {
                    mix(h, &[0]);
                }
            };
            mix_opt_rgb(&mut h, self.actor_colors.male);
            mix_opt_rgb(&mut h, self.actor_colors.female);
            for &c in &self.actor_colors.per_actor {
                mix_opt_rgb(&mut h, c);
            }
        }
        h
    }
}

/// Owned byte buffers of base character assets pre-loaded from Skyrim (`BSResource` / loose / BSA).
pub struct OwnedAssetBundle {
    pub skeleton_hkx: Vec<u8>,
    pub female_body_nif: Vec<u8>,
    pub female_hands_nif: Vec<u8>,
    pub female_feet_nif: Vec<u8>,
    pub female_head_nif: Vec<u8>,
    pub male_body_nif: Vec<u8>,
    pub male_hands_nif: Vec<u8>,
    pub male_feet_nif: Vec<u8>,
    pub male_head_nif: Vec<u8>,
    pub male_schlong_nif: Option<Vec<u8>>,
    pub game_anios: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RuntimeStatsSnapshot {
    pub total_scenes: usize,
    pub skipped_shipped_oiconforge: usize,
    pub skipped_symbols_or_hubs: usize,
    pub skipped_excluded_pack: usize,
    pub skipped_missing_hkx: usize,
    pub cached_ready: usize,
    pub forged_now: usize,
    pub failed: usize,
    pub pending: usize,
    pub scan_finished: bool,
    pub all_finished: bool,
}

/* ========================================================================== */
/* Icon Path Normalization & Shipped OIconForge Icon Detection                */
/* ========================================================================== */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconClass {
    /// Hard-protected utility symbol (`return`, `x`, `settings`, `search`, `alignment`, `*_return`).
    /// Never replaced with a forged pose (may still be restyled via `ThemeOStimSymbols`).
    Symbol,
    /// Stage/pose progression symbol (`next`, `previous`, `arrow_right`, `arrow_left`, `arrow_up`,
    /// `arrow_down`, `climax`, `meter_*`, `switch*`, `rotate_*`, `increase`, `decrease`).
    /// Preserved as a symbol by default, or replaced with the target stage's forged pose icon when
    /// `ReplaceStageSymbolsWithPoses = true` (except on idle/hub targets).
    StageSymbol,
    /// Gender switcher symbol (`OStim/symbols/gender_*`): preserved on idle/hub targets
    /// (e.g. `$ostim_nav_idle_ff`), but forgeable/replaceable when used as a pose placeholder
    /// (e.g. NCK30 pose entries using `OStim/symbols/gender_mf`).
    GenderSymbol,
    /// Pre-baked OIconForge icon shipped with an animation pack (`OIconForge/...`, excluding `OIconForge/Auto/...`).
    ShippedOIconForge,
    /// OIconForge SKSE runtime auto-generated icon (`OIconForge/Auto/...`).
    SelfAutoGenerated,
    /// Any other icon (blank, generic OStim placeholder including `OStim/symbols/placeholder`,
    /// or 3rd-party custom icon) -> forge & replace.
    Forgeable,
}

/// Normalize any OStim icon reference or UI `ImagePath` into a lowercase slash-separated key
/// relative to `Interface/OStim/icons/` with no `.dds` extension.
///
/// Examples:
/// - `"OStim/icons/OStim/sexual/doggy_mf.dds"` -> `"ostim/sexual/doggy_mf"`
/// - `"Interface\\OStim\\icons\\OIconForge\\Anubs\\Pose1.dds"` -> `"oiconforge/anubs/pose1"`
/// - `"OStim/symbols/next"` -> `"ostim/symbols/next"`
pub fn normalize_icon_key(raw: &str) -> String {
    let mut s = raw.trim().replace('\\', "/").to_ascii_lowercase();
    while s.starts_with('/') {
        s.remove(0);
    }
    if let Some(rest) = s.strip_prefix("data/") {
        s = rest.to_string();
    }
    if let Some(rest) = s.strip_prefix("interface/") {
        s = rest.to_string();
    }
    if let Some(rest) = s.strip_prefix("ostim/icons/") {
        s = rest.to_string();
    }
    if let Some(rest) = s.strip_suffix(".dds") {
        s = rest.to_string();
    }
    s.trim_matches('/').to_string()
}

pub fn is_return_nav_description(desc: Option<&str>) -> bool {
    let Some(d) = desc else {
        return false;
    };
    let dl = d.trim().trim_end_matches('.').trim().to_ascii_lowercase();
    matches!(dl.as_str(), "return" | "$ostim_nav_return")
}

pub fn is_stage_nav_description(desc: Option<&str>) -> bool {
    let Some(d) = desc else {
        return false;
    };
    let dl = d.trim().trim_end_matches('.').trim().to_ascii_lowercase();
    matches!(
        dl.as_str(),
        "back"
            | "next"
            | "previous"
            | "prev"
            | "$ostim_nav_back"
            | "$ostim_nav_next"
            | "$ostim_nav_previous"
    )
}

pub fn is_hub_entry_description(desc: Option<&str>) -> bool {
    let Some(d) = desc else {
        return false;
    };
    let dl = d.trim().to_ascii_lowercase();
    if dl.is_empty() {
        return false;
    }
    if dl.starts_with("access ") {
        return true;
    }
    dl.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word == "hub")
}

/// Returns `true` if a filename stem is a gendered return icon such as `oare_returnmf`,
/// `oare_returnmm`, or `oare_returnff`.
fn is_gendered_return_stem(stem: &str) -> bool {
    let Some((_, suffix)) = stem.rsplit_once("_return") else {
        return false;
    };
    !suffix.is_empty()
        && suffix.len() <= 4
        && suffix.bytes().all(|b| b == b'm' || b == b'f')
}

/// Returns `true` if `norm_key` is a stock OStim pose-category icon (e.g. `ostim/positional/kneeling_f`,
/// `ostim/detail/holdinghand_ff`, `ostim/sexual/doggy_mf`), as opposed to a pack logo
/// (e.g. `oare/oare`, `oa3pp/oa3pp`, `sp/sanguine`, `ostim/arrok`, `ostim/osa_pack`).
fn is_stock_ostim_pose_icon(norm_key: &str) -> bool {
    let Some(after) = norm_key.strip_prefix("ostim/") else {
        return false;
    };
    after.contains('/')
}

pub fn is_stage_symbol_key(norm: &str) -> bool {
    let Some(sym) = norm.strip_prefix("ostim/symbols/") else {
        return false;
    };
    sym.starts_with("meter_")
        || matches!(
            sym,
            "next"
                | "next_2"
                | "next_3"
                | "previous"
                | "previous_2"
                | "previous_3"
                | "arrow_right"
                | "arrow_left"
                | "arrow_up"
                | "arrow_down"
                | "climax"
                | "switch"
                | "switch_up"
                | "rotate_cw"
                | "rotate_ccw"
                | "increase"
                | "decrease"
        )
}

/// Classify a normalized or raw OStim icon path.
/// - Return/exit/settings symbols (`return`, `x`, `*_return`, etc.) -> `IconClass::Symbol`
/// - Stage progression symbols (`next`, `previous`, `arrow_*`, `climax`, `meter_*`, etc.) -> `IconClass::StageSymbol`
/// - Gender switchers (`OStim/symbols/gender_*`) -> `IconClass::GenderSymbol`
/// - Shipped OIconForge icons (`OIconForge/...`, excluding `OIconForge/Auto/...`) -> `IconClass::ShippedOIconForge`
/// - Everything else (blank, `OStim/symbols/placeholder`, stock OStim icons, 3rd-party icons) -> `IconClass::Forgeable`.
pub fn classify_icon_path(raw_icon: &str, nav_desc: Option<&str>) -> IconClass {
    if is_return_nav_description(nav_desc) {
        return IconClass::Symbol;
    }

    let norm = normalize_icon_key(raw_icon);
    let file_stem = norm.rsplit('/').next().unwrap_or(norm.as_str());
    if file_stem == "return"
        || file_stem.ends_with("_return")
        || is_gendered_return_stem(file_stem)
    {
        return IconClass::Symbol;
    }
    if is_stage_symbol_key(&norm) || is_stage_nav_description(nav_desc) {
        return IconClass::StageSymbol;
    }
    if norm == "ostim/symbols/placeholder" {
        return IconClass::Forgeable;
    }
    if norm.starts_with("ostim/symbols/gender_") {
        return IconClass::GenderSymbol;
    }
    if norm.starts_with("ostim/symbols/")
        || norm.starts_with("ostim/clothes/")
        || matches!(
            norm.as_str(),
            "oare/oare_top"
                | "oare/oare_bottom"
                | "oare/oare_boots"
                | "oare/oare_handitem"
                | "oare/oare_headitem"
        )
    {
        return IconClass::Symbol;
    }

    if norm.starts_with("oiconforge/auto/") {
        return IconClass::SelfAutoGenerated;
    }

    if norm.starts_with("oiconforge/") {
        return IconClass::ShippedOIconForge;
    }

    IconClass::Forgeable
}

pub const KNOWN_OICONFORGE_THEMES: [&str; 7] = [
    "ostim",
    "neon",
    "skyrim-gold",
    "minimal-white",
    "parchment",
    "clay",
    "shaded",
];

/// If `norm_key` (lowercase, relative to `Interface/OStim/icons/`, no `.dds`) lives under a
/// theme-tagged OIconForge folder (`oiconforge/<theme>/<rest>` or `oiconforge/themes/<theme>/<rest>`),
/// returns `Some((theme, rest))`. Never matches `oiconforge/auto/...`.
pub fn strip_oiconforge_theme_prefix(norm_key: &str) -> Option<(&'static str, &str)> {
    let after = norm_key.strip_prefix("oiconforge/")?;
    if after.starts_with("auto/") || after == "auto" {
        return None;
    }
    let candidate = after.strip_prefix("themes/").unwrap_or(after);
    let (seg, rest) = candidate.split_once('/')?;
    if rest.is_empty() {
        return None;
    }
    KNOWN_OICONFORGE_THEMES
        .iter()
        .copied()
        .find(|&t| t == seg)
        .map(|t| (t, rest))
}

/// Returns the theme slug of a shipped OIconForge icon path if it lives under a known theme folder.
pub fn extract_oiconforge_theme(norm_key: &str) -> Option<&'static str> {
    strip_oiconforge_theme_prefix(norm_key).map(|(t, _)| t)
}

/// Like `strip_oiconforge_theme_prefix`, but also recognizes the currently active custom style slug
/// (`oiconforge/<active_theme>/<rest>` or `oiconforge/themes/<active_theme>/<rest>`).
pub fn strip_oiconforge_theme_or_custom<'a>(
    norm_key: &'a str,
    active_theme: &str,
) -> Option<(&'a str, &'a str)> {
    let after = norm_key.strip_prefix("oiconforge/")?;
    if after.starts_with("auto/") || after == "auto" {
        return None;
    }
    let candidate = after.strip_prefix("themes/").unwrap_or(after);
    let (seg, rest) = candidate.split_once('/')?;
    if rest.is_empty() {
        return None;
    }
    if (!active_theme.is_empty() && seg == active_theme)
        || KNOWN_OICONFORGE_THEMES.contains(&seg)
    {
        Some((seg, rest))
    } else {
        None
    }
}

/// Returns `true` if the path under `OIconForge/` (after stripping optional `<theme>/` or `themes/<theme>/`)
/// is a static UI asset (hub icon, OStim symbol, or OStim mirror) rather than a scene pose icon.
fn is_static_ui_oiconforge_subpath(norm_key: &str, active_theme: &str) -> bool {
    let rest = if let Some((_, r)) = strip_oiconforge_theme_or_custom(norm_key, active_theme) {
        r
    } else if let Some(after) = norm_key.strip_prefix("oiconforge/") {
        after
    } else {
        return false;
    };
    rest.starts_with("hubs/")
        || rest.starts_with("symbols/")
        || rest.starts_with("ostim/")
        || rest.starts_with("oiconforge/hubs/")
}

/// Register a theme-specific icon override for `active_theme` into `map`.
/// Supports unified `OIconForge/<theme>/...` and `OIconForge/Themes/<theme>/...` layouts
/// (including custom style slugs), plus shorthand `hubs/*` -> `oiconforge/hubs/*` and `symbols/*` -> `ostim/symbols/*`.
fn register_themed_override(
    map: &mut HashMap<String, String>,
    norm_key: &str,
    ui_path: &str,
    active_theme: &str,
    from_loose: bool,
) {
    let Some((theme, rest)) = strip_oiconforge_theme_or_custom(norm_key, active_theme) else {
        return;
    };
    if theme != active_theme {
        return;
    }
    let mut insert_key = |k: String| {
        if from_loose {
            map.insert(k, ui_path.to_string());
        } else {
            map.entry(k).or_insert_with(|| ui_path.to_string());
        }
    };

    // 1. Direct mirror: e.g. `ostim/symbols/return`, `ostim/anub_pack`, `oiconforge/hubs/anubs`
    insert_key(rest.to_string());
    // 2. Shorthand `OIconForge/<theme>/hubs/<name>.dds` -> matches `OIconForge/hubs/<name>`
    if rest.starts_with("hubs/") {
        insert_key(format!("oiconforge/{}", rest));
    }
    // 3. Shorthand `OIconForge/<theme>/symbols/<name>.dds` -> matches `OStim/symbols/<name>`
    if rest.starts_with("symbols/") {
        insert_key(format!("ostim/{}", rest));
    }
    // 4. Theme-agnostic pack scene/hub shorthand `OIconForge/<theme>/<Pack>/<Name>.dds` -> matches `OIconForge/<Pack>/<Name>`
    if !rest.starts_with("ostim/") && !rest.starts_with("oiconforge/") && !rest.starts_with("symbols/") {
        insert_key(format!("oiconforge/{}", rest));
    }
}

/// Sanitize a scene ID into a Windows-safe filename stem (preserving readability and avoiding collisions).
pub fn sanitize_scene_stem(scene_id: &str) -> String {
    let mut out = String::with_capacity(scene_id.len());
    let mut changed = false;
    for ch in scene_id.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | ' ') {
            out.push(ch);
        } else {
            out.push('_');
            changed = true;
        }
    }
    let trimmed = out.trim_matches(|c| c == ' ' || c == '.');
    if trimmed.len() != out.len() {
        changed = true;
    }
    let base = if trimmed.is_empty() { "scene" } else { trimmed };
    let upper = base.split('.').next().unwrap_or(base).to_ascii_uppercase();
    let is_reserved_win_name = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    let too_long = base.len() > 140;
    if changed || is_reserved_win_name || too_long {
        let mut h: u32 = 0x811c_9dc5;
        for b in scene_id.as_bytes() {
            h ^= *b as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
        let capped: String = base.chars().take(120).collect();
        if is_reserved_win_name {
            format!("_{}_{:08x}", capped, h)
        } else {
            format!("{}_{:08x}", capped, h)
        }
    } else {
        base.to_string()
    }
}

/* ========================================================================== */
/* Thread-Safe Skyrim Data/ + BSA Asset Lookup                                */
/* ========================================================================== */

enum HkxLocation {
    Loose(PathBuf),
    Bsa { bsa_idx: usize, rel_path: String },
}

struct DataVfs {
    data_dir: PathBuf,
    bsas: Vec<BsaArchive>,
    /// Stable per-BSA signature (filename + file size/mtime) independent of load index order.
    bsa_sigs: Vec<u64>,
    /// Lowercase normalized icon keys (relative to `Interface/OStim/icons/`, no `.dds`) found in BSAs.
    bsa_icons: HashSet<String>,
    /// Lowercase normalized icon key -> `(bsa_idx, internal_rel_path)` for reading BSA-packed `.dds` logos.
    bsa_icon_loc: HashMap<String, (usize, String)>,
    /// Pre-baked OIconForge scene pose icons shipped with packs (`Interface/OStim/icons/OIconForge/...`,
    /// excluding `Auto/`, `hubs/`, `symbols/`, and `OStim/` mirrors),
    /// keyed by lowercase filename stem -> list of UI `ImagePath`s (`"OStim/icons/OIconForge/.../*.dds"`).
    shipped_oiconforge_by_stem: HashMap<String, Vec<String>>,
    /// Active-theme overrides for static icons (hubs, OStim symbols, pack logos, options icons,
    /// and multi-theme shipped icons), keyed by normalized target icon key -> UI `ImagePath`.
    themed_icon_overrides: HashMap<String, String>,
    /// Lowercase `.hkx` filename -> location (loose wins over BSA).
    hkx_by_name: HashMap<String, HkxLocation>,
    /// Override JSON files discovered inside BSAs (`(rel_path, utf8_contents)`), loaded before loose overrides.
    bsa_override_files: Vec<(String, String)>,
}

impl DataVfs {
    fn build(data_dir: &Path, active_theme: &str, log: &Option<LogFn>) -> Self {
        let mut hkx_by_name: HashMap<String, HkxLocation> = HashMap::new();
        let mut bsa_icons: HashSet<String> = HashSet::new();
        let mut bsa_icon_loc: HashMap<String, (usize, String)> = HashMap::new();
        let mut shipped_oiconforge_by_stem: HashMap<String, Vec<String>> = HashMap::new();
        let mut themed_icon_overrides: HashMap<String, String> = HashMap::new();
        let mut bsas: Vec<BsaArchive> = Vec::new();
        let mut bsa_sigs: Vec<u64> = Vec::new();
        let mut bsa_override_files: Vec<(String, String)> = Vec::new();

        // 1. Scan loose shipped OIconForge icons under Data/Interface/OStim/icons/OIconForge/ (excluding Auto/)
        let icons_root = data_dir.join("Interface").join("OStim").join("icons");
        let oif_icons_dir = icons_root.join("OIconForge");
        if oif_icons_dir.is_dir() {
            for entry in WalkDir::new(&oif_icons_dir)
                .into_iter()
                .filter_entry(|e| {
                    if e.depth() == 1 && e.file_type().is_dir() {
                        return !e.file_name().to_string_lossy().eq_ignore_ascii_case("auto");
                    }
                    true
                })
                .filter_map(|e| e.ok())
            {
                if !entry.file_type().is_file() {
                    continue;
                }
                let p = entry.path();
                if p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("dds"))
                    != Some(true)
                {
                    continue;
                }
                if fs::metadata(p).map(|m| m.len() < 128).unwrap_or(true) {
                    continue;
                }
                if let (Ok(rel), Some(stem)) = (
                    p.strip_prefix(&icons_root),
                    p.file_stem().and_then(|s| s.to_str()),
                ) {
                    let rel_slash = rel.to_string_lossy().replace('\\', "/");
                    let ui_path = format!("OStim/icons/{}", rel_slash);
                    let norm_key = normalize_icon_key(&ui_path);
                    register_themed_override(
                        &mut themed_icon_overrides,
                        &norm_key,
                        &ui_path,
                        active_theme,
                        true,
                    );
                    if !is_static_ui_oiconforge_subpath(&norm_key, active_theme) {
                        shipped_oiconforge_by_stem
                            .entry(stem.to_ascii_lowercase())
                            .or_default()
                            .push(ui_path);
                    }
                }
            }
        }

        // 2. Scan loose animation HKX files under Data/meshes/actors/character/animations
        //    AND resolve any relative `..\` HKX paths declared in FNIS/ATT animlists
        //    (e.g. OARE `..\..\..\..\OARE_animations\...`, `0SA\...`, `OA3PP_animations\...`, `OCR_animations\...`).
        let meshes_dir = data_dir.join("meshes");
        let anims_dir = meshes_dir
            .join("actors")
            .join("character")
            .join("animations");
        let mut extra_hkx_roots: HashSet<PathBuf> = HashSet::new();
        for known_rel in [
            "0SA",
            "OARE_animations",
            "OA3PP_animations",
            "OCR_animations",
            "Halloween",
        ] {
            let p = meshes_dir.join(known_rel);
            if p.is_dir() {
                extra_hkx_roots.insert(p);
            }
        }

        if anims_dir.is_dir() {
            for entry in WalkDir::new(&anims_dir).into_iter().filter_map(|e| e.ok()) {
                if !entry.file_type().is_file() {
                    continue;
                }
                let Some(name) = entry.file_name().to_str() else {
                    continue;
                };
                let nl = name.to_ascii_lowercase();
                if nl.ends_with(".hkx") {
                    hkx_by_name.insert(nl, HkxLocation::Loose(entry.into_path()));
                } else if nl.ends_with(".txt") && (nl.contains("fnis") || nl.contains("animlist")) {
                    // Parse FNIS/ATT lines with relative paths pointing outside animations/
                    if let (Some(list_dir), Ok(raw)) =
                        (entry.path().parent(), fs::read_to_string(entry.path()))
                    {
                        for line in raw.lines() {
                            let line = line.trim();
                            if line.is_empty() || line.starts_with('\'') || line.starts_with('#') {
                                continue;
                            }
                            let tokens: Vec<&str> = line.split_whitespace().collect();
                            if tokens.len() < 3 {
                                continue;
                            }
                            let mut idx = 1usize;
                            if tokens.get(idx).map(|t| t.starts_with('-')).unwrap_or(false) {
                                idx += 1;
                            }
                            if tokens.len() <= idx + 1 {
                                continue;
                            }
                            let hkx_rel = tokens[idx + 1];
                            if !hkx_rel.to_ascii_lowercase().ends_with(".hkx") {
                                continue;
                            }
                            if hkx_rel.contains("..") || hkx_rel.contains('\\') || hkx_rel.contains('/') {
                                let resolved = normalize_lexical_path(&list_dir.join(hkx_rel));
                                if resolved.is_file() {
                                    if let Some(fname) = resolved.file_name().and_then(|s| s.to_str()) {
                                        hkx_by_name
                                            .entry(fname.to_ascii_lowercase())
                                            .or_insert_with(|| HkxLocation::Loose(resolved));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Walk well-known OStim/0SA external animation folders under Data/meshes/
        for ext_root in extra_hkx_roots {
            for entry in WalkDir::new(&ext_root).into_iter().filter_map(|e| e.ok()) {
                if !entry.file_type().is_file() {
                    continue;
                }
                if let Some(name) = entry.file_name().to_str() {
                    let nl = name.to_ascii_lowercase();
                    if nl.ends_with(".hkx") {
                        hkx_by_name
                            .entry(nl)
                            .or_insert_with(|| HkxLocation::Loose(entry.into_path()));
                    }
                }
            }
        }

        // 3. Scan BSA headers in Data/ for `.dds` icons under `interface\ostim\icons\` and `.hkx` animations.
        // Skip huge vanilla sound/voice/texture BSAs that never hold OStim icons or HKX files.
        if let Ok(rd) = fs::read_dir(data_dir) {
            let mut bsa_paths: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("bsa"))
                            .unwrap_or(false)
                })
                .collect();
            bsa_paths.sort();

            for bp in bsa_paths {
                let fname = bp
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if fname.starts_with("skyrim - textures")
                    || fname.starts_with("skyrim - sounds")
                    || fname.starts_with("skyrim - voices")
                    || fname.starts_with("skyrim - shaders")
                    || fname.starts_with("skyrim - animations")
                {
                    continue;
                }
                if let Ok(arc) = BsaArchive::open_with_exts(&bp, &[".dds", ".hkx", ".json"]) {
                    let bsa_idx = bsas.len();
                    let mut useful = false;
                    let mut bsa_ov_rels: Vec<String> = Vec::new();
                    for rel in arc.entry_paths() {
                        if let Some(rest) = rel.strip_prefix("interface\\ostim\\icons\\") {
                            if let Some(stem_rel) = rest.strip_suffix(".dds") {
                                let norm_key = stem_rel.replace('\\', "/");
                                if norm_key.starts_with("oiconforge/")
                                    && !norm_key.starts_with("oiconforge/auto/")
                                {
                                    let ui_path = format!("OStim/icons/{}.dds", norm_key);
                                    register_themed_override(
                                        &mut themed_icon_overrides,
                                        &norm_key,
                                        &ui_path,
                                        active_theme,
                                        false,
                                    );
                                    if !is_static_ui_oiconforge_subpath(&norm_key, active_theme) {
                                        if let Some(stem) = norm_key.rsplit('/').next() {
                                            shipped_oiconforge_by_stem
                                                .entry(stem.to_string())
                                                .or_default()
                                                .push(ui_path);
                                        }
                                    }
                                }
                                bsa_icon_loc.insert(norm_key.clone(), (bsa_idx, rel.to_string()));
                                bsa_icons.insert(norm_key);
                                useful = true;
                            }
                        } else if rel.ends_with(".hkx") && rel.starts_with("meshes\\") {
                            if let Some(fn_part) = rel.rsplit('\\').next() {
                                hkx_by_name.entry(fn_part.to_string()).or_insert_with(|| {
                                    HkxLocation::Bsa {
                                        bsa_idx,
                                        rel_path: rel.to_string(),
                                    }
                                });
                                useful = true;
                            }
                        } else if rel.ends_with(".json")
                            && (rel == "skse\\plugins\\oiconforge\\oiconforge_overrides.json"
                                || rel.starts_with("skse\\plugins\\oiconforge\\overrides\\"))
                        {
                            bsa_ov_rels.push(rel.to_string());
                        }
                    }
                    bsa_ov_rels.sort();
                    for rel in bsa_ov_rels {
                        if let Ok(Some(bytes)) = arc.read_file(&rel) {
                            if let Ok(text) = String::from_utf8(bytes) {
                                bsa_override_files.push((format!("{}!{}", fname, rel), text));
                            }
                        }
                    }
                    if useful {
                        let sig = file_sig(&bp) ^ fnv1a_bytes(fname.as_bytes());
                        bsas.push(arc);
                        bsa_sigs.push(sig);
                    }
                }
            }
        }

        if let Some(ref l) = log {
            l(
                LOG_INFO,
                &format!(
                    "Indexed {} HKX files, {} shipped OIconForge scene icons, {} themed static icon overrides ('{}'), {} BSA icon entries across {} relevant BSAs",
                    hkx_by_name.len(),
                    shipped_oiconforge_by_stem.len(),
                    themed_icon_overrides.len(),
                    active_theme,
                    bsa_icons.len(),
                    bsas.len()
                ),
            );
        }

        Self {
            data_dir: data_dir.to_path_buf(),
            bsas,
            bsa_sigs,
            bsa_icons,
            bsa_icon_loc,
            shipped_oiconforge_by_stem,
            themed_icon_overrides,
            hkx_by_name,
            bsa_override_files,
        }
    }

    /// Find a pre-baked shipped OIconForge `.dds` for `scene_id_lower` (outside `OIconForge/Auto/`),
    /// matching the active `theme_slug` subfolder first, then theme-agnostic paths (`OIconForge/<Pack>/...`).
    /// Never returns an icon from a DIFFERENT known theme folder (so switching `Theme = neon` in INI
    /// forges `neon` instead of serving a pack's `ostim` files).
    fn find_shipped_oiconforge_for_scene(
        &self,
        scene_id_lower: &str,
        theme_slug: &str,
    ) -> Option<String> {
        let candidates = self.shipped_oiconforge_by_stem.get(scene_id_lower)?;
        if candidates.is_empty() {
            return None;
        }
        if let Some(hit) = candidates.iter().find(|p| {
            let norm = normalize_icon_key(p);
            strip_oiconforge_theme_or_custom(&norm, theme_slug).map(|(t, _)| t) == Some(theme_slug)
        }) {
            return Some(hit.clone());
        }
        if let Some(hit) = candidates.iter().find(|p| {
            let norm = normalize_icon_key(p);
            strip_oiconforge_theme_or_custom(&norm, theme_slug).is_none()
        }) {
            return Some(hit.clone());
        }
        None
    }

    /// Check whether `Interface/OStim/icons/<norm_icon_key>.dds` exists either loosely in `Data/`
    /// or inside any scanned `.bsa` archive.
    fn icon_exists(&self, norm_icon_key: &str) -> bool {
        if norm_icon_key.is_empty() {
            return false;
        }
        if self.bsa_icons.contains(norm_icon_key) {
            return true;
        }
        let mut p = self
            .data_dir
            .join("Interface")
            .join("OStim")
            .join("icons");
        for part in norm_icon_key.split('/') {
            if !part.is_empty() {
                p.push(part);
            }
        }
        let p = append_dds_ext(p);
        if let Ok(meta) = fs::metadata(&p) {
            return meta.is_file() && meta.len() >= 128;
        }
        false
    }

    /// Load & decode `Interface/OStim/icons/<norm_icon_key>.dds` (loose Data/ first, then BSA)
    /// into a ready-to-composite `PackBadgeIcon` for the top-right Pack Badge.
    fn read_pack_badge_icon(&self, raw_icon_path: &str) -> Option<Arc<PackBadgeIcon>> {
        let norm_key = normalize_icon_key(raw_icon_path);
        if norm_key.is_empty() {
            return None;
        }
        let mut p = self
            .data_dir
            .join("Interface")
            .join("OStim")
            .join("icons");
        for part in norm_key.split('/') {
            if !part.is_empty() {
                p.push(part);
            }
        }
        let p = append_dds_ext(p);
        if p.is_file() {
            if let Ok((w, h, rgba)) = dds::read_dds_rgba(&p) {
                return PackBadgeIcon::from_rgba(w, h, rgba).map(Arc::new);
            }
        }
        if let Some((bsa_idx, rel_path)) = self.bsa_icon_loc.get(&norm_key) {
            if let Some(bsa) = self.bsas.get(*bsa_idx) {
                if let Ok(Some(bytes)) = bsa.read_file(rel_path) {
                    if let Ok((w, h, rgba)) = dds::decode_dds_rgba_bytes(&bytes, rel_path) {
                        return PackBadgeIcon::from_rgba(w, h, rgba).map(Arc::new);
                    }
                }
            }
        }
        None
    }

    fn resolve_hkx(
        &self,
        anim_base: &str,
        anim_idx: usize,
        actor_count: usize,
        animobj_index: &AnimObjIndex,
    ) -> Option<&HkxLocation> {
        let ev_with_idx = format!("{}_{}", anim_base, anim_idx).to_ascii_lowercase();
        let direct_with_idx = format!("{}.hkx", ev_with_idx);
        if let Some(loc) = self.hkx_by_name.get(&direct_with_idx) {
            return Some(loc);
        }
        if let Some(mapped) = animobj_index.resolve_event_hkx_filename(0, &ev_with_idx) {
            if let Some(loc) = self.hkx_by_name.get(mapped) {
                return Some(loc);
            }
        }
        if actor_count == 1 || anim_idx == 0 {
            let ev_solo = anim_base.to_ascii_lowercase();
            let direct_solo = format!("{}.hkx", ev_solo);
            if let Some(loc) = self.hkx_by_name.get(&direct_solo) {
                return Some(loc);
            }
            if let Some(mapped) = animobj_index.resolve_event_hkx_filename(0, &ev_solo) {
                if let Some(loc) = self.hkx_by_name.get(mapped) {
                    return Some(loc);
                }
            }
        }
        None
    }

    fn read_hkx(&self, loc: &HkxLocation) -> Result<AnimationClip> {
        match loc {
            HkxLocation::Loose(p) => {
                let raw = fs::read(p)?;
                load_animation_bytes(&raw, &p.display().to_string())
            }
            HkxLocation::Bsa { bsa_idx, rel_path } => {
                let bsa = self
                    .bsas
                    .get(*bsa_idx)
                    .ok_or_else(|| anyhow!("Invalid BSA index {}", bsa_idx))?;
                let bytes = bsa
                    .read_file(rel_path)?
                    .ok_or_else(|| anyhow!("HKX missing from BSA: {}", rel_path))?;
                load_animation_bytes(&bytes, rel_path)
            }
        }
    }

    fn hkx_sig(&self, loc: &HkxLocation) -> u64 {
        match loc {
            HkxLocation::Loose(p) => file_sig(p),
            HkxLocation::Bsa { bsa_idx, rel_path } => {
                let bsa_sig = self.bsa_sigs.get(*bsa_idx).copied().unwrap_or(0);
                let mut h = 0xcbf2_9ce4_8422_2325u64 ^ bsa_sig;
                for b in rel_path.as_bytes() {
                    h ^= *b as u64;
                    h = h.wrapping_mul(0x0100_0000_01b3);
                }
                h
            }
        }
    }

    fn hkx_stem_lower<'a>(&'a self, loc: &'a HkxLocation) -> Option<String> {
        match loc {
            HkxLocation::Loose(p) => p
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase()),
            HkxLocation::Bsa { rel_path, .. } => Path::new(rel_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase()),
        }
    }
}

fn normalize_lexical_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn file_sig(path: &Path) -> u64 {
    let Ok(meta) = fs::metadata(path) else {
        return 0;
    };
    let len = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    len.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ mtime.rotate_left(17)
}

/* ========================================================================== */
/* OStim Scene JSON Parsing                                                   */
/* ========================================================================== */

#[derive(Debug, Deserialize)]
struct RawSceneJson {
    #[serde(default, deserialize_with = "deserialize_null_default", alias = "modPack")]
    modpack: String,
    #[serde(default)]
    origin: Option<String>,
    #[serde(default)]
    destination: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    navigations: Vec<RawNavigationJson>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    speeds: Vec<RawSpeed>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    actors: Vec<RawActor>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    actions: Vec<RawAction>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    tags: Vec<String>,
    #[serde(rename = "noRandomSelection", default, deserialize_with = "deserialize_null_default")]
    no_random_selection: bool,
    #[serde(default)]
    furniture: Option<String>,
    #[serde(default)]
    offset: Option<RawOffset>,
}

#[derive(Debug, Deserialize)]
struct RawNavigationJson {
    #[serde(default)]
    origin: Option<String>,
    #[serde(default)]
    destination: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    priority: i32,
}

#[derive(Debug, Deserialize)]
struct RawSpeed {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    animation: String,
}

#[derive(Debug, Deserialize)]
struct RawActor {
    #[serde(rename = "intendedSex", default, deserialize_with = "deserialize_null_default")]
    intended_sex: String,
    #[serde(rename = "animationIndex", default)]
    animation_index: Option<usize>,
    #[serde(default = "default_one", deserialize_with = "deserialize_null_one")]
    scale: f32,
    #[serde(default)]
    offset: Option<RawOffset>,
    #[serde(rename = "sosBend", default)]
    sos_bend: Option<i32>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    tags: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawAction {
    #[serde(rename = "type", default, deserialize_with = "deserialize_null_default")]
    action_type: String,
}

#[derive(Debug, Deserialize, Default)]
struct RawOffset {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    x: f32,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    y: f32,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    z: f32,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    r: f32,
}

fn default_one() -> f32 {
    1.0
}

fn strip_bom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

fn parse_sex(s: &str) -> Sex {
    match s.to_ascii_lowercase().as_str() {
        "female" | "f" => Sex::Female,
        "male" | "m" => Sex::Male,
        _ => Sex::Unknown,
    }
}

/// If EVERY actor in a scene has `intendedSex: "any"` (or omitted -> `Sex::Unknown`),
/// assign actor 0 as `Male` and all remaining actors as `Female` (MF, MFF, MFFF, ...).
pub fn normalize_all_any_actor_sexes(sexes: &mut [Sex]) {
    if !sexes.is_empty() && sexes.iter().all(|&s| s == Sex::Unknown) {
        sexes[0] = Sex::Male;
        for s in sexes.iter_mut().skip(1) {
            *s = Sex::Female;
        }
    }
}

struct ParsedScene {
    scene_id: String,
    id_lower: String,
    json_path: PathBuf,
    json_sig: u64,
    modpack: String,
    rel_dir: String,
    is_transition: bool,
    transition_dest_lower: Option<String>,
    is_hub: bool,
    is_idle_or_hub: bool,
    anim_base: String,
    actors: Vec<SceneActorMeta>,
    furniture: Option<String>,
    scene_offset: [f32; 4],
    has_magic_tag: bool,
    has_schlong_interaction: bool,
    detected_intent: Option<IntentBadge>,
    detected_activity: Option<ActivityBadge>,
    detected_secondary_activity: Option<ActivityBadge>,
}

struct SceneActorMeta {
    sex: Sex,
    anim_idx: usize,
    scale: f32,
    offset: ActorOffset,
}

struct IncomingNavMeta {
    raw_icon: String,
    desc: Option<String>,
}

// ============================================================================
// Per-Scene Curated Overrides (Data/SKSE/Plugins/OIconForge/overrides/*.json)
// ============================================================================

/// Per-scene visual override matching OIconForge Desktop (`oiconforge_overrides.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sos_bend: Option<i32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub actor_sos_bends: BTreeMap<usize, i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_schlong: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_anim_objects: Option<bool>,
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

#[derive(Debug, Deserialize)]
struct OverrideFileDoc {
    scenes: BTreeMap<String, SceneOverride>,
}

/// Normalize any override key (`"Anubs/manualHubs/.../AnubsDildo-4.json"` or `"AnubsDildo-4"`)
/// into its canonical lowercase OStim scene ID (`"anubsdildo-4"`), matching Desktop `project.rs`.
pub fn canonical_override_key(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    let last = trimmed.rsplit('/').next().unwrap_or(&trimmed);
    let stem = last
        .strip_suffix(".json")
        .or_else(|| last.strip_suffix(".JSON"))
        .unwrap_or(last);
    stem.to_ascii_lowercase()
}

/// Deterministic 64-bit hash of a single scene's override entry (`0` if absent/empty).
/// Changing a single scene's camera/zoom/time/badge in an overrides JSON only changes
/// that scene's signature, leaving all untouched scenes cached on disk.
pub fn scene_override_sig(ov: Option<&SceneOverride>) -> u64 {
    let Some(ov) = ov else {
        return 0;
    };
    if ov.is_empty() {
        return 0;
    }
    let bytes = serde_json::to_vec(ov).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    if h == 0 {
        1
    } else {
        h
    }
}

/// Load and merge all per-scene override JSON files from:
/// 1. BSA-packed `SKSE/Plugins/OIconForge/oiconforge_overrides.json` & `overrides/**/*.json` (loaded first)
/// 2. Loose `Data/SKSE/Plugins/OIconForge/oiconforge_overrides.json` (optional monolithic file)
/// 3. Loose `Data/SKSE/Plugins/OIconForge/overrides/**/*.json` (sorted alphabetically by relative path,
///    so later files and loose overrides cleanly win over earlier/BSA ones).
fn load_scene_overrides(
    data_dir: &Path,
    bsa_override_files: &[(String, String)],
    log: &Option<LogFn>,
) -> HashMap<String, SceneOverride> {
    let mut merged: HashMap<String, SceneOverride> = HashMap::new();
    let mut loaded_files = 0usize;

    let mut apply_json = |label: &str, raw: &str| {
        let clean = strip_bom(raw);
        let parsed_map: Option<BTreeMap<String, SceneOverride>> =
            if let Ok(doc) = serde_json::from_str::<OverrideFileDoc>(clean) {
                Some(doc.scenes)
            } else if let Ok(flat) = serde_json::from_str::<BTreeMap<String, SceneOverride>>(clean)
            {
                Some(flat)
            } else {
                if let Some(ref l) = log {
                    l(
                        LOG_WARN,
                        &format!("Failed to parse override JSON: {}", label),
                    );
                }
                None
            };

        if let Some(map) = parsed_map {
            loaded_files += 1;
            // Apply legacy full-path keys before already-canonical keys within the same file
            for (k, v) in &map {
                let ck = canonical_override_key(k);
                if ck != *k && !v.is_empty() {
                    merged.insert(ck, v.clone());
                }
            }
            for (k, v) in &map {
                let ck = canonical_override_key(k);
                if ck == *k && !v.is_empty() {
                    merged.insert(ck, v.clone());
                }
            }
        }
    };

    // 1. BSA-packed overrides (root before overrides/ subdir, sorted by path)
    let mut sorted_bsa: Vec<&(String, String)> = bsa_override_files.iter().collect();
    sorted_bsa.sort_by(|(a, _), (b, _)| {
        let a_is_root = a.ends_with("\\oiconforge_overrides.json");
        let b_is_root = b.ends_with("\\oiconforge_overrides.json");
        b_is_root.cmp(&a_is_root).then_with(|| a.cmp(b))
    });
    for (label, raw) in sorted_bsa {
        apply_json(label, raw);
    }

    // 2. Loose overrides (root file first, then overrides/**/*.json alphabetically)
    let plugin_dir = data_dir.join("SKSE").join("Plugins").join("OIconForge");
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

    for fp in files {
        let Ok(raw) = fs::read_to_string(&fp) else {
            continue;
        };
        apply_json(&fp.display().to_string(), &raw);
    }

    if loaded_files > 0 {
        if let Some(ref l) = log {
            l(
                LOG_INFO,
                &format!(
                    "Loaded {} curated scene overrides from {} override JSON file(s).",
                    merged.len(),
                    loaded_files
                ),
            );
        }
    }

    merged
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

/// Load OStim action definitions from `Data/SKSE/Plugins/OStim/actions/**/*.json` and return
/// the set of lowercase action IDs & aliases whose `actor`, `target`, or `performer` role
/// declares a `"penis"` or `"testicles"` requirement.
pub fn load_schlong_interaction_actions(data_dir: &Path, log: &Option<LogFn>) -> HashSet<String> {
    let actions_dir = data_dir
        .join("SKSE")
        .join("Plugins")
        .join("OStim")
        .join("actions");

    let mut out: HashSet<String> = HashSet::new();
    let mut def_count = 0usize;
    let mut matching_defs = 0usize;

    if actions_dir.is_dir() {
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
                matching_defs += 1;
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
        // Fallback built-in OStim action IDs when `OStim/actions/` is not present (e.g. unit tests)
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
            "rubbingpenisagainstface",
            "testicularlicking",
            "lickingtesticles",
            "gropingtesticles",
            "gropingballs",
        ] {
            out.insert(builtin.to_string());
        }
    } else if let Some(ref l) = log {
        l(
            LOG_INFO,
            &format!(
                "Loaded {} OStim action definitions: {} penis/testicles actions ({} IDs + aliases).",
                def_count,
                matching_defs,
                out.len()
            ),
        );
    }

    out
}

struct ForgeJob {
    id_lower: String,
    icon_rel_ui: String,
    dds_path: PathBuf,
    json_sig: u64,
    hkx_sig: u64,
    override_sig: u64,
    scene_override: Option<SceneOverride>,
    actors: Vec<SceneActorMeta>,
    actor_hkx: Vec<HkxLocation>,
    actor_anim_objects: Vec<Vec<AnimObjectRef>>,
    furniture: Option<String>,
    scene_offset: [f32; 4],
    has_magic_tag: bool,
    has_schlong_interaction: bool,
    detected_intent: Option<IntentBadge>,
    detected_activity: Option<ActivityBadge>,
    detected_secondary_activity: Option<ActivityBadge>,
    pack_badge: Option<Arc<PackBadgeIcon>>,
}

/* ========================================================================== */
/* Persistent Per-Theme Disk Cache                                            */
/* ========================================================================== */

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    json_sig: u64,
    hkx_sig: u64,
    #[serde(default)]
    override_sig: u64,
    icon_rel: String,
    #[serde(default)]
    failed: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct DiskCache {
    version: u32,
    config_fingerprint: u64,
    entries: HashMap<String, CacheEntry>,
}

impl DiskCache {
    fn cache_path(data_dir: &Path, theme_slug: &str) -> PathBuf {
        data_dir
            .join("SKSE")
            .join("Plugins")
            .join("OIconForge")
            .join(format!("cache_{}.json", theme_slug))
    }

    fn legacy_cache_path(data_dir: &Path) -> PathBuf {
        data_dir
            .join("SKSE")
            .join("Plugins")
            .join("OIconForge")
            .join("cache.json")
    }

    fn load(data_dir: &Path, theme_slug: &str, expected_fp: u64) -> Self {
        let primary = Self::cache_path(data_dir, theme_slug);
        let paths: Vec<PathBuf> = if primary.is_file() {
            vec![primary]
        } else {
            vec![primary, Self::legacy_cache_path(data_dir)]
        };
        for p in paths {
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(c) = serde_json::from_str::<DiskCache>(strip_bom(&raw)) {
                    if c.version == ENGINE_CACHE_VERSION && c.config_fingerprint == expected_fp {
                        return c;
                    }
                }
            }
        }
        Self {
            version: ENGINE_CACHE_VERSION,
            config_fingerprint: expected_fp,
            entries: HashMap::new(),
        }
    }

    fn save_atomic(&self, data_dir: &Path, theme_slug: &str) -> Result<()> {
        static CACHE_TMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let p = Self::cache_path(data_dir, theme_slug);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        let seq = CACHE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = p.with_extension(format!("json.tmp.{}.{}", std::process::id(), seq));
        let serialized = serde_json::to_string(self)?;
        if let Err(e) = fs::write(&tmp, serialized) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        for attempt in 0..5 {
            match fs::rename(&tmp, &p) {
                Ok(()) => return Ok(()),
                Err(_) if attempt < 4 => {
                    thread::sleep(std::time::Duration::from_millis(15 * (attempt + 1) as u64));
                }
                Err(_) => break,
            }
        }
        let _ = fs::remove_file(&p);
        if let Err(e) = fs::rename(&tmp, &p) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        Ok(())
    }
}

/* ========================================================================== */
/* Priority Queue & Background Worker Engine                                  */
/* ========================================================================== */

struct PriorityQueueState {
    deque: VecDeque<usize>,
    in_queue: HashSet<usize>,
    in_flight: HashSet<usize>,
    exit_when_empty: bool,
    closed: bool,
    cache_dirty: bool,
}

struct SharedState {
    cfg: RuntimeConfig,
    log: Option<LogFn>,
    shutdown: AtomicBool,
    scan_finished: AtomicBool,
    all_finished: AtomicBool,

    total_scenes: AtomicUsize,
    skipped_shipped_oiconforge: AtomicUsize,
    skipped_symbols_or_hubs: AtomicUsize,
    skipped_excluded_pack: AtomicUsize,
    skipped_missing_hkx: AtomicUsize,
    cached_ready: AtomicUsize,
    forged_now: AtomicUsize,
    failed: AtomicUsize,

    /// Lowercase `transition_id` -> final non-transition `dest_id_lower`.
    transition_to_dest: RwLock<HashMap<String, String>>,
    /// Lowercase `scene_id`s that are idle/hub scenes (preserve `OStim/symbols/gender_*` on navs targeting these).
    idle_or_hub_ids: RwLock<HashSet<String>>,
    /// Protected `(dest_scene_id_lower, norm_icon_key)` pairs for pack-entry hub navigations
    /// (e.g. `OStim2PStandingApartMF -> OARE_Standing` with `OARE/oare`), preserving pack logos
    /// even on dual-purpose idle scenes while still allowing internal pose transitions to forge.
    hub_entry_nav_icons: RwLock<HashSet<(String, String)>>,
    /// Lowercase `scene_id` -> ready OStim UI `ImagePath` (`"OStim/icons/OIconForge/..."`).
    ready_icons: RwLock<HashMap<String, String>>,
    /// Lowercase `scene_id` -> job index in `jobs` while still unforged/pending.
    pending_by_id: RwLock<HashMap<String, usize>>,
    /// Memoized shipped OIconForge icon existence checks (`norm_icon_key -> exists`).
    shipped_icon_exists: RwLock<HashMap<String, bool>>,
    /// Active-theme overrides for static icons (hubs, OStim symbols, pack logos, options icons,
    /// and multi-theme shipped icons), keyed by normalized icon key -> UI `ImagePath`.
    themed_icon_overrides: RwLock<HashMap<String, String>>,
    /// Lowercase icon keys present in BSAs (populated after scan).
    bsa_icon_keys: RwLock<HashSet<String>>,

    queue_lock: Mutex<PriorityQueueState>,
    queue_cv: Condvar,
    done_lock: Mutex<u64>,
    done_cv: Condvar,
    cache: Mutex<DiskCache>,
}

impl SharedState {
    fn log_msg(&self, level: u8, msg: &str) {
        if let Some(ref l) = self.log {
            l(level, msg);
        }
    }

    fn shipped_icon_exists_runtime(&self, norm_key: &str) -> bool {
        if let Some(&cached) = read_or_recover(&self.shipped_icon_exists).get(norm_key) {
            return cached;
        }
        let exists = if read_or_recover(&self.bsa_icon_keys).contains(norm_key) {
            true
        } else {
            let mut p = self
                .cfg
                .data_dir
                .join("Interface")
                .join("OStim")
                .join("icons");
            for part in norm_key.split('/') {
                if !part.is_empty() {
                    p.push(part);
                }
            }
            let p = append_dds_ext(p);
            fs::metadata(&p)
                .map(|m| m.is_file() && m.len() >= 128)
                .unwrap_or(false)
        };
        write_or_recover(&self.shipped_icon_exists).insert(norm_key.to_string(), exists);
        exists
    }

    /// Resolve a theme-matched static icon override (for hubs, OStim symbols, pack logos,
    /// Options menu icons, or multi-theme shipped OIconForge icons) from `OIconForge/<active_theme>/...`
    /// or `OIconForge/Themes/<active_theme>/...`.
    fn resolve_themed_static_icon(&self, current_image_path: &str) -> Option<String> {
        let norm = normalize_icon_key(current_image_path);
        if norm.is_empty() || norm.starts_with("oiconforge/auto/") {
            return None;
        }
        if !self.cfg.theme_ostim_symbols
            && norm
                .strip_prefix("ostim/")
                .map(|rest| rest.contains('/'))
                .unwrap_or(false)
        {
            return None;
        }
        let active_theme = self.cfg.active_theme_slug();
        let map = read_or_recover(&self.themed_icon_overrides);
        if map.is_empty() {
            return None;
        }
        let hit = map.get(&norm).or_else(|| {
            if let Some((old_theme, rest)) = strip_oiconforge_theme_or_custom(&norm, active_theme) {
                if old_theme != active_theme {
                    return map
                        .get(rest)
                        .or_else(|| map.get(&format!("oiconforge/{}", rest)));
                }
            }
            None
        })?;

        if normalize_icon_key(hit) == norm {
            return None;
        }
        Some(hit.clone())
    }

    /// Returns `true` if `current_image_path` is a shipped OIconForge icon that should be preserved
    /// untouched (without forging a replacement): i.e., `skip_shipped_oiconforge_icons` is enabled,
    /// the path is either theme-agnostic or already matches `active_theme`, and the file exists.
    fn should_preserve_shipped_oiconforge(&self, norm: &str) -> bool {
        if !self.cfg.skip_shipped_oiconforge_icons {
            return false;
        }
        let active_theme = self.cfg.active_theme_slug();
        if let Some((shipped_theme, _)) = strip_oiconforge_theme_or_custom(norm, active_theme) {
            if shipped_theme != active_theme {
                return false;
            }
        }
        self.shipped_icon_exists_runtime(norm)
    }

    fn notify_job_completed(&self) {
        let mut seq = lock_or_recover(&self.done_lock);
        *seq = seq.wrapping_add(1);
        self.done_cv.notify_all();
    }

    /// Snapshot and save the disk cache outside the mutex so workers are never blocked on I/O.
    fn flush_cache_snapshot(&self) {
        let snapshot = lock_or_recover(&self.cache).clone();
        let _ = snapshot.save_atomic(&self.cfg.data_dir, self.cfg.active_theme_slug());
    }

    /// Enqueue (in `OnDemand` mode) or move to the front of the queue (in `Prebake` mode)
    /// when an OStim menu displays a scene whose icon has not been forged yet.
    fn request_or_boost(&self, scene_id_lower: &str) -> bool {
        let maybe_idx = read_or_recover(&self.pending_by_id)
            .get(scene_id_lower)
            .copied();
        let Some(job_idx) = maybe_idx else {
            return false;
        };
        let mut q = lock_or_recover(&self.queue_lock);
        if q.closed {
            return false;
        }
        if q.in_flight.contains(&job_idx) {
            return true;
        }
        if q.in_queue.contains(&job_idx) {
            if let Some(pos) = q.deque.iter().position(|&x| x == job_idx) {
                if pos > 0 {
                    q.deque.remove(pos);
                    q.deque.push_front(job_idx);
                }
            }
        } else {
            q.deque.push_front(job_idx);
            q.in_queue.insert(job_idx);
            self.queue_cv.notify_one();
        }
        true
    }
}

pub struct RuntimeEngine {
    shared: Arc<SharedState>,
    coordinator: Mutex<Option<JoinHandle<()>>>,
    shutdown_called: AtomicBool,
}

impl RuntimeEngine {
    /// Start the OIconForge background scanning & forging engine.
    /// Returns immediately so Skyrim startup is never blocked.
    pub fn start(
        cfg: RuntimeConfig,
        assets: OwnedAssetBundle,
        log: Option<LogFn>,
    ) -> Result<Self> {
        let skel = Arc::new(load_skeleton_bytes(&assets.skeleton_hkx, "skeleton.hkx")?);
        let mesh_bytes = CharacterMeshBytes {
            female_body: &assets.female_body_nif,
            female_hands: &assets.female_hands_nif,
            female_feet: &assets.female_feet_nif,
            female_head: &assets.female_head_nif,
            male_body: &assets.male_body_nif,
            male_hands: &assets.male_hands_nif,
            male_feet: &assets.male_feet_nif,
            male_head: &assets.male_head_nif,
            male_schlong: if cfg.include_schlong {
                assets.male_schlong_nif.as_deref()
            } else {
                None
            },
        };
        let (female, male) = build_character_meshes_from_bytes(&mesh_bytes)?;
        let bind_world = Arc::new(compute_bind_world_poses(&skel));
        let female = Arc::new(female);
        let male = Arc::new(male);

        // Hash loaded base character NIFs & skeleton into the cache fingerprint so swapping body
        // mods (e.g. CBBE -> UNP, TNG -> SOS, custom override meshes) automatically invalidates cache.
        let mut assets_hash: u64 = 0xcbf2_9ce4_8422_2325;
        for buf in [
            assets.skeleton_hkx.as_slice(),
            assets.female_body_nif.as_slice(),
            assets.female_hands_nif.as_slice(),
            assets.female_feet_nif.as_slice(),
            assets.female_head_nif.as_slice(),
            assets.male_body_nif.as_slice(),
            assets.male_hands_nif.as_slice(),
            assets.male_feet_nif.as_slice(),
            assets.male_head_nif.as_slice(),
        ] {
            assets_hash ^= fnv1a_bytes(buf).rotate_left(7);
            assets_hash = assets_hash.wrapping_mul(0x0100_0000_01b3);
        }
        if cfg.include_schlong {
            if let Some(ref sb) = assets.male_schlong_nif {
                if !sb.is_empty() {
                    assets_hash ^= fnv1a_bytes(sb) ^ 0x5c41_0a97_u64;
                }
            }
        }
        let fp = cfg.fingerprint() ^ assets_hash;
        let disk_cache = DiskCache::load(&cfg.data_dir, cfg.active_theme_slug(), fp);
        let shared = Arc::new(SharedState {
            cfg: cfg.clone(),
            log: log.clone(),
            shutdown: AtomicBool::new(false),
            scan_finished: AtomicBool::new(false),
            all_finished: AtomicBool::new(false),
            total_scenes: AtomicUsize::new(0),
            skipped_shipped_oiconforge: AtomicUsize::new(0),
            skipped_symbols_or_hubs: AtomicUsize::new(0),
            skipped_excluded_pack: AtomicUsize::new(0),
            skipped_missing_hkx: AtomicUsize::new(0),
            cached_ready: AtomicUsize::new(0),
            forged_now: AtomicUsize::new(0),
            failed: AtomicUsize::new(0),
            transition_to_dest: RwLock::new(HashMap::new()),
            idle_or_hub_ids: RwLock::new(HashSet::new()),
            hub_entry_nav_icons: RwLock::new(HashSet::new()),
            ready_icons: RwLock::new(HashMap::new()),
            pending_by_id: RwLock::new(HashMap::new()),
            shipped_icon_exists: RwLock::new(HashMap::new()),
            themed_icon_overrides: RwLock::new(HashMap::new()),
            bsa_icon_keys: RwLock::new(HashSet::new()),
            queue_lock: Mutex::new(PriorityQueueState {
                deque: VecDeque::new(),
                in_queue: HashSet::new(),
                in_flight: HashSet::new(),
                exit_when_empty: cfg.generation_mode == GenerationMode::Prebake,
                closed: false,
                cache_dirty: false,
            }),
            queue_cv: Condvar::new(),
            done_lock: Mutex::new(0),
            done_cv: Condvar::new(),
            cache: Mutex::new(disk_cache),
        });

        shared.log_msg(
            LOG_INFO,
            &format!(
                "Loaded skeleton ({} bones), {} female shapes, {} male shapes (mode={}, waitMs={}, theme={}, size={}, skipShippedOIconForge={})",
                skel.bone_names.len(),
                female.shapes.len(),
                male.shapes.len(),
                cfg.generation_mode.as_str(),
                cfg.on_demand_wait_ms,
                cfg.active_theme_slug(),
                cfg.icon_size,
                cfg.skip_shipped_oiconforge_icons,
            ),
        );

        let shared_bg = Arc::clone(&shared);
        let game_anios = assets.game_anios;
        let coord = thread::Builder::new()
            .name("oiconforge-coord".to_string())
            .spawn(move || {
                lower_current_thread_priority();
                let shared_panic = Arc::clone(&shared_bg);
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    run_coordinator(shared_bg, skel, female, male, bind_world, game_anios);
                }));
                if res.is_err() {
                    shared_panic.log_msg(
                        LOG_ERROR,
                        "Coordinator thread caught an unexpected panic; marking background scan complete.",
                    );
                    shared_panic.scan_finished.store(true, Ordering::Release);
                    shared_panic.all_finished.store(true, Ordering::Release);
                    shared_panic.notify_job_completed();
                }
            })?;

        Ok(Self {
            shared,
            coordinator: Mutex::new(Some(coord)),
            shutdown_called: AtomicBool::new(false),
        })
    }

    /// Prepare a batch of visible navigation items (without descriptions).
    pub fn prepare_visible_batch(&self, items: &[(&str, &str)]) {
        let with_desc: Vec<(&str, &str, &str)> = items.iter().map(|&(a, b)| (a, b, "")).collect();
        self.prepare_visible_batch_with_desc(&with_desc);
    }

    /// Prepare a batch of visible navigation items `(node_id, current_image_path, nav_desc)`
    /// so all worker threads forge them in parallel, optionally waiting up to
    /// `cfg.on_demand_wait_ms` milliseconds so the icons appear on the very first menu open.
    pub fn prepare_visible_batch_with_desc(&self, items: &[(&str, &str, &str)]) {
        if items.is_empty() || self.shared.shutdown.load(Ordering::Acquire) {
            return;
        }

        // Phase 1: Resolve targets & filter without holding pending/ready locks across disk I/O
        let mut candidate_dests: Vec<String> = Vec::with_capacity(items.len());
        for &(node_id, current_image_path, nav_desc) in items {
            let trimmed = node_id.trim();
            if trimmed.is_empty() {
                continue;
            }
            let id_l = trimmed.to_ascii_lowercase();
            let dest_id = read_or_recover(&self.shared.transition_to_dest)
                .get(&id_l)
                .cloned()
                .unwrap_or(id_l);

            let desc_opt = (!nav_desc.trim().is_empty()).then_some(nav_desc);
            let cls = classify_icon_path(current_image_path, desc_opt);
            match cls {
                IconClass::Symbol | IconClass::SelfAutoGenerated => continue,
                IconClass::StageSymbol => {
                    if !self.shared.cfg.replace_stage_symbols_with_poses
                        || read_or_recover(&self.shared.idle_or_hub_ids).contains(&dest_id)
                    {
                        continue;
                    }
                }
                IconClass::GenderSymbol => {
                    if read_or_recover(&self.shared.idle_or_hub_ids).contains(&dest_id) {
                        continue;
                    }
                }
                IconClass::ShippedOIconForge
                    if self.shared.cfg.skip_shipped_oiconforge_icons =>
                {
                    let norm = normalize_icon_key(current_image_path);
                    if self.shared.should_preserve_shipped_oiconforge(&norm)
                        || self
                            .shared
                            .resolve_themed_static_icon(current_image_path)
                            .is_some()
                    {
                        continue;
                    }
                }
                _ => {}
            }

            if self.shared.cfg.skip_hubs {
                let norm_img = normalize_icon_key(current_image_path);
                if !norm_img.is_empty()
                    && read_or_recover(&self.shared.hub_entry_nav_icons)
                        .contains(&(dest_id.clone(), norm_img))
                {
                    continue;
                }
            }

            if !candidate_dests.contains(&dest_id) {
                candidate_dests.push(dest_id);
            }
        }

        if candidate_dests.is_empty() {
            return;
        }

        // Phase 2: Look up pending job indices and enqueue/boost under short-held locks
        let mut watched_dests: Vec<String> = Vec::new();
        {
            let ready_guard = read_or_recover(&self.shared.ready_icons);
            let pend_guard = read_or_recover(&self.shared.pending_by_id);

            let mut to_enqueue: Vec<usize> = Vec::new();
            for dest_id in candidate_dests {
                if ready_guard.contains_key(&dest_id) {
                    continue;
                }
                if let Some(&job_idx) = pend_guard.get(&dest_id) {
                    to_enqueue.push(job_idx);
                    watched_dests.push(dest_id);
                }
            }

            if !to_enqueue.is_empty() {
                let mut q = lock_or_recover(&self.shared.queue_lock);
                if !q.closed {
                    // Push in reverse order so the first visible tile ends up at the very front
                    for &job_idx in to_enqueue.iter().rev() {
                        if q.in_flight.contains(&job_idx) {
                            continue;
                        }
                        if q.in_queue.contains(&job_idx) {
                            if let Some(pos) = q.deque.iter().position(|&x| x == job_idx) {
                                q.deque.remove(pos);
                            }
                        } else {
                            q.in_queue.insert(job_idx);
                        }
                        q.deque.push_front(job_idx);
                    }
                    self.shared.queue_cv.notify_all();
                }
            }
        }

        let wait_ms = self.shared.cfg.on_demand_wait_ms;
        if wait_ms == 0 || watched_dests.is_empty() {
            return;
        }

        let deadline = Instant::now() + std::time::Duration::from_millis(wait_ms as u64);
        let mut seq_guard = lock_or_recover(&self.shared.done_lock);
        loop {
            if self.shared.shutdown.load(Ordering::Acquire) {
                break;
            }
            let any_pending = {
                let pend = read_or_recover(&self.shared.pending_by_id);
                watched_dests.iter().any(|id| pend.contains_key(id))
            };
            if !any_pending {
                break;
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let (g, timeout_res) = self
                .shared
                .done_cv
                .wait_timeout(seq_guard, deadline - now)
                .unwrap_or_else(|e| e.into_inner());
            seq_guard = g;
            if timeout_res.timed_out() {
                break;
            }
        }
    }

    /// Resolve a static UI icon path (hub icon, OStim symbol, pack logo, Options menu icon)
    /// against `OIconForge/<active_theme>/...` (or `OIconForge/Themes/<active_theme>/...`).
    pub fn resolve_static_icon(&self, current_image_path: &str) -> Option<String> {
        self.shared.resolve_themed_static_icon(current_image_path)
    }

    /// Resolve an in-game UI navigation item's icon path (without nav description).
    pub fn resolve_icon(&self, node_id: &str, current_image_path: &str) -> Option<String> {
        self.resolve_icon_with_desc(node_id, current_image_path, "")
    }

    /// Resolve an in-game UI navigation item's icon path using `(node_id, current_image_path, nav_desc)`.
    pub fn resolve_icon_with_desc(
        &self,
        node_id: &str,
        current_image_path: &str,
        nav_desc: &str,
    ) -> Option<String> {
        let trimmed_id = node_id.trim();
        if trimmed_id.is_empty() {
            return self.shared.resolve_themed_static_icon(current_image_path);
        }

        let id_lower = trimmed_id.to_ascii_lowercase();
        let dest_id = read_or_recover(&self.shared.transition_to_dest)
            .get(&id_lower)
            .cloned()
            .unwrap_or(id_lower);

        let desc_opt = (!nav_desc.trim().is_empty()).then_some(nav_desc);
        let icon_class = classify_icon_path(current_image_path, desc_opt);
        match icon_class {
            IconClass::SelfAutoGenerated => return None,
            IconClass::Symbol => {
                return self.shared.resolve_themed_static_icon(current_image_path);
            }
            IconClass::StageSymbol => {
                if !self.shared.cfg.replace_stage_symbols_with_poses
                    || read_or_recover(&self.shared.idle_or_hub_ids).contains(&dest_id)
                {
                    return self.shared.resolve_themed_static_icon(current_image_path);
                }
            }
            IconClass::GenderSymbol => {
                if read_or_recover(&self.shared.idle_or_hub_ids).contains(&dest_id) {
                    return self.shared.resolve_themed_static_icon(current_image_path);
                }
            }
            IconClass::ShippedOIconForge if self.shared.cfg.skip_shipped_oiconforge_icons => {
                if let Some(themed) = self.shared.resolve_themed_static_icon(current_image_path) {
                    return Some(themed);
                }
                let norm = normalize_icon_key(current_image_path);
                if self.shared.should_preserve_shipped_oiconforge(&norm) {
                    return None;
                }
            }
            _ => {}
        }

        if self.shared.cfg.skip_hubs {
            let norm = normalize_icon_key(current_image_path);
            if !norm.is_empty()
                && read_or_recover(&self.shared.hub_entry_nav_icons)
                    .contains(&(dest_id.clone(), norm))
            {
                return self.shared.resolve_themed_static_icon(current_image_path);
            }
        }

        if let Some(ready) = read_or_recover(&self.shared.ready_icons).get(&dest_id) {
            return Some(ready.clone());
        }

        // Not ready yet (or skipped as a hub): enqueue/boost if pending, and still apply
        // any static theme override (e.g. hub icons, pack logos like `OStim/anub_pack`).
        self.shared.request_or_boost(&dest_id);
        self.shared.resolve_themed_static_icon(current_image_path)
    }

    pub fn stats(&self) -> RuntimeStatsSnapshot {
        let pending = match self.shared.cfg.generation_mode {
            GenerationMode::Prebake => {
                let q = lock_or_recover(&self.shared.queue_lock);
                q.deque.len() + q.in_flight.len()
            }
            GenerationMode::OnDemand => read_or_recover(&self.shared.pending_by_id).len(),
        };
        RuntimeStatsSnapshot {
            total_scenes: self.shared.total_scenes.load(Ordering::Relaxed),
            skipped_shipped_oiconforge: self
                .shared
                .skipped_shipped_oiconforge
                .load(Ordering::Relaxed),
            skipped_symbols_or_hubs: self.shared.skipped_symbols_or_hubs.load(Ordering::Relaxed),
            skipped_excluded_pack: self.shared.skipped_excluded_pack.load(Ordering::Relaxed),
            skipped_missing_hkx: self.shared.skipped_missing_hkx.load(Ordering::Relaxed),
            cached_ready: self.shared.cached_ready.load(Ordering::Relaxed),
            forged_now: self.shared.forged_now.load(Ordering::Relaxed),
            failed: self.shared.failed.load(Ordering::Relaxed),
            pending,
            scan_finished: self.shared.scan_finished.load(Ordering::Acquire),
            all_finished: self.shared.all_finished.load(Ordering::Acquire),
        }
    }

    /// Lock-free, Loader-Lock-safe stop signal for DLL teardown / `ExitProcess`.
    /// Never acquires any mutex, allocates, or joins threads.
    pub fn signal_stop(&self) {
        self.shared.shutdown.store(true, Ordering::Release);
    }

    /// Full synchronous shutdown (for explicit callers & tests — NOT safe inside `DllMain`).
    pub fn shutdown(&self) {
        if self.shutdown_called.swap(true, Ordering::AcqRel) {
            return;
        }
        self.shared.shutdown.store(true, Ordering::Release);
        {
            let mut q = lock_or_recover(&self.shared.queue_lock);
            q.closed = true;
            q.deque.clear();
            q.in_queue.clear();
        }
        self.shared.queue_cv.notify_all();
        self.shared.notify_job_completed();
        if let Some(handle) = lock_or_recover(&self.coordinator).take() {
            let _ = handle.join();
        }
        self.shared.flush_cache_snapshot();
    }
}

impl Drop for RuntimeEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn is_stock_ostim_scene(sc: &ParsedScene) -> bool {
    sc.modpack.trim().eq_ignore_ascii_case("ostim") || sc.id_lower.starts_with("ostim")
}

fn is_excluded_pack(scene: &ParsedScene, excluded: &[String]) -> bool {
    if excluded.is_empty() {
        return false;
    }
    let mp = scene.modpack.trim().to_ascii_lowercase();
    let rel = scene.rel_dir.to_ascii_lowercase();
    let first_seg = rel.split('/').next().unwrap_or("");
    for ex in excluded {
        let exl = ex.trim().to_ascii_lowercase();
        if exl.is_empty() {
            continue;
        }
        if (!mp.is_empty() && mp == exl)
            || first_seg == exl
            || rel == exl
            || rel.starts_with(&format!("{}/", exl))
        {
            return true;
        }
    }
    false
}

fn run_coordinator(
    shared: Arc<SharedState>,
    skel: Arc<Skeleton>,
    female: Arc<CharacterMeshSet>,
    male: Arc<CharacterMeshSet>,
    bind_world: Arc<HashMap<String, QsTransform>>,
    game_anios: Vec<(String, String)>,
) {
    let t_start = Instant::now();
    let cfg = &shared.cfg;
    let scenes_root = cfg
        .data_dir
        .join("SKSE")
        .join("Plugins")
        .join("OStim")
        .join("scenes");

    if !scenes_root.is_dir() {
        shared.log_msg(
            LOG_WARN,
            &format!(
                "OStim scenes directory not found at {}; nothing to forge.",
                scenes_root.display()
            ),
        );
        shared.scan_finished.store(true, Ordering::Release);
        shared.all_finished.store(true, Ordering::Release);
        return;
    }

    let theme_slug = cfg.active_theme_slug();
    let vfs = Arc::new(DataVfs::build(&cfg.data_dir, theme_slug, &shared.log));
    {
        let mut guard = write_or_recover(&shared.bsa_icon_keys);
        *guard = vfs.bsa_icons.clone();
    }
    {
        let mut guard = write_or_recover(&shared.themed_icon_overrides);
        *guard = vfs.themed_icon_overrides.clone();
    }
    let scene_overrides =
        load_scene_overrides(&cfg.data_dir, &vfs.bsa_override_files, &shared.log);
    let schlong_actions = load_schlong_interaction_actions(&cfg.data_dir, &shared.log);

    let animobj_index = AnimObjIndex::from_skyrim_data_dir(&cfg.data_dir, &game_anios);
    let prop_cache = Arc::new(AnimObjMeshCache::with_skyrim_data_dir(Some(
        cfg.data_dir.clone(),
    )));
    let furn_cache = Arc::new(FurnitureMeshCache::new(
        Some(cfg.data_dir.clone()),
        cfg.data_dir.clone(),
    ));

    // Pass 1: Parse all OStim scene JSONs & collect raw navigations.
    let mut parsed_scenes: HashMap<String, ParsedScene> = HashMap::new();
    let mut raw_navs: Vec<(String, String, String, Option<String>)> = Vec::new(); // (origin_l, dest_l, icon, desc)
    let mut pack_logo_inputs: Vec<PackLogoSceneInput> = Vec::new();
    let mut malformed_json_count: usize = 0;

    for entry in WalkDir::new(&scenes_root).into_iter().filter_map(|e| e.ok()) {
        if shared.shutdown.load(Ordering::Acquire) {
            return;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let jp = entry.path();
        if jp
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("json"))
            != Some(true)
        {
            continue;
        }
        let Ok(raw) = fs::read_to_string(jp) else {
            malformed_json_count += 1;
            continue;
        };
        let Ok(doc) = serde_json::from_str::<RawSceneJson>(strip_bom(&raw)) else {
            malformed_json_count += 1;
            continue;
        };
        let Some(stem) = jp.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let scene_id = stem.to_string();
        let id_lower = scene_id.to_ascii_lowercase();
        let rel_dir = jp
            .parent()
            .and_then(|p| p.strip_prefix(&scenes_root).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();

        let is_transition = doc
            .destination
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let transition_dest_lower = doc
            .destination
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        // Collect navigations matching OStim's GraphTableSetupNodes.cpp rules
        if is_transition {
            if let Some(ref dest_l) = transition_dest_lower {
                raw_navs.push((id_lower.clone(), dest_l.clone(), String::new(), None));
                if let Some(ref orig) = doc.origin {
                    let orig_l = orig.trim().to_ascii_lowercase();
                    if !orig_l.is_empty() {
                        raw_navs.push((
                            orig_l,
                            id_lower.clone(),
                            doc.icon.clone().unwrap_or_default(),
                            doc.description.clone(),
                        ));
                    }
                }
            }
        } else {
            if let Some(ref orig) = doc.origin {
                let orig_l = orig.trim().to_ascii_lowercase();
                if !orig_l.is_empty() {
                    raw_navs.push((
                        orig_l,
                        id_lower.clone(),
                        doc.icon.clone().unwrap_or_default(),
                        doc.description.clone(),
                    ));
                }
            }
            for nav in &doc.navigations {
                let orig_l = nav
                    .origin
                    .as_deref()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| id_lower.clone());
                let dest_l = nav
                    .destination
                    .as_deref()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| id_lower.clone());
                if orig_l == dest_l {
                    continue;
                }
                raw_navs.push((
                    orig_l,
                    dest_l,
                    nav.icon.clone().unwrap_or_default(),
                    nav.description.clone(),
                ));
            }
        }

        let has_idle_tag = doc.tags.iter().any(|t| t.eq_ignore_ascii_case("idle"));
        let has_hub_suffix = id_lower.ends_with("hub") && !id_lower.ends_with("chub");
        let is_hub = (doc.no_random_selection && has_idle_tag)
            || doc.tags.iter().any(|t| t.eq_ignore_ascii_case("hub"))
            || (has_hub_suffix && (has_idle_tag || doc.actions.is_empty()));
        let is_idle_or_hub = is_hub || has_idle_tag || has_hub_suffix;
        let anim_base = doc
            .speeds
            .first()
            .map(|s| s.animation.clone())
            .unwrap_or_default();

        let mut raw_sexes: Vec<Sex> = doc.actors.iter().map(|a| parse_sex(&a.intended_sex)).collect();
        let has_sos_bends: Vec<bool> = doc.actors.iter().map(|a| a.sos_bend.is_some()).collect();
        let actor_scales: Vec<f32> = doc.actors.iter().map(|a| a.scale).collect();
        resolve_unknown_actor_sexes(&mut raw_sexes, &has_sos_bends, &actor_scales);
        let mut actors = Vec::with_capacity(doc.actors.len());
        for (idx, a) in doc.actors.iter().enumerate() {
            let off = a.offset.as_ref();
            actors.push(SceneActorMeta {
                sex: raw_sexes[idx],
                anim_idx: a.animation_index.unwrap_or(idx),
                scale: a.scale,
                offset: ActorOffset {
                    x: off.map(|o| o.x).unwrap_or(0.0),
                    y: off.map(|o| o.y).unwrap_or(0.0),
                    z: off.map(|o| o.z).unwrap_or(0.0),
                    r_deg: off.map(|o| o.r).unwrap_or(0.0),
                    scale: a.scale,
                    sos_bend: a.sos_bend.unwrap_or(0),
                    schlong_scale: cfg.schlong_scale,
                },
            });
        }

        let furniture = doc
            .furniture
            .as_deref()
            .map(normalize_furniture_type)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let scene_offset = doc
            .offset
            .as_ref()
            .map(|o| [o.x, o.y, o.z, o.r])
            .unwrap_or([0.0; 4]);
        let is_magic_kw = |t: &str| {
            let s = t.trim();
            s.eq_ignore_ascii_case("magic") || s.eq_ignore_ascii_case("magick")
        };
        let has_magic_tag = doc.tags.iter().any(|t| is_magic_kw(t))
            || doc
                .actors
                .iter()
                .any(|a| a.tags.iter().any(|t| is_magic_kw(t)));
        let detected_intent = IntentBadge::detect_from_tags(&doc.tags);
        let action_types: Vec<String> = doc.actions.iter().map(|a| a.action_type.clone()).collect();
        let has_schlong_interaction = action_types
            .iter()
            .any(|a| schlong_actions.contains(&a.trim().to_ascii_lowercase()));
        let (detected_activity, detected_secondary_activity) =
            ActivityBadge::detect_pair_from_actions(&action_types);

        let mut nav_inputs: Vec<PackLogoNavInput> = Vec::with_capacity(doc.navigations.len() + 1);
        let top_orig = doc.origin.clone().unwrap_or_default();
        let top_dest = doc.destination.clone().unwrap_or_default();
        if !top_orig.trim().is_empty() || !top_dest.trim().is_empty() {
            nav_inputs.push(PackLogoNavInput {
                origin: top_orig,
                destination: top_dest,
                icon: doc.icon.clone().unwrap_or_default(),
                priority: 0,
            });
        }
        for nav in &doc.navigations {
            nav_inputs.push(PackLogoNavInput {
                origin: nav.origin.clone().unwrap_or_default(),
                destination: nav.destination.clone().unwrap_or_default(),
                icon: nav.icon.clone().unwrap_or_default(),
                priority: nav.priority,
            });
        }
        pack_logo_inputs.push(PackLogoSceneInput {
            id_lower: id_lower.clone(),
            modpack: doc.modpack.clone(),
            is_hub_or_idle: is_idle_or_hub,
            navigations: nav_inputs,
        });

        parsed_scenes.insert(
            id_lower.clone(),
            ParsedScene {
                scene_id,
                id_lower,
                json_path: jp.to_path_buf(),
                json_sig: file_sig(jp),
                modpack: doc.modpack,
                rel_dir,
                is_transition,
                transition_dest_lower,
                is_hub,
                is_idle_or_hub,
                anim_base,
                actors,
                furniture,
                scene_offset,
                has_magic_tag,
                has_schlong_interaction,
                detected_intent,
                detected_activity,
                detected_secondary_activity,
            },
        );
    }

    if malformed_json_count > 0 {
        shared.log_msg(
            LOG_WARN,
            &format!(
                "Skipped {} unreadable or malformed OStim scene JSON file(s) during scan.",
                malformed_json_count
            ),
        );
    }

    shared
        .total_scenes
        .store(parsed_scenes.len(), Ordering::Relaxed);

    {
        let mut guard = write_or_recover(&shared.idle_or_hub_ids);
        *guard = parsed_scenes
            .values()
            .filter(|sc| sc.is_idle_or_hub)
            .map(|sc| sc.id_lower.clone())
            .collect();
    }

    // Pass 2: Resolve transition chains (`T1 -> T2 -> Dest`) identically to OStim.
    let mut chain_end: HashMap<String, String> = HashMap::new();
    for (id_l, sc) in &parsed_scenes {
        if !sc.is_transition {
            continue;
        }
        let mut cur = sc.transition_dest_lower.as_deref();
        let mut hops = 0usize;
        while let Some(next_id) = cur {
            if hops >= 16 {
                break;
            }
            hops += 1;
            if let Some(next_sc) = parsed_scenes.get(next_id) {
                if next_sc.is_transition {
                    cur = next_sc.transition_dest_lower.as_deref();
                    continue;
                }
                chain_end.insert(id_l.clone(), next_sc.id_lower.clone());
                break;
            } else {
                break;
            }
        }
    }

    // Pass 3: Group incoming navigations by target scene ID, matching OStim's GraphTableNodes.cpp rule:
    // - Normal transition (`Start -> T -> Goal`, where `Start != Goal`): icon represents `Goal`.
    // - Self-loop one-shot transition (`Start -> T -> Start`, e.g. Kiss/Hug/Spank/Climax):
    //   icon represents the transition `T` itself (not `Start`).
    let mut self_loop_transitions: HashSet<String> = HashSet::new();
    let mut incoming_by_dest: HashMap<String, Vec<IncomingNavMeta>> = HashMap::new();
    let mut hub_entry_candidates: Vec<(String, String, bool, bool)> = Vec::new();
    let mut stock_ostim_logo_targets: HashMap<String, HashSet<String>> = HashMap::new();
    for (orig_l, dest_l, raw_icon, desc) in raw_navs {
        // Ignore internal transition-chain hops (`T -> Next`); only real starting scenes initiate menu navs.
        if parsed_scenes
            .get(&orig_l)
            .map(|s| s.is_transition)
            .unwrap_or(false)
        {
            continue;
        }
        let target_id = if let Some(final_dest) = chain_end.get(&dest_l) {
            if orig_l == *final_dest {
                self_loop_transitions.insert(dest_l.clone());
                dest_l
            } else {
                final_dest.clone()
            }
        } else {
            dest_l
        };

        // Detect pack-entry hub navigations (e.g. `OStim2PStandingApartMF -> OARE_Standing` with `OARE/oare`,
        // `OA3PP/oa3pp`, `Scale/idles/petite_mf`, `SP/Sanguine`) so `SkipHubs = true` preserves pack logos
        // even on dual-purpose idle scenes that omit `noRandomSelection: true` and the `"hub"` tag.
        if cfg.skip_hubs {
            if let Some(dest_sc) = parsed_scenes.get(&target_id) {
                if dest_sc.is_idle_or_hub
                    && !is_stock_ostim_scene(dest_sc)
                    && classify_icon_path(&raw_icon, desc.as_deref()) == IconClass::Forgeable
                {
                    let norm_icon = normalize_icon_key(&raw_icon);
                    if !norm_icon.is_empty() && !is_stock_ostim_pose_icon(&norm_icon) {
                        let orig_is_stock_ostim = orig_l.starts_with("ostim")
                            || parsed_scenes
                                .get(&orig_l)
                                .map(is_stock_ostim_scene)
                                .unwrap_or(false);
                        let orig_is_hub = parsed_scenes
                            .get(&orig_l)
                            .map(|s| s.is_hub)
                            .unwrap_or(false);
                        if orig_is_stock_ostim || orig_is_hub {
                            let is_direct =
                                dest_sc.is_hub || is_hub_entry_description(desc.as_deref());
                            if orig_is_stock_ostim {
                                stock_ostim_logo_targets
                                    .entry(norm_icon.clone())
                                    .or_default()
                                    .insert(target_id.clone());
                            }
                            hub_entry_candidates.push((
                                target_id.clone(),
                                norm_icon,
                                is_direct,
                                orig_is_stock_ostim,
                            ));
                        }
                    }
                }
            }
        }

        incoming_by_dest
            .entry(target_id)
            .or_default()
            .push(IncomingNavMeta { raw_icon, desc });
    }

    let mut hub_entry_nav_icons: HashSet<(String, String)> = HashSet::new();
    for (target_id, norm_icon, is_direct, orig_is_stock_ostim) in hub_entry_candidates {
        let is_shared_pack_logo = orig_is_stock_ostim
            && stock_ostim_logo_targets
                .get(&norm_icon)
                .map(|targets| targets.len() >= 2)
                .unwrap_or(false);
        if is_direct || is_shared_pack_logo {
            hub_entry_nav_icons.insert((target_id, norm_icon));
        }
    }
    if !hub_entry_nav_icons.is_empty() {
        shared.log_msg(
            LOG_INFO,
            &format!(
                "Protected {} pack-entry hub navigation icon(s) (SkipHubs=true).",
                hub_entry_nav_icons.len()
            ),
        );
    }
    {
        let mut guard = write_or_recover(&shared.hub_entry_nav_icons);
        *guard = hub_entry_nav_icons.clone();
    }

    // Only remap normal transitions (`T -> Goal`) in `transition_to_dest`; self-loop one-shots
    // resolve directly to `T` itself so their own forged action icon is displayed.
    let transition_map: HashMap<String, String> = chain_end
        .into_iter()
        .filter(|(t_id, _)| !self_loop_transitions.contains(t_id))
        .collect();
    {
        let mut guard = write_or_recover(&shared.transition_to_dest);
        *guard = transition_map;
    }

    // Pass 3.5: Automatically resolve each scene's owning animation pack main logo (.dds)
    // from modpack metadata + hub-entry navigation graph, decoding each unique logo once.
    let any_pack_override_on = scene_overrides
        .values()
        .any(|o| o.show_pack_badge == Some(true));
    let mut scene_pack_badges: HashMap<String, Arc<PackBadgeIcon>> = HashMap::new();
    if cfg.include_pack_badge || any_pack_override_on {
        let resolved_logo_keys =
            resolve_pack_logo_icons(&pack_logo_inputs, |ic| vfs.icon_exists(&normalize_icon_key(ic)));
        let mut decoded_logo_cache: HashMap<String, Option<Arc<PackBadgeIcon>>> = HashMap::new();
        for (sc_id, icon_key) in resolved_logo_keys {
            let norm = normalize_icon_key(&icon_key);
            let badge_opt = decoded_logo_cache
                .entry(norm.clone())
                .or_insert_with(|| {
                    if cfg.theme_ostim_symbols {
                        if let Some(themed) = shared.resolve_themed_static_icon(&icon_key) {
                            if let Some(b) = vfs.read_pack_badge_icon(&themed) {
                                return Some(b);
                            }
                        }
                    }
                    vfs.read_pack_badge_icon(&norm)
                })
                .clone();
            if let Some(b) = badge_opt {
                scene_pack_badges.insert(sc_id, b);
            }
        }
        let unique_loaded = decoded_logo_cache.values().filter(|v| v.is_some()).count();
        if !scene_pack_badges.is_empty() {
            shared.log_msg(
                LOG_INFO,
                &format!(
                    "Detected main pack logos for {} scenes ({} unique pack logos).",
                    scene_pack_badges.len(),
                    unique_loaded
                ),
            );
        }
    }
    drop(pack_logo_inputs);

    // Pass 4: Evaluate eligibility, skip shipped OIconForge icons, check disk cache, build ForgeJobs.
    let mut jobs: Vec<ForgeJob> = Vec::new();
    let mut ready_immediate: Vec<(String, String)> = Vec::new();
    let mut shipped_oif_memo: HashMap<String, bool> = HashMap::new();
    let theme_slug = cfg.active_theme_slug();
    let out_base_dir = cfg
        .data_dir
        .join("Interface")
        .join("OStim")
        .join("icons")
        .join("OIconForge")
        .join("Auto")
        .join(theme_slug);

    let mut scene_ids: Vec<String> = parsed_scenes.keys().cloned().collect();
    scene_ids.sort();

    let cache_snapshot = lock_or_recover(&shared.cache).entries.clone();

    for id_l in scene_ids {
        let sc = &parsed_scenes[&id_l];

        let is_skipped_transition = sc.is_transition && !self_loop_transitions.contains(&id_l);
        if is_skipped_transition || (cfg.skip_hubs && sc.is_hub) {
            shared
                .skipped_symbols_or_hubs
                .fetch_add(1, Ordering::Relaxed);
            continue;
        }
        if is_excluded_pack(sc, &cfg.exclude_packs) {
            shared
                .skipped_excluded_pack
                .fetch_add(1, Ordering::Relaxed);
            continue;
        }
        if sc.anim_base.is_empty() || sc.actors.is_empty() {
            shared.skipped_missing_hkx.fetch_add(1, Ordering::Relaxed);
            continue;
        }

        // Check incoming navigations for shipped OIconForge icons vs forgeable slots.
        // Non-OIconForge 3rd-party icons and generic OStim icons are both `IconClass::Forgeable`.
        let mut shipped_oif_navs = 0usize;
        let mut eligible_navs = 0usize;

        if let Some(navs) = incoming_by_dest.get(&id_l) {
            for nav in navs {
                let cls = classify_icon_path(&nav.raw_icon, nav.desc.as_deref());
                match cls {
                    IconClass::Symbol => {
                        // Return/exit/settings utility nav — never triggers forging.
                    }
                    IconClass::StageSymbol => {
                        // Stage progression arrows (Next/Back/Climax) trigger forging only when enabled.
                        if cfg.replace_stage_symbols_with_poses && !sc.is_idle_or_hub {
                            eligible_navs += 1;
                        }
                    }
                    IconClass::GenderSymbol => {
                        // Preserved on idle/hub targets; forgeable when used as a pose placeholder (e.g. NCK30).
                        if !sc.is_idle_or_hub {
                            eligible_navs += 1;
                        }
                    }
                    IconClass::Forgeable | IconClass::SelfAutoGenerated => {
                        let norm = normalize_icon_key(&nav.raw_icon);
                        if !(cfg.skip_hubs
                            && !norm.is_empty()
                            && hub_entry_nav_icons.contains(&(id_l.clone(), norm)))
                        {
                            eligible_navs += 1;
                        }
                    }
                    IconClass::ShippedOIconForge => {
                        let norm = normalize_icon_key(&nav.raw_icon);
                        let theme_matches_or_agnostic =
                            match strip_oiconforge_theme_or_custom(&norm, theme_slug) {
                                Some((t, _)) => t == theme_slug,
                                None => true,
                            };
                        let has_themed_replacement = shared
                            .resolve_themed_static_icon(&nav.raw_icon)
                            .is_some();
                        let exists_direct = if theme_matches_or_agnostic {
                            *shipped_oif_memo
                                .entry(norm.clone())
                                .or_insert_with(|| vfs.icon_exists(&norm))
                        } else {
                            false
                        };
                        if cfg.skip_shipped_oiconforge_icons
                            && (has_themed_replacement || exists_direct)
                        {
                            shipped_oif_navs += 1;
                        } else {
                            eligible_navs += 1;
                        }
                    }
                }
            }
        }

        // 1) Scene JSON already points to an existing shipped OIconForge icon -> skip generating.
        if shipped_oif_navs > 0 && eligible_navs == 0 {
            shared
                .skipped_shipped_oiconforge
                .fetch_add(1, Ordering::Relaxed);
            continue;
        }

        if eligible_navs == 0 && !cfg.forge_all_scenes {
            shared
                .skipped_symbols_or_hubs
                .fetch_add(1, Ordering::Relaxed);
            continue;
        }

        // 2) Pack shipped pre-baked OIconForge .dds under Interface/OStim/icons/OIconForge/<...>/<scene_id>.dds
        //    (outside OIconForge/Auto/) even without patching the JSON -> skip forging and serve it live!
        if cfg.skip_shipped_oiconforge_icons {
            if let Some(shipped_ui_path) = vfs
                .find_shipped_oiconforge_for_scene(&id_l, theme_slug)
                .or_else(|| {
                    let s = sanitize_scene_stem(&sc.scene_id).to_ascii_lowercase();
                    if s != id_l {
                        vfs.find_shipped_oiconforge_for_scene(&s, theme_slug)
                    } else {
                        None
                    }
                })
            {
                ready_immediate.push((id_l.clone(), shipped_ui_path));
                shared
                    .skipped_shipped_oiconforge
                    .fetch_add(1, Ordering::Relaxed);
                continue;
            }
        }

        // Resolve HKX for every actor
        let actor_count = sc.actors.len();
        let mut actor_hkx = Vec::with_capacity(actor_count);
        let mut actor_anim_objects = Vec::with_capacity(actor_count);
        let mut hkx_sig_acc: u64 = 0xcbf2_9ce4_8422_2325;
        let mut all_hkx_ok = true;

        for a in &sc.actors {
            let Some(loc) = vfs.resolve_hkx(&sc.anim_base, a.anim_idx, actor_count, &animobj_index)
            else {
                all_hkx_ok = false;
                break;
            };
            let s = vfs.hkx_sig(loc);
            hkx_sig_acc ^= s;
            hkx_sig_acc = hkx_sig_acc.wrapping_mul(0x0100_0000_01b3);

            let stem_key = format!("{}_{}", sc.anim_base, a.anim_idx).to_ascii_lowercase();
            let mut objs = animobj_index.resolve_for_hkx(0, &stem_key);
            if objs.is_empty() {
                if let Some(hstem) = vfs.hkx_stem_lower(loc) {
                    objs = animobj_index.resolve_for_hkx(0, &hstem);
                }
            }
            actor_anim_objects.push(objs);
            actor_hkx.push(match loc {
                HkxLocation::Loose(p) => HkxLocation::Loose(p.clone()),
                HkxLocation::Bsa { bsa_idx, rel_path } => HkxLocation::Bsa {
                    bsa_idx: *bsa_idx,
                    rel_path: rel_path.clone(),
                },
            });
        }

        if !all_hkx_ok {
            shared.skipped_missing_hkx.fetch_add(1, Ordering::Relaxed);
            continue;
        }

        let safe_stem = sanitize_scene_stem(&sc.scene_id);
        let icon_rel_ui = format!("OStim/icons/OIconForge/Auto/{}/{}.dds", theme_slug, safe_stem);
        let dds_path = out_base_dir.join(format!("{}.dds", safe_stem));
        let scene_ov = scene_overrides.get(&id_l).cloned();
        let has_bend_override = scene_ov
            .as_ref()
            .map(|o| o.sos_bend.is_some() || !o.actor_sos_bends.is_empty())
            .unwrap_or(false);
        let show_pack = scene_ov
            .as_ref()
            .and_then(|o| o.show_pack_badge)
            .unwrap_or(cfg.include_pack_badge);
        let pack_badge = if show_pack {
            scene_pack_badges.get(&id_l).cloned()
        } else {
            None
        };
        let mut ov_sig = scene_override_sig(scene_ov.as_ref());
        if let Some(ref pb) = pack_badge {
            ov_sig = (ov_sig ^ pb.hash.rotate_left(13) ^ 0x5041_434b_4244_4731).max(1);
        }
        if cfg.schlong_only_on_interaction
            && !sc.has_schlong_interaction
            && has_bend_override
            && scene_ov.as_ref().and_then(|o| o.show_schlong).is_none()
        {
            ov_sig = (ov_sig ^ 0x5343_484c_4f4e_4731).max(1);
        }

        // Check persistent per-theme disk cache + on-disk DDS file validity
        if let Some(entry) = cache_snapshot.get(&id_l) {
            if entry.json_sig == sc.json_sig
                && entry.hkx_sig == hkx_sig_acc
                && entry.override_sig == ov_sig
            {
                if entry.failed {
                    // Previously failed with identical JSON/HKX/override signatures — skip retrying until modified
                    shared.failed.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                if entry.icon_rel == icon_rel_ui
                    && fs::metadata(&dds_path)
                        .map(|m| m.is_file() && m.len() >= 128)
                        .unwrap_or(false)
                {
                    ready_immediate.push((id_l.clone(), icon_rel_ui));
                    shared.cached_ready.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            }
        }

        jobs.push(ForgeJob {
            id_lower: id_l.clone(),
            icon_rel_ui,
            dds_path,
            json_sig: sc.json_sig,
            hkx_sig: hkx_sig_acc,
            override_sig: ov_sig,
            scene_override: scene_ov,
            actors: sc
                .actors
                .iter()
                .map(|a| SceneActorMeta {
                    sex: a.sex,
                    anim_idx: a.anim_idx,
                    scale: a.scale,
                    offset: a.offset,
                })
                .collect(),
            actor_hkx,
            actor_anim_objects,
            furniture: sc.furniture.clone(),
            scene_offset: sc.scene_offset,
            has_magic_tag: sc.has_magic_tag,
            has_schlong_interaction: sc.has_schlong_interaction,
            detected_intent: sc.detected_intent,
            detected_activity: sc.detected_activity,
            detected_secondary_activity: sc.detected_secondary_activity,
            pack_badge,
        });
    }

    // Publish memoized shipped OIconForge icon existence & immediately available icons (cached + shipped)
    {
        let mut guard = write_or_recover(&shared.shipped_icon_exists);
        guard.extend(shipped_oif_memo);
    }
    {
        let mut guard = write_or_recover(&shared.ready_icons);
        for (id_l, path) in ready_immediate {
            guard.insert(id_l, path);
        }
    }

    // Drop large scan-only maps before spawning/joining worker threads (keeps RAM low in OnDemand mode)
    drop(parsed_scenes);
    drop(incoming_by_dest);
    drop(hub_entry_nav_icons);
    drop(stock_ostim_logo_targets);
    drop(self_loop_transitions);
    drop(cache_snapshot);
    drop(scene_overrides);
    drop(scene_pack_badges);
    drop(schlong_actions);
    drop(animobj_index);

    let queued_count = jobs.len();
    shared.log_msg(
        LOG_INFO,
        &format!(
            "Scan complete in {:.2}s: {} total scenes | {} cached ready | {} queued to forge | {} skipped (shipped OIconForge icons) | {} skipped (hubs/symbols) | {} skipped (excluded) | {} skipped (no HKX)",
            t_start.elapsed().as_secs_f32(),
            shared.total_scenes.load(Ordering::Relaxed),
            shared.cached_ready.load(Ordering::Relaxed),
            queued_count,
            shared.skipped_shipped_oiconforge.load(Ordering::Relaxed),
            shared.skipped_symbols_or_hubs.load(Ordering::Relaxed),
            shared.skipped_excluded_pack.load(Ordering::Relaxed),
            shared.skipped_missing_hkx.load(Ordering::Relaxed),
        ),
    );

    if queued_count == 0 {
        shared.scan_finished.store(true, Ordering::Release);
        shared.all_finished.store(true, Ordering::Release);
        return;
    }

    // Populate pending lookup table (and eagerly enqueue all jobs only in Prebake mode)
    let is_prebake = cfg.generation_mode == GenerationMode::Prebake;
    {
        let mut pmap = write_or_recover(&shared.pending_by_id);
        let mut q = lock_or_recover(&shared.queue_lock);
        for (idx, job) in jobs.iter().enumerate() {
            pmap.insert(job.id_lower.clone(), idx);
            if is_prebake {
                q.deque.push_back(idx);
                q.in_queue.insert(idx);
            }
        }
    }
    shared.scan_finished.store(true, Ordering::Release);

    let jobs = Arc::new(jobs);
    let avail = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let num_workers = if cfg.worker_threads > 0 {
        cfg.worker_threads.min(avail).max(1)
    } else {
        (avail / 2).clamp(1, 8)
    }
    .min(queued_count);

    if is_prebake {
        shared.log_msg(
            LOG_INFO,
            &format!(
                "Prebake mode: starting {} low-priority background worker threads to forge {} icons...",
                num_workers, queued_count
            ),
        );
    } else {
        shared.all_finished.store(true, Ordering::Release);
        shared.log_msg(
            LOG_INFO,
            &format!(
                "On-demand mode: {} sleeping worker threads ready for {} eligible scenes (waitMs={}).",
                num_workers, queued_count, cfg.on_demand_wait_ms
            ),
        );
    }

    let t_forge = Instant::now();
    let mut workers = Vec::with_capacity(num_workers);
    for wi in 0..num_workers {
        let shared_w = Arc::clone(&shared);
        let jobs_w = Arc::clone(&jobs);
        let vfs_w = Arc::clone(&vfs);
        let skel_w = Arc::clone(&skel);
        let female_w = Arc::clone(&female);
        let male_w = Arc::clone(&male);
        let bind_w = Arc::clone(&bind_world);
        let prop_w = Arc::clone(&prop_cache);
        let furn_w = Arc::clone(&furn_cache);

        if let Ok(h) = thread::Builder::new()
            .name(format!("oiconforge-w{}", wi))
            .spawn(move || {
                lower_current_thread_priority();
                worker_loop(
                    shared_w, jobs_w, vfs_w, skel_w, female_w, male_w, bind_w, prop_w, furn_w,
                );
            })
        {
            workers.push(h);
        }
    }

    if workers.is_empty() {
        shared.log_msg(
            LOG_ERROR,
            "Failed to spawn any background worker threads; clearing pending icon queue.",
        );
        write_or_recover(&shared.pending_by_id).clear();
        let mut q = lock_or_recover(&shared.queue_lock);
        q.deque.clear();
        q.in_queue.clear();
        q.closed = true;
        shared.notify_job_completed();
        shared.all_finished.store(true, Ordering::Release);
        return;
    }

    for h in workers {
        let _ = h.join();
    }

    // Flush final cache snapshot outside the cache lock
    shared.flush_cache_snapshot();

    shared.all_finished.store(true, Ordering::Release);
    if is_prebake {
        shared.log_msg(
            LOG_INFO,
            &format!(
                "Background forging complete in {:.2}s: {} forged, {} failed, {} total ready.",
                t_forge.elapsed().as_secs_f32(),
                shared.forged_now.load(Ordering::Relaxed),
                shared.failed.load(Ordering::Relaxed),
                read_or_recover(&shared.ready_icons).len(),
            ),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn worker_loop(
    shared: Arc<SharedState>,
    jobs: Arc<Vec<ForgeJob>>,
    vfs: Arc<DataVfs>,
    skel: Arc<Skeleton>,
    female: Arc<CharacterMeshSet>,
    male: Arc<CharacterMeshSet>,
    bind_world: Arc<HashMap<String, QsTransform>>,
    prop_cache: Arc<AnimObjMeshCache>,
    furn_cache: Arc<FurnitureMeshCache>,
) {
    loop {
        let job_idx = {
            let mut q = lock_or_recover(&shared.queue_lock);
            loop {
                if q.closed || shared.shutdown.load(Ordering::Acquire) {
                    return;
                }
                if let Some(idx) = q.deque.pop_front() {
                    q.in_queue.remove(&idx);
                    q.in_flight.insert(idx);
                    break idx;
                }
                if q.exit_when_empty {
                    return;
                }
                q = shared
                    .queue_cv
                    .wait(q)
                    .unwrap_or_else(|e| e.into_inner());
            }
        };

        let job = &jobs[job_idx];
        let cache_updated;
        let mut periodic_flush = false;
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            forge_single_job(
                &shared.cfg,
                job,
                &vfs,
                &skel,
                &female,
                &male,
                &bind_world,
                &prop_cache,
                &furn_cache,
            )
        }));
        match outcome {
            Ok(Ok(())) => {
                cache_updated = true;
                {
                    let mut ready = write_or_recover(&shared.ready_icons);
                    ready.insert(job.id_lower.clone(), job.icon_rel_ui.clone());
                }
                {
                    let mut pend = write_or_recover(&shared.pending_by_id);
                    pend.remove(&job.id_lower);
                }
                let done = shared.forged_now.fetch_add(1, Ordering::Relaxed) + 1;
                {
                    let mut cache = lock_or_recover(&shared.cache);
                    cache.entries.insert(
                        job.id_lower.clone(),
                        CacheEntry {
                            json_sig: job.json_sig,
                            hkx_sig: job.hkx_sig,
                            override_sig: job.override_sig,
                            icon_rel: job.icon_rel_ui.clone(),
                            failed: false,
                        },
                    );
                }
                if done % 50 == 0 {
                    periodic_flush = true;
                }
            }
            Ok(Err(e)) => {
                cache_updated = true;
                {
                    let mut pend = write_or_recover(&shared.pending_by_id);
                    pend.remove(&job.id_lower);
                }
                {
                    let mut cache = lock_or_recover(&shared.cache);
                    cache.entries.insert(
                        job.id_lower.clone(),
                        CacheEntry {
                            json_sig: job.json_sig,
                            hkx_sig: job.hkx_sig,
                            override_sig: job.override_sig,
                            icon_rel: String::new(),
                            failed: true,
                        },
                    );
                }
                let fails = shared.failed.fetch_add(1, Ordering::Relaxed) + 1;
                if fails <= 15 {
                    shared.log_msg(
                        LOG_WARN,
                        &format!("Failed to forge icon for '{}': {}", job.id_lower, e),
                    );
                }
            }
            Err(_) => {
                cache_updated = true;
                {
                    let mut pend = write_or_recover(&shared.pending_by_id);
                    pend.remove(&job.id_lower);
                }
                {
                    let mut cache = lock_or_recover(&shared.cache);
                    cache.entries.insert(
                        job.id_lower.clone(),
                        CacheEntry {
                            json_sig: job.json_sig,
                            hkx_sig: job.hkx_sig,
                            override_sig: job.override_sig,
                            icon_rel: String::new(),
                            failed: true,
                        },
                    );
                }
                let fails = shared.failed.fetch_add(1, Ordering::Relaxed) + 1;
                if fails <= 15 {
                    shared.log_msg(
                        LOG_ERROR,
                        &format!("Worker caught panic while forging icon for '{}'", job.id_lower),
                    );
                }
            }
        }

        let should_flush_cache = {
            let mut q = lock_or_recover(&shared.queue_lock);
            q.in_flight.remove(&job_idx);
            if cache_updated {
                q.cache_dirty = true;
            }
            if !q.exit_when_empty && q.deque.is_empty() && q.in_flight.is_empty() && q.cache_dirty {
                q.cache_dirty = false;
                true
            } else {
                false
            }
        };

        // Wake any UI thread waiting in prepare_visible_batch immediately before disk cache flush
        shared.notify_job_completed();

        if should_flush_cache || periodic_flush {
            shared.flush_cache_snapshot();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn forge_single_job(
    cfg: &RuntimeConfig,
    job: &ForgeJob,
    vfs: &DataVfs,
    skel: &Skeleton,
    female: &CharacterMeshSet,
    male: &CharacterMeshSet,
    bind_world: &HashMap<String, QsTransform>,
    prop_cache: &AnimObjMeshCache,
    furn_cache: &FurnitureMeshCache,
) -> Result<()> {
    let mut clips = Vec::with_capacity(job.actor_hkx.len());
    for loc in &job.actor_hkx {
        clips.push(vfs.read_hkx(loc)?);
    }

    let ov = job.scene_override.as_ref();
    let time_norm = ov.and_then(|o| o.time).unwrap_or(cfg.sample_time);
    let cam_ov = ov.and_then(|o| o.camera);
    let legacy_bend_ov = ov.and_then(|o| o.sos_bend);
    let actor_bends_ov = ov.map(|o| &o.actor_sos_bends);
    let has_bend_override =
        legacy_bend_ov.is_some() || actor_bends_ov.map(|m| !m.is_empty()).unwrap_or(false);
    let default_show_schlong = cfg.include_schlong
        && (!cfg.schlong_only_on_interaction || job.has_schlong_interaction || has_bend_override);
    let show_schlong = ov
        .and_then(|o| o.show_schlong)
        .unwrap_or(default_show_schlong);
    let show_props = ov
        .and_then(|o| o.show_anim_objects)
        .unwrap_or(cfg.include_anim_objects);
    let hidden_props: &[String] = ov
        .map(|o| o.hidden_anim_objects.as_slice())
        .unwrap_or(&[]);
    let show_furn = ov
        .and_then(|o| o.show_furniture)
        .unwrap_or(cfg.include_furniture);

    let mut posed = Vec::with_capacity(job.actors.len());
    for (idx, a) in job.actors.iter().enumerate() {
        let eff_sex = cfg.effective_actor_sex(idx, a.sex);
        let mut offset = a.offset;
        offset.x += job.scene_offset[0];
        offset.y += job.scene_offset[1];
        offset.z += job.scene_offset[2];
        offset.r_deg += job.scene_offset[3];
        offset.scale = a.scale;
        offset.schlong_scale = cfg.schlong_scale;
        if eff_sex == Sex::Male {
            if let Some(&bend) = actor_bends_ov.and_then(|m| m.get(&idx)) {
                offset.sos_bend = bend;
            } else if let Some(bend) = legacy_bend_ov {
                offset.sos_bend = bend;
            }
        }
        posed.push(evaluate_actor_pose(
            skel,
            &clips[idx],
            time_norm,
            idx,
            eff_sex,
            offset,
        )?);
    }

    let mut loaded_props: Vec<(Arc<AnimObjectMesh>, usize)> = Vec::new();
    if show_props {
        for (actor_idx, objs) in job.actor_anim_objects.iter().enumerate() {
            for obj in objs {
                if hidden_props
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case(&obj.edid))
                {
                    continue;
                }
                if let Some(m) = prop_cache.get_or_load(&obj.nif_path) {
                    loaded_props.push((m, actor_idx));
                }
            }
        }
    }
    let prop_refs: Vec<(&AnimObjectMesh, usize)> = loaded_props
        .iter()
        .map(|(m, aid)| (m.as_ref(), *aid))
        .collect();

    let loaded_furn = if show_furn {
        job.furniture
            .as_deref()
            .and_then(|ft| furn_cache.get_for_type(ft))
    } else {
        None
    };
    let furn_arg = loaded_furn.as_deref().map(|f| (f, [0.0f32; 4]));

    let show_magic = ov
        .and_then(|o| o.show_magic_badge)
        .unwrap_or(cfg.include_magic_badge && job.has_magic_tag);
    let show_climax = ov
        .and_then(|o| o.show_climax_badge)
        .unwrap_or(cfg.include_climax_badge && clips.iter().any(|c| c.has_ostim_climax()));
    let intent_badge = match ov.and_then(|o| o.intent_badge) {
        Some(ov_i) => ov_i.into_badge(),
        None => {
            if cfg.include_intent_badge {
                job.detected_intent
            } else {
                None
            }
        }
    };
    let activity_badge = match ov.and_then(|o| o.activity_badge) {
        Some(ov_a) => ov_a.into_badge(),
        None => {
            if cfg.include_activity_badge {
                job.detected_activity
            } else {
                None
            }
        }
    };
    let secondary_activity_badge = match ov.and_then(|o| o.secondary_activity_badge) {
        Some(ov_a) => ov_a.into_badge(),
        None => {
            if cfg.include_activity_badge {
                job.detected_secondary_activity
            } else {
                None
            }
        }
    };

    let actor_colors_arg = (!cfg.actor_colors.is_empty()).then_some(&cfg.actor_colors);
    let (rgba, _, _) = render_skinned_scene_with_style_and_actor_colors(
        &posed,
        female,
        male,
        bind_world,
        &prop_refs,
        furn_arg,
        cfg.icon_size,
        cfg.theme,
        cfg.custom_style.as_ref(),
        actor_colors_arg,
        cam_ov,
        None,
        false,
        show_magic,
        show_climax,
        intent_badge,
        activity_badge,
        secondary_activity_badge,
        job.pack_badge.as_deref(),
        cfg.auto_body_focus,
        show_schlong,
    );

    dds::write_dds_dxt5_atomic(&job.dds_path, cfg.icon_size as u32, cfg.icon_size as u32, &rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_gender_and_color_overrides_resolve_and_affect_fingerprint() {
        let mut cfg = RuntimeConfig::default();
        let base_fp = cfg.fingerprint();

        // Default auto preserves scene sex
        assert_eq!(cfg.effective_actor_sex(0, Sex::Male), Sex::Male);
        assert_eq!(cfg.effective_actor_sex(1, Sex::Female), Sex::Female);

        // Global ForceGender = female turns all actors female
        cfg.force_gender = GenderOverride::Female;
        assert_eq!(cfg.effective_actor_sex(0, Sex::Male), Sex::Female);
        assert_eq!(cfg.effective_actor_sex(1, Sex::Male), Sex::Female);
        assert_ne!(cfg.fingerprint(), base_fp);

        // Per-actor override takes priority over ForceGender (including explicit "auto")
        cfg.actor_genders = RuntimeConfig::parse_actor_genders_csv("auto,male,swap");
        assert_eq!(cfg.effective_actor_sex(0, Sex::Male), Sex::Male);
        assert_eq!(cfg.effective_actor_sex(1, Sex::Female), Sex::Male);
        assert_eq!(cfg.effective_actor_sex(2, Sex::Female), Sex::Male);
        assert_eq!(cfg.effective_actor_sex(3, Sex::Male), Sex::Female); // inherits ForceGender

        // Color overrides parse both #RRGGBB and RRGGBB and change fingerprint
        let fp_before_color = cfg.fingerprint();
        cfg.actor_colors = ActorColorOverrides {
            male: parse_hex_rgb_opt("#3366ff"),
            female: parse_hex_rgb_opt("ff66aa"),
            per_actor: RuntimeConfig::parse_actor_colors_csv("#b58cff,,#00ffcc"),
        };
        assert!(cfg.actor_colors.male.is_some());
        assert!(cfg.actor_colors.female.is_some());
        assert!(cfg.actor_colors.per_actor[0].is_some());
        assert!(cfg.actor_colors.per_actor[1].is_none());
        assert!(cfg.actor_colors.per_actor[2].is_some());
        assert_ne!(cfg.fingerprint(), fp_before_color);
    }

    #[test]
    fn icon_classification_preserves_only_symbols_and_shipped_oiconforge() {
        assert_eq!(classify_icon_path("", None), IconClass::Forgeable);
        assert_eq!(
            classify_icon_path("OStim/symbols/next", None),
            IconClass::StageSymbol
        );
        assert_eq!(
            classify_icon_path("OStim/symbols/arrow_right", None),
            IconClass::StageSymbol
        );
        assert_eq!(
            classify_icon_path("OStim/symbols/climax", None),
            IconClass::StageSymbol
        );
        assert_eq!(
            classify_icon_path("OStim/symbols/meter_4", None),
            IconClass::StageSymbol
        );
        assert_eq!(
            classify_icon_path("OStim/icons/OStim/symbols/return.dds", None),
            IconClass::Symbol
        );
        assert_eq!(classify_icon_path("", Some("Return")), IconClass::Symbol);
        assert_eq!(classify_icon_path("", Some("Next")), IconClass::StageSymbol);
        // Utility symbols are preserved, while OStim's literal placeholder is forgeable
        // and gender symbols are classified as GenderSymbol (forgeable for poses, preserved for idle/hubs).
        assert_eq!(
            classify_icon_path("OStim/symbols/placeholder", None),
            IconClass::Forgeable
        );
        assert_eq!(
            classify_icon_path("OStim/icons/OStim/symbols/placeholder.dds", None),
            IconClass::Forgeable
        );
        assert_eq!(
            classify_icon_path("OStim/symbols/gender_mf", None),
            IconClass::GenderSymbol
        );
        assert_eq!(
            classify_icon_path("OStim/icons/OStim/symbols/gender_ff.dds", None),
            IconClass::GenderSymbol
        );
        assert_eq!(
            classify_icon_path("OARE/oare_return", None),
            IconClass::Symbol
        );
        assert_eq!(
            classify_icon_path("OARE/oare_returnMF", None),
            IconClass::Symbol
        );
        assert_eq!(
            classify_icon_path("OStim/icons/OARE/oare_returnFF.dds", None),
            IconClass::Symbol
        );
        assert!(is_hub_entry_description(Some("Access Open Animations RE...")));
        assert!(is_hub_entry_description(Some("Petite Hub")));
        assert!(is_hub_entry_description(Some("Go to Drago's hub")));
        assert!(!is_hub_entry_description(Some("Stand up.")));
        assert!(!is_hub_entry_description(Some("Hold hands")));
        assert!(is_stock_ostim_pose_icon("ostim/detail/holdinghand_ff"));
        assert!(is_stock_ostim_pose_icon("ostim/positional/kneeling_m_end"));
        assert!(!is_stock_ostim_pose_icon("ostim/arrok"));
        assert!(!is_stock_ostim_pose_icon("oare/oare"));
        assert_eq!(
            classify_icon_path("OStim/clothes/bra", None),
            IconClass::Symbol
        );
        assert_eq!(
            classify_icon_path("OARE/oare_top", None),
            IconClass::Symbol
        );
        // Stock OStim placeholders & 3rd-party icons are ALL forgeable!
        assert_eq!(
            classify_icon_path("OStim/sexual/doggy_mf", None),
            IconClass::Forgeable
        );
        assert_eq!(
            classify_icon_path("OStim/icons/OStim/sensual/kiss_mf.dds", None),
            IconClass::Forgeable
        );
        assert_eq!(
            classify_icon_path("OARE/Standing/Missionary01", None),
            IconClass::Forgeable
        );
        assert_eq!(
            classify_icon_path("ThirdPartyPack/CustomPose", None),
            IconClass::Forgeable
        );
        // Pre-baked OIconForge icons shipped with packs ARE preserved!
        assert_eq!(
            classify_icon_path("OIconForge/Anubs/AnubsRune-1", None),
            IconClass::ShippedOIconForge
        );
        assert_eq!(
            classify_icon_path("OStim/icons/OIconForge/ostim/Anubs/AnubsRune-1.dds", None),
            IconClass::ShippedOIconForge
        );
        // Runtime auto-generated folder
        assert_eq!(
            classify_icon_path("OStim/icons/OIconForge/Auto/ostim/AnubsRune-1.dds", None),
            IconClass::SelfAutoGenerated
        );
    }

    #[test]
    fn normalize_all_any_actor_sexes_makes_first_male_and_others_female() {
        let mut two_any = vec![Sex::Unknown, Sex::Unknown];
        normalize_all_any_actor_sexes(&mut two_any);
        assert_eq!(two_any, vec![Sex::Male, Sex::Female]);

        let mut three_any = vec![Sex::Unknown, Sex::Unknown, Sex::Unknown];
        normalize_all_any_actor_sexes(&mut three_any);
        assert_eq!(three_any, vec![Sex::Male, Sex::Female, Sex::Female]);

        // Mixed explicit + any must NOT be altered
        let mut mixed = vec![Sex::Female, Sex::Unknown];
        normalize_all_any_actor_sexes(&mut mixed);
        assert_eq!(mixed, vec![Sex::Female, Sex::Unknown]);

        // Explicit FF must NOT be altered
        let mut ff = vec![Sex::Female, Sex::Female];
        normalize_all_any_actor_sexes(&mut ff);
        assert_eq!(ff, vec![Sex::Female, Sex::Female]);
    }

    #[test]
    fn sanitize_scene_stem_handles_normal_and_special_ids() {
        assert_eq!(sanitize_scene_stem("AnubsRune-1"), "AnubsRune-1");
        let special = sanitize_scene_stem("Pack:Pose/1*test");
        assert!(!special.contains(':'));
        assert!(!special.contains('/'));
        assert!(!special.contains('*'));
        assert_ne!(
            sanitize_scene_stem("Pack:Pose"),
            sanitize_scene_stem("Pack/Pose")
        );
        // Windows reserved device names must be prefixed/hashed
        let con = sanitize_scene_stem("CON");
        assert!(con.starts_with("_CON_"));
        assert!(sanitize_scene_stem("nul.txt").starts_with("_nul.txt_"));
    }

    #[test]
    fn append_dds_ext_preserves_dots_in_icon_stem() {
        let p = PathBuf::from(r"Data\Interface\OStim\icons\OIconForge\Pack\Pose.1");
        assert_eq!(
            append_dds_ext(p),
            PathBuf::from(r"Data\Interface\OStim\icons\OIconForge\Pack\Pose.1.dds")
        );
        let already = PathBuf::from(r"Data\Interface\OStim\icons\OIconForge\Pack\Pose.1.dds");
        assert_eq!(
            append_dds_ext(already.clone()),
            already
        );
    }

    #[test]
    fn raw_scene_json_tolerates_explicit_null_fields() {
        let json = r#"{
            "modpack": null,
            "tags": null,
            "actions": null,
            "navigations": null,
            "speeds": null,
            "noRandomSelection": null,
            "actors": [
                { "intendedSex": null, "scale": null, "tags": null, "offset": { "x": null, "y": 1.0, "z": null, "r": null } }
            ]
        }"#;
        let parsed: RawSceneJson = serde_json::from_str(json).expect("parse nulls");
        assert_eq!(parsed.modpack, "");
        assert!(!parsed.no_random_selection);
        assert_eq!(parsed.actors.len(), 1);
        assert_eq!(parsed.actors[0].scale, 1.0);
        assert_eq!(parsed.actors[0].offset.as_ref().unwrap().y, 1.0);
    }

    #[test]
    #[ignore = "requires local Skyrim mod assets"]
    fn runtime_engine_skips_only_shipped_oiconforge_forges_third_party_and_hits_cache() {
        let mods_root = Path::new(r"E:\Skyrim\mods\MO2 Development\mods");
        let skel_path = mods_root.join(
            r"XP32 Maximum Skeleton Special Extended\meshes\actors\character\character assets\skeleton.hkx",
        );
        let fb = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalebody_1.nif");
        let fh = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalehands_1.nif");
        let ff = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalefeet_1.nif");
        let fhead = mods_root.join(
            r"Expressive Facegen Morphs SE\meshes\actors\character\character assets\femalehead.nif",
        );
        let mb = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malebody_1.nif");
        let mh = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malehands_1.nif");
        let mf = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malefeet_1.nif");
        let sample_hkx_0 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_0.hkx",
        );
        let sample_hkx_1 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_1.hkx",
        );

        // Skip gracefully on machines without local dev Skyrim assets
        if ![&skel_path, &fb, &fh, &ff, &fhead, &mb, &mh, &mf, sample_hkx_0, sample_hkx_1]
            .iter()
            .all(|p| p.is_file())
        {
            eprintln!("SKIPPING end-to-end test: local dev assets not present");
            return;
        }

        let tmp_root = std::env::temp_dir().join(format!(
            "oiconforge_skse_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_root);
        let scenes_dir = tmp_root.join("SKSE/Plugins/OStim/scenes/TestPack");
        let anims_dir = tmp_root.join("meshes/actors/character/animations/TestPack");
        let third_party_dir = tmp_root.join("Interface/OStim/icons/OARE");
        let shipped_oif_dir = tmp_root.join("Interface/OStim/icons/OIconForge/TestPack");
        let shipped_oif_styled = tmp_root.join("Interface/OStim/icons/OIconForge/ostim/TestPack");
        fs::create_dir_all(&scenes_dir).unwrap();
        fs::create_dir_all(&anims_dir).unwrap();
        fs::create_dir_all(&third_party_dir).unwrap();
        fs::create_dir_all(&shipped_oif_dir).unwrap();
        fs::create_dir_all(&shipped_oif_styled).unwrap();

        fs::copy(sample_hkx_0, anims_dir.join("TestAnim_0.hkx")).unwrap();
        fs::copy(sample_hkx_1, anims_dir.join("TestAnim_1.hkx")).unwrap();
        // Existing 3rd-party custom DDS -> MUST STILL BE FORGED & REPLACED!
        fs::write(third_party_dir.join("third_party.dds"), vec![0x44u8; 256]).unwrap();
        // Existing shipped OIconForge DDS referenced in JSON -> MUST BE SKIPPED!
        fs::write(shipped_oif_dir.join("SceneShippedJson.dds"), vec![0x44u8; 256]).unwrap();
        // Existing shipped OIconForge DDS on disk without JSON patch -> MUST BE SKIPPED & SERVED!
        fs::write(
            shipped_oif_styled.join("SceneShippedLoose.dds"),
            vec![0x44u8; 256],
        )
        .unwrap();

        // Hub node (must be skipped)
        fs::write(
            scenes_dir.join("TestHub.json"),
            r#"{ "name": "Test Hub", "noRandomSelection": true, "tags": ["idle"], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        // Scene 1: Shipped OIconForge icon referenced in JSON -> MUST BE SKIPPED
        fs::write(
            scenes_dir.join("SceneShippedJson.json"),
            r#"{ "name": "ShippedJson", "navigations": [{"origin": "TestHub", "icon": "OIconForge/TestPack/SceneShippedJson"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        // Scene 2: Shipped OIconForge DDS exists under OIconForge/ostim/TestPack/, JSON not patched -> MUST SKIP FORGE & SERVE IT
        fs::write(
            scenes_dir.join("SceneShippedLoose.json"),
            r#"{ "name": "ShippedLoose", "navigations": [{"origin": "TestHub", "icon": "OStim/sexual/doggy_mf"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        // Scene 3: 3rd-party custom icon (OARE/third_party.dds exists!) -> MUST BE FORGED & REPLACED
        fs::write(
            scenes_dir.join("SceneThirdParty.json"),
            r#"{ "name": "ThirdParty", "navigations": [{"origin": "TestHub", "icon": "OARE/third_party"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        // Scene 4: Generic stock OStim placeholder -> MUST BE FORGED
        fs::write(
            scenes_dir.join("SceneGenericOStim.json"),
            r#"{ "name": "Generic", "navigations": [{"origin": "TestHub", "icon": "OStim/sexual/doggy_mf"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        // Scene 5: Stage 2 reached ONLY via OStim/symbols/next -> MUST BE SKIPPED
        fs::write(
            scenes_dir.join("SceneStage2.json"),
            r#"{ "name": "Stage 2", "navigations": [{"origin": "SceneGenericOStim", "icon": "OStim/symbols/next", "description": "Next"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        // Scene 6: Pose scene using OStim/symbols/gender_mf (like NCK30) -> MUST BE FORGED & REPLACED
        fs::write(
            scenes_dir.join("SceneGenderPose.json"),
            r#"{ "name": "GenderPose", "tags": ["cowgirl"], "navigations": [{"origin": "TestHub", "icon": "OStim/symbols/gender_mf"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        // Scene 7: Non-noRandomSelection idle hub switcher using OStim/symbols/gender_ff -> MUST KEEP GENDER SYMBOL
        fs::write(
            scenes_dir.join("SceneIdleSwitch.json"),
            r#"{ "name": "IdleSwitch", "tags": ["idle", "intro"], "navigations": [{"origin": "TestHub", "icon": "OStim/symbols/gender_ff"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "female"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        // Transition T -> SceneGenericOStim
        fs::write(
            scenes_dir.join("TransToGeneric.json"),
            r#"{ "name": "Trans", "origin": "TestHub", "destination": "SceneGenericOStim", "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        let make_assets = || OwnedAssetBundle {
            skeleton_hkx: fs::read(&skel_path).unwrap(),
            female_body_nif: fs::read(&fb).unwrap(),
            female_hands_nif: fs::read(&fh).unwrap(),
            female_feet_nif: fs::read(&ff).unwrap(),
            female_head_nif: fs::read(&fhead).unwrap(),
            male_body_nif: fs::read(&mb).unwrap(),
            male_hands_nif: fs::read(&mh).unwrap(),
            male_feet_nif: fs::read(&mf).unwrap(),
            male_head_nif: fs::read(&fhead).unwrap(),
            male_schlong_nif: None,
            game_anios: Vec::new(),
        };

        let cfg = RuntimeConfig {
            data_dir: tmp_root.clone(),
            theme: MeshTheme::Ostim,
            icon_size: 128,
            worker_threads: 2,
            forge_all_scenes: false,
            replace_stage_symbols_with_poses: false,
            include_furniture: false,
            include_anim_objects: false,
            include_schlong: false,
            ..RuntimeConfig::default()
        };

        // Run 1: Forge generic + 3rd-party scenes; skip both shipped OIconForge scenes + hub + symbol-only stage
        let eng1 = RuntimeEngine::start(cfg.clone(), make_assets(), None).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(60);
        while !eng1.stats().all_finished {
            assert!(Instant::now() < deadline, "Timed out waiting for forging");
            thread::sleep(std::time::Duration::from_millis(50));
        }

        let s1 = eng1.stats();
        assert_eq!(s1.total_scenes, 9);
        assert_eq!(
            s1.skipped_shipped_oiconforge, 2,
            "Both JSON-referenced and disk-shipped OIconForge icons must be skipped"
        );
        assert_eq!(
            s1.forged_now, 3,
            "3rd-party custom, generic OStim, and gender_mf pose scenes must be forged"
        );
        assert_eq!(s1.failed, 0);

        // Shipped OIconForge (via JSON) must NOT be overridden
        assert_eq!(
            eng1.resolve_icon(
                "SceneShippedJson",
                "OStim/icons/OIconForge/TestPack/SceneShippedJson.dds"
            ),
            None
        );
        // Shipped OIconForge (loose on disk without JSON patch) must serve the shipped file directly
        assert_eq!(
            eng1.resolve_icon("SceneShippedLoose", "OStim/icons/OStim/sexual/doggy_mf.dds"),
            Some("OStim/icons/OIconForge/ostim/TestPack/SceneShippedLoose.dds".to_string())
        );
        // 3rd-party custom icon MUST be replaced by forged icon
        assert_eq!(
            eng1.resolve_icon("SceneThirdParty", "OStim/icons/OARE/third_party.dds"),
            Some("OStim/icons/OIconForge/Auto/ostim/SceneThirdParty.dds".to_string())
        );
        // Pose scene using OStim/symbols/gender_mf (like NCK30) MUST be replaced by forged icon
        assert_eq!(
            eng1.resolve_icon("SceneGenderPose", "OStim/icons/OStim/symbols/gender_mf.dds"),
            Some("OStim/icons/OIconForge/Auto/ostim/SceneGenderPose.dds".to_string())
        );
        // OStim's literal placeholder symbol MUST be replaced by forged icon
        assert_eq!(
            eng1.resolve_icon("SceneGenericOStim", "OStim/icons/OStim/symbols/placeholder.dds"),
            Some("OStim/icons/OIconForge/Auto/ostim/SceneGenericOStim.dds".to_string())
        );
        // Idle hub switcher using OStim/symbols/gender_ff MUST keep its gender symbol
        assert_eq!(
            eng1.resolve_icon("SceneIdleSwitch", "OStim/icons/OStim/symbols/gender_ff.dds"),
            None
        );
        // Utility symbols must NEVER be overridden
        assert_eq!(
            eng1.resolve_icon("SceneGenericOStim", "OStim/icons/OStim/symbols/next.dds"),
            None
        );
        // Generic + transition must resolve to forged icon
        let generic_res = eng1
            .resolve_icon("SceneGenericOStim", "OStim/icons/OStim/sexual/doggy_mf.dds")
            .expect("Generic OStim icon should resolve to forged icon");
        assert_eq!(
            generic_res,
            "OStim/icons/OIconForge/Auto/ostim/SceneGenericOStim.dds"
        );
        assert_eq!(
            eng1.resolve_icon("TransToGeneric", "OStim/icons/OStim/sexual/doggy_mf.dds"),
            Some(generic_res.clone())
        );

        // Verify valid 128x128 DXT5 DDS written for forged scenes, NOT for shipped OIconForge scenes
        assert_eq!(
            fs::metadata(tmp_root.join("Interface").join(&generic_res))
                .unwrap()
                .len(),
            16_512
        );
        assert!(!tmp_root
            .join("Interface/OStim/icons/OIconForge/Auto/ostim/SceneShippedJson.dds")
            .exists());
        assert!(!tmp_root
            .join("Interface/OStim/icons/OIconForge/Auto/ostim/SceneShippedLoose.dds")
            .exists());

        eng1.shutdown();

        // Run 2: Verify instant disk cache hit (0 forged, 2 cached, 2 skipped shipped)
        let eng2 = RuntimeEngine::start(cfg, make_assets(), None).unwrap();
        let deadline2 = Instant::now() + std::time::Duration::from_secs(15);
        while !eng2.stats().all_finished {
            assert!(Instant::now() < deadline2);
            thread::sleep(std::time::Duration::from_millis(20));
        }
        let s2 = eng2.stats();
        assert_eq!(s2.cached_ready, 3);
        assert_eq!(s2.forged_now, 0);
        assert_eq!(s2.skipped_shipped_oiconforge, 2);
        eng2.shutdown();

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    #[ignore = "requires local Skyrim mod assets"]
    fn runtime_engine_on_demand_mode_forges_only_requested_scenes_live() {
        let mods_root = Path::new(r"E:\Skyrim\mods\MO2 Development\mods");
        let skel_path = mods_root.join(
            r"XP32 Maximum Skeleton Special Extended\meshes\actors\character\character assets\skeleton.hkx",
        );
        let fb = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalebody_1.nif");
        let fh = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalehands_1.nif");
        let ff = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalefeet_1.nif");
        let fhead = mods_root.join(
            r"Expressive Facegen Morphs SE\meshes\actors\character\character assets\femalehead.nif",
        );
        let mb = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malebody_1.nif");
        let mh = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malehands_1.nif");
        let mf = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malefeet_1.nif");
        let sample_hkx_0 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_0.hkx",
        );
        let sample_hkx_1 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_1.hkx",
        );

        if ![&skel_path, &fb, &fh, &ff, &fhead, &mb, &mh, &mf, sample_hkx_0, sample_hkx_1]
            .iter()
            .all(|p| p.is_file())
        {
            return;
        }

        let tmp_root = std::env::temp_dir().join(format!(
            "oiconforge_ondemand_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_root);
        let scenes_dir = tmp_root.join("SKSE/Plugins/OStim/scenes/TestPack");
        let anims_dir = tmp_root.join("meshes/actors/character/animations/TestPack");
        fs::create_dir_all(&scenes_dir).unwrap();
        fs::create_dir_all(&anims_dir).unwrap();
        fs::copy(sample_hkx_0, anims_dir.join("TestAnim_0.hkx")).unwrap();
        fs::copy(sample_hkx_1, anims_dir.join("TestAnim_1.hkx")).unwrap();

        fs::write(
            scenes_dir.join("TestHub.json"),
            r#"{ "name": "Hub", "noRandomSelection": true, "tags": ["idle"], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();
        fs::write(
            scenes_dir.join("SceneA.json"),
            r#"{ "name": "A", "navigations": [{"origin": "TestHub", "icon": "OStim/sexual/doggy_mf"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();
        fs::write(
            scenes_dir.join("SceneB.json"),
            r#"{ "name": "B", "navigations": [{"origin": "TestHub", "icon": "OStim/sexual/cowgirl_mf"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        let make_assets = || OwnedAssetBundle {
            skeleton_hkx: fs::read(&skel_path).unwrap(),
            female_body_nif: fs::read(&fb).unwrap(),
            female_hands_nif: fs::read(&fh).unwrap(),
            female_feet_nif: fs::read(&ff).unwrap(),
            female_head_nif: fs::read(&fhead).unwrap(),
            male_body_nif: fs::read(&mb).unwrap(),
            male_hands_nif: fs::read(&mh).unwrap(),
            male_feet_nif: fs::read(&mf).unwrap(),
            male_head_nif: fs::read(&fhead).unwrap(),
            male_schlong_nif: None,
            game_anios: Vec::new(),
        };

        let cfg = RuntimeConfig {
            data_dir: tmp_root.clone(),
            theme: MeshTheme::Ostim,
            icon_size: 128,
            worker_threads: 2,
            generation_mode: GenerationMode::OnDemand,
            on_demand_wait_ms: 2000,
            include_furniture: false,
            include_anim_objects: false,
            include_schlong: false,
            ..RuntimeConfig::default()
        };

        let eng = RuntimeEngine::start(cfg, make_assets(), None).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while !eng.stats().scan_finished {
            assert!(Instant::now() < deadline);
            thread::sleep(std::time::Duration::from_millis(10));
        }
        // Sleep briefly to verify workers stay idle and forge NOTHING before a menu asks
        thread::sleep(std::time::Duration::from_millis(80));
        let s_idle = eng.stats();
        assert_eq!(s_idle.forged_now, 0, "OnDemand must not pre-forge scenes on startup");
        assert_eq!(s_idle.pending, 2);

        // Request ONLY SceneA as a visible menu batch -> must forge immediately within wait window
        eng.prepare_visible_batch(&[("SceneA", "OStim/icons/OStim/sexual/doggy_mf.dds")]);
        assert_eq!(
            eng.resolve_icon("SceneA", "OStim/icons/OStim/sexual/doggy_mf.dds"),
            Some("OStim/icons/OIconForge/Auto/ostim/SceneA.dds".to_string()),
            "SceneA should appear on the very first menu open in OnDemand mode"
        );
        let s_after = eng.stats();
        assert_eq!(s_after.forged_now, 1, "Only SceneA should have been forged");
        assert_eq!(s_after.pending, 1, "SceneB should still remain unforged until visited");
        assert!(!tmp_root
            .join("Interface/OStim/icons/OIconForge/Auto/ostim/SceneB.dds")
            .exists());

        eng.shutdown();
        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    #[ignore = "requires local Skyrim mod assets"]
    fn overrides_incremental_regeneration_and_per_theme_cache() {
        let mods_root = Path::new(r"E:\Skyrim\mods\MO2 Development\mods");
        let skel_path = mods_root.join(
            r"XP32 Maximum Skeleton Special Extended\meshes\actors\character\character assets\skeleton.hkx",
        );
        let fb = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalebody_1.nif");
        let fh = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalehands_1.nif");
        let ff = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalefeet_1.nif");
        let fhead = mods_root.join(
            r"Expressive Facegen Morphs SE\meshes\actors\character\character assets\femalehead.nif",
        );
        let mb = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malebody_1.nif");
        let mh = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malehands_1.nif");
        let mf = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malefeet_1.nif");
        let sample_hkx_0 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_0.hkx",
        );
        let sample_hkx_1 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_1.hkx",
        );

        if ![&skel_path, &fb, &fh, &ff, &fhead, &mb, &mh, &mf, sample_hkx_0, sample_hkx_1]
            .iter()
            .all(|p| p.is_file())
        {
            return;
        }

        let tmp_root = std::env::temp_dir().join(format!(
            "oiconforge_overrides_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_root);
        let scenes_dir = tmp_root.join("SKSE/Plugins/OStim/scenes/TestPack");
        let anims_dir = tmp_root.join("meshes/actors/character/animations/TestPack");
        let overrides_dir = tmp_root.join("SKSE/Plugins/OIconForge/overrides");
        fs::create_dir_all(&scenes_dir).unwrap();
        fs::create_dir_all(&anims_dir).unwrap();
        fs::create_dir_all(&overrides_dir).unwrap();
        fs::copy(sample_hkx_0, anims_dir.join("TestAnim_0.hkx")).unwrap();
        fs::copy(sample_hkx_1, anims_dir.join("TestAnim_1.hkx")).unwrap();

        fs::write(
            scenes_dir.join("TestHub.json"),
            r#"{ "name": "Hub", "noRandomSelection": true, "tags": ["idle"], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();
        fs::write(
            scenes_dir.join("SceneA.json"),
            r#"{ "name": "A", "navigations": [{"origin": "TestHub", "icon": "OStim/sexual/doggy_mf"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();
        fs::write(
            scenes_dir.join("SceneB.json"),
            r#"{ "name": "B", "navigations": [{"origin": "TestHub", "icon": "OStim/sexual/cowgirl_mf"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        // Initial override for SceneA only
        let ov_path = overrides_dir.join("TestPack.json");
        fs::write(
            &ov_path,
            r#"{ "scenes": { "scenea": { "camera": { "azimuth_deg": 45.0, "elevation_deg": 10.0, "zoom": 1.15, "pan_x": 0.0, "pan_y": 0.0 } } } }"#,
        )
        .unwrap();

        let make_assets = || OwnedAssetBundle {
            skeleton_hkx: fs::read(&skel_path).unwrap(),
            female_body_nif: fs::read(&fb).unwrap(),
            female_hands_nif: fs::read(&fh).unwrap(),
            female_feet_nif: fs::read(&ff).unwrap(),
            female_head_nif: fs::read(&fhead).unwrap(),
            male_body_nif: fs::read(&mb).unwrap(),
            male_hands_nif: fs::read(&mh).unwrap(),
            male_feet_nif: fs::read(&mf).unwrap(),
            male_head_nif: fs::read(&fhead).unwrap(),
            male_schlong_nif: None,
            game_anios: Vec::new(),
        };

        let make_cfg = |theme: MeshTheme| RuntimeConfig {
            data_dir: tmp_root.clone(),
            theme,
            icon_size: 128,
            worker_threads: 2,
            forge_all_scenes: false,
            replace_stage_symbols_with_poses: false,
            include_furniture: false,
            include_anim_objects: false,
            include_schlong: false,
            ..RuntimeConfig::default()
        };

        let wait_done = |eng: &RuntimeEngine| {
            let deadline = Instant::now() + std::time::Duration::from_secs(30);
            while !eng.stats().all_finished {
                assert!(Instant::now() < deadline);
                thread::sleep(std::time::Duration::from_millis(20));
            }
        };

        // Run 1 (ostim): forges both SceneA (with override) & SceneB
        let eng1 = RuntimeEngine::start(make_cfg(MeshTheme::Ostim), make_assets(), None).unwrap();
        wait_done(&eng1);
        assert_eq!(eng1.stats().forged_now, 2);
        assert_eq!(eng1.stats().cached_ready, 0);
        eng1.shutdown();
        let a_dds_path = tmp_root.join("Interface/OStim/icons/OIconForge/Auto/ostim/SceneA.dds");
        let a_bytes_v1 = fs::read(&a_dds_path).unwrap();

        // Update ONLY SceneA's camera azimuth & zoom in TestPack.json
        fs::write(
            &ov_path,
            r#"{ "scenes": { "scenea": { "camera": { "azimuth_deg": -120.0, "elevation_deg": 22.0, "zoom": 1.85, "pan_x": 0.05, "pan_y": -0.02 } } } }"#,
        )
        .unwrap();

        // Run 2 (ostim): ONLY SceneA should re-forge; SceneB stays cached!
        let eng2 = RuntimeEngine::start(make_cfg(MeshTheme::Ostim), make_assets(), None).unwrap();
        wait_done(&eng2);
        assert_eq!(eng2.stats().forged_now, 1, "Only updated SceneA should re-forge");
        assert_eq!(eng2.stats().cached_ready, 1, "Untouched SceneB must stay cached");
        eng2.shutdown();
        let a_bytes_v2 = fs::read(&a_dds_path).unwrap();
        assert_ne!(
            a_bytes_v1, a_bytes_v2,
            "SceneA DDS pixels must reflect the updated camera/zoom override"
        );

        // Run 3 (switch to neon): creates separate cache_neon.json & forges both in neon
        let eng3 = RuntimeEngine::start(make_cfg(MeshTheme::Neon), make_assets(), None).unwrap();
        wait_done(&eng3);
        assert_eq!(eng3.stats().forged_now, 2);
        assert_eq!(eng3.stats().cached_ready, 0);
        eng3.shutdown();
        assert!(tmp_root.join("SKSE/Plugins/OIconForge/cache_ostim.json").is_file());
        assert!(tmp_root.join("SKSE/Plugins/OIconForge/cache_neon.json").is_file());

        // Run 4 (switch BACK to ostim): instant full cache hit (0 forged, 2 cached!)
        let eng4 = RuntimeEngine::start(make_cfg(MeshTheme::Ostim), make_assets(), None).unwrap();
        wait_done(&eng4);
        assert_eq!(eng4.stats().forged_now, 0, "Switching back to ostim must hit cache_ostim.json");
        assert_eq!(eng4.stats().cached_ready, 2);
        eng4.shutdown();

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    #[ignore = "requires local Skyrim mod assets"]
    fn theme_redirection_for_hubs_symbols_options_and_mismatched_shipped_scenes() {
        let mods_root = Path::new(r"E:\Skyrim\mods\MO2 Development\mods");
        let skel_path = mods_root.join(
            r"XP32 Maximum Skeleton Special Extended\meshes\actors\character\character assets\skeleton.hkx",
        );
        let fb = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalebody_1.nif");
        let fh = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalehands_1.nif");
        let ff = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalefeet_1.nif");
        let fhead = mods_root.join(
            r"Expressive Facegen Morphs SE\meshes\actors\character\character assets\femalehead.nif",
        );
        let mb = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malebody_1.nif");
        let mh = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malehands_1.nif");
        let mf = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malefeet_1.nif");
        let sample_hkx_0 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_0.hkx",
        );
        let sample_hkx_1 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_1.hkx",
        );

        if ![&skel_path, &fb, &fh, &ff, &fhead, &mb, &mh, &mf, sample_hkx_0, sample_hkx_1]
            .iter()
            .all(|p| p.is_file())
        {
            return;
        }

        let tmp_root = std::env::temp_dir().join(format!(
            "oiconforge_theme_redir_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_root);
        let scenes_dir = tmp_root.join("SKSE/Plugins/OStim/scenes/LeitoPack");
        let anims_dir = tmp_root.join("meshes/actors/character/animations/LeitoPack");
        let icons = tmp_root.join("Interface/OStim/icons");
        fs::create_dir_all(&scenes_dir).unwrap();
        fs::create_dir_all(&anims_dir).unwrap();
        fs::create_dir_all(icons.join("OIconForge/ostim/LeitoPack")).unwrap();
        fs::create_dir_all(icons.join("OIconForge/hubs")).unwrap();
        fs::create_dir_all(icons.join("OIconForge/neon/hubs")).unwrap();
        fs::create_dir_all(icons.join("OIconForge/neon/OStim/symbols")).unwrap();
        fs::create_dir_all(icons.join("OIconForge/neon/OStim/clothes")).unwrap();
        fs::create_dir_all(icons.join("OIconForge/neon/OStim")).unwrap();

        fs::copy(sample_hkx_0, anims_dir.join("TestAnim_0.hkx")).unwrap();
        fs::copy(sample_hkx_1, anims_dir.join("TestAnim_1.hkx")).unwrap();

        // Shipped ostim scene icon (1 theme only) + default hub icon + neon themed hubs/symbols/clothes/logo
        fs::write(icons.join("OIconForge/ostim/LeitoPack/SceneLeito.dds"), vec![0x44u8; 256]).unwrap();
        fs::write(icons.join("OIconForge/hubs/anubs.dds"), vec![0x44u8; 256]).unwrap();
        fs::write(icons.join("OIconForge/neon/hubs/anubs.dds"), vec![0x44u8; 256]).unwrap();
        fs::write(icons.join("OIconForge/neon/OStim/symbols/return.dds"), vec![0x44u8; 256]).unwrap();
        fs::write(icons.join("OIconForge/neon/OStim/symbols/settings.dds"), vec![0x44u8; 256]).unwrap();
        fs::write(icons.join("OIconForge/neon/OStim/clothes/boots.dds"), vec![0x44u8; 256]).unwrap();
        fs::write(icons.join("OIconForge/neon/OStim/anub_pack.dds"), vec![0x44u8; 256]).unwrap();

        fs::write(
            scenes_dir.join("TestHub.json"),
            r#"{ "name": "Hub", "noRandomSelection": true, "tags": ["idle"], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();
        fs::write(
            scenes_dir.join("SceneLeito.json"),
            r#"{ "name": "Leito", "navigations": [{"origin": "TestHub", "icon": "OIconForge/ostim/LeitoPack/SceneLeito"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        let make_assets = || OwnedAssetBundle {
            skeleton_hkx: fs::read(&skel_path).unwrap(),
            female_body_nif: fs::read(&fb).unwrap(),
            female_hands_nif: fs::read(&fh).unwrap(),
            female_feet_nif: fs::read(&ff).unwrap(),
            female_head_nif: fs::read(&fhead).unwrap(),
            male_body_nif: fs::read(&mb).unwrap(),
            male_hands_nif: fs::read(&mh).unwrap(),
            male_feet_nif: fs::read(&mf).unwrap(),
            male_head_nif: fs::read(&fhead).unwrap(),
            male_schlong_nif: None,
            game_anios: Vec::new(),
        };

        let make_cfg = |theme: MeshTheme| RuntimeConfig {
            data_dir: tmp_root.clone(),
            theme,
            icon_size: 128,
            worker_threads: 2,
            forge_all_scenes: false,
            replace_stage_symbols_with_poses: false,
            include_furniture: false,
            include_anim_objects: false,
            include_schlong: false,
            ..RuntimeConfig::default()
        };

        // 1) Active theme = ostim -> SceneLeito's shipped ostim icon matches, so skip forging!
        let eng_ostim = RuntimeEngine::start(make_cfg(MeshTheme::Ostim), make_assets(), None).unwrap();
        let dl1 = Instant::now() + std::time::Duration::from_secs(15);
        while !eng_ostim.stats().all_finished {
            assert!(Instant::now() < dl1);
            thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(eng_ostim.stats().skipped_shipped_oiconforge, 1);
        assert_eq!(eng_ostim.stats().forged_now, 0);
        assert_eq!(
            eng_ostim.resolve_icon("SceneLeito", "OStim/icons/OIconForge/ostim/LeitoPack/SceneLeito.dds"),
            None
        );
        eng_ostim.shutdown();

        // 2) Active theme = neon -> SceneLeito has ONLY ostim shipped, so forge neon + redirect hubs/symbols/options!
        let eng_neon = RuntimeEngine::start(make_cfg(MeshTheme::Neon), make_assets(), None).unwrap();
        let dl2 = Instant::now() + std::time::Duration::from_secs(30);
        while !eng_neon.stats().all_finished {
            assert!(Instant::now() < dl2);
            thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(eng_neon.stats().forged_now, 1, "Mismatched shipped ostim scene must forge in neon");
        assert_eq!(
            eng_neon.resolve_icon("SceneLeito", "OStim/icons/OIconForge/ostim/LeitoPack/SceneLeito.dds"),
            Some("OStim/icons/OIconForge/Auto/neon/SceneLeito.dds".to_string())
        );
        // Hub icon (`OIconForge/hubs/anubs`) redirects to `OIconForge/neon/hubs/anubs.dds`
        assert_eq!(
            eng_neon.resolve_icon("TestHub", "OStim/icons/OIconForge/hubs/anubs.dds"),
            Some("OStim/icons/OIconForge/neon/hubs/anubs.dds".to_string())
        );
        // OStim symbol (`OStim/symbols/return`) redirects to `OIconForge/neon/OStim/symbols/return.dds`
        assert_eq!(
            eng_neon.resolve_icon("TestHub", "OStim/icons/OStim/symbols/return.dds"),
            Some("OStim/icons/OIconForge/neon/OStim/symbols/return.dds".to_string())
        );
        // Pack logo (`OStim/anub_pack`) redirects to `OIconForge/neon/OStim/anub_pack.dds`
        assert_eq!(
            eng_neon.resolve_icon("TestHub", "OStim/icons/OStim/anub_pack.dds"),
            Some("OStim/icons/OIconForge/neon/OStim/anub_pack.dds".to_string())
        );
        // Options menu static icon (`OStim/symbols/settings`) & clothes icon (`OStim/clothes/boots`) redirect to neon
        assert_eq!(
            eng_neon.resolve_static_icon("OStim/icons/OStim/symbols/settings.dds"),
            Some("OStim/icons/OIconForge/neon/OStim/symbols/settings.dds".to_string())
        );
        assert_eq!(
            eng_neon.resolve_icon("TestHub", "OStim/icons/OStim/clothes/boots.dds"),
            Some("OStim/icons/OIconForge/neon/OStim/clothes/boots.dds".to_string())
        );
        eng_neon.shutdown();

        // 3) ThemeOStimSymbols = false -> hubs & pack logos still redirect, but OStim core UI icons stay stock!
        let mut cfg_no_sym = make_cfg(MeshTheme::Neon);
        cfg_no_sym.theme_ostim_symbols = false;
        let eng_no_sym = RuntimeEngine::start(cfg_no_sym, make_assets(), None).unwrap();
        let dl3 = Instant::now() + std::time::Duration::from_secs(15);
        while !eng_no_sym.stats().all_finished {
            assert!(Instant::now() < dl3);
            thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(
            eng_no_sym.resolve_icon("TestHub", "OStim/icons/OStim/symbols/return.dds"),
            None,
            "ThemeOStimSymbols=false must leave OStim/symbols/* untouched"
        );
        assert_eq!(
            eng_no_sym.resolve_icon("TestHub", "OStim/icons/OStim/clothes/boots.dds"),
            None,
            "ThemeOStimSymbols=false must leave OStim/clothes/* untouched"
        );
        assert_eq!(
            eng_no_sym.resolve_static_icon("OStim/icons/OStim/symbols/settings.dds"),
            None
        );
        assert_eq!(
            eng_no_sym.resolve_icon("TestHub", "OStim/icons/OStim/anub_pack.dds"),
            Some("OStim/icons/OIconForge/neon/OStim/anub_pack.dds".to_string()),
            "Pack logos (OStim/*_pack) must still redirect even when ThemeOStimSymbols=false"
        );
        assert_eq!(
            eng_no_sym.resolve_icon("TestHub", "OStim/icons/OIconForge/hubs/anubs.dds"),
            Some("OStim/icons/OIconForge/neon/hubs/anubs.dds".to_string()),
            "Hub icons must still redirect even when ThemeOStimSymbols=false"
        );
        eng_no_sym.shutdown();

        // 4) ReplaceStageSymbolsWithPoses = true -> Next/Back/Climax stage arrows forge & resolve to pose icons,
        //    while Return / hub-exit arrows stay symbols!
        fs::write(
            scenes_dir.join("SceneStage2.json"),
            r#"{ "name": "Stage 2", "navigations": [{"origin": "SceneLeito", "icon": "OStim/symbols/next", "description": "Next"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();
        let mut cfg_stage = make_cfg(MeshTheme::Neon);
        cfg_stage.replace_stage_symbols_with_poses = true;
        let eng_stage = RuntimeEngine::start(cfg_stage, make_assets(), None).unwrap();
        let dl4 = Instant::now() + std::time::Duration::from_secs(30);
        while !eng_stage.stats().all_finished {
            assert!(Instant::now() < dl4);
            thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(
            eng_stage.resolve_icon("SceneStage2", "OStim/icons/OStim/symbols/next.dds"),
            Some("OStim/icons/OIconForge/Auto/neon/SceneStage2.dds".to_string()),
            "ReplaceStageSymbolsWithPoses=true must replace Next arrow with forged pose icon"
        );
        assert_eq!(
            eng_stage.resolve_icon("SceneStage2", "OStim/icons/OStim/symbols/climax.dds"),
            Some("OStim/icons/OIconForge/Auto/neon/SceneStage2.dds".to_string()),
            "ReplaceStageSymbolsWithPoses=true must replace Climax symbol with forged pose icon"
        );
        // Return symbol must NEVER become a pose icon (stays themed return symbol)
        assert_eq!(
            eng_stage.resolve_icon("SceneStage2", "OStim/icons/OStim/symbols/return.dds"),
            Some("OStim/icons/OIconForge/neon/OStim/symbols/return.dds".to_string()),
            "Return button must remain a return symbol even when ReplaceStageSymbolsWithPoses=true"
        );
        // Next arrow targeting a hub must stay a symbol (never replaced with a pose)
        assert_eq!(
            eng_stage.resolve_icon("TestHub", "OStim/icons/OStim/symbols/next.dds"),
            None
        );
        eng_stage.shutdown();

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn schlong_only_on_interaction_loads_ostim_actions_and_gates_rendering() {
        let tmp_root = std::env::temp_dir().join(format!(
            "oiconforge_schlong_gate_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_root);
        let actions_dir = tmp_root.join("SKSE/Plugins/OStim/actions");
        fs::create_dir_all(&actions_dir).unwrap();

        fs::write(
            actions_dir.join("kissing.json"),
            r#"{ "actor": { "requirements": ["mouth"] }, "target": { "requirements": ["mouth"] } }"#,
        )
        .unwrap();
        fs::write(
            actions_dir.join("deepthroating.json"),
            r#"{ "aliases": ["deepthroat"], "actor": { "requirements": ["mouth"] }, "target": { "requirements": ["penis"] } }"#,
        )
        .unwrap();
        fs::write(
            actions_dir.join("gropingtesticles.json"),
            r#"{ "aliases": ["gropingballs"], "actor": { "requirements": ["hand"] }, "target": { "requirements": ["testicles"] } }"#,
        )
        .unwrap();
        fs::write(
            actions_dir.join("cunnilingus.json"),
            r#"{ "actor": { "requirements": ["mouth"] }, "target": { "requirements": ["vagina"] } }"#,
        )
        .unwrap();

        let loaded = load_schlong_interaction_actions(&tmp_root, &None);
        assert!(loaded.contains("deepthroating"));
        assert!(loaded.contains("deepthroat"));
        assert!(loaded.contains("gropingtesticles"));
        assert!(loaded.contains("gropingballs"));
        assert!(!loaded.contains("kissing"));
        assert!(!loaded.contains("cunnilingus"));

        // End-to-end render check if local Skyrim + TNG schlong NIF are present
        let mods_root = Path::new(r"E:\Skyrim\mods\MO2 Development\mods");
        let skel_path = mods_root.join(
            r"XP32 Maximum Skeleton Special Extended\meshes\actors\character\character assets\skeleton.hkx",
        );
        let fb = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalebody_1.nif");
        let fh = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalehands_1.nif");
        let ff = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalefeet_1.nif");
        let fhead = mods_root.join(
            r"Expressive Facegen Morphs SE\meshes\actors\character\character assets\femalehead.nif",
        );
        let mb = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malebody_1.nif");
        let mh = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malehands_1.nif");
        let mf = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malefeet_1.nif");
        let schlong_path = Path::new(
            r"D:\Modlists\SEF\mods\The New Gentleman\meshes\actors\character\character assets\TNG\r_genitals_1.nif",
        );
        let sample_hkx_0 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_0.hkx",
        );
        let sample_hkx_1 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_1.hkx",
        );

        if [&skel_path, &fb, &fh, &ff, &fhead, &mb, &mh, &mf, schlong_path, sample_hkx_0, sample_hkx_1]
            .iter()
            .all(|p| p.is_file())
        {
            let scenes_dir = tmp_root.join("SKSE/Plugins/OStim/scenes/TestPack");
            let anims_dir = tmp_root.join("meshes/actors/character/animations/TestPack");
            fs::create_dir_all(&scenes_dir).unwrap();
            fs::create_dir_all(&anims_dir).unwrap();
            fs::copy(sample_hkx_0, anims_dir.join("TestAnim_0.hkx")).unwrap();
            fs::copy(sample_hkx_1, anims_dir.join("TestAnim_1.hkx")).unwrap();

            fs::write(
                scenes_dir.join("TestHub.json"),
                r#"{ "name": "Hub", "noRandomSelection": true, "tags": ["idle"], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
            )
            .unwrap();
            fs::write(
                scenes_dir.join("SceneKiss.json"),
                r#"{ "name": "Kiss", "navigations": [{"origin": "TestHub", "icon": "OStim/sensual/kissing_mf"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}], "actions": [{"type": "kissing"}] }"#,
            )
            .unwrap();
            fs::write(
                scenes_dir.join("ScenePenis.json"),
                r#"{ "name": "Penis", "navigations": [{"origin": "TestHub", "icon": "OStim/sexual/blowjob_mf"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}], "actions": [{"type": "deepthroat"}] }"#,
            )
            .unwrap();
            fs::write(
                scenes_dir.join("SceneTeaseBend.json"),
                r#"{ "name": "TeaseBend", "navigations": [{"origin": "TestHub", "icon": "OStim/sexual/blowjob_mf"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}], "actions": [{"type": "kissing"}] }"#,
            )
            .unwrap();
            fs::write(
                scenes_dir.join("SceneTeaseBendHidden.json"),
                r#"{ "name": "TeaseBendHidden", "navigations": [{"origin": "TestHub", "icon": "OStim/sexual/blowjob_mf"}], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}], "actions": [{"type": "kissing"}] }"#,
            )
            .unwrap();

            let overrides_dir = tmp_root.join("SKSE/Plugins/OIconForge/overrides");
            fs::create_dir_all(&overrides_dir).unwrap();
            fs::write(
                overrides_dir.join("test_bends.json"),
                r#"{ "scenes": { "sceneteasebend": { "actor_sos_bends": { "0": 2 } }, "sceneteasebendhidden": { "actor_sos_bends": { "0": 2 }, "show_schlong": false } } }"#,
            )
            .unwrap();

            let make_assets = || OwnedAssetBundle {
                skeleton_hkx: fs::read(&skel_path).unwrap(),
                female_body_nif: fs::read(&fb).unwrap(),
                female_hands_nif: fs::read(&fh).unwrap(),
                female_feet_nif: fs::read(&ff).unwrap(),
                female_head_nif: fs::read(&fhead).unwrap(),
                male_body_nif: fs::read(&mb).unwrap(),
                male_hands_nif: fs::read(&mh).unwrap(),
                male_feet_nif: fs::read(&mf).unwrap(),
                male_head_nif: fs::read(&fhead).unwrap(),
                male_schlong_nif: Some(fs::read(schlong_path).unwrap()),
                game_anios: Vec::new(),
            };

            // 1) Forge with IncludeSchlong = true, SchlongOnlyOnInteraction = true
            let cfg_gated = RuntimeConfig {
                data_dir: tmp_root.clone(),
                theme: MeshTheme::Ostim,
                icon_size: 128,
                worker_threads: 2,
                include_schlong: true,
                schlong_only_on_interaction: true,
                include_furniture: false,
                include_anim_objects: false,
                include_activity_badge: false,
                include_intent_badge: false,
                ..RuntimeConfig::default()
            };
            let eng1 = RuntimeEngine::start(cfg_gated.clone(), make_assets(), None).unwrap();
            let dl1 = Instant::now() + std::time::Duration::from_secs(30);
            while !eng1.stats().all_finished {
                assert!(Instant::now() < dl1);
                thread::sleep(std::time::Duration::from_millis(20));
            }
            eng1.shutdown();
            let kiss_gated = fs::read(tmp_root.join("Interface/OStim/icons/OIconForge/Auto/ostim/SceneKiss.dds")).unwrap();
            let penis_gated = fs::read(tmp_root.join("Interface/OStim/icons/OIconForge/Auto/ostim/ScenePenis.dds")).unwrap();
            let tease_bend_gated = fs::read(tmp_root.join("Interface/OStim/icons/OIconForge/Auto/ostim/SceneTeaseBend.dds")).unwrap();
            let tease_bend_hidden_gated = fs::read(tmp_root.join("Interface/OStim/icons/OIconForge/Auto/ostim/SceneTeaseBendHidden.dds")).unwrap();

            // 2) Forge with IncludeSchlong = false (baseline capped male silhouette)
            let mut cfg_off = cfg_gated;
            cfg_off.include_schlong = false;
            let eng2 = RuntimeEngine::start(cfg_off, make_assets(), None).unwrap();
            let dl2 = Instant::now() + std::time::Duration::from_secs(30);
            while !eng2.stats().all_finished {
                assert!(Instant::now() < dl2);
                thread::sleep(std::time::Duration::from_millis(20));
            }
            eng2.shutdown();
            let kiss_no_schlong = fs::read(tmp_root.join("Interface/OStim/icons/OIconForge/Auto/ostim/SceneKiss.dds")).unwrap();
            let penis_no_schlong = fs::read(tmp_root.join("Interface/OStim/icons/OIconForge/Auto/ostim/ScenePenis.dds")).unwrap();
            let tease_bend_no_schlong = fs::read(tmp_root.join("Interface/OStim/icons/OIconForge/Auto/ostim/SceneTeaseBend.dds")).unwrap();

            assert_eq!(
                kiss_gated, kiss_no_schlong,
                "Kissing scene must hide schlong when SchlongOnlyOnInteraction=true"
            );
            assert_ne!(
                penis_gated, penis_no_schlong,
                "Penis-interaction scene (via 'deepthroat' alias) must render schlong"
            );
            assert_ne!(
                tease_bend_gated, tease_bend_no_schlong,
                "Explicit actor_sos_bends override must render schlong even when SchlongOnlyOnInteraction=true"
            );
            assert_eq!(
                tease_bend_hidden_gated, tease_bend_no_schlong,
                "Explicit show_schlong=false must still hide schlong even when actor_sos_bends is set"
            );
        }

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    #[ignore = "requires local Skyrim mod assets"]
    fn self_loop_transitions_forge_self_while_normal_transitions_resolve_to_goal() {
        let mods_root = Path::new(r"E:\Skyrim\mods\MO2 Development\mods");
        let skel_path = mods_root.join(
            r"XP32 Maximum Skeleton Special Extended\meshes\actors\character\character assets\skeleton.hkx",
        );
        let fb = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalebody_1.nif");
        let fh = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalehands_1.nif");
        let ff = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalefeet_1.nif");
        let fhead = mods_root.join(
            r"Expressive Facegen Morphs SE\meshes\actors\character\character assets\femalehead.nif",
        );
        let mb = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malebody_1.nif");
        let mh = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malehands_1.nif");
        let mf = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malefeet_1.nif");
        let sample_hkx_0 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_0.hkx",
        );
        let sample_hkx_1 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_1.hkx",
        );

        if ![&skel_path, &fb, &fh, &ff, &fhead, &mb, &mh, &mf, sample_hkx_0, sample_hkx_1]
            .iter()
            .all(|p| p.is_file())
        {
            return;
        }

        let tmp_root = std::env::temp_dir().join(format!(
            "oiconforge_self_loop_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_root);
        let scenes_dir = tmp_root.join("SKSE/Plugins/OStim/scenes/TestPack");
        let anims_dir = tmp_root.join("meshes/actors/character/animations/TestPack");
        fs::create_dir_all(&scenes_dir).unwrap();
        fs::create_dir_all(&anims_dir).unwrap();
        fs::copy(sample_hkx_0, anims_dir.join("TestAnim_0.hkx")).unwrap();
        fs::copy(sample_hkx_1, anims_dir.join("TestAnim_1.hkx")).unwrap();

        // Hub
        fs::write(
            scenes_dir.join("TestHub.json"),
            r#"{ "name": "Hub", "noRandomSelection": true, "tags": ["idle"], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();
        // Normal transition: TestHub -> TransToGoal -> SceneGoal
        fs::write(
            scenes_dir.join("TransToGoal.json"),
            r#"{ "name": "Trans", "origin": "TestHub", "destination": "SceneGoal", "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();
        fs::write(
            scenes_dir.join("SceneGoal.json"),
            r#"{ "name": "Goal", "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();
        // Self-loop one-shot pose action: TestHub -> ActionKiss -> TestHub
        fs::write(
            scenes_dir.join("ActionKiss.json"),
            r#"{ "name": "Kiss", "origin": "TestHub", "destination": "TestHub", "icon": "OARE/Standing_apart/ActionMaleKiss", "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();
        // Self-loop clothing undress action: TestHub -> ActionUndressTop -> TestHub (must keep clothing icon!)
        fs::write(
            scenes_dir.join("ActionUndressTop.json"),
            r#"{ "name": "Undress", "origin": "TestHub", "destination": "TestHub", "icon": "OStim/clothes/bra", "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();
        // Self-loop climax one-shot: SceneGoal -> ClimaxLoop -> SceneGoal
        fs::write(
            scenes_dir.join("ClimaxLoop.json"),
            r#"{ "name": "Climax", "origin": "SceneGoal", "destination": "SceneGoal", "icon": "OStim/symbols/climax", "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        let make_assets = || OwnedAssetBundle {
            skeleton_hkx: fs::read(&skel_path).unwrap(),
            female_body_nif: fs::read(&fb).unwrap(),
            female_hands_nif: fs::read(&fh).unwrap(),
            female_feet_nif: fs::read(&ff).unwrap(),
            female_head_nif: fs::read(&fhead).unwrap(),
            male_body_nif: fs::read(&mb).unwrap(),
            male_hands_nif: fs::read(&mh).unwrap(),
            male_feet_nif: fs::read(&mf).unwrap(),
            male_head_nif: fs::read(&fhead).unwrap(),
            male_schlong_nif: None,
            game_anios: Vec::new(),
        };

        // 1) Default (ReplaceStageSymbolsWithPoses = false):
        //    forges SceneGoal + ActionKiss ONLY (skips TransToGoal, ActionUndressTop, ClimaxLoop)
        let cfg1 = RuntimeConfig {
            data_dir: tmp_root.clone(),
            theme: MeshTheme::Ostim,
            icon_size: 128,
            worker_threads: 2,
            forge_all_scenes: false,
            replace_stage_symbols_with_poses: false,
            include_furniture: false,
            include_anim_objects: false,
            include_schlong: false,
            ..RuntimeConfig::default()
        };
        let eng1 = RuntimeEngine::start(cfg1.clone(), make_assets(), None).unwrap();
        let dl1 = Instant::now() + std::time::Duration::from_secs(30);
        while !eng1.stats().all_finished {
            assert!(Instant::now() < dl1);
            thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(eng1.stats().forged_now, 2, "Should forge SceneGoal + ActionKiss");
        // Normal transition resolves to SceneGoal
        assert_eq!(
            eng1.resolve_icon("TransToGoal", "OStim/icons/OStim/symbols/placeholder.dds"),
            Some("OStim/icons/OIconForge/Auto/ostim/SceneGoal.dds".to_string())
        );
        // Self-loop kiss resolves to ActionKiss itself
        assert_eq!(
            eng1.resolve_icon("ActionKiss", "OStim/icons/OARE/Standing_apart/ActionMaleKiss.dds"),
            Some("OStim/icons/OIconForge/Auto/ostim/ActionKiss.dds".to_string())
        );
        // Clothing undress stays untouched
        assert_eq!(
            eng1.resolve_icon("ActionUndressTop", "OStim/icons/OStim/clothes/bra.dds"),
            None
        );
        // Climax keeps symbol when ReplaceStageSymbolsWithPoses=false
        assert_eq!(
            eng1.resolve_icon("ClimaxLoop", "OStim/icons/OStim/symbols/climax.dds"),
            None
        );
        assert!(!tmp_root
            .join("Interface/OStim/icons/OIconForge/Auto/ostim/TransToGoal.dds")
            .exists());
        eng1.shutdown();

        // 2) With ReplaceStageSymbolsWithPoses = true: ClimaxLoop ALSO forges itself!
        let mut cfg2 = cfg1;
        cfg2.replace_stage_symbols_with_poses = true;
        let eng2 = RuntimeEngine::start(cfg2, make_assets(), None).unwrap();
        let dl2 = Instant::now() + std::time::Duration::from_secs(30);
        while !eng2.stats().all_finished {
            assert!(Instant::now() < dl2);
            thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(eng2.stats().cached_ready, 2);
        assert_eq!(eng2.stats().forged_now, 1, "ClimaxLoop should forge when ReplaceStageSymbolsWithPoses=true");
        assert_eq!(
            eng2.resolve_icon("ClimaxLoop", "OStim/icons/OStim/symbols/climax.dds"),
            Some("OStim/icons/OIconForge/Auto/ostim/ClimaxLoop.dds".to_string())
        );
        eng2.shutdown();

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    #[ignore = "requires local Skyrim mod assets"]
    fn pack_entry_hub_icons_and_hub_suffix_scenes_are_preserved() {
        let mods_root = Path::new(r"E:\Skyrim\mods\MO2 Development\mods");
        let skel_path = mods_root.join(
            r"XP32 Maximum Skeleton Special Extended\meshes\actors\character\character assets\skeleton.hkx",
        );
        let fb = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalebody_1.nif");
        let fh = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalehands_1.nif");
        let ff = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalefeet_1.nif");
        let fhead = mods_root.join(
            r"Expressive Facegen Morphs SE\meshes\actors\character\character assets\femalehead.nif",
        );
        let mb = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malebody_1.nif");
        let mh = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malehands_1.nif");
        let mf = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malefeet_1.nif");
        let sample_hkx_0 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_0.hkx",
        );
        let sample_hkx_1 = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Anubs\Anubs Deployed\meshes\actors\character\Animations\AnubsDom\AnubsRune\AnubsRune_5_1.hkx",
        );

        if ![&skel_path, &fb, &fh, &ff, &fhead, &mb, &mh, &mf, sample_hkx_0, sample_hkx_1]
            .iter()
            .all(|p| p.is_file())
        {
            return;
        }

        let tmp_root = std::env::temp_dir().join(format!(
            "oiconforge_pack_hub_guard_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_root);
        let scenes_dir = tmp_root.join("SKSE/Plugins/OStim/scenes/TestPack");
        let anims_dir = tmp_root.join("meshes/actors/character/animations/TestPack");
        fs::create_dir_all(&scenes_dir).unwrap();
        fs::create_dir_all(&anims_dir).unwrap();
        fs::copy(sample_hkx_0, anims_dir.join("TestAnim_0.hkx")).unwrap();
        fs::copy(sample_hkx_1, anims_dir.join("TestAnim_1.hkx")).unwrap();

        // Stock OStim root idle (noRandomSelection omitted/false, just like real OStim2PStandingApartMF)
        fs::write(
            scenes_dir.join("OStim2PStandingApartMF.json"),
            r#"{ "name": "Standing", "modpack": "OStim", "tags": ["idle", "intro"], "speeds": [{"animation": "TestAnim"}], "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}] }"#,
        )
        .unwrap();

        // Dual-purpose pack entry idle (exact OARE_Standing pattern: noRandomSelection=false, tags=["oare","idle"])
        fs::write(
            scenes_dir.join("OARE_Standing.json"),
            r#"{
                "name": "Standing",
                "modPack": "Open Animations Romance and Erotica",
                "noRandomSelection": false,
                "tags": ["oare", "idle"],
                "navigations": [
                    { "origin": "OStim2PStandingApartMF", "description": "Access Open Animations RE...", "icon": "OARE/oare" },
                    { "destination": "OStim2PStandingApartMF", "description": "Return (male and female idle).", "icon": "OARE/oare_returnMF" }
                ],
                "speeds": [{"animation": "TestAnim"}],
                "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}]
            }"#,
        )
        .unwrap();

        // Second OARE idle that also navigates internally to OARE_Standing ("Stand up.")
        fs::write(
            scenes_dir.join("OARE_Sitting.json"),
            r#"{
                "name": "Sitting",
                "modPack": "Open Animations Romance and Erotica",
                "noRandomSelection": false,
                "tags": ["oare", "idle"],
                "navigations": [
                    { "origin": "OStim2PSittingMF", "description": "Access Open Animations RE...", "icon": "OARE/oare" },
                    { "destination": "OARE_Standing", "description": "Stand up.", "icon": "OARE/Standing_apart/Standing" }
                ],
                "speeds": [{"animation": "TestAnim"}],
                "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}]
            }"#,
        )
        .unwrap();

        // Dedicated *Hub scene with noRandomSelection=false (exact Sanguine_Hub pattern)
        fs::write(
            scenes_dir.join("Sanguine_Hub.json"),
            r#"{
                "name": "Sanguine Hub",
                "noRandomSelection": false,
                "tags": ["standing", "idle"],
                "navigations": [
                    { "origin": "OStim2PStandingApartMF", "description": "Access Sanguine Seduction", "icon": "SP/Sanguine" }
                ],
                "speeds": [{"animation": "TestAnim"}],
                "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}]
            }"#,
        )
        .unwrap();

        // Real non-hub pose reached from stock OStim with a stock OStim pose icon (must STILL forge!)
        fs::write(
            scenes_dir.join("MNBVHoldingHands.json"),
            r#"{
                "name": "Hold hands",
                "noRandomSelection": false,
                "tags": ["idle"],
                "navigations": [
                    { "origin": "OStim2PStandingApartMF", "description": "Hold hands", "icon": "OStim/detail/holdinghand_ff" }
                ],
                "speeds": [{"animation": "TestAnim"}],
                "actors": [{"intendedSex": "male"}, {"intendedSex": "female"}]
            }"#,
        )
        .unwrap();

        let make_assets = || OwnedAssetBundle {
            skeleton_hkx: fs::read(&skel_path).unwrap(),
            female_body_nif: fs::read(&fb).unwrap(),
            female_hands_nif: fs::read(&fh).unwrap(),
            female_feet_nif: fs::read(&ff).unwrap(),
            female_head_nif: fs::read(&fhead).unwrap(),
            male_body_nif: fs::read(&mb).unwrap(),
            male_hands_nif: fs::read(&mh).unwrap(),
            male_feet_nif: fs::read(&mf).unwrap(),
            male_head_nif: fs::read(&fhead).unwrap(),
            male_schlong_nif: None,
            game_anios: Vec::new(),
        };

        let cfg = RuntimeConfig {
            data_dir: tmp_root.clone(),
            theme: MeshTheme::Ostim,
            icon_size: 128,
            worker_threads: 2,
            forge_all_scenes: true,
            skip_hubs: true,
            include_furniture: false,
            include_anim_objects: false,
            include_schlong: false,
            ..RuntimeConfig::default()
        };

        let eng = RuntimeEngine::start(cfg, make_assets(), None).unwrap();
        let dl = Instant::now() + std::time::Duration::from_secs(30);
        while !eng.stats().all_finished {
            assert!(Instant::now() < dl);
            thread::sleep(std::time::Duration::from_millis(20));
        }

        // 1) Entry from OStim hub using OARE/oare MUST preserve OARE logo
        assert_eq!(
            eng.resolve_icon("OARE_Standing", "OStim/icons/OARE/oare.dds"),
            None,
            "OARE/oare pack hub logo must NOT be replaced by forged OARE_Standing pose"
        );
        assert_eq!(
            eng.resolve_icon("OARE_Sitting", "OStim/icons/OARE/oare.dds"),
            None,
            "OARE/oare pack hub logo on OARE_Sitting must NOT be replaced"
        );
        // 2) Internal pose transition OARE_Sitting -> OARE_Standing ("Stand up.") STILL gets forged pose!
        assert_eq!(
            eng.resolve_icon("OARE_Standing", "OStim/icons/OARE/Standing_apart/Standing.dds"),
            Some("OStim/icons/OIconForge/Auto/ostim/OARE_Standing.dds".to_string()),
            "Internal pose nav to OARE_Standing must still receive forged pose icon"
        );
        // 3) Gendered return symbol (OARE/oare_returnMF) targeting stock OStim root stays untouched
        assert_eq!(
            eng.resolve_icon("OStim2PStandingApartMF", "OStim/icons/OARE/oare_returnMF.dds"),
            None,
            "OARE gendered return symbol must NOT be replaced"
        );
        // 4) *Hub scene (Sanguine_Hub) is skipped completely as is_hub=true
        assert_eq!(
            eng.resolve_icon("Sanguine_Hub", "OStim/icons/SP/Sanguine.dds"),
            None,
            "Sanguine_Hub must preserve its pack logo"
        );
        assert!(
            !tmp_root
                .join("Interface/OStim/icons/OIconForge/Auto/ostim/Sanguine_Hub.dds")
                .exists(),
            "Sanguine_Hub must be skipped and never forged"
        );
        // 5) Real idle pose from OStim using stock OStim pose icon (MNBVHoldingHands) STILL forges & resolves!
        assert_eq!(
            eng.resolve_icon("MNBVHoldingHands", "OStim/icons/OStim/detail/holdinghand_ff.dds"),
            Some("OStim/icons/OIconForge/Auto/ostim/MNBVHoldingHands.dds".to_string()),
            "Normal idle pose from OStim hub using stock OStim pose icon must still forge"
        );

        eng.shutdown();
        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn custom_style_loads_from_styles_folder_affects_fingerprint_and_wins_shipped_lookup() {
        let tmp_root = std::env::temp_dir().join(format!(
            "oiconforge_test_custom_style_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_root);
        let styles_dir = tmp_root.join("SKSE/Plugins/OIconForge/styles");
        fs::create_dir_all(&styles_dir).unwrap();

        let style_json = r##"{
            "id": "cyber-rose",
            "name": "Cyber Rose",
            "mode": "LuminousTubes",
            "bg_top": "#070911",
            "bg_bottom": "#151226",
            "border_color": "#ff4da6",
            "male_primary": "#58e6ff",
            "male_secondary": "#1d7bff",
            "female_primary": "#ff88cc",
            "female_secondary": "#d9267a",
            "prop_color": "#ffdd88",
            "furniture_color": "#6b6680",
            "outline_color": "#05060a",
            "outline_width": 1.1,
            "outline_strength": 0.92,
            "shading_strength": 0.4,
            "glow_strength": 1.1,
            "light_bg": false
        }"##;
        let style_path = styles_dir.join("cyber-rose.json");
        fs::write(&style_path, style_json).unwrap();

        let mut cfg = RuntimeConfig {
            data_dir: tmp_root.clone(),
            ..Default::default()
        };
        let default_fp = cfg.fingerprint();
        cfg.apply_theme_setting("cyber-rose", &None);
        assert_eq!(cfg.active_theme_slug(), "cyber-rose");
        assert!(cfg.custom_style.is_some());
        assert_eq!(cfg.custom_style.as_ref().unwrap().name, "Cyber Rose");
        let fp1 = cfg.fingerprint();
        assert_ne!(fp1, default_fp);

        // Editing the style JSON changes the fingerprint so Auto/cyber-rose cache invalidates
        let modified_json = style_json.replace("#ff88cc", "#ffe066");
        fs::write(&style_path, modified_json).unwrap();
        cfg.apply_theme_setting("cyber-rose", &None);
        assert_ne!(cfg.fingerprint(), fp1);

        // Pre-forged Studio icons under OIconForge/cyber-rose/... must beat pack-shipped OIconForge/ostim/...
        let ostim_icon = tmp_root.join("Interface/OStim/icons/OIconForge/ostim/Anubs/Pack/TestScene.dds");
        let custom_icon = tmp_root.join("Interface/OStim/icons/OIconForge/cyber-rose/Anubs/Nested/Sub/TestScene.dds");
        fs::create_dir_all(ostim_icon.parent().unwrap()).unwrap();
        fs::create_dir_all(custom_icon.parent().unwrap()).unwrap();
        let dummy_dds = vec![b'D'; 256];
        fs::write(&ostim_icon, &dummy_dds).unwrap();
        fs::write(&custom_icon, &dummy_dds).unwrap();

        let vfs = DataVfs::build(&tmp_root, cfg.active_theme_slug(), &None);
        let hit = vfs.find_shipped_oiconforge_for_scene("testscene", cfg.active_theme_slug());
        assert_eq!(
            hit.as_deref(),
            Some("OStim/icons/OIconForge/cyber-rose/Anubs/Nested/Sub/TestScene.dds")
        );

        // If custom style JSON is missing, Theme = my-pack still picks OIconForge/my-pack/... over ostim
        let missing_icon = tmp_root.join("Interface/OStim/icons/OIconForge/my-pack/Pack/TestScene.dds");
        fs::create_dir_all(missing_icon.parent().unwrap()).unwrap();
        fs::write(&missing_icon, &dummy_dds).unwrap();
        cfg.apply_theme_setting("my-pack", &None);
        assert_eq!(cfg.active_theme_slug(), "my-pack");
        assert!(cfg.custom_style.is_none());
        let vfs2 = DataVfs::build(&tmp_root, cfg.active_theme_slug(), &None);
        assert_eq!(
            vfs2.find_shipped_oiconforge_for_scene("testscene", cfg.active_theme_slug()).as_deref(),
            Some("OStim/icons/OIconForge/my-pack/Pack/TestScene.dds")
        );

        let _ = fs::remove_dir_all(&tmp_root);
    }
}
