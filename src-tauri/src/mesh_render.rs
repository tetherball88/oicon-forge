use crate::animobj::{pose_anim_object, AnimObjectMesh};
use crate::furniture::{pose_furniture_mesh, FurnitureMesh};
use crate::hkx::{QsTransform, Vec3};
use crate::nif::{skin_shape, BodyZone, CharacterMeshSet, GroinVariant, PosedMesh};
use crate::pose::{PosedActor, Sex};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MeshTheme {
    /// Official OStim Standalone style: soft periwinkle-blue & orchid-magenta satin silhouettes with crisp black outlines on dark gradient tile
    Ostim,
    /// Glowing electric mint-cyan & hot-pink neon glass tubes on deep dark charcoal
    Neon,
    /// Lore-friendly Skyrim/Nordic UI: burnished steel-silver & antique Imperial gold etched luminous contours on obsidian
    SkyrimGold,
    /// Untarnished UI minimalist monochrome: crisp alabaster white & cool slate-silver flat vector line art, zero glow
    MinimalWhite,
    /// Dear Diary / Skyrim manuscript: deep sepia & burgundy-crimson ink sketch on warm aged parchment
    Parchment,
    /// Tasteful muted 3D matte studio clay figures with subtle dark contour edges, zero neon
    Clay,
    /// Bright studio-shaded 3D debug view for inspecting exact mesh alignment
    Shaded,
}

impl MeshTheme {
    /// The 6 user-facing icon themes (excludes `Shaded` rough 3D preview mode).
    pub const ALL_ICON_THEMES: [MeshTheme; 6] = [
        MeshTheme::Ostim,
        MeshTheme::Neon,
        MeshTheme::SkyrimGold,
        MeshTheme::MinimalWhite,
        MeshTheme::Parchment,
        MeshTheme::Clay,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            MeshTheme::Ostim => "ostim",
            MeshTheme::Neon => "neon",
            MeshTheme::SkyrimGold => "skyrim-gold",
            MeshTheme::MinimalWhite => "minimal-white",
            MeshTheme::Parchment => "parchment",
            MeshTheme::Clay => "clay",
            MeshTheme::Shaded => "shaded",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            MeshTheme::Ostim => "OStim Classic",
            MeshTheme::Neon => "Neon",
            MeshTheme::SkyrimGold => "Skyrim Gold",
            MeshTheme::MinimalWhite => "Minimal White",
            MeshTheme::Parchment => "Parchment",
            MeshTheme::Clay => "Studio Clay",
            MeshTheme::Shaded => "3D Rough Shaded",
        }
    }

    #[inline]
    fn needs_normals(self) -> bool {
        let _ = self;
        true
    }
}

/// Rendering pipeline family for a user-defined custom icon drawing style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CustomStyleMode {
    /// Filled gradient silhouettes with optional 3D shading and crisp contour outlines (like OStim Classic / Studio Clay).
    SolidOutlined,
    /// Glowing luminous contour tubes with inner/outer bloom on a dark tile (like Neon / Skyrim Gold).
    LuminousTubes,
    /// Clean flat ink/vector contour lines on a solid or parchment-style background (like Minimal White / Parchment).
    VectorInk,
}

fn default_one_f32() -> f32 {
    1.0
}
fn default_outline_strength() -> f32 {
    0.92
}
fn default_shading_strength() -> f32 {
    0.45
}

/// User-defined custom icon drawing style persisted in `oiconforge_config.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomStyleSpec {
    /// URL/path-safe unique slug (e.g. `"cyber-gold"`), used as the icon subfolder name.
    pub id: String,
    /// Human-readable display name shown in the UI.
    pub name: String,
    pub mode: CustomStyleMode,
    /// Top (or outer vignette) background hex color (`#RRGGBB`).
    pub bg_top: String,
    /// Bottom (or center) background hex color (`#RRGGBB`).
    pub bg_bottom: String,
    /// Optional tile border hex color (`#RRGGBB`); `None` or empty disables the border.
    #[serde(default)]
    pub border_color: Option<String>,
    /// Primary male actor hex color (top fill / bright core / stroke).
    pub male_primary: String,
    /// Secondary male actor hex color (bottom fill / glow / rim).
    pub male_secondary: String,
    /// Primary female actor hex color (top fill / bright core / stroke).
    pub female_primary: String,
    /// Secondary female actor hex color (bottom fill / glow / rim).
    pub female_secondary: String,
    /// AnimObject prop hex color.
    pub prop_color: String,
    /// Furniture hex color.
    pub furniture_color: String,
    /// Outline / ink hex color (used by `SolidOutlined`).
    pub outline_color: String,
    /// Contour stroke thickness multiplier (`0.4..=2.0`, default `1.0`).
    #[serde(default = "default_one_f32")]
    pub outline_width: f32,
    /// Outline opacity (`0.0..=1.0`, default `0.92`).
    #[serde(default = "default_outline_strength")]
    pub outline_strength: f32,
    /// 3D directional shading strength for `SolidOutlined` (`0.0` = flat 2D cel, `1.0` = full studio 3D).
    #[serde(default = "default_shading_strength")]
    pub shading_strength: f32,
    /// Glow/bloom intensity multiplier for `LuminousTubes` (`0.0..=1.5`, default `1.0`).
    #[serde(default = "default_one_f32")]
    pub glow_strength: f32,
    /// Whether the background is light (switches corner badges to dark-on-light parchment styling).
    #[serde(default)]
    pub light_bg: bool,
}

/// Sanitize a custom style ID into a safe lowercase path slug that never collides with built-in themes.
pub fn sanitize_custom_style_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        out = "custom-style".to_string();
    }
    let reserved = [
        "auto",
        "ostim",
        "neon",
        "skyrim-gold",
        "minimal-white",
        "parchment",
        "clay",
        "shaded",
    ];
    if reserved.contains(&out.as_str()) {
        out.push_str("-custom");
    }
    out
}

/// Parse `#RRGGBB` (or `RRGGBB`) into `[0.0..1.0; 3]` RGB, returning `None` if empty or invalid.
pub fn parse_hex_rgb_opt(hex: &str) -> Option<[f32; 3]> {
    let s = hex.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
}

/// Parse `#RRGGBB` (or `RRGGBB`) into linear-ish `[0.0..1.0; 3]` RGB.
pub fn parse_hex_rgb(hex: &str, fallback: [f32; 3]) -> [f32; 3] {
    parse_hex_rgb_opt(hex).unwrap_or(fallback)
}

/// Optional global sex-based and per-actor-index color overrides (e.g. from `OIconForge.ini [Actors]`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActorColorOverrides {
    pub male: Option<[f32; 3]>,
    pub female: Option<[f32; 3]>,
    pub per_actor: Vec<Option<[f32; 3]>>,
}

impl ActorColorOverrides {
    pub fn is_empty(&self) -> bool {
        self.male.is_none()
            && self.female.is_none()
            && self.per_actor.iter().all(|c| c.is_none())
    }
}

/// Gently rotate hue/brightness for 2nd/3rd/4th same-sex actors in multi-actor scenes so they remain distinct.
fn shift_rgb_for_rank(rgb: [f32; 3], rank: usize) -> [f32; 3] {
    if rank == 0 {
        return rgb;
    }
    let max_c = rgb[0].max(rgb[1]).max(rgb[2]);
    let min_c = rgb[0].min(rgb[1]).min(rgb[2]);
    let d = max_c - min_c;
    let l = (max_c + min_c) * 0.5;
    let mut h = if d < 1e-5 {
        0.0
    } else if (max_c - rgb[0]).abs() < 1e-5 {
        ((rgb[1] - rgb[2]) / d).rem_euclid(6.0) / 6.0
    } else if (max_c - rgb[1]).abs() < 1e-5 {
        ((rgb[2] - rgb[0]) / d + 2.0) / 6.0
    } else {
        ((rgb[0] - rgb[1]) / d + 4.0) / 6.0
    };
    let s = if d < 1e-5 {
        0.0
    } else {
        d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5)
    };
    const HUE_OFFSETS: [f32; 5] = [0.09, -0.09, 0.17, -0.17, 0.25];
    const LUM_OFFSETS: [f32; 5] = [0.05, -0.06, 0.08, -0.09, 0.0];
    let k = (rank - 1) % HUE_OFFSETS.len();
    h = (h + HUE_OFFSETS[k]).rem_euclid(1.0);
    let l2 = (l + LUM_OFFSETS[k]).clamp(0.12, 0.90);
    let c = (1.0 - (2.0 * l2 - 1.0).abs()) * s.clamp(0.0, 1.0);
    let hp = h * 6.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = if hp < 1.0 {
        (c, x, 0.0)
    } else if hp < 2.0 {
        (x, c, 0.0)
    } else if hp < 3.0 {
        (0.0, c, x)
    } else if hp < 4.0 {
        (0.0, x, c)
    } else if hp < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let m = l2 - c * 0.5;
    [
        (r1 + m).clamp(0.0, 1.0),
        (g1 + m).clamp(0.0, 1.0),
        (b1 + m).clamp(0.0, 1.0),
    ]
}

/// OStimNet encounter intent badge stamped into the top-left corner of generated icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IntentBadge {
    Romantic,
    Lustful,
    Platonic,
    Transactional,
    Dom,
    Aggressive,
}

impl IntentBadge {
    /// Detect the highest-priority OStimNet intent from scene JSON `tags`.
    /// Priority: Aggressive > Transactional > Dom > Lustful > Romantic > Platonic.
    pub fn detect_from_tags(tags: &[String]) -> Option<Self> {
        let mut best: Option<(u8, Self)> = None;
        for raw in tags {
            let candidate = match raw.trim().to_ascii_lowercase().as_str() {
                "aggressive" => Some((6, Self::Aggressive)),
                "transactional" => Some((5, Self::Transactional)),
                "dom" | "femdom" | "maledom" => Some((4, Self::Dom)),
                "lustful" => Some((3, Self::Lustful)),
                "romantic" => Some((2, Self::Romantic)),
                "platonic" => Some((1, Self::Platonic)),
                _ => None,
            };
            if let Some((prio, badge)) = candidate {
                if best.map(|(bp, _)| prio > bp).unwrap_or(true) {
                    best = Some((prio, badge));
                }
            }
        }
        best.map(|(_, b)| b)
    }
}

/// Per-scene manual override for the OStimNet intent badge (`Off` forces hidden; specific intent forces shown).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IntentBadgeOverride {
    Off,
    Romantic,
    Lustful,
    Platonic,
    Transactional,
    Dom,
    Aggressive,
}

impl IntentBadgeOverride {
    pub fn into_badge(self) -> Option<IntentBadge> {
        match self {
            Self::Off => None,
            Self::Romantic => Some(IntentBadge::Romantic),
            Self::Lustful => Some(IntentBadge::Lustful),
            Self::Platonic => Some(IntentBadge::Platonic),
            Self::Transactional => Some(IntentBadge::Transactional),
            Self::Dom => Some(IntentBadge::Dom),
            Self::Aggressive => Some(IntentBadge::Aggressive),
        }
    }
}

/// Explicit activity disambiguator badge stamped into the bottom-right (primary) and optional
/// bottom-left (secondary) corners of generated icons to distinguish poses that look nearly
/// identical in a 128×128 silhouette (e.g. Vaginal vs Anal, Blowjob vs Deepthroat, Footjob,
/// Grinding vs Penetration, Cumshot/Facial, Vampire Bite, and multi-activity combos like
/// Vaginal + Vampire Bite or Spitroast).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityBadge {
    Vaginal,
    Anal,
    DoublePen,
    Blowjob,
    Deepthroat,
    Footjob,
    Grinding,
    Cumshot,
    VampireBite,
}

impl ActivityBadge {
    /// Auto-detect up to two distinct activity disambiguators `(primary_bottom_right, secondary_bottom_left)`
    /// from OStim scene JSON `actions[].type`.
    /// - Primary (bottom-right) anchors the core act (`DP > AnalPen > VagPen > DT > BJ > FJ > Anal > Vag > GR > Cumshot > VampireBite`).
    /// - Secondary (bottom-left) captures a second distinct activity or modifier (`VampireBite > Cumshot > DT > BJ > FJ > Anal > Vag > GR`),
    ///   e.g. `vaginalsex + vampirebite` -> `(Vaginal, VampireBite)`, `vaginalsex + blowjob` -> `(Vaginal, Blowjob)`.
    pub fn detect_pair_from_actions(actions: &[String]) -> (Option<Self>, Option<Self>) {
        let mut has_cumshot = false;
        let mut has_vampire = false;
        let mut has_anal_pen = false;
        let mut has_anal_other = false;
        let mut has_vaginal_pen = false;
        let mut has_vaginal_other = false;
        let mut has_deepthroat = false;
        let mut has_blowjob = false;
        let mut has_footjob = false;
        let mut has_grinding = false;

        for raw in actions {
            match raw.trim().to_ascii_lowercase().as_str() {
                "facial"
                | "cumonchest"
                | "cumonbutt"
                | "cumonvulva"
                | "cumonbody"
                | "cumonface"
                | "cuminside"
                | "ejaculation_on_chest"
                | "ejaculation_on_face" => has_cumshot = true,
                "vampirebite" => has_vampire = true,
                "analsex" | "analtoying" | "analfisting" => has_anal_pen = true,
                "analfingering" | "rimjob" | "anilingus" => has_anal_other = true,
                "vaginalsex" | "vaginaltoying" | "vaginalfisting" => has_vaginal_pen = true,
                "vaginalfingering"
                | "vaginafingering"
                | "3pp_vaginalfingering"
                | "cunnilingus"
                | "3pp_cunnilingus"
                | "lickingvagina"
                | "vulvallicking" => has_vaginal_other = true,
                "deepthroat" | "deepthroating" | "facefuck" => has_deepthroat = true,
                "blowjob" | "lickingpenis" => has_blowjob = true,
                "footjob" => has_footjob = true,
                "grindingpenis"
                | "grindingthigh"
                | "grindingobject"
                | "thighjob"
                | "vulvalrubbing"
                | "rubbingpenisagainstface" => has_grinding = true,
                _ => {}
            }
        }

        let has_dp = has_anal_pen && has_vaginal_pen;
        let has_anal = has_anal_pen || has_anal_other;
        let has_vaginal = has_vaginal_pen || has_vaginal_other;

        let primary = if has_dp {
            Some(Self::DoublePen)
        } else if has_anal_pen {
            Some(Self::Anal)
        } else if has_vaginal_pen {
            Some(Self::Vaginal)
        } else if has_deepthroat {
            Some(Self::Deepthroat)
        } else if has_blowjob {
            Some(Self::Blowjob)
        } else if has_footjob {
            Some(Self::Footjob)
        } else if has_anal_other {
            Some(Self::Anal)
        } else if has_vaginal_other {
            Some(Self::Vaginal)
        } else if has_grinding {
            Some(Self::Grinding)
        } else if has_cumshot {
            Some(Self::Cumshot)
        } else if has_vampire {
            Some(Self::VampireBite)
        } else {
            None
        };

        let Some(p) = primary else {
            return (None, None);
        };

        // Pick secondary bottom-left badge from remaining distinct categories
        let candidates: [(bool, Self); 8] = [
            (has_vampire, Self::VampireBite),
            (has_cumshot, Self::Cumshot),
            (has_deepthroat, Self::Deepthroat),
            (has_blowjob && !has_deepthroat, Self::Blowjob),
            (has_footjob, Self::Footjob),
            (has_anal && !has_dp, Self::Anal),
            (has_vaginal && !has_dp, Self::Vaginal),
            (has_grinding, Self::Grinding),
        ];
        let secondary = candidates
            .into_iter()
            .find(|&(present, badge)| present && badge != p)
            .map(|(_, badge)| badge);

        (Some(p), secondary)
    }

    pub fn detect_from_actions(actions: &[String]) -> Option<Self> {
        Self::detect_pair_from_actions(actions).0
    }
}

/// Per-scene manual override for an activity corner badge (`Off` forces hidden).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityBadgeOverride {
    Off,
    Vaginal,
    Anal,
    DoublePen,
    Blowjob,
    Deepthroat,
    Footjob,
    Grinding,
    Cumshot,
    VampireBite,
}

impl ActivityBadgeOverride {
    pub fn into_badge(self) -> Option<ActivityBadge> {
        match self {
            Self::Off => None,
            Self::Vaginal => Some(ActivityBadge::Vaginal),
            Self::Anal => Some(ActivityBadge::Anal),
            Self::DoublePen => Some(ActivityBadge::DoublePen),
            Self::Blowjob => Some(ActivityBadge::Blowjob),
            Self::Deepthroat => Some(ActivityBadge::Deepthroat),
            Self::Footjob => Some(ActivityBadge::Footjob),
            Self::Grinding => Some(ActivityBadge::Grinding),
            Self::Cumshot => Some(ActivityBadge::Cumshot),
            Self::VampireBite => Some(ActivityBadge::VampireBite),
        }
    }
}

/// Pre-decoded animation pack logo rendered inside the top-right Pack Badge corner pill.
#[derive(Debug, Clone)]
pub struct PackBadgeIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Tight non-transparent source rectangle `(min_x, min_y, crop_w, crop_h)` in pixels.
    pub crop: (u32, u32, u32, u32),
    /// True when the logo fills its square tile opaquely (e.g. `OARE/oare.dds`), false for transparent emblems.
    pub is_opaque_tile: bool,
    /// Stable FNV-1a 64-bit fingerprint for cache invalidation.
    pub hash: u64,
}

impl PackBadgeIcon {
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let total = (width as usize).checked_mul(height as usize)?;
        if total == 0 || rgba.len() < total * 4 {
            return None;
        }

        let mut min_x = width;
        let mut min_y = height;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut opaque_count = 0usize;
        let mut visible_count = 0usize;

        for y in 0..height {
            let row = (y * width) as usize;
            for x in 0..width {
                let a = rgba[(row + x as usize) * 4 + 3];
                if a > 20 {
                    visible_count += 1;
                    if x < min_x {
                        min_x = x;
                    }
                    if x > max_x {
                        max_x = x;
                    }
                    if y < min_y {
                        min_y = y;
                    }
                    if y > max_y {
                        max_y = y;
                    }
                }
                if a > 200 {
                    opaque_count += 1;
                }
            }
        }
        if visible_count == 0 || max_x < min_x || max_y < min_y {
            return None;
        }

        let is_opaque_tile = (opaque_count as f32) / (total as f32) > 0.88;
        let crop = if is_opaque_tile {
            (0, 0, width, height)
        } else {
            (min_x, min_y, max_x - min_x + 1, max_y - min_y + 1)
        };

        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in &width.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        for &b in &height.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        for &b in rgba.iter().step_by(4) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }

        Some(Self {
            width,
            height,
            rgba,
            crop,
            is_opaque_tile,
            hash: h,
        })
    }

    #[inline]
    fn sample_premul(&self, sx: f32, sy: f32) -> [f32; 4] {
        let max_x = (self.width - 1) as f32;
        let max_y = (self.height - 1) as f32;
        let cx = sx.clamp(0.0, max_x);
        let cy = sy.clamp(0.0, max_y);
        let x0 = cx.floor() as u32;
        let y0 = cy.floor() as u32;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let fx = cx - x0 as f32;
        let fy = cy - y0 as f32;

        let fetch = |x: u32, y: u32| -> [f32; 4] {
            let idx = ((y * self.width + x) * 4) as usize;
            let a = self.rgba[idx + 3] as f32 / 255.0;
            [
                (self.rgba[idx] as f32 / 255.0) * a,
                (self.rgba[idx + 1] as f32 / 255.0) * a,
                (self.rgba[idx + 2] as f32 / 255.0) * a,
                a,
            ]
        };

        let p00 = fetch(x0, y0);
        let p10 = fetch(x1, y0);
        let p01 = fetch(x0, y1);
        let p11 = fetch(x1, y1);

        let mut out = [0.0f32; 4];
        for c in 0..4 {
            let top = p00[c] * (1.0 - fx) + p10[c] * fx;
            let bot = p01[c] * (1.0 - fx) + p11[c] * fx;
            out[c] = top * (1.0 - fy) + bot * fy;
        }
        out
    }
}

/// Lightweight navigation edge passed to `resolve_pack_logo_icons` (shared by SKSE runtime & Desktop Studio).
#[derive(Debug, Clone)]
pub struct PackLogoNavInput {
    pub origin: String,
    pub destination: String,
    pub icon: String,
    pub priority: i32,
}

/// Lightweight scene descriptor passed to `resolve_pack_logo_icons` (shared by SKSE runtime & Desktop Studio).
#[derive(Debug, Clone)]
pub struct PackLogoSceneInput {
    pub id_lower: String,
    pub modpack: String,
    pub is_hub_or_idle: bool,
    pub navigations: Vec<PackLogoNavInput>,
}

fn normalize_pack_icon_rel(raw: &str) -> String {
    let mut s = raw.trim().replace('\\', "/");
    while s.starts_with('/') {
        s.remove(0);
    }
    while s.ends_with('/') {
        s.pop();
    }
    if s.len() > 4 && s[s.len() - 4..].eq_ignore_ascii_case(".dds") {
        s.truncate(s.len() - 4);
    }
    s
}

fn is_return_nav_icon(icon_low: &str) -> bool {
    let stem = icon_low.rsplit('/').next().unwrap_or(icon_low);
    stem.contains("return")
}

fn is_stock_ostim_modpack(mp_low: &str) -> bool {
    matches!(
        mp_low,
        "ostim" | "ostim standalone" | "ostim community resource"
    )
}

fn is_stock_ostim_root_hub(id_low: &str) -> bool {
    id_low.starts_with("ostim")
}

/// Returns true if an icon path looks like a genuine animation pack / hub logo
/// (excluding stock OStim category icons, returns, placeholders, and auto-generated icons).
pub fn is_pack_logo_candidate(icon_rel: &str) -> bool {
    let norm = normalize_pack_icon_rel(icon_rel);
    if norm.is_empty() {
        return false;
    }
    let low = norm.to_ascii_lowercase();
    if low.starts_with("oiconforge/auto/")
        || (low.starts_with("oiconforge/") && low.contains("/ostim/"))
    {
        return false;
    }
    let parts: Vec<&str> = low.split('/').collect();
    if parts.len() >= 2 && parts[0] == "ostim" {
        if matches!(
            parts[1],
            "symbols"
                | "sexual"
                | "sensual"
                | "positional"
                | "detail"
                | "action"
                | "clothes"
                | "objects"
        ) {
            return false;
        }
    }
    if parts.len() >= 3 && parts[1] == "idles" {
        return false;
    }
    let stem = parts.last().copied().unwrap_or("");
    if stem.is_empty()
        || stem.contains("return")
        || stem.contains("placeholder")
        || stem.starts_with("gender_")
        || stem.starts_with("gradient_")
        || stem.starts_with("arrow_")
        || stem.starts_with("meter_")
    {
        return false;
    }
    true
}

fn same_modpack_family(a: &str, b: &str) -> bool {
    let ca: String = a.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let cb: String = b.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if ca.is_empty() || cb.is_empty() {
        return false;
    }
    if ca == cb {
        return true;
    }
    ca.len().min(cb.len()) >= 4 && (ca.contains(&cb) || cb.contains(&ca))
}

fn distinct_pack_family_count(mps: &std::collections::HashSet<String>) -> usize {
    let items: Vec<&str> = mps.iter().map(|s| s.as_str()).collect();
    let n = items.len();
    if n <= 1 {
        return n;
    }
    let mut visited = vec![false; n];
    let mut families = 0usize;
    for i in 0..n {
        if visited[i] {
            continue;
        }
        families += 1;
        let mut stack = vec![i];
        visited[i] = true;
        while let Some(cur) = stack.pop() {
            for j in 0..n {
                if !visited[j] && same_modpack_family(items[cur], items[j]) {
                    visited[j] = true;
                    stack.push(j);
                }
            }
        }
    }
    families
}

fn icon_matches_modpack_name(icon_low: &str, mp_low: &str) -> bool {
    if mp_low.is_empty() {
        return false;
    }
    let parts: Vec<&str> = icon_low.split('/').collect();
    let raw_stem = parts.last().copied().unwrap_or("");
    let stem = raw_stem
        .trim_end_matches("_pack")
        .trim_end_matches("_logo")
        .trim_end_matches("_hub")
        .trim_end_matches("_icon")
        .trim_end_matches("pack");
    let stem_clean: String = stem.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let stem_alpha = stem_clean.trim_end_matches(|c: char| c.is_ascii_digit());
    let folder_clean: String = if parts.len() >= 2 && parts[0] != "ostim" && parts[0] != "oiconforge"
    {
        parts[0]
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect()
    } else {
        String::new()
    };

    let mp_compact: String = mp_low
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let words: Vec<String> = mp_low
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect();
    let initials_all: String = words.iter().filter_map(|w| w.chars().next()).collect();
    let initials_content: String = words
        .iter()
        .filter(|w| !matches!(w.as_str(), "and" | "for" | "of" | "the" | "to" | "in"))
        .filter_map(|w| w.chars().next())
        .collect();

    let token_matches = |tok: &str| -> bool {
        if tok.len() < 2 {
            return false;
        }
        if tok == initials_all || tok == initials_content {
            return true;
        }
        if tok.len() >= 3 {
            if mp_compact.contains(tok) || (mp_compact.len() >= 3 && tok.contains(&mp_compact)) {
                return true;
            }
            for w in &words {
                if w.len() >= 3 && (w.starts_with(tok) || tok.starts_with(w.as_str())) {
                    return true;
                }
            }
        }
        false
    };

    token_matches(&stem_clean)
        || (stem_alpha != stem_clean.as_str() && token_matches(stem_alpha))
        || token_matches(&folder_clean)
}

/// Automatically detect each scene's owning animation pack main logo icon (`scene_id_lower -> icon_rel`)
/// purely from the OStim scene graph (`modpack` + hub-entry navigations + parent ancestry) without
/// hardcoding any pack names.
pub fn resolve_pack_logo_icons<F>(
    scenes: &[PackLogoSceneInput],
    icon_exists: F,
) -> HashMap<String, String>
where
    F: Fn(&str) -> bool,
{
    use std::collections::{HashSet, VecDeque};

    let mut exists_cache: HashMap<String, bool> = HashMap::new();
    let mut check_exists = |norm: &str| -> bool {
        let low = norm.to_ascii_lowercase();
        if let Some(&v) = exists_cache.get(&low) {
            return v;
        }
        let ok = icon_exists(norm);
        exists_cache.insert(low, ok);
        ok
    };

    let mut icon_canon: HashMap<String, String> = HashMap::new();
    let mut scene_modpack: HashMap<String, String> = HashMap::with_capacity(scenes.len());
    let mut scene_is_hub: HashMap<String, bool> = HashMap::with_capacity(scenes.len());
    for sc in scenes {
        scene_modpack.insert(sc.id_lower.clone(), sc.modpack.trim().to_ascii_lowercase());
        scene_is_hub.insert(sc.id_lower.clone(), sc.is_hub_or_idle);
    }

    let mut parents: HashMap<String, Vec<String>> = HashMap::new();
    let mut scene_entry_icons: HashMap<String, Vec<String>> = HashMap::new();
    let mut modpack_votes: HashMap<String, HashMap<String, usize>> = HashMap::new();
    let mut icon_modpacks: HashMap<String, HashSet<String>> = HashMap::new();

    for sc in scenes {
        let mp_low = scene_modpack
            .get(&sc.id_lower)
            .map(|s| s.as_str())
            .unwrap_or("");
        let is_stock_mp = is_stock_ostim_modpack(mp_low);

        for nav in &sc.navigations {
            let orig_low = nav.origin.trim().to_ascii_lowercase();
            let dest_low = nav.destination.trim().to_ascii_lowercase();
            let norm_ic = normalize_pack_icon_rel(&nav.icon);
            let ic_low = norm_ic.to_ascii_lowercase();

            if !orig_low.is_empty() && dest_low.is_empty() {
                parents
                    .entry(sc.id_lower.clone())
                    .or_default()
                    .push(orig_low.clone());
                let from_stock = is_stock_ostim_root_hub(&orig_low);
                if (sc.is_hub_or_idle || from_stock || icon_matches_modpack_name(&ic_low, mp_low))
                    && is_pack_logo_candidate(&norm_ic)
                    && check_exists(&norm_ic)
                {
                    icon_canon.entry(ic_low.clone()).or_insert(norm_ic);
                    let entry_vec = scene_entry_icons.entry(sc.id_lower.clone()).or_default();
                    if !entry_vec.contains(&ic_low) {
                        entry_vec.push(ic_low.clone());
                    }
                    if !mp_low.is_empty() && !is_stock_mp {
                        let weight = if sc.is_hub_or_idle || from_stock { 4 } else { 1 };
                        *modpack_votes
                            .entry(mp_low.to_string())
                            .or_default()
                            .entry(ic_low.clone())
                            .or_insert(0) += weight;
                        icon_modpacks
                            .entry(ic_low)
                            .or_default()
                            .insert(mp_low.to_string());
                    }
                }
            } else if !orig_low.is_empty() && !dest_low.is_empty() {
                // Transition-scene shortcut (origin -> self -> destination) or pure addon nav-patch JSON
                // (`modpack == ""`, origin -> destination directly, e.g. DrG_ETPaddon.json)
                if nav.priority >= -500 && !is_return_nav_icon(&ic_low) {
                    if !mp_low.is_empty() {
                        parents
                            .entry(sc.id_lower.clone())
                            .or_default()
                            .push(orig_low.clone());
                        parents
                            .entry(dest_low.clone())
                            .or_default()
                            .push(sc.id_lower.clone());
                    } else {
                        parents
                            .entry(dest_low.clone())
                            .or_default()
                            .push(orig_low.clone());
                    }

                    let dest_mp = scene_modpack
                        .get(&dest_low)
                        .map(|s| s.as_str())
                        .unwrap_or("");
                    let eff_mp = if !mp_low.is_empty() { mp_low } else { dest_mp };
                    let dest_hub = scene_is_hub.get(&dest_low).copied().unwrap_or(false);
                    let from_stock = is_stock_ostim_root_hub(&orig_low);

                    if (sc.is_hub_or_idle
                        || dest_hub
                        || from_stock
                        || icon_matches_modpack_name(&ic_low, eff_mp))
                        && is_pack_logo_candidate(&norm_ic)
                        && check_exists(&norm_ic)
                    {
                        icon_canon.entry(ic_low.clone()).or_insert(norm_ic);
                        let dest_vec = scene_entry_icons.entry(dest_low.clone()).or_default();
                        if !dest_vec.contains(&ic_low) {
                            dest_vec.push(ic_low.clone());
                        }
                        if !mp_low.is_empty() {
                            let self_vec =
                                scene_entry_icons.entry(sc.id_lower.clone()).or_default();
                            if !self_vec.contains(&ic_low) {
                                self_vec.push(ic_low.clone());
                            }
                        }
                        if !eff_mp.is_empty() && !is_stock_ostim_modpack(eff_mp) {
                            let weight = if sc.is_hub_or_idle || dest_hub || from_stock {
                                4
                            } else {
                                1
                            };
                            *modpack_votes
                                .entry(eff_mp.to_string())
                                .or_default()
                                .entry(ic_low.clone())
                                .or_insert(0) += weight;
                            icon_modpacks
                                .entry(ic_low)
                                .or_default()
                                .insert(eff_mp.to_string());
                        }
                    }
                }
            } else if !dest_low.is_empty()
                && orig_low.is_empty()
                && nav.priority >= -500
                && !is_return_nav_icon(&ic_low)
            {
                parents
                    .entry(dest_low)
                    .or_default()
                    .push(sc.id_lower.clone());
            }
        }
    }

    let icon_family_counts: HashMap<String, usize> = icon_modpacks
        .iter()
        .map(|(k, v)| (k.clone(), distinct_pack_family_count(v)))
        .collect();

    // Score and pick the single canonical main logo per modpack
    let mut modpack_logo: HashMap<String, String> = HashMap::new();
    for (mp_low, votes) in &modpack_votes {
        let mut best: Option<(usize, &str)> = None;
        for (ic_low, &v) in votes {
            let family_count = icon_family_counts.get(ic_low).copied().unwrap_or(0);
            let name_match = icon_matches_modpack_name(ic_low, mp_low);
            if family_count >= 2 && !name_match {
                // Shared multi-pack wrapper hub icon (e.g. OStim/tt_pack) is never a pack's own logo
                continue;
            }
            let score = (if family_count <= 1 { 1000 } else { 0 })
                + (if name_match { 500 } else { 0 })
                + v;
            let replace = match best {
                None => true,
                Some((bs, bi)) => score > bs || (score == bs && ic_low.as_str() < bi),
            };
            if replace {
                best = Some((score, ic_low.as_str()));
            }
        }
        if let Some((_, best_ic)) = best {
            modpack_logo.insert(mp_low.clone(), best_ic.to_string());
        }
    }

    // Resolve each scene: nearest non-shared pack-logo hub ancestor -> fallback to modpack canonical logo
    let mut out = HashMap::new();
    for sc in scenes {
        let mp_low = scene_modpack
            .get(&sc.id_lower)
            .map(|s| s.as_str())
            .unwrap_or("");
        if is_stock_ostim_modpack(mp_low) {
            continue;
        }

        let mp_canonical = modpack_logo.get(mp_low).map(|s| s.as_str());
        let mut resolved: Option<String> = None;

        // Upward BFS from scene's parents to find the closest pack-logo hub ancestor (max 6 hops)
        let mut visited: HashSet<&str> = HashSet::new();
        visited.insert(sc.id_lower.as_str());
        let mut queue: VecDeque<(&str, u8)> = VecDeque::new();
        if let Some(ps) = parents.get(&sc.id_lower) {
            for p in ps {
                if !is_stock_ostim_root_hub(p) && visited.insert(p.as_str()) {
                    queue.push_back((p.as_str(), 1));
                }
            }
        }
        while let Some((node, depth)) = queue.pop_front() {
            if let Some(ics) = scene_entry_icons.get(node) {
                // Prefer an entry icon matching our modpack's canonical logo, else any pack-unique logo on this hub
                if let Some(canon) = mp_canonical {
                    if ics.iter().any(|x| x == canon) {
                        resolved = Some(canon.to_string());
                        break;
                    }
                }
                if let Some(unique_ic) = ics.iter().find(|ic| {
                    let families = icon_family_counts.get(*ic).copied().unwrap_or(0);
                    families <= 1
                        && (mp_low.is_empty()
                            || icon_matches_modpack_name(ic, mp_low)
                            || mp_canonical.is_none())
                }) {
                    resolved = Some(unique_ic.clone());
                    break;
                }
            }
            if depth < 6 {
                if let Some(ps) = parents.get(node) {
                    for p in ps {
                        if !is_stock_ostim_root_hub(p) && visited.insert(p.as_str()) {
                            queue.push_back((p.as_str(), depth + 1));
                        }
                    }
                }
            }
        }

        if resolved.is_none() {
            if let Some(canon) = mp_canonical {
                resolved = Some(canon.to_string());
            } else if !mp_low.is_empty() {
                // Fallback to spelling-variant modpack in the same family (e.g. "Lovemaking Compendium" / "Moon Lovemaking Compendium")
                let mut fam_match: Option<(&str, &str)> = None;
                for (other_mp, ic) in &modpack_logo {
                    if same_modpack_family(mp_low, other_mp) {
                        let replace = match fam_match {
                            None => true,
                            Some((om, _)) => other_mp.as_str() < om,
                        };
                        if replace {
                            fam_match = Some((other_mp.as_str(), ic.as_str()));
                        }
                    }
                }
                if let Some((_, ic)) = fam_match {
                    resolved = Some(ic.to_string());
                }
            }
        }

        if let Some(ic_low) = resolved {
            if let Some(orig_case) = icon_canon.get(&ic_low) {
                out.insert(sc.id_lower.clone(), orig_case.clone());
            }
        }
    }

    out
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Interactive camera orientation & pan override (degrees, zoom multiplier, and normalized pan).
/// When `auto_frame` is `true`, only `azimuth_deg`/`elevation_deg` are locked while `zoom`,
/// `pan_x`, and `pan_y` continue to compute live via Body Focus / Auto Framing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CameraOverride {
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub zoom: f32,
    /// Horizontal camera shift in fractions of the unzoomed base frame width (`+` moves camera right).
    #[serde(default)]
    pub pan_x: f32,
    /// Vertical camera shift in fractions of the unzoomed base frame height (`+` moves camera up).
    #[serde(default)]
    pub pan_y: f32,
    /// If true, keep Auto Framing (Body Focus / Full Body zoom & pan) live at this custom orbit angle.
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_frame: bool,
}

