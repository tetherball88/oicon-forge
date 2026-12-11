use crate::furniture::{autodetect_skyrim_data_dir, BsaArchive};
use crate::hkx::{QsTransform, Quat, Skeleton, Vec3};
use crate::pose::PosedActor;
use anyhow::{anyhow, bail, Context, Result};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 3x3 row-major rotation matrix + translation + uniform scale (NIF SkinTransform).
#[derive(Debug, Clone, Copy)]
pub struct MatTransform {
    pub rot: [f32; 9],
    pub trans: Vec3,
    pub scale: f32,
}

impl Default for MatTransform {
    fn default() -> Self {
        Self {
            rot: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            trans: Vec3::ZERO,
            scale: 1.0,
        }
    }
}

impl MatTransform {
    #[inline]
    pub fn transform_point(&self, v: Vec3) -> Vec3 {
        let sx = v.x * self.scale;
        let sy = v.y * self.scale;
        let sz = v.z * self.scale;
        Vec3::new(
            self.rot[0] * sx + self.rot[1] * sy + self.rot[2] * sz + self.trans.x,
            self.rot[3] * sx + self.rot[4] * sy + self.rot[5] * sz + self.trans.y,
            self.rot[6] * sx + self.rot[7] * sy + self.rot[8] * sz + self.trans.z,
        )
    }

    pub fn from_inv_qs(qs: QsTransform) -> Self {
        let q_inv = Quat::new(-qs.rotation.x, -qs.rotation.y, -qs.rotation.z, qs.rotation.w).normalize();
        let rot = quat_to_mat3(q_inv);
        let t_inv = q_inv.rotate_vec3(qs.translation.scale(-1.0));
        Self {
            rot,
            trans: t_inv,
            scale: 1.0,
        }
    }

    /// Compute the bone's bind-pose origin in character space from its inverse-bind transform.
    /// Since `v_local = R * (scale * v) + trans`, `v_local = 0 => v = -(R^T * trans) / scale`.
    #[inline]
    pub fn inverse_translation(&self) -> Vec3 {
        let inv_sc = if self.scale.abs() > 1e-6 {
            1.0 / self.scale
        } else {
            1.0
        };
        let r = &self.rot;
        let t = self.trans;
        Vec3::new(
            -(r[0] * t.x + r[3] * t.y + r[6] * t.z) * inv_sc,
            -(r[1] * t.x + r[4] * t.y + r[7] * t.z) * inv_sc,
            -(r[2] * t.x + r[5] * t.y + r[8] * t.z) * inv_sc,
        )
    }

    /// Compose `self * child` (parent transform applied after child transform).
    #[inline]
    pub fn mul(&self, child: &MatTransform) -> Self {
        let a = &self.rot;
        let b = &child.rot;
        let mut rot = [0.0f32; 9];
        for r in 0..3 {
            for c in 0..3 {
                rot[r * 3 + c] =
                    a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
            }
        }
        Self {
            rot,
            trans: self.transform_point(child.trans),
            scale: self.scale * child.scale,
        }
    }
}

fn quat_to_mat3(q: Quat) -> [f32; 9] {
    let (x, y, z, w) = (q.x, q.y, q.z, q.w);
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz) = (x * y, x * z, y * z);
    let (wx, wy, wz) = (w * x, w * y, w * z);
    [
        1.0 - 2.0 * (yy + zz),
        2.0 * (xy - wz),
        2.0 * (xz + wy),
        2.0 * (xy + wz),
        1.0 - 2.0 * (xx + zz),
        2.0 * (yz - wx),
        2.0 * (xz - wy),
        2.0 * (yz + wx),
        1.0 - 2.0 * (xx + yy),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GroinVariant {
    #[default]
    Always,
    /// Rendered only when a schlong mesh is active (uncapped malebody_1.nif paired with TNG/SOS schlong).
    OnlyWithSchlong,
    /// Rendered only when schlong is hidden or unavailable (seamlessly welded Ken-doll capped malebody_1.nif).
    OnlyWithoutSchlong,
}

/// Coarse anatomical region ID per triangle for same-actor self-occlusion contour extraction.
/// Allows clean outlining of hands on hips/belly/thighs, forearms across torsos, and crossed
/// legs/feet without creating spurious seams at smooth anatomical joints (wrists, elbows, hips, etc.).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BodyZone {
    #[default]
    Torso = 0,
    Head = 1,
    Hair = 2,
    LeftUpperArm = 3,
    RightUpperArm = 4,
    LeftForearm = 5,
    RightForearm = 6,
    LeftHand = 7,
    RightHand = 8,
    LeftThigh = 9,
    RightThigh = 10,
    LeftCalf = 11,
    RightCalf = 12,
    LeftFoot = 13,
    RightFoot = 14,
    Schlong = 15,
    Prop = 16,
}

impl BodyZone {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Torso,
            1 => Self::Head,
            2 => Self::Hair,
            3 => Self::LeftUpperArm,
            4 => Self::RightUpperArm,
            5 => Self::LeftForearm,
            6 => Self::RightForearm,
            7 => Self::LeftHand,
            8 => Self::RightHand,
            9 => Self::LeftThigh,
            10 => Self::RightThigh,
            11 => Self::LeftCalf,
            12 => Self::RightCalf,
            13 => Self::LeftFoot,
            14 => Self::RightFoot,
            15 => Self::Schlong,
            _ => Self::Prop,
        }
    }

    #[inline]
    pub fn is_fine_part(self) -> bool {
        matches!(self, Self::LeftHand | Self::RightHand | Self::LeftFoot | Self::RightFoot)
    }

    /// Tie-break priority when two disconnected parts meet flush or clip slightly (`|dz| <= 0.18`).
    /// Higher-priority smaller extremities (hands/feet/forearms/calves) own the single-pixel edge.
    #[inline]
    pub fn foreground_priority(self) -> u8 {
        match self {
            Self::LeftHand | Self::RightHand => 6,
            Self::LeftFoot | Self::RightFoot => 5,
            Self::LeftForearm | Self::RightForearm | Self::LeftCalf | Self::RightCalf => 4,
            Self::Schlong => 3,
            Self::Head | Self::Hair => 2,
            Self::LeftUpperArm | Self::RightUpperArm | Self::LeftThigh | Self::RightThigh => 1,
            Self::Torso | Self::Prop => 0,
        }
    }
}

/// High-level NIF asset category used to compute per-triangle `BodyZone` labels once at load time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyPartKind {
    Body,
    Hand,
    Foot,
    Head,
    Schlong,
    Prop,
}

#[derive(Debug, Clone)]
pub struct SkinnedShape {
    pub vertices: Vec<Vec3>,
    /// Shared immutable triangle index list (Arc avoids cloning ~20k triangles per actor/scene).
    pub triangles: Arc<[[u32; 3]]>,
    pub bone_names: Vec<String>,
    pub bone_inv_binds: Vec<MatTransform>,
    /// Per-vertex influences sorted descending by weight (up to 4 normalized pairs).
    pub weights: Vec<[(u16, f32); 4]>,
    pub is_head: bool,
    pub is_schlong: bool,
    pub groin_variant: GroinVariant,
    /// Optional per-triangle `BodyZone as u8` array (empty means every triangle uses `default_zone`).
    pub tri_zones: Arc<[u8]>,
    pub default_zone: BodyZone,
}

#[derive(Debug, Clone)]
pub struct CharacterMeshSet {
    pub shapes: Vec<SkinnedShape>,
}

/// Load all skinned `BSTriShape` / `BSDynamicTriShape` meshes from a Skyrim SE (`bs_ver >= 100`) NIF file.
pub fn load_nif_shapes(path: &Path, skip_substrings: &[&str], is_head: bool) -> Result<Vec<SkinnedShape>> {
    let d = fs::read(path).with_context(|| format!("Failed to read NIF {}", path.display()))?;
    load_nif_shapes_bytes(&d, &path.display().to_string(), skip_substrings, is_head)
}

