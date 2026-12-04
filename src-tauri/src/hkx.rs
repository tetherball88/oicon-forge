use anyhow::{anyhow, bail, Context, Result};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// 3D vector
#[derive(Debug, Clone, Copy, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };
    pub const ONE: Self = Self { x: 1.0, y: 1.0, z: 1.0 };

    #[inline]
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    #[inline]
    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    #[inline]
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    #[inline]
    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
    #[inline]
    pub fn mul_comp(self, o: Self) -> Self {
        Self::new(self.x * o.x, self.y * o.y, self.z * o.z)
    }
    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    #[inline]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    #[inline]
    pub fn len_sq(self) -> f32 {
        self.dot(self)
    }
    #[inline]
    pub fn len(self) -> f32 {
        self.len_sq().sqrt()
    }
    #[inline]
    pub fn normalize(self) -> Self {
        let l = self.len();
        if l > 1e-8 {
            self.scale(1.0 / l)
        } else {
            Self::ZERO
        }
    }
}

/// Quaternion (x, y, z, w)
#[derive(Debug, Clone, Copy)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Self = Self { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    #[inline]
    pub fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }
    #[inline]
    pub fn normalize(self) -> Self {
        let l = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if l > 1e-8 {
            Self::new(self.x / l, self.y / l, self.z / l, self.w / l)
        } else {
            Self::IDENTITY
        }
    }
    #[inline]
    pub fn mul(self, b: Self) -> Self {
        Self::new(
            self.w * b.x + self.x * b.w + self.y * b.z - self.z * b.y,
            self.w * b.y - self.x * b.z + self.y * b.w + self.z * b.x,
            self.w * b.z + self.x * b.y - self.y * b.x + self.z * b.w,
            self.w * b.w - self.x * b.x - self.y * b.y - self.z * b.z,
        )
    }
    #[inline]
    pub fn rotate_vec3(self, v: Vec3) -> Vec3 {
        let qv = Vec3::new(self.x, self.y, self.z);
        let t = qv.cross(v).scale(2.0);
        v.add(t.scale(self.w)).add(qv.cross(t))
    }
    #[inline]
    pub fn from_axis_angle(axis: Vec3, angle_rad: f32) -> Self {
        let half = angle_rad * 0.5;
        let s = half.sin();
        let a = axis.normalize();
        Self::new(a.x * s, a.y * s, a.z * s, half.cos())
    }
}