impl Default for CameraOverride {
    fn default() -> Self {
        Self {
            azimuth_deg: 0.0,
            elevation_deg: 10.0,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            auto_frame: false,
        }
    }
}

/// Tube / stroke palette: (core_rgb, stroke_rgb, glow_rgb)
/// Supports up to 6 distinct same-sex actors without color collisions (slots 0..2 preserved).
fn theme_tube_palette(theme: MeshTheme, sex: Sex, same_sex_rank: usize) -> ([f32; 3], [f32; 3], [f32; 3]) {
    match theme {
        MeshTheme::SkyrimGold => match sex {
            Sex::Male => match same_sex_rank % 6 {
                0 => ([0.95, 0.97, 1.00], [0.74, 0.81, 0.90], [0.42, 0.54, 0.68]),
                1 => ([0.92, 0.96, 0.97], [0.58, 0.74, 0.78], [0.32, 0.50, 0.56]),
                2 => ([0.94, 0.94, 0.98], [0.68, 0.70, 0.84], [0.40, 0.44, 0.62]),
                3 => ([0.92, 0.98, 0.94], [0.56, 0.78, 0.64], [0.32, 0.54, 0.42]),
                4 => ([0.90, 0.94, 1.00], [0.50, 0.64, 0.88], [0.26, 0.40, 0.68]),
                _ => ([0.96, 0.96, 0.97], [0.78, 0.78, 0.80], [0.52, 0.52, 0.56]),
            },
            Sex::Female | Sex::Unknown => match same_sex_rank % 6 {
                0 => ([1.00, 0.96, 0.84], [0.94, 0.76, 0.36], [0.80, 0.56, 0.16]),
                1 => ([1.00, 0.93, 0.87], [0.88, 0.58, 0.42], [0.72, 0.38, 0.22]),
                2 => ([1.00, 0.98, 0.92], [0.88, 0.83, 0.72], [0.64, 0.58, 0.44]),
                3 => ([0.92, 1.00, 0.94], [0.54, 0.84, 0.62], [0.30, 0.62, 0.40]),
                4 => ([0.98, 0.92, 1.00], [0.80, 0.58, 0.86], [0.58, 0.34, 0.66]),
                _ => ([1.00, 0.90, 0.90], [0.92, 0.42, 0.44], [0.72, 0.22, 0.24]),
            },
        },
        MeshTheme::MinimalWhite => match sex {
            Sex::Male => match same_sex_rank % 6 {
                0 => ([0.68, 0.75, 0.84], [0.64, 0.72, 0.82], [0.0, 0.0, 0.0]),
                1 => ([0.58, 0.68, 0.76], [0.54, 0.64, 0.72], [0.0, 0.0, 0.0]),
                2 => ([0.72, 0.76, 0.82], [0.68, 0.72, 0.78], [0.0, 0.0, 0.0]),
                3 => ([0.62, 0.76, 0.68], [0.58, 0.72, 0.64], [0.0, 0.0, 0.0]),
                4 => ([0.74, 0.73, 0.70], [0.70, 0.69, 0.66], [0.0, 0.0, 0.0]),
                _ => ([0.64, 0.68, 0.86], [0.60, 0.64, 0.82], [0.0, 0.0, 0.0]),
            },
            Sex::Female | Sex::Unknown => match same_sex_rank % 6 {
                0 => ([0.96, 0.97, 0.99], [0.94, 0.95, 0.98], [0.0, 0.0, 0.0]),
                1 => ([0.88, 0.82, 0.72], [0.85, 0.79, 0.68], [0.0, 0.0, 0.0]),
                2 => ([0.78, 0.86, 0.93], [0.74, 0.83, 0.91], [0.0, 0.0, 0.0]),
                3 => ([0.78, 0.94, 0.84], [0.74, 0.91, 0.80], [0.0, 0.0, 0.0]),
                4 => ([0.96, 0.78, 0.86], [0.93, 0.74, 0.82], [0.0, 0.0, 0.0]),
                _ => ([0.86, 0.80, 0.96], [0.82, 0.76, 0.93], [0.0, 0.0, 0.0]),
            },
        },
        MeshTheme::Parchment => match sex {
            Sex::Male => match same_sex_rank % 6 {
                0 => ([0.15, 0.12, 0.10], [0.18, 0.14, 0.11], [0.0, 0.0, 0.0]),
                1 => ([0.16, 0.22, 0.28], [0.19, 0.26, 0.33], [0.0, 0.0, 0.0]),
                2 => ([0.20, 0.22, 0.18], [0.24, 0.26, 0.21], [0.0, 0.0, 0.0]),
                3 => ([0.12, 0.32, 0.26], [0.14, 0.36, 0.30], [0.0, 0.0, 0.0]),
                4 => ([0.20, 0.18, 0.36], [0.24, 0.21, 0.42], [0.0, 0.0, 0.0]),
                _ => ([0.34, 0.18, 0.12], [0.38, 0.21, 0.14], [0.0, 0.0, 0.0]),
            },
            Sex::Female | Sex::Unknown => match same_sex_rank % 6 {
                0 => ([0.54, 0.15, 0.21], [0.58, 0.17, 0.23], [0.0, 0.0, 0.0]),
                1 => ([0.33, 0.19, 0.44], [0.37, 0.22, 0.48], [0.0, 0.0, 0.0]),
                2 => ([0.50, 0.28, 0.12], [0.54, 0.31, 0.14], [0.0, 0.0, 0.0]),
                3 => ([0.14, 0.42, 0.24], [0.16, 0.46, 0.27], [0.0, 0.0, 0.0]),
                4 => ([0.52, 0.40, 0.08], [0.56, 0.44, 0.10], [0.0, 0.0, 0.0]),
                _ => ([0.14, 0.28, 0.50], [0.16, 0.32, 0.55], [0.0, 0.0, 0.0]),
            },
        },
        _ => match sex {
            Sex::Male => match same_sex_rank % 6 {
                0 => ([0.92, 1.00, 0.99], [0.22, 0.98, 0.92], [0.04, 0.86, 0.78]),
                1 => ([0.90, 1.00, 0.94], [0.24, 1.00, 0.70], [0.02, 0.82, 0.48]),
                2 => ([0.90, 0.94, 1.00], [0.38, 0.68, 1.00], [0.14, 0.40, 0.96]),
                3 => ([0.92, 0.92, 1.00], [0.46, 0.48, 1.00], [0.24, 0.26, 0.94]),
                4 => ([0.94, 0.99, 1.00], [0.48, 0.86, 1.00], [0.20, 0.68, 0.96]),
                _ => ([0.94, 1.00, 0.90], [0.56, 0.96, 0.38], [0.32, 0.80, 0.16]),
            },
            Sex::Female | Sex::Unknown => match same_sex_rank % 6 {
                0 => ([1.00, 0.92, 0.95], [1.00, 0.36, 0.56], [0.98, 0.15, 0.42]),
                1 => ([0.97, 0.90, 1.00], [0.85, 0.42, 1.00], [0.64, 0.14, 0.96]),
                2 => ([1.00, 0.94, 0.89], [1.00, 0.56, 0.34], [0.96, 0.28, 0.12]),
                3 => ([0.92, 1.00, 0.94], [0.36, 0.92, 0.54], [0.14, 0.76, 0.34]),
                4 => ([1.00, 0.99, 0.88], [0.98, 0.86, 0.28], [0.88, 0.70, 0.08]),
                _ => ([1.00, 0.90, 0.90], [0.96, 0.22, 0.30], [0.84, 0.08, 0.16]),
            },
        },
    }
}

/// Top/bottom gradient fill colors for `Ostim` and `Clay` solid themes.
/// Supports up to 6 distinct same-sex actors without color collisions (slots 0..2 preserved).
fn theme_fill_palette(theme: MeshTheme, sex: Sex, same_sex_rank: usize) -> ([f32; 3], [f32; 3]) {
    match theme {
        MeshTheme::Ostim => match sex {
            Sex::Male => match same_sex_rank % 6 {
                0 => ([0.48, 0.71, 1.00], [0.30, 0.50, 0.90]),
                1 => ([0.36, 0.78, 0.82], [0.22, 0.58, 0.66]),
                2 => ([0.52, 0.64, 0.96], [0.34, 0.44, 0.80]),
                3 => ([0.36, 0.80, 0.56], [0.20, 0.60, 0.38]),
                4 => ([0.64, 0.78, 0.88], [0.44, 0.58, 0.70]),
                _ => ([0.34, 0.52, 0.96], [0.20, 0.34, 0.78]),
            },
            Sex::Female | Sex::Unknown => match same_sex_rank % 6 {
                0 => ([0.95, 0.40, 0.78], [0.76, 0.23, 0.64]),
                1 => ([0.72, 0.50, 1.00], [0.50, 0.30, 0.84]),
                2 => ([0.97, 0.60, 0.46], [0.82, 0.40, 0.30]),
                3 => ([0.42, 0.88, 0.58], [0.24, 0.68, 0.40]),
                4 => ([0.97, 0.86, 0.40], [0.80, 0.66, 0.22]),
                _ => ([0.94, 0.28, 0.38], [0.72, 0.16, 0.26]),
            },
        },
        MeshTheme::Clay => match sex {
            Sex::Male => match same_sex_rank % 6 {
                0 => ([0.46, 0.64, 0.78], [0.34, 0.50, 0.64]),
                1 => ([0.44, 0.66, 0.64], [0.32, 0.52, 0.50]),
                2 => ([0.52, 0.58, 0.74], [0.38, 0.44, 0.60]),
                3 => ([0.44, 0.64, 0.52], [0.30, 0.48, 0.38]),
                4 => ([0.60, 0.66, 0.72], [0.44, 0.50, 0.56]),
                _ => ([0.40, 0.50, 0.74], [0.28, 0.36, 0.58]),
            },
            Sex::Female | Sex::Unknown => match same_sex_rank % 6 {
                0 => ([0.84, 0.52, 0.60], [0.68, 0.38, 0.46]),
                1 => ([0.68, 0.54, 0.80], [0.52, 0.38, 0.66]),
                2 => ([0.84, 0.66, 0.48], [0.68, 0.50, 0.34]),
                3 => ([0.52, 0.74, 0.58], [0.38, 0.58, 0.44]),
                4 => ([0.86, 0.78, 0.46], [0.68, 0.60, 0.32]),
                _ => ([0.82, 0.42, 0.44], [0.64, 0.28, 0.30]),
            },
        },
        _ => ([0.8, 0.8, 0.8], [0.6, 0.6, 0.6]),
    }
}

/// Curated 3rd-material tube/stroke palette for AnimObject props across all themes.
fn prop_tube_palette(theme: MeshTheme) -> ([f32; 3], [f32; 3], [f32; 3]) {
    match theme {
        MeshTheme::SkyrimGold => ([0.98, 0.92, 0.86], [0.78, 0.52, 0.36], [0.56, 0.32, 0.18]),
        MeshTheme::MinimalWhite => ([0.78, 0.76, 0.70], [0.74, 0.72, 0.66], [0.0, 0.0, 0.0]),
        MeshTheme::Parchment => ([0.34, 0.27, 0.16], [0.38, 0.30, 0.18], [0.0, 0.0, 0.0]),
        MeshTheme::Shaded => ([0.95, 0.84, 0.52], [0.88, 0.72, 0.36], [0.70, 0.50, 0.16]),
        _ => ([1.00, 0.97, 0.86], [1.00, 0.78, 0.28], [0.94, 0.54, 0.08]),
    }
}

/// Curated 3rd-material gradient fill palette for AnimObject props in solid themes (`Ostim` & `Clay`).
fn prop_fill_palette(theme: MeshTheme) -> ([f32; 3], [f32; 3]) {
    match theme {
        MeshTheme::Ostim => ([0.92, 0.78, 0.42], [0.72, 0.56, 0.24]),
        MeshTheme::Clay => ([0.78, 0.68, 0.52], [0.60, 0.50, 0.36]),
        _ => ([0.84, 0.72, 0.42], [0.64, 0.52, 0.26]),
    }
}

/// Subtler 4th-material tube/stroke palette for in-game OStim furniture (beds, chairs, tables, walls)
/// so architectural furniture grounds the pose without overpowering actors or handheld props.
fn furniture_tube_palette(theme: MeshTheme) -> ([f32; 3], [f32; 3], [f32; 3]) {
    match theme {
        MeshTheme::SkyrimGold => ([0.72, 0.68, 0.62], [0.52, 0.46, 0.38], [0.32, 0.26, 0.20]),
        MeshTheme::MinimalWhite => ([0.52, 0.55, 0.60], [0.48, 0.52, 0.57], [0.0, 0.0, 0.0]),
        MeshTheme::Parchment => ([0.44, 0.37, 0.27], [0.48, 0.40, 0.30], [0.0, 0.0, 0.0]),
        MeshTheme::Shaded => ([0.62, 0.56, 0.48], [0.54, 0.48, 0.41], [0.36, 0.31, 0.26]),
        _ => ([0.78, 0.76, 0.88], [0.56, 0.54, 0.74], [0.32, 0.30, 0.52]),
    }
}

/// Subtler 4th-material gradient fill palette for in-game OStim furniture in solid themes (`Ostim` & `Clay`).
fn furniture_fill_palette(theme: MeshTheme) -> ([f32; 3], [f32; 3]) {
    match theme {
        MeshTheme::Ostim => ([0.52, 0.48, 0.44], [0.36, 0.33, 0.31]),
        MeshTheme::Clay => ([0.48, 0.46, 0.44], [0.34, 0.32, 0.31]),
        _ => ([0.50, 0.47, 0.44], [0.35, 0.33, 0.30]),
    }
}

/// Resolved orthographic world-space camera basis and framing used by the software rasterizer.
/// Caching and passing this back during animation playback keeps the preview tripod-locked
/// (zero auto-angle flipping, zoom breathing, or bounding-box pan wobble).
#[derive(Debug, Clone, Copy)]
pub struct WorldCamera {
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub center: Vec3,
    pub half_extent: f32,
}

type Camera = WorldCamera;

impl Camera {
    fn from_angles(center: Vec3, azimuth: f32, elevation: f32, half_extent: f32) -> Self {
        let (ce, se) = (elevation.cos(), elevation.sin());
        let (ca, sa) = (azimuth.cos(), azimuth.sin());
        let cam_dir = Vec3::new(ce * ca, ce * sa, se).normalize();
        let forward = cam_dir.scale(-1.0);
        let right = forward.cross(Vec3::new(0.0, 0.0, 1.0)).normalize();
        let up = right.cross(forward).normalize();
        Self {
            right,
            up,
            forward,
            center,
            half_extent,
        }
    }

    #[inline]
    fn project(&self, p: Vec3) -> (f32, f32, f32) {
        let d = p.sub(self.center);
        (d.dot(self.right), d.dot(self.up), d.dot(self.forward))
    }

    #[inline]
    fn project_normal(&self, n: Vec3) -> Vec3 {
        Vec3::new(n.dot(self.right), n.dot(self.up), -n.dot(self.forward)).normalize()
    }
}