/// Load all skinned `BSTriShape` / `BSDynamicTriShape` meshes from raw Skyrim SE (`bs_ver >= 100`) NIF bytes.
pub fn load_nif_shapes_bytes(
    d: &[u8],
    label: &str,
    skip_substrings: &[&str],
    is_head: bool,
) -> Result<Vec<SkinnedShape>> {
    let nl = d
        .iter()
        .position(|&b| b == b'\n')
        .ok_or_else(|| anyhow!("Invalid NIF header in {}", label))?;
    let mut pos = nl + 1;
    let _ver = r_u32(d, &mut pos)?;
    let _endian = r_u8(d, &mut pos)?;
    let _uver = r_u32(d, &mut pos)?;
    let nblk = r_u32(d, &mut pos)? as usize;
    let bs_ver = r_u32(d, &mut pos)?;
    if bs_ver < 100 {
        bail!("Expected Skyrim SE NIF (bs_ver>=100), got bs_ver={} in {}", bs_ver, label);
    }
    for _ in 0..3 {
        let l = r_u8(&d, &mut pos)? as usize;
        pos = pos
            .checked_add(l)
            .filter(|&p| p <= d.len())
            .ok_or_else(|| anyhow!("NIF header EOF in {}", label))?;
    }
    if bs_ver == 130 {
        let l = r_u8(&d, &mut pos)? as usize;
        pos = pos
            .checked_add(l)
            .filter(|&p| p <= d.len())
            .ok_or_else(|| anyhow!("NIF header EOF in {}", label))?;
    }

    let ntypes = r_u16(&d, &mut pos)? as usize;
    let mut types = Vec::with_capacity(ntypes.min(4096));
    for _ in 0..ntypes {
        let l = r_u32(&d, &mut pos)? as usize;
        let end = pos
            .checked_add(l)
            .ok_or_else(|| anyhow!("NIF type string overflow in {}", label))?;
        let slice = d
            .get(pos..end)
            .ok_or_else(|| anyhow!("NIF type string EOF in {}", label))?;
        types.push(String::from_utf8_lossy(slice).into_owned());
        pos = end;
    }

    let mut type_idxs = Vec::with_capacity(nblk.min(65536));
    for _ in 0..nblk {
        let ti = r_u16(&d, &mut pos)? as usize;
        if ti >= types.len() {
            bail!(
                "NIF invalid block type index {} (types={}) in {}",
                ti,
                types.len(),
                label
            );
        }
        type_idxs.push(ti);
    }
    let mut block_sizes = Vec::with_capacity(nblk.min(65536));
    for _ in 0..nblk {
        block_sizes.push(r_u32(&d, &mut pos)? as usize);
    }

    let nstrs = r_u32(&d, &mut pos)? as usize;
    let _max_str = r_u32(&d, &mut pos)?;
    let mut strings = Vec::with_capacity(nstrs.min(65536));
    for _ in 0..nstrs {
        let l = r_u32(&d, &mut pos)? as usize;
        let end = pos
            .checked_add(l)
            .ok_or_else(|| anyhow!("NIF string overflow in {}", label))?;
        let slice = d
            .get(pos..end)
            .ok_or_else(|| anyhow!("NIF string EOF in {}", label))?;
        strings.push(String::from_utf8_lossy(slice).into_owned());
        pos = end;
    }
    let ngroups = r_u32(&d, &mut pos)? as usize;
    pos = pos
        .checked_add(ngroups.saturating_mul(4))
        .filter(|&p| p <= d.len())
        .ok_or_else(|| anyhow!("NIF groups EOF in {}", label))?;

    let mut block_offs = Vec::with_capacity(nblk.min(65536));
    let mut cur = pos;
    for &sz in &block_sizes {
        if cur > d.len() {
            bail!("NIF block offset past EOF in {}", label);
        }
        block_offs.push(cur);
        cur = cur.saturating_add(sz);
    }

    let mut node_names: HashMap<usize, String> = HashMap::new();
    for i in 0..nblk {
        if types[type_idxs[i]] == "NiNode" {
            let mut p = block_offs[i];
            let ni = r_i32(&d, &mut p)?;
            if ni >= 0 && (ni as usize) < strings.len() {
                node_names.insert(i, strings[ni as usize].clone());
            }
        }
    }

    let mut out_shapes = Vec::new();
    for i in 0..nblk {
        let tname = types[type_idxs[i]].as_str();
        if tname != "BSTriShape" && tname != "BSDynamicTriShape" {
            continue;
        }
        let is_dynamic = tname == "BSDynamicTriShape";
        let mut p = block_offs[i];
        let name_idx = r_i32(&d, &mut p)?;
        let shape_name = if name_idx >= 0 && (name_idx as usize) < strings.len() {
            strings[name_idx as usize].as_str()
        } else {
            ""
        };
        let lname = shape_name.to_ascii_lowercase();
        if skip_substrings.iter().any(|sub| lname.contains(sub)) {
            continue;
        }

        let n_extra = r_u32(&d, &mut p)? as usize;
        p += n_extra * 4;
        let _ctrl_ref = r_i32(&d, &mut p)?;
        let av_flags = r_u32(&d, &mut p)?;
        // Skip NiAVObject Hidden shapes (bit 0)
        if (av_flags & 1) != 0 {
            continue;
        }
        p += 72; // transform(52) + collision_ref(4) + bounding_sphere(16)
        let skin_ref = r_i32(&d, &mut p)?;
        let shader_ref = r_i32(&d, &mut p)?;
        p += 14; // alpha_ref(4) + vdesc(8) + ntris(2)
        let nverts_shape = r_u16(&d, &mut p)? as usize;

        // Skip unskinned shapes and shaderless HDT-SMP collision/physics proxy meshes (invisible in Skyrim)
        if skin_ref < 0
            || (skin_ref as usize) >= nblk
            || shader_ref < 0
            || (shader_ref as usize) >= nblk
        {
            continue;
        }

        // BSDynamicTriShape stores nverts * f32[4] at the end of the block
        let mut dyn_verts: Option<Vec<Vec3>> = None;
        if is_dynamic && nverts_shape > 0 {
            let block_end = block_offs[i] + block_sizes[i];
            let dyn_bytes = nverts_shape * 16;
            if block_end >= block_offs[i] + dyn_bytes {
                let mut vp = block_end - dyn_bytes;
                let mut vs = Vec::with_capacity(nverts_shape);
                for _ in 0..nverts_shape {
                    let x = r_f32(&d, &mut vp)?;
                    let y = r_f32(&d, &mut vp)?;
                    let z = r_f32(&d, &mut vp)?;
                    let _w = r_f32(&d, &mut vp)?;
                    vs.push(Vec3::new(x, y, z));
                }
                dyn_verts = Some(vs);
            }
        }

        // BSDismemberSkinInstance / NiSkinInstance
        let mut sp = block_offs[skin_ref as usize];
        let data_ref = r_i32(&d, &mut sp)?;
        let part_ref = r_i32(&d, &mut sp)?;
        let _root_ref = r_i32(&d, &mut sp)?;
        let nbones = r_u32(&d, &mut sp)? as usize;
        let mut bone_names = Vec::with_capacity(nbones);
        for _ in 0..nbones {
            let bref = r_i32(&d, &mut sp)?;
            let bname = if bref >= 0 {
                node_names.get(&(bref as usize)).cloned().unwrap_or_default()
            } else {
                String::new()
            };
            bone_names.push(bname);
        }

        if data_ref < 0
            || part_ref < 0
            || (data_ref as usize) >= nblk
            || (part_ref as usize) >= nblk
        {
            continue;
        }

        // NiSkinPartition: vertices (if non-dynamic) + true triangles
        let mut pp = block_offs[part_ref as usize];
        let nparts = r_u32(&d, &mut pp)? as usize;
        let part_data_size = r_u32(&d, &mut pp)? as usize;
        let part_vsize = r_u32(&d, &mut pp)? as usize;
        let _part_vdesc = r_u64(&d, &mut pp)?;

        let nverts = if let Some(ref dv) = dyn_verts {
            dv.len()
        } else if part_vsize > 0 {
            part_data_size / part_vsize
        } else {
            0
        };
        if nverts == 0 {
            continue;
        }

        let vertices = if let Some(dv) = dyn_verts {
            pp += part_data_size;
            dv
        } else {
            let mut vs = Vec::with_capacity(nverts);
            for vi in 0..nverts {
                let mut vp = pp + vi * part_vsize;
                let x = r_f32(&d, &mut vp)?;
                let y = r_f32(&d, &mut vp)?;
                let z = r_f32(&d, &mut vp)?;
                vs.push(Vec3::new(x, y, z));
            }
            pp += part_data_size;
            vs
        };

        let mut triangles = Vec::new();
        for _ in 0..nparts {
            let p_nv = r_u16(&d, &mut pp)? as usize;
            let p_nt = r_u16(&d, &mut pp)? as usize;
            let p_nb = r_u16(&d, &mut pp)? as usize;
            let p_ns = r_u16(&d, &mut pp)? as usize;
            let p_nbpv = r_u16(&d, &mut pp)? as usize;
            pp += p_nb * 2;
            if r_u8(&d, &mut pp)? != 0 {
                pp += p_nv * 2;
            }
            if r_u8(&d, &mut pp)? != 0 {
                pp += p_nv * p_nbpv * 4;
            }
            let mut strip_sum = 0usize;
            for _ in 0..p_ns {
                strip_sum += r_u16(&d, &mut pp)? as usize;
            }
            if r_u8(&d, &mut pp)? != 0 {
                pp += if p_ns > 0 { strip_sum * 2 } else { p_nt * 6 };
            }
            if r_u8(&d, &mut pp)? != 0 {
                pp += p_nv * p_nbpv;
            }
            pp += 10; // SSE extra header: unk_short(2) + vdesc(8)
            triangles.reserve(p_nt);
            for _ in 0..p_nt {
                let i0 = r_u16(&d, &mut pp)? as u32;
                let i1 = r_u16(&d, &mut pp)? as u32;
                let i2 = r_u16(&d, &mut pp)? as u32;
                if (i0 as usize) < nverts && (i1 as usize) < nverts && (i2 as usize) < nverts {
                    triangles.push([i0, i1, i2]);
                }
            }
        }

        // NiSkinData: exact bone inverse-bind transforms + per-vertex weights
        let mut dp = block_offs[data_ref as usize] + 52;
        let data_nbones = r_u32(&d, &mut dp)? as usize;
        let has_vw = r_u8(&d, &mut dp)?;

        let mut bone_inv_binds = Vec::with_capacity(data_nbones);
        let mut raw_weights: Vec<Vec<(u16, f32)>> = vec![Vec::new(); nverts];
        for bi in 0..data_nbones {
            let mut rot = [0.0f32; 9];
            for r in &mut rot {
                *r = r_f32(&d, &mut dp)?;
            }
            let tx = r_f32(&d, &mut dp)?;
            let ty = r_f32(&d, &mut dp)?;
            let tz = r_f32(&d, &mut dp)?;
            let sc = r_f32(&d, &mut dp)?;
            dp += 16; // bounding sphere
            let b_nv = r_u16(&d, &mut dp)? as usize;
            bone_inv_binds.push(MatTransform {
                rot,
                trans: Vec3::new(tx, ty, tz),
                scale: sc,
            });
            if has_vw != 0 {
                for _ in 0..b_nv {
                    let vi = r_u16(&d, &mut dp)? as usize;
                    let w = r_f32(&d, &mut dp)?;
                    if vi < nverts && w > 1e-5 {
                        raw_weights[vi].push((bi as u16, w));
                    }
                }
            }
        }

        let mut weights = vec![[(0u16, 0.0f32); 4]; nverts];
        for (vi, list) in raw_weights.iter_mut().enumerate() {
            list.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            let mut sum = 0.0f32;
            for k in 0..list.len().min(4) {
                weights[vi][k] = list[k];
                sum += list[k].1;
            }
            if sum > 1e-6 {
                for k in 0..4 {
                    weights[vi][k].1 /= sum;
                }
            } else {
                weights[vi][0] = (0, 1.0);
            }
        }

        out_shapes.push(SkinnedShape {
            vertices,
            triangles: Arc::from(triangles),
            bone_names,
            bone_inv_binds,
            weights,
            is_head,
            is_schlong: false,
            groin_variant: GroinVariant::Always,
            tri_zones: Arc::from([]),
            default_zone: if is_head { BodyZone::Head } else { BodyZone::Torso },
        });
    }

    Ok(out_shapes)
}

