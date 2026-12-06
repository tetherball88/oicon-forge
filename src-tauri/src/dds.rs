use anyhow::{Context, Result};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

/// Write an RGBA8 image as a 128x128 (or any multiple-of-4) DXT5 (BC3) DDS file with 1 mipmap,
/// matching OStim's exact icon format.
pub fn write_dds_dxt5(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path).with_context(|| format!("Failed to create {}", path.display()))?;
    let mut w = BufWriter::new(file);

    let blocks_x = (width + 3) / 4;
    let blocks_y = (height + 3) / 4;
    let linear_size = blocks_x * blocks_y * 16;

    // Magic "DDS "
    w.write_all(b"DDS ")?;
    // DDS_HEADER (124 bytes)
    w.write_all(&124u32.to_le_bytes())?; // dwSize
    // DDSD_CAPS | DDSD_HEIGHT | DDSD_WIDTH | DDSD_PIXELFORMAT | DDSD_LINEARSIZE
    let flags: u32 = 0x1 | 0x2 | 0x4 | 0x1000 | 0x80000;
    w.write_all(&flags.to_le_bytes())?;
    w.write_all(&height.to_le_bytes())?;
    w.write_all(&width.to_le_bytes())?;
    w.write_all(&linear_size.to_le_bytes())?; // dwPitchOrLinearSize
    w.write_all(&0u32.to_le_bytes())?; // dwDepth
    w.write_all(&1u32.to_le_bytes())?; // dwMipMapCount = 1
    w.write_all(&[0u8; 44])?; // dwReserved1[11]

    // DDS_PIXELFORMAT (32 bytes)
    w.write_all(&32u32.to_le_bytes())?; // dwSize
    w.write_all(&0x4u32.to_le_bytes())?; // DDPF_FOURCC
    w.write_all(b"DXT5")?; // dwFourCC
    w.write_all(&[0u8; 20])?; // rgb bit count + masks

    // dwCaps = DDSCAPS_TEXTURE (0x1000)
    w.write_all(&0x1000u32.to_le_bytes())?;
    w.write_all(&[0u8; 16])?; // dwCaps2..4 + dwReserved2

    // Encode each 4x4 block as BC3 (DXT5)
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let mut block = [[0u8; 4]; 16];
            for py in 0..4 {
                let sy = (by * 4 + py).min(height - 1);
                for px in 0..4 {
                    let sx = (bx * 4 + px).min(width - 1);
                    let idx = ((sy * width + sx) * 4) as usize;
                    block[(py * 4 + px) as usize] = [
                        rgba[idx],
                        rgba[idx + 1],
                        rgba[idx + 2],
                        rgba[idx + 3],
                    ];
                }
            }
            let encoded = encode_dxt5_block(&block);
            w.write_all(&encoded)?;
        }
    }

    w.flush()?;
    Ok(())
}

/// Atomically write an RGBA8 image as a DXT5 DDS file by writing to a sibling temporary file
/// and renaming it into place, preventing in-game readers (Scaleform / PrismaUI) from ever
/// observing a partially written texture.
pub fn write_dds_dxt5_atomic(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        "{}.tmp.{}.{}",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("icon"),
        std::process::id(),
        seq
    );
    let tmp_path = path.with_file_name(tmp_name);
    if let Err(e) = write_dds_dxt5(&tmp_path, width, height, rgba) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }

    // Retry briefly on transient Windows sharing violations (Defender / MO2 USVFS / UI reader)
    // before ever touching the existing destination file.
    let mut last_err = None;
    for attempt in 0..5 {
        match std::fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(15 * (attempt + 1) as u64));
                }
            }
        }
    }

    let _ = std::fs::remove_file(path);
    if let Err(e2) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(anyhow::anyhow!(
            "Failed to finalize DDS {} ({}; retry: {})",
            path.display(),
            last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "unknown error".to_string()),
            e2
        ));
    }
    Ok(())
}