/// Compute the actor-only + nearby-prop base projection bounds at `(az_rad, el_rad)` used by both
/// `frame_camera_for_angles` (exact saved-override compatibility) and `choose_mesh_camera`.
fn compute_base_projection_bounds(
    meshes: &[PosedMesh],
    az_rad: f32,
    el_rad: f32,
) -> (Vec3, Camera, f32, f32, f32, f32, f32, f32, f32, f32) {
    let mut bmin = Vec3::new(f32::MAX, f32::MAX, f32::MAX);
    let mut bmax = Vec3::new(f32::MIN, f32::MIN, f32::MIN);
    for m in meshes {
        if m.is_prop {
            continue;
        }
        for p in m.positions.iter().step_by(8) {
            bmin.x = bmin.x.min(p.x);
            bmin.y = bmin.y.min(p.y);
            bmin.z = bmin.z.min(p.z);
            bmax.x = bmax.x.max(p.x);
            bmax.y = bmax.y.max(p.y);
            bmax.z = bmax.z.max(p.z);
        }
    }
    let center = bmin.add(bmax).scale(0.5);
    let tmp = Camera::from_angles(center, az_rad, el_rad, 1.0);
    let (mut min_u, mut max_u) = (f32::MAX, f32::MIN);
    let (mut min_v, mut max_v) = (f32::MAX, f32::MIN);
    for m in meshes {
        if m.is_prop {
            continue;
        }
        for p in &m.positions {
            let (u, v, _) = tmp.project(*p);
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
    }
    let (actor_min_u, actor_max_u, actor_min_v, actor_max_v) = (min_u, max_u, min_v, max_v);
    // Gently include nearby prop extents (clamped to <=25% of actor span) so handheld toys/stools fit cleanly
    let actor_span = (max_u - min_u).max(max_v - min_v).max(20.0);
    let pad_lim = actor_span * 0.25;
    let (lim_min_u, lim_max_u) = (min_u - pad_lim, max_u + pad_lim);
    let (lim_min_v, lim_max_v) = (min_v - pad_lim, max_v + pad_lim);
    for m in meshes {
        if !m.is_prop {
            continue;
        }
        for p in m.positions.iter().step_by(4) {
            let (u, v, _) = tmp.project(*p);
            if u >= lim_min_u && u <= lim_max_u && v >= lim_min_v && v <= lim_max_v {
                min_u = min_u.min(u);
                max_u = max_u.max(u);
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
        }
    }
    (
        center,
        tmp,
        min_u,
        max_u,
        min_v,
        max_v,
        actor_min_u,
        actor_max_u,
        actor_min_v,
        actor_max_v,
    )
}

/// Frame a camera for explicit `(azimuth, elevation, zoom, pan_x, pan_y)` anchored on actors.
/// Kept mathematically identical so saved `oiconforge_overrides.json` cameras never shift!
fn frame_camera_for_angles(
    meshes: &[PosedMesh],
    az_rad: f32,
    el_rad: f32,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
) -> Camera {
    let (center, tmp, min_u, max_u, min_v, max_v, _, _, _, _) =
        compute_base_projection_bounds(meshes, az_rad, el_rad);
    let span = (max_u - min_u).max(max_v - min_v).max(20.0);
    let base_span = span * 1.18;
    let px = pan_x.clamp(-1.5, 1.5);
    let py = pan_y.clamp(-1.5, 1.5);
    let framed_center = center
        .add(tmp.right.scale((min_u + max_u) * 0.5 + px * base_span))
        .add(tmp.up.scale((min_v + max_v) * 0.5 + py * base_span));
    let z_clamped = zoom.clamp(0.4, 3.0);
    Camera::from_angles(framed_center, az_rad, el_rad, (span * 0.59) / z_clamped)
}

/// Compute body-focused `(zoom, pan_x, pan_y)` for Auto Camera so elongated poses (lying straight,
/// full-height standing, or large beds/walls) center and zoom cleanly onto heads, torsos, hips,
/// thighs/knees, hands, and interacting feet — without altering saved custom overrides.
fn compute_body_focus_framing(
    meshes: &[PosedMesh],
    actors: &[PosedActor],
    az_rad: f32,
    el_rad: f32,
    force_include_feet: bool,
) -> (f32, f32, f32) {
    let (
        _,
        tmp,
        base_min_u,
        base_max_u,
        base_min_v,
        base_max_v,
        act_min_u,
        act_max_u,
        act_min_v,
        act_max_v,
    ) = compute_base_projection_bounds(meshes, az_rad, el_rad);
    let base_raw_span = (base_max_u - base_min_u)
        .max(base_max_v - base_min_v)
        .max(20.0);
    let base_span = base_raw_span * 1.18;
    let base_u_mid = (base_min_u + base_max_u) * 0.5;
    let base_v_mid = (base_min_v + base_max_v) * 0.5;

    // Gather every actor's core interaction anchor positions (for foot-proximity checks)
    let mut actor_core_anchors: Vec<Vec<Vec3>> = Vec::with_capacity(actors.len());
    for a in actors {
        let mut pts = Vec::with_capacity(6);
        for bname in [
            "NPC Pelvis [Pelv]",
            "NPC Spine2 [Spn2]",
            "NPC Head [Head]",
            "NPC L Hand [LHnd]",
            "NPC R Hand [RHnd]",
        ] {
            if let Some(&p) = a.bones.get(bname) {
                pts.push(p);
            }
        }
        actor_core_anchors.push(pts);
    }

    let (mut core_min_u, mut core_max_u) = (f32::MAX, f32::MIN);
    let (mut core_min_v, mut core_max_v) = (f32::MAX, f32::MIN);
    let mut add_sphere = |p: Vec3, radius: f32| {
        let (u, v, _) = tmp.project(p);
        core_min_u = core_min_u.min(u - radius);
        core_max_u = core_max_u.max(u + radius);
        core_min_v = core_min_v.min(v - radius);
        core_max_v = core_max_v.max(v + radius);
    };

    const CORE_BONES: &[(&str, f32)] = &[
        ("NPC Head [Head]", 9.0),
        ("NPC Neck [Neck]", 7.5),
        ("NPC Spine2 [Spn2]", 12.0),
        ("NPC Spine1 [Spn1]", 11.5),
        ("NPC Spine [Spn0]", 11.0),
        ("NPC Pelvis [Pelv]", 12.5),
        ("NPC L UpperArm [LUar]", 7.0),
        ("NPC R UpperArm [RUar]", 7.0),
        ("NPC L Thigh [LThg]", 9.5),
        ("NPC R Thigh [RThg]", 9.5),
        ("NPC L Calf [LClf]", 6.0), // Knee joint (tighter so lower legs can softly crop)
        ("NPC R Calf [RClf]", 6.0),
    ];

    for (ai, a) in actors.iter().enumerate() {
        let s = if a.scale > 0.1 { a.scale } else { 1.0 };
        for &(bname, rad) in CORE_BONES {
            if let Some(&p) = a.bones.get(bname) {
                add_sphere(p, rad * s);
            }
        }
        // Keep faces/upper heads mostly framed while allowing hair tips / crown to softly kiss the edge
        if let Some(&head) = a.bones.get("NPC Head [Head]") {
            let hq = a
                .bone_rots
                .get("NPC Head [Head]")
                .or_else(|| a.bone_rots.get("NPC Spine2 [Spn2]"))
                .copied()
                .unwrap_or_default();
            let h_up = hq.rotate_vec3(Vec3::new(0.0, 0.0, 1.0)).normalize();
            add_sphere(head.add(h_up.scale(6.5 * s)), 5.5 * s);
        }
        // Protect feet specifically on Footjob scenes or when pressed right against a partner's body
        for (bname, &foot_pos) in &a.bones {
            let is_foot = bname.starts_with("NPC L Foot") || bname.starts_with("NPC R Foot");
            if !is_foot {
                continue;
            }
            let near_partner = force_include_feet
                || actor_core_anchors.iter().enumerate().any(|(oi, pts)| {
                    oi != ai && pts.iter().any(|op| op.sub(foot_pos).len() < 30.0)
                });
            if near_partner {
                add_sphere(foot_pos, 7.5 * s);
            }
        }
    }

    if core_min_u >= core_max_u || core_min_v >= core_max_v {
        return (1.22, 0.0, 0.0);
    }

    // Clamp core box inside actual actor mesh bounds so bone spheres don't over-expand past real skin
    core_min_u = core_min_u.max(act_min_u);
    core_max_u = core_max_u.min(act_max_u);
    core_min_v = core_min_v.max(act_min_v);
    core_max_v = core_max_v.min(act_max_v);

    // Gently include handheld AnimObject props (NOT huge furniture) near the core body box
    let core_actor_span = (core_max_u - core_min_u)
        .max(core_max_v - core_min_v)
        .max(20.0);
    let prop_pad = core_actor_span * 0.14;
    let (pl_min_u, pl_max_u) = (core_min_u - prop_pad, core_max_u + prop_pad);
    let (pl_min_v, pl_max_v) = (core_min_v - prop_pad, core_max_v + prop_pad);
    for m in meshes {
        if !m.is_prop || m.is_furniture {
            continue;
        }
        for p in m.positions.iter().step_by(4) {
            let (u, v, _) = tmp.project(*p);
            if u >= pl_min_u && u <= pl_max_u && v >= pl_min_v && v <= pl_max_v {
                core_min_u = core_min_u.min(u);
                core_max_u = core_max_u.max(u);
                core_min_v = core_min_v.min(v);
                core_max_v = core_max_v.max(v);
            }
        }
    }

    let core_span = (core_max_u - core_min_u)
        .max(core_max_v - core_min_v)
        .max(20.0);
    // Bold body-first framing: baseline ~1.22x-1.25x on compact poses, up to 1.55x on stretched poses
    // (outer hair/hands/lower legs may gently kiss or crop at edges so torsos & hips dominate 128x128)
    let desired_framed_span = core_span * 1.03;
    let zoom = (base_span / desired_framed_span).clamp(1.22, 1.55);
    let actual_half = (base_span * 0.5) / zoom;

    // Center on core body, clamped so we don't leave empty void on one side while cropping limbs on the other
    let clamp_axis = |c_mid: f32, f_min: f32, f_max: f32| -> f32 {
        let f_mid = (f_min + f_max) * 0.5;
        let f_half = (f_max - f_min) * 0.5;
        let usable_half = actual_half * 0.96;
        if f_half <= usable_half {
            f_mid
        } else {
            c_mid.clamp(f_min + usable_half, f_max - usable_half)
        }
    };

    let target_u = clamp_axis((core_min_u + core_max_u) * 0.5, act_min_u, act_max_u);
    let target_v = clamp_axis((core_min_v + core_max_v) * 0.5, act_min_v, act_max_v);

    let pan_x = (((target_u - base_u_mid) / base_span).clamp(-0.5, 0.5) * 1000.0).round() / 1000.0;
    let pan_y = (((target_v - base_v_mid) / base_span).clamp(-0.5, 0.5) * 1000.0).round() / 1000.0;
    let zoom_rounded = (zoom * 100.0).round() / 100.0;
    (zoom_rounded, pan_x, pan_y)
}

/// Choose the clearest horizontal azimuth: maximizes side-profile spread, actor separation,
/// silhouette coverage, minimal overlap, and visible faces/heads. Returns `(Camera, CameraOverride)`.
fn choose_mesh_camera(
    meshes: &[PosedMesh],
    actors: &[PosedActor],
    body_focus: bool,
    force_include_feet: bool,
) -> (Camera, CameraOverride) {
    let num_actors = actors.len();
    let mut bmin = Vec3::new(f32::MAX, f32::MAX, f32::MAX);
    let mut bmax = Vec3::new(f32::MIN, f32::MIN, f32::MIN);
    for m in meshes {
        if m.is_prop {
            continue;
        }
        for p in m.positions.iter().step_by(8) {
            bmin.x = bmin.x.min(p.x);
            bmin.y = bmin.y.min(p.y);
            bmin.z = bmin.z.min(p.z);
            bmax.x = bmax.x.max(p.x);
            bmax.y = bmax.y.max(p.y);
            bmax.z = bmax.z.max(p.z);
        }
    }
    let center = bmin.add(bmax).scale(0.5);

    let actor_heads: Vec<Option<(Vec3, Vec3)>> = actors
        .iter()
        .map(|a| {
            let h = *a.bones.get("NPC Head [Head]")?;
            let q = a.bone_rots.get("NPC Head [Head]").copied().unwrap_or_default();
            // Anchor closer to the face center (eyes/nose) rather than the top/back crown
            // so a raised leg/arm passing behind the scalp doesn't register as blocking the face.
            let face_pos = h.add(q.rotate_vec3(Vec3::new(0.0, 3.8, 3.8)));
            let head_fwd = q.rotate_vec3(Vec3::new(0.0, 1.0, 0.0)).normalize();
            Some((face_pos, head_fwd))
        })
        .collect();
    // Torso-led body forward direction (50% upper chest + 35% head + 15% pelvis)
    // so Auto Camera strongly prefers seeing actors' fronts over their backs.
    let actor_fwds: Vec<Vec3> = actors
        .iter()
        .map(|a| {
            let hq = a.bone_rots.get("NPC Head [Head]").copied().unwrap_or_default();
            let sq = a.bone_rots.get("NPC Spine2 [Spn2]").copied().unwrap_or(hq);
            let pq = a.bone_rots.get("NPC Pelvis [Pelv]").copied().unwrap_or(sq);
            sq.rotate_vec3(Vec3::new(0.0, 1.0, 0.0))
                .scale(0.50)
                .add(hq.rotate_vec3(Vec3::new(0.0, 1.0, 0.0)).scale(0.35))
                .add(pq.rotate_vec3(Vec3::new(0.0, 1.0, 0.0)).scale(0.15))
                .normalize()
        })
        .collect();

    // Identify structural occluder meshes: all native furniture plus furniture-sized AnimObject
    // props (sofas, beds, chairs, tables, barrels, cages, walls) grouped by prop `actor_index`.
    // Small/thin handheld props (dildos, whips, chains, staffs, bottles) stay exempt.
    let mut prop_bounds: HashMap<usize, (Vec3, Vec3)> = HashMap::new();
    for m in meshes {
        if m.is_prop && !m.is_furniture {
            let entry = prop_bounds.entry(m.actor_index).or_insert((
                Vec3::new(f32::MAX, f32::MAX, f32::MAX),
                Vec3::new(f32::MIN, f32::MIN, f32::MIN),
            ));
            for p in m.positions.iter().step_by(4) {
                entry.0.x = entry.0.x.min(p.x);
                entry.0.y = entry.0.y.min(p.y);
                entry.0.z = entry.0.z.min(p.z);
                entry.1.x = entry.1.x.max(p.x);
                entry.1.y = entry.1.y.max(p.y);
                entry.1.z = entry.1.z.max(p.z);
            }
        }
    }
    let occluder_indices: Vec<usize> = meshes
        .iter()
        .enumerate()
        .filter_map(|(idx, m)| {
            if m.is_furniture {
                return Some(idx);
            }
            if m.is_prop {
                if let Some(&(pmin, pmax)) = prop_bounds.get(&m.actor_index) {
                    let mut dims = [
                        (pmax.x - pmin.x).max(0.0),
                        (pmax.y - pmin.y).max(0.0),
                        (pmax.z - pmin.z).max(0.0),
                    ];
                    dims.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    // Require a solid furniture-sized face (>= 26 x 14 Skyrim units)
                    if dims[2] >= 26.0 && dims[1] >= 14.0 {
                        return Some(idx);
                    }
                }
            }
            None
        })
        .collect();

    const G: usize = 24;
    let mut sampled: Vec<(usize, f32, f32, f32)> = Vec::with_capacity(2048);
    let mut actor_cx = vec![0.0f32; num_actors];
    let mut actor_cnt = vec![0.0f32; num_actors];
    let mut head_occluded = vec![0u32; num_actors];
    let mut actor_cell_z: Vec<[f32; G * G]> = vec![[f32::MAX; G * G]; num_actors];
    let mut actor_occ_cells = vec![0u32; num_actors];
    let mut actor_tot_cells = vec![0u32; num_actors];

    let mut eval_elevation = |el_deg: f32| -> (f32, f32, f32) {
        let el_rad = el_deg.to_radians();
        let mut best_az = 0.0f32;
        let mut best_score = f32::NEG_INFINITY;
        let mut best_occ_severity = 0.0f32;

        for step in 0..24 {
            let az = (step as f32) * (std::f32::consts::TAU / 24.0);
            let cam = Camera::from_angles(center, az, el_rad, 1.0);
            let to_cam = cam.forward.scale(-1.0);

            let (mut min_u, mut max_u) = (f32::MAX, f32::MIN);
            let (mut min_v, mut max_v) = (f32::MAX, f32::MIN);
            actor_cx.fill(0.0);
            actor_cnt.fill(0.0);
            head_occluded.fill(0);
            sampled.clear();

            let proj_heads: Vec<Option<(f32, f32, f32, bool)>> = actor_heads
                .iter()
                .map(|h| {
                    h.map(|(p, hfwd)| {
                        let (hu, hv, hz) = cam.project(p);
                        // Only penalize face occlusion when the face isn't already turned fully away.
                        let face_visible = hfwd.dot(to_cam) > -0.35;
                        (hu, hv, hz, face_visible)
                    })
                })
                .collect();

            for m in meshes {
                if m.is_prop {
                    continue;
                }
                for p in m.positions.iter().step_by(16) {
                    let (u, v, z) = cam.project(*p);
                    min_u = min_u.min(u);
                    max_u = max_u.max(u);
                    min_v = min_v.min(v);
                    max_v = max_v.max(v);
                    if m.actor_index < num_actors {
                        actor_cx[m.actor_index] += u;
                        actor_cnt[m.actor_index] += 1.0;
                        sampled.push((m.actor_index, u, v, z));
                    }
                    for (hi, ph) in proj_heads.iter().enumerate() {
                        if hi != m.actor_index {
                            if let Some((hu, hv, hz, true)) = ph {
                                if z < hz - 1.5 {
                                    let (du, dv) = (u - hu, v - hv);
                                    // Tighter face radius (7 units vs 10) avoids crown/hair false hits.
                                    if du * du + dv * dv < 49.0 {
                                        head_occluded[hi] += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            for i in 0..num_actors {
                if actor_cnt[i] > 0.0 {
                    actor_cx[i] /= actor_cnt[i];
                }
            }
            let mut sep = 0.0f32;
            for i in 0..num_actors {
                for j in (i + 1)..num_actors {
                    sep += (actor_cx[i] - actor_cx[j]).abs();
                }
            }

            let span_uv = (max_u - min_u).max(max_v - min_v).max(1.0);
            let inv_span = (G - 1) as f32 / span_uv;
            let mut cell_mask = [0u32; G * G];
            for buf in &mut actor_cell_z {
                buf.fill(f32::MAX);
            }
            for &(aid, u, v, z) in &sampled {
                if aid < 32 {
                    let gx = ((u - min_u) * inv_span).clamp(0.0, (G - 1) as f32) as usize;
                    let gy = ((v - min_v) * inv_span).clamp(0.0, (G - 1) as f32) as usize;
                    let ci = gy * G + gx;
                    cell_mask[ci] |= 1u32 << aid;
                    if aid < num_actors && z < actor_cell_z[aid][ci] {
                        actor_cell_z[aid][ci] = z;
                    }
                }
            }

            // Rasterize structural occluder triangles (native furniture + large AnimObject props)
            // onto the 24x24 depth grid so flat backrests, walls, tables, and bed rails are caught 100%.
            let mut furn_occ_penalty = 0.0f32;
            let mut occ_severity = 0.0f32;
            if !occluder_indices.is_empty() {
                let mut occ_cell_z = [f32::MAX; G * G];
                let g_max_f = (G - 1) as f32;
                let g_hi_i = (G - 1) as isize;
                for &mi in &occluder_indices {
                    let m = &meshes[mi];
                    for &[i0, i1, i2] in m.triangles.iter() {
                        let (u0, v0, z0) = cam.project(m.positions[i0 as usize]);
                        let (u1, v1, z1) = cam.project(m.positions[i1 as usize]);
                        let (u2, v2, z2) = cam.project(m.positions[i2 as usize]);
                        let gx0 = (u0 - min_u) * inv_span;
                        let gy0 = (v0 - min_v) * inv_span;
                        let gx1 = (u1 - min_u) * inv_span;
                        let gy1 = (v1 - min_v) * inv_span;
                        let gx2 = (u2 - min_u) * inv_span;
                        let gy2 = (v2 - min_v) * inv_span;

                        let tmin_x = gx0.min(gx1).min(gx2);
                        let tmax_x = gx0.max(gx1).max(gx2);
                        let tmin_y = gy0.min(gy1).min(gy2);
                        let tmax_y = gy0.max(gy1).max(gy2);
                        if tmax_x < 0.0 || tmin_x > g_max_f || tmax_y < 0.0 || tmin_y > g_max_f {
                            continue;
                        }

                        // Stamp vertices so thin slats/bars narrower than 1 grid cell still register
                        for &(vx, vy, vz) in &[(gx0, gy0, z0), (gx1, gy1, z1), (gx2, gy2, z2)] {
                            if vx >= 0.0 && vx <= g_max_f && vy >= 0.0 && vy <= g_max_f {
                                let ci = (vy as usize) * G + (vx as usize);
                                if vz < occ_cell_z[ci] {
                                    occ_cell_z[ci] = vz;
                                }
                            }
                        }

                        let ix0 = (tmin_x.floor() as isize).clamp(0, g_hi_i) as usize;
                        let ix1 = (tmax_x.ceil() as isize).clamp(0, g_hi_i) as usize;
                        let iy0 = (tmin_y.floor() as isize).clamp(0, g_hi_i) as usize;
                        let iy1 = (tmax_y.ceil() as isize).clamp(0, g_hi_i) as usize;

                        let area = (gx1 - gx0) * (gy2 - gy0) - (gx2 - gx0) * (gy1 - gy0);
                        if area.abs() < 1e-4 {
                            continue;
                        }
                        let inv_area = 1.0 / area;
                        for gy in iy0..=iy1 {
                            let py = gy as f32 + 0.5;
                            let row = gy * G;
                            for gx in ix0..=ix1 {
                                let px = gx as f32 + 0.5;
                                let w0 = ((gx1 - px) * (gy2 - py) - (gx2 - px) * (gy1 - py)) * inv_area;
                                let w1 = ((gx2 - px) * (gy0 - py) - (gx0 - px) * (gy2 - py)) * inv_area;
                                let w2 = 1.0 - w0 - w1;
                                if w0 >= -0.05 && w1 >= -0.05 && w2 >= -0.05 {
                                    let z = w0 * z0 + w1 * z1 + w2 * z2;
                                    let ci = row + gx;
                                    if z < occ_cell_z[ci] {
                                        occ_cell_z[ci] = z;
                                    }
                                }
                            }
                        }
                    }
                }

                actor_occ_cells.fill(0);
                actor_tot_cells.fill(0);
                let mut total_any_cells = 0u32;
                let mut blocked_any_cells = 0u32;
                for ci in 0..(G * G) {
                    if cell_mask[ci] == 0 {
                        continue;
                    }
                    total_any_cells += 1;
                    let oz = occ_cell_z[ci];
                    let mut any_blocked = false;
                    for aid in 0..num_actors {
                        let az_cell = actor_cell_z[aid][ci];
                        if az_cell < f32::MAX {
                            actor_tot_cells[aid] += 1;
                            if oz < az_cell - 3.5 {
                                actor_occ_cells[aid] += 1;
                                any_blocked = true;
                            }
                        }
                    }
                    if any_blocked {
                        blocked_any_cells += 1;
                    }
                }
                let overall_frac = if total_any_cells > 0 {
                    blocked_any_cells as f32 / total_any_cells as f32
                } else {
                    0.0
                };
                let mut max_actor_frac = 0.0f32;
                for aid in 0..num_actors {
                    if actor_tot_cells[aid] >= 4 {
                        let frac = actor_occ_cells[aid] as f32 / actor_tot_cells[aid] as f32;
                        max_actor_frac = max_actor_frac.max(frac);
                    }
                }
                // Small grace floor ignores cushion/seat contact near ankles while slamming
                // sofa backrests, walls, bed footboards, and tables that hide an actor's body.
                let eff_overall = (overall_frac - 0.04).max(0.0);
                let eff_worst = (max_actor_frac - 0.08).max(0.0);
                furn_occ_penalty = eff_overall * 520.0 + eff_worst * 380.0;
                occ_severity = overall_frac.max(max_actor_frac * 0.75);
            }

            let mut covered_cells = 0u32;
            let mut overlap_cells = 0u32;
            for &mask in &cell_mask {
                if mask != 0 {
                    covered_cells += 1;
                    if mask.count_ones() > 1 {
                        overlap_cells += 1;
                    }
                }
            }
            let overlap_ratio = if covered_cells > 0 {
                overlap_cells as f32 / covered_cells as f32
            } else {
                0.0
            };

            // Front-facing preference with explicit asymmetric back-avoidance:
            // - Moderately rewards front/3-4 front views (+20*dot per actor) without overpowering
            //   side-profile width/separation on doggy/spoon poses.
            // - Strongly penalizes angles where an actor's torso/face points away (dot < -0.20),
            //   preventing Auto Camera from showing backs on asymmetric, same-direction, or hugging poses.
            let facing_score: f32 = actor_fwds
                .iter()
                .map(|f| {
                    let d = f.dot(to_cam);
                    let back_pen = if d < -0.20 {
                        ((-d - 0.20) / 0.80).powf(1.35) * 34.0
                    } else {
                        0.0
                    };
                    d * 20.0 - back_pen
                })
                .sum();
            // Smooth face-occlusion penalty: a thin limb lightly grazing the face edge costs only a
            // few points instead of a -38 cliff, while a body genuinely burying a face still penalizes
            // heavily (up to ~40 pts).
            let occ_penalty: f32 = head_occluded
                .iter()
                .filter(|&&cnt| cnt >= 2)
                .map(|&cnt| (cnt as f32).min(22.0) * 1.8)
                .sum();
            // Gentle canonical-side tie-breaker (+2.5..-2.5): breaks pure left/right 180° ties on
            // symmetric face-to-face sequences consistently without overriding real facing/occlusion.
            let side_tiebreaker = az.cos() * 2.5;

            let width = (max_u - min_u).max(1.0);
            let height = (max_v - min_v).max(1.0);
            let score = width * 1.15
                + height * 0.35
                + sep * 2.0
                + (covered_cells as f32) * 0.45
                - overlap_ratio * 95.0
                + facing_score
                - occ_penalty
                - furn_occ_penalty
                + side_tiebreaker;
            if score > best_score {
                best_score = score;
                best_az = az;
                best_occ_severity = occ_severity;
            }
        }
        (best_az, best_score, best_occ_severity)
    };

    let (mut best_az, mut best_score, occ_sev_10) = eval_elevation(10.0);
    let mut best_el_deg = 10.0f32;
    // Only climb to a higher elevation when even the best horizontal 10° angle is still heavily
    // obstructed by surrounding geometry (e.g. deep tub, high-sided table/couch, cage rim).
    if !occluder_indices.is_empty() && occ_sev_10 > 0.16 {
        for &(cand_el, el_cost) in &[(24.0f32, 22.0f32), (36.0f32, 42.0f32)] {
            let (cand_az, cand_score, _) = eval_elevation(cand_el);
            if cand_score - el_cost > best_score {
                best_score = cand_score - el_cost;
                best_az = cand_az;
                best_el_deg = cand_el;
            }
        }
    }

    let best_el_rad = best_el_deg.to_radians();
    let (zoom, pan_x, pan_y) = if body_focus {
        compute_body_focus_framing(meshes, actors, best_az, best_el_rad, force_include_feet)
    } else {
        (1.0, 0.0, 0.0)
    };
    let cam = frame_camera_for_angles(meshes, best_az, best_el_rad, zoom, pan_x, pan_y);
    let chosen = CameraOverride {
        azimuth_deg: best_az.to_degrees().rem_euclid(360.0),
        elevation_deg: best_el_deg,
        zoom,
        pan_x,
        pan_y,
        auto_frame: true,
    };
    (cam, chosen)
}

/// Smooth inner cranium ellipsoid sealing eye sockets & rear skull of Skyrim head NIFs.
fn build_skull_filler_mesh(actor: &PosedActor, is_male: bool, compute_normals: bool) -> Option<PosedMesh> {
    let head = *actor.bones.get("NPC Head [Head]")?;
    let hq = actor
        .bone_rots
        .get("NPC Head [Head]")
        .or_else(|| actor.bone_rots.get("NPC Spine2 [Spn2]"))
        .copied()
        .unwrap_or_default();
    let h_right = hq.rotate_vec3(Vec3::new(1.0, 0.0, 0.0)).normalize();
    let h_fwd = hq.rotate_vec3(Vec3::new(0.0, 1.0, 0.0)).normalize();
    let h_up = hq.rotate_vec3(Vec3::new(0.0, 0.0, 1.0)).normalize();

    let sc = if actor.scale > 0.01 { actor.scale } else { 1.0 };
    let center = head.add(h_up.scale(4.6 * sc)).add(h_fwd.scale(1.2 * sc));
    let (rx, ry, rz) = if is_male {
        (6.1 * sc, 7.6 * sc, 7.6 * sc)
    } else {
        (5.8 * sc, 7.2 * sc, 7.2 * sc)
    };

    const LAT: usize = 10;
    const LON: usize = 16;
    let mut positions = Vec::with_capacity((LAT + 1) * (LON + 1));
    let mut normals = if compute_normals {
        Vec::with_capacity((LAT + 1) * (LON + 1))
    } else {
        Vec::new()
    };
    for i in 0..=LAT {
        let theta = (i as f32 / LAT as f32) * std::f32::consts::PI;
        let (st, ct) = (theta.sin(), theta.cos());
        for j in 0..=LON {
            let phi = (j as f32 / LON as f32) * std::f32::consts::TAU;
            let (sp, cp) = (phi.sin(), phi.cos());
            positions.push(
                center
                    .add(h_right.scale(st * cp * rx))
                    .add(h_fwd.scale(st * sp * ry))
                    .add(h_up.scale(ct * rz)),
            );
            if compute_normals {
                normals.push(
                    h_right
                        .scale(st * cp / rx)
                        .add(h_fwd.scale(st * sp / ry))
                        .add(h_up.scale(ct / rz))
                        .normalize(),
                );
            }
        }
    }
    let mut triangles = Vec::with_capacity(LAT * LON * 2);
    let stride = LON + 1;
    for i in 0..LAT {
        for j in 0..LON {
            let i0 = (i * stride + j) as u32;
            let i1 = (i * stride + j + 1) as u32;
            let i2 = ((i + 1) * stride + j) as u32;
            let i3 = ((i + 1) * stride + j + 1) as u32;
            triangles.push([i0, i2, i1]);
            triangles.push([i1, i2, i3]);
        }
    }
    Some(PosedMesh {
        positions,
        normals,
        triangles: Arc::from(triangles),
        actor_index: actor.actor_index,
        is_prop: false,
        is_furniture: false,
        tri_zones: Arc::from([]),
        default_zone: BodyZone::Head,
    })
}

/// Sleek, dome-hugging wavy long hair volume for female actors.
fn build_female_hair_mesh(actor: &PosedActor, compute_normals: bool) -> Option<PosedMesh> {
    let head = *actor.bones.get("NPC Head [Head]")?;
    let hq = actor
        .bone_rots
        .get("NPC Head [Head]")
        .or_else(|| actor.bone_rots.get("NPC Spine2 [Spn2]"))
        .copied()
        .unwrap_or_default();
    let h_right = hq.rotate_vec3(Vec3::new(1.0, 0.0, 0.0)).normalize();
    let h_fwd = hq.rotate_vec3(Vec3::new(0.0, 1.0, 0.0)).normalize();
    let h_up = hq.rotate_vec3(Vec3::new(0.0, 0.0, 1.0)).normalize();

    let sc = if actor.scale > 0.01 { actor.scale } else { 1.0 };
    let gravity = Vec3::new(0.0, 0.0, -1.0);
    let skull_c = head.add(h_up.scale(4.8 * sc)).add(h_fwd.scale(0.8 * sc));
    let drape_dir = h_up
        .scale(-0.48)
        .add(gravity.scale(0.72))
        .add(h_fwd.scale(-0.18))
        .normalize();
    let nape_anchor = skull_c.add(h_up.scale(-0.8 * sc)).sub(h_fwd.scale(5.4 * sc));

    const RINGS: usize = 18;
    const SEGS: usize = 16;
    let mut positions = Vec::with_capacity((RINGS + 1) * (SEGS + 1));

    for r in 0..=RINGS {
        let t = r as f32 / RINGS as f32;
        let (center, axis_n, rx, thick, temple_drop) = if t < 0.42 {
            let u = t / 0.42;
            let cap_taper = (u * std::f32::consts::FRAC_PI_2).sin().powf(0.55);
            let ang = 0.48 - u * 2.10;
            let rad_dir = h_up.scale(ang.cos()).add(h_fwd.scale(ang.sin())).normalize();
            let c = skull_c.add(rad_dir.scale((4.9 + u * 0.7) * sc));
            (
                c,
                rad_dir,
                6.7 * cap_taper * sc,
                (0.4 + 2.1 * cap_taper).min(2.5) * sc,
                2.4 * cap_taper * sc,
            )
        } else {
            let u = (t - 0.42) / 0.58;
            let tip_taper = (1.0 - u).powf(0.65);
            let wave = (u * std::f32::consts::PI * 2.0).sin() * 1.5 * u * sc;
            let c = nape_anchor.add(drape_dir.scale(u * 20.5 * sc)).sub(h_fwd.scale(wave));
            let out_n = h_right.cross(drape_dir).normalize();
            let out_n = if out_n.dot(h_fwd) > 0.0 { out_n.scale(-1.0) } else { out_n };
            (
                c,
                out_n,
                (6.7 * tip_taper).max(0.35) * sc,
                (2.5 * tip_taper).max(0.25) * sc,
                0.0,
            )
        };

        for s in 0..=SEGS {
            let phi = (s as f32 / SEGS as f32) * std::f32::consts::TAU;
            let (sp, cp) = (phi.sin(), phi.cos());
            let curve_down = sp * sp * temple_drop;
            positions.push(
                center
                    .add(h_right.scale(sp * rx))
                    .add(axis_n.scale(cp * thick - curve_down * 0.55))
                    .sub(h_up.scale(curve_down * 0.45)),
            );
        }
    }

    let mut triangles = Vec::with_capacity(RINGS * SEGS * 2);
    let stride = SEGS + 1;
    for r in 0..RINGS {
        for s in 0..SEGS {
            let i0 = (r * stride + s) as u32;
            let i1 = (r * stride + s + 1) as u32;
            let i2 = ((r + 1) * stride + s) as u32;
            let i3 = ((r + 1) * stride + s + 1) as u32;
            triangles.push([i0, i2, i1]);
            triangles.push([i1, i2, i3]);
        }
    }

    let normals = if compute_normals {
        let mut nrms = vec![Vec3::ZERO; positions.len()];
        for &[i0, i1, i2] in &triangles {
            let p0 = positions[i0 as usize];
            let p1 = positions[i1 as usize];
            let p2 = positions[i2 as usize];
            let fnrm = p1.sub(p0).cross(p2.sub(p0));
            nrms[i0 as usize] = nrms[i0 as usize].add(fnrm);
            nrms[i1 as usize] = nrms[i1 as usize].add(fnrm);
            nrms[i2 as usize] = nrms[i2 as usize].add(fnrm);
        }
        for n in &mut nrms {
            let l = n.len();
            *n = if l > 1e-8 { n.scale(1.0 / l) } else { Vec3::new(0.0, 0.0, 1.0) };
        }
        nrms
    } else {
        Vec::new()
    };

    Some(PosedMesh {
        positions,
        normals,
        triangles: Arc::from(triangles),
        actor_index: actor.actor_index,
        is_prop: false,
        is_furniture: false,
        tri_zones: Arc::from([]),
        default_zone: BodyZone::Hair,
    })
}

fn build_gaussian_kernel(sigma: f32) -> (usize, Vec<f32>) {
    let radius = (sigma * 2.5).ceil().max(1.0) as usize;
    let mut kernel = Vec::with_capacity(2 * radius + 1);
    let mut ksum = 0.0f32;
    let inv2s2 = 1.0 / (2.0 * sigma * sigma);
    for i in -(radius as isize)..=(radius as isize) {
        let v = (-(i * i) as f32 * inv2s2).exp();
        kernel.push(v);
        ksum += v;
    }
    let inv = 1.0 / ksum;
    for v in &mut kernel {
        *v *= inv;
    }
    (radius, kernel)
}

/// Fast separable Gaussian blur on a scalar buffer (branchless interior for SIMD auto-vectorization).
fn gaussian_blur_f32(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let (r, kernel) = build_gaussian_kernel(sigma);
    let mut tmp = vec![0.0f32; w * h];
    let klen = kernel.len();

    for y in 0..h {
        let srow = &src[y * w..(y + 1) * w];
        let trow = &mut tmp[y * w..(y + 1) * w];
        let x_hi = w.saturating_sub(r);
        for x in 0..r.min(w) {
            let mut acc = 0.0f32;
            for ki in 0..klen {
                let sx = (x as isize + ki as isize - r as isize).clamp(0, (w - 1) as isize) as usize;
                acc += srow[sx] * kernel[ki];
            }
            trow[x] = acc;
        }
        for x in r..x_hi {
            let mut acc = 0.0f32;
            let base = x - r;
            for ki in 0..klen {
                acc += srow[base + ki] * kernel[ki];
            }
            trow[x] = acc;
        }
        for x in x_hi.max(r)..w {
            let mut acc = 0.0f32;
            for ki in 0..klen {
                let sx = (x as isize + ki as isize - r as isize).clamp(0, (w - 1) as isize) as usize;
                acc += srow[sx] * kernel[ki];
            }
            trow[x] = acc;
        }
    }

    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        let orow = &mut out[y * w..(y + 1) * w];
        if y >= r && y + r < h {
            for (ki, &kv) in kernel.iter().enumerate() {
                let srow = &tmp[(y + ki - r) * w..(y + ki - r + 1) * w];
                for x in 0..w {
                    orow[x] += srow[x] * kv;
                }
            }
        } else {
            for (ki, &kv) in kernel.iter().enumerate() {
                let sy = (y as isize + ki as isize - r as isize).clamp(0, (h - 1) as isize) as usize;
                let srow = &tmp[sy * w..(sy + 1) * w];
                for x in 0..w {
                    orow[x] += srow[x] * kv;
                }
            }
        }
    }
    out
}

/// Fast separable Gaussian blur on an RGB buffer (row-major vertical pass for L1 cache locality + SIMD).
fn gaussian_blur_rgb(src: &[[f32; 3]], w: usize, h: usize, sigma: f32) -> Vec<[f32; 3]> {
    let (r, kernel) = build_gaussian_kernel(sigma);
    let mut tmp = vec![[0.0f32; 3]; w * h];
    let klen = kernel.len();

    for y in 0..h {
        let srow = &src[y * w..(y + 1) * w];
        let trow = &mut tmp[y * w..(y + 1) * w];
        let x_hi = w.saturating_sub(r);
        for x in 0..r.min(w) {
            let mut acc = [0.0f32; 3];
            for ki in 0..klen {
                let sx = (x as isize + ki as isize - r as isize).clamp(0, (w - 1) as isize) as usize;
                let p = srow[sx];
                let kv = kernel[ki];
                acc[0] += p[0] * kv;
                acc[1] += p[1] * kv;
                acc[2] += p[2] * kv;
            }
            trow[x] = acc;
        }
        for x in r..x_hi {
            let mut acc = [0.0f32; 3];
            let base = x - r;
            for ki in 0..klen {
                let p = srow[base + ki];
                let kv = kernel[ki];
                acc[0] += p[0] * kv;
                acc[1] += p[1] * kv;
                acc[2] += p[2] * kv;
            }
            trow[x] = acc;
        }
        for x in x_hi.max(r)..w {
            let mut acc = [0.0f32; 3];
            for ki in 0..klen {
                let sx = (x as isize + ki as isize - r as isize).clamp(0, (w - 1) as isize) as usize;
                let p = srow[sx];
                let kv = kernel[ki];
                acc[0] += p[0] * kv;
                acc[1] += p[1] * kv;
                acc[2] += p[2] * kv;
            }
            trow[x] = acc;
        }
    }

    let mut out = vec![[0.0f32; 3]; w * h];
    for y in 0..h {
        let orow = &mut out[y * w..(y + 1) * w];
        if y >= r && y + r < h {
            for (ki, &kv) in kernel.iter().enumerate() {
                let srow = &tmp[(y + ki - r) * w..(y + ki - r + 1) * w];
                for x in 0..w {
                    orow[x][0] += srow[x][0] * kv;
                    orow[x][1] += srow[x][1] * kv;
                    orow[x][2] += srow[x][2] * kv;
                }
            }
        } else {
            for (ki, &kv) in kernel.iter().enumerate() {
                let sy = (y as isize + ki as isize - r as isize).clamp(0, (h - 1) as isize) as usize;
                let srow = &tmp[sy * w..(sy + 1) * w];
                for x in 0..w {
                    orow[x][0] += srow[x][0] * kv;
                    orow[x][1] += srow[x][1] * kv;
                    orow[x][2] += srow[x][2] * kv;
                }
            }
        }
    }
    out
}

struct ContourPoint {
    x: f32,
    y: f32,
    aid: usize,
    strength: f32,
    z: f32,
    r_scale: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ZoneRel {
    /// Same zone or smooth anatomical joint (neck, hairline, shoulders, elbows, wrists, hips, knees, ankles, groin base).
    /// Requires a true depth/normal self-occlusion step to emit an internal crease.
    Adjacent,
    /// Zones that can approach closely without sharing a full limb joint (inner thighs at crotch, procedural hair draping onto torso/shoulders).
    /// Outlines cleanly on mild depth/normal separation without creating false seams at rest.
    NearAdjacent,
    /// Anatomically disconnected parts (e.g. hand over belly/hip/thigh/head/other hand, forearm over torso/thigh, foot/calf over torso/other leg).
    /// Any visible boundary on the same actor is a true self-overlap silhouette even at flush contact or mild clipping.
    Disconnected,
}

#[inline]
fn zone_relation(a: BodyZone, b: BodyZone) -> ZoneRel {
    if a == b || a == BodyZone::Prop || b == BodyZone::Prop {
        return ZoneRel::Adjacent;
    }
    let (lo, hi) = if (a as u8) < (b as u8) { (a, b) } else { (b, a) };
    match (lo, hi) {
        // Smooth anatomical joints
        (BodyZone::Torso, BodyZone::Head)
        | (BodyZone::Head, BodyZone::Hair)
        | (BodyZone::Torso, BodyZone::LeftUpperArm)
        | (BodyZone::Torso, BodyZone::RightUpperArm)
        | (BodyZone::LeftUpperArm, BodyZone::LeftForearm)
        | (BodyZone::RightUpperArm, BodyZone::RightForearm)
        | (BodyZone::LeftForearm, BodyZone::LeftHand)
        | (BodyZone::RightForearm, BodyZone::RightHand)
        | (BodyZone::Torso, BodyZone::LeftThigh)
        | (BodyZone::Torso, BodyZone::RightThigh)
        | (BodyZone::LeftThigh, BodyZone::LeftCalf)
        | (BodyZone::RightThigh, BodyZone::RightCalf)
        | (BodyZone::LeftCalf, BodyZone::LeftFoot)
        | (BodyZone::RightCalf, BodyZone::RightFoot)
        | (BodyZone::Torso, BodyZone::Schlong) => ZoneRel::Adjacent,
        // Near-adjacent regions (midline thighs, hair draping against shoulders/back)
        (BodyZone::LeftThigh, BodyZone::RightThigh)
        | (BodyZone::Torso, BodyZone::Hair)
        | (BodyZone::Hair, BodyZone::LeftUpperArm)
        | (BodyZone::Hair, BodyZone::RightUpperArm) => ZoneRel::NearAdjacent,
        // Everything else is anatomically disconnected (hands/forearms/feet/calves/etc. overlapping other body regions)
        _ => ZoneRel::Disconnected,
    }
}

/// Extract smooth sub-pixel outer silhouettes (via Gaussian iso-contours), disconnected anatomical
/// self-overlap outlines (hands/forearms/feet/calves over same-actor body), and normal-compensated
/// depth self-occlusion creases from the G-buffer.
fn extract_smooth_contours(
    abuf: &[i16],
    zbuf: &[f32],
    nbuf: &[Vec3],
    pbuf: &[u8],
    w: usize,
    h: usize,
    num_actors: usize,
    half_extent: f32,
) -> Vec<ContourPoint> {
    let n_pix = w * h;
    let z_strong = half_extent * 0.068;
    let z_tight = (half_extent * 0.030).clamp(1.15, 2.60);
    let z_near = (half_extent * 0.015).clamp(0.55, 1.35);
    let world_per_px = (2.0 * half_extent) / (w as f32);
    let has_normals = nbuf.len() == n_pix;
    let has_parts = pbuf.len() == n_pix;
    let sigma_mask = ((w as f32) * 0.0024).max(1.0);
    let mut contour_pts = Vec::with_capacity(w * 14);
    let mut raw_sil_mask = vec![0u8; n_pix];

    // 1. Sub-pixel smoothed outer & foreground-actor silhouettes
    for aid in 0..num_actors {
        let aid_i16 = aid as i16;
        let mut mask = vec![0.0f32; n_pix];
        let mut any_pix = false;
        for idx in 0..n_pix {
            if abuf[idx] == aid_i16 {
                mask[idx] = 1.0;
                any_pix = true;
            }
        }
        if !any_pix {
            continue;
        }
        let smooth = gaussian_blur_f32(&mask, w, h, sigma_mask);

        let check_visible = |fx: f32, fy: f32| -> Option<f32> {
            let cx = fx.round().clamp(1.0, (w - 2) as f32) as isize;
            let cy = fy.round().clamp(1.0, (h - 2) as f32) as isize;
            let mut z_self = f32::MAX;
            let mut z_other = f32::MAX;
            for dy in -1isize..=1 {
                let row = ((cy + dy) as usize) * w;
                for dx in -1isize..=1 {
                    let nidx = row + ((cx + dx) as usize);
                    let na = abuf[nidx];
                    if na == aid_i16 {
                        z_self = z_self.min(zbuf[nidx]);
                    } else if na >= 0 {
                        z_other = z_other.min(zbuf[nidx]);
                    }
                }
            }
            if z_self == f32::MAX || z_other < z_self - 1.2 {
                None
            } else {
                Some(z_self)
            }
        };

        for py in 1..(h - 1) {
            let row = py * w;
            for px in 1..(w - 1) {
                let idx = row + px;
                let v0 = smooth[idx];
                let vx = smooth[idx + 1];
                if (v0 >= 0.5) != (vx >= 0.5) {
                    let t = ((0.5 - v0) / (vx - v0)).clamp(0.0, 1.0);
                    let fx = px as f32 + t;
                    let fy = py as f32;
                    if let Some(zs) = check_visible(fx, fy) {
                        contour_pts.push(ContourPoint { x: fx, y: fy, aid, strength: 1.0, z: zs, r_scale: 1.0 });
                        raw_sil_mask[idx] = 1;
                    }
                }
                let vy = smooth[idx + w];
                if (v0 >= 0.5) != (vy >= 0.5) {
                    let t = ((0.5 - v0) / (vy - v0)).clamp(0.0, 1.0);
                    let fx = px as f32;
                    let fy = py as f32 + t;
                    if let Some(zs) = check_visible(fx, fy) {
                        contour_pts.push(ContourPoint { x: fx, y: fy, aid, strength: 1.0, z: zs, r_scale: 1.0 });
                        raw_sil_mask[idx] = 1;
                    }
                }
            }
        }
    }

    // 2. Internal self-occlusion contours:
    //    (A) Disconnected same-actor anatomical parts (hands/forearms/feet/calves over torso/thighs/head)
    //    (B) Slope- and normal-verified depth self-occlusion creases (breasts, bent knees/elbows, chin, crossed thighs)
    const N4: [(isize, isize); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
    const N8: [(isize, isize); 8] = [
        (-1, 0), (1, 0), (0, -1), (0, 1),
        (-1, -1), (1, -1), (-1, 1), (1, 1),
    ];
    let mut crease_str = vec![0.0f32; n_pix];
    let mut crease_r_scale = vec![0.86f32; n_pix];
    // 0 = none, 1 = depth/normal crease, 2 = major disconnected limb, 3 = fine disconnected hand/foot
    let mut crease_kind = vec![0u8; n_pix];

    for py in 1..(h as isize - 1) {
        let row = (py as usize) * w;
        for px in 1..(w as isize - 1) {
            let idx = row + (px as usize);
            let aid = abuf[idx];
            if aid < 0 || raw_sil_mask[idx] != 0 {
                continue;
            }
            let z0 = zbuf[idx];
            let p0 = if has_parts { BodyZone::from_u8(pbuf[idx]) } else { BodyZone::Torso };
            let n0 = if has_normals { nbuf[idx] } else { Vec3::new(0.0, 0.0, 1.0) };

            // 2A. Disconnected anatomical part boundary (4-connected single-pixel foreground contour)
            if has_parts {
                let mut part_hit = false;
                let mut fine_hit = false;
                for &(dx, dy) in &N4 {
                    let nidx = ((py + dy) as usize) * w + ((px + dx) as usize);
                    if abuf[nidx] != aid {
                        continue;
                    }
                    let pn = BodyZone::from_u8(pbuf[nidx]);
                    if zone_relation(p0, pn) != ZoneRel::Disconnected {
                        continue;
                    }
                    let zn = zbuf[nidx];
                    // Single-pixel foreground ownership: strictly closer pixel wins;
                    // at flush contact or mild skin clipping (|dz| <= 0.18), smaller extremity wins.
                    let is_fg = if z0 < zn - 0.18 {
                        true
                    } else if (z0 - zn).abs() <= 0.18 {
                        let prio0 = p0.foreground_priority();
                        let prion = pn.foreground_priority();
                        if prio0 != prion {
                            prio0 > prion
                        } else {
                            z0 < zn || (z0 == zn && (p0 as u8) < (pn as u8))
                        }
                    } else {
                        false
                    };
                    if is_fg {
                        part_hit = true;
                        if p0.is_fine_part() {
                            fine_hit = true;
                        }
                    }
                }
                if part_hit {
                    if fine_hit {
                        crease_str[idx] = 0.96;
                        crease_r_scale[idx] = 0.72;
                        crease_kind[idx] = 3;
                    } else {
                        crease_str[idx] = 0.98;
                        crease_r_scale[idx] = 0.86;
                        crease_kind[idx] = 2;
                    }
                    continue;
                }
            }

            // 2B. Depth + normal-verified self-occlusion creases (same-zone, adjacent, near-adjacent)
            let mut max_c = 0.0f32;
            let mut best_r = 0.86f32;
            let is_hand_self = matches!(p0, BodyZone::LeftHand | BodyZone::RightHand);
            for &(dx, dy) in &N8 {
                let nidx = ((py + dy) as usize) * w + ((px + dx) as usize);
                if abuf[nidx] != aid {
                    continue;
                }
                let dz = zbuf[nidx] - z0;
                if dz <= 0.35 {
                    continue;
                }
                let pn = if has_parts { BodyZone::from_u8(pbuf[nidx]) } else { BodyZone::Torso };
                let rel = zone_relation(p0, pn);

                // 1) Classic strong depth jump (always a major limb crease)
                if dz > z_strong {
                    let c = ((dz - z_strong) / (z_strong * 0.50)).clamp(0.0, 1.0);
                    if c > max_c {
                        max_c = c;
                        best_r = 0.86;
                    }
                    continue;
                }

                if !has_normals {
                    continue;
                }
                let nn = nbuf[nidx];
                let bg_slope = ((nn.x * (dx as f32) + nn.y * (dy as f32)).abs() / nn.z.max(0.28)) * world_per_px;
                let ndot = n0.dot(nn);

                // 2) Near-adjacent occlusion (crossed thighs, hair draping over shoulders/torso)
                if rel == ZoneRel::NearAdjacent {
                    let req = z_near.max(bg_slope * 1.9 + 0.35);
                    if dz > req && (ndot < 0.88 || dz > req * 1.65) {
                        let c = (0.45 + 0.50 * ((dz - req) / (req * 0.65)).clamp(0.0, 1.0)).min(0.95);
                        if c > max_c {
                            max_c = c;
                            best_r = 0.80;
                        }
                    }
                    continue;
                }

                // 3) Same-zone / adjacent normal-verified self-occlusion (breasts, bent knees/elbows, chin)
                // Keep mannequin faces free of tiny nose/ear dashes (`Head` vs `Head`), and avoid
                // clogging tiny adjacent fingers on the same hand unless strongly separated.
                if p0 == BodyZone::Head && pn == BodyZone::Head {
                    continue;
                }
                let min_z = if is_hand_self && pn == p0 { z_tight * 1.55 } else { z_tight };
                let req = min_z.max(bg_slope * 2.6 + 0.55);
                if dz > req && (ndot < 0.78 || (n0.z < 0.42 && nn.z > 0.62)) {
                    let c = (0.38 + 0.54 * ((dz - req) / (req * 0.65)).clamp(0.0, 1.0)).min(0.92);
                    if c > max_c {
                        max_c = c;
                        best_r = 0.76;
                    }
                }
            }
            if max_c > 0.14 {
                crease_str[idx] = max_c;
                crease_r_scale[idx] = best_r;
                crease_kind[idx] = 1;
            }
        }
    }

    let min_comp_pix = ((w as f32) * 0.030).round().max(10.0) as usize;
    let min_comp_diag = (w as f32) * 0.019;
    let min_part_diag = (w as f32) * 0.005;
    let mut visited = vec![0u8; n_pix];
    let mut kept_crease = vec![0u8; n_pix];
    let mut queue = Vec::new();
    let mut comp = Vec::new();

    for idx in 0..n_pix {
        if crease_str[idx] <= 0.0 || visited[idx] != 0 {
            continue;
        }
        let aid = abuf[idx];
        visited[idx] = 1;
        queue.clear();
        comp.clear();
        queue.push(idx);
        let mut head_q = 0usize;
        let (mut min_x, mut max_x) = (usize::MAX, 0usize);
        let (mut min_y, mut max_y) = (usize::MAX, 0usize);
        let mut touches_sil = false;
        let mut has_part_edge = false;

        while head_q < queue.len() {
            let cur = queue[head_q];
            head_q += 1;
            comp.push(cur);
            if crease_kind[cur] >= 2 {
                has_part_edge = true;
            }
            let (cx, cy) = (cur % w, cur / w);
            min_x = min_x.min(cx);
            max_x = max_x.max(cx);
            min_y = min_y.min(cy);
            max_y = max_y.max(cy);

            for &(dx, dy) in &N8 {
                let (nx, ny) = (cx as isize + dx, cy as isize + dy);
                if nx <= 0 || ny <= 0 || nx >= (w as isize - 1) || ny >= (h as isize - 1) {
                    continue;
                }
                let nidx = (ny as usize) * w + (nx as usize);
                if raw_sil_mask[nidx] != 0 && abuf[nidx] == aid {
                    touches_sil = true;
                }
                if visited[nidx] == 0 && crease_str[nidx] > 0.0 && abuf[nidx] == aid {
                    visited[nidx] = 1;
                    queue.push(nidx);
                }
            }
        }

        let diag = ((max_x - min_x) as f32).hypot((max_y - min_y) as f32);
        let keep = if has_part_edge {
            comp.len() >= 4 && diag >= min_part_diag
        } else if touches_sil {
            comp.len() >= (min_comp_pix / 2).max(5) && diag >= min_comp_diag * 0.55
        } else {
            comp.len() >= (min_comp_pix * 3 / 4).max(7) && diag >= min_comp_diag * 0.72
        };
        if keep {
            for &cidx in &comp {
                kept_crease[cidx] = 1;
            }
        }
    }

    let mut c_pos_x = vec![0.0f32; n_pix];
    let mut c_pos_y = vec![0.0f32; n_pix];
    let mut crease_indices = Vec::new();
    for py in 1..(h - 1) {
        let row = py * w;
        for px in 1..(w - 1) {
            let idx = row + px;
            if kept_crease[idx] != 0 {
                c_pos_x[idx] = px as f32;
                c_pos_y[idx] = py as f32;
                crease_indices.push(idx);
            }
        }
    }
    let mut next_x = Vec::with_capacity(crease_indices.len());
    let mut next_y = Vec::with_capacity(crease_indices.len());
    for pass in 0..2 {
        next_x.clear();
        next_y.clear();
        for &idx in &crease_indices {
            let kind = crease_kind[idx];
            // Fine hand/foot outlines use a tighter 1-pass 3x3 smooth so narrow fingers don't pinch together
            if kind == 3 && pass == 1 {
                next_x.push(c_pos_x[idx]);
                next_y.push(c_pos_y[idx]);
                continue;
            }
            let (cx, cy, aid) = ((idx % w) as isize, (idx / w) as isize, abuf[idx]);
            let rad = if kind == 3 { 1isize } else { 2isize };
            let denom = if kind == 3 { 1.6f32 } else { 3.0f32 };
            let (mut sx, mut sy, mut sw) = (0.0f32, 0.0f32, 0.0f32);
            for dy in -rad..=rad {
                let ny = cy + dy;
                if ny < 0 || ny >= h as isize {
                    continue;
                }
                let nrow = (ny as usize) * w;
                for dx in -rad..=rad {
                    let nx = cx + dx;
                    if nx < 0 || nx >= w as isize {
                        continue;
                    }
                    let nidx = nrow + (nx as usize);
                    if kept_crease[nidx] != 0 && abuf[nidx] == aid {
                        let w_g = (-(dx * dx + dy * dy) as f32 / denom).exp();
                        sx += c_pos_x[nidx] * w_g;
                        sy += c_pos_y[nidx] * w_g;
                        sw += w_g;
                    }
                }
            }
            if sw > 0.0 {
                next_x.push(sx / sw);
                next_y.push(sy / sw);
            } else {
                next_x.push(c_pos_x[idx]);
                next_y.push(c_pos_y[idx]);
            }
        }
        for (k, &idx) in crease_indices.iter().enumerate() {
            c_pos_x[idx] = next_x[k];
            c_pos_y[idx] = next_y[k];
        }
    }
    for &idx in &crease_indices {
        contour_pts.push(ContourPoint {
            x: c_pos_x[idx],
            y: c_pos_y[idx],
            aid: abuf[idx] as usize,
            strength: crease_str[idx] * 0.94,
            z: zbuf[idx],
            r_scale: crease_r_scale[idx],
        });
    }

    contour_pts
}

/// Render posed Skyrim 3D body meshes into a themed RGBA8 icon (auto camera, full supersampling).
pub fn render_skinned_scene(
    actors: &[PosedActor],
    female_meshes: &CharacterMeshSet,
    male_meshes: &CharacterMeshSet,
    bind_world: &HashMap<String, QsTransform>,
    size: usize,
    theme: MeshTheme,
) -> Vec<u8> {
    render_skinned_scene_ex(actors, female_meshes, male_meshes, bind_world, size, theme, None, false).0
}

/// Extended renderer supporting interactive camera orbit overrides and fast 1x-SS preview mode.
/// Returns `(rgba_pixels, effective_camera_angles)`.
#[allow(clippy::too_many_arguments)]
pub fn render_skinned_scene_ex(
    actors: &[PosedActor],
    female_meshes: &CharacterMeshSet,
    male_meshes: &CharacterMeshSet,
    bind_world: &HashMap<String, QsTransform>,
    size: usize,
    theme: MeshTheme,
    camera_override: Option<CameraOverride>,
    fast_preview: bool,
) -> (Vec<u8>, CameraOverride) {
    render_skinned_scene_with_props(
        actors,
        female_meshes,
        male_meshes,
        bind_world,
        &[],
        None,
        size,
        theme,
        camera_override,
        fast_preview,
        false,
        false,
        None,
        None,
        None,
        None,
        true,
        true,
    )
}

/// Full renderer supporting interactive camera overrides, fast 1x-SS previews, AnimObject props,
/// optional in-game Skyrim furniture (`(mesh, scene_offset)`), bottom-left stacked Climax + Magic
/// badges, top-left OStimNet intent badge, top-right Animation Pack logo badge, right-stacked
/// primary/secondary activity badges, body-focused Auto Camera framing (`auto_body_focus`),
/// and per-scene schlong visibility (`show_schlong`).
/// Each item in `extra_props` is `(&AnimObjectMesh, owner_actor_idx)`.
#[allow(clippy::too_many_arguments)]
pub fn render_skinned_scene_with_props(
    actors: &[PosedActor],
    female_meshes: &CharacterMeshSet,
    male_meshes: &CharacterMeshSet,
    bind_world: &HashMap<String, QsTransform>,
    extra_props: &[(&AnimObjectMesh, usize)],
    furniture: Option<(&FurnitureMesh, [f32; 4])>,
    size: usize,
    theme: MeshTheme,
    camera_override: Option<CameraOverride>,
    fast_preview: bool,
    show_magic_badge: bool,
    show_climax_badge: bool,
    intent_badge: Option<IntentBadge>,
    activity_badge: Option<ActivityBadge>,
    secondary_activity_badge: Option<ActivityBadge>,
    pack_badge: Option<&PackBadgeIcon>,
    auto_body_focus: bool,
    show_schlong: bool,
) -> (Vec<u8>, CameraOverride) {
    let (rgba, eff_cam, _) = render_skinned_scene_with_props_and_world_camera(
        actors,
        female_meshes,
        male_meshes,
        bind_world,
        extra_props,
        furniture,
        size,
        theme,
        camera_override,
        None,
        fast_preview,
        show_magic_badge,
        show_climax_badge,
        intent_badge,
        activity_badge,
        secondary_activity_badge,
        pack_badge,
        auto_body_focus,
        show_schlong,
    );
    (rgba, eff_cam)
}

/// Variant of `render_skinned_scene_with_props` that also accepts an optional tripod-locked
/// `WorldCamera` and returns the resolved `WorldCamera` used for rasterization.
/// When `fixed_world_camera` is `Some((cam, eff))`, per-frame auto-camera selection and
/// bounding-box reframing are skipped so animation playback stays completely stable.
#[allow(clippy::too_many_arguments)]
pub fn render_skinned_scene_with_props_and_world_camera(
    actors: &[PosedActor],
    female_meshes: &CharacterMeshSet,
    male_meshes: &CharacterMeshSet,
    bind_world: &HashMap<String, QsTransform>,
    extra_props: &[(&AnimObjectMesh, usize)],
    furniture: Option<(&FurnitureMesh, [f32; 4])>,
    size: usize,
    theme: MeshTheme,
    camera_override: Option<CameraOverride>,
    fixed_world_camera: Option<(WorldCamera, CameraOverride)>,
    fast_preview: bool,
    show_magic_badge: bool,
    show_climax_badge: bool,
    intent_badge: Option<IntentBadge>,
    activity_badge: Option<ActivityBadge>,
    secondary_activity_badge: Option<ActivityBadge>,
    pack_badge: Option<&PackBadgeIcon>,
    auto_body_focus: bool,
    show_schlong: bool,
) -> (Vec<u8>, CameraOverride, Option<WorldCamera>) {
    render_skinned_scene_with_style(
        actors,
        female_meshes,
        male_meshes,
        bind_world,
        extra_props,
        furniture,
        size,
        theme,
        None,
        camera_override,
        fixed_world_camera,
        fast_preview,
        show_magic_badge,
        show_climax_badge,
        intent_badge,
        activity_badge,
        secondary_activity_badge,
        pack_badge,
        auto_body_focus,
        show_schlong,
    )
}

/// Render a posed scene using either a built-in `MeshTheme` or an optional user-defined `CustomStyleSpec`.
#[allow(clippy::too_many_arguments)]
pub fn render_skinned_scene_with_style(
    actors: &[PosedActor],
    female_meshes: &CharacterMeshSet,
    male_meshes: &CharacterMeshSet,
    bind_world: &HashMap<String, QsTransform>,
    extra_props: &[(&AnimObjectMesh, usize)],
    furniture: Option<(&FurnitureMesh, [f32; 4])>,
    size: usize,
    theme: MeshTheme,
    custom_style: Option<&CustomStyleSpec>,
    camera_override: Option<CameraOverride>,
    fixed_world_camera: Option<(WorldCamera, CameraOverride)>,
    fast_preview: bool,
    show_magic_badge: bool,
    show_climax_badge: bool,
    intent_badge: Option<IntentBadge>,
    activity_badge: Option<ActivityBadge>,
    secondary_activity_badge: Option<ActivityBadge>,
    pack_badge: Option<&PackBadgeIcon>,
    auto_body_focus: bool,
    show_schlong: bool,
) -> (Vec<u8>, CameraOverride, Option<WorldCamera>) {
    render_skinned_scene_with_style_and_actor_colors(
        actors,
        female_meshes,
        male_meshes,
        bind_world,
        extra_props,
        furniture,
        size,
        theme,
        custom_style,
        None,
        camera_override,
        fixed_world_camera,
        fast_preview,
        show_magic_badge,
        show_climax_badge,
        intent_badge,
        activity_badge,
        secondary_activity_badge,
        pack_badge,
        auto_body_focus,
        show_schlong,
    )
}

/// Render a posed scene with optional `CustomStyleSpec` and optional per-sex / per-actor color overrides.
#[allow(clippy::too_many_arguments)]
pub fn render_skinned_scene_with_style_and_actor_colors(
    actors: &[PosedActor],
    female_meshes: &CharacterMeshSet,
    male_meshes: &CharacterMeshSet,
    bind_world: &HashMap<String, QsTransform>,
    extra_props: &[(&AnimObjectMesh, usize)],
    furniture: Option<(&FurnitureMesh, [f32; 4])>,
    size: usize,
    theme: MeshTheme,
    custom_style: Option<&CustomStyleSpec>,
    actor_colors: Option<&ActorColorOverrides>,
    camera_override: Option<CameraOverride>,
    fixed_world_camera: Option<(WorldCamera, CameraOverride)>,
    fast_preview: bool,
    show_magic_badge: bool,
    show_climax_badge: bool,
    intent_badge: Option<IntentBadge>,
    activity_badge: Option<ActivityBadge>,
    secondary_activity_badge: Option<ActivityBadge>,
    pack_badge: Option<&PackBadgeIcon>,
    auto_body_focus: bool,
    show_schlong: bool,
) -> (Vec<u8>, CameraOverride, Option<WorldCamera>) {
    let needs_normals = theme.needs_normals();
    let mut posed_meshes: Vec<PosedMesh> =
        Vec::with_capacity(actors.len() * 6 + extra_props.len() * 2 + 2);
    for a in actors {
        let mset = match a.sex {
            Sex::Male => male_meshes,
            Sex::Female | Sex::Unknown => female_meshes,
        };
        let render_schlong = show_schlong && mset.shapes.iter().any(|s| s.is_schlong);
        for sh in &mset.shapes {
            if sh.is_schlong && !render_schlong {
                continue;
            }
            match sh.groin_variant {
                GroinVariant::Always => {}
                GroinVariant::OnlyWithSchlong if !render_schlong => continue,
                GroinVariant::OnlyWithoutSchlong if render_schlong => continue,
                _ => {}
            }
            posed_meshes.push(skin_shape(sh, a, bind_world, Vec3::ONE, needs_normals));
        }
        if let Some(skull) = build_skull_filler_mesh(a, a.sex == Sex::Male, needs_normals) {
            posed_meshes.push(skull);
        }
        if a.sex != Sex::Male {
            if let Some(hair) = build_female_hair_mesh(a, needs_normals) {
                posed_meshes.push(hair);
            }
        }
    }

    // Attach AnimObject props with unique contour IDs starting at `actors.len()`
    let mut prop_count = 0usize;
    for &(prop_mesh, owner_idx) in extra_props {
        if let Some(owner) = actors.get(owner_idx) {
            let prop_aid = actors.len() + prop_count;
            let pms = pose_anim_object(prop_mesh, owner, bind_world, prop_aid, needs_normals);
            if !pms.is_empty() {
                posed_meshes.extend(pms);
                prop_count += 1;
            }
        }
    }

    // Attach optional Skyrim in-game furniture with its own architectural palette slot
    let mut furn_count = 0usize;
    if let Some((furn_mesh, scene_offset)) = furniture {
        let furn_aid = actors.len() + prop_count;
        let fms = pose_furniture_mesh(furn_mesh, scene_offset, furn_aid, needs_normals);
        if !fms.is_empty() {
            posed_meshes.extend(fms);
            furn_count = 1;
        }
    }

    if posed_meshes.is_empty() {
        return (
            vec![0u8; size * size * 4],
            fixed_world_camera
                .map(|(_, eff)| eff)
                .or(camera_override)
                .unwrap_or_default(),
            fixed_world_camera.map(|(cam, _)| cam),
        );
    }

    let force_include_feet = matches!(activity_badge, Some(ActivityBadge::Footjob))
        || matches!(secondary_activity_badge, Some(ActivityBadge::Footjob));
    let (cam, effective_cam) = if let Some((fixed_cam, fixed_eff)) = fixed_world_camera {
        (fixed_cam, fixed_eff)
    } else {
        match camera_override {
            Some(ov) if ov.auto_frame => {
                let az = ov.azimuth_deg.to_radians();
                let el = ov.elevation_deg.clamp(-75.0, 75.0).to_radians();
                let (zoom, pan_x, pan_y) = if auto_body_focus {
                    compute_body_focus_framing(&posed_meshes, actors, az, el, force_include_feet)
                } else {
                    (1.0, 0.0, 0.0)
                };
                let eff = CameraOverride {
                    azimuth_deg: ov.azimuth_deg,
                    elevation_deg: ov.elevation_deg,
                    zoom,
                    pan_x,
                    pan_y,
                    auto_frame: true,
                };
                (frame_camera_for_angles(&posed_meshes, az, el, zoom, pan_x, pan_y), eff)
            }
            Some(ov) => (
                frame_camera_for_angles(
                    &posed_meshes,
                    ov.azimuth_deg.to_radians(),
                    ov.elevation_deg.clamp(-75.0, 75.0).to_radians(),
                    ov.zoom,
                    ov.pan_x,
                    ov.pan_y,
                ),
                ov,
            ),
            None => choose_mesh_camera(&posed_meshes, actors, auto_body_focus, force_include_feet),
        }
    };

    // Supersample to >=512 internal for final icon output; 1x SS for real-time interactive 3D viewport scrubbing
    let ss = if fast_preview {
        1usize
    } else if size <= 128 {
        4usize
    } else if size <= 256 {
        2usize
    } else {
        1usize
    };
    let (w, h) = (size * ss, size * ss);
    let n_pix = w * h;

    let mut zbuf = vec![f32::MAX; n_pix];
    let mut nbuf = if needs_normals { vec![Vec3::ZERO; n_pix] } else { Vec::new() };
    let mut abuf = vec![-1i16; n_pix];
    let mut pbuf = vec![BodyZone::Prop as u8; n_pix];

    let inv_ext = 1.0 / cam.half_extent;
    let (wf, hf) = (w as f32, h as f32);

    // Fast incremental edge-equation software triangle rasterizer
    for mesh in &posed_meshes {
        let aid = mesh.actor_index as i16;
        let def_zone = mesh.default_zone as u8;
        let proj: Vec<(f32, f32, f32)> = mesh
            .positions
            .iter()
            .map(|&p| {
                let (u, v, z) = cam.project(p);
                (((u * inv_ext) * 0.5 + 0.5) * wf, (0.5 - (v * inv_ext) * 0.5) * hf, z)
            })
            .collect();
        let cnrm: Vec<Vec3> = if needs_normals {
            mesh.normals.iter().map(|&n| cam.project_normal(n)).collect()
        } else {
            Vec::new()
        };

        for (ti, &[i0, i1, i2]) in mesh.triangles.iter().enumerate() {
            let tri_zone = mesh.tri_zones.get(ti).copied().unwrap_or(def_zone);
            let (v0, v1, v2) = (proj[i0 as usize], proj[i1 as usize], proj[i2 as usize]);
            let area = (v1.0 - v0.0) * (v2.1 - v0.1) - (v2.0 - v0.0) * (v1.1 - v0.1);
            if area.abs() < 1e-4 {
                continue;
            }
            let sign = if area > 0.0 { 1.0f32 } else { -1.0f32 };
            let inv_area = 1.0 / area.abs();

            let min_x = v0.0.min(v1.0).min(v2.0).floor().max(0.0) as usize;
            let max_x = v0.0.max(v1.0).max(v2.0).ceil().min(wf - 1.0) as usize;
            let min_y = v0.1.min(v1.1).min(v2.1).floor().max(0.0) as usize;
            let max_y = v0.1.max(v1.1).max(v2.1).ceil().min(hf - 1.0) as usize;
            if min_x > max_x || min_y > max_y {
                continue;
            }

            // Linear edge steps (multiplied by `sign` so inside is always e0 >= 0 && e1 >= 0 && e2 >= 0)
            let a0 = (v1.1 - v2.1) * sign;
            let b0 = (v2.0 - v1.0) * sign;
            let a1 = (v2.1 - v0.1) * sign;
            let b1 = (v0.0 - v2.0) * sign;
            let a2 = (v0.1 - v1.1) * sign;
            let b2 = (v1.0 - v0.0) * sign;

            let fx0 = min_x as f32 + 0.5;
            let fy0 = min_y as f32 + 0.5;
            let mut row_e0 = ((v1.0 - fx0) * (v2.1 - fy0) - (v2.0 - fx0) * (v1.1 - fy0)) * sign;
            let mut row_e1 = ((v2.0 - fx0) * (v0.1 - fy0) - (v0.0 - fx0) * (v2.1 - fy0)) * sign;
            let mut row_e2 = ((v0.0 - fx0) * (v1.1 - fy0) - (v1.0 - fx0) * (v0.1 - fy0)) * sign;

            if needs_normals {
                let (n0, n1, n2) = (cnrm[i0 as usize], cnrm[i1 as usize], cnrm[i2 as usize]);
                for py in min_y..=max_y {
                    let (mut e0, mut e1, mut e2) = (row_e0, row_e1, row_e2);
                    let row = py * w;
                    for px in min_x..=max_x {
                        if e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0 {
                            let w0 = e0 * inv_area;
                            let w1 = e1 * inv_area;
                            let w2 = 1.0 - w0 - w1;
                            let z = w0 * v0.2 + w1 * v1.2 + w2 * v2.2;
                            let idx = row + px;
                            if z < zbuf[idx] {
                                zbuf[idx] = z;
                                let mut n = n0.scale(w0).add(n1.scale(w1)).add(n2.scale(w2)).normalize();
                                if n.z < 0.0 {
                                    n = n.scale(-1.0);
                                }
                                nbuf[idx] = n;
                                abuf[idx] = aid;
                                pbuf[idx] = tri_zone;
                            }
                        }
                        e0 += a0;
                        e1 += a1;
                        e2 += a2;
                    }
                    row_e0 += b0;
                    row_e1 += b1;
                    row_e2 += b2;
                }
            } else {
                for py in min_y..=max_y {
                    let (mut e0, mut e1, mut e2) = (row_e0, row_e1, row_e2);
                    let row = py * w;
                    for px in min_x..=max_x {
                        if e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0 {
                            let w0 = e0 * inv_area;
                            let w1 = e1 * inv_area;
                            let z = w0 * v0.2 + w1 * v1.2 + (1.0 - w0 - w1) * v2.2;
                            let idx = row + px;
                            if z < zbuf[idx] {
                                zbuf[idx] = z;
                                abuf[idx] = aid;
                                pbuf[idx] = tri_zone;
                            }
                        }
                        e0 += a0;
                        e1 += a1;
                        e2 += a2;
                    }
                    row_e0 += b0;
                    row_e1 += b1;
                    row_e2 += b2;
                }
            }
        }
    }

    // Build per-actor + per-prop + furniture theme palettes
    let (mut f_cnt, mut m_cnt) = (0usize, 0usize);
    let total_ids = actors.len() + prop_count + furn_count;
    let mut palettes = Vec::with_capacity(total_ids);
    let mut fill_palettes = Vec::with_capacity(total_ids);
    if let Some(spec) = custom_style {
        let m_pri = parse_hex_rgb(&spec.male_primary, [0.41, 0.66, 1.0]);
        let m_sec = parse_hex_rgb(&spec.male_secondary, [0.22, 0.44, 0.85]);
        let f_pri = parse_hex_rgb(&spec.female_primary, [0.91, 0.35, 0.77]);
        let f_sec = parse_hex_rgb(&spec.female_secondary, [0.68, 0.18, 0.56]);
        let p_col = parse_hex_rgb(&spec.prop_color, [0.92, 0.78, 0.42]);
        let u_col = parse_hex_rgb(&spec.furniture_color, [0.52, 0.48, 0.44]);
        let lighten = |c: [f32; 3], amt: f32| -> [f32; 3] {
            [
                c[0] + (1.0 - c[0]) * amt,
                c[1] + (1.0 - c[1]) * amt,
                c[2] + (1.0 - c[2]) * amt,
            ]
        };
        let darken = |c: [f32; 3], mul: f32| -> [f32; 3] { [c[0] * mul, c[1] * mul, c[2] * mul] };
        for a in actors {
            let (base_p, base_s, rank) = match a.sex {
                Sex::Male => {
                    let r = m_cnt;
                    m_cnt += 1;
                    (m_pri, m_sec, r)
                }
                Sex::Female | Sex::Unknown => {
                    let r = f_cnt;
                    f_cnt += 1;
                    (f_pri, f_sec, r)
                }
            };
            let pri = shift_rgb_for_rank(base_p, rank);
            let sec = shift_rgb_for_rank(base_s, rank);
            palettes.push((lighten(pri, 0.65), pri, sec));
            fill_palettes.push((pri, sec));
        }
        for _ in 0..prop_count {
            palettes.push((lighten(p_col, 0.55), p_col, darken(p_col, 0.75)));
            fill_palettes.push((p_col, darken(p_col, 0.76)));
        }
        for _ in 0..furn_count {
            palettes.push((lighten(u_col, 0.45), u_col, darken(u_col, 0.72)));
            fill_palettes.push((u_col, darken(u_col, 0.72)));
        }
    } else {
        for a in actors {
            let rank = match a.sex {
                Sex::Male => {
                    let r = m_cnt;
                    m_cnt += 1;
                    r
                }
                Sex::Female | Sex::Unknown => {
                    let r = f_cnt;
                    f_cnt += 1;
                    r
                }
            };
            let override_rgb = actor_colors.and_then(|ov| {
                if let Some(exact) = ov.per_actor.get(a.actor_index).copied().flatten() {
                    Some(exact)
                } else {
                    let sex_col = match a.sex {
                        Sex::Male => ov.male,
                        Sex::Female | Sex::Unknown => ov.female,
                    };
                    sex_col.map(|c| shift_rgb_for_rank(c, rank))
                }
            });
            if let Some(c) = override_rgb {
                let core = [
                    c[0] + (1.0 - c[0]) * 0.65,
                    c[1] + (1.0 - c[1]) * 0.65,
                    c[2] + (1.0 - c[2]) * 0.65,
                ];
                let bloom = [c[0] * 0.75, c[1] * 0.75, c[2] * 0.75];
                let bot = [c[0] * 0.72, c[1] * 0.72, c[2] * 0.72];
                palettes.push((core, c, bloom));
                fill_palettes.push((c, bot));
            } else {
                palettes.push(theme_tube_palette(theme, a.sex, rank));
                fill_palettes.push(theme_fill_palette(theme, a.sex, rank));
            }
        }
        for _ in 0..prop_count {
            palettes.push(prop_tube_palette(theme));
            fill_palettes.push(prop_fill_palette(theme));
        }
        for _ in 0..furn_count {
            palettes.push(furniture_tube_palette(theme));
            fill_palettes.push(furniture_fill_palette(theme));
        }
    }

    let mut hi_rgba = vec![[0.0f32; 4]; n_pix];

    if theme == MeshTheme::Shaded && custom_style.is_none() {
        let light = Vec3::new(-0.35, 0.55, 0.76).normalize();
        for idx in 0..n_pix {
            let aid = abuf[idx];
            if aid < 0 {
                hi_rgba[idx] = [0.09, 0.095, 0.12, 1.0];
            } else {
                let n = nbuf[idx];
                let ndl = n.dot(light).max(0.0);
                let rim = (1.0 - n.z.clamp(0.0, 1.0)).powf(2.5);
                let (_, neon, _) = palettes[aid as usize];
                let shade = 0.25 + 0.65 * ndl + 0.25 * rim;
                hi_rgba[idx] = [
                    (neon[0] * shade).clamp(0.0, 1.0),
                    (neon[1] * shade).clamp(0.0, 1.0),
                    (neon[2] * shade).clamp(0.0, 1.0),
                    1.0,
                ];
            }
        }
    } else {
        let contour_pts = extract_smooth_contours(&abuf, &zbuf, &nbuf, &pbuf, w, h, total_ids, cam.half_extent);
        if let Some(spec) = custom_style {
            match spec.mode {
                CustomStyleMode::LuminousTubes => {
                    shade_custom_luminous_tubes(&contour_pts, &abuf, &palettes, w, h, size, spec, &mut hi_rgba);
                }
                CustomStyleMode::VectorInk => {
                    shade_custom_vector_ink(&contour_pts, &abuf, &palettes, w, h, size, spec, &mut hi_rgba);
                }
                CustomStyleMode::SolidOutlined => {
                    shade_custom_solid_outlined(&contour_pts, &abuf, &nbuf, &fill_palettes, w, h, size, spec, &mut hi_rgba);
                }
            }
        } else {
            match theme {
                MeshTheme::Neon | MeshTheme::SkyrimGold => {
                    shade_luminous_tubes(&contour_pts, &abuf, &palettes, w, h, size, theme, &mut hi_rgba);
                }
                MeshTheme::MinimalWhite | MeshTheme::Parchment => {
                    shade_vector_ink(&contour_pts, &abuf, &palettes, w, h, size, theme, &mut hi_rgba);
                }
                MeshTheme::Ostim | MeshTheme::Clay => {
                    shade_solid_outlined(&contour_pts, &abuf, &nbuf, &fill_palettes, w, h, size, theme, &mut hi_rgba);
                }
                MeshTheme::Shaded => unreachable!(),
            }
        }
    }

    let badge_theme = if let Some(spec) = custom_style {
        if spec.light_bg {
            MeshTheme::Parchment
        } else {
            match spec.mode {
                CustomStyleMode::SolidOutlined => MeshTheme::Ostim,
                CustomStyleMode::LuminousTubes => MeshTheme::Neon,
                CustomStyleMode::VectorInk => MeshTheme::MinimalWhite,
            }
        }
    } else {
        theme
    };

    if theme != MeshTheme::Shaded || custom_style.is_some() {
        // Top-left: Mood / Intent
        if let Some(intent) = intent_badge {
            draw_intent_badge(&mut hi_rgba, w, h, badge_theme, intent);
        }
        // Top-right: Animation Pack logo badge
        if let Some(pack_icon) = pack_badge {
            draw_pack_badge(&mut hi_rgba, w, h, badge_theme, pack_icon);
        }
        // Bottom-left (stacked): Climax at slot 0; Magic at slot 0 (or slot 1 above Climax)
        if show_climax_badge {
            draw_climax_badge(&mut hi_rgba, w, h, badge_theme);
        }
        if show_magic_badge {
            let magic_slot = if show_climax_badge { 1 } else { 0 };
            draw_magic_sparkles_badge(&mut hi_rgba, w, h, badge_theme, magic_slot);
        }
        // Bottom-right (stacked): Primary Activity at slot 0; Secondary Activity at slot 1
        if let Some(activity) = activity_badge {
            draw_activity_badge(&mut hi_rgba, w, h, badge_theme, activity, 0);
        }
        if let Some(sec_activity) = secondary_activity_badge {
            if Some(sec_activity) != activity_badge {
                let slot = if activity_badge.is_some() { 1 } else { 0 };
                draw_activity_badge(&mut hi_rgba, w, h, badge_theme, sec_activity, slot);
            }
        }
    }

    // Box-filter downsample supersampled buffer to final `size x size` RGBA8
    let mut out = vec![0u8; size * size * 4];
    let inv = 255.0 / ((ss * ss) as f32);
    for y in 0..size {
        for x in 0..size {
            let dst = (y * size + x) * 4;
            let mut acc = [0.0f32; 4];
            for dy in 0..ss {
                let row = (y * ss + dy) * w + x * ss;
                for dx in 0..ss {
                    let p = hi_rgba[row + dx];
                    acc[0] += p[0];
                    acc[1] += p[1];
                    acc[2] += p[2];
                    acc[3] += p[3];
                }
            }
            for c in 0..4 {
                out[dst + c] = (acc[c] * inv).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    (out, effective_cam, Some(cam))
}

fn shade_luminous_tubes(
    contour_pts: &[ContourPoint],
    abuf: &[i16],
    palettes: &[([f32; 3], [f32; 3], [f32; 3])],
    w: usize,
    h: usize,
    size: usize,
    theme: MeshTheme,
    hi_rgba: &mut [[f32; 4]],
) {
    let n_pix = w * h;
    let is_gold = theme == MeshTheme::SkyrimGold;
    let r_tube_base = if size <= 128 {
        (w as f32) * if is_gold { 0.0058 } else { 0.0062 }
    } else {
        (w as f32) * if is_gold { 0.0052 } else { 0.0055 }
    };

    let mut best_neon_w = vec![0.0f32; n_pix];
    let mut best_core_w = vec![0.0f32; n_pix];
    let mut best_aid = vec![-1i16; n_pix];
    let mut best_z = vec![f32::MAX; n_pix];

    for pt in contour_pts {
        let r_tube = r_tube_base * pt.r_scale;
        let max_r = r_tube * 1.9;
        let max_d2 = max_r * max_r;
        let splat_r = max_r.ceil() as isize;
        let inv_core2 = 1.0 / ((r_tube * 0.46) * (r_tube * 0.46));
        let inv_neon2 = 1.0 / ((r_tube * 0.98) * (r_tube * 0.98));

        let x0 = (pt.x.floor() as isize - splat_r).max(0) as usize;
        let x1 = (pt.x.ceil() as isize + splat_r).min((w - 1) as isize) as usize;
        let y0 = (pt.y.floor() as isize - splat_r).max(0) as usize;
        let y1 = (pt.y.ceil() as isize + splat_r).min((h - 1) as isize) as usize;
        for py in y0..=y1 {
            let dy = py as f32 - pt.y;
            let dy2 = dy * dy;
            let row = py * w;
            for px in x0..=x1 {
                let dx = px as f32 - pt.x;
                let d2 = dx * dx + dy2;
                if d2 > max_d2 {
                    continue;
                }
                let nw = (-d2 * inv_neon2).exp() * pt.strength;
                if nw < 0.015 {
                    continue;
                }
                let cw = (-d2 * inv_core2).exp() * pt.strength;
                let idx = row + px;
                let cur_aid = best_aid[idx];
                if cur_aid < 0 || cur_aid == pt.aid as i16 {
                    if nw > best_neon_w[idx] {
                        best_neon_w[idx] = nw;
                        best_aid[idx] = pt.aid as i16;
                        best_z[idx] = pt.z;
                    }
                    if cw > best_core_w[idx] {
                        best_core_w[idx] = cw;
                    }
                } else {
                    let front_bias = if pt.z < best_z[idx] - 1.8 {
                        1.40
                    } else if pt.z > best_z[idx] + 1.8 {
                        0.70
                    } else {
                        1.0
                    };
                    if nw * front_bias > best_neon_w[idx] {
                        best_neon_w[idx] = nw;
                        best_core_w[idx] = cw;
                        best_aid[idx] = pt.aid as i16;
                        best_z[idx] = pt.z;
                    }
                }
            }
        }
    }

    let mut core_buf = vec![[0.0f32; 3]; n_pix];
    let mut glow_src = vec![[0.0f32; 3]; n_pix];
    let core_mix = if is_gold { 0.62 } else { 0.82 };
    for idx in 0..n_pix {
        let aid = best_aid[idx];
        if aid < 0 {
            continue;
        }
        let jacket = best_neon_w[idx].powf(0.88);
        let hot = best_core_w[idx].powf(1.10);
        let (core, neon, bloom) = palettes[aid as usize];
        for c in 0..3 {
            let tube = neon[c] * (1.0 - hot * core_mix) + core[c] * (hot * core_mix);
            core_buf[idx][c] = tube * jacket;
            glow_src[idx][c] = bloom[c] * jacket;
        }
    }

    let sigma_in = (w as f32) * if is_gold { 0.0075 } else { 0.0095 };
    let sigma_out = (w as f32) * if is_gold { 0.022 } else { 0.030 };
    let inner_glow = gaussian_blur_rgb(&glow_src, w, h, sigma_in.max(1.8));
    let outer_glow = gaussian_blur_rgb(&glow_src, w, h, sigma_out.max(5.5));

    let bg = if is_gold { [0.072f32, 0.075, 0.090] } else { [0.078f32, 0.082, 0.102] };
    let (g_out_k, g_in_k) = if is_gold { (0.55f32, 0.68f32) } else { (0.90f32, 1.12f32) };

    for idx in 0..n_pix {
        let is_inside = abuf[idx] >= 0;
        let dim_out = if is_inside { 0.44 } else { 1.0 };
        let dim_in = if is_inside { 0.76 } else { 1.0 };
        let body_lift = if is_gold && is_inside { 0.024 } else { 0.0 };
        for c in 0..3 {
            let raw_glow = outer_glow[idx][c] * g_out_k * dim_out + inner_glow[idx][c] * g_in_k * dim_in;
            let sat_glow = raw_glow / (1.0 + raw_glow * 0.72);
            let v = bg[c] + body_lift + sat_glow + core_buf[idx][c] * 1.18;
            hi_rgba[idx][c] = (v / (1.0 + v * 0.10)).clamp(0.0, 1.0);
        }
        hi_rgba[idx][3] = 1.0;
    }
}

fn shade_vector_ink(
    contour_pts: &[ContourPoint],
    abuf: &[i16],
    palettes: &[([f32; 3], [f32; 3], [f32; 3])],
    w: usize,
    h: usize,
    size: usize,
    theme: MeshTheme,
    hi_rgba: &mut [[f32; 4]],
) {
    let n_pix = w * h;
    let is_parchment = theme == MeshTheme::Parchment;
    let r_stroke_base = if size <= 128 { (w as f32) * 0.0064 } else { (w as f32) * 0.0052 };
    let aa = (w as f32 * 0.0022).max(1.0);
    let inv_2aa = 0.5 / aa;

    let mut best_cov = vec![0.0f32; n_pix];
    let mut best_aid = vec![-1i16; n_pix];
    let mut best_z = vec![f32::MAX; n_pix];

    for pt in contour_pts {
        let r_s = r_stroke_base * pt.r_scale;
        let max_r = r_s + aa;
        let max_d2 = max_r * max_r;
        let splat_r = max_r.ceil() as isize;
        let x0 = (pt.x.floor() as isize - splat_r).max(0) as usize;
        let x1 = (pt.x.ceil() as isize + splat_r).min((w - 1) as isize) as usize;
        let y0 = (pt.y.floor() as isize - splat_r).max(0) as usize;
        let y1 = (pt.y.ceil() as isize + splat_r).min((h - 1) as isize) as usize;
        for py in y0..=y1 {
            let dy = py as f32 - pt.y;
            let dy2 = dy * dy;
            let row = py * w;
            for px in x0..=x1 {
                let dx = px as f32 - pt.x;
                let d2 = dx * dx + dy2;
                if d2 >= max_d2 {
                    continue;
                }
                let t = ((max_r - d2.sqrt()) * inv_2aa).clamp(0.0, 1.0);
                let cov = t * t * (3.0 - 2.0 * t) * pt.strength;
                let idx = row + px;
                let cur_aid = best_aid[idx];
                if cur_aid < 0 || cur_aid == pt.aid as i16 {
                    if cov > best_cov[idx] {
                        best_cov[idx] = cov;
                        best_aid[idx] = pt.aid as i16;
                        best_z[idx] = pt.z;
                    }
                } else {
                    let front_bias = if pt.z < best_z[idx] - 1.5 {
                        1.50
                    } else if pt.z > best_z[idx] + 1.5 {
                        0.65
                    } else {
                        1.0
                    };
                    if cov * front_bias > best_cov[idx] {
                        best_cov[idx] = cov;
                        best_aid[idx] = pt.aid as i16;
                        best_z[idx] = pt.z;
                    }
                }
            }
        }
    }

    let (wf_f, hf_f) = (w as f32, h as f32);
    for py in 0..h {
        let ny = (py as f32 / hf_f) * 2.0 - 1.0;
        let row = py * w;
        for px in 0..w {
            let idx = row + px;
            let aid = abuf[idx];
            let mut col = if is_parchment {
                let nx = (px as f32 / wf_f) * 2.0 - 1.0;
                let vig = (nx * nx + ny * ny).sqrt().min(1.414) / 1.414;
                let hash = (((px * 73856093) ^ (py * 19349663)) & 255) as f32 / 255.0 - 0.5;
                let grain = hash * 0.018;
                let base = [
                    0.885 - vig * 0.115 + grain,
                    0.830 - vig * 0.125 + grain,
                    0.690 - vig * 0.135 + grain,
                ];
                if aid >= 0 {
                    let (_, ink, _) = palettes[aid as usize];
                    [
                        base[0] * 0.89 + ink[0] * 0.11,
                        base[1] * 0.89 + ink[1] * 0.11,
                        base[2] * 0.89 + ink[2] * 0.11,
                    ]
                } else {
                    base
                }
            } else {
                let base = [0.082f32, 0.086, 0.102];
                if aid >= 0 {
                    let (_, stroke, _) = palettes[aid as usize];
                    [
                        base[0] + stroke[0] * 0.045,
                        base[1] + stroke[1] * 0.045,
                        base[2] + stroke[2] * 0.045,
                    ]
                } else {
                    base
                }
            };

            let s_aid = best_aid[idx];
            if s_aid >= 0 && best_cov[idx] > 0.0 {
                let (_, stroke_col, _) = palettes[s_aid as usize];
                let a = best_cov[idx].clamp(0.0, 1.0);
                for c in 0..3 {
                    col[c] = col[c] * (1.0 - a) + stroke_col[c] * a;
                }
            }
            hi_rgba[idx] = [col[0].clamp(0.0, 1.0), col[1].clamp(0.0, 1.0), col[2].clamp(0.0, 1.0), 1.0];
        }
    }
}

fn shade_solid_outlined(
    contour_pts: &[ContourPoint],
    abuf: &[i16],
    nbuf: &[Vec3],
    fill_palettes: &[([f32; 3], [f32; 3])],
    w: usize,
    h: usize,
    size: usize,
    theme: MeshTheme,
    hi_rgba: &mut [[f32; 4]],
) {
    let n_pix = w * h;
    let is_ostim = theme == MeshTheme::Ostim;
    let r_out_base = if size <= 128 {
        (w as f32) * if is_ostim { 0.0058 } else { 0.0036 }
    } else {
        (w as f32) * if is_ostim { 0.0048 } else { 0.0030 }
    };
    let aa = (w as f32 * 0.0020).max(0.9);
    let inv_2aa = 0.5 / aa;

    let mut outline_cov = vec![0.0f32; n_pix];
    for pt in contour_pts {
        let r_s = r_out_base * pt.r_scale;
        let max_r = r_s + aa;
        let max_d2 = max_r * max_r;
        let splat_r = max_r.ceil() as isize;
        let x0 = (pt.x.floor() as isize - splat_r).max(0) as usize;
        let x1 = (pt.x.ceil() as isize + splat_r).min((w - 1) as isize) as usize;
        let y0 = (pt.y.floor() as isize - splat_r).max(0) as usize;
        let y1 = (pt.y.ceil() as isize + splat_r).min((h - 1) as isize) as usize;
        for py in y0..=y1 {
            let dy = py as f32 - pt.y;
            let dy2 = dy * dy;
            let row = py * w;
            for px in x0..=x1 {
                let dx = px as f32 - pt.x;
                let d2 = dx * dx + dy2;
                if d2 >= max_d2 {
                    continue;
                }
                let t = ((max_r - d2.sqrt()) * inv_2aa).clamp(0.0, 1.0);
                let cov = t * t * (3.0 - 2.0 * t) * pt.strength;
                let idx = row + px;
                if cov > outline_cov[idx] {
                    outline_cov[idx] = cov;
                }
            }
        }
    }

    let light_key = Vec3::new(-0.32, 0.52, 0.79).normalize();
    let light_fill = Vec3::new(0.60, -0.20, 0.77).normalize();
    let hf_f = h as f32;
    let border_px = (w / 64).max(2);
    let ink = [0.035f32, 0.038, 0.052];
    let outline_strength = if is_ostim { 0.96 } else { 0.72 };

    for py in 0..h {
        let vt = py as f32 / hf_f;
        let row = py * w;
        for px in 0..w {
            let idx = row + px;
            let aid = abuf[idx];
            let mut col = if aid < 0 {
                if is_ostim {
                    let is_border =
                        px < border_px || py < border_px || px >= w - border_px || py >= h - border_px;
                    if is_border {
                        [0.035, 0.038, 0.048]
                    } else {
                        [0.165 - vt * 0.115, 0.170 - vt * 0.118, 0.195 - vt * 0.130]
                    }
                } else {
                    [0.082, 0.086, 0.106]
                }
            } else {
                let (c_top, c_bot) = fill_palettes[aid as usize];
                let base = [
                    c_top[0] * (1.0 - vt) + c_bot[0] * vt,
                    c_top[1] * (1.0 - vt) + c_bot[1] * vt,
                    c_top[2] * (1.0 - vt) + c_bot[2] * vt,
                ];
                let n = nbuf[idx];
                let ndl = n.dot(light_key).max(0.0);
                let rim = (1.0 - n.z.clamp(0.0, 1.0)).powf(2.4);
                let shade = if is_ostim {
                    0.78 + 0.24 * ndl + 0.08 * rim
                } else {
                    let nfill = n.dot(light_fill).max(0.0);
                    0.32 + 0.56 * ndl + 0.16 * nfill + 0.22 * rim
                };
                [
                    (base[0] * shade).clamp(0.0, 1.0),
                    (base[1] * shade).clamp(0.0, 1.0),
                    (base[2] * shade).clamp(0.0, 1.0),
                ]
            };

            let oc = outline_cov[idx];
            if oc > 0.0 {
                let a = (oc * outline_strength).clamp(0.0, 1.0);
                for c in 0..3 {
                    col[c] = col[c] * (1.0 - a) + ink[c] * a;
                }
            }
            hi_rgba[idx] = [col[0].clamp(0.0, 1.0), col[1].clamp(0.0, 1.0), col[2].clamp(0.0, 1.0), 1.0];
        }
    }
}

fn shade_custom_luminous_tubes(
    contour_pts: &[ContourPoint],
    abuf: &[i16],
    palettes: &[([f32; 3], [f32; 3], [f32; 3])],
    w: usize,
    h: usize,
    size: usize,
    spec: &CustomStyleSpec,
    hi_rgba: &mut [[f32; 4]],
) {
    let n_pix = w * h;
    let width_mul = spec.outline_width.clamp(0.4, 2.0);
    let r_tube_base = (if size <= 128 {
        (w as f32) * 0.0060
    } else {
        (w as f32) * 0.0054
    }) * width_mul;

    let mut best_neon_w = vec![0.0f32; n_pix];
    let mut best_core_w = vec![0.0f32; n_pix];
    let mut best_aid = vec![-1i16; n_pix];
    let mut best_z = vec![f32::MAX; n_pix];

    for pt in contour_pts {
        let r_tube = r_tube_base * pt.r_scale;
        let max_r = r_tube * 1.9;
        let max_d2 = max_r * max_r;
        let inv_2sig_neon = 0.5 / (r_tube * r_tube);
        let r_core = r_tube * 0.42;
        let inv_2sig_core = 0.5 / (r_core * r_core);
        let splat_r = max_r.ceil() as isize;
        let x0 = (pt.x.floor() as isize - splat_r).max(0) as usize;
        let x1 = (pt.x.ceil() as isize + splat_r).min((w - 1) as isize) as usize;
        let y0 = (pt.y.floor() as isize - splat_r).max(0) as usize;
        let y1 = (pt.y.ceil() as isize + splat_r).min((h - 1) as isize) as usize;
        for py in y0..=y1 {
            let dy = py as f32 - pt.y;
            let dy2 = dy * dy;
            let row = py * w;
            for px in x0..=x1 {
                let dx = px as f32 - pt.x;
                let d2 = dx * dx + dy2;
                if d2 >= max_d2 {
                    continue;
                }
                let nw = (-d2 * inv_2sig_neon).exp() * pt.strength;
                let cw = (-d2 * inv_2sig_core).exp() * pt.strength;
                let idx = row + px;
                let cur_aid = best_aid[idx];
                if cur_aid < 0 || cur_aid == pt.aid as i16 {
                    if nw > best_neon_w[idx] {
                        best_neon_w[idx] = nw;
                        best_aid[idx] = pt.aid as i16;
                        best_z[idx] = pt.z;
                    }
                    if cw > best_core_w[idx] {
                        best_core_w[idx] = cw;
                    }
                } else {
                    let front_bias = if pt.z < best_z[idx] - 1.5 {
                        1.45
                    } else if pt.z > best_z[idx] + 1.5 {
                        0.68
                    } else {
                        1.0
                    };
                    if nw * front_bias > best_neon_w[idx] {
                        best_neon_w[idx] = nw;
                        best_core_w[idx] = cw;
                        best_aid[idx] = pt.aid as i16;
                        best_z[idx] = pt.z;
                    }
                }
            }
        }
    }

    let mut core_buf = vec![[0.0f32; 3]; n_pix];
    let mut glow_src = vec![[0.0f32; 3]; n_pix];
    let core_mix = 0.78f32;
    let line_mul = spec.outline_strength.clamp(0.15, 1.2);
    for idx in 0..n_pix {
        let aid = best_aid[idx];
        if aid < 0 {
            continue;
        }
        let jacket = best_neon_w[idx].powf(0.88) * line_mul;
        let hot = best_core_w[idx].powf(1.10);
        let (core, neon, bloom) = palettes[aid as usize];
        for c in 0..3 {
            let tube = neon[c] * (1.0 - hot * core_mix) + core[c] * (hot * core_mix);
            core_buf[idx][c] = tube * jacket;
            glow_src[idx][c] = bloom[c] * jacket;
        }
    }

    let glow_k = spec.glow_strength.clamp(0.0, 1.5);
    let sigma_in = (w as f32) * 0.0090;
    let sigma_out = (w as f32) * 0.028;
    let inner_glow = if glow_k > 0.01 {
        gaussian_blur_rgb(&glow_src, w, h, sigma_in.max(1.8))
    } else {
        vec![[0.0f32; 3]; n_pix]
    };
    let outer_glow = if glow_k > 0.01 {
        gaussian_blur_rgb(&glow_src, w, h, sigma_out.max(5.5))
    } else {
        vec![[0.0f32; 3]; n_pix]
    };

    let bg_top = parse_hex_rgb(&spec.bg_top, [0.078, 0.082, 0.102]);
    let bg_bot = parse_hex_rgb(&spec.bg_bottom, [0.055, 0.058, 0.075]);
    let border_col = spec
        .border_color
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| parse_hex_rgb(s, [0.035, 0.038, 0.048]));
    let border_px = (w / 64).max(2);
    let hf_f = h as f32;
    let g_out_k = 0.85 * glow_k;
    let g_in_k = 1.08 * glow_k;

    for py in 0..h {
        let vt = py as f32 / hf_f;
        let row = py * w;
        for px in 0..w {
            let idx = row + px;
            let is_border = border_col.is_some()
                && (px < border_px || py < border_px || px >= w - border_px || py >= h - border_px);
            if let (true, Some(bc)) = (is_border, border_col) {
                hi_rgba[idx] = [bc[0], bc[1], bc[2], 1.0];
                continue;
            }
            let is_inside = abuf[idx] >= 0;
            let dim_out = if is_inside { 0.46 } else { 1.0 };
            let dim_in = if is_inside { 0.78 } else { 1.0 };
            for c in 0..3 {
                let bg_c = bg_top[c] * (1.0 - vt) + bg_bot[c] * vt;
                let raw_glow = outer_glow[idx][c] * g_out_k * dim_out
                    + inner_glow[idx][c] * g_in_k * dim_in;
                let sat_glow = raw_glow / (1.0 + raw_glow * 0.72);
                let v = bg_c + sat_glow + core_buf[idx][c] * 1.18;
                hi_rgba[idx][c] = (v / (1.0 + v * 0.10)).clamp(0.0, 1.0);
            }
            hi_rgba[idx][3] = 1.0;
        }
    }
}

fn shade_custom_vector_ink(
    contour_pts: &[ContourPoint],
    abuf: &[i16],
    palettes: &[([f32; 3], [f32; 3], [f32; 3])],
    w: usize,
    h: usize,
    size: usize,
    spec: &CustomStyleSpec,
    hi_rgba: &mut [[f32; 4]],
) {
    let n_pix = w * h;
    let width_mul = spec.outline_width.clamp(0.4, 2.0);
    let r_stroke_base =
        (if size <= 128 { (w as f32) * 0.0064 } else { (w as f32) * 0.0052 }) * width_mul;
    let aa = (w as f32 * 0.0022).max(1.0);
    let inv_2aa = 0.5 / aa;

    let mut best_cov = vec![0.0f32; n_pix];
    let mut best_aid = vec![-1i16; n_pix];
    let mut best_z = vec![f32::MAX; n_pix];

    for pt in contour_pts {
        let r_s = r_stroke_base * pt.r_scale;
        let max_r = r_s + aa;
        let max_d2 = max_r * max_r;
        let splat_r = max_r.ceil() as isize;
        let x0 = (pt.x.floor() as isize - splat_r).max(0) as usize;
        let x1 = (pt.x.ceil() as isize + splat_r).min((w - 1) as isize) as usize;
        let y0 = (pt.y.floor() as isize - splat_r).max(0) as usize;
        let y1 = (pt.y.ceil() as isize + splat_r).min((h - 1) as isize) as usize;
        for py in y0..=y1 {
            let dy = py as f32 - pt.y;
            let dy2 = dy * dy;
            let row = py * w;
            for px in x0..=x1 {
                let dx = px as f32 - pt.x;
                let d2 = dx * dx + dy2;
                if d2 >= max_d2 {
                    continue;
                }
                let t = ((max_r - d2.sqrt()) * inv_2aa).clamp(0.0, 1.0);
                let cov = t * t * (3.0 - 2.0 * t) * pt.strength;
                let idx = row + px;
                let cur_aid = best_aid[idx];
                if cur_aid < 0 || cur_aid == pt.aid as i16 {
                    if cov > best_cov[idx] {
                        best_cov[idx] = cov;
                        best_aid[idx] = pt.aid as i16;
                        best_z[idx] = pt.z;
                    }
                } else {
                    let front_bias = if pt.z < best_z[idx] - 1.5 {
                        1.50
                    } else if pt.z > best_z[idx] + 1.5 {
                        0.65
                    } else {
                        1.0
                    };
                    if cov * front_bias > best_cov[idx] {
                        best_cov[idx] = cov;
                        best_aid[idx] = pt.aid as i16;
                        best_z[idx] = pt.z;
                    }
                }
            }
        }
    }

    let bg_top = parse_hex_rgb(&spec.bg_top, [0.082, 0.086, 0.102]);
    let bg_bot = parse_hex_rgb(&spec.bg_bottom, [0.062, 0.066, 0.082]);
    let border_col = spec
        .border_color
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| parse_hex_rgb(s, [0.035, 0.038, 0.048]));
    let border_px = (w / 64).max(2);
    let hf_f = h as f32;
    let stroke_str = spec.outline_strength.clamp(0.0, 1.0);
    let tint_amt = if spec.light_bg { 0.11 } else { 0.065 };

    for py in 0..h {
        let vt = py as f32 / hf_f;
        let row = py * w;
        for px in 0..w {
            let idx = row + px;
            let is_border = border_col.is_some()
                && (px < border_px || py < border_px || px >= w - border_px || py >= h - border_px);
            if let (true, Some(bc)) = (is_border, border_col) {
                hi_rgba[idx] = [bc[0], bc[1], bc[2], 1.0];
                continue;
            }
            let base = [
                bg_top[0] * (1.0 - vt) + bg_bot[0] * vt,
                bg_top[1] * (1.0 - vt) + bg_bot[1] * vt,
                bg_top[2] * (1.0 - vt) + bg_bot[2] * vt,
            ];
            let aid = abuf[idx];
            let mut col = if aid >= 0 {
                let (_, stroke, _) = palettes[aid as usize];
                [
                    base[0] * (1.0 - tint_amt) + stroke[0] * tint_amt,
                    base[1] * (1.0 - tint_amt) + stroke[1] * tint_amt,
                    base[2] * (1.0 - tint_amt) + stroke[2] * tint_amt,
                ]
            } else {
                base
            };

            let s_aid = best_aid[idx];
            if s_aid >= 0 && best_cov[idx] > 0.0 {
                let (_, stroke_col, _) = palettes[s_aid as usize];
                let a = (best_cov[idx] * stroke_str).clamp(0.0, 1.0);
                for c in 0..3 {
                    col[c] = col[c] * (1.0 - a) + stroke_col[c] * a;
                }
            }
            hi_rgba[idx] = [
                col[0].clamp(0.0, 1.0),
                col[1].clamp(0.0, 1.0),
                col[2].clamp(0.0, 1.0),
                1.0,
            ];
        }
    }
}

fn shade_custom_solid_outlined(
    contour_pts: &[ContourPoint],
    abuf: &[i16],
    nbuf: &[Vec3],
    fill_palettes: &[([f32; 3], [f32; 3])],
    w: usize,
    h: usize,
    size: usize,
    spec: &CustomStyleSpec,
    hi_rgba: &mut [[f32; 4]],
) {
    let n_pix = w * h;
    let width_mul = spec.outline_width.clamp(0.4, 2.0);
    let r_out_base =
        (if size <= 128 { (w as f32) * 0.0054 } else { (w as f32) * 0.0046 }) * width_mul;
    let aa = (w as f32 * 0.0020).max(0.9);
    let inv_2aa = 0.5 / aa;

    let mut outline_cov = vec![0.0f32; n_pix];
    if spec.outline_strength > 0.005 {
        for pt in contour_pts {
            let r_s = r_out_base * pt.r_scale;
            let max_r = r_s + aa;
            let max_d2 = max_r * max_r;
            let splat_r = max_r.ceil() as isize;
            let x0 = (pt.x.floor() as isize - splat_r).max(0) as usize;
            let x1 = (pt.x.ceil() as isize + splat_r).min((w - 1) as isize) as usize;
            let y0 = (pt.y.floor() as isize - splat_r).max(0) as usize;
            let y1 = (pt.y.ceil() as isize + splat_r).min((h - 1) as isize) as usize;
            for py in y0..=y1 {
                let dy = py as f32 - pt.y;
                let dy2 = dy * dy;
                let row = py * w;
                for px in x0..=x1 {
                    let dx = px as f32 - pt.x;
                    let d2 = dx * dx + dy2;
                    if d2 >= max_d2 {
                        continue;
                    }
                    let t = ((max_r - d2.sqrt()) * inv_2aa).clamp(0.0, 1.0);
                    let cov = t * t * (3.0 - 2.0 * t) * pt.strength;
                    let idx = row + px;
                    if cov > outline_cov[idx] {
                        outline_cov[idx] = cov;
                    }
                }
            }
        }
    }

    let light_key = Vec3::new(-0.32, 0.52, 0.79).normalize();
    let light_fill = Vec3::new(0.60, -0.20, 0.77).normalize();
    let hf_f = h as f32;
    let border_px = (w / 64).max(2);
    let bg_top = parse_hex_rgb(&spec.bg_top, [0.165, 0.170, 0.195]);
    let bg_bot = parse_hex_rgb(&spec.bg_bottom, [0.050, 0.052, 0.065]);
    let border_col = spec
        .border_color
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| parse_hex_rgb(s, [0.035, 0.038, 0.048]));
    let ink = parse_hex_rgb(&spec.outline_color, [0.035, 0.038, 0.052]);
    let outline_strength = spec.outline_strength.clamp(0.0, 1.0);
    let sh_k = spec.shading_strength.clamp(0.0, 1.0);

    for py in 0..h {
        let vt = py as f32 / hf_f;
        let row = py * w;
        for px in 0..w {
            let idx = row + px;
            let aid = abuf[idx];
            let mut col = if aid < 0 {
                let is_border = border_col.is_some()
                    && (px < border_px || py < border_px || px >= w - border_px || py >= h - border_px);
                if let (true, Some(bc)) = (is_border, border_col) {
                    bc
                } else {
                    [
                        bg_top[0] * (1.0 - vt) + bg_bot[0] * vt,
                        bg_top[1] * (1.0 - vt) + bg_bot[1] * vt,
                        bg_top[2] * (1.0 - vt) + bg_bot[2] * vt,
                    ]
                }
            } else {
                let (c_top, c_bot) = fill_palettes[aid as usize];
                let base = [
                    c_top[0] * (1.0 - vt) + c_bot[0] * vt,
                    c_top[1] * (1.0 - vt) + c_bot[1] * vt,
                    c_top[2] * (1.0 - vt) + c_bot[2] * vt,
                ];
                let n = nbuf[idx];
                let ndl = n.dot(light_key).max(0.0);
                let nfill = n.dot(light_fill).max(0.0);
                let rim = (1.0 - n.z.clamp(0.0, 1.0)).powf(2.4);
                let flat_shade = 1.0f32;
                let clay_shade = 0.34 + 0.56 * ndl + 0.16 * nfill + 0.22 * rim;
                let shade = flat_shade * (1.0 - sh_k) + clay_shade * sh_k;
                [
                    (base[0] * shade).clamp(0.0, 1.0),
                    (base[1] * shade).clamp(0.0, 1.0),
                    (base[2] * shade).clamp(0.0, 1.0),
                ]
            };

            let oc = outline_cov[idx];
            if oc > 0.0 {
                let a = (oc * outline_strength).clamp(0.0, 1.0);
                for c in 0..3 {
                    col[c] = col[c] * (1.0 - a) + ink[c] * a;
                }
            }
            hi_rgba[idx] = [
                col[0].clamp(0.0, 1.0),
                col[1].clamp(0.0, 1.0),
                col[2].clamp(0.0, 1.0),
                1.0,
            ];
        }
    }
}

/// Exact Euclidean signed distance to a classic 4-point magic sparkle star bounded by four
/// quarter-circle arcs centered at `(±r, ±r)` of radius `r` (negative inside, positive outside).
#[inline]
fn sdf_sparkle_4pt(dx: f32, dy: f32, r: f32) -> f32 {
    let ax = dx.abs();
    let ay = dy.abs();
    let a = ax.max(ay);
    let b = ax.min(ay);
    if a >= r {
        let ex = a - r;
        (ex * ex + b * b).sqrt()
    } else {
        let ux = a - r;
        let uy = b - r;
        r - (ux * ux + uy * uy).sqrt()
    }
}

#[inline]
fn smoothstep01(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Composite a crisp, supersampled 3-star 4-point magic sparkles pill into the bottom-left
/// corner of `hi_rgba` (`slot_index == 0` at bottom-left; `slot_index == 1` stacked cleanly
/// above the Climax badge along the left edge), mirroring the right-side stacked Activity pills.
fn draw_magic_sparkles_badge(
    hi_rgba: &mut [[f32; 4]],
    w: usize,
    h: usize,
    theme: MeshTheme,
    slot_index: usize,
) {
    let wf = w as f32;
    let hf = h as f32;
    let aa = (wf * 0.0024).max(1.0);
    // Arcane amethyst-violet accent harmonized across all 6 themes
    let accent = [0.76f32, 0.50, 1.00];
    let neon_glow = [0.62f32, 0.28, 1.00];
    let parch_ink = [0.36f32, 0.16, 0.48];

    // Exact match to draw_climax_badge so Climax (slot 0) + Magic (slot 1) stack flush on the left edge
    let box_hx = 0.090 * wf;
    let box_hy_norm = 0.078f32;
    let box_hy = box_hy_norm * hf;
    let corner_r = 0.036 * wf;
    let cx = 0.138 * wf;
    let cy_norm = if slot_index == 0 {
        0.872
    } else {
        0.764 - box_hy_norm
    };
    let cy = cy_norm * hf;
    let border_w = 0.011 * wf;

    // 3-star 4-point sparkle cluster nestled cleanly inside the rounded pill
    let stars: [(f32, f32, f32); 3] = [
        (cx + 0.018 * wf, cy + 0.004 * hf, 0.056 * wf), // Primary 4-point star
        (cx - 0.036 * wf, cy - 0.024 * hf, 0.029 * wf), // Upper-left medium star
        (cx - 0.026 * wf, cy + 0.034 * hf, 0.021 * wf), // Lower-left accent star
    ];

    let x0 = ((cx - box_hx - 0.12 * wf).floor() as isize).max(0) as usize;
    let x1 = ((cx + box_hx + 0.12 * wf).ceil() as isize).min((w - 1) as isize) as usize;
    let y0 = ((cy - box_hy - 0.12 * hf).floor() as isize).max(0) as usize;
    let y1 = ((cy + box_hy + 0.12 * hf).ceil() as isize).min((h - 1) as isize) as usize;

    for py in y0..=y1 {
        let fy = py as f32 + 0.5;
        let dy = cy - fy; // +dy is UP
        let row = py * w;
        for px in x0..=x1 {
            let fx = px as f32 + 0.5;
            let dx = fx - cx;

            let d_pill = sdf_rounded_box(dx, dy, box_hx, box_hy, corner_r);
            let mut d_glyph = f32::MAX;
            let mut nearest_r = stars[0].2;
            let mut nearest_dy = 0.0f32;
            for &(sx, sy, sr) in &stars {
                let sd = sdf_sparkle_4pt(fx - sx, fy - sy, sr);
                if sd < d_glyph {
                    d_glyph = sd;
                    nearest_r = sr;
                    nearest_dy = (fy - sy) / sr;
                }
            }

            let idx = row + px;
            let mut col = [hi_rgba[idx][0], hi_rgba[idx][1], hi_rgba[idx][2]];

            let pill_fill = 1.0 - smoothstep01(-aa, aa, d_pill);
            let pill_rim =
                1.0 - smoothstep01(-aa, aa, (d_pill + border_w * 0.5).abs() - border_w * 0.5);
            let glyph_cov = 1.0 - smoothstep01(-aa, aa, d_glyph);
            let vt = ((nearest_dy + 1.0) * 0.5).clamp(0.0, 1.0);
            let inner_core = smoothstep01(0.0, -nearest_r * 0.30, d_glyph);

            match theme {
                MeshTheme::Ostim | MeshTheme::Clay => {
                    let outer_halo = 1.0 - smoothstep01(border_w - aa, border_w + aa, d_pill);
                    let ink = [0.032f32, 0.035, 0.048];
                    if outer_halo > 1e-4 {
                        let a = outer_halo * 0.90;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + ink[c] * a;
                        }
                    }
                    if pill_fill > 1e-4 {
                        let bg_tint = [
                            0.095 + accent[0] * 0.14,
                            0.080 + accent[1] * 0.11,
                            0.125 + accent[2] * 0.16,
                        ];
                        let a = pill_fill * 0.92;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + bg_tint[c] * a;
                        }
                    }
                    if pill_rim > 1e-4 {
                        let rim_c = if theme == MeshTheme::Clay {
                            [
                                accent[0] * 0.72 + 0.16,
                                accent[1] * 0.72 + 0.16,
                                accent[2] * 0.72 + 0.16,
                            ]
                        } else {
                            accent
                        };
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim * 0.92) + rim_c[c] * (pill_rim * 0.92);
                        }
                    }
                    if glyph_cov > 1e-4 {
                        let top = if theme == MeshTheme::Clay {
                            [0.88f32, 0.84, 0.97]
                        } else {
                            [0.88f32, 0.94, 1.00]
                        };
                        let bot = if theme == MeshTheme::Clay {
                            [0.66f32, 0.54, 0.86]
                        } else {
                            [0.72f32, 0.46, 1.00]
                        };
                        let hot = [1.00f32, 0.98, 1.00];
                        for c in 0..3 {
                            let grad = top[c] * (1.0 - vt) + bot[c] * vt;
                            let fc = grad * (1.0 - inner_core * 0.55) + hot[c] * (inner_core * 0.55);
                            col[c] = col[c] * (1.0 - glyph_cov) + fc * glyph_cov;
                        }
                    }
                }
                MeshTheme::Neon => {
                    let g_pill = (-d_pill.max(0.0) / (0.024 * wf)).exp() * 0.52;
                    for c in 0..3 {
                        col[c] = (col[c] + g_pill * neon_glow[c]).min(1.0);
                    }
                    if pill_fill > 1e-4 {
                        let a = pill_fill * 0.88;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + [0.06, 0.05, 0.095][c] * a;
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim) + accent[c] * pill_rim;
                        }
                    }
                    let g_star = (-d_glyph.max(0.0) / (0.013 * wf)).exp() * 0.58 * pill_fill;
                    for c in 0..3 {
                        col[c] = (col[c] + g_star * neon_glow[c]).min(1.0);
                    }
                    if glyph_cov > 1e-4 {
                        let rim = [0.84f32, 0.50, 1.00];
                        let core = [0.99f32, 0.96, 1.00];
                        for c in 0..3 {
                            let fc = rim[c] * (1.0 - inner_core * 0.78) + core[c] * (inner_core * 0.78);
                            col[c] = col[c] * (1.0 - glyph_cov) + fc * glyph_cov;
                        }
                    }
                }
                MeshTheme::SkyrimGold => {
                    let gold_rim = [
                        0.72 * 0.94 + 0.28 * accent[0],
                        0.72 * 0.76 + 0.28 * accent[1],
                        0.72 * 0.34 + 0.28 * accent[2],
                    ];
                    let g_pill = (-d_pill.max(0.0) / (0.022 * wf)).exp() * 0.36;
                    for c in 0..3 {
                        col[c] = (col[c] + g_pill * gold_rim[c]).min(1.0);
                    }
                    if pill_fill > 1e-4 {
                        let a = pill_fill * 0.88;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + [0.075, 0.068, 0.09][c] * a;
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim) + gold_rim[c] * pill_rim;
                        }
                    }
                    if glyph_cov > 1e-4 {
                        let rim = [0.86f32, 0.76, 1.00];
                        let core = [1.00f32, 0.97, 0.90];
                        for c in 0..3 {
                            let fc = rim[c] * (1.0 - inner_core * 0.65) + core[c] * (inner_core * 0.65);
                            col[c] = col[c] * (1.0 - glyph_cov) + fc * glyph_cov;
                        }
                    }
                }
                MeshTheme::MinimalWhite => {
                    let bg = [0.06f32, 0.065, 0.08];
                    let fg = [0.95f32, 0.97, 1.00];
                    if pill_fill > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_fill * 0.92) + bg[c] * (pill_fill * 0.92);
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim * 0.90) + fg[c] * (pill_rim * 0.90);
                        }
                    }
                    if glyph_cov > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + fg[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::Parchment => {
                    let paper = [0.89f32, 0.83, 0.69];
                    if pill_fill > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_fill * 0.88) + paper[c] * (pill_fill * 0.88);
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim * 0.90) + parch_ink[c] * (pill_rim * 0.90);
                        }
                    }
                    if glyph_cov > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + parch_ink[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::Shaded => {}
            }

            hi_rgba[idx] = [col[0], col[1], col[2], 1.0];
        }
    }
}

