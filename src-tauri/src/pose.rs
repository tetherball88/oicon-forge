use crate::hkx::{AnimationClip, QsTransform, Quat, Skeleton, Vec3};
use crate::spline::sample_animation;
use anyhow::Result;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sex {
    Female,
    Male,
    Unknown,
}

/// Resolve any `Sex::Unknown` (`"any"` or omitted `intendedSex`) slots into concrete
/// `Sex::Male` / `Sex::Female` for 3D body rendering and palette assignment:
///
/// 1. Solo 1P `any`: Male if `sosBend` is specified or `scale >= 1.02`, else Female.
/// 2. Multi-actor (2P+):
///    - Discriminating `sosBend` presence (`some` actors specify it, others don't) marks those
///      `Unknown` slots as Male.
///    - Discriminating taller Skyrim male scale (`>= 1.02` and `> min_scale + 0.015`, e.g. `1.03`
///      vs `1.0`) marks those `Unknown` slots as Male.
///    - If the scene still has no `Male` actor at all (e.g. `["any", "female"]`,
///      `["female", "any"]`, `["any", "female", "female"]`, or equal-scale `["any", "any"]`),
///      the first remaining `Unknown` slot becomes `Male` so MF scenes never render as 2 females.
///    - Any remaining `Unknown` slots become `Female`.
pub fn resolve_unknown_actor_sexes(sexes: &mut [Sex], has_sos_bend: &[bool], scales: &[f32]) {
    let n = sexes.len();
    if n == 0 || !sexes.iter().any(|&s| s == Sex::Unknown) {
        return;
    }

    let get_sos = |i: usize| has_sos_bend.get(i).copied().unwrap_or(false);
    let get_scale = |i: usize| {
        let s = scales.get(i).copied().unwrap_or(1.0);
        if s > 0.01 { s } else { 1.0 }
    };

    if n == 1 {
        sexes[0] = if get_sos(0) || get_scale(0) >= 1.02 {
            Sex::Male
        } else {
            Sex::Female
        };
        return;
    }

    // 1a. Discriminating `sosBend` presence (at least one actor has it, at least one does not)
    let any_sos = (0..n).any(get_sos);
    let all_sos = (0..n).all(get_sos);
    if any_sos && !all_sos {
        for i in 0..n {
            if sexes[i] == Sex::Unknown && get_sos(i) {
                sexes[i] = Sex::Male;
            }
        }
    }

    // 1b. Discriminating male Nord height scale (e.g. 1.03 vs 1.0)
    let min_scale = (0..n)
        .map(get_scale)
        .fold(f32::INFINITY, f32::min);
    for i in 0..n {
        if sexes[i] == Sex::Unknown {
            let sc = get_scale(i);
            if sc >= 1.02 && sc > min_scale + 0.015 {
                sexes[i] = Sex::Male;
            }
        }
    }

    // 2. If still no male in a 2P+ scene, assign the first remaining Unknown slot to Male
    if !sexes.iter().any(|&s| s == Sex::Male) {
        if let Some(first_unk) = sexes.iter_mut().find(|s| **s == Sex::Unknown) {
            *first_unk = Sex::Male;
        }
    }

    // 3. Remaining Unknown slots resolve to Female
    for s in sexes.iter_mut() {
        if *s == Sex::Unknown {
            *s = Sex::Female;
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ActorOffset {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub r_deg: f32,
    pub scale: f32,
    pub sos_bend: i32,
    pub schlong_scale: f32,
}

#[derive(Debug, Clone)]
pub struct PosedActor {
    pub actor_index: usize,
    pub sex: Sex,
    pub scale: f32,
    /// Unanimated actor world/scene base origin (`NPC` node above `NPC Root [Root]`).
    pub origin_pos: Vec3,
    pub origin_rot: Quat,
    pub bones: HashMap<String, Vec3>,
    pub bone_rots: HashMap<String, Quat>,
    pub bone_scales: HashMap<String, f32>,
}

/// Evaluate forward kinematics for one actor at normalized animation time `t_norm` in [0, 1].
pub fn evaluate_actor_pose(
    skeleton: &Skeleton,
    clip: &AnimationClip,
    t_norm: f32,
    actor_index: usize,
    sex: Sex,
    offset: ActorOffset,
) -> Result<PosedActor> {
    let track_transforms = sample_animation(clip, t_norm)?;
    let num_bones = skeleton.bone_names.len();

    let mut local_pose = skeleton.reference_pose.clone();
    if local_pose.len() < num_bones {
        local_pose.resize(num_bones, QsTransform::IDENTITY);
    }

    let has_names = clip.track_names.len() == track_transforms.len()
        && clip.track_names.iter().any(|s| !s.is_empty());

    let mut genital_animated = false;
    if has_names {
        for (ti, tr) in track_transforms.iter().enumerate() {
            let tname = &clip.track_names[ti];
            if let Some(&bi) = skeleton.name_to_index.get(tname) {
                local_pose[bi] = *tr;
                if tname == "NPC Genitals01 [Gen01]" {
                    genital_animated = true;
                }
            }
        }
    } else if !clip.track_to_bone.is_empty() {
        for (ti, tr) in track_transforms.iter().enumerate() {
            if let Some(&bi) = clip.track_to_bone.get(ti) {
                if bi >= 0 && (bi as usize) < num_bones {
                    local_pose[bi as usize] = *tr;
                    if skeleton.bone_names[bi as usize] == "NPC Genitals01 [Gen01]" {
                        genital_animated = true;
                    }
                }
            }
        }
    } else {
        for (ti, tr) in track_transforms.iter().enumerate() {
            if ti < num_bones {
                local_pose[ti] = *tr;
                if skeleton.bone_names[ti] == "NPC Genitals01 [Gen01]" {
                    genital_animated = true;
                }
            }
        }
    }

    // Forward kinematics with unit bone scale (Skyrim ignores exporter dummy scale tracks).
    let mut world_pose = vec![QsTransform::IDENTITY; num_bones];
    for i in 0..num_bones {
        let mut local = local_pose[i];
        local.scale = Vec3::ONE;
        let parent = skeleton.parent_indices.get(i).copied().unwrap_or(-1);
        if parent >= 0 && (parent as usize) < i {
            world_pose[i] = QsTransform::mul(world_pose[parent as usize], local);
        } else {
            world_pose[i] = local;
        }
    }

    let scale = if offset.scale > 0.01 { offset.scale } else { 1.0 };
    // Skyrim / OStim Z rotation (`r` degrees) is clockwise about +Z (see OStimNG `Thread::alignActor`:
    // `(cos*x + sin*y, -sin*x + cos*y)` and `SetAngle(0, 0, r)`), which in right-handed Z-up math
    // is `Quat::from_axis_angle(+Z, -r_deg.to_radians())`.
    let rot_z = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), -offset.r_deg.to_radians());
    let shift = Vec3::new(offset.x, offset.y, offset.z);

    let mut bones = HashMap::with_capacity(num_bones + 8);
    let mut bone_rots = HashMap::with_capacity(num_bones + 8);
    let mut bone_scales = HashMap::new();
    for (i, bname) in skeleton.bone_names.iter().enumerate() {
        let p = rot_z.rotate_vec3(world_pose[i].translation.scale(scale)).add(shift);
        let r = rot_z.mul(world_pose[i].rotation).normalize();
        bones.insert(bname.clone(), p);
        bone_rots.insert(bname.clone(), r);
    }

    if sex == Sex::Male && !genital_animated {
        synthesize_genital_bones(
            &mut bones,
            &mut bone_rots,
            &mut bone_scales,
            scale,
            offset.sos_bend,
            offset.schlong_scale,
        );
    }

    Ok(PosedActor {
        actor_index,
        sex,
        scale,
        origin_pos: shift,
        origin_rot: rot_z,
        bones,
        bone_rots,
        bone_scales,
    })
}

/// Exact in-game SOS / The New Gentleman (TNG) auxbones hierarchy (`TngSkeleton.hkx`):
/// parent index per bone (`-1` = attached to `NPC Pelvis [Pelv]`).
const SOS_BONE_NAMES: [&str; 8] = [
    "NPC GenitalsBase [GenBase]",
    "NPC GenitalsScrotum [GenScrot]",
    "NPC Genitals01 [Gen01]",
    "NPC Genitals02 [Gen02]",
    "NPC Genitals03 [Gen03]",
    "NPC Genitals04 [Gen04]",
    "NPC Genitals05 [Gen05]",
    "NPC Genitals06 [Gen06]",
];
const SOS_BONE_PARENTS: [i32; 8] = [-1, 0, 0, 2, 3, 4, 5, 6];

/// Combined `TngOffsetMale.hkx` + `TngErect.hkx` local transforms (`sosBend = 0`, erect).
/// Extracted directly from Skyrim SE `meshes/auxbones/TNG/` (identical to `meshes/auxbones/SOS/`).
const SOS_ERECT_LOCAL: [([f32; 3], [f32; 4]); 8] = [
    ([0.000000, 4.746026, -3.397522], [0.000000, -0.940457, 0.339909, 0.001727]),
    ([-0.019400, 3.032864, 3.255975], [0.464266, -0.061142, -0.029707, 0.883084]),
    ([0.001109, 2.815716, -0.809576], [-0.340558, -0.000111, 0.001686, 0.940222]),
    ([-0.005005, 1.705794, 0.000000], [-0.001036, -0.000001, 0.002763, 0.999996]),
    ([0.000000, 1.305695, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.000000, 1.102321, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.000000, 1.068660, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.000000, 2.554799, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
];

/// Combined `TngOffsetMale.hkx` + `TngFlaccid.hkx` local transforms (`sosBend = -10` / `SOSFlaccid`).
const SOS_FLACCID_LOCAL: [([f32; 3], [f32; 4]); 8] = [
    ([0.000000, 4.746026, -3.397522], [0.000000, -0.940457, 0.339909, 0.001727]),
    ([-0.019400, 3.032864, 3.255975], [0.464266, -0.061142, -0.029707, 0.883084]),
    ([0.000699, 3.014305, -1.509921], [0.089987, 0.000478, 0.002060, 0.995941]),
    ([-0.002527, 0.903602, -0.857860], [0.131265, 0.000181, 0.002752, 0.991343]),
    ([0.000000, 1.705694, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.000000, 0.502321, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.000000, 0.668660, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.000000, 0.954799, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
];

/// Additive `TngBendUp.hkx` end-frame (`t=1.0`, `SOSBend9`, total +65.3 deg upward).
/// Applied by `TngMaleBehavior.hkx` with linear blend weight `w = sosBend / 9.0` for `1..=9`.
const SOS_BEND_UP_ADD: [([f32; 3], [f32; 4]); 8] = [
    ([0.000000, 0.000000, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.000000, 0.000000, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.003870, 0.000000, 0.003249], [-0.365471, 0.000000, 0.001036, 0.930822]),
    ([0.000000, 0.000000, 0.000000], [-0.079105, 0.000000, 0.006563, 0.996845]),
    ([0.000000, 0.000000, 0.000000], [-0.077723, 0.000000, 0.005182, 0.996962]),
    ([0.000000, 0.000000, 0.000000], [-0.038689, 0.000000, 0.002418, 0.999248]),
    ([0.000000, 0.000000, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.000000, 0.000000, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
];

/// Additive `TngBendDown.hkx` end-frame (`t=1.0`, `SOSBend-9`, total -63.1 deg downward).
/// Applied by `TngMaleBehavior.hkx` with linear blend weight `w = |sosBend| / 9.0` for `-9..=-1`.
const SOS_BEND_DOWN_ADD: [([f32; 3], [f32; 4]); 8] = [
    ([0.000000, 0.000000, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.000000, 0.000000, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.003725, 0.177916, -0.624260], [0.442848, 0.000000, 0.000691, 0.896596]),
    ([0.000000, 0.000000, 0.000000], [0.027289, 0.000000, 0.000000, 0.999628]),
    ([0.000000, 0.000000, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
    ([0.000000, 0.000000, 0.000000], [0.030744, 0.000000, 0.000000, 0.999527]),
    ([0.000000, 0.000000, 0.000000], [0.034198, 0.000000, 0.000000, 0.999415]),
    ([0.000000, 0.000000, 0.000000], [0.000000, 0.000000, 0.000000, 1.000000]),
];

fn slerp_from_identity(q: Quat, t: f32) -> Quat {
    let mut b = q.normalize();
    if b.w < 0.0 {
        b = Quat::new(-b.x, -b.y, -b.z, -b.w);
    }
    let dot = b.w.clamp(-1.0, 1.0);
    if dot > 0.9995 {
        return Quat::new(b.x * t, b.y * t, b.z * t, 1.0 + (b.w - 1.0) * t).normalize();
    }
    let theta = dot.acos();
    let sin_t = theta.sin();
    let s0 = ((1.0 - t) * theta).sin() / sin_t;
    let s1 = (t * theta).sin() / sin_t;
    Quat::new(s1 * b.x, s1 * b.y, s1 * b.z, s0 + s1 * b.w).normalize()
}

/// Evaluate exact in-game SOS / TNG genital bone FK (`GenBase`, `GenScrot`, `Gen01..06`)
/// in world space from `NPC Pelvis [Pelv]`.
///
/// Matches Skyrim's `TngMaleBehavior.hkx` / `SOSMale.hkx` auxbones graph:
/// - `sos_bend <= -10`: `SOSFlaccid` (`TngOffsetMale + TngFlaccid`)
/// - `sos_bend in -9..=9`: `TngOffsetMale + TngErect` plus additive `TngBendUp` / `TngBendDown`
///   with weight `|sos_bend| / 9.0`.
/// - `schlong_scale` scales cleanly outward from `Gen01` (keeping `GenBase` welded to the pelvis).
fn eval_sos_genital_fk(
    pelv_pos: Vec3,
    pelv_rot: Quat,
    actor_scale: f32,
    sos_bend: i32,
    schlong_scale: f32,
) -> [(Vec3, Quat, f32); 8] {
    let s_scale = if schlong_scale > 0.05 { schlong_scale } else { 1.0 };
    let scrot_scale = 1.0 + (s_scale - 1.0) * 0.5;
    let is_flaccid = sos_bend <= -10;
    let clamped = sos_bend.clamp(-9, 9);
    let bend_w = (clamped.abs() as f32) / 9.0;
    let bend_add = if is_flaccid || clamped == 0 {
        None
    } else if clamped > 0 {
        Some(&SOS_BEND_UP_ADD)
    } else {
        Some(&SOS_BEND_DOWN_ADD)
    };
    let base_table = if is_flaccid { &SOS_FLACCID_LOCAL } else { &SOS_ERECT_LOCAL };

    let mut local_world = [QsTransform::IDENTITY; 8];
    let mut out = [(Vec3::ZERO, Quat::IDENTITY, 1.0f32); 8];

    for i in 0..8 {
        let (bt, br) = base_table[i];
        let mut t = Vec3::new(bt[0], bt[1], bt[2]);
        let mut r = Quat::new(br[0], br[1], br[2], br[3]).normalize();

        if let Some(add) = bend_add {
            let (at, ar) = add[i];
            t = t.add(Vec3::new(at[0], at[1], at[2]).scale(bend_w));
            let aq = Quat::new(ar[0], ar[1], ar[2], ar[3]);
            r = r.mul(slerp_from_identity(aq, bend_w)).normalize();
        }

        // Scale shaft lengths cleanly from Gen01 outward (i >= 3 are children of Gen01..Gen05),
        // keeping GenBase welded to pelvis and Gen01 anchored at its exact pelvic attachment.
        if i == 1 {
            t = t.scale(scrot_scale);
        } else if i >= 3 {
            t = t.scale(s_scale);
        }

        let loc = QsTransform {
            translation: t,
            rotation: r,
            scale: Vec3::ONE,
        };
        let parent = SOS_BONE_PARENTS[i];
        local_world[i] = if parent >= 0 {
            QsTransform::mul(local_world[parent as usize], loc)
        } else {
            loc
        };

        let bone_scale = match i {
            0 => 1.0,
            1 => scrot_scale,
            _ => s_scale,
        };
        let w_pos = pelv_pos.add(pelv_rot.rotate_vec3(local_world[i].translation.scale(actor_scale)));
        let w_rot = pelv_rot.mul(local_world[i].rotation).normalize();
        out[i] = (w_pos, w_rot, bone_scale);
    }

    out
}

/// Synthesize XPMSSE / SOS / TNG genital bones (`GenitalsBase`, `GenitalsScrotum`, `Genitals01..06`)
/// from `NPC Pelvis [Pelv]`, applying exact in-game SOS/TNG `sosBend` (`-10` flaccid, `-9..+9` bend)
/// and `schlong_scale` anchored at `Genitals01`.
fn synthesize_genital_bones(
    bones: &mut HashMap<String, Vec3>,
    bone_rots: &mut HashMap<String, Quat>,
    bone_scales: &mut HashMap<String, f32>,
    actor_scale: f32,
    sos_bend: i32,
    schlong_scale: f32,
) {
    let (pelv_pos, pelv_rot) = match (
        bones.get("NPC Pelvis [Pelv]").copied(),
        bone_rots.get("NPC Pelvis [Pelv]").copied(),
    ) {
        (Some(p), Some(r)) => (p, r),
        _ => return,
    };

    let evaluated = eval_sos_genital_fk(pelv_pos, pelv_rot, actor_scale, sos_bend, schlong_scale);
    for i in 0..8 {
        let (pos, rot, b_scale) = evaluated[i];
        bones.insert(SOS_BONE_NAMES[i].to_string(), pos);
        bone_rots.insert(SOS_BONE_NAMES[i].to_string(), rot);
        bone_scales.insert(SOS_BONE_NAMES[i].to_string(), b_scale);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_any_sex_slots_to_avoid_duplicate_females() {
        // OARE_CunnilingusRearHeadHeld: [any (sosBend=0, 1.03), female (1.0)] -> [Male, Female]
        let mut s = [Sex::Unknown, Sex::Female];
        resolve_unknown_actor_sexes(&mut s, &[true, false], &[1.03, 1.0]);
        assert_eq!(s, [Sex::Male, Sex::Female]);

        // [any, female] even without sosBend or scale hints -> [Male, Female]
        let mut s = [Sex::Unknown, Sex::Female];
        resolve_unknown_actor_sexes(&mut s, &[false, false], &[1.0, 1.0]);
        assert_eq!(s, [Sex::Male, Sex::Female]);

        // [female, any] -> [Female, Male]
        let mut s = [Sex::Female, Sex::Unknown];
        resolve_unknown_actor_sexes(&mut s, &[false, false], &[1.0, 1.0]);
        assert_eq!(s, [Sex::Female, Sex::Male]);

        // [male, any] -> [Male, Female]
        let mut s = [Sex::Male, Sex::Unknown];
        resolve_unknown_actor_sexes(&mut s, &[true, false], &[1.03, 1.0]);
        assert_eq!(s, [Sex::Male, Sex::Female]);

        // [any, female, female] -> [Male, Female, Female]
        let mut s = [Sex::Unknown, Sex::Female, Sex::Female];
        resolve_unknown_actor_sexes(&mut s, &[true, false, false], &[1.03, 1.0, 1.0]);
        assert_eq!(s, [Sex::Male, Sex::Female, Sex::Female]);

        // OCR_FM_BasicIdle: [any (1.0), any (1.03)] -> [Female, Male]
        let mut s = [Sex::Unknown, Sex::Unknown];
        resolve_unknown_actor_sexes(&mut s, &[false, false], &[1.0, 1.03]);
        assert_eq!(s, [Sex::Female, Sex::Male]);

        // Explicit [female, female] stays [Female, Female]
        let mut s = [Sex::Female, Sex::Female];
        resolve_unknown_actor_sexes(&mut s, &[false, false], &[1.0, 1.0]);
        assert_eq!(s, [Sex::Female, Sex::Female]);

        // Sloppy [male, any] where both have sosBend -> [Male, Female]
        let mut s = [Sex::Male, Sex::Unknown];
        resolve_unknown_actor_sexes(&mut s, &[true, true], &[1.0, 1.0]);
        assert_eq!(s, [Sex::Male, Sex::Female]);
    }

    #[test]
    fn sos_genital_fk_matches_in_game_tng_angles() {
        let pitch_deg = |q: Quat| {
            let dir = q.rotate_vec3(Vec3::new(0.0, 1.0, 0.0));
            dir.z.atan2(dir.y).to_degrees()
        };

        // sosBend = 0: erect horizontal shaft from TngOffsetMale + TngErect
        let b0 = eval_sos_genital_fk(Vec3::ZERO, Quat::IDENTITY, 1.0, 0, 1.0);
        assert!((b0[0].0.z - (-3.398)).abs() < 0.02, "GenBase z={}", b0[0].0.z);
        assert!((b0[2].0.y - 7.429).abs() < 0.02, "Gen01 y={}", b0[2].0.y);
        assert!((b0[2].0.z - (-4.575)).abs() < 0.02, "Gen01 z={}", b0[2].0.z);
        assert!((b0[7].0.y - 15.166).abs() < 0.03, "Gen06 y={}", b0[7].0.y);
        assert!(pitch_deg(b0[7].1).abs() < 1.0, "Gen06 pitch={}", pitch_deg(b0[7].1));

        // sosBend = +9: TngBendUp full (+43 deg at Gen01, +65.5 deg at Gen04..06, straight distal)
        let bp9 = eval_sos_genital_fk(Vec3::ZERO, Quat::IDENTITY, 1.0, 9, 1.0);
        assert!((pitch_deg(bp9[2].1) - 43.0).abs() < 1.0, "Gen01 +9 pitch={}", pitch_deg(bp9[2].1));
        assert!((pitch_deg(bp9[7].1) - 65.5).abs() < 1.0, "Gen06 +9 pitch={}", pitch_deg(bp9[7].1));
        assert!((pitch_deg(bp9[5].1) - pitch_deg(bp9[7].1)).abs() < 0.1, "Gen04..06 should be straight");

        // sosBend = -9: TngBendDown full (-52.5 deg at Gen01, -62.9 deg at Gen06)
        let bm9 = eval_sos_genital_fk(Vec3::ZERO, Quat::IDENTITY, 1.0, -9, 1.0);
        assert!((pitch_deg(bm9[2].1) - (-52.5)).abs() < 1.0, "Gen01 -9 pitch={}", pitch_deg(bm9[2].1));
        assert!((pitch_deg(bm9[7].1) - (-62.9)).abs() < 1.0, "Gen06 -9 pitch={}", pitch_deg(bm9[7].1));

        // sosBend = -10: SOSFlaccid hangs downward (~-65 deg) and is shorter than erect
        let flac = eval_sos_genital_fk(Vec3::ZERO, Quat::IDENTITY, 1.0, -10, 1.0);
        assert!(pitch_deg(flac[7].1) < -60.0, "Flaccid pitch={}", pitch_deg(flac[7].1));
        let erect_len = b0[7].0.sub(b0[2].0).len();
        let flac_len = flac[7].0.sub(flac[2].0).len();
        assert!(flac_len < erect_len * 0.75, "Flaccid should be shorter: {} vs {}", flac_len, erect_len);

        // schlong_scale != 1.0 keeps GenBase and Gen01 anchored without shifting Gen01 downward
        let scaled = eval_sos_genital_fk(Vec3::ZERO, Quat::IDENTITY, 1.0, 0, 1.5);
        assert!(scaled[0].0.sub(b0[0].0).len() < 1e-4);
        assert!(scaled[2].0.sub(b0[2].0).len() < 1e-4);
        assert!((scaled[7].0.sub(scaled[2].0).len() - erect_len * 1.5).abs() < 0.05);
    }
}