/// Havok hkQsTransform (translation, rotation, scale)
#[derive(Debug, Clone, Copy)]
pub struct QsTransform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for QsTransform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl QsTransform {
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    /// Combine parent * local (standard Havok hkQsTransform::setMul)
    #[inline]
    pub fn mul(parent: Self, local: Self) -> Self {
        let scaled = local.translation.mul_comp(parent.scale);
        let translation = parent.translation.add(parent.rotation.rotate_vec3(scaled));
        let rotation = parent.rotation.mul(local.rotation).normalize();
        let scale = parent.scale.mul_comp(local.scale);
        Self {
            translation,
            rotation,
            scale,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Skeleton {
    pub name: String,
    pub parent_indices: Vec<i16>,
    pub bone_names: Vec<String>,
    pub reference_pose: Vec<QsTransform>,
    pub name_to_index: HashMap<String, usize>,
}

#[derive(Debug, Clone)]
pub enum AnimationData {
    Spline(SplineAnimation),
    Interleaved(InterleavedAnimation),
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct SplineAnimation {
    pub duration: f32,
    pub num_transform_tracks: usize,
    pub num_frames: usize,
    pub num_blocks: usize,
    pub max_frames_per_block: usize,
    pub mask_and_quantization_size: usize,
    pub block_duration: f32,
    pub frame_duration: f32,
    pub block_offsets: Vec<u32>,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct InterleavedAnimation {
    pub duration: f32,
    pub num_transform_tracks: usize,
    pub transforms: Vec<QsTransform>,
}

#[derive(Debug, Clone)]
pub struct AnimationClip {
    pub duration: f32,
    pub num_transform_tracks: usize,
    pub track_names: Vec<String>,
    pub track_to_bone: Vec<i16>,
    /// Havok animation annotations `(time_sec, text)` parsed from `hkaAnnotationTrack::annotations`.
    pub annotations: Vec<(f32, String)>,
    pub data: AnimationData,
}

/// Check whether a Havok animation annotation text marks an OStim Standalone climax event.
#[inline]
pub fn is_ostim_climax_annotation(text: &str) -> bool {
    let t = text.trim();
    t.eq_ignore_ascii_case("OStimClimax")
        || t.to_ascii_lowercase().starts_with("ostimclimax")
}

impl AnimationClip {
    /// Returns true if any `hkaAnnotationTrack` carries an `OStimClimax` annotation.
    pub fn has_ostim_climax(&self) -> bool {
        self.annotations
            .iter()
            .any(|(_, txt)| is_ostim_climax_annotation(txt))
    }
}

struct Packfile<'a> {
    raw: &'a [u8],
    data_abs: usize,
    local_fixups: HashMap<usize, usize>,
    virtual_objects: Vec<(usize, String)>,
}

impl<'a> Packfile<'a> {
    fn parse(raw: &'a [u8]) -> Result<Self> {
        if raw.len() < 64 {
            bail!("HKX file too short ({} bytes)", raw.len());
        }
        let m0 = read_u32(raw, 0)?;
        let m1 = read_u32(raw, 4)?;
        if m0 != 0x57E0E057 || m1 != 0x10C0C010 {
            bail!("Not a Havok binary packfile (magic {:08x} {:08x})", m0, m1);
        }
        let ptr_size = raw[16];
        if ptr_size != 8 {
            bail!("Expected 64-bit SSE HKX (ptr_size=8), got ptr_size={}", ptr_size);
        }
        let num_secs = read_i32(raw, 20)? as usize;
        let cont_sec = read_i32(raw, 24)? as usize;
        let cname_sec = read_i32(raw, 32)? as usize;

        // Section headers start at offset 64, stride 48 bytes in hk_2010.2.0-r1
        #[derive(Clone, Copy)]
        struct Sec {
            abs_start: usize,
            loc_off: usize,
            glob_off: usize,
            virt_off: usize,
            exp_off: usize,
        }
        let mut secs = Vec::with_capacity(num_secs);
        for i in 0..num_secs {
            let so = 64 + i * 48;
            if so + 48 > raw.len() {
                bail!("Section header {} out of bounds", i);
            }
            let abs_start = read_i32(raw, so + 20)? as usize;
            let loc_off = read_i32(raw, so + 24)? as usize;
            let glob_off = read_i32(raw, so + 28)? as usize;
            let virt_off = read_i32(raw, so + 32)? as usize;
            let exp_off = read_i32(raw, so + 36)? as usize;
            secs.push(Sec {
                abs_start,
                loc_off,
                glob_off,
                virt_off,
                exp_off,
            });
        }

        // Parse __classnames__
        let csec = *secs.get(cname_sec).ok_or_else(|| anyhow!("Invalid classnames section"))?;
        let mut classnames = HashMap::new();
        let mut pos = csec.abs_start;
        let cend = csec.abs_start.saturating_add(csec.loc_off).min(raw.len());
        while pos.saturating_add(5) < cend {
            if raw[pos] == 0xFF {
                break;
            }
            let nstart = pos + 5;
            let mut nend = nstart;
            while nend < cend && raw[nend] != 0 {
                nend += 1;
            }
            if let Ok(s) = std::str::from_utf8(&raw[nstart..nend]) {
                classnames.insert(nstart - csec.abs_start, s.to_string());
            }
            pos = nend + 1;
        }

        let dsec = *secs.get(cont_sec).ok_or_else(|| anyhow!("Invalid data section"))?;

        // Local fixups
        let mut local_fixups = HashMap::new();
        let mut pos = dsec.abs_start.saturating_add(dsec.loc_off);
        let lend = dsec.abs_start.saturating_add(dsec.glob_off).min(raw.len());
        while pos.saturating_add(8) <= lend {
            let src = read_i32(raw, pos)?;
            let dst = read_i32(raw, pos + 4)?;
            if src == -1 {
                break;
            }
            if src >= 0 && dst >= 0 {
                local_fixups.insert(src as usize, dst as usize);
            }
            pos += 8;
        }

        // Virtual fixups
        let mut virtual_objects = Vec::new();
        let mut pos = dsec.abs_start.saturating_add(dsec.virt_off);
        let vend = dsec.abs_start.saturating_add(dsec.exp_off).min(raw.len());
        while pos.saturating_add(12) <= vend {
            let src = read_i32(raw, pos)?;
            let _sec_idx = read_i32(raw, pos + 4)?;
            let name_off = read_i32(raw, pos + 8)?;
            if src == -1 {
                break;
            }
            if src >= 0 && name_off >= 0 {
                if let Some(cname) = classnames.get(&(name_off as usize)) {
                    virtual_objects.push((src as usize, cname.clone()));
                }
            }
            pos += 12;
        }

        Ok(Self {
            raw,
            data_abs: dsec.abs_start,
            local_fixups,
            virtual_objects,
        })
    }

    #[inline]
    fn abs(&self, data_off: usize) -> usize {
        self.data_abs + data_off
    }

    fn read_cstr_ptr(&self, ptr_field_off: usize) -> String {
        if let Some(&dst) = self.local_fixups.get(&ptr_field_off) {
            let start = self.abs(dst);
            if start < self.raw.len() {
                let mut end = start;
                while end < self.raw.len() && self.raw[end] != 0 {
                    end += 1;
                }
                return String::from_utf8_lossy(&self.raw[start..end]).into_owned();
            }
        }
        String::new()
    }

    fn read_array_header(&self, arr_field_off: usize) -> Result<(Option<usize>, usize)> {
        let len = read_i32(self.raw, self.abs(arr_field_off + 8))?;
        let len = if len > 0 { len as usize } else { 0 };
        let ptr = self.local_fixups.get(&arr_field_off).copied();
        Ok((ptr, len))
    }
}

pub fn load_skeleton(path: &Path) -> Result<Skeleton> {
    let raw = fs::read(path).with_context(|| format!("Failed to read skeleton {}", path.display()))?;
    load_skeleton_bytes(&raw, &path.display().to_string())
}

pub fn load_skeleton_bytes(raw: &[u8], label: &str) -> Result<Skeleton> {
    let pf = Packfile::parse(raw)?;

    // Pick the primary hkaSkeleton (the first one, which is the main character skeleton)
    let skel_off = pf
        .virtual_objects
        .iter()
        .find(|(_, c)| c == "hkaSkeleton")
        .map(|(o, _)| *o)
        .ok_or_else(|| anyhow!("No hkaSkeleton found in {}", label))?;

    let name = pf.read_cstr_ptr(skel_off + 0x10);

    // parentIndices: hkArray<i16> at +0x18
    let (pi_ptr, pi_len) = pf.read_array_header(skel_off + 0x18)?;
    let mut parent_indices = Vec::with_capacity(pi_len);
    if let Some(base) = pi_ptr {
        for i in 0..pi_len {
            parent_indices.push(read_i16(raw, pf.abs(base + i * 2))?);
        }
    }

    // bones: hkArray<hkaBone> at +0x28 (stride 16)
    let (b_ptr, b_len) = pf.read_array_header(skel_off + 0x28)?;
    let mut bone_names = Vec::with_capacity(b_len);
    let mut name_to_index = HashMap::with_capacity(b_len);
    if let Some(base) = b_ptr {
        for i in 0..b_len {
            let bname = pf.read_cstr_ptr(base + i * 16);
            name_to_index.insert(bname.clone(), i);
            bone_names.push(bname);
        }
    }

    // referencePose: hkArray<hkQsTransform> at +0x38 (stride 48)
    let (rp_ptr, rp_len) = pf.read_array_header(skel_off + 0x38)?;
    let mut reference_pose = Vec::with_capacity(rp_len);
    if let Some(base) = rp_ptr {
        for i in 0..rp_len {
            reference_pose.push(read_qs_transform(raw, pf.abs(base + i * 48))?);
        }
    }

    Ok(Skeleton {
        name,
        parent_indices,
        bone_names,
        reference_pose,
        name_to_index,
    })
}

/// Parse `hkaAnnotationTrack` array at `anim_off + 0x28` (stride 24: `hkStringPtr trackName`,
/// `hkArray<Annotation> annotations`, where each 64-bit `Annotation` is 16 bytes: `f32 time` at
/// `+0x00`, `hkStringPtr text` at `+0x08`).
fn read_annotation_tracks(
    pf: &Packfile,
    raw: &[u8],
    anim_off: usize,
) -> Result<(Vec<String>, Vec<(f32, String)>)> {
    let (at_ptr, at_len) = pf.read_array_header(anim_off + 0x28)?;
    let mut track_names = Vec::with_capacity(at_len);
    let mut annotations = Vec::new();
    if let Some(base) = at_ptr {
        for i in 0..at_len {
            let entry = base + i * 24;
            track_names.push(pf.read_cstr_ptr(entry));
            if let Ok((Some(ann_base), ann_len)) = pf.read_array_header(entry + 8) {
                for j in 0..ann_len {
                    let a_off = ann_base + j * 16;
                    let time = read_f32(raw, pf.abs(a_off)).unwrap_or(0.0);
                    let text = pf.read_cstr_ptr(a_off + 8);
                    if !text.is_empty() {
                        annotations.push((time, text));
                    }
                }
            }
        }
    }
    Ok((track_names, annotations))
}

/// Fast, structural check for whether an `.hkx` animation carries an `OStimClimax` annotation.
/// Uses an ASCII byte fast-reject before parsing the Havok packfile header/annotation tracks.
pub fn hkx_has_ostim_climax(path: &Path) -> bool {
    let Ok(raw) = fs::read(path) else {
        return false;
    };
    const NEEDLE: &[u8] = b"ostimclimax";
    if !raw
        .windows(NEEDLE.len())
        .any(|w| w.eq_ignore_ascii_case(NEEDLE))
    {
        return false;
    }
    let Ok(pf) = Packfile::parse(&raw) else {
        return true;
    };
    for &(anim_off, ref cname) in &pf.virtual_objects {
        if cname == "hkaSplineCompressedAnimation" || cname == "hkaInterleavedUncompressedAnimation" {
            if let Ok((_, anns)) = read_annotation_tracks(&pf, &raw, anim_off) {
                if anns.iter().any(|(_, t)| is_ostim_climax_annotation(t)) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn load_animation(path: &Path) -> Result<AnimationClip> {
    let raw = fs::read(path).with_context(|| format!("Failed to read animation {}", path.display()))?;
    load_animation_bytes(&raw, &path.display().to_string())
}

pub fn load_animation_bytes(raw: &[u8], label: &str) -> Result<AnimationClip> {
    if is_xml_hkx(raw) {
        return load_xml_tagfile_animation(raw, label);
    }
    let pf = Packfile::parse(raw)?;

    // Read hkaAnimationBinding if present
    let mut track_to_bone = Vec::new();
    if let Some(&(bind_off, _)) = pf.virtual_objects.iter().find(|(_, c)| c == "hkaAnimationBinding") {
        let (tb_ptr, tb_len) = pf.read_array_header(bind_off + 0x20)?;
        if let Some(base) = tb_ptr {
            for i in 0..tb_len {
                track_to_bone.push(read_i16(raw, pf.abs(base + i * 2))?);
            }
        }
    }

    // Check for hkaSplineCompressedAnimation
    if let Some(&(anim_off, _)) = pf
        .virtual_objects
        .iter()
        .find(|(_, c)| c == "hkaSplineCompressedAnimation")
    {
        let duration = read_f32(raw, pf.abs(anim_off + 0x14))?;
        let num_transform_tracks = read_i32(raw, pf.abs(anim_off + 0x18))? as usize;

        let (track_names, annotations) = read_annotation_tracks(&pf, raw, anim_off)?;

        let num_frames = read_i32(raw, pf.abs(anim_off + 0x38))? as usize;
        let num_blocks = read_i32(raw, pf.abs(anim_off + 0x3C))? as usize;
        let max_frames_per_block = read_i32(raw, pf.abs(anim_off + 0x40))? as usize;
        let mask_and_quantization_size = read_i32(raw, pf.abs(anim_off + 0x44))? as usize;
        let block_duration = read_f32(raw, pf.abs(anim_off + 0x48))?;
        let frame_duration = read_f32(raw, pf.abs(anim_off + 0x50))?;

        let (bo_ptr, bo_len) = pf.read_array_header(anim_off + 0x58)?;
        let mut block_offsets = Vec::with_capacity(bo_len);
        if let Some(base) = bo_ptr {
            for i in 0..bo_len {
                block_offsets.push(read_u32(raw, pf.abs(base + i * 4))?);
            }
        }

        let (d_ptr, d_len) = pf.read_array_header(anim_off + 0x98)?;
        let data = if let Some(base) = d_ptr {
            let start = pf.abs(base);
            if start < raw.len() {
                let end = start.saturating_add(d_len).min(raw.len());
                raw[start..end].to_vec()
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };

        return Ok(AnimationClip {
            duration,
            num_transform_tracks,
            track_names,
            track_to_bone,
            annotations,
            data: AnimationData::Spline(SplineAnimation {
                duration,
                num_transform_tracks,
                num_frames,
                num_blocks,
                max_frames_per_block,
                mask_and_quantization_size,
                block_duration,
                frame_duration,
                block_offsets,
                data,
            }),
        });
    }

    // Fallback: hkaInterleavedUncompressedAnimation
    if let Some(&(anim_off, _)) = pf
        .virtual_objects
        .iter()
        .find(|(_, c)| c == "hkaInterleavedUncompressedAnimation")
    {
        let duration = read_f32(raw, pf.abs(anim_off + 0x14))?;
        let num_transform_tracks = read_i32(raw, pf.abs(anim_off + 0x18))? as usize;
        let (track_names, annotations) = read_annotation_tracks(&pf, raw, anim_off)?;
        let (t_ptr, t_len) = pf.read_array_header(anim_off + 0x38)?;
        let mut transforms = Vec::with_capacity(t_len);
        if let Some(base) = t_ptr {
            for i in 0..t_len {
                transforms.push(read_qs_transform(raw, pf.abs(base + i * 48))?);
            }
        }
        return Ok(AnimationClip {
            duration,
            num_transform_tracks,
            track_names,
            track_to_bone,
            annotations,
            data: AnimationData::Interleaved(InterleavedAnimation {
                duration,
                num_transform_tracks,
                transforms,
            }),
        });
    }

    bail!("No supported hkaAnimation found in {}", label)
}

fn is_xml_hkx(raw: &[u8]) -> bool {
    let mut s = raw;
    if s.starts_with(&[0xEF, 0xBB, 0xBF]) {
        s = &s[3..];
    }
    while let Some(&b) = s.first() {
        if b.is_ascii_whitespace() {
            s = &s[1..];
        } else {
            break;
        }
    }
    s.starts_with(b"<?xml") || s.starts_with(b"<hktagfile") || s.starts_with(b"<hkpackfile")
}

fn parse_hk_xml_real(raw_inner: &str) -> Option<f32> {
    let mut s = raw_inner.trim();
    if let Some(idx) = s.find("<!--") {
        s = s[..idx].trim();
    }
    let tok = s.split_whitespace().next()?;
    if let Some(hex) = tok.strip_prefix('x').or_else(|| tok.strip_prefix('X')) {
        if let Ok(bits) = u32::from_str_radix(hex, 16) {
            let v = f32::from_bits(bits);
            if v.is_finite() {
                return Some(v);
            }
        }
    }
    tok.parse::<f32>().ok().filter(|v| v.is_finite())
}

fn extract_xml_objects<'a>(text: &'a str, target_type: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let needle = format!("type=\"{}\"", target_type);
    let mut cursor = 0usize;
    while let Some(rel) = text[cursor..].find("<object ") {
        let obj_start = cursor + rel;
        let Some(tag_end_rel) = text[obj_start..].find('>') else {
            break;
        };
        let open_tag = &text[obj_start..obj_start + tag_end_rel + 1];
        let body_start = obj_start + tag_end_rel + 1;
        let Some(close_rel) = text[body_start..].find("</object>") else {
            break;
        };
        let body_end = body_start + close_rel;
        if open_tag.contains(&needle) {
            out.push(&text[body_start..body_end]);
        }
        cursor = body_end + "</object>".len();
    }
    out
}

fn extract_xml_tag_inner<'a>(block: &'a str, tag: &str, name: &str) -> Option<&'a str> {
    let prefix = format!("<{} name=\"{}\"", tag, name);
    let start = block.find(&prefix)?;
    let rest = &block[start + prefix.len()..];
    let gt = rest.find('>')?;
    let after = &rest[gt + 1..];
    let close = format!("</{}>", tag);
    let end = after.find(&close)?;
    Some(&after[..end])
}

fn strip_xml_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut cur = s;
    while let Some(c_start) = cur.find("<!--") {
        out.push_str(&cur[..c_start]);
        let after = &cur[c_start + 4..];
        if let Some(c_end) = after.find("-->") {
            cur = &after[c_end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(cur);
    out
}

fn parse_xml_reals(s: &str) -> Vec<f32> {
    let clean = strip_xml_comments(s);
    clean
        .split_whitespace()
        .filter_map(|tok| {
            if let Some(hex) = tok.strip_prefix('x').or_else(|| tok.strip_prefix('X')) {
                u32::from_str_radix(hex, 16)
                    .ok()
                    .map(f32::from_bits)
                    .filter(|v| v.is_finite())
            } else {
                tok.parse::<f32>().ok().filter(|v| v.is_finite())
            }
        })
        .collect()
}

/// Parse Havok XML tagfile (`<hktagfile version="1">`) animation files shipped by some OStim packs.
fn load_xml_tagfile_animation(raw: &[u8], label: &str) -> Result<AnimationClip> {
    let text = std::str::from_utf8(raw)
        .map_err(|_| anyhow!("XML HKX {} is not valid UTF-8", label))?;
    if !text.contains("<hktagfile") {
        bail!("Unsupported XML HKX format (expected <hktagfile>) in {}", label);
    }

    // 1. Parse hkaAnimationBinding::transformTrackToBoneIndices (if present)
    let mut track_to_bone: Vec<i16> = Vec::new();
    if let Some(bind_body) = extract_xml_objects(text, "hkaAnimationBinding").into_iter().next() {
        if let Some(arr) = extract_xml_tag_inner(bind_body, "array", "transformTrackToBoneIndices") {
            for tok in arr.split_whitespace() {
                if let Ok(v) = tok.parse::<i16>() {
                    track_to_bone.push(v);
                }
            }
        }
    }

    // 2. Parse hkaAnnotationTrack objects (track names + annotations)
    let mut track_names: Vec<String> = Vec::new();
    let mut annotations: Vec<(f32, String)> = Vec::new();
    for track_body in extract_xml_objects(text, "hkaAnnotationTrack") {
        let tname = extract_xml_tag_inner(track_body, "string", "trackName")
            .unwrap_or("")
            .trim()
            .to_string();
        track_names.push(tname);
        if let Some(ann_arr) = extract_xml_tag_inner(track_body, "array", "annotations") {
            let mut cur = 0usize;
            while let Some(s_rel) = ann_arr[cur..].find("<struct>") {
                let s_start = cur + s_rel + "<struct>".len();
                let Some(e_rel) = ann_arr[s_start..].find("</struct>") else {
                    break;
                };
                let st = &ann_arr[s_start..s_start + e_rel];
                let time = extract_xml_tag_inner(st, "real", "time")
                    .and_then(parse_hk_xml_real)
                    .unwrap_or(0.0);
                if let Some(txt) = extract_xml_tag_inner(st, "string", "text") {
                    let trimmed = txt.trim();
                    if !trimmed.is_empty() {
                        annotations.push((time, trimmed.to_string()));
                    }
                }
                cur = s_start + e_rel + "</struct>".len();
            }
        }
    }

    // 3. Parse hkaSplineCompressedAnimation
    if let Some(body) = extract_xml_objects(text, "hkaSplineCompressedAnimation")
        .into_iter()
        .next()
    {
        let duration = extract_xml_tag_inner(body, "real", "duration")
            .and_then(parse_hk_xml_real)
            .unwrap_or(0.0);
        let num_transform_tracks = extract_xml_tag_inner(body, "int", "numberOfTransformTracks")
            .and_then(|s| s.trim().parse::<usize>().ok())
            .ok_or_else(|| anyhow!("XML HKX missing numberOfTransformTracks in {}", label))?;
        let num_frames = extract_xml_tag_inner(body, "int", "numFrames")
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let num_blocks = extract_xml_tag_inner(body, "int", "numBlocks")
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let max_frames_per_block = extract_xml_tag_inner(body, "int", "maxFramesPerBlock")
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(256);
        let mask_and_quantization_size =
            extract_xml_tag_inner(body, "int", "maskAndQuantizationSize")
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(num_transform_tracks * 4);
        let block_duration = extract_xml_tag_inner(body, "real", "blockDuration")
            .and_then(parse_hk_xml_real)
            .unwrap_or(0.0);
        let frame_duration = extract_xml_tag_inner(body, "real", "frameDuration")
            .and_then(parse_hk_xml_real)
            .unwrap_or(1.0 / 30.0);

        let block_offsets: Vec<u32> = extract_xml_tag_inner(body, "array", "blockOffsets")
            .map(|arr| {
                arr.split_whitespace()
                    .filter_map(|t| t.parse::<u32>().ok())
                    .collect()
            })
            .unwrap_or_default();

        let data: Vec<u8> = extract_xml_tag_inner(body, "array", "data")
            .map(|arr| {
                arr.split_whitespace()
                    .filter_map(|t| t.parse::<i32>().ok().map(|v| (v & 0xFF) as u8))
                    .collect()
            })
            .unwrap_or_default();

        return Ok(AnimationClip {
            duration,
            num_transform_tracks,
            track_names,
            track_to_bone,
            annotations,
            data: AnimationData::Spline(SplineAnimation {
                duration,
                num_transform_tracks,
                num_frames,
                num_blocks,
                max_frames_per_block,
                mask_and_quantization_size,
                block_duration,
                frame_duration,
                block_offsets,
                data,
            }),
        });
    }

    // 4. Parse hkaInterleavedUncompressedAnimation
    if let Some(body) = extract_xml_objects(text, "hkaInterleavedUncompressedAnimation")
        .into_iter()
        .next()
    {
        let duration = extract_xml_tag_inner(body, "real", "duration")
            .and_then(parse_hk_xml_real)
            .unwrap_or(0.0);
        let num_transform_tracks = extract_xml_tag_inner(body, "int", "numberOfTransformTracks")
            .and_then(|s| s.trim().parse::<usize>().ok())
            .ok_or_else(|| anyhow!("XML HKX missing numberOfTransformTracks in {}", label))?;
        let mut transforms = Vec::new();
        if let Some(arr) = extract_xml_tag_inner(body, "array", "transforms") {
            let mut cur = 0usize;
            while let Some(v_rel) = arr[cur..].find("<vec12>") {
                let v_start = cur + v_rel + "<vec12>".len();
                let Some(e_rel) = arr[v_start..].find("</vec12>") else {
                    break;
                };
                let vals = parse_xml_reals(&arr[v_start..v_start + e_rel]);
                if vals.len() >= 12 {
                    transforms.push(QsTransform {
                        translation: Vec3::new(vals[0], vals[1], vals[2]),
                        rotation: Quat::new(vals[4], vals[5], vals[6], vals[7]).normalize(),
                        scale: Vec3::new(vals[8], vals[9], vals[10]),
                    });
                }
                cur = v_start + e_rel + "</vec12>".len();
            }
        }
        return Ok(AnimationClip {
            duration,
            num_transform_tracks,
            track_names,
            track_to_bone,
            annotations,
            data: AnimationData::Interleaved(InterleavedAnimation {
                duration,
                num_transform_tracks,
                transforms,
            }),
        });
    }

    bail!("No supported hkaAnimation found in XML HKX {}", label)
}

#[inline]
fn read_i16(buf: &[u8], off: usize) -> Result<i16> {
    let b: [u8; 2] = buf
        .get(off..off + 2)
        .ok_or_else(|| anyhow!("EOF reading i16 at {}", off))?
        .try_into()?;
    Ok(i16::from_le_bytes(b))
}

#[inline]
fn read_i32(buf: &[u8], off: usize) -> Result<i32> {
    let b: [u8; 4] = buf
        .get(off..off + 4)
        .ok_or_else(|| anyhow!("EOF reading i32 at {}", off))?
        .try_into()?;
    Ok(i32::from_le_bytes(b))
}

#[inline]
fn read_u32(buf: &[u8], off: usize) -> Result<u32> {
    let b: [u8; 4] = buf
        .get(off..off + 4)
        .ok_or_else(|| anyhow!("EOF reading u32 at {}", off))?
        .try_into()?;
    Ok(u32::from_le_bytes(b))
}

#[inline]
fn read_f32(buf: &[u8], off: usize) -> Result<f32> {
    let b: [u8; 4] = buf
        .get(off..off + 4)
        .ok_or_else(|| anyhow!("EOF reading f32 at {}", off))?
        .try_into()?;
    Ok(f32::from_le_bytes(b))
}

#[inline]
fn read_qs_transform(buf: &[u8], off: usize) -> Result<QsTransform> {
    let tx = read_f32(buf, off)?;
    let ty = read_f32(buf, off + 4)?;
    let tz = read_f32(buf, off + 8)?;
    let rx = read_f32(buf, off + 16)?;
    let ry = read_f32(buf, off + 20)?;
    let rz = read_f32(buf, off + 24)?;
    let rw = read_f32(buf, off + 28)?;
    let sx = read_f32(buf, off + 32)?;
    let sy = read_f32(buf, off + 36)?;
    let sz = read_f32(buf, off + 40)?;
    Ok(QsTransform {
        translation: Vec3::new(tx, ty, tz),
        rotation: Quat::new(rx, ry, rz, rw).normalize(),
        scale: Vec3::new(sx, sy, sz),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_hkx_bytes_return_err_without_panicking() {
        let cases: &[&[u8]] = &[
            b"",
            b"short",
            &[0x57, 0xE0, 0xE0, 0x57, 0x10, 0xC0, 0xC0, 0x10, 0x00, 0x00],
            b"<?xml version=\"1.0\"?><hktagfile version=\"1\"></hktagfile>",
        ];
        for (i, bytes) in cases.iter().enumerate() {
            let res = load_animation_bytes(bytes, &format!("case_{}", i));
            assert!(res.is_err(), "case {} unexpectedly succeeded", i);
        }
    }

    #[test]
    fn xml_tagfile_interleaved_animation_and_annotations_parse() {
        let xml = r##"<?xml version="1.0" encoding="us-ascii"?>
<hktagfile version="1">
  <object id="#0003" type="hkaInterleavedUncompressedAnimation">
    <real name="duration">x40000000 <!-- 2.0 --></real>
    <int name="numberOfTransformTracks">1</int>
    <array name="transforms" size="2">
      <vec12>1 2 3 0 0 0 0 1 1 1 1 0</vec12>
      <vec12>4 5 6 0 0 0 0 1 1 1 1 0</vec12>
    </array>
  </object>
  <object id="#0005" type="hkaAnimationBinding">
    <array name="transformTrackToBoneIndices" size="1">
      7
    </array>
  </object>
  <object id="#0006" type="hkaAnnotationTrack">
    <string name="trackName">NPC Root [Root]</string>
    <array name="annotations" size="1">
      <struct>
        <real name="time">1.0</real>
        <string name="text">OStimClimax</string>
      </struct>
    </array>
  </object>
</hktagfile>"##;

        let clip = load_animation_bytes(xml.as_bytes(), "synthetic_xml.hkx")
            .expect("XML hktagfile should parse");
        assert!((clip.duration - 2.0).abs() < 1e-5);
        assert_eq!(clip.num_transform_tracks, 1);
        assert_eq!(clip.track_to_bone, vec![7]);
        assert_eq!(clip.track_names, vec!["NPC Root [Root]"]);
        assert!(clip.has_ostim_climax());
        assert_eq!(clip.annotations.len(), 1);
        match clip.data {
            AnimationData::Interleaved(ref il) => {
                assert_eq!(il.num_transform_tracks, 1);
                assert_eq!(il.transforms.len(), 2);
                assert!((il.transforms[1].translation.x - 4.0).abs() < 1e-5);
            }
            _ => panic!("expected Interleaved XML animation"),
        }
    }

    #[test]
    #[ignore = "requires local Night-blooming Violets XML HKX"]
    fn xml_tagfile_real_mnbv_hkx_parses_and_samples() {
        let p = Path::new(
            r"D:\Modlists\SEF\mods\Night-blooming Violets for OStim Standalone\meshes\actors\character\animations\MNBV\MNBV69\MNBV691_0.hkx",
        );
        if !p.is_file() {
            return;
        }
        let clip = load_animation(p).expect("real XML hktagfile should parse");
        assert!(clip.duration > 0.0);
        assert!(clip.num_transform_tracks > 0);
        assert!(
            !clip.track_to_bone.is_empty() || !clip.track_names.is_empty(),
            "expected bone mapping or track names"
        );
        let tracks = crate::spline::sample_animation(&clip, 0.25).expect("sample XML HKX");
        assert_eq!(tracks.len(), clip.num_transform_tracks);
    }
}