fn encode_dxt5_block(pixels: &[[u8; 4]; 16]) -> [u8; 16] {
    let mut out = [0u8; 16];

    // --- Alpha block (8 bytes) ---
    let mut a_min = 255u8;
    let mut a_max = 0u8;
    for p in pixels {
        a_min = a_min.min(p[3]);
        a_max = a_max.max(p[3]);
    }
    out[0] = a_max;
    out[1] = a_min;
    if a_max == a_min {
        // All indices 0
        out[2..8].fill(0);
    } else {
        let mut a_bits: u64 = 0;
        let span = (a_max - a_min) as f32;
        for (i, p) in pixels.iter().enumerate() {
            let t = ((p[3] - a_min) as f32 / span * 7.0).round() as u8;
            // DXT5 8-alpha palette: 0=a_max, 1=a_min, 2..7 = interpolated from max down to min
            let code: u64 = match t {
                7 => 0,
                0 => 1,
                v => (8 - v) as u64,
            };
            a_bits |= code << (i * 3);
        }
        for k in 0..6 {
            out[2 + k] = ((a_bits >> (k * 8)) & 0xFF) as u8;
        }
    }

    // --- Color block (8 bytes, BC1/DXT1) ---
    // Bounding-box endpoints with slight inset for higher quality
    let mut r_min = 255u8;
    let mut g_min = 255u8;
    let mut b_min = 255u8;
    let mut r_max = 0u8;
    let mut g_max = 0u8;
    let mut b_max = 0u8;
    for p in pixels {
        r_min = r_min.min(p[0]);
        g_min = g_min.min(p[1]);
        b_min = b_min.min(p[2]);
        r_max = r_max.max(p[0]);
        g_max = g_max.max(p[1]);
        b_max = b_max.max(p[2]);
    }
    let inset_r = (r_max - r_min) >> 4;
    let inset_g = (g_max - g_min) >> 4;
    let inset_b = (b_max - b_min) >> 4;
    let c0_rgb = [
        r_max.saturating_sub(inset_r),
        g_max.saturating_sub(inset_g),
        b_max.saturating_sub(inset_b),
    ];
    let c1_rgb = [
        r_min.saturating_add(inset_r),
        g_min.saturating_add(inset_g),
        b_min.saturating_add(inset_b),
    ];

    let mut c0 = pack_rgb565(c0_rgb[0], c0_rgb[1], c0_rgb[2]);
    let mut c1 = pack_rgb565(c1_rgb[0], c1_rgb[1], c1_rgb[2]);
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }

    let p0 = unpack_rgb565(c0);
    let p1 = unpack_rgb565(c1);
    let palette: [[i32; 3]; 4] = if c0 > c1 {
        [
            p0,
            p1,
            [
                (2 * p0[0] + p1[0]) / 3,
                (2 * p0[1] + p1[1]) / 3,
                (2 * p0[2] + p1[2]) / 3,
            ],
            [
                (p0[0] + 2 * p1[0]) / 3,
                (p0[1] + 2 * p1[1]) / 3,
                (p0[2] + 2 * p1[2]) / 3,
            ],
        ]
    } else {
        [
            p0,
            p1,
            [(p0[0] + p1[0]) / 2, (p0[1] + p1[1]) / 2, (p0[2] + p1[2]) / 2],
            [0, 0, 0],
        ]
    };

    let mut indices = 0u32;
    let n_entries = if c0 > c1 { 4 } else { 3 };
    for (i, p) in pixels.iter().enumerate() {
        let mut best_idx = 0u32;
        let mut best_dist = i32::MAX;
        for (ci, pal) in palette.iter().take(n_entries).enumerate() {
            let dr = p[0] as i32 - pal[0];
            let dg = p[1] as i32 - pal[1];
            let db = p[2] as i32 - pal[2];
            let dist = dr * dr + dg * dg + db * db;
            if dist < best_dist {
                best_dist = dist;
                best_idx = ci as u32;
            }
        }
        indices |= best_idx << (i * 2);
    }

    out[8..10].copy_from_slice(&c0.to_le_bytes());
    out[10..12].copy_from_slice(&c1.to_le_bytes());
    out[12..16].copy_from_slice(&indices.to_le_bytes());
    out
}