/// Composite a crisp, supersampled Animation Pack logo badge into the top-right corner of `hi_rgba`.
/// Trims transparent borders on emblem logos (e.g. `anub_pack.dds`, `leito_pack.dds`, `osa_pack.dds`)
/// and smoothly rounded-clips opaque square pack logos (e.g. `OARE/oare.dds`, `OA3PP/oa3pp.dds`).
fn draw_pack_badge(
    hi_rgba: &mut [[f32; 4]],
    w: usize,
    h: usize,
    theme: MeshTheme,
    pack_icon: &PackBadgeIcon,
) {
    let wf = w as f32;
    let hf = h as f32;
    let aa = (wf * 0.0024).max(1.0);

    // Compact rounded-square top-right corner pill (~27x27 px at 128x128)
    let box_hx = 0.106 * wf;
    let box_hy = 0.106 * hf;
    let corner_r = 0.036 * wf;
    let cx = 0.854 * wf;
    let cy = 0.146 * hf;
    let border_w = 0.011 * wf;

    let (crop_x, crop_y, crop_w, crop_h) = pack_icon.crop;
    let cw = (crop_w as f32).max(1.0);
    let ch = (crop_h as f32).max(1.0);

    let inner_pad = if pack_icon.is_opaque_tile {
        border_w * 0.45
    } else {
        box_hx * 0.16
    };
    let avail_w = ((box_hx - inner_pad) * 2.0).max(1.0);
    let avail_h = ((box_hy - inner_pad) * 2.0).max(1.0);
    let scale = (avail_w / cw).min(avail_h / ch);
    let draw_w = cw * scale;
    let draw_h = ch * scale;
    let img_x0 = cx - draw_w * 0.5;
    let img_y0 = cy - draw_h * 0.5;

    let x0 = ((cx - box_hx - 0.09 * wf).floor() as isize).max(0) as usize;
    let x1 = ((cx + box_hx + 0.09 * wf).ceil() as isize).min((w - 1) as isize) as usize;
    let y0 = ((cy - box_hy - 0.09 * hf).floor() as isize).max(0) as usize;
    let y1 = ((cy + box_hy + 0.09 * hf).ceil() as isize).min((h - 1) as isize) as usize;

    for py in y0..=y1 {
        let fy = py as f32 + 0.5;
        let dy = cy - fy; // +dy is UP
        let row = py * w;
        for px in x0..=x1 {
            let fx = px as f32 + 0.5;
            let dx = fx - cx;

            let d_pill = sdf_rounded_box(dx, dy, box_hx, box_hy, corner_r);
            let pill_fill = 1.0 - smoothstep01(-aa, aa, d_pill);
            let pill_rim =
                1.0 - smoothstep01(-aa, aa, (d_pill + border_w * 0.5).abs() - border_w * 0.5);

            let idx = row + px;
            let mut col = [hi_rgba[idx][0], hi_rgba[idx][1], hi_rgba[idx][2]];

            // 1. Theme-matched pill shadow / glow & backing fill
            match theme {
                MeshTheme::Ostim | MeshTheme::Clay => {
                    let outer_halo = 1.0 - smoothstep01(border_w - aa, border_w + aa, d_pill);
                    let ink = [0.032f32, 0.035, 0.048];
                    if outer_halo > 1e-4 {
                        let a = outer_halo * 0.88;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + ink[c] * a;
                        }
                    }
                    if pill_fill > 1e-4 {
                        let bg = [0.088f32, 0.098, 0.132];
                        let a = pill_fill * 0.90;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + bg[c] * a;
                        }
                    }
                }
                MeshTheme::Neon => {
                    let g_pill = (-d_pill.max(0.0) / (0.022 * wf)).exp() * 0.42;
                    let neon_glow = [0.44f32, 0.72, 1.00];
                    for c in 0..3 {
                        col[c] = (col[c] + g_pill * neon_glow[c]).min(1.0);
                    }
                    if pill_fill > 1e-4 {
                        let bg = [0.06f32, 0.065, 0.095];
                        let a = pill_fill * 0.90;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + bg[c] * a;
                        }
                    }
                }
                MeshTheme::SkyrimGold => {
                    let gold_glow = [0.92f32, 0.76, 0.38];
                    let g_pill = (-d_pill.max(0.0) / (0.020 * wf)).exp() * 0.34;
                    for c in 0..3 {
                        col[c] = (col[c] + g_pill * gold_glow[c]).min(1.0);
                    }
                    if pill_fill > 1e-4 {
                        let bg = [0.075f32, 0.072, 0.088];
                        let a = pill_fill * 0.90;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + bg[c] * a;
                        }
                    }
                }
                MeshTheme::MinimalWhite => {
                    if pill_fill > 1e-4 {
                        let bg = [0.06f32, 0.065, 0.08];
                        let a = pill_fill * 0.92;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + bg[c] * a;
                        }
                    }
                }
                MeshTheme::Parchment => {
                    if pill_fill > 1e-4 {
                        let paper = [0.89f32, 0.83, 0.69];
                        let a = pill_fill * 0.90;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + paper[c] * a;
                        }
                    }
                }
                MeshTheme::Shaded => {}
            }

            // 2. Sample & composite the pack logo smoothly clipped inside the rounded pill
            if pill_fill > 1e-4 {
                let u = (fx - img_x0) / draw_w;
                let v = (fy - img_y0) / draw_h;
                if u >= 0.0 && u <= 1.0 && v >= 0.0 && v <= 1.0 {
                    let sx = crop_x as f32 + u * (cw - 1.0).max(0.0);
                    let sy = crop_y as f32 + v * (ch - 1.0).max(0.0);
                    let sp = pack_icon.sample_premul(sx, sy);
                    let logo_a = (sp[3] * pill_fill).clamp(0.0, 1.0);
                    if logo_a > 1e-4 {
                        let inv_a = if sp[3] > 1e-4 { 1.0 / sp[3] } else { 0.0 };
                        let mut lr = (sp[0] * inv_a).clamp(0.0, 1.0);
                        let mut lg = (sp[1] * inv_a).clamp(0.0, 1.0);
                        let mut lb = (sp[2] * inv_a).clamp(0.0, 1.0);
                        if theme == MeshTheme::Parchment {
                            let luma = 0.299 * lr + 0.587 * lg + 0.114 * lb;
                            lr = lr * 0.78 + (0.28 + luma * 0.58) * 0.22;
                            lg = lg * 0.78 + (0.20 + luma * 0.54) * 0.22;
                            lb = lb * 0.78 + (0.14 + luma * 0.42) * 0.22;
                        }
                        col[0] = col[0] * (1.0 - logo_a) + lr * logo_a;
                        col[1] = col[1] * (1.0 - logo_a) + lg * logo_a;
                        col[2] = col[2] * (1.0 - logo_a) + lb * logo_a;
                    }
                }
            }

            // 3. Crisp outer pill rim drawn on top so opaque square tiles get clean rounded framing
            if pill_rim > 1e-4 {
                let (rim_c, rim_alpha) = match theme {
                    MeshTheme::Ostim => ([0.68f32, 0.76, 0.90], 0.90),
                    MeshTheme::Clay => ([0.74f32, 0.72, 0.68], 0.88),
                    MeshTheme::Neon => ([0.56f32, 0.84, 1.00], 0.95),
                    MeshTheme::SkyrimGold => ([0.94f32, 0.78, 0.42], 0.95),
                    MeshTheme::MinimalWhite => ([0.95f32, 0.97, 1.00], 0.90),
                    MeshTheme::Parchment => ([0.34f32, 0.22, 0.14], 0.90),
                    MeshTheme::Shaded => ([0.80f32, 0.80, 0.80], 0.0),
                };
                let a = pill_rim * rim_alpha;
                for c in 0..3 {
                    col[c] = col[c] * (1.0 - a) + rim_c[c] * a;
                }
            }

            hi_rgba[idx] = [col[0], col[1], col[2], 1.0];
        }
    }
}

