use crate::hkx::{AnimationClip, AnimationData, QsTransform, Quat, SplineAnimation, Vec3};
use anyhow::{anyhow, bail, Result};

/// Sample all transform tracks of an AnimationClip at normalized time `t_norm` in [0.0, 1.0].
pub fn sample_animation(clip: &AnimationClip, t_norm: f32) -> Result<Vec<QsTransform>> {
    let t_norm = if t_norm.is_finite() {
        t_norm.clamp(0.0, 1.0)
    } else {
        0.0
    };
    match &clip.data {
        AnimationData::Spline(sp) => sample_spline(sp, t_norm * sp.duration),
        AnimationData::Interleaved(il) => {
            if il.num_transform_tracks == 0 || il.transforms.is_empty() {
                return Ok(Vec::new());
            }
            let num_frames = il.transforms.len() / il.num_transform_tracks;
            if num_frames == 0 {
                return Ok(Vec::new());
            }
            let frame_f = t_norm * (num_frames.saturating_sub(1) as f32);
            let f0 = (frame_f.floor() as usize).min(num_frames.saturating_sub(1));
            let base = f0 * il.num_transform_tracks;
            Ok(il.transforms[base..base + il.num_transform_tracks].to_vec())
        }
    }
}

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(buf: &'a [u8], pos: usize) -> Self {
        Self { buf, pos }
    }
    #[inline]
    fn align(&mut self, a: usize) {
        let rem = self.pos % a;
        if rem != 0 {
            self.pos += a - rem;
        }
    }
    #[inline]
    fn u8(&mut self) -> Result<u8> {
        let v = *self.buf.get(self.pos).ok_or_else(|| anyhow!("Spline EOF u8 at {}", self.pos))?;
        self.pos += 1;
        Ok(v)
    }
    #[inline]
    fn u16(&mut self) -> Result<u16> {
        let b: [u8; 2] = self
            .buf
            .get(self.pos..self.pos + 2)
            .ok_or_else(|| anyhow!("Spline EOF u16 at {}", self.pos))?
            .try_into()?;
        self.pos += 2;
        Ok(u16::from_le_bytes(b))
    }
    #[inline]
    fn f32(&mut self) -> Result<f32> {
        let b: [u8; 4] = self
            .buf
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| anyhow!("Spline EOF f32 at {}", self.pos))?
            .try_into()?;
        self.pos += 4;
        Ok(f32::from_le_bytes(b))
    }
    #[inline]
    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let s = self
            .buf
            .get(self.pos..self.pos + n)
            .ok_or_else(|| anyhow!("Spline EOF {} bytes at {}", n, self.pos))?;
        self.pos += n;
        Ok(s)
    }
}

fn sample_spline(sp: &SplineAnimation, time_sec: f32) -> Result<Vec<QsTransform>> {
    let effective_blocks = sp.num_blocks.min(sp.block_offsets.len());
    if effective_blocks == 0 || sp.num_transform_tracks == 0 {
        return Ok(Vec::new());
    }
    let dur = if sp.duration.is_finite() && sp.duration > 0.0 {
        sp.duration
    } else {
        0.0
    };
    let time_sec = if time_sec.is_finite() {
        time_sec.clamp(0.0, dur)
    } else {
        0.0
    };
    let block_idx = if sp.block_duration.is_finite() && sp.block_duration > 0.0 {
        ((time_sec / sp.block_duration).floor() as usize).min(effective_blocks - 1)
    } else {
        0
    };
    let local_time = (time_sec - (block_idx as f32) * sp.block_duration).max(0.0);
    let local_frame = if sp.frame_duration.is_finite() && sp.frame_duration > 0.0 {
        local_time / sp.frame_duration
    } else {
        0.0
    };

    let block_start = sp.block_offsets[block_idx] as usize;
    let block_slice = sp
        .data
        .get(block_start..)
        .ok_or_else(|| anyhow!("Block {} offset {} out of range", block_idx, block_start))?;

    let num_tracks = sp.num_transform_tracks;
    let min_mask_bytes = num_tracks.saturating_mul(4);
    if block_slice.len() < sp.mask_and_quantization_size || block_slice.len() < min_mask_bytes {
        bail!("Spline block truncated");
    }

    // Read masks (4 bytes per track)
    let mut masks = Vec::with_capacity(num_tracks);
    for t in 0..num_tracks {
        let m_off = t * 4;
        masks.push([
            block_slice[m_off],
            block_slice[m_off + 1],
            block_slice[m_off + 2],
            block_slice[m_off + 3],
        ]);
    }

    let mut cur = Cursor::new(block_slice, sp.mask_and_quantization_size);
    cur.align(4);

    let mut out = Vec::with_capacity(num_tracks);
    for m in masks {
        let quant = m[0];
        let pos_quant = quant & 0x03;
        let rot_quant = (quant >> 2) & 0x0F;
        let scale_quant = (quant >> 6) & 0x03;

        let pos_mask = m[1];
        let rot_mask = m[2];
        let scale_mask = m[3];

        let translation = decode_vec3_track(&mut cur, pos_mask, pos_quant, local_frame, Vec3::ZERO)?;
        let rotation = decode_rot_track(&mut cur, rot_mask, rot_quant, local_frame)?;
        let scale = decode_vec3_track(&mut cur, scale_mask, scale_quant, local_frame, Vec3::ONE)?;

        out.push(QsTransform {
            translation,
            rotation,
            scale,
        });
    }

    Ok(out)
}