#[inline]
fn pack_rgb565(r: u8, g: u8, b: u8) -> u16 {
    (((r as u16) >> 3) << 11) | (((g as u16) >> 2) << 5) | ((b as u16) >> 3)
}

#[inline]
fn unpack_rgb565(c: u16) -> [i32; 3] {
    let r = ((c >> 11) & 0x1F) as i32;
    let g = ((c >> 5) & 0x3F) as i32;
    let b = (c & 0x1F) as i32;
    [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)]
}

pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path).with_context(|| format!("Failed to create {}", path.display()))?;
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    Ok(())
}

/// Peek a DDS file's header `(width, height, format_label)` by reading only the first 128 bytes.
pub fn peek_dds_header(path: &Path) -> Result<(u32, u32, String)> {
    use std::io::Read;
    let mut file = File::open(path).with_context(|| format!("Failed to open DDS {}", path.display()))?;
    let mut hdr = [0u8; 128];
    file.read_exact(&mut hdr)
        .with_context(|| format!("Truncated DDS header in {}", path.display()))?;
    if &hdr[0..4] != b"DDS " {
        anyhow::bail!("Invalid DDS magic in {}", path.display());
    }
    let height = u32::from_le_bytes(hdr[12..16].try_into()?);
    let width = u32::from_le_bytes(hdr[16..20].try_into()?);
    let pf_flags = u32::from_le_bytes(hdr[80..84].try_into()?);
    let fmt = if (pf_flags & 0x4) != 0 {
        String::from_utf8_lossy(&hdr[84..88]).trim().to_string()
    } else if (pf_flags & 0x40) != 0 {
        let bits = u32::from_le_bytes(hdr[88..92].try_into()?);
        format!("RGB{}", bits)
    } else {
        "UNKNOWN".to_string()
    };
    Ok((width, height, fmt))
}

/// Decode a DDS file (`DXT5`/BC3, `DXT1`/BC1, or uncompressed 32-bit RGBA/BGRA) to RGBA8.
pub fn read_dds_rgba(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let data = std::fs::read(path).with_context(|| format!("Failed to read DDS {}", path.display()))?;
    decode_dds_rgba_bytes(&data, &path.display().to_string())
}