/// Exact Euclidean signed distance to a closed 2D polygon (negative inside, positive outside).
fn sdf_polygon(px: f32, py: f32, verts: &[(f32, f32)]) -> f32 {
    let n = verts.len();
    let mut d2 = f32::MAX;
    let mut s = 1.0f32;
    let mut j = n - 1;
    for i in 0..n {
        let (vx, vy) = verts[i];
        let (wx, wy) = verts[j];
        let ex = wx - vx;
        let ey = wy - vy;
        let bx = px - vx;
        let by = py - vy;
        let denom = (ex * ex + ey * ey).max(1e-10);
        let h = ((bx * ex + by * ey) / denom).clamp(0.0, 1.0);
        let dx = bx - ex * h;
        let dy = by - ey * h;
        d2 = d2.min(dx * dx + dy * dy);
        // Winding crossing test
        let c1 = py >= vy;
        let c2 = py < wy;
        let c3 = ex * by > ey * bx;
        if (c1 && c2 && c3) || (!c1 && !c2 && !c3) {
            s = -s;
        }
        j = i;
    }
    s * d2.sqrt()
}

/// Distance from `(px, py)` to line segment `(ax, ay)-(bx, by)`.
#[inline]
fn dist_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-10);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

/// Polynomial smooth minimum for organic flame/clover unions.
#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = ((k - (a - b).abs()).max(0.0)) / k;
    a.min(b) - h * h * k * 0.25
}