fn decode_vec3_track(
    cur: &mut Cursor,
    mask: u8,
    quant: u8,
    local_frame: f32,
    default_val: Vec3,
) -> Result<Vec3> {
    let has_spline = (mask & 0x70) != 0;
    let has_static = (mask & 0x07) != 0;
    if !has_spline && !has_static {
        return Ok(default_val);
    }

    let mut result = [default_val.x, default_val.y, default_val.z];

    if !has_spline {
        for axis in 0..3 {
            if (mask & (1 << axis)) != 0 {
                result[axis] = cur.f32()?;
            }
        }
        cur.align(4);
        return Ok(Vec3::new(result[0], result[1], result[2]));
    }

    let num_items = cur.u16()? as usize;
    let n = num_items + 1;
    let degree = cur.u8()? as usize;
    let knot_count = n + degree + 1;
    let knots = cur.bytes(knot_count)?;
    cur.align(4);

    let mut mins = [0.0f32; 3];
    let mut maxs = [0.0f32; 3];
    let mut is_spline = [false; 3];
    for axis in 0..3 {
        if (mask & (0x10 << axis)) != 0 {
            is_spline[axis] = true;
            mins[axis] = cur.f32()?;
            maxs[axis] = cur.f32()?;
        } else if (mask & (0x01 << axis)) != 0 {
            result[axis] = cur.f32()?;
        }
    }

    let mut ctrl = [Vec::new(), Vec::new(), Vec::new()];
    for axis in 0..3 {
        if is_spline[axis] {
            ctrl[axis].reserve(n);
        }
    }

    let is_16 = quant == 1;
    let denom = if is_16 { 65535.0f32 } else { 255.0f32 };
    for _ in 0..n {
        for axis in 0..3 {
            if is_spline[axis] {
                let q = if is_16 {
                    cur.u16()? as f32
                } else {
                    cur.u8()? as f32
                };
                let val = mins[axis] + (maxs[axis] - mins[axis]) * (q / denom);
                ctrl[axis].push(val);
            }
        }
    }
    cur.align(4);

    for axis in 0..3 {
        if is_spline[axis] {
            result[axis] = eval_bspline_scalar(degree, knots, &ctrl[axis], local_frame);
        }
    }

    Ok(Vec3::new(result[0], result[1], result[2]))
}