/// Map XPMSSE/3BA/Softbody secondary bones (e.g. `L Breast01`, `Soft_L401`, `MouthL`, `NPC L Butt`)
/// to their skeleton parent by name when recognizable, returning `None` for arbitrary custom bones.
fn fallback_parent_bone_by_name(name: &str) -> Option<&'static str> {
    let l = name.to_ascii_lowercase();
    if l.contains("breast") || l.contains("chest") || l.contains("rib") || l.starts_with("soft_") {
        return Some("NPC Spine2 [Spn2]");
    }
    if l.contains("belly") || l.contains("stomach") {
        return Some("NPC Spine1 [Spn1]");
    }
    if l.contains("butt")
        || l.contains("pelv")
        || l.contains("pussy")
        || l.contains("anus")
        || l.contains("rectum")
        || l.contains("vagina")
        || l.contains("clit")
        || l.contains("genital")
        || l.contains("schlong")
        || l.contains("scrotum")
        || l.contains("sos")
    {
        return Some("NPC Pelvis [Pelv]");
    }
    let is_l = l.contains(" l ") || l.starts_with("l ") || l.contains("_l_") || l.contains("[l");
    let is_r = l.contains(" r ") || l.starts_with("r ") || l.contains("_r_") || l.contains("[r");
    if l.contains("upperarm") || l.contains("bicep") || l.contains("shoulder") {
        return Some(if is_l {
            "NPC L UpperArm [LUar]"
        } else if is_r {
            "NPC R UpperArm [RUar]"
        } else {
            "NPC Spine2 [Spn2]"
        });
    }
    if l.contains("forearm") || l.contains("wrist") {
        return Some(if is_l {
            "NPC L Forearm [LLar]"
        } else if is_r {
            "NPC R Forearm [RLar]"
        } else {
            "NPC Spine2 [Spn2]"
        });
    }
    if l.contains("hand") || l.contains("finger") || l.contains("thumb") {
        return Some(if is_l {
            "NPC L Hand [LHnd]"
        } else if is_r {
            "NPC R Hand [RHnd]"
        } else {
            "NPC Spine2 [Spn2]"
        });
    }
    if l.contains("clavicle") || l.contains("pauldron") {
        return Some(if is_l {
            "NPC L Clavicle [LClv]"
        } else if is_r {
            "NPC R Clavicle [RClv]"
        } else {
            "NPC Spine2 [Spn2]"
        });
    }
    if l.contains("thigh") {
        return Some(if is_l {
            "NPC L Thigh [LThg]"
        } else if is_r {
            "NPC R Thigh [RThg]"
        } else {
            "NPC Pelvis [Pelv]"
        });
    }
    if l.contains("calf") || l.contains("knee") {
        return Some(if is_l {
            "NPC L Calf [LClf]"
        } else if is_r {
            "NPC R Calf [RClf]"
        } else {
            "NPC Pelvis [Pelv]"
        });
    }
    if l.contains("foot") || l.contains("toe") || l.contains("ankle") {
        return Some(if is_l {
            "NPC L Foot [Lft ]"
        } else if is_r {
            "NPC R Foot [Rft ]"
        } else {
            "NPC Pelvis [Pelv]"
        });
    }
    if l.contains("head")
        || l.contains("hair")
        || l.contains("mouth")
        || l.contains("cheek")
        || l.contains("lip")
        || l.contains("jaw")
        || l.contains("tongue")
        || l.contains("face")
        || l.contains("nose")
        || l.contains("eye")
        || l.contains("brow")
        || l.contains("chin")
        || l.contains("ear")
    {
        return Some("NPC Head [Head]");
    }
    if l.contains("neck") {
        return Some("NPC Neck [Neck]");
    }
    None
}

const CORE_FALLBACK_BONES: &[&str] = &[
    "NPC Pelvis [Pelv]",
    "NPC Spine [Spn0]",
    "NPC Spine1 [Spn1]",
    "NPC Spine2 [Spn2]",
    "NPC Neck [Neck]",
    "NPC Head [Head]",
    "NPC L UpperArm [LUar]",
    "NPC R UpperArm [RUar]",
    "NPC L Forearm [LLar]",
    "NPC R Forearm [RLar]",
    "NPC L Hand [LHnd]",
    "NPC R Hand [RHnd]",
    "NPC L Thigh [LThg]",
    "NPC R Thigh [RThg]",
    "NPC L Calf [LClf]",
    "NPC R Calf [RClf]",
    "NPC L Foot [Lft ]",
    "NPC R Foot [Rft ]",
];

/// Resolve a custom/virtual physics bone (not present in `skeleton.hkx`) to its anatomical parent:
/// 1. Head meshes attach unrecognized face/mouth/cheek physics bones directly to `NPC Head [Head]`.
/// 2. Recognized bone naming conventions (3BA, BHUNP, XPMSSE, Softbody `Soft_*`, facial bones).
/// 3. Nearest canonical skeleton bone in 3D bind-pose space using `NiSkinData`'s inverse-bind transform.
fn resolve_fallback_parent_bone(
    name: &str,
    is_head: bool,
    inv_bind: &MatTransform,
    bind_world: &HashMap<String, QsTransform>,
) -> &'static str {
    if is_head {
        let l = name.to_ascii_lowercase();
        if l.contains("neck") {
            return "NPC Neck [Neck]";
        }
        return "NPC Head [Head]";
    }
    if let Some(parent) = fallback_parent_bone_by_name(name) {
        return parent;
    }
    let b_pos = inv_bind.inverse_translation();
    if b_pos.x.is_finite() && b_pos.y.is_finite() && b_pos.z.is_finite() {
        let mut best: Option<(&'static str, f32)> = None;
        for &cand in CORE_FALLBACK_BONES {
            if let Some(qs) = bind_world.get(cand) {
                let d = b_pos.sub(qs.translation);
                let dist2 = d.x * d.x + d.y * d.y + d.z * d.z;
                if best.map(|(_, bd)| dist2 < bd).unwrap_or(true) {
                    best = Some((cand, dist2));
                }
            }
        }
        if let Some((cand, _)) = best {
            return cand;
        }
    }
    "NPC Pelvis [Pelv]"
}

/// Compute bind-pose world transforms for every bone in a Skeleton.
pub fn compute_bind_world_poses(skel: &Skeleton) -> HashMap<String, QsTransform> {
    let n = skel.bone_names.len();
    let mut world = vec![QsTransform::IDENTITY; n];
    for i in 0..n {
        let mut local = skel.reference_pose.get(i).copied().unwrap_or(QsTransform::IDENTITY);
        local.scale = Vec3::ONE;
        let parent = skel.parent_indices.get(i).copied().unwrap_or(-1);
        if parent >= 0 && (parent as usize) < i {
            world[i] = QsTransform::mul(world[parent as usize], local);
        } else {
            world[i] = local;
        }
    }
    let mut map = HashMap::with_capacity(n);
    for (i, name) in skel.bone_names.iter().enumerate() {
        map.insert(name.clone(), world[i]);
    }
    map
}

pub struct PosedMesh {
    pub positions: Vec<Vec3>,
    /// Populated only when the active theme needs surface normals (empty otherwise).
    pub normals: Vec<Vec3>,
    pub triangles: Arc<[[u32; 3]]>,
    pub actor_index: usize,
    /// True for AnimObject props & in-game furniture, false for character actors.
    pub is_prop: bool,
    /// True specifically for in-game OStim furniture (beds, chairs, walls, tables).
    pub is_furniture: bool,
    /// Optional per-triangle `BodyZone as u8` array (empty means every triangle uses `default_zone`).
    pub tri_zones: Arc<[u8]>,
    pub default_zone: BodyZone,
}

/// Skin a `SkinnedShape` onto an animated `PosedActor` using Linear Blend Skinning (LBS).
pub fn skin_shape(
    shape: &SkinnedShape,
    actor: &PosedActor,
    bind_world: &HashMap<String, QsTransform>,
    head_scale: Vec3,
    compute_normals: bool,
) -> PosedMesh {
    let nb = shape.bone_names.len().min(shape.bone_inv_binds.len());
    let mut anim_world: Vec<QsTransform> = Vec::with_capacity(nb);
    let mut inv_binds: Vec<MatTransform> = Vec::with_capacity(nb);

    let actor_scale = if actor.scale > 0.01 { actor.scale } else { 1.0 };

    for bi in 0..nb {
        let bname = &shape.bone_names[bi];
        if let (Some(&pos), Some(&rot)) = (actor.bones.get(bname), actor.bone_rots.get(bname)) {
            let bsc = actor.bone_scales.get(bname).copied().unwrap_or(1.0) * actor_scale;
            anim_world.push(QsTransform {
                translation: pos,
                rotation: rot,
                scale: Vec3::new(bsc, bsc, bsc),
            });
            inv_binds.push(shape.bone_inv_binds[bi]);
        } else {
            let parent = resolve_fallback_parent_bone(
                bname,
                shape.is_head,
                &shape.bone_inv_binds[bi],
                bind_world,
            );
            let a_pos = actor.bones.get(parent).copied().unwrap_or(Vec3::ZERO);
            let a_rot = actor.bone_rots.get(parent).copied().unwrap_or(Quat::IDENTITY);
            let bsc = actor.bone_scales.get(parent).copied().unwrap_or(1.0) * actor_scale;
            let b_qs = bind_world.get(parent).copied().unwrap_or(QsTransform::IDENTITY);
            anim_world.push(QsTransform {
                translation: a_pos,
                rotation: a_rot,
                scale: Vec3::new(bsc, bsc, bsc),
            });
            inv_binds.push(MatTransform::from_inv_qs(b_qs));
        }
    }

    let nv = shape.vertices.len();
    let mut positions = Vec::with_capacity(nv);
    for vi in 0..nv {
        let mut v = shape.vertices[vi];
        if shape.is_head {
            v = v.mul_comp(head_scale);
        }
        let mut acc = Vec3::ZERO;
        // Weights are sorted descending; break as soon as remaining weights are negligible
        for &(bi, w) in &shape.weights[vi] {
            if w <= 1e-6 {
                break;
            }
            if (bi as usize) >= nb {
                continue;
            }
            let b_local = inv_binds[bi as usize].transform_point(v);
            let aw = anim_world[bi as usize];
            let p_world = aw.translation.add(aw.rotation.rotate_vec3(b_local.mul_comp(aw.scale)));
            acc = acc.add(p_world.scale(w));
        }
        positions.push(acc);
    }

    let normals = if compute_normals {
        let mut nrms = vec![Vec3::ZERO; nv];
        for &[i0, i1, i2] in shape.triangles.iter() {
            let p0 = positions[i0 as usize];
            let p1 = positions[i1 as usize];
            let p2 = positions[i2 as usize];
            let fnrm = p1.sub(p0).cross(p2.sub(p0));
            nrms[i0 as usize] = nrms[i0 as usize].add(fnrm);
            nrms[i1 as usize] = nrms[i1 as usize].add(fnrm);
            nrms[i2 as usize] = nrms[i2 as usize].add(fnrm);
        }
        for n in &mut nrms {
            let len = n.len();
            *n = if len > 1e-8 { n.scale(1.0 / len) } else { Vec3::new(0.0, 0.0, 1.0) };
        }
        nrms
    } else {
        Vec::new()
    };

    PosedMesh {
        positions,
        normals,
        triangles: Arc::clone(&shape.triangles),
        actor_index: actor.actor_index,
        is_prop: false,
        is_furniture: false,
        tri_zones: Arc::clone(&shape.tri_zones),
        default_zone: shape.default_zone,
    }
}

/// Classify a Skyrim bone name into left/right chirality (`Some(true)` = Left, `Some(false)` = Right).
fn bone_side_is_left(lower: &str) -> Option<bool> {
    if lower.contains(" l ")
        || lower.starts_with("l ")
        || lower.contains("left")
        || lower.contains("[l")
        || lower.contains("_l_")
        || lower.ends_with("_l")
    {
        Some(true)
    } else if lower.contains(" r ")
        || lower.starts_with("r ")
        || lower.contains("right")
        || lower.contains("[r")
        || lower.contains("_r_")
        || lower.ends_with("_r")
    {
        Some(false)
    } else {
        None
    }
}