/// Exact Inigo Quilez heart SDF in normalized glyph space (`+v` is UP, extent roughly `[-0.9, 0.9]`).
fn sdf_heart(u: f32, v: f32) -> f32 {
    let px = u.abs() * 0.62;
    let py = (v + 0.80) * 0.56;
    let d = if py + px > 1.0 {
        let dx = px - 0.25;
        let dy = py - 0.75;
        (dx * dx + dy * dy).sqrt() - std::f32::consts::SQRT_2 * 0.25
    } else {
        let d1 = px * px + (py - 1.0) * (py - 1.0);
        let m = 0.5 * (px + py).max(0.0);
        let d2 = (px - m) * (px - m) + (py - m) * (py - m);
        let sign = if px - py >= 0.0 { 1.0 } else { -1.0 };
        d1.min(d2).sqrt() * sign
    };
    d / 0.59
}

/// Sculpted dynamic flame SDF (`+v` is UP). Returns `(outer_sd, inner_core_sd)`.
fn sdf_flame(u: f32, v: f32) -> (f32, f32) {
    // Tapered teardrop along a gently S-curved vertical spine
    let t = ((v + 0.85) / 1.80).clamp(0.0, 1.0);
    let spine_x = 0.14 * (t * std::f32::consts::PI * 1.15).sin() - 0.06 * t;
    // Bulge smoothly in lower third, taper to a razor flame tip at top
    let width = if t < 0.34 {
        let s = (t / 0.34).clamp(0.0, 1.0);
        0.68 * (1.0 - (1.0 - s) * (1.0 - s)).sqrt()
    } else {
        let s = ((t - 0.34) / 0.66).clamp(0.0, 1.0);
        0.68 * (1.0 - s).powf(1.38)
    };
    let main_d = if v < -0.85 {
        ((u - spine_x).powi(2) + (v + 0.85).powi(2)).sqrt()
    } else if v > 0.95 {
        ((u - spine_x).powi(2) + (v - 0.95).powi(2)).sqrt()
    } else {
        (u - spine_x).abs() - width
    };
    // Secondary curling left-upper lick + right-lower swell so it unmistakably reads as fire
    let lick_x = -0.34 - 0.14 * ((v - 0.05).clamp(0.0, 0.55) / 0.55);
    let lick_t = ((v + 0.20) / 0.78).clamp(0.0, 1.0);
    let lick_w = 0.25 * (1.0 - lick_t).powf(1.2) * (lick_t * 3.0).min(1.0);
    let lick_d = if v < -0.20 || v > 0.58 {
        ((u - lick_x).powi(2) + (v - v.clamp(-0.20, 0.58)).powi(2)).sqrt()
    } else {
        (u - lick_x).abs() - lick_w
    };
    let outer = smin(main_d, lick_d, 0.16);

    // Bright inner flame tongue
    let it = ((v + 0.62) / 1.05).clamp(0.0, 1.0);
    let ix = 0.04 * (it * std::f32::consts::PI).sin();
    let iw = 0.32 * (it * std::f32::consts::PI).sin().max(0.0).powf(0.85);
    let inner = if v < -0.62 || v > 0.43 {
        ((u - ix).powi(2) + (v - v.clamp(-0.62, 0.43)).powi(2)).sqrt()
    } else {
        (u - ix).abs() - iw
    };
    (outer, inner)
}