fn decode_rot_track(cur: &mut Cursor, mask: u8, rot_quant: u8, local_frame: f32) -> Result<Quat> {
    let has_spline = (mask & 0xF0) != 0;
    let has_static = (mask & 0x0F) != 0;
    if !has_spline && !has_static {
        return Ok(Quat::IDENTITY);
    }

    // Havok RotationQuantization enum:
    // 0 = POLAR32 (4 bytes), 1 = THREECOMP40 (5 bytes), 2 = THREECOMP48 (6 bytes),
    // 3 = THREECOMP24 (3 bytes), 4 = STRAIGHT16 (2 bytes), 5 = UNCOMPRESSED (16 bytes)
    let q_align = match rot_quant {
        0 => 4, // POLAR32 (4 bytes)
        1 => 1, // THREECOMP40 (5 bytes)
        2 => 2, // THREECOMP48 (6 bytes)
        3 => 1, // THREECOMP24 (3 bytes)
        4 => 2, // STRAIGHT16 (2 bytes)
        5 => 4, // UNCOMPRESSED (16 bytes)
        _ => 1,
    };

    if !has_spline {
        cur.align(q_align);
        let q = read_quantized_quat(cur, rot_quant)?;
        cur.align(4);
        return Ok(q);
    }

    let num_items = cur.u16()? as usize;
    let n = num_items + 1;
    let degree = cur.u8()? as usize;
    let knot_count = n + degree + 1;
    let knots = cur.bytes(knot_count)?;
    cur.align(q_align);

    let mut ctrl = Vec::with_capacity(n);
    for _ in 0..n {
        ctrl.push(read_quantized_quat(cur, rot_quant)?);
    }
    cur.align(4);

    Ok(eval_bspline_quat(degree, knots, &ctrl, local_frame))
}

fn read_quantized_quat(cur: &mut Cursor, rot_quant: u8) -> Result<Quat> {
    const SQRT_2: f32 = std::f32::consts::SQRT_2;
    match rot_quant {
        1 => {
            // THREECOMP40: 5 bytes
            let b = cur.bytes(5)?;
            let bits: u64 = (b[0] as u64)
                | ((b[1] as u64) << 8)
                | ((b[2] as u64) << 16)
                | ((b[3] as u64) << 24)
                | ((b[4] as u64) << 32);
            let r0 = (bits & 0xFFF) as i32;
            let r1 = ((bits >> 12) & 0xFFF) as i32;
            let r2 = ((bits >> 24) & 0xFFF) as i32;
            let shift = ((bits >> 36) & 0x3) as usize;
            let sign = ((bits >> 38) & 0x1) != 0;

            let scale = SQRT_2 / 4094.0;
            let c0 = ((r0 - 2047) as f32) * scale;
            let c1 = ((r1 - 2047) as f32) * scale;
            let c2 = ((r2 - 2047) as f32) * scale;
            Ok(reconstruct_quat(c0, c1, c2, shift, sign))
        }
        2 => {
            // THREECOMP48: 6 bytes (3 x u16)
            let s0 = cur.u16()?;
            let s1 = cur.u16()?;
            let s2 = cur.u16()?;
            let shift = (((s0 >> 15) & 1) | (((s1 >> 15) & 1) << 1)) as usize;
            let sign = (s2 >> 15) != 0;
            let r0 = (s0 & 0x7FFF) as i32;
            let r1 = (s1 & 0x7FFF) as i32;
            let r2 = (s2 & 0x7FFF) as i32;

            let scale = SQRT_2 / 32766.0;
            let c0 = ((r0 - 16383) as f32) * scale;
            let c1 = ((r1 - 16383) as f32) * scale;
            let c2 = ((r2 - 16383) as f32) * scale;
            Ok(reconstruct_quat(c0, c1, c2, shift, sign))
        }
        3 => {
            // THREECOMP24: 3 bytes
            let b = cur.bytes(3)?;
            let bits: u32 = (b[0] as u32) | ((b[1] as u32) << 8) | ((b[2] as u32) << 16);
            let r0 = (bits & 0x7F) as i32;
            let r1 = ((bits >> 7) & 0x7F) as i32;
            let r2 = ((bits >> 14) & 0x7F) as i32;
            let shift = ((bits >> 21) & 0x3) as usize;
            let sign = ((bits >> 23) & 0x1) != 0;

            let scale = SQRT_2 / 126.0;
            let c0 = ((r0 - 63) as f32) * scale;
            let c1 = ((r1 - 63) as f32) * scale;
            let c2 = ((r2 - 63) as f32) * scale;
            Ok(reconstruct_quat(c0, c1, c2, shift, sign))
        }
        5 => {
            // UNCOMPRESSED: 16 bytes
            let x = cur.f32()?;
            let y = cur.f32()?;
            let z = cur.f32()?;
            let w = cur.f32()?;
            Ok(Quat::new(x, y, z, w).normalize())
        }
        other => bail!("Unsupported Havok quaternion quantization type {}", other),
    }
}

