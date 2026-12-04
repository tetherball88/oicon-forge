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

/// Synthesize XPMSSE / SOS / TNG genital bones (`GenitalsBase`, `GenitalsScrotum`, `Genitals01..06`)
/// from `NPC Pelvis [Pelv]`, applying OStim `sosBend` (-10..+10) and uniform `schlong_scale`
/// anchored flush at `GenitalsBase`.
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

    let rot_y_180 = Quat::new(0.0, 1.0, 0.0, 0.0);
    let total_rad = (sos_bend.clamp(-10, 10) as f32 * 8.0).to_radians();
    let s_scale = if schlong_scale > 0.05 { schlong_scale } else { 1.0 };

    let mut insert_bone = |name: &str, local_pos: Vec3, local_rot: Quat, b_scale: f32| {
        bones.insert(
            name.to_string(),
            pelv_pos.add(pelv_rot.rotate_vec3(local_pos.scale(actor_scale))),
        );
        bone_rots.insert(name.to_string(), pelv_rot.mul(local_rot).normalize());
        bone_scales.insert(name.to_string(), b_scale);
    };

    // Base collar anchored on pelvis; smoothly blends scale so pelvic seam stays flush
    let base_pos = Vec3::new(0.0, 4.75, -4.43);
    let base_rot = Quat::from_axis_angle(
        Vec3::new(1.0, 0.0, 0.0),
        (-40.0f32).to_radians() + total_rad * 0.12,
    )
    .mul(rot_y_180)
    .normalize();
    insert_bone("NPC GenitalsBase [GenBase]", base_pos, base_rot, 1.0 + (s_scale - 1.0) * 0.55);

    // Scrotum scales slightly more conservatively than shaft
    let scrot_scale = 1.0 + (s_scale - 1.0) * 0.65;
    let scrot_pos = base_pos.add(Vec3::new(0.0, 0.22, -4.44).scale(scrot_scale));
    let scrot_rot = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), (-90.0f32).to_radians())
        .mul(rot_y_180)
        .normalize();
    insert_bone("NPC GenitalsScrotum [GenScrot]", scrot_pos, scrot_rot, scrot_scale);

    // 6-joint shaft chain with smooth pitch distribution
    const GEN_NAMES: [&str; 6] = [
        "NPC Genitals01 [Gen01]",
        "NPC Genitals02 [Gen02]",
        "NPC Genitals03 [Gen03]",
        "NPC Genitals04 [Gen04]",
        "NPC Genitals05 [Gen05]",
        "NPC Genitals06 [Gen06]",
    ];
    const GEN_WEIGHTS: [f32; 6] = [0.46, 0.20, 0.14, 0.10, 0.06, 0.04];
    const GEN_LENS: [f32; 5] = [1.71, 1.50, 1.47, 1.35, 1.04];

    let mut cur_local = base_pos.add(Vec3::new(0.0, 1.43, -1.21).scale(s_scale));
    let mut cum_rad = 0.0f32;
    for k in 0..6 {
        cum_rad += total_rad * GEN_WEIGHTS[k];
        let q_local = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), cum_rad)
            .mul(rot_y_180)
            .normalize();
        insert_bone(GEN_NAMES[k], cur_local, q_local, s_scale);
        if k < 5 {
            let dir = Vec3::new(0.0, cum_rad.cos(), cum_rad.sin());
            cur_local = cur_local.add(dir.scale(GEN_LENS[k] * s_scale));
        }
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
}