/// Friendly 4-leaf clover SDF (`+v` is UP). Returns `(outer_sd, center_vein_sd)`.
fn sdf_clover(u: f32, v: f32) -> (f32, f32) {
    // 4 rounded clover leaves slightly lifted upward to leave room for the curved stem below
    let vy = v - 0.10;
    let leaves = [
        (-0.37f32, 0.37f32),
        (0.37, 0.37),
        (-0.37, -0.37),
        (0.37, -0.37),
    ];
    let mut d = f32::MAX;
    for &(lx, ly) in &leaves {
        let ld = ((u - lx) * (u - lx) + (vy - ly) * (vy - ly)).sqrt() - 0.37;
        d = smin(d, ld, 0.08);
    }
    // Small bridge hub at center
    let hub = (u * u + vy * vy).sqrt() - 0.20;
    d = d.min(hub);
    // Delicate curved stem descending from center-bottom toward lower-left
    let s1 = dist_segment(u, v, 0.0, -0.18, -0.04, -0.62) - 0.095;
    let s2 = dist_segment(u, v, -0.04, -0.62, -0.22, -0.92) - 0.085;
    let stem = smin(s1, s2, 0.06);
    let outer = smin(d, stem, 0.06);
    // Tiny decorative center dot/highlight
    let center_pip = (u * u + vy * vy).sqrt() - 0.13;
    (outer, center_pip)
}

/// Skyrim gold septim coin SDF (`+v` is UP). Returns `(outer_sd, detail_mask_sd)` where `detail_mask_sd < 0`
/// marks the engraved inner rim ring and central Skyrim septim diamond emblem.
fn sdf_coin(u: f32, v: f32) -> (f32, f32) {
    let r = (u * u + v * v).sqrt();
    let outer = r - 0.86;
    // Recessed inner ring groove
    let ring = (r - 0.64).abs() - 0.055;
    // Upright Skyrim septim diamond in center
    let diamond = (u.abs() * 1.48 + v.abs() * 0.94 - 0.44) / 1.75;
    // Inner cutout hollow inside diamond for crisp engraving feel
    let diamond_hollow = diamond.max(-((u.abs() * 1.48 + v.abs() * 0.94 - 0.24) / 1.75));
    let detail = ring.min(diamond_hollow);
    (outer, detail)
}

/// Royal 3-peak crown SDF (`+v` is UP). Returns `(outer_sd, band_groove_sd)`.
fn sdf_crown(u: f32, v: f32) -> (f32, f32) {
    let verts: [(f32, f32); 7] = [
        (-0.74, -0.58),
        (0.74, -0.58),
        (0.86, 0.40),
        (0.35, -0.04),
        (0.00, 0.64),
        (-0.35, -0.04),
        (-0.86, 0.40),
    ];
    let mut d = sdf_polygon(u, v, &verts);
    // 3 royal pearl orbs perched atop the three peaks
    let orbs = [(-0.86f32, 0.46f32, 0.13f32), (0.0, 0.70, 0.15), (0.86, 0.46, 0.13)];
    for &(ox, oy, orad) in &orbs {
        let od = ((u - ox) * (u - ox) + (v - oy) * (v - oy)).sqrt() - orad;
        d = d.min(od);
    }
    // Crisp horizontal crown base band groove
    let band = dist_segment(u, v, -0.66, -0.34, 0.66, -0.34) - 0.055;
    (d, band)
}

/// Razor-sharp jagged lightning bolt SDF (`+v` is UP).
fn sdf_bolt(u: f32, v: f32) -> f32 {
    let verts: [(f32, f32); 6] = [
        (0.28, 0.94),
        (-0.62, 0.02),
        (-0.04, 0.02),
        (-0.30, -0.94),
        (0.64, -0.02),
        (0.06, -0.02),
    ];
    sdf_polygon(u, v, &verts)
}

/// Intent signature palette: `(top_fill, bot_fill, hot_core, neon_rim, neon_glow, parchment_ink)`.
fn intent_palette(intent: IntentBadge) -> ([f32; 3], [f32; 3], [f32; 3], [f32; 3], [f32; 3], [f32; 3]) {
    match intent {
        IntentBadge::Romantic => (
            [1.00, 0.56, 0.74],
            [0.88, 0.18, 0.42],
            [1.00, 0.92, 0.96],
            [1.00, 0.36, 0.64],
            [0.98, 0.18, 0.52],
            [0.58, 0.14, 0.24],
        ),
        IntentBadge::Lustful => (
            [1.00, 0.84, 0.32],
            [0.94, 0.24, 0.14],
            [1.00, 0.96, 0.76],
            [1.00, 0.50, 0.18],
            [0.98, 0.28, 0.08],
            [0.58, 0.22, 0.10],
        ),
        IntentBadge::Platonic => (
            [0.56, 0.96, 0.72],
            [0.18, 0.68, 0.44],
            [0.90, 1.00, 0.94],
            [0.32, 0.96, 0.66],
            [0.14, 0.84, 0.50],
            [0.16, 0.38, 0.24],
        ),
        IntentBadge::Transactional => (
            [1.00, 0.90, 0.46],
            [0.82, 0.54, 0.14],
            [1.00, 0.97, 0.80],
            [1.00, 0.82, 0.26],
            [0.92, 0.64, 0.12],
            [0.48, 0.32, 0.10],
        ),
        IntentBadge::Dom => (
            [0.92, 0.58, 1.00],
            [0.58, 0.18, 0.84],
            [0.98, 0.90, 1.00],
            [0.82, 0.36, 1.00],
            [0.64, 0.18, 0.96],
            [0.36, 0.14, 0.46],
        ),
        IntentBadge::Aggressive => (
            [1.00, 0.44, 0.30],
            [0.86, 0.10, 0.14],
            [1.00, 0.90, 0.78],
            [1.00, 0.26, 0.22],
            [0.96, 0.10, 0.12],
            [0.56, 0.10, 0.12],
        ),
    }
}

/// Composite a crisp, supersampled OStimNet intent badge into the top-left corner of `hi_rgba`,
/// matching each icon theme's visual language (opposite the top-right Magic sparkles badge).
fn draw_intent_badge(
    hi_rgba: &mut [[f32; 4]],
    w: usize,
    h: usize,
    theme: MeshTheme,
    intent: IntentBadge,
) {
    let wf = w as f32;
    let hf = h as f32;

    let cx = 0.136 * wf;
    let cy = 0.140 * hf;
    let radius = 0.082 * wf;
    let inv_r = 1.0 / radius;

    // Wide margin so Neon/Gold outer glow fades smoothly to zero with no box-clip seam
    let x0 = 0usize;
    let x1 = ((0.40 * wf).ceil() as isize).min((w - 1) as isize) as usize;
    let y0 = 0usize;
    let y1 = ((0.40 * hf).ceil() as isize).min((h - 1) as isize) as usize;

    let aa = (wf * 0.0024).max(1.0);
    let (top_c, bot_c, hot_c, neon_rim, neon_glow, parch_ink) = intent_palette(intent);

    for py in y0..=y1 {
        let fy = py as f32 + 0.5;
        let v = (cy - fy) * inv_r; // +v is UP
        let row = py * w;
        for px in x0..=x1 {
            let fx = px as f32 + 0.5;
            let u = (fx - cx) * inv_r;

            let (sd_norm, detail_norm, detail_is_bright) = match intent {
                IntentBadge::Romantic => (sdf_heart(u, v), 1.0f32, false),
                IntentBadge::Lustful => {
                    let (o, i) = sdf_flame(u, v);
                    (o, i, true)
                }
                IntentBadge::Platonic => {
                    let (o, pip) = sdf_clover(u, v);
                    (o, pip, true)
                }
                IntentBadge::Transactional => {
                    let (o, det) = sdf_coin(u, v);
                    (o, det, false)
                }
                IntentBadge::Dom => {
                    let (o, band) = sdf_crown(u, v);
                    (o, band, false)
                }
                IntentBadge::Aggressive => (sdf_bolt(u, v), 1.0f32, false),
            };

            let d = sd_norm * radius;
            let dd = detail_norm * radius;
            let detail_cov = 1.0 - smoothstep01(-aa, aa, dd);
            let vt = ((1.0 - v) * 0.5).clamp(0.0, 1.0);
            let inner_core = smoothstep01(0.0, -radius * 0.35, d);

            let idx = row + px;
            let mut col = [hi_rgba[idx][0], hi_rgba[idx][1], hi_rgba[idx][2]];

            match theme {
                MeshTheme::Ostim => {
                    let halo = (-d.max(0.0) / (0.022 * wf)).exp() * 0.18;
                    for c in 0..3 {
                        col[c] = (col[c] + halo * neon_glow[c]).clamp(0.0, 1.0);
                    }
                    let stroke = 0.012 * wf;
                    let outer_cov = 1.0 - smoothstep01(stroke - aa, stroke + aa, d);
                    let fill_cov = 1.0 - smoothstep01(-aa, aa, d);
                    if outer_cov > 1e-4 {
                        let ink = [0.035f32, 0.038, 0.052];
                        let oc = outer_cov * 0.96;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - oc) + ink[c] * oc;
                        }
                    }
                    if fill_cov > 1e-4 {
                        for c in 0..3 {
                            let mut fc = top_c[c] * (1.0 - vt) + bot_c[c] * vt;
                            fc = fc * (1.0 - inner_core * 0.22) + hot_c[c] * (inner_core * 0.22);
                            if detail_cov > 1e-4 {
                                if detail_is_bright {
                                    fc = fc * (1.0 - detail_cov * 0.72) + hot_c[c] * (detail_cov * 0.72);
                                } else {
                                    fc *= 1.0 - detail_cov * 0.58;
                                }
                            }
                            col[c] = col[c] * (1.0 - fill_cov) + fc * fill_cov;
                        }
                    }
                }
                MeshTheme::Neon => {
                    let g_out = (-d.max(0.0) / (0.030 * wf)).exp() * 0.65;
                    let g_in = (-d.max(0.0) / (0.010 * wf)).exp() * 0.82;
                    for c in 0..3 {
                        col[c] = (col[c] + g_out * neon_glow[c] + g_in * neon_rim[c]).min(1.0);
                    }
                    let fill_cov = 1.0 - smoothstep01(-aa, aa, d);
                    if fill_cov > 1e-4 {
                        for c in 0..3 {
                            let mut fc = neon_rim[c] * (1.0 - inner_core * 0.72) + hot_c[c] * (inner_core * 0.72);
                            if detail_cov > 1e-4 {
                                if detail_is_bright {
                                    fc = fc * (1.0 - detail_cov * 0.8) + hot_c[c] * (detail_cov * 0.8);
                                } else {
                                    let dark = [0.08f32, 0.085, 0.11];
                                    fc = fc * (1.0 - detail_cov * 0.75) + dark[c] * (detail_cov * 0.75);
                                }
                            }
                            col[c] = col[c] * (1.0 - fill_cov) + fc * fill_cov;
                        }
                    }
                }
                MeshTheme::SkyrimGold => {
                    // Cohesive Skyrim gold/ivory base with subtle hue tint per intent
                    let g_out = (-d.max(0.0) / (0.025 * wf)).exp() * 0.44;
                    let g_in = (-d.max(0.0) / (0.009 * wf)).exp() * 0.58;
                    let gold_glow = [
                        0.72 * 0.85 + 0.28 * neon_glow[0],
                        0.72 * 0.60 + 0.28 * neon_glow[1],
                        0.72 * 0.20 + 0.28 * neon_glow[2],
                    ];
                    let gold_rim = [
                        0.70 * 0.94 + 0.30 * top_c[0],
                        0.70 * 0.76 + 0.30 * top_c[1],
                        0.70 * 0.34 + 0.30 * top_c[2],
                    ];
                    let gold_core = [1.00f32, 0.97, 0.86];
                    for c in 0..3 {
                        col[c] = (col[c] + g_out * gold_glow[c] + g_in * gold_rim[c]).min(1.0);
                    }
                    let fill_cov = 1.0 - smoothstep01(-aa, aa, d);
                    if fill_cov > 1e-4 {
                        for c in 0..3 {
                            let mut fc = gold_rim[c] * (1.0 - inner_core * 0.62) + gold_core[c] * (inner_core * 0.62);
                            if detail_cov > 1e-4 {
                                if detail_is_bright {
                                    fc = fc * (1.0 - detail_cov * 0.7) + gold_core[c] * (detail_cov * 0.7);
                                } else {
                                    fc *= 1.0 - detail_cov * 0.68;
                                }
                            }
                            col[c] = col[c] * (1.0 - fill_cov) + fc * fill_cov;
                        }
                    }
                }
                MeshTheme::MinimalWhite => {
                    let stroke = 0.010 * wf;
                    let outer_cov = 1.0 - smoothstep01(stroke - aa, stroke + aa, d);
                    let fill_cov = 1.0 - smoothstep01(-aa, aa, d);
                    let bg = [0.06f32, 0.065, 0.08];
                    let fg = [0.95f32, 0.97, 1.00];
                    if outer_cov > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - outer_cov * 0.92) + bg[c] * (outer_cov * 0.92);
                        }
                    }
                    if fill_cov > 1e-4 {
                        // Cut out interior glyph details cleanly so Coin/Flame/Crown/Clover stay crisp in monochrome
                        let cut = if detail_cov > 1e-4 { detail_cov * 0.88 } else { 0.0 };
                        for c in 0..3 {
                            let fc = fg[c] * (1.0 - cut) + bg[c] * cut;
                            col[c] = col[c] * (1.0 - fill_cov) + fc * fill_cov;
                        }
                    }
                }
                MeshTheme::Parchment => {
                    let stroke = 0.010 * wf;
                    let outer_cov = 1.0 - smoothstep01(stroke - aa, stroke + aa, d);
                    let fill_cov = 1.0 - smoothstep01(-aa, aa, d);
                    let paper = [0.87f32, 0.81, 0.67];
                    if outer_cov > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - outer_cov * 0.82) + paper[c] * (outer_cov * 0.82);
                        }
                    }
                    if fill_cov > 1e-4 {
                        let cut = if detail_cov > 1e-4 { detail_cov * 0.80 } else { 0.0 };
                        for c in 0..3 {
                            let fc = parch_ink[c] * (1.0 - cut) + paper[c] * cut;
                            col[c] = col[c] * (1.0 - fill_cov) + fc * fill_cov;
                        }
                    }
                }
                MeshTheme::Clay => {
                    let stroke = 0.011 * wf;
                    let outer_cov = 1.0 - smoothstep01(stroke - aa, stroke + aa, d);
                    let fill_cov = 1.0 - smoothstep01(-aa, aa, d);
                    let ink = [0.06f32, 0.065, 0.085];
                    if outer_cov > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - outer_cov * 0.85) + ink[c] * (outer_cov * 0.85);
                        }
                    }
                    if fill_cov > 1e-4 {
                        for c in 0..3 {
                            // Slightly desaturated studio clay version of each intent hue
                            let raw = top_c[c] * (1.0 - vt) + bot_c[c] * vt;
                            let mut fc = raw * 0.72 + 0.16;
                            if detail_cov > 1e-4 {
                                if detail_is_bright {
                                    fc = fc * (1.0 - detail_cov * 0.48) + 0.92 * (detail_cov * 0.48);
                                } else {
                                    fc *= 1.0 - detail_cov * 0.55;
                                }
                            }
                            col[c] = col[c] * (1.0 - fill_cov) + fc * fill_cov;
                        }
                    }
                }
                MeshTheme::Shaded => {}
            }

            hi_rgba[idx] = [col[0], col[1], col[2], 1.0];
        }
    }
}

/// Exact SDF of a rounded box centered at `(0, 0)` with half-extents `(bx, by)` and corner radius `r`.
#[inline]
fn sdf_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

/// Distance to an open polyline (for razor-sharp geometric sans-serif letter strokes).
fn dist_polyline(px: f32, py: f32, pts: &[(f32, f32)]) -> f32 {
    let mut d = f32::MAX;
    for win in pts.windows(2) {
        d = d.min(dist_segment(px, py, win[0].0, win[0].1, win[1].0, win[1].1));
    }
    d
}

/// Crisp geometric uppercase vector letter SDF in normalized letter cell `u in [-0.55, 0.55]`,
/// `v in [-0.78, 0.78]` (`+v` is UP). Returns signed distance (`< 0` inside letter stroke).
fn sdf_letter(ch: char, u: f32, v: f32) -> f32 {
    let sw = 0.145f32;
    let d = match ch {
        'V' => dist_polyline(u, v, &[(-0.44, 0.70), (0.0, -0.70), (0.44, 0.70)]),
        'A' => {
            let legs = dist_polyline(u, v, &[(-0.46, -0.70), (0.0, 0.70), (0.46, -0.70)]);
            let bar = dist_segment(u, v, -0.26, -0.20, 0.26, -0.20);
            legs.min(bar)
        }
        'D' => {
            let stem = dist_segment(u, v, -0.40, -0.70, -0.40, 0.70);
            let bowl = dist_polyline(
                u,
                v,
                &[
                    (-0.40, 0.70),
                    (-0.02, 0.70),
                    (0.28, 0.56),
                    (0.42, 0.28),
                    (0.42, -0.28),
                    (0.28, -0.56),
                    (-0.02, -0.70),
                    (-0.40, -0.70),
                ],
            );
            stem.min(bowl)
        }
        'P' => {
            let stem = dist_segment(u, v, -0.38, -0.70, -0.38, 0.70);
            let loop_top = dist_polyline(
                u,
                v,
                &[
                    (-0.38, 0.70),
                    (0.08, 0.70),
                    (0.36, 0.56),
                    (0.42, 0.34),
                    (0.34, 0.12),
                    (0.08, 0.00),
                    (-0.38, 0.00),
                ],
            );
            stem.min(loop_top)
        }
        'B' => {
            let stem = dist_segment(u, v, -0.40, -0.70, -0.40, 0.70);
            let top = dist_polyline(
                u,
                v,
                &[
                    (-0.40, 0.70),
                    (0.06, 0.70),
                    (0.32, 0.58),
                    (0.36, 0.36),
                    (0.28, 0.14),
                    (0.04, 0.04),
                    (-0.40, 0.04),
                ],
            );
            let bot = dist_polyline(
                u,
                v,
                &[
                    (0.04, 0.04),
                    (0.34, -0.08),
                    (0.42, -0.34),
                    (0.34, -0.58),
                    (0.08, -0.70),
                    (-0.40, -0.70),
                ],
            );
            stem.min(top).min(bot)
        }
        'F' => {
            let stem = dist_segment(u, v, -0.36, -0.70, -0.36, 0.70);
            let top = dist_segment(u, v, -0.36, 0.70, 0.42, 0.70);
            let mid = dist_segment(u, v, -0.36, 0.04, 0.30, 0.04);
            stem.min(top).min(mid)
        }
        'J' => {
            let top = dist_segment(u, v, -0.14, 0.70, 0.38, 0.70);
            let hook = dist_polyline(
                u,
                v,
                &[
                    (0.22, 0.70),
                    (0.22, -0.32),
                    (0.14, -0.58),
                    (-0.08, -0.70),
                    (-0.32, -0.60),
                    (-0.40, -0.36),
                ],
            );
            top.min(hook)
        }
        'T' => {
            let top = dist_segment(u, v, -0.46, 0.70, 0.46, 0.70);
            let stem = dist_segment(u, v, 0.0, 0.70, 0.0, -0.70);
            top.min(stem)
        }
        'G' => {
            let arc = dist_polyline(
                u,
                v,
                &[
                    (0.38, 0.44),
                    (0.18, 0.68),
                    (-0.12, 0.70),
                    (-0.36, 0.48),
                    (-0.44, 0.12),
                    (-0.44, -0.18),
                    (-0.34, -0.52),
                    (-0.08, -0.70),
                    (0.22, -0.66),
                    (0.42, -0.44),
                    (0.42, -0.04),
                    (0.04, -0.04),
                ],
            );
            arc
        }
        'R' => {
            let stem = dist_segment(u, v, -0.40, -0.70, -0.40, 0.70);
            let loop_top = dist_polyline(
                u,
                v,
                &[
                    (-0.40, 0.70),
                    (0.06, 0.70),
                    (0.34, 0.56),
                    (0.40, 0.34),
                    (0.32, 0.12),
                    (0.06, 0.00),
                    (-0.40, 0.00),
                ],
            );
            let leg = dist_segment(u, v, 0.02, 0.00, 0.42, -0.70);
            stem.min(loop_top).min(leg)
        }
        _ => 10.0,
    };
    d - sw
}

/// Teardrop droplet SDF centered at `(0, 0)` with tip pointing upward (`+v`).
#[inline]
fn sdf_droplet(u: f32, v: f32, scale: f32) -> f32 {
    let x = u / scale;
    let y = v / scale;
    let t = ((y + 0.75) / 1.65).clamp(0.0, 1.0);
    let w = if t < 0.36 {
        let s = t / 0.36;
        0.58 * (1.0 - (1.0 - s) * (1.0 - s)).sqrt()
    } else {
        let s = (t - 0.36) / 0.64;
        0.58 * (1.0 - s).powf(1.25)
    };
    let d = if y < -0.75 {
        (x * x + (y + 0.75).powi(2)).sqrt()
    } else if y > 0.90 {
        (x * x + (y - 0.90).powi(2)).sqrt()
    } else {
        x.abs() - w
    };
    d * scale
}

/// 3-droplet splash SDF for Cumshot / Facial scenes (`+v` is UP, normalized inside pill).
fn sdf_cumshot(u: f32, v: f32) -> (f32, f32) {
    // Primary center-right large droplet + upper-left medium droplet + lower-left accent drop
    let d1 = sdf_droplet(u - 0.28, v + 0.06, 0.74);
    let d2 = sdf_droplet(u + 0.50, v - 0.30, 0.46);
    let d3 = sdf_droplet(u + 0.46, v + 0.48, 0.34);
    let outer = d1.min(d2).min(d3);
    // Specular highlight dot inside primary droplet
    let spec = ((u - 0.14).powi(2) + (v + 0.16).powi(2)).sqrt() - 0.15;
    (outer, spec)
}

/// Iconic vampire fangs SDF (`+v` is UP): two long sharp canines flanking two short upper incisors.
/// Returns `(outer_sd, fang_blood_tip_sd)` where `fang_blood_tip_sd < 0` on the lower fang tips.
fn sdf_fangs(u: f32, v: f32) -> (f32, f32) {
    // Left & right long sharp curved canines
    let left_fang = sdf_polygon(
        u,
        v,
        &[(-0.82, 0.66), (-0.28, 0.66), (-0.50, -0.78)],
    );
    let right_fang = sdf_polygon(
        u,
        v,
        &[(0.28, 0.66), (0.82, 0.66), (0.50, -0.78)],
    );
    // Two short rounded upper incisors between the fangs so the silhouette unmistakably reads as vampire teeth
    let left_incisor = sdf_rounded_box(u + 0.13, v - 0.44, 0.10, 0.20, 0.05);
    let right_incisor = sdf_rounded_box(u - 0.13, v - 0.44, 0.10, 0.20, 0.05);
    let fangs = left_fang.min(right_fang);
    let outer = fangs.min(left_incisor).min(right_incisor);
    // Crimson blood-tip mask restricted strictly to the lower tips of the two long fangs (`v < -0.14`)
    let tip_sd = fangs.max(v + 0.14);
    (outer, tip_sd)
}

/// Activity badge signature palette: `(accent_rgb, neon_glow, parchment_ink)`.
fn activity_palette(act: ActivityBadge) -> ([f32; 3], [f32; 3], [f32; 3]) {
    match act {
        ActivityBadge::Vaginal => ([0.98, 0.48, 0.78], [0.96, 0.24, 0.68], [0.58, 0.14, 0.32]),
        ActivityBadge::Anal => ([1.00, 0.62, 0.28], [0.98, 0.42, 0.12], [0.56, 0.26, 0.10]),
        ActivityBadge::DoublePen => ([0.94, 0.40, 1.00], [0.84, 0.18, 0.98], [0.46, 0.14, 0.50]),
        ActivityBadge::Blowjob => ([0.44, 0.86, 1.00], [0.22, 0.72, 1.00], [0.14, 0.34, 0.48]),
        ActivityBadge::Deepthroat => ([0.58, 0.62, 1.00], [0.36, 0.42, 1.00], [0.22, 0.20, 0.52]),
        ActivityBadge::Footjob => ([0.86, 0.92, 0.36], [0.74, 0.88, 0.16], [0.38, 0.36, 0.10]),
        ActivityBadge::Grinding => ([0.38, 0.92, 0.76], [0.16, 0.84, 0.64], [0.14, 0.40, 0.30]),
        ActivityBadge::Cumshot => ([0.82, 0.94, 1.00], [0.52, 0.82, 1.00], [0.22, 0.32, 0.44]),
        ActivityBadge::VampireBite => ([0.96, 0.26, 0.32], [0.96, 0.14, 0.22], [0.56, 0.08, 0.12]),
    }
}

/// 8-ray radiant climax burst SDF (`+v` is UP, normalized inside pill).
/// Alternating long cardinal rays + shorter diagonal rays radiating from a glowing circular core,
/// unmistakably distinct from top-right 4-point Magic sparkles and right-side 3-droplet Cumshot.
/// Returns `(outer_sd, core_sd)` where `core_sd < 0` inside the hot luminous center.
fn sdf_climax_burst(u: f32, v: f32) -> (f32, f32) {
    let r = (u * u + v * v).sqrt();
    let mut d = r - 0.30;
    for k in 0..8 {
        let ang = (k as f32) * std::f32::consts::FRAC_PI_4;
        let (sa, ca) = ang.sin_cos();
        let rx = u * ca + v * sa;
        let ry = -u * sa + v * ca;
        let (len, hw) = if k % 2 == 0 { (0.96, 0.175) } else { (0.78, 0.145) };
        let ray = sdf_polygon(rx, ry, &[(0.0, -hw), (len, 0.0), (0.0, hw)]);
        d = d.min(ray);
    }
    let core_sd = r - 0.34;
    (d, core_sd)
}

/// Composite a crisp, supersampled Climax sunburst pill into the dedicated bottom-left corner
/// of `hi_rgba`, harmonized to each icon theme.
fn draw_climax_badge(hi_rgba: &mut [[f32; 4]], w: usize, h: usize, theme: MeshTheme) {
    let wf = w as f32;
    let hf = h as f32;
    let aa = (wf * 0.0024).max(1.0);
    // Warm rose-magenta accent with hot-pink neon glow & crimson-rose parchment ink
    let accent = [1.00f32, 0.36, 0.66];
    let neon_glow = [1.00f32, 0.18, 0.54];
    let parch_ink = [0.60f32, 0.10, 0.28];

    // Exact mirror of bottom-right pictorial pill so both bottom corners balance symmetrically
    let box_hx = 0.090 * wf;
    let box_hy = 0.078 * hf;
    let corner_r = 0.036 * wf;
    let cx = 0.138 * wf;
    let cy = 0.872 * hf;
    let glyph_scale = 0.064 * wf;
    let inv_gs = 1.0 / glyph_scale;

    let x0 = ((cx - box_hx - 0.12 * wf).floor() as isize).max(0) as usize;
    let x1 = ((cx + box_hx + 0.12 * wf).ceil() as isize).min((w - 1) as isize) as usize;
    let y0 = ((cy - box_hy - 0.12 * hf).floor() as isize).max(0) as usize;
    let y1 = ((cy + box_hy + 0.12 * hf).ceil() as isize).min((h - 1) as isize) as usize;
    let border_w = 0.011 * wf;

    for py in y0..=y1 {
        let fy = py as f32 + 0.5;
        let dy = cy - fy; // +dy is UP
        let row = py * w;
        for px in x0..=x1 {
            let fx = px as f32 + 0.5;
            let dx = fx - cx;

            let d_pill = sdf_rounded_box(dx, dy, box_hx, box_hy, corner_r);
            let (sd, core) = sdf_climax_burst(dx * inv_gs, dy * inv_gs);
            let d_glyph = sd * glyph_scale;
            let core_sd = core * glyph_scale;

            let idx = row + px;
            let mut col = [hi_rgba[idx][0], hi_rgba[idx][1], hi_rgba[idx][2]];

            let pill_fill = 1.0 - smoothstep01(-aa, aa, d_pill);
            let pill_rim = 1.0 - smoothstep01(-aa, aa, (d_pill + border_w * 0.5).abs() - border_w * 0.5);
            let glyph_cov = 1.0 - smoothstep01(-aa, aa, d_glyph);
            let core_blend = 1.0 - smoothstep01(-aa * 2.2, aa * 2.2, core_sd);

            match theme {
                MeshTheme::Ostim | MeshTheme::Clay => {
                    let outer_halo = 1.0 - smoothstep01(border_w - aa, border_w + aa, d_pill);
                    let ink = [0.032f32, 0.035, 0.048];
                    if outer_halo > 1e-4 {
                        let a = outer_halo * 0.90;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + ink[c] * a;
                        }
                    }
                    if pill_fill > 1e-4 {
                        let bg_tint = [
                            0.09 + accent[0] * 0.16,
                            0.075 + accent[1] * 0.11,
                            0.105 + accent[2] * 0.14,
                        ];
                        let a = pill_fill * 0.92;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + bg_tint[c] * a;
                        }
                    }
                    if pill_rim > 1e-4 {
                        let rim_c = if theme == MeshTheme::Clay {
                            [
                                accent[0] * 0.74 + 0.14,
                                accent[1] * 0.74 + 0.14,
                                accent[2] * 0.74 + 0.14,
                            ]
                        } else {
                            accent
                        };
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim * 0.92) + rim_c[c] * (pill_rim * 0.92);
                        }
                    }
                    if glyph_cov > 1e-4 {
                        let ray_c = if theme == MeshTheme::Clay {
                            [0.92f32, 0.56, 0.72]
                        } else {
                            [1.00f32, 0.46, 0.74]
                        };
                        let core_c = if theme == MeshTheme::Clay {
                            [0.96f32, 0.92, 0.84]
                        } else {
                            [1.00f32, 0.98, 0.88]
                        };
                        let fg = [
                            ray_c[0] * (1.0 - core_blend) + core_c[0] * core_blend,
                            ray_c[1] * (1.0 - core_blend) + core_c[1] * core_blend,
                            ray_c[2] * (1.0 - core_blend) + core_c[2] * core_blend,
                        ];
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + fg[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::Neon => {
                    let g_pill = (-d_pill.max(0.0) / (0.024 * wf)).exp() * 0.52;
                    for c in 0..3 {
                        col[c] = (col[c] + g_pill * neon_glow[c]).min(1.0);
                    }
                    if pill_fill > 1e-4 {
                        let a = pill_fill * 0.88;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + [0.06, 0.05, 0.085][c] * a;
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim) + accent[c] * pill_rim;
                        }
                    }
                    let g_burst = (-d_glyph.max(0.0) / (0.013 * wf)).exp() * 0.55 * pill_fill;
                    for c in 0..3 {
                        col[c] = (col[c] + g_burst * neon_glow[c]).min(1.0);
                    }
                    if glyph_cov > 1e-4 {
                        let ray_c = [1.00f32, 0.44, 0.78];
                        let core_c = [1.00f32, 0.99, 0.92];
                        let fg = [
                            ray_c[0] * (1.0 - core_blend) + core_c[0] * core_blend,
                            ray_c[1] * (1.0 - core_blend) + core_c[1] * core_blend,
                            ray_c[2] * (1.0 - core_blend) + core_c[2] * core_blend,
                        ];
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + fg[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::SkyrimGold => {
                    let gold_rim = [
                        0.72 * 0.94 + 0.28 * accent[0],
                        0.72 * 0.76 + 0.28 * accent[1],
                        0.72 * 0.34 + 0.28 * accent[2],
                    ];
                    let g_pill = (-d_pill.max(0.0) / (0.022 * wf)).exp() * 0.36;
                    for c in 0..3 {
                        col[c] = (col[c] + g_pill * gold_rim[c]).min(1.0);
                    }
                    if pill_fill > 1e-4 {
                        let a = pill_fill * 0.88;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + [0.075, 0.068, 0.085][c] * a;
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim) + gold_rim[c] * pill_rim;
                        }
                    }
                    if glyph_cov > 1e-4 {
                        let ray_c = [1.00f32, 0.76, 0.46];
                        let core_c = [1.00f32, 0.98, 0.88];
                        let fg = [
                            ray_c[0] * (1.0 - core_blend) + core_c[0] * core_blend,
                            ray_c[1] * (1.0 - core_blend) + core_c[1] * core_blend,
                            ray_c[2] * (1.0 - core_blend) + core_c[2] * core_blend,
                        ];
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + fg[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::MinimalWhite => {
                    let bg = [0.06f32, 0.065, 0.08];
                    let fg = [0.95f32, 0.97, 1.00];
                    if pill_fill > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_fill * 0.92) + bg[c] * (pill_fill * 0.92);
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim * 0.90) + fg[c] * (pill_rim * 0.90);
                        }
                    }
                    if glyph_cov > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + fg[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::Parchment => {
                    let paper = [0.89f32, 0.83, 0.69];
                    if pill_fill > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_fill * 0.88) + paper[c] * (pill_fill * 0.88);
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim * 0.90) + parch_ink[c] * (pill_rim * 0.90);
                        }
                    }
                    if glyph_cov > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + parch_ink[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::Shaded => {}
            }

            hi_rgba[idx] = [col[0], col[1], col[2], 1.0];
        }
    }
}