#[inline]
fn reconstruct_quat(c0: f32, c1: f32, c2: f32, shift: usize, sign: bool) -> Quat {
    let rem_sq = (1.0 - (c0 * c0 + c1 * c1 + c2 * c2)).max(0.0);
    let rem = if sign { -rem_sq.sqrt() } else { rem_sq.sqrt() };
    let mut q = [0.0f32; 4];
    let vals = [c0, c1, c2];
    let mut vi = 0;
    for i in 0..4 {
        if i == shift {
            q[i] = rem;
        } else {
            q[i] = vals[vi];
            vi += 1;
        }
    }
    Quat::new(q[0], q[1], q[2], q[3]).normalize()
}

fn find_span(n: usize, p: usize, u: f32, knots: &[u8]) -> usize {
    if n <= 1 || knots.len() <= n || p >= n {
        return p.min(n.saturating_sub(1));
    }
    if !u.is_finite() {
        return p;
    }
    let u_min = knots[p] as f32;
    let u_max = knots[n] as f32;
    if u >= u_max {
        return n - 1;
    }
    if u <= u_min {
        return p;
    }
    let mut low = p;
    let mut high = n;
    let mut mid = low + (high - low) / 2;
    for _ in 0..64 {
        if mid + 1 >= knots.len() {
            return n - 1;
        }
        let km = knots[mid] as f32;
        let km1 = knots[mid + 1] as f32;
        if u >= km && u < km1 {
            break;
        }
        if high <= low + 1 {
            break;
        }
        if u < km {
            high = mid;
        } else {
            low = mid;
        }
        let next_mid = low + (high - low) / 2;
        if next_mid == mid {
            break;
        }
        mid = next_mid;
    }
    mid.clamp(p, n - 1)
}

fn bspline_basis(span: usize, u: f32, p: usize, knots: &[u8]) -> [f32; 8] {
    let mut n = [0.0f32; 8];
    let mut left = [0.0f32; 8];
    let mut right = [0.0f32; 8];
    n[0] = 1.0;
    if span + p >= knots.len() || span + 1 < p {
        return n;
    }
    for j in 1..=p {
        left[j] = u - (knots[span + 1 - j] as f32);
        right[j] = (knots[span + j] as f32) - u;
        let mut saved = 0.0f32;
        for r in 0..j {
            let denom = right[r + 1] + left[j - r];
            let temp = if denom.abs() > 1e-8 { n[r] / denom } else { 0.0 };
            n[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        n[j] = saved;
    }
    n
}

fn eval_bspline_scalar(p: usize, knots: &[u8], ctrl: &[f32], u: f32) -> f32 {
    let n = ctrl.len();
    if n == 0 {
        return 0.0;
    }
    if n == 1 || p == 0 {
        return ctrl[0];
    }
    let p = p.min(7).min(n - 1);
    let span = find_span(n, p, u, knots);
    let basis = bspline_basis(span, u, p, knots);
    let mut sum = 0.0f32;
    for i in 0..=p {
        let idx = (span + i).saturating_sub(p).min(n - 1);
        sum += basis[i] * ctrl[idx];
    }
    sum
}

fn eval_bspline_quat(p: usize, knots: &[u8], ctrl: &[Quat], u: f32) -> Quat {
    let n = ctrl.len();
    if n == 0 {
        return Quat::IDENTITY;
    }
    if n == 1 || p == 0 {
        return ctrl[0];
    }
    let p = p.min(7).min(n - 1);
    let span = find_span(n, p, u, knots);
    let basis = bspline_basis(span, u, p, knots);
    let mut x = 0.0f32;
    let mut y = 0.0f32;
    let mut z = 0.0f32;
    let mut w = 0.0f32;
    for i in 0..=p {
        let idx = (span + i).saturating_sub(p).min(n - 1);
        let q = ctrl[idx];
        x += basis[i] * q.x;
        y += basis[i] * q.y;
        z += basis[i] * q.z;
        w += basis[i] * q.w;
    }
    Quat::new(x, y, z, w).normalize()
}