/// Map a Skyrim skeleton bone name to a coarse `BodyZone` for body mesh triangles.
fn classify_body_bone(bone_name: &str) -> BodyZone {
    let l = bone_name.to_ascii_lowercase();
    let side = bone_side_is_left(&l);
    if l.contains("forearm") || l.contains("hand") || l.contains("finger") || l.contains("wrist") {
        match side {
            Some(true) => return BodyZone::LeftForearm,
            Some(false) => return BodyZone::RightForearm,
            None => {}
        }
    }
    if l.contains("upperarm") {
        match side {
            Some(true) => return BodyZone::LeftUpperArm,
            Some(false) => return BodyZone::RightUpperArm,
            None => {}
        }
    }
    if l.contains("calf") || l.contains("foot") || l.contains("toe") || l.contains("ankle") {
        match side {
            Some(true) => return BodyZone::LeftCalf,
            Some(false) => return BodyZone::RightCalf,
            None => {}
        }
    }
    if l.contains("thigh") {
        match side {
            Some(true) => return BodyZone::LeftThigh,
            Some(false) => return BodyZone::RightThigh,
            None => {}
        }
    }
    BodyZone::Torso
}

/// Compute per-triangle `BodyZone` labels for a `SkinnedShape` once at NIF load time.
pub fn assign_body_zones(shape: &mut SkinnedShape, kind: BodyPartKind) {
    match kind {
        BodyPartKind::Head => {
            shape.default_zone = BodyZone::Head;
            shape.tri_zones = Arc::from([]);
        }
        BodyPartKind::Schlong => {
            shape.default_zone = BodyZone::Schlong;
            shape.tri_zones = Arc::from([]);
        }
        BodyPartKind::Prop => {
            shape.default_zone = BodyZone::Prop;
            shape.tri_zones = Arc::from([]);
        }
        BodyPartKind::Hand | BodyPartKind::Foot => {
            let (lz, rz) = if kind == BodyPartKind::Hand {
                (BodyZone::LeftHand, BodyZone::RightHand)
            } else {
                (BodyZone::LeftFoot, BodyZone::RightFoot)
            };
            let bone_side: Vec<Option<bool>> = shape
                .bone_names
                .iter()
                .map(|b| bone_side_is_left(&b.to_ascii_lowercase()))
                .collect();
            let mut zones = Vec::with_capacity(shape.triangles.len());
            for &[i0, i1, i2] in shape.triangles.iter() {
                let (mut wl, mut wr) = (0.0f32, 0.0f32);
                for vi in [i0 as usize, i1 as usize, i2 as usize] {
                    if let Some(ws) = shape.weights.get(vi) {
                        for &(bi, w) in ws {
                            if w <= 0.0 {
                                continue;
                            }
                            match bone_side.get(bi as usize).copied().flatten() {
                                Some(true) => wl += w,
                                Some(false) => wr += w,
                                None => {}
                            }
                        }
                    }
                }
                let z = if wl > wr {
                    lz
                } else if wr > wl {
                    rz
                } else {
                    // Fallback to bind-pose X side (+X is character-left in Skyrim NIF bind space)
                    let cx = shape.vertices[i0 as usize].x
                        + shape.vertices[i1 as usize].x
                        + shape.vertices[i2 as usize].x;
                    if cx >= 0.0 { lz } else { rz }
                };
                zones.push(z as u8);
            }
            shape.default_zone = lz;
            shape.tri_zones = Arc::from(zones);
        }
        BodyPartKind::Body => {
            let bone_zones: Vec<u8> = shape
                .bone_names
                .iter()
                .map(|b| classify_body_bone(b) as u8)
                .collect();
            let mut zones = Vec::with_capacity(shape.triangles.len());
            for &[i0, i1, i2] in shape.triangles.iter() {
                let mut acc = [0.0f32; 17];
                for vi in [i0 as usize, i1 as usize, i2 as usize] {
                    if let Some(ws) = shape.weights.get(vi) {
                        for &(bi, w) in ws {
                            if w <= 0.0 {
                                continue;
                            }
                            let z = bone_zones.get(bi as usize).copied().unwrap_or(0) as usize;
                            acc[z] += w;
                        }
                    }
                }
                let mut best_z = 0usize;
                let mut best_w = -1.0f32;
                for (z, &w) in acc.iter().enumerate() {
                    if w > best_w {
                        best_w = w;
                        best_z = z;
                    }
                }
                zones.push(best_z as u8);
            }
            shape.default_zone = BodyZone::Torso;
            shape.tri_zones = Arc::from(zones);
        }
    }
}