/// Composite a crisp, supersampled explicit activity disambiguator badge right-aligned along
/// the right edge (`slot_index == 0` at bottom-right; `slot_index == 1` stacked cleanly above it),
/// freeing the bottom-left corner for the dedicated Climax badge.
fn draw_activity_badge(
    hi_rgba: &mut [[f32; 4]],
    w: usize,
    h: usize,
    theme: MeshTheme,
    activity: ActivityBadge,
    slot_index: usize,
) {
    let wf = w as f32;
    let hf = h as f32;
    let aa = (wf * 0.0024).max(1.0);
    let (accent, neon_glow, parch_ink) = activity_palette(activity);

    let (ch1_opt, ch2_opt): (Option<char>, Option<char>) = match activity {
        ActivityBadge::Vaginal => (Some('V'), None),
        ActivityBadge::Anal => (Some('A'), None),
        ActivityBadge::DoublePen => (Some('D'), Some('P')),
        ActivityBadge::Blowjob => (Some('B'), Some('J')),
        ActivityBadge::Deepthroat => (Some('D'), Some('T')),
        ActivityBadge::Footjob => (Some('F'), Some('J')),
        ActivityBadge::Grinding => (Some('G'), Some('R')),
        ActivityBadge::Cumshot | ActivityBadge::VampireBite => (None, None),
    };

    let is_pictorial = ch1_opt.is_none();
    let two_chars = ch2_opt.is_some();
    let box_hx = (if two_chars {
        0.122
    } else if is_pictorial {
        0.090
    } else {
        0.082
    }) * wf;
    let box_hy_norm = if is_pictorial { 0.078 } else { 0.072 };
    let box_hy = box_hy_norm * hf;
    let corner_r = 0.036 * wf;
    let cx_right = if two_chars {
        0.830
    } else if is_pictorial {
        0.862
    } else {
        0.870
    };
    let cx = cx_right * wf;
    let cy_norm = if slot_index == 0 {
        if is_pictorial { 0.872 } else { 0.878 }
    } else {
        // Stack directly above the bottom-right pill with a crisp ~4px gap at 128px,
        // keeping all pills flush to the right edge (`x = 0.952`).
        0.764 - box_hy_norm
    };
    let cy = cy_norm * hf;
    let letter_scale = 0.056 * wf;
    let glyph_scale = 0.064 * wf;
    let inv_ls = 1.0 / letter_scale;
    let inv_gs = 1.0 / glyph_scale;
    let pair_sep = 0.56f32; // half-separation between two letters in letter-cell units

    let x0 = ((cx - box_hx - 0.12 * wf).floor() as isize).max(0) as usize;
    let x1 = ((cx + box_hx + 0.12 * wf).ceil() as isize).min((w - 1) as isize) as usize;
    let y0 = ((cy - box_hy - 0.12 * hf).floor() as isize).max(0) as usize;
    let y1 = ((cy + box_hy + 0.12 * hf).ceil() as isize).min((h - 1) as isize) as usize;

    let border_w = 0.011 * wf;

    for py in y0..=y1 {
        let fy = py as f32 + 0.5;
        let dy = cy - fy; // +dy is UP
        let row = py * w;
        for px in x0..=x1 {
            let fx = px as f32 + 0.5;
            let dx = fx - cx;

            let d_pill = sdf_rounded_box(dx, dy, box_hx, box_hy, corner_r);
            let (d_glyph, aux_sd) = match activity {
                ActivityBadge::Cumshot => {
                    let (sd, spec) = sdf_cumshot(dx * inv_gs, dy * inv_gs);
                    (sd * glyph_scale, spec * glyph_scale)
                }
                ActivityBadge::VampireBite => {
                    let (sd, tip) = sdf_fangs(dx * inv_gs, dy * inv_gs);
                    (sd * glyph_scale, tip * glyph_scale)
                }
                _ => {
                    let lu = dx * inv_ls;
                    let lv = dy * inv_ls;
                    let ch1 = ch1_opt.unwrap();
                    let d_norm = if let Some(ch2) = ch2_opt {
                        sdf_letter(ch1, lu + pair_sep, lv).min(sdf_letter(ch2, lu - pair_sep, lv))
                    } else {
                        sdf_letter(ch1, lu, lv)
                    };
                    (d_norm * letter_scale, 1e6)
                }
            };

            let idx = row + px;
            let mut col = [hi_rgba[idx][0], hi_rgba[idx][1], hi_rgba[idx][2]];

            let pill_fill = 1.0 - smoothstep01(-aa, aa, d_pill);
            let pill_rim = 1.0 - smoothstep01(-aa, aa, (d_pill + border_w * 0.5).abs() - border_w * 0.5);
            let glyph_cov = 1.0 - smoothstep01(-aa, aa, d_glyph);

            // Inner pictorial color accent (specular highlight for Cumshot, crimson tips for VampireBite)
            let pictorial_fg = |base_white: [f32; 3]| -> [f32; 3] {
                match activity {
                    ActivityBadge::Cumshot => {
                        let spec_cov = 1.0 - smoothstep01(-aa, aa, aux_sd);
                        [
                            (base_white[0] * 0.86 + 0.14 + 0.12 * spec_cov).min(1.0),
                            (base_white[1] * 0.94 + 0.06 + 0.06 * spec_cov).min(1.0),
                            1.0,
                        ]
                    }
                    ActivityBadge::VampireBite => {
                        let tip_cov = 1.0 - smoothstep01(-aa * 1.4, aa * 1.4, aux_sd);
                        [
                            base_white[0] * (1.0 - tip_cov) + 0.96 * tip_cov,
                            base_white[1] * (1.0 - tip_cov) + 0.14 * tip_cov,
                            base_white[2] * (1.0 - tip_cov) + 0.18 * tip_cov,
                        ]
                    }
                    _ => base_white,
                }
            };

            match theme {
                MeshTheme::Ostim | MeshTheme::Clay => {
                    // Dark translucent pill with crisp outer black outline, colored rim & bold vector glyph
                    let outer_halo = 1.0 - smoothstep01(border_w - aa, border_w + aa, d_pill);
                    let ink = [0.032f32, 0.035, 0.048];
                    if outer_halo > 1e-4 {
                        let a = outer_halo * 0.90;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + ink[c] * a;
                        }
                    }
                    if pill_fill > 1e-4 {
                        let bg_tint = [
                            0.08 + accent[0] * 0.14,
                            0.085 + accent[1] * 0.14,
                            0.11 + accent[2] * 0.14,
                        ];
                        let a = pill_fill * 0.92;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + bg_tint[c] * a;
                        }
                    }
                    if pill_rim > 1e-4 {
                        let rim_c = if theme == MeshTheme::Clay {
                            [
                                accent[0] * 0.72 + 0.15,
                                accent[1] * 0.72 + 0.15,
                                accent[2] * 0.72 + 0.15,
                            ]
                        } else {
                            accent
                        };
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim * 0.92) + rim_c[c] * (pill_rim * 0.92);
                        }
                    }
                    if glyph_cov > 1e-4 {
                        let txt_c = if is_pictorial {
                            let base = if theme == MeshTheme::Clay {
                                [0.88, 0.87, 0.86]
                            } else {
                                [0.97, 0.96, 0.95]
                            };
                            pictorial_fg(base)
                        } else if theme == MeshTheme::Clay {
                            [
                                0.55 * 0.95 + 0.45 * accent[0],
                                0.55 * 0.95 + 0.45 * accent[1],
                                0.55 * 0.96 + 0.45 * accent[2],
                            ]
                        } else {
                            [
                                0.62 + 0.38 * accent[0],
                                0.62 + 0.38 * accent[1],
                                0.64 + 0.36 * accent[2],
                            ]
                        };
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + txt_c[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::Neon => {
                    // Glowing neon rounded pill border + blazing crisp inner glyph
                    let g_pill = (-d_pill.max(0.0) / (0.024 * wf)).exp() * 0.48;
                    for c in 0..3 {
                        col[c] = (col[c] + g_pill * neon_glow[c]).min(1.0);
                    }
                    if pill_fill > 1e-4 {
                        let a = pill_fill * 0.88;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + [0.055, 0.06, 0.085][c] * a;
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim) + accent[c] * pill_rim;
                        }
                    }
                    let g_txt = (-d_glyph.max(0.0) / (0.011 * wf)).exp()
                        * (if is_pictorial { 0.38 } else { 0.55 })
                        * pill_fill;
                    for c in 0..3 {
                        col[c] = (col[c] + g_txt * neon_glow[c]).min(1.0);
                    }
                    if glyph_cov > 1e-4 {
                        let core = if is_pictorial {
                            pictorial_fg([0.98, 0.98, 1.0])
                        } else {
                            [
                                0.72 + 0.28 * accent[0],
                                0.72 + 0.28 * accent[1],
                                0.74 + 0.26 * accent[2],
                            ]
                        };
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + core[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::SkyrimGold => {
                    let gold_rim = [
                        0.72 * 0.94 + 0.28 * accent[0],
                        0.72 * 0.76 + 0.28 * accent[1],
                        0.72 * 0.34 + 0.28 * accent[2],
                    ];
                    let g_pill = (-d_pill.max(0.0) / (0.022 * wf)).exp() * 0.34;
                    for c in 0..3 {
                        col[c] = (col[c] + g_pill * gold_rim[c]).min(1.0);
                    }
                    if pill_fill > 1e-4 {
                        let a = pill_fill * 0.88;
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - a) + [0.07, 0.072, 0.088][c] * a;
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim) + gold_rim[c] * pill_rim;
                        }
                    }
                    if glyph_cov > 1e-4 {
                        let ivory = if is_pictorial {
                            pictorial_fg([1.0, 0.96, 0.86])
                        } else {
                            [1.0f32, 0.96, 0.84]
                        };
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + ivory[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::MinimalWhite => {
                    let bg = [0.06f32, 0.065, 0.08];
                    let fg = [0.95f32, 0.97, 1.00];
                    if pill_fill > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_fill * 0.92) + bg[c] * (pill_fill * 0.92);
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim * 0.90) + fg[c] * (pill_rim * 0.90);
                        }
                    }
                    if glyph_cov > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + fg[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::Parchment => {
                    let paper = [0.89f32, 0.83, 0.69];
                    if pill_fill > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_fill * 0.88) + paper[c] * (pill_fill * 0.88);
                        }
                    }
                    if pill_rim > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - pill_rim * 0.90) + parch_ink[c] * (pill_rim * 0.90);
                        }
                    }
                    if glyph_cov > 1e-4 {
                        for c in 0..3 {
                            col[c] = col[c] * (1.0 - glyph_cov) + parch_ink[c] * glyph_cov;
                        }
                    }
                }
                MeshTheme::Shaded => {}
            }

            hi_rgba[idx] = [col[0], col[1], col[2], 1.0];
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_smooth_contours_outlines_same_actor_hand_without_smooth_skin_noise() {
        let (w, h) = (128usize, 128usize);
        let n_pix = w * h;
        let mut abuf = vec![-1i16; n_pix];
        let mut zbuf = vec![f32::MAX; n_pix];
        let mut nbuf = vec![Vec3::new(0.0, 0.0, 1.0); n_pix];
        let mut pbuf = vec![BodyZone::Prop as u8; n_pix];

        // Smooth tilted actor torso across [16..112, 16..112]
        let slope_n = Vec3::new(0.35, 0.15, 0.924).normalize();
        for py in 16..112 {
            for px in 16..112 {
                let idx = py * w + px;
                abuf[idx] = 0;
                zbuf[idx] = 50.0 + (px as f32 - 64.0) * 0.08 + (py as f32 - 64.0) * 0.03;
                nbuf[idx] = slope_n;
                pbuf[idx] = BodyZone::Torso as u8;
            }
        }

        // Same-actor LeftHand resting nearly flush (dz = 0.25 units!) at [48..76, 48..76]
        // with LeftForearm joined smoothly at its flush wrist seam [48..76, 76..92] (dz = 0.0!)
        for py in 48..76 {
            for px in 48..76 {
                let idx = py * w + px;
                zbuf[idx] -= 0.25;
                pbuf[idx] = BodyZone::LeftHand as u8;
            }
        }
        for py in 76..92 {
            for px in 48..76 {
                let idx = py * w + px;
                zbuf[idx] -= 0.25;
                pbuf[idx] = BodyZone::LeftForearm as u8;
            }
        }

        let pts = extract_smooth_contours(&abuf, &zbuf, &nbuf, &pbuf, w, h, 1, 55.0);

        // 1. Hand-over-torso top edge (y ≈ 48, x in 50..74) must have crisp internal contour points
        let hand_top_pts = pts
            .iter()
            .filter(|p| p.x >= 50.0 && p.x <= 74.0 && (p.y - 48.0).abs() <= 2.5)
            .count();
        assert!(
            hand_top_pts >= 15,
            "expected crisp internal contour along flush same-actor hand edge, got {}",
            hand_top_pts
        );

        // 2. Flush anatomical wrist seam between LeftHand and LeftForearm (y ≈ 75..76, interior x in 52..72)
        // must emit ZERO artificial bracelet contour!
        let wrist_seam_pts = pts
            .iter()
            .filter(|p| p.x >= 52.0 && p.x <= 72.0 && (p.y - 75.5).abs() <= 1.5)
            .count();
        assert_eq!(
            wrist_seam_pts, 0,
            "expected zero spurious contour across flush wrist seam (LeftHand <-> LeftForearm)"
        );

        // 3. Smooth tilted torso skin away from the hand/forearm (x in 24..40, y in 24..100)
        // must emit ZERO false internal noise!
        let smooth_skin_pts = pts
            .iter()
            .filter(|p| p.x >= 24.0 && p.x <= 40.0 && p.y >= 24.0 && p.y <= 100.0)
            .count();
        assert_eq!(
            smooth_skin_pts, 0,
            "expected zero false internal contours on smooth tilted torso skin"
        );
    }

    #[test]
    fn multi_actor_palettes_have_six_distinct_colors_per_sex() {
        let themes = [
            MeshTheme::Ostim,
            MeshTheme::Neon,
            MeshTheme::SkyrimGold,
            MeshTheme::MinimalWhite,
            MeshTheme::Parchment,
            MeshTheme::Clay,
            MeshTheme::Shaded,
        ];
        for theme in themes {
            for sex in [Sex::Female, Sex::Male] {
                let mut tubes = Vec::new();
                for r in 0..6 {
                    let (_, stroke, _) = theme_tube_palette(theme, sex, r);
                    for (prev_r, prev) in tubes.iter().enumerate() {
                        let p: &[f32; 3] = prev;
                        let dist = ((stroke[0] - p[0]).powi(2)
                            + (stroke[1] - p[1]).powi(2)
                            + (stroke[2] - p[2]).powi(2))
                        .sqrt();
                        assert!(
                            dist > 0.05,
                            "duplicate tube/shaded color in {:?} {:?} between rank {} and {}",
                            theme,
                            sex,
                            prev_r,
                            r
                        );
                    }
                    tubes.push(stroke);
                }
                if matches!(theme, MeshTheme::Ostim | MeshTheme::Clay) {
                    let mut fills = Vec::new();
                    for r in 0..6 {
                        let (top, _) = theme_fill_palette(theme, sex, r);
                        for (prev_r, prev) in fills.iter().enumerate() {
                            let p: &[f32; 3] = prev;
                            let dist = ((top[0] - p[0]).powi(2)
                                + (top[1] - p[1]).powi(2)
                                + (top[2] - p[2]).powi(2))
                            .sqrt();
                            assert!(
                                dist > 0.08,
                                "duplicate fill color in {:?} {:?} between rank {} and {}",
                                theme,
                                sex,
                                prev_r,
                                r
                            );
                        }
                        fills.push(top);
                    }
                }
            }
        }
    }

    #[test]
    fn fixed_world_camera_preserves_exact_tripod_across_moving_poses() {
        use crate::hkx::Quat;
        use crate::nif::{MatTransform, SkinnedShape};

        let shape = SkinnedShape {
            vertices: vec![
                Vec3::new(-10.0, -10.0, 0.0),
                Vec3::new(10.0, -10.0, 0.0),
                Vec3::new(0.0, 10.0, 25.0),
            ],
            triangles: Arc::from([[0u32, 1, 2]]),
            bone_names: vec!["NPC Root [Root]".to_string()],
            bone_inv_binds: vec![MatTransform::default()],
            weights: vec![
                [(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)],
                [(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)],
                [(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)],
            ],
            is_head: false,
            is_schlong: false,
            groin_variant: GroinVariant::Always,
            tri_zones: Arc::from([BodyZone::Torso as u8]),
            default_zone: BodyZone::Torso,
        };
        let mesh_set = CharacterMeshSet { shapes: vec![shape] };
        let mut bind_world = HashMap::new();
        bind_world.insert("NPC Root [Root]".to_string(), QsTransform::IDENTITY);

        let make_actor = |offset: Vec3| {
            let mut bones = HashMap::new();
            bones.insert("NPC Root [Root]".to_string(), offset);
            let mut bone_rots = HashMap::new();
            bone_rots.insert("NPC Root [Root]".to_string(), Quat::IDENTITY);
            let mut bone_scales = HashMap::new();
            bone_scales.insert("NPC Root [Root]".to_string(), 1.0);
            PosedActor {
                actor_index: 0,
                sex: Sex::Female,
                scale: 1.0,
                origin_pos: offset,
                origin_rot: Quat::IDENTITY,
                bones,
                bone_rots,
                bone_scales,
            }
        };

        let actor_t0 = make_actor(Vec3::new(0.0, 0.0, 0.0));
        let (_, eff0, world0) = render_skinned_scene_with_props_and_world_camera(
            &[actor_t0],
            &mesh_set,
            &mesh_set,
            &bind_world,
            &[],
            None,
            64,
            MeshTheme::Shaded,
            None,
            None,
            true,
            false,
            false,
            None,
            None,
            None,
            None,
            true,
            false,
        );
        let locked_cam = world0.expect("expected resolved WorldCamera on frame 0");

        // Pose shifts significantly on frame 1; passing locked_cam must keep the exact tripod
        let actor_t1 = make_actor(Vec3::new(40.0, -25.0, 15.0));
        let (_, eff1, world1) = render_skinned_scene_with_props_and_world_camera(
            &[actor_t1],
            &mesh_set,
            &mesh_set,
            &bind_world,
            &[],
            None,
            64,
            MeshTheme::Shaded,
            None,
            Some((locked_cam, eff0)),
            true,
            false,
            false,
            None,
            None,
            None,
            None,
            true,
            false,
        );
        let used_cam = world1.expect("expected WorldCamera on frame 1");
        assert_eq!(eff1, eff0);
        assert_eq!(used_cam.center.x, locked_cam.center.x);
        assert_eq!(used_cam.center.y, locked_cam.center.y);
        assert_eq!(used_cam.center.z, locked_cam.center.z);
        assert_eq!(used_cam.half_extent, locked_cam.half_extent);
        assert_eq!(used_cam.forward.x, locked_cam.forward.x);
        assert_eq!(used_cam.forward.y, locked_cam.forward.y);
        assert_eq!(used_cam.forward.z, locked_cam.forward.z);
    }

    #[test]
    fn resolve_pack_logo_icons_detects_unique_logos_and_inherits_parent_hubs() {
        let scenes = vec![
            // Shared TT wrapper hub referenced by multiple packs
            PackLogoSceneInput {
                id_lower: "tt_fm_bed".into(),
                modpack: "Anubs".into(),
                is_hub_or_idle: true,
                navigations: vec![PackLogoNavInput {
                    origin: "OStim2PStandingApartMF".into(),
                    destination: "".into(),
                    icon: "OStim/tt_pack".into(),
                    priority: 0,
                }],
            },
            PackLogoSceneInput {
                id_lower: "tt_fm_bed_billyy_wrap".into(),
                modpack: "Billyy".into(),
                is_hub_or_idle: true,
                navigations: vec![PackLogoNavInput {
                    origin: "OStim2PStandingApartMF".into(),
                    destination: "".into(),
                    icon: "OStim/tt_pack".into(),
                    priority: 0,
                }],
            },
            PackLogoSceneInput {
                id_lower: "tt_fm_bed_anubs".into(),
                modpack: "Anubs".into(),
                is_hub_or_idle: true,
                navigations: vec![PackLogoNavInput {
                    origin: "tt_fm_bed".into(),
                    destination: "".into(),
                    icon: "OStim/anub_pack".into(),
                    priority: 0,
                }],
            },
            PackLogoSceneInput {
                id_lower: "anubs_scene_1".into(),
                modpack: "Anubs".into(),
                is_hub_or_idle: false,
                navigations: vec![PackLogoNavInput {
                    origin: "tt_fm_bed_anubs".into(),
                    destination: "".into(),
                    icon: "".into(),
                    priority: 0,
                }],
            },
            PackLogoSceneInput {
                id_lower: "tt_fm_bed_billyy".into(),
                modpack: "Billyy".into(),
                is_hub_or_idle: true,
                navigations: vec![PackLogoNavInput {
                    origin: "tt_fm_bed_billyy_wrap".into(),
                    destination: "".into(),
                    icon: "OStim/billyy_pack".into(),
                    priority: 0,
                }],
            },
            PackLogoSceneInput {
                id_lower: "billyy_scene_1".into(),
                modpack: "Billyy".into(),
                is_hub_or_idle: false,
                navigations: vec![PackLogoNavInput {
                    origin: "tt_fm_bed_billyy".into(),
                    destination: "".into(),
                    icon: "".into(),
                    priority: 0,
                }],
            },
            // OARE with acronym match
            PackLogoSceneInput {
                id_lower: "oare_standing".into(),
                modpack: "Open Animations Romance and Erotica".into(),
                is_hub_or_idle: true,
                navigations: vec![
                    PackLogoNavInput {
                        origin: "OStim2PStandingApartMF".into(),
                        destination: "".into(),
                        icon: "OARE/oare".into(),
                        priority: 500,
                    },
                    PackLogoNavInput {
                        origin: "".into(),
                        destination: "oare_kiss".into(),
                        icon: "OARE/Standing/Kiss".into(),
                        priority: 1,
                    },
                ],
            },
            PackLogoSceneInput {
                id_lower: "oare_kiss".into(),
                modpack: "Open Animations Romance and Erotica".into(),
                is_hub_or_idle: false,
                navigations: vec![],
            },
            // Arrok sub-pack inheriting parent hub logo from ArrokCORE
            PackLogoSceneInput {
                id_lower: "arrokcorefmhub".into(),
                modpack: "ArrokCORE".into(),
                is_hub_or_idle: true,
                navigations: vec![
                    PackLogoNavInput {
                        origin: "OStim2PStandingApartMF".into(),
                        destination: "".into(),
                        icon: "OStim/Arrok".into(),
                        priority: 0,
                    },
                    PackLogoNavInput {
                        origin: "".into(),
                        destination: "arrok_doggy_1".into(),
                        icon: "".into(),
                        priority: 1,
                    },
                ],
            },
            PackLogoSceneInput {
                id_lower: "arrok_doggy_1".into(),
                modpack: "ArrokAnimations".into(),
                is_hub_or_idle: false,
                navigations: vec![],
            },
            // Stock OStim scene must get no pack badge
            PackLogoSceneInput {
                id_lower: "ostim_base_scene".into(),
                modpack: "OStim".into(),
                is_hub_or_idle: false,
                navigations: vec![],
            },
            // Lovemaking Compendium: transition shortcut (origin + destination + icon) & two spelling variants
            PackLogoSceneInput {
                id_lower: "mlcgotostandingembrace".into(),
                modpack: "Moon Lovemaking Compendium".into(),
                is_hub_or_idle: false,
                navigations: vec![PackLogoNavInput {
                    origin: "OStim2PStandingApartMF".into(),
                    destination: "MLCStandingEmbrace".into(),
                    icon: "MLC/mlc".into(),
                    priority: 1000,
                }],
            },
            PackLogoSceneInput {
                id_lower: "mlcbenchgotolegsonlap".into(),
                modpack: "Lovemaking Compendium".into(),
                is_hub_or_idle: false,
                navigations: vec![PackLogoNavInput {
                    origin: "OStimBench2PBothSittingMF".into(),
                    destination: "MLCBenchLegsOnLap".into(),
                    icon: "MLC/mlc".into(),
                    priority: 3004,
                }],
            },
            PackLogoSceneInput {
                id_lower: "mlcbedgotosuckbreasthandjob".into(),
                modpack: "Moon Lovemaking Compendium".into(),
                is_hub_or_idle: false,
                navigations: vec![PackLogoNavInput {
                    origin: "OStim2PBothLyingMF".into(),
                    destination: "MLCBedSuckBreastHandjob".into(),
                    icon: "OStim/sexual/suckingnipples_mf".into(),
                    priority: 3001,
                }],
            },
            PackLogoSceneInput {
                id_lower: "mlcwallfacingvaginal".into(),
                modpack: "Lovemaking Compendium".into(),
                is_hub_or_idle: false,
                navigations: vec![],
            },
            // Pure addon nav-patch JSON (empty modpack, origin + destination) like DrG_ETPaddon.json
            PackLogoSceneInput {
                id_lower: "drg_etpaddon".into(),
                modpack: "".into(),
                is_hub_or_idle: true,
                navigations: vec![PackLogoNavInput {
                    origin: "OStimTable2PStandingSittingMF".into(),
                    destination: "DrG_ETPTableSittingMaleHub".into(),
                    icon: "OStim/DragoETP/ETP_potion".into(),
                    priority: 0,
                }],
            },
            PackLogoSceneInput {
                id_lower: "drg_etptablesittingmalehub".into(),
                modpack: "Drago's Enchant Those Potions".into(),
                is_hub_or_idle: true,
                navigations: vec![PackLogoNavInput {
                    origin: "".into(),
                    destination: "drg_etp_scene_1".into(),
                    icon: "".into(),
                    priority: 0,
                }],
            },
            PackLogoSceneInput {
                id_lower: "drg_etp_scene_1".into(),
                modpack: "Drago's Enchant Those Potions".into(),
                is_hub_or_idle: false,
                navigations: vec![],
            },
            // Ballroom Dances: leaf per-dance icons must NOT override parent hub logo OStim/shadowman2777
            PackLogoSceneInput {
                id_lower: "ballroomdancesfmhub".into(),
                modpack: "BallroomDances".into(),
                is_hub_or_idle: true,
                navigations: vec![PackLogoNavInput {
                    origin: "OStim2PStandingApartMF".into(),
                    destination: "".into(),
                    icon: "OStim/shadowman2777".into(),
                    priority: 0,
                }],
            },
            PackLogoSceneInput {
                id_lower: "shadowmanballroombachata-1".into(),
                modpack: "shadowmanAnimations".into(),
                is_hub_or_idle: false,
                navigations: vec![PackLogoNavInput {
                    origin: "BallroomDancesFmHub".into(),
                    destination: "".into(),
                    icon: "OStim/Ballroombachata".into(),
                    priority: 0,
                }],
            },
            // Scale Idles utility pose icon (`Scale/idles/...`) must NOT become a pack badge
            PackLogoSceneInput {
                id_lower: "scale2ppetitestandingapart".into(),
                modpack: "Scale Idles".into(),
                is_hub_or_idle: true,
                navigations: vec![PackLogoNavInput {
                    origin: "OStim2PStandingApartMF".into(),
                    destination: "".into(),
                    icon: "Scale/idles/petite_mf".into(),
                    priority: 0,
                }],
            },
            PackLogoSceneInput {
                id_lower: "blood_ostim_scene_1".into(),
                modpack: "Blood and OStim".into(),
                is_hub_or_idle: false,
                navigations: vec![PackLogoNavInput {
                    origin: "Scale2PPetiteStandingApart".into(),
                    destination: "".into(),
                    icon: "".into(),
                    priority: 0,
                }],
            },
        ];

        let map = resolve_pack_logo_icons(&scenes, |_| true);
        assert_eq!(map.get("anubs_scene_1").map(String::as_str), Some("OStim/anub_pack"));
        assert_eq!(map.get("billyy_scene_1").map(String::as_str), Some("OStim/billyy_pack"));
        assert_eq!(map.get("oare_kiss").map(String::as_str), Some("OARE/oare"));
        assert_eq!(map.get("arrok_doggy_1").map(String::as_str), Some("OStim/Arrok"));
        assert_eq!(map.get("ostim_base_scene"), None);
        assert_eq!(
            map.get("mlcbedgotosuckbreasthandjob").map(String::as_str),
            Some("MLC/mlc")
        );
        assert_eq!(
            map.get("mlcwallfacingvaginal").map(String::as_str),
            Some("MLC/mlc")
        );
        assert_eq!(
            map.get("drg_etp_scene_1").map(String::as_str),
            Some("OStim/DragoETP/ETP_potion")
        );
        assert_eq!(
            map.get("shadowmanballroombachata-1").map(String::as_str),
            Some("OStim/shadowman2777")
        );
        assert_eq!(map.get("blood_ostim_scene_1"), None);
    }
}