/// Decode raw DDS bytes (`DXT5`/BC3, `DXT1`/BC1, or uncompressed 32-bit RGBA/BGRA) to RGBA8.
pub fn decode_dds_rgba_bytes(data: &[u8], label: &str) -> Result<(u32, u32, Vec<u8>)> {
    if data.len() < 128 || &data[0..4] != b"DDS " {
        anyhow::bail!("Invalid DDS header in {}", label);
    }
    let height = u32::from_le_bytes(data[12..16].try_into()?);
    let width = u32::from_le_bytes(data[16..20].try_into()?);
    let pf_flags = u32::from_le_bytes(data[80..84].try_into()?);
    let fourcc = &data[84..88];

    if (pf_flags & 0x4) != 0 && fourcc == b"DXT5" {
        let blocks_x = (width + 3) / 4;
        let blocks_y = (height + 3) / 4;
        let expected = 128 + (blocks_x * blocks_y * 16) as usize;
        if data.len() < expected {
            anyhow::bail!("Truncated DXT5 DDS pixel data in {}", label);
        }

        let mut rgba = vec![0u8; (width * height * 4) as usize];
        let mut off = 128usize;
        for by in 0..blocks_y {
            for bx in 0..blocks_x {
                let blk = &data[off..off + 16];
                off += 16;

                let a0 = blk[0] as u32;
                let a1 = blk[1] as u32;
                let mut apal = [0u8; 8];
                apal[0] = a0 as u8;
                apal[1] = a1 as u8;
                if a0 > a1 {
                    for k in 1..=6 {
                        apal[1 + k] = (((7 - k as u32) * a0 + (k as u32) * a1 + 3) / 7) as u8;
                    }
                } else {
                    for k in 1..=4 {
                        apal[1 + k] = (((5 - k as u32) * a0 + (k as u32) * a1 + 2) / 5) as u8;
                    }
                    apal[6] = 0;
                    apal[7] = 255;
                }
                let mut abits: u64 = 0;
                for k in 0..6 {
                    abits |= (blk[2 + k] as u64) << (k * 8);
                }

                let c0 = u16::from_le_bytes([blk[8], blk[9]]);
                let c1 = u16::from_le_bytes([blk[10], blk[11]]);
                let p0 = unpack_rgb565(c0);
                let p1 = unpack_rgb565(c1);
                let cpal: [[u8; 3]; 4] = if c0 > c1 {
                    [
                        [p0[0] as u8, p0[1] as u8, p0[2] as u8],
                        [p1[0] as u8, p1[1] as u8, p1[2] as u8],
                        [
                            ((2 * p0[0] + p1[0] + 1) / 3) as u8,
                            ((2 * p0[1] + p1[1] + 1) / 3) as u8,
                            ((2 * p0[2] + p1[2] + 1) / 3) as u8,
                        ],
                        [
                            ((p0[0] + 2 * p1[0] + 1) / 3) as u8,
                            ((p0[1] + 2 * p1[1] + 1) / 3) as u8,
                            ((p0[2] + 2 * p1[2] + 1) / 3) as u8,
                        ],
                    ]
                } else {
                    [
                        [p0[0] as u8, p0[1] as u8, p0[2] as u8],
                        [p1[0] as u8, p1[1] as u8, p1[2] as u8],
                        [
                            ((p0[0] + p1[0]) / 2) as u8,
                            ((p0[1] + p1[1]) / 2) as u8,
                            ((p0[2] + p1[2]) / 2) as u8,
                        ],
                        [0, 0, 0],
                    ]
                };
                let cbits = u32::from_le_bytes([blk[12], blk[13], blk[14], blk[15]]);

                for py in 0..4 {
                    let dy = by * 4 + py;
                    if dy >= height {
                        continue;
                    }
                    for px in 0..4 {
                        let dx = bx * 4 + px;
                        if dx >= width {
                            continue;
                        }
                        let pi = (py * 4 + px) as usize;
                        let ai = ((abits >> (pi * 3)) & 0x7) as usize;
                        let ci = ((cbits >> (pi * 2)) & 0x3) as usize;
                        let dst = ((dy * width + dx) * 4) as usize;
                        rgba[dst] = cpal[ci][0];
                        rgba[dst + 1] = cpal[ci][1];
                        rgba[dst + 2] = cpal[ci][2];
                        rgba[dst + 3] = apal[ai];
                    }
                }
            }
        }
        return Ok((width, height, rgba));
    }

    if (pf_flags & 0x4) != 0 && fourcc == b"DXT1" {
        let blocks_x = (width + 3) / 4;
        let blocks_y = (height + 3) / 4;
        let expected = 128 + (blocks_x * blocks_y * 8) as usize;
        if data.len() < expected {
            anyhow::bail!("Truncated DXT1 DDS pixel data in {}", label);
        }
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        let mut off = 128usize;
        for by in 0..blocks_y {
            for bx in 0..blocks_x {
                let blk = &data[off..off + 8];
                off += 8;
                let c0 = u16::from_le_bytes([blk[0], blk[1]]);
                let c1 = u16::from_le_bytes([blk[2], blk[3]]);
                let p0 = unpack_rgb565(c0);
                let p1 = unpack_rgb565(c1);
                let cpal: [[u8; 4]; 4] = if c0 > c1 {
                    [
                        [p0[0] as u8, p0[1] as u8, p0[2] as u8, 255],
                        [p1[0] as u8, p1[1] as u8, p1[2] as u8, 255],
                        [
                            ((2 * p0[0] + p1[0] + 1) / 3) as u8,
                            ((2 * p0[1] + p1[1] + 1) / 3) as u8,
                            ((2 * p0[2] + p1[2] + 1) / 3) as u8,
                            255,
                        ],
                        [
                            ((p0[0] + 2 * p1[0] + 1) / 3) as u8,
                            ((p0[1] + 2 * p1[1] + 1) / 3) as u8,
                            ((p0[2] + 2 * p1[2] + 1) / 3) as u8,
                            255,
                        ],
                    ]
                } else {
                    [
                        [p0[0] as u8, p0[1] as u8, p0[2] as u8, 255],
                        [p1[0] as u8, p1[1] as u8, p1[2] as u8, 255],
                        [
                            ((p0[0] + p1[0]) / 2) as u8,
                            ((p0[1] + p1[1]) / 2) as u8,
                            ((p0[2] + p1[2]) / 2) as u8,
                            255,
                        ],
                        [0, 0, 0, 0],
                    ]
                };
                let cbits = u32::from_le_bytes([blk[4], blk[5], blk[6], blk[7]]);
                for py in 0..4 {
                    let dy = by * 4 + py;
                    if dy >= height {
                        continue;
                    }
                    for px in 0..4 {
                        let dx = bx * 4 + px;
                        if dx >= width {
                            continue;
                        }
                        let pi = (py * 4 + px) as usize;
                        let ci = ((cbits >> (pi * 2)) & 0x3) as usize;
                        let dst = ((dy * width + dx) * 4) as usize;
                        rgba[dst..dst + 4].copy_from_slice(&cpal[ci]);
                    }
                }
            }
        }
        return Ok((width, height, rgba));
    }

    if (pf_flags & 0x40) != 0 {
        let bits = u32::from_le_bytes(data[88..92].try_into()?);
        let r_mask = u32::from_le_bytes(data[92..96].try_into()?);
        let g_mask = u32::from_le_bytes(data[96..100].try_into()?);
        let b_mask = u32::from_le_bytes(data[100..104].try_into()?);
        let a_mask = u32::from_le_bytes(data[104..108].try_into()?);
        if bits == 32 {
            let expected = 128 + (width * height * 4) as usize;
            if data.len() < expected {
                anyhow::bail!("Truncated 32-bit DDS pixel data in {}", label);
            }
            let extract = |px: u32, mask: u32, default_v: u8| -> u8 {
                if mask == 0 {
                    return default_v;
                }
                let shift = mask.trailing_zeros();
                let max_v = mask >> shift;
                let v = (px & mask) >> shift;
                if max_v == 255 {
                    v as u8
                } else {
                    ((v * 255 + max_v / 2) / max_v.max(1)) as u8
                }
            };
            let mut rgba = vec![0u8; (width * height * 4) as usize];
            for i in 0..(width * height) as usize {
                let off = 128 + i * 4;
                let px = u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
                rgba[i * 4] = extract(px, r_mask, 0);
                rgba[i * 4 + 1] = extract(px, g_mask, 0);
                rgba[i * 4 + 2] = extract(px, b_mask, 0);
                rgba[i * 4 + 3] = extract(px, a_mask, 255);
            }
            return Ok((width, height, rgba));
        }
    }

    anyhow::bail!(
        "Unsupported DDS format (flags=0x{:x}, FourCC={:?}) in {}",
        pf_flags,
        fourcc,
        label
    )
}

/// Decode a DDS file (DXT5/DXT1/RGBA32) back to RGBA8 for direct UI thumbnail previews.
pub fn read_dds_dxt5(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    read_dds_rgba(path)
}