/// Resolve a Skyrim character asset NIF across:
/// 1. Optional custom override directory (`extra_override_dir/<filename>`)
/// 2. Direct loose `mods_root/<rel>` (if user pointed `mods_root` at Skyrim `Data/` or a mesh folder)
/// 3. Priority-ordered mod directories (MO2 VFS priority when available, else subdirectories of `mods_root`)
/// 4. Loose `skyrim_data_dir/<rel>`
/// 5. Vanilla `Skyrim - Meshes0.bsa` / `Skyrim - Meshes1.bsa`
fn resolve_character_nif_bytes(
    rel_candidates: &[&str],
    mods_root: &Path,
    priority_mod_dirs: &[PathBuf],
    extra_override_dir: Option<&Path>,
    skyrim_data_dir: Option<&Path>,
    bsas: &[BsaArchive],
) -> Option<Vec<u8>> {
    // 1. Optional bundled/user override meshes/<filename>
    if let Some(ovr_dir) = extra_override_dir {
        if ovr_dir.is_dir() {
            for rel in rel_candidates {
                if let Some(fname) = Path::new(rel).file_name() {
                    let p = ovr_dir.join(fname);
                    if p.is_file() {
                        if let Ok(bytes) = fs::read(&p) {
                            if !bytes.is_empty() {
                                return Some(bytes);
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Direct loose file under mods_root (e.g. Data/ or unpacked reference root)
    if !mods_root.as_os_str().is_empty() && mods_root.is_dir() {
        for rel in rel_candidates {
            let p = mods_root.join(rel);
            if p.is_file() {
                if let Ok(bytes) = fs::read(&p) {
                    if !bytes.is_empty() {
                        return Some(bytes);
                    }
                }
            }
        }
    }

    // 3. Scan priority-ordered mod folders (MO2 active load order or immediate mods_root subdirs)
    for mod_dir in priority_mod_dirs {
        for rel in rel_candidates {
            let p = mod_dir.join(rel);
            if p.is_file() {
                if let Ok(bytes) = fs::read(&p) {
                    if !bytes.is_empty() {
                        return Some(bytes);
                    }
                }
            }
        }
    }

    // 4. Loose file in Skyrim Data/
    if let Some(dd) = skyrim_data_dir {
        for rel in rel_candidates {
            let p = dd.join(rel);
            if p.is_file() {
                if let Ok(bytes) = fs::read(&p) {
                    if !bytes.is_empty() {
                        return Some(bytes);
                    }
                }
            }
        }
    }

    // 5. Fallback to Skyrim vanilla BSAs (works on every clean Skyrim SE install)
    for bsa in bsas {
        for rel in rel_candidates {
            if let Ok(Some(bytes)) = bsa.read_file(rel) {
                if !bytes.is_empty() {
                    return Some(bytes);
                }
            }
        }
    }

    None
}

/// Collect candidate mod subdirectories under `mods_root` when caller didn't supply MO2-ordered dirs.
fn fallback_mod_dirs(mods_root: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if mods_root.as_os_str().is_empty() || !mods_root.is_dir() {
        return dirs;
    }
    if let Ok(rd) = fs::read_dir(mods_root) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                dirs.push(p);
            }
        }
    }
    // Prefer popular modern body/head/genital mods first when no MO2 modlist ordering is available
    dirs.sort_by(|a, b| {
        let rank = |p: &Path| -> u8 {
            let n = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if n.contains("bodyslide") || n.contains("output") || n.contains("refit") {
                0
            } else if n.contains("3ba")
                || n.contains("bhunp")
                || n.contains("cbbe")
                || n.contains("himbo")
                || n.contains("the new gentleman")
                || n.contains("tng")
                || n.contains("expressive")
                || n.contains("high poly head")
            {
                1
            } else {
                2
            }
        };
        rank(a).cmp(&rank(b)).then_with(|| a.cmp(b))
    });
    dirs
}

/// Auto-detect a TNG / SOS / ERF male genital NIF across mod directories, `Data/`, or explicit path.
fn resolve_schlong_nif_bytes(
    explicit_path: Option<&Path>,
    mods_root: &Path,
    priority_mod_dirs: &[PathBuf],
    extra_override_dir: Option<&Path>,
    skyrim_data_dir: Option<&Path>,
) -> Option<Vec<u8>> {
    if let Some(sp) = explicit_path {
        if !sp.as_os_str().is_empty() && sp.is_file() {
            if let Ok(bytes) = fs::read(sp) {
                if !bytes.is_empty() {
                    return Some(bytes);
                }
            }
        }
    }

    const SCHLONG_CANDIDATES: &[&str] = &[
        // Modern The New Gentleman (TNG v3/v4+ & HIMBO output)
        r"meshes\actors\character\character assets\TNG\r_genitals_1.nif",
        r"meshes\actors\character\character assets\TNG\r2_genitals_1.nif",
        r"meshes\actors\character\character assets\TNG\c_genitals_1.nif",
        r"meshes\actors\character\character assets\TNG\m_genitals_1.nif",
        r"meshes\actors\character\character assets\TNG\m2_genitals_1.nif",
        // Legacy TNG / SOS / ERF paths
        r"meshes\TNG\Malegenitals\MaleGenitals_1.nif",
        r"meshes\TheNewGentleman\Malegenitals\MaleGenitals_1.nif",
        r"meshes\actors\character\character assets\TNG_Malegenitals_1.nif",
        r"meshes\ERF_SoS_Whanger\male_whanger_1.nif",
        r"meshes\actors\character\character assets\SOS\VectorPlexus Regular\Malegenitals_1.nif",
        r"meshes\actors\character\character assets\SOS\VectorPlexus Muscular\Malegenitals_1.nif",
        r"meshes\actors\character\character assets\SOS\Smurf Average\Malegenitals_1.nif",
        r"meshes\actors\character\character assets\SOS\Malegenitals_1.nif",
    ];

    resolve_character_nif_bytes(
        SCHLONG_CANDIDATES,
        mods_root,
        priority_mod_dirs,
        extra_override_dir,
        skyrim_data_dir,
        &[],
    )
}

/// Detect the open genital/schlong cutout boundary loop on a male body NIF (e.g. HIMBO/SOS/TNG)
/// and return a seamlessly welded, pole-free Ken-doll variant of the body mesh (`GroinVariant::OnlyWithoutSchlong`).
///
/// The cutout is filled with a symmetric, regular quad grid (Blender-style Grid Fill) shaped by
/// arc-length-matched vertical cubic Hermite curves + Coons boundary blending + volume-preserving
/// Taubin fairing, then welded directly onto the body's boundary vertex indices so vertex normals
/// blend continuously across the rim with zero crease, seam, or center pinch.
fn build_capped_male_body(body: &SkinnedShape) -> Option<SkinnedShape> {
    if body.vertices.len() < 100 || body.triangles.is_empty() {
        return None;
    }

    // 1. Weld UV-seam duplicates by quantized 0.01-unit position to find true topological holes
    let mut qmap: HashMap<(i32, i32, i32), usize> = HashMap::with_capacity(body.vertices.len());
    let mut q_pos: Vec<Vec3> = Vec::new();
    let mut q_rep: Vec<usize> = Vec::new(); // canonical original vertex index in `body`
    let mut v2q: Vec<usize> = Vec::with_capacity(body.vertices.len());
    for (vi, &p) in body.vertices.iter().enumerate() {
        let key = (
            (p.x * 100.0).round() as i32,
            (p.y * 100.0).round() as i32,
            (p.z * 100.0).round() as i32,
        );
        let qi = *qmap.entry(key).or_insert_with(|| {
            let idx = q_pos.len();
            q_pos.push(p);
            q_rep.push(vi);
            idx
        });
        v2q.push(qi);
    }

    // 2. Accumulate smooth outward normals on the welded mesh & count undirected edges
    let mut q_nrm = vec![Vec3::ZERO; q_pos.len()];
    let mut edge_cnt: HashMap<(usize, usize), u32> = HashMap::with_capacity(body.triangles.len() * 2);
    let mut dir_edges: Vec<(usize, usize)> = Vec::with_capacity(body.triangles.len() * 3);
    for &[a, b, c] in body.triangles.iter() {
        let (qa, qb, qc) = (v2q[a as usize], v2q[b as usize], v2q[c as usize]);
        if qa == qb || qb == qc || qc == qa {
            continue;
        }
        let fnrm = q_pos[qb].sub(q_pos[qa]).cross(q_pos[qc].sub(q_pos[qa]));
        q_nrm[qa] = q_nrm[qa].add(fnrm);
        q_nrm[qb] = q_nrm[qb].add(fnrm);
        q_nrm[qc] = q_nrm[qc].add(fnrm);
        for (u, v) in [(qa, qb), (qb, qc), (qc, qa)] {
            *edge_cnt.entry((u.min(v), u.max(v))).or_insert(0) += 1;
            dir_edges.push((u, v));
        }
    }
    for n in &mut q_nrm {
        let l = n.len();
        if l > 1e-8 {
            *n = n.scale(1.0 / l);
        }
    }

    // 3. Collect boundary adjacency (undirected edge count == 1) and trace closed loops
    let mut adj: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(u, v) in &dir_edges {
        if edge_cnt.get(&(u.min(v), u.max(v))).copied().unwrap_or(0) == 1 {
            adj.entry(u).or_default().push(v);
        }
    }
    if adj.is_empty() {
        return None;
    }

    let mut visited = vec![false; q_pos.len()];
    let mut best_loop: Option<Vec<usize>> = None;
    let mut best_score = f32::MAX;

    let mut starts: Vec<usize> = adj.keys().copied().collect();
    starts.sort_unstable();
    for start in starts {
        if visited[start] {
            continue;
        }
        let mut lp = Vec::new();
        let mut cur = start;
        while !visited[cur] {
            visited[cur] = true;
            lp.push(cur);
            let next = adj
                .get(&cur)
                .and_then(|ns| ns.iter().copied().find(|&w| !visited[w]));
            match next {
                Some(w) => cur = w,
                None => break,
            }
        }
        if lp.len() < 6 {
            continue;
        }
        let closed = adj
            .get(lp.last().unwrap())
            .map(|ns| ns.contains(&start))
            .unwrap_or(false);
        if !closed {
            continue;
        }

        let inv_m = 1.0 / (lp.len() as f32);
        let mut sum = Vec3::ZERO;
        let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
        let (mut min_z, mut max_z) = (f32::MAX, f32::MIN);
        for &qi in &lp {
            let p = q_pos[qi];
            sum = sum.add(p);
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
            min_z = min_z.min(p.z);
            max_z = max_z.max(p.z);
        }
        let c = sum.scale(inv_m);
        let width_x = max_x - min_x;
        // Uniquely isolate the midline groin opening (below neck Z~112, above ankles Z~11, not wrists |X|~27)
        if c.x.abs() < 3.5 && min_z > 40.0 && max_z < 85.0 && c.y > -1.0 && width_x < 18.0 {
            let score = c.x.abs() + (c.z - 64.5).abs() * 0.25;
            if score < best_score {
                best_score = score;
                best_loop = Some(lp);
            }
        }
    }

    let mut lp = best_loop?;
    let m = lp.len();
    let inv_m = 1.0 / (m as f32);

    // 4. Canonicalize loop order: lp[0] = bottom midline perineum, lp[1] toward +X (right), lp[m/2] = top pubis
    let mut bot_pos = 0usize;
    let mut bot_metric = f32::MAX;
    for (idx, &qi) in lp.iter().enumerate() {
        let p = q_pos[qi];
        let metric = p.z + 0.35 * p.y + 0.25 * p.x.abs();
        if metric < bot_metric {
            bot_metric = metric;
            bot_pos = idx;
        }
    }
    lp.rotate_left(bot_pos);
    if q_pos[lp[1]].x < q_pos[lp[m - 1]].x {
        lp[1..].reverse();
    }

    // Smooth each rim vertex normal with its exterior 1-ring body neighbors to neutralize any recessed socket lip
    let rim_q_set: HashSet<usize> = lp.iter().copied().collect();
    let mut ext_nrm_sum: HashMap<usize, Vec3> = HashMap::new();
    for &[a, b, c] in body.triangles.iter() {
        let qs = [v2q[a as usize], v2q[b as usize], v2q[c as usize]];
        for &q in &qs {
            if rim_q_set.contains(&q) {
                for &other in &qs {
                    if !rim_q_set.contains(&other) {
                        let e = ext_nrm_sum.entry(q).or_insert(Vec3::ZERO);
                        *e = e.add(q_nrm[other]);
                    }
                }
            }
        }
    }
    let mut rim_nrm: HashMap<usize, Vec3> = HashMap::with_capacity(m);
    let mut n_avg = Vec3::ZERO;
    for &qi in &lp {
        let base = q_nrm[qi];
        let smooth = if let Some(&ext) = ext_nrm_sum.get(&qi) {
            let el = ext.len();
            if el > 1e-6 {
                base.scale(0.5).add(ext.scale(0.5 / el)).normalize()
            } else {
                base
            }
        } else {
            base
        };
        rim_nrm.insert(qi, smooth);
        n_avg = n_avg.add(smooth);
    }
    n_avg = if n_avg.len() > 1e-6 {
        n_avg.normalize()
    } else {
        Vec3::new(0.0, 0.85, -0.52).normalize()
    };

    // Helper: blend up to 4 weighted bone-weight arrays into top-4 normalized skin weights
    let blend_multi_weights = |sources: &[(&[(u16, f32); 4], f32)]| -> [(u16, f32); 4] {
        let mut combined: HashMap<u16, f32> = HashMap::new();
        for &(src, factor) in sources {
            if factor <= 1e-6 {
                continue;
            }
            for &(bi, w) in src {
                if w > 1e-6 {
                    *combined.entry(bi).or_insert(0.0) += w * factor;
                }
            }
        }
        let mut pairs: Vec<(u16, f32)> = combined.into_iter().collect();
        pairs.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let mut out = [(0u16, 0.0f32); 4];
        let mut s = 0.0f32;
        for k in 0..pairs.len().min(4) {
            out[k] = pairs[k];
            s += pairs[k].1;
        }
        if s > 1e-6 {
            for k in 0..4 {
                out[k].1 /= s;
            }
        } else {
            out[0] = (0, 1.0);
        }
        out
    };

    // 5. Clone male body and weld UV-split rim indices onto their canonical representative so normals flow seamlessly
    let mut vertices = body.vertices.clone();
    let mut weights = body.weights.clone();
    let mut triangles: Vec<[u32; 3]> = body
        .triangles
        .iter()
        .map(|&[a, b, c]| {
            let ra = if rim_q_set.contains(&v2q[a as usize]) {
                q_rep[v2q[a as usize]] as u32
            } else {
                a
            };
            let rb = if rim_q_set.contains(&v2q[b as usize]) {
                q_rep[v2q[b as usize]] as u32
            } else {
                b
            };
            let rc = if rim_q_set.contains(&v2q[c as usize]) {
                q_rep[v2q[c as usize]] as u32
            } else {
                c
            };
            [ra, rb, rc]
        })
        .collect();

    let mut cap_tris: Vec<[u32; 3]> = Vec::new();

    if m >= 8 && m % 2 == 0 {
        // 6A. Pole-free regular quad grid fill (e.g. 4x6 grid on HIMBO's 20-vertex symmetric cutout)
        let half = m / 2;
        let nx = ((m / 5).max(2) / 2 * 2).min(half.saturating_sub(2)).max(2);
        let ny = half - nx;
        let hx = nx / 2;

        let bot_q = |i: usize| -> usize { lp[(m + i - hx) % m] };
        let top_q = |i: usize| -> usize { lp[(half + hx - i) % m] };
        let right_q = |j: usize| -> usize { lp[(hx + j) % m] };
        let left_q = |j: usize| -> usize { lp[(m - hx - j) % m] };

        // Vertical arc-matched cubic Hermite loft between bottom perineum & top pubis
        let mut sv = vec![vec![Vec3::ZERO; ny + 1]; nx + 1];
        for i in 0..=nx {
            let qb = bot_q(i);
            let qt = top_q(i);
            let p0 = q_pos[qb];
            let p1 = q_pos[qt];
            let n0 = rim_nrm[&qb];
            let n1 = rim_nrm[&qt];
            let chord = p1.sub(p0);
            let clen = chord.len();
            let cdir = if clen > 1e-6 {
                chord.scale(1.0 / clen)
            } else {
                Vec3::new(0.0, 0.0, 1.0)
            };

            let t0_raw = chord.sub(n0.scale(chord.dot(n0)));
            let t1_raw = chord.sub(n1.scale(chord.dot(n1)));
            let mut t0_dir = if t0_raw.len() > 1e-5 { t0_raw.normalize() } else { cdir };
            let mut t1_dir = if t1_raw.len() > 1e-5 { t1_raw.normalize() } else { cdir };
            if t0_dir.dot(cdir) < 0.15 {
                t0_dir = cdir;
            }
            if t1_dir.dot(cdir) < 0.15 {
                t1_dir = cdir;
            }

            // Exact circular-arc Hermite tangent factor: |T|/|D| = 1 / cos²(theta/4)
            let cos_a = t0_dir.dot(t1_dir).clamp(-0.9, 0.9999);
            let theta = cos_a.acos();
            let cq = (theta * 0.25).cos().max(0.5);
            let is_convex = t0_dir.sub(t1_dir).dot(n_avg) > 0.0;
            let tan_scale = if is_convex {
                (1.0 / (cq * cq)).clamp(1.0, 1.22)
            } else {
                0.0
            };

            let t0 = t0_dir.scale(clen * tan_scale);
            let t1 = t1_dir.scale(clen * tan_scale);

            for j in 0..=ny {
                let v = (j as f32) / (ny as f32);
                sv[i][j] = if tan_scale > 0.0 {
                    let v2 = v * v;
                    let v3 = v2 * v;
                    let h00 = 2.0 * v3 - 3.0 * v2 + 1.0;
                    let h10 = v3 - 2.0 * v2 + v;
                    let h01 = -2.0 * v3 + 3.0 * v2;
                    let h11 = v3 - v2;
                    p0.scale(h00)
                        .add(t0.scale(h10))
                        .add(p1.scale(h01))
                        .add(t1.scale(h11))
                } else {
                    p0.scale(1.0 - v).add(p1.scale(v))
                };
            }
        }

        // Coons boundary blending so all 4 rim edges match bit-for-bit
        let mut grid_pos = vec![vec![Vec3::ZERO; ny + 1]; nx + 1];
        for i in 0..=nx {
            let u = (i as f32) / (nx as f32);
            for j in 0..=ny {
                let dl = q_pos[left_q(j)].sub(sv[0][j]);
                let dr = q_pos[right_q(j)].sub(sv[nx][j]);
                grid_pos[i][j] = sv[i][j].add(dl.scale(1.0 - u)).add(dr.scale(u));
            }
        }
        // Pin exact rim vertices on all 4 boundaries
        for i in 0..=nx {
            grid_pos[i][0] = q_pos[bot_q(i)];
            grid_pos[i][ny] = q_pos[top_q(i)];
        }
        for j in 0..=ny {
            grid_pos[0][j] = q_pos[left_q(j)];
            grid_pos[nx][j] = q_pos[right_q(j)];
        }

        // Volume-preserving Taubin smoothing on interior grid vertices (boundary strictly fixed)
        let mut next_pos = grid_pos.clone();
        for _ in 0..6 {
            for &s in &[0.40f32, -0.41f32] {
                for i in 1..nx {
                    for j in 1..ny {
                        let avg = grid_pos[i - 1][j]
                            .add(grid_pos[i + 1][j])
                            .add(grid_pos[i][j - 1])
                            .add(grid_pos[i][j + 1])
                            .scale(0.25);
                        next_pos[i][j] = grid_pos[i][j].add(avg.sub(grid_pos[i][j]).scale(s));
                    }
                }
                for i in 1..nx {
                    for j in 1..ny {
                        grid_pos[i][j] = next_pos[i][j];
                    }
                }
            }
        }

        // Allocate vertex indices: reuse exact canonical rim indices on boundary, append interior grid vertices
        let mut grid_vid = vec![vec![0u32; ny + 1]; nx + 1];
        for i in 0..=nx {
            grid_vid[i][0] = q_rep[bot_q(i)] as u32;
            grid_vid[i][ny] = q_rep[top_q(i)] as u32;
        }
        for j in 0..=ny {
            grid_vid[0][j] = q_rep[left_q(j)] as u32;
            grid_vid[nx][j] = q_rep[right_q(j)] as u32;
        }
        for i in 1..nx {
            let u = (i as f32) / (nx as f32);
            for j in 1..ny {
                let v = (j as f32) / (ny as f32);
                let vid = vertices.len() as u32;
                vertices.push(grid_pos[i][j]);
                // Inverse-distance boundary-harmonic skinning weights from all 4 edges
                let wb = 1.0 / v.max(1e-3);
                let wt = 1.0 / (1.0 - v).max(1e-3);
                let wl = 1.0 / u.max(1e-3);
                let wr = 1.0 / (1.0 - u).max(1e-3);
                weights.push(blend_multi_weights(&[
                    (&body.weights[q_rep[bot_q(i)]], wb),
                    (&body.weights[q_rep[top_q(i)]], wt),
                    (&body.weights[q_rep[left_q(j)]], wl),
                    (&body.weights[q_rep[right_q(j)]], wr),
                ]));
                grid_vid[i][j] = vid;
            }
        }

        // Mirror-symmetric quad triangulation across midline X = 0
        cap_tris.reserve(nx * ny * 2);
        for i in 0..nx {
            for j in 0..ny {
                let v00 = grid_vid[i][j];
                let v10 = grid_vid[i + 1][j];
                let v01 = grid_vid[i][j + 1];
                let v11 = grid_vid[i + 1][j + 1];
                if i < hx {
                    cap_tris.push([v00, v10, v11]);
                    cap_tris.push([v00, v11, v01]);
                } else {
                    cap_tris.push([v00, v10, v01]);
                    cap_tris.push([v10, v11, v01]);
                }
            }
        }
    } else {
        // 6B. Fallback for odd-vertex-count loops: welded 2-ring smooth dome sharing rim indices
        let mut centroid = Vec3::ZERO;
        for &qi in &lp {
            centroid = centroid.add(q_pos[qi]);
        }
        centroid = centroid.scale(inv_m);
        let avg_rad: f32 = lp.iter().map(|&qi| q_pos[qi].sub(centroid).len()).sum::<f32>() * inv_m;
        let apex = centroid.add(n_avg.scale(avg_rad * 0.35));
        let avg_sources: Vec<(&[(u16, f32); 4], f32)> = lp
            .iter()
            .map(|&qi| (&body.weights[q_rep[qi]], inv_m))
            .collect();
        let center_w = blend_multi_weights(&avg_sources);

        let ring0: Vec<u32> = lp.iter().map(|&qi| q_rep[qi] as u32).collect();
        let mut ring1 = Vec::with_capacity(m);
        for &qi in &lp {
            let p0 = q_pos[qi];
            let p1 = p0.scale(0.5).add(apex.scale(0.5)).add(n_avg.scale(avg_rad * 0.12));
            let vid = vertices.len() as u32;
            vertices.push(p1);
            weights.push(blend_multi_weights(&[(&body.weights[q_rep[qi]], 0.5), (&center_w, 0.5)]));
            ring1.push(vid);
        }
        let center_vid = vertices.len() as u32;
        vertices.push(apex);
        weights.push(center_w);

        for i in 0..m {
            let j = (i + 1) % m;
            cap_tris.push([ring0[j], ring0[i], ring1[i]]);
            cap_tris.push([ring0[j], ring1[i], ring1[j]]);
            cap_tris.push([ring1[j], ring1[i], center_vid]);
        }
    }

    // 7. Guarantee outward winding of new cap triangles matches surrounding pelvic normals
    let mut cap_nrm_sum = Vec3::ZERO;
    for &[a, b, c] in &cap_tris {
        let fnrm = vertices[b as usize]
            .sub(vertices[a as usize])
            .cross(vertices[c as usize].sub(vertices[a as usize]));
        cap_nrm_sum = cap_nrm_sum.add(fnrm);
    }
    if cap_nrm_sum.dot(n_avg) < 0.0 {
        for tri in &mut cap_tris {
            tri.swap(1, 2);
        }
    }
    triangles.extend(cap_tris);

    Some(SkinnedShape {
        vertices,
        triangles: Arc::from(triangles),
        bone_names: body.bone_names.clone(),
        bone_inv_binds: body.bone_inv_binds.clone(),
        weights,
        is_head: false,
        is_schlong: false,
        groin_variant: GroinVariant::OnlyWithoutSchlong,
        tri_zones: Arc::from([]),
        default_zone: BodyZone::Torso,
    })
}

/// Load Skyrim SE female & male body, hand, foot, head, and optional schlong NIFs portably
/// from MO2/Vortex mod folders, loose Skyrim `Data/`, or vanilla `Skyrim - Meshes0.bsa`.
pub fn load_default_character_meshes_with_context(
    mods_root: &Path,
    skyrim_data_dir: Option<&Path>,
    priority_mod_dirs: &[PathBuf],
    extra_override_dir: Option<&Path>,
    schlong_nif: Option<&Path>,
    include_schlong: bool,
) -> Result<(CharacterMeshSet, CharacterMeshSet)> {
    load_default_character_meshes_with_body_overrides(
        mods_root,
        skyrim_data_dir,
        priority_mod_dirs,
        extra_override_dir,
        None,
        None,
        schlong_nif,
        include_schlong,
    )
}

/// Resolve an optional explicit body NIF override (either a `.nif` file or a mod/preset directory),
/// returning `(body_bytes, sibling_assets_dir)` when found.
fn resolve_explicit_body_override(
    override_path: Option<&Path>,
    rel_candidates: &[&str],
) -> Option<(Vec<u8>, Option<PathBuf>)> {
    let p = override_path.filter(|p| !p.as_os_str().is_empty())?;
    if p.is_file() {
        let bytes = fs::read(p).ok().filter(|b| !b.is_empty())?;
        return Some((bytes, p.parent().map(|d| d.to_path_buf())));
    }
    if p.is_dir() {
        for rel in rel_candidates {
            let full = p.join(rel);
            if full.is_file() {
                if let Ok(bytes) = fs::read(&full) {
                    if !bytes.is_empty() {
                        return Some((bytes, full.parent().map(|d| d.to_path_buf())));
                    }
                }
            }
            if let Some(fname) = Path::new(rel).file_name() {
                let direct = p.join(fname);
                if direct.is_file() {
                    if let Ok(bytes) = fs::read(&direct) {
                        if !bytes.is_empty() {
                            return Some((bytes, Some(p.to_path_buf())));
                        }
                    }
                }
            }
        }
    }
    None
}

/// Load Skyrim SE female & male character meshes with optional explicit female/male body preset
/// NIF overrides (e.g. a specific 3BA/BHUNP or HIMBO BodySlide output `.nif` or mod folder).
/// When an explicit body preset is selected, matching sibling hands/feet in the same folder are
/// automatically preferred so wrist/ankle seams match seamlessly.
#[allow(clippy::too_many_arguments)]
pub fn load_default_character_meshes_with_body_overrides(
    mods_root: &Path,
    skyrim_data_dir: Option<&Path>,
    priority_mod_dirs: &[PathBuf],
    extra_override_dir: Option<&Path>,
    female_body_nif: Option<&Path>,
    male_body_nif: Option<&Path>,
    schlong_nif: Option<&Path>,
    include_schlong: bool,
) -> Result<(CharacterMeshSet, CharacterMeshSet)> {
    let owned_fallback;
    let mod_dirs: &[PathBuf] = if !priority_mod_dirs.is_empty() {
        priority_mod_dirs
    } else {
        owned_fallback = fallback_mod_dirs(mods_root);
        &owned_fallback
    };

    let resolved_data_dir = skyrim_data_dir
        .filter(|d| !d.as_os_str().is_empty() && d.is_dir())
        .map(|d| d.to_path_buf())
        .or_else(|| autodetect_skyrim_data_dir(mods_root));

    let mut bsas = Vec::new();
    if let Some(ref dd) = resolved_data_dir {
        for bsa_name in ["Skyrim - Meshes0.bsa", "Skyrim - Meshes1.bsa"] {
            let p = dd.join(bsa_name);
            if p.is_file() {
                if let Ok(arc) = BsaArchive::open(&p) {
                    bsas.push(arc);
                }
            }
        }
    }

    let need_with_ovr = |label: &str, cands: &[&str], preferred_dir: Option<&Path>| -> Result<Vec<u8>> {
        if let Some(pref) = preferred_dir {
            if let Some(bytes) = resolve_character_nif_bytes(cands, Path::new(""), &[], Some(pref), None, &[]) {
                return Ok(bytes);
            }
        }
        resolve_character_nif_bytes(
            cands,
            mods_root,
            mod_dirs,
            extra_override_dir,
            resolved_data_dir.as_deref(),
            &bsas,
        )
        .ok_or_else(|| {
            anyhow!(
                "Could not locate {} in Mods Folder ({}), Skyrim Data ({:?}), or Skyrim - Meshes0.bsa. Open Settings to configure your Mods Folder or Skyrim Data directory.",
                label,
                mods_root.display(),
                resolved_data_dir
            )
        })
    };

    const F_BODY_CANDS: &[&str] = &[
        r"meshes\actors\character\character assets\femalebody_1.nif",
        r"meshes\actors\character\character assets\femalebody_0.nif",
    ];
    let (female_body, f_sibling_dir) =
        if let Some((bytes, sib)) = resolve_explicit_body_override(female_body_nif, F_BODY_CANDS) {
            (bytes, sib)
        } else {
            (need_with_ovr("femalebody NIF", F_BODY_CANDS, None)?, None)
        };
    let female_hands = need_with_ovr(
        "femalehands NIF",
        &[
            r"meshes\actors\character\character assets\femalehands_1.nif",
            r"meshes\actors\character\character assets\femalehands_0.nif",
        ],
        f_sibling_dir.as_deref(),
    )?;
    let female_feet = need_with_ovr(
        "femalefeet NIF",
        &[
            r"meshes\actors\character\character assets\femalefeet_1.nif",
            r"meshes\actors\character\character assets\femalefeet_0.nif",
        ],
        f_sibling_dir.as_deref(),
    )?;
    let female_head = need_with_ovr(
        "femalehead NIF",
        &[
            r"meshes\actors\character\character assets\femalehead.nif",
            r"meshes\KL\High Poly Head\femalehead.nif",
        ],
        None,
    )?;

    const M_BODY_CANDS: &[&str] = &[
        r"meshes\actors\character\character assets\malebody_1.nif",
        r"meshes\actors\character\character assets\malebody_0.nif",
    ];
    let (male_body, m_sibling_dir) =
        if let Some((bytes, sib)) = resolve_explicit_body_override(male_body_nif, M_BODY_CANDS) {
            (bytes, sib)
        } else {
            (need_with_ovr("malebody NIF", M_BODY_CANDS, None)?, None)
        };
    let male_hands = need_with_ovr(
        "malehands NIF",
        &[
            r"meshes\actors\character\character assets\malehands_1.nif",
            r"meshes\actors\character\character assets\malehands_0.nif",
        ],
        m_sibling_dir.as_deref(),
    )?;
    let male_feet = need_with_ovr(
        "malefeet NIF",
        &[
            r"meshes\actors\character\character assets\malefeet_1.nif",
            r"meshes\actors\character\character assets\malefeet_0.nif",
        ],
        m_sibling_dir.as_deref(),
    )?;
    let male_head = resolve_character_nif_bytes(
        &[
            r"meshes\actors\character\character assets\malehead.nif",
            r"meshes\KL\High Poly Head\malehead.nif",
        ],
        mods_root,
        mod_dirs,
        extra_override_dir,
        resolved_data_dir.as_deref(),
        &bsas,
    )
    .unwrap_or_else(|| female_head.clone());

    let male_schlong = if include_schlong {
        resolve_schlong_nif_bytes(
            schlong_nif,
            mods_root,
            mod_dirs,
            extra_override_dir,
            resolved_data_dir.as_deref(),
        )
    } else {
        None
    };

    build_character_meshes_from_bytes(&CharacterMeshBytes {
        female_body: &female_body,
        female_hands: &female_hands,
        female_feet: &female_feet,
        female_head: &female_head,
        male_body: &male_body,
        male_hands: &male_hands,
        male_feet: &male_feet,
        male_head: &male_head,
        male_schlong: male_schlong.as_deref(),
    })
}

/// Convenience wrapper for loading default Skyrim SE character meshes without explicit MO2 ordering.
pub fn load_default_character_meshes(
    mods_root: &Path,
    schlong_nif: Option<&Path>,
    include_schlong: bool,
) -> Result<(CharacterMeshSet, CharacterMeshSet)> {
    load_default_character_meshes_with_context(
        mods_root,
        None,
        &[],
        None,
        schlong_nif,
        include_schlong,
    )
}

/// Raw Skyrim SE NIF byte buffers for constructing `CharacterMeshSet`s directly from
/// Skyrim's virtual `Data/` filesystem or `BSResource` (loose files + BSAs).
pub struct CharacterMeshBytes<'a> {
    pub female_body: &'a [u8],
    pub female_hands: &'a [u8],
    pub female_feet: &'a [u8],
    pub female_head: &'a [u8],
    pub male_body: &'a [u8],
    pub male_hands: &'a [u8],
    pub male_feet: &'a [u8],
    pub male_head: &'a [u8],
    pub male_schlong: Option<&'a [u8]>,
}

/// Build female and male `CharacterMeshSet`s from in-memory NIF byte slices (used by the SKSE runtime plugin).
pub fn build_character_meshes_from_bytes(
    meshes: &CharacterMeshBytes<'_>,
) -> Result<(CharacterMeshSet, CharacterMeshSet)> {
    let skip = ["vagina", "anus", "clit", "rectum", "fakeoverlay"];

    let mut f_shapes = Vec::new();
    for (bytes, label, is_head, kind) in [
        (meshes.female_body, "femalebody_1.nif", false, BodyPartKind::Body),
        (meshes.female_hands, "femalehands_1.nif", false, BodyPartKind::Hand),
        (meshes.female_feet, "femalefeet_1.nif", false, BodyPartKind::Foot),
        (meshes.female_head, "femalehead.nif", true, BodyPartKind::Head),
    ] {
        let mut loaded = load_nif_shapes_bytes(bytes, label, &skip, is_head)?;
        for sh in &mut loaded {
            assign_body_zones(sh, kind);
        }
        f_shapes.extend(loaded);
    }

    let mut m_shapes = Vec::new();
    {
        let loaded_body = load_nif_shapes_bytes(meshes.male_body, "malebody_1.nif", &skip, false)?;
        for mut sh in loaded_body {
            if let Some(mut capped) = build_capped_male_body(&sh) {
                sh.groin_variant = GroinVariant::OnlyWithSchlong;
                assign_body_zones(&mut sh, BodyPartKind::Body);
                assign_body_zones(&mut capped, BodyPartKind::Body);
                m_shapes.push(sh);
                m_shapes.push(capped);
            } else {
                assign_body_zones(&mut sh, BodyPartKind::Body);
                m_shapes.push(sh);
            }
        }
    }
    for (bytes, label, is_head, kind) in [
        (meshes.male_hands, "malehands_1.nif", false, BodyPartKind::Hand),
        (meshes.male_feet, "malefeet_1.nif", false, BodyPartKind::Foot),
        (meshes.male_head, "malehead.nif", true, BodyPartKind::Head),
    ] {
        let mut loaded = load_nif_shapes_bytes(bytes, label, &skip, is_head)?;
        for sh in &mut loaded {
            assign_body_zones(sh, kind);
        }
        m_shapes.extend(loaded);
    }

    if let Some(s_bytes) = meshes.male_schlong {
        if !s_bytes.is_empty() {
            if let Ok(mut s_shapes) = load_nif_shapes_bytes(
                s_bytes,
                "male_schlong.nif",
                &["collision", "collider", "proxy"],
                false,
            ) {
                if s_shapes.len() > 1 {
                    let max_v = s_shapes.iter().map(|s| s.vertices.len()).max().unwrap_or(0);
                    s_shapes.retain(|s| s.vertices.len() * 3 >= max_v);
                }
                for s in &mut s_shapes {
                    s.is_schlong = true;
                    assign_body_zones(s, BodyPartKind::Schlong);
                }
                m_shapes.extend(s_shapes);
            }
        }
    }

    Ok((
        CharacterMeshSet { shapes: f_shapes },
        CharacterMeshSet { shapes: m_shapes },
    ))
}

#[inline]
fn r_u8(b: &[u8], pos: &mut usize) -> Result<u8> {
    let v = *b.get(*pos).ok_or_else(|| anyhow!("NIF EOF u8 at {}", *pos))?;
    *pos += 1;
    Ok(v)
}
#[inline]
fn r_u16(b: &[u8], pos: &mut usize) -> Result<u16> {
    let s: [u8; 2] = b.get(*pos..*pos + 2).ok_or_else(|| anyhow!("NIF EOF u16 at {}", *pos))?.try_into()?;
    *pos += 2;
    Ok(u16::from_le_bytes(s))
}
#[inline]
fn r_i32(b: &[u8], pos: &mut usize) -> Result<i32> {
    let s: [u8; 4] = b.get(*pos..*pos + 4).ok_or_else(|| anyhow!("NIF EOF i32 at {}", *pos))?.try_into()?;
    *pos += 4;
    Ok(i32::from_le_bytes(s))
}
#[inline]
fn r_u32(b: &[u8], pos: &mut usize) -> Result<u32> {
    let s: [u8; 4] = b.get(*pos..*pos + 4).ok_or_else(|| anyhow!("NIF EOF u32 at {}", *pos))?.try_into()?;
    *pos += 4;
    Ok(u32::from_le_bytes(s))
}
#[inline]
fn r_u64(b: &[u8], pos: &mut usize) -> Result<u64> {
    let s: [u8; 8] = b.get(*pos..*pos + 8).ok_or_else(|| anyhow!("NIF EOF u64 at {}", *pos))?.try_into()?;
    *pos += 8;
    Ok(u64::from_le_bytes(s))
}
#[inline]
fn r_f32(b: &[u8], pos: &mut usize) -> Result<f32> {
    let s: [u8; 4] = b.get(*pos..*pos + 4).ok_or_else(|| anyhow!("NIF EOF f32 at {}", *pos))?.try_into()?;
    *pos += 4;
    Ok(f32::from_le_bytes(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_shape_scales_uniformly_with_actor_scale() {
        use crate::pose::Sex;

        // Two-bone chain (Pelvis -> Thigh) + one unknown custom fallback bone (Soft_L401)
        let mut bind_world = HashMap::new();
        bind_world.insert(
            "NPC Pelvis [Pelv]".to_string(),
            QsTransform {
                translation: Vec3::new(0.0, 0.0, 68.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        bind_world.insert(
            "NPC Spine2 [Spn2]".to_string(),
            QsTransform {
                translation: Vec3::new(0.0, -5.0, 91.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        bind_world.insert(
            "NPC L Thigh [LThg]".to_string(),
            QsTransform {
                translation: Vec3::new(-8.0, 0.0, 64.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let shape = SkinnedShape {
            vertices: vec![
                Vec3::new(-8.0, 0.0, 44.0),  // knee vertex on L Thigh (20 units below hip)
                Vec3::new(-8.0, 6.0, 95.0),  // breast vertex on Soft_L401
            ],
            triangles: Arc::from([[0, 1, 0]]),
            bone_names: vec![
                "NPC L Thigh [LThg]".to_string(),
                "Soft_L401".to_string(),
            ],
            bone_inv_binds: vec![
                MatTransform::from_inv_qs(bind_world["NPC L Thigh [LThg]"]),
                MatTransform::from_inv_qs(QsTransform {
                    translation: Vec3::new(-8.0, 6.0, 95.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                }),
            ],
            weights: vec![
                [(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)],
                [(1, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)],
            ],
            is_head: false,
            is_schlong: false,
            groin_variant: GroinVariant::Always,
            tri_zones: Arc::from([]),
            default_zone: BodyZone::Torso,
        };

        let make_actor = |sc: f32| {
            let mut bones = HashMap::new();
            let mut bone_rots = HashMap::new();
            for (k, qs) in &bind_world {
                bones.insert(k.clone(), qs.translation.scale(sc));
                bone_rots.insert(k.clone(), qs.rotation);
            }
            PosedActor {
                actor_index: 0,
                sex: Sex::Female,
                scale: sc,
                origin_pos: Vec3::ZERO,
                origin_rot: Quat::IDENTITY,
                bones,
                bone_rots,
                bone_scales: HashMap::new(),
            }
        };

        let m1 = skin_shape(&shape, &make_actor(1.0), &bind_world, Vec3::ONE, false);
        for sc in [0.65f32, 1.35f32] {
            let ms = skin_shape(&shape, &make_actor(sc), &bind_world, Vec3::ONE, false);
            for (p1, ps) in m1.positions.iter().zip(ms.positions.iter()) {
                let expected = p1.scale(sc);
                let err = ps.sub(expected).len();
                assert!(
                    err < 1e-3,
                    "expected uniform scale {} ({:?}), got {:?} (err={})",
                    sc,
                    expected,
                    ps,
                    err
                );
            }
        }
    }

    #[test]
    fn softbody_and_unknown_bones_resolve_to_proper_parents() {
        let mut bind_world = HashMap::new();
        bind_world.insert(
            "NPC Pelvis [Pelv]".to_string(),
            QsTransform {
                translation: Vec3::new(0.0, 0.0, 68.9),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        bind_world.insert(
            "NPC Spine2 [Spn2]".to_string(),
            QsTransform {
                translation: Vec3::new(0.0, -5.9, 91.2),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        bind_world.insert(
            "NPC Head [Head]".to_string(),
            QsTransform {
                translation: Vec3::new(0.0, -1.5, 120.3),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        bind_world.insert(
            "NPC L Calf [LClf]".to_string(),
            QsTransform {
                translation: Vec3::new(-9.0, -1.0, 32.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let inv_dummy = MatTransform::default();
        assert_eq!(
            resolve_fallback_parent_bone("Soft_L401", false, &inv_dummy, &bind_world),
            "NPC Spine2 [Spn2]"
        );
        assert_eq!(
            resolve_fallback_parent_bone("MouthL", true, &inv_dummy, &bind_world),
            "NPC Head [Head]"
        );
        assert_eq!(
            resolve_fallback_parent_bone("ArbitraryFacePhys01", true, &inv_dummy, &bind_world),
            "NPC Head [Head]"
        );

        // Arbitrary unknown bone near Left Calf resolves geometrically to NPC L Calf [LClf]
        let inv_near_calf = MatTransform::from_inv_qs(QsTransform {
            translation: Vec3::new(-10.0, 2.0, 31.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        });
        assert_eq!(
            resolve_fallback_parent_bone("PhysProxy_99", false, &inv_near_calf, &bind_world),
            "NPC L Calf [LClf]"
        );
    }

    #[test]
    fn malformed_nif_bytes_return_err_without_panicking() {
        assert!(load_nif_shapes_bytes(b"", "empty", &[], false).is_err());
        assert!(load_nif_shapes_bytes(
            b"Gamebryo File Format, Version 20.2.0.7\n\x07\x00\x02\x14\x01\x0c\x00\x00\x00\x01\x00\x00\x00\x64\x00\x00\x00\x00\x00\x00\x01\x00\xff\xff\xff\x7f",
            "trunc_str",
            &[],
            false
        )
        .is_err());
    }

    #[test]
    #[ignore = "requires local GT - Softbody v2.50 NIF assets"]
    fn softbody_real_nifs_skip_proxies_and_skin_cleanly() {
        let base = Path::new(
            r"E:\Skyrim\mods\MO2 Development\mods\GT - Softbody v2.50\meshes\actors\character\character assets",
        );
        let body_path = base.join("femalebody_1.nif");
        let head_path = base.join("femalehead.nif");
        if !body_path.is_file() || !head_path.is_file() {
            return;
        }
        let skip = ["vagina", "anus", "clit", "rectum", "fakeoverlay"];
        let body_shapes = load_nif_shapes(&body_path, &skip, false).expect("load Softbody body");
        // Expect only the 2 visible body shapes (Softbody + Softbody_Forearm), skipping FakeOverlay, 2Vagina, Rectum, and all 5 shaderless SMP colliders
        assert_eq!(
            body_shapes.len(),
            2,
            "expected 2 visible Softbody body shapes, got {}",
            body_shapes.len()
        );
        let head_shapes = load_nif_shapes(&head_path, &skip, true).expect("load Softbody head");
        assert_eq!(head_shapes.len(), 1);
    }

    #[test]
    #[ignore = "requires local HIMBO/BHUNP malebody_1.nif"]
    fn male_groin_cap_seals_himbo_cutout_outward() {
        let nif_path = Path::new(
            r"E:\Skyrim\mods\MO2 Development\mods\!!!BHUNP Refits\meshes\actors\character\character assets\malebody_1.nif",
        );
        if !nif_path.exists() {
            return;
        }
        let shapes = load_nif_shapes(nif_path, &["vagina", "anus", "clit"], false)
            .expect("load malebody_1.nif");
        assert!(!shapes.is_empty(), "expected at least one male body shape");
        let body = &shapes[0];
        let capped = build_capped_male_body(body).expect("expected Ken-doll capped male body");
        assert_eq!(capped.groin_variant, GroinVariant::OnlyWithoutSchlong);
        assert!(!capped.is_schlong);
        assert!(
            capped.vertices.len() > body.vertices.len(),
            "expected interior grid vertices welded into capped body"
        );
        assert!(
            capped.triangles.len() > body.triangles.len(),
            "expected cap triangles welded into capped body"
        );

        let mut nrm_sum = Vec3::ZERO;
        for &[a, b, c] in &capped.triangles[body.triangles.len()..] {
            let pa = capped.vertices[a as usize];
            let pb = capped.vertices[b as usize];
            let pc = capped.vertices[c as usize];
            assert!(pa.x.is_finite() && pa.y.is_finite() && pa.z.is_finite());
            nrm_sum = nrm_sum.add(pb.sub(pa).cross(pc.sub(pa)));
        }
        // Outward groin normal points forward (+Y) and slightly downward (-Z)
        assert!(
            nrm_sum.y > 0.0 && nrm_sum.z < 0.0,
            "expected outward +Y/-Z groin cap normal, got ({:.3}, {:.3}, {:.3})",
            nrm_sum.x,
            nrm_sum.y,
            nrm_sum.z
        );
        // Running build_capped_male_body again on the already-capped mesh must find NO groin cutout hole!
        assert!(
            build_capped_male_body(&capped).is_none(),
            "expected sealed capped body to have no remaining groin hole"
        );
    }

    #[test]
    #[ignore = "requires local Skyrim body NIF assets"]
    fn body_zone_assignment_tags_hands_and_preserves_continuous_body_joints() {
        let mods_root = Path::new(r"E:\Skyrim\mods\MO2 Development\mods");
        let f_body = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalebody_1.nif");
        let f_hands = mods_root.join(r"CBBE 3BA\meshes\actors\character\character assets\femalehands_1.nif");
        let m_body = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malebody_1.nif");
        let m_hands = mods_root.join(r"!!!BHUNP Refits\meshes\actors\character\character assets\malehands_1.nif");
        if !f_body.is_file() || !f_hands.is_file() || !m_body.is_file() || !m_hands.is_file() {
            return;
        }

        for hands_path in [&f_hands, &m_hands] {
            let mut shapes = load_nif_shapes(hands_path, &["vagina", "anus", "clit"], false).unwrap();
            assert!(!shapes.is_empty());
            for sh in &mut shapes {
                assign_body_zones(sh, BodyPartKind::Hand);
                let l_cnt = sh.tri_zones.iter().filter(|&&z| z == BodyZone::LeftHand as u8).count();
                let r_cnt = sh.tri_zones.iter().filter(|&&z| z == BodyZone::RightHand as u8).count();
                assert!(l_cnt > 50 && r_cnt > 50, "expected both L/R hand triangles in {}", hands_path.display());
            }
        }

        // Verify continuous skin meshes never bridge anatomically distant zones (e.g. Torso <-> Forearm/Calf)
        let is_invalid_body_edge = |a: BodyZone, b: BodyZone| -> bool {
            if a == b {
                return false;
            }
            let (lo, hi) = if (a as u8) < (b as u8) { (a, b) } else { (b, a) };
            !matches!(
                (lo, hi),
                (BodyZone::Torso, BodyZone::LeftUpperArm)
                    | (BodyZone::Torso, BodyZone::RightUpperArm)
                    | (BodyZone::LeftUpperArm, BodyZone::LeftForearm)
                    | (BodyZone::RightUpperArm, BodyZone::RightForearm)
                    | (BodyZone::Torso, BodyZone::LeftThigh)
                    | (BodyZone::Torso, BodyZone::RightThigh)
                    | (BodyZone::LeftThigh, BodyZone::RightThigh)
                    | (BodyZone::LeftThigh, BodyZone::LeftCalf)
                    | (BodyZone::RightThigh, BodyZone::RightCalf)
            )
        };

        for body_path in [&f_body, &m_body] {
            let mut shapes = load_nif_shapes(body_path, &["vagina", "anus", "clit"], false).unwrap();
            for sh in &mut shapes {
                assign_body_zones(sh, BodyPartKind::Body);
                assert_eq!(sh.tri_zones.len(), sh.triangles.len());
                let mut edge_owner: HashMap<(u32, u32), BodyZone> = HashMap::new();
                let mut bad_edges = 0usize;
                for (ti, &[i0, i1, i2]) in sh.triangles.iter().enumerate() {
                    let z = BodyZone::from_u8(sh.tri_zones[ti]);
                    for (u, v) in [(i0, i1), (i1, i2), (i2, i0)] {
                        let key = (u.min(v), u.max(v));
                        if let Some(&prev_z) = edge_owner.get(&key) {
                            if is_invalid_body_edge(prev_z, z) {
                                bad_edges += 1;
                            }
                        } else {
                            edge_owner.insert(key, z);
                        }
                    }
                }
                assert_eq!(
                    bad_edges,
                    0,
                    "unexpected disconnected zone edges on continuous skin mesh {}",
                    body_path.display()
                );
            }
        }
    }
}
