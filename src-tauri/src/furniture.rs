use crate::animobj::{load_animobj_nif_bytes, StaticShape};
use crate::hkx::{Quat, Vec3};
use crate::nif::{BodyZone, PosedMesh};
use anyhow::{anyhow, bail, Context, Result};
use flate2::read::ZlibDecoder;
use lz4_flex::frame::FrameDecoder as Lz4FrameDecoder;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/* ========================================================================== */
/* Pure-Rust Skyrim SE (v105) & LE (v104) BSA Archive Reader                  */
/* ========================================================================== */

#[derive(Debug, Clone, Copy)]
struct BsaFileEntry {
    offset: u64,
    raw_size: u32,
}

/// Lightweight read-only index of a Skyrim `.bsa` archive (`Skyrim - Meshes0.bsa` / `Meshes1.bsa`).
pub struct BsaArchive {
    path: PathBuf,
    version: u32,
    default_compressed: bool,
    embed_file_names: bool,
    /// Lowercase normalized path (backslashes, e.g. `meshes\furniture\common\commonchair01.nif`) -> entry
    entries: HashMap<String, BsaFileEntry>,
}

impl BsaArchive {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_exts(path, &[".nif"])
    }

    pub fn open_with_exts(path: &Path, allowed_exts: &[&str]) -> Result<Self> {
        let mut f = File::open(path)
            .with_context(|| format!("Failed to open BSA {}", path.display()))?;
        let mut hdr = [0u8; 36];
        f.read_exact(&mut hdr)?;
        if &hdr[0..4] != b"BSA\0" {
            bail!("Invalid BSA magic in {}", path.display());
        }
        let version = u32::from_le_bytes(hdr[4..8].try_into()?);
        let dir_offset = u32::from_le_bytes(hdr[8..12].try_into()?) as u64;
        let archive_flags = u32::from_le_bytes(hdr[12..16].try_into()?);
        let folder_count = u32::from_le_bytes(hdr[16..20].try_into()?) as usize;
        let file_count = u32::from_le_bytes(hdr[20..24].try_into()?) as usize;
        let _total_folder_name_len = u32::from_le_bytes(hdr[24..28].try_into()?) as usize;
        let total_file_name_len = u32::from_le_bytes(hdr[28..32].try_into()?) as usize;

        if version != 104 && version != 105 {
            bail!("Unsupported BSA version {} in {}", version, path.display());
        }
        let has_dir_names = (archive_flags & 0x0001) != 0;
        let has_file_names = (archive_flags & 0x0002) != 0;
        let default_compressed = (archive_flags & 0x0004) != 0;
        let embed_file_names = (archive_flags & 0x0100) != 0;
        if !has_dir_names || !has_file_names {
            bail!("BSA missing directory or file names in {}", path.display());
        }

        f.seek(SeekFrom::Start(dir_offset))?;

        // Folder records: 24 bytes in v105 (SSE), 16 bytes in v104 (LE)
        let mut folder_file_counts = Vec::with_capacity(folder_count);
        if version == 105 {
            let mut buf = vec![0u8; folder_count * 24];
            f.read_exact(&mut buf)?;
            for i in 0..folder_count {
                let off = i * 24;
                let cnt = u32::from_le_bytes(buf[off + 8..off + 12].try_into()?) as usize;
                folder_file_counts.push(cnt);
            }
        } else {
            let mut buf = vec![0u8; folder_count * 16];
            f.read_exact(&mut buf)?;
            for i in 0..folder_count {
                let off = i * 16;
                let cnt = u32::from_le_bytes(buf[off + 8..off + 12].try_into()?) as usize;
                folder_file_counts.push(cnt);
            }
        }

        // File record blocks (folder name + cnt * 16-byte file records)
        let mut raw_folders: Vec<(String, Vec<BsaFileEntry>)> = Vec::with_capacity(folder_count);
        for &cnt in &folder_file_counts {
            let mut len_b = [0u8; 1];
            f.read_exact(&mut len_b)?;
            let flen = len_b[0] as usize;
            let mut name_buf = vec![0u8; flen];
            f.read_exact(&mut name_buf)?;
            let end = name_buf.iter().position(|&b| b == 0).unwrap_or(name_buf.len());
            let folder_name = String::from_utf8_lossy(&name_buf[..end])
                .replace('/', "\\")
                .to_ascii_lowercase();

            let mut fbuf = vec![0u8; cnt * 16];
            f.read_exact(&mut fbuf)?;
            let mut files = Vec::with_capacity(cnt);
            for j in 0..cnt {
                let fo = j * 16;
                let raw_size = u32::from_le_bytes(fbuf[fo + 8..fo + 12].try_into()?);
                let offset = u32::from_le_bytes(fbuf[fo + 12..fo + 16].try_into()?) as u64;
                files.push(BsaFileEntry { offset, raw_size });
            }
            raw_folders.push((folder_name, files));
        }

        // Null-terminated file name table
        let mut names_buf = vec![0u8; total_file_name_len];
        f.read_exact(&mut names_buf)?;
        let mut name_iter = names_buf.split(|&b| b == 0);

        let mut entries = HashMap::with_capacity(file_count);
        for (folder_name, files) in raw_folders {
            for entry in files {
                let Some(fn_bytes) = name_iter.next() else {
                    break;
                };
                let fname = String::from_utf8_lossy(fn_bytes).to_ascii_lowercase();
                if allowed_exts.is_empty() || allowed_exts.iter().any(|ext| fname.ends_with(ext)) {
                    let full = format!("{}\\{}", folder_name, fname);
                    entries.insert(full, entry);
                }
            }
        }

        Ok(Self {
            path: path.to_path_buf(),
            version,
            default_compressed,
            embed_file_names,
            entries,
        })
    }

    pub fn contains_file(&self, rel_path: &str) -> bool {
        let key = rel_path
            .trim_start_matches(|c| c == '\\' || c == '/')
            .replace('/', "\\")
            .to_ascii_lowercase();
        self.entries.contains_key(&key)
    }

    pub fn entry_paths(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(|s| s.as_str())
    }

    pub fn read_file(&self, rel_path: &str) -> Result<Option<Vec<u8>>> {
        let key = rel_path
            .trim_start_matches(|c| c == '\\' || c == '/')
            .replace('/', "\\")
            .to_ascii_lowercase();
        let Some(&entry) = self.entries.get(&key) else {
            return Ok(None);
        };
        let mut f = File::open(&self.path)?;
        f.seek(SeekFrom::Start(entry.offset))?;

        let toggled = (entry.raw_size & 0x4000_0000) != 0;
        let is_compressed = self.default_compressed ^ toggled;
        let mut remaining = (entry.raw_size & 0x3FFF_FFFF) as usize;

        if self.embed_file_names {
            let mut bstr_len = [0u8; 1];
            f.read_exact(&mut bstr_len)?;
            let skip = bstr_len[0] as usize;
            if skip > 0 {
                f.seek(SeekFrom::Current(skip as i64))?;
            }
            remaining = remaining.saturating_sub(1 + skip);
        }

        if !is_compressed {
            let mut out = vec![0u8; remaining];
            f.read_exact(&mut out)?;
            return Ok(Some(out));
        }

        if remaining < 4 {
            bail!("Truncated compressed BSA record for {}", rel_path);
        }
        let mut orig_sz_b = [0u8; 4];
        f.read_exact(&mut orig_sz_b)?;
        let orig_sz = u32::from_le_bytes(orig_sz_b) as usize;
        let mut comp = vec![0u8; remaining - 4];
        f.read_exact(&mut comp)?;

        let mut out = Vec::with_capacity(orig_sz);
        if self.version == 105 {
            let mut dec = Lz4FrameDecoder::new(comp.as_slice());
            dec.read_to_end(&mut out)
                .with_context(|| format!("LZ4 frame decode failed for {}", rel_path))?;
        } else {
            let mut dec = ZlibDecoder::new(comp.as_slice());
            dec.read_to_end(&mut out)
                .with_context(|| format!("Zlib decode failed for {}", rel_path))?;
        }
        Ok(Some(out))
    }
}

/* ========================================================================== */
/* Skyrim Furniture Mesh Loader + BSFurnitureMarkerNode + OStim Alignment     */
/* ========================================================================== */

#[derive(Debug, Clone, Copy)]
pub struct FurnitureMarker {
    pub offset: Vec3,
    pub heading: f32,
    pub anim_type: u16,
}

/// Canonical OStim furniture mesh already aligned into OStim's furniture-marker scene origin `(0, 0, 0)`.
#[derive(Debug, Clone)]
pub struct FurnitureMesh {
    pub shapes: Vec<StaticShape>,
    /// True for walls/wardrobes that stand behind the actors (used by auto-camera to avoid back-of-wall views).
    pub is_wall: bool,
}

/// Parse Steam's `libraryfolders.vdf` to discover all configured Steam library root folders.
fn discover_steam_library_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut vdf_candidates = vec![
        PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\libraryfolders.vdf"),
        PathBuf::from(r"C:\Program Files\Steam\steamapps\libraryfolders.vdf"),
    ];
    for drive in b'C'..=b'Z' {
        let d = drive as char;
        vdf_candidates.push(PathBuf::from(format!(r"{}:\Steam\steamapps\libraryfolders.vdf", d)));
        vdf_candidates.push(PathBuf::from(format!(r"{}:\SteamLibrary\steamapps\libraryfolders.vdf", d)));
        vdf_candidates.push(PathBuf::from(format!(r"{}:\Games\Steam\steamapps\libraryfolders.vdf", d)));
    }
    for vdf in vdf_candidates {
        if !vdf.is_file() {
            continue;
        }
        if let Some(steam_root) = vdf.parent().and_then(|p| p.parent()) {
            roots.push(steam_root.to_path_buf());
        }
        if let Ok(text) = fs::read_to_string(&vdf) {
            for line in text.lines() {
                let trimmed = line.trim();
                // Matches VDF lines like: `"path"   "E:\\SteamLibrary"`
                if let Some(rest) = trimmed.strip_prefix("\"path\"") {
                    let rest = rest.trim();
                    if let Some(inner) = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                        let unescaped = inner.replace("\\\\", "\\");
                        if !unescaped.is_empty() {
                            roots.push(PathBuf::from(unescaped));
                        }
                    }
                }
            }
        }
    }
    roots
}

/// Auto-detect Skyrim SE `Data/` directory containing `Skyrim - Meshes0.bsa`.
/// Checks MO2 Stock Game / Game Root neighbors, `ModOrganizer.ini` `gamePath`,
/// Steam `libraryfolders.vdf`, and standard Steam/GOG/Epic installation directories.
pub fn autodetect_skyrim_data_dir(mods_root: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    // 1. If `mods_root` itself is already Skyrim's `Data/` folder
    if !mods_root.as_os_str().is_empty() {
        candidates.push(mods_root.to_path_buf());
    }

    // 2. Sibling Stock Game / Game Root (Wabbajack / portable MO2) and ModOrganizer.ini `gamePath`
    if let Some(parent) = mods_root.parent() {
        candidates.push(parent.join("Stock Game").join("Data"));
        candidates.push(parent.join("Game Root").join("Data"));
        candidates.push(parent.join("Data"));
        let mo2_ini = parent.join("ModOrganizer.ini");
        if let Ok(text) = fs::read_to_string(&mo2_ini) {
            for line in text.lines() {
                let t = line.trim();
                if let Some((k, v)) = t.split_once('=') {
                    if k.trim().eq_ignore_ascii_case("gamePath") {
                        let raw = v
                            .trim()
                            .trim_matches('"')
                            .strip_prefix("@ByteArray(")
                            .and_then(|r| r.strip_suffix(')'))
                            .unwrap_or(v.trim().trim_matches('"'))
                            .replace("\\\\", "\\")
                            .replace('/', "\\");
                        if !raw.is_empty() {
                            let gp = PathBuf::from(raw);
                            candidates.push(gp.join("Data"));
                        }
                    }
                }
            }
        }
    }

    // 3. Steam libraries parsed from libraryfolders.vdf
    for lib in discover_steam_library_roots() {
        candidates.push(lib.join(r"steamapps\common\Skyrim Special Edition\Data"));
        candidates.push(lib.join(r"steamapps\common\SkyrimVR\Data"));
    }

    // 4. Generic Steam / GOG / Epic fallback locations across mounted drives
    for drive in b'C'..=b'Z' {
        let d = drive as char;
        for rel in [
            r"Program Files (x86)\Steam\steamapps\common\Skyrim Special Edition\Data",
            r"Program Files\Steam\steamapps\common\Skyrim Special Edition\Data",
            r"SteamLibrary\steamapps\common\Skyrim Special Edition\Data",
            r"Steam\steamapps\common\Skyrim Special Edition\Data",
            r"Games\Steam\steamapps\common\Skyrim Special Edition\Data",
            r"GOG Games\Skyrim Anniversary Edition\Data",
            r"GOG Games\Skyrim Special Edition\Data",
            r"Program Files (x86)\GOG Galaxy\Games\Skyrim Special Edition\Data",
            r"Program Files\Epic Games\SkyrimSpecialEdition\Data",
        ] {
            candidates.push(PathBuf::from(format!(r"{}:\{}", d, rel)));
        }
    }

    candidates
        .into_iter()
        .find(|d| d.join("Skyrim - Meshes0.bsa").is_file())
}

/// Thread-safe lazy loader & cache of aligned Skyrim vanilla furniture meshes for every OStim furniture type.
pub struct FurnitureMeshCache {
    skyrim_data_dir: Option<PathBuf>,
    mods_root: PathBuf,
    bsas: Mutex<Option<Vec<BsaArchive>>>,
    cache: Mutex<HashMap<String, Option<Arc<FurnitureMesh>>>>,
}

impl FurnitureMeshCache {
    pub fn new(skyrim_data_dir: Option<PathBuf>, mods_root: PathBuf) -> Self {
        Self {
            skyrim_data_dir,
            mods_root,
            bsas: Mutex::new(None),
            cache: Mutex::new(HashMap::new()),
        }
    }

    fn ensure_bsas_and_read(&self, rel_nif: &str) -> Option<Vec<u8>> {
        // 1. Check loose override under Skyrim Data/ first
        if let Some(ref data_dir) = self.skyrim_data_dir {
            let loose = data_dir.join(rel_nif);
            if loose.is_file() {
                if let Ok(b) = fs::read(&loose) {
                    return Some(b);
                }
            }
        }
        // 2. Read from Skyrim - Meshes0.bsa & Meshes1.bsa
        let mut guard = self.bsas.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let mut opened = Vec::new();
            let resolved_data = self
                .skyrim_data_dir
                .clone()
                .filter(|d| d.join("Skyrim - Meshes0.bsa").is_file())
                .or_else(|| autodetect_skyrim_data_dir(&self.mods_root));
            if let Some(dd) = resolved_data {
                for bsa_name in ["Skyrim - Meshes1.bsa", "Skyrim - Meshes0.bsa"] {
                    let p = dd.join(bsa_name);
                    if p.is_file() {
                        if let Ok(arc) = BsaArchive::open(&p) {
                            opened.push(arc);
                        }
                    }
                }
            }
            *guard = Some(opened);
        }
        if let Some(ref archives) = *guard {
            for bsa in archives {
                if let Ok(Some(bytes)) = bsa.read_file(rel_nif) {
                    return Some(bytes);
                }
            }
        }
        None
    }

    /// Resolve and cache the aligned Skyrim furniture mesh for an OStim `"furniture"` type string.
    pub fn get_for_type(&self, furn_type: &str) -> Option<Arc<FurnitureMesh>> {
        let key = normalize_furniture_type(furn_type);
        if key.is_empty() || key == "none" {
            return None;
        }
        if let Some(hit) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(key) {
            return hit.clone();
        }
        let loaded = self.build_furniture_mesh(key).map(Arc::new);
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.to_string(), loaded.clone());
        loaded
    }

    fn build_furniture_mesh(&self, key: &str) -> Option<FurnitureMesh> {
        // Wall uses a clean slim timber-framed architectural panel so it reads crisply at 128px
        if key == "wall" {
            return Some(build_procedural_wall_mesh());
        }

        // Canonical Skyrim SE mesh candidates + OStim furniture-type alignment spec
        // (derived directly from OStim Standalone `SKSE/Plugins/OStim/furniture types/*.json`).
        struct FurnSpec {
            nifs: &'static [&'static str],
            ignore_mx: bool,
            ignore_my: bool,
            ignore_mz: bool,
            /// OStim scene offset relative to furniture marker (x, y, z)
            ostim_off: [f32; 3],
            /// OStim scene rotation around Z in radians relative to furniture marker
            ostim_rot: f32,
            /// Fallback marker offset if NIF has no BSFurnitureMarkerNode (e.g. clutter tables/shelves)
            fallback_scene_pos: [f32; 3],
            fallback_scene_rot: f32,
            is_wall: bool,
        }

        let spec = match key {
            "chair" => FurnSpec {
                nifs: &[
                    r"meshes\furniture\noble\noblechair01.nif",
                    r"meshes\furniture\common\commonchair01.nif",
                ],
                ignore_mx: false,
                ignore_my: false,
                ignore_mz: true,
                ostim_off: [0.0, 0.0, 0.0],
                ostim_rot: 0.0,
                fallback_scene_pos: [0.0, 0.0, 0.0],
                fallback_scene_rot: 0.0,
                is_wall: false,
            },
            "bench" => FurnSpec {
                nifs: &[
                    r"meshes\furniture\common\commonbench01.nif",
                    r"meshes\furniture\noble\noblebench01.nif",
                ],
                ignore_mx: true,
                ignore_my: false,
                ignore_mz: true,
                ostim_off: [0.0, 0.0, 0.0],
                ostim_rot: 0.0,
                fallback_scene_pos: [0.0, 0.0, 0.0],
                fallback_scene_rot: 0.0,
                is_wall: false,
            },
            "bed" | "doublebed" => FurnSpec {
                nifs: &[
                    r"meshes\furniture\common\commonbeddouble01.nif",
                    r"meshes\furniture\noble\noblebeddouble01.nif",
                ],
                ignore_mx: true,
                ignore_my: false,
                ignore_mz: false,
                ostim_off: [0.0, 35.0, 3.0],
                ostim_rot: std::f32::consts::PI,
                fallback_scene_pos: [0.0, 35.0, 3.0],
                fallback_scene_rot: std::f32::consts::PI,
                is_wall: false,
            },
            "singlebed" => FurnSpec {
                nifs: &[
                    r"meshes\furniture\common\commonbed01.nif",
                    r"meshes\furniture\noble\noblebedsingle01.nif",
                ],
                ignore_mx: true,
                ignore_my: false,
                ignore_mz: false,
                ostim_off: [0.0, 35.0, 3.0],
                ostim_rot: std::f32::consts::PI,
                fallback_scene_pos: [0.0, 35.0, 3.0],
                fallback_scene_rot: std::f32::consts::PI,
                is_wall: false,
            },
            "bedroll" => FurnSpec {
                nifs: &[
                    r"meshes\furniture\bedroll\bedroll01.nif",
                    r"meshes\furniture\bedroll\bedrollground.nif",
                ],
                ignore_mx: true,
                ignore_my: false,
                ignore_mz: false,
                ostim_off: [0.0, 0.0, 0.0],
                ostim_rot: std::f32::consts::PI,
                fallback_scene_pos: [0.0, 0.0, 0.0],
                fallback_scene_rot: std::f32::consts::PI,
                is_wall: false,
            },
            "table" => FurnSpec {
                nifs: &[
                    r"meshes\clutter\common\commontablesquare01.nif",
                    r"meshes\clutter\common\commontablethin01.nif",
                ],
                ignore_mx: false,
                ignore_my: false,
                ignore_mz: false,
                ostim_off: [0.0, 0.0, 0.0],
                ostim_rot: 0.0,
                // Static table NIFs lack a BSFurnitureMarkerNode; in Skyrim + OStim, table markers
                // (`alchemytable` Y_min=+18.3, `enchantingtable` Y_min=+16.7, `TableLeanMarker`)
                // place the table front edge at Y ≈ +17.5 in front of the standing actor origin.
                // Actual Y shift is computed dynamically from the loaded NIF's `min_y` below.
                fallback_scene_pos: [0.0, -63.3, 0.0],
                fallback_scene_rot: 0.0,
                is_wall: false,
            },
            "alchemytable" => FurnSpec {
                nifs: &[
                    r"meshes\furniture\alchemyworkbench.nif",
                    r"meshes\furniture\alchemyworkstation.nif",
                    r"meshes\furniture\workbenches\alchemyworkstation01.nif",
                ],
                ignore_mx: false,
                ignore_my: false,
                ignore_mz: false,
                ostim_off: [0.0, 0.0, 0.0],
                ostim_rot: 0.0,
                fallback_scene_pos: [0.0, -34.0, 0.0],
                fallback_scene_rot: 0.0,
                is_wall: false,
            },
            "enchantingtable" => FurnSpec {
                nifs: &[
                    r"meshes\furniture\enchantingworkbench.nif",
                    r"meshes\furniture\enchantingworkstation.nif",
                    r"meshes\furniture\workbenches\enchantingworkstation01.nif",
                ],
                ignore_mx: false,
                ignore_my: false,
                ignore_mz: false,
                ostim_off: [0.0, 0.0, 0.0],
                ostim_rot: 0.0,
                fallback_scene_pos: [0.0, -34.0, 0.0],
                fallback_scene_rot: 0.0,
                is_wall: false,
            },
            "shelf" => FurnSpec {
                nifs: &[
                    r"meshes\clutter\common\commonshelf01.nif",
                    r"meshes\clutter\common\commonshelf04open.nif",
                ],
                ignore_mx: false,
                ignore_my: false,
                ignore_mz: false,
                ostim_off: [0.0, 0.0, 0.0],
                ostim_rot: 0.0,
                // Static shelves (`OStimShelfList` 0xDA0) have no BSFurnitureMarkerNode and
                // `shelf.json` defines zero offset, so OStim places scenes at the NIF's `(0, 0, 0)`.
                fallback_scene_pos: [0.0, 0.0, 0.0],
                fallback_scene_rot: 0.0,
                is_wall: true,
            },
            "cookingpot" => FurnSpec {
                nifs: &[
                    r"meshes\furniture\firespitcooking.nif",
                    r"meshes\furniture\largecookingpot.nif",
                    r"meshes\clutter\cookingspitfarmhouse01.nif",
                ],
                ignore_mx: false,
                ignore_my: false,
                ignore_mz: false,
                ostim_off: [0.0, 0.0, 0.0],
                ostim_rot: 0.0,
                fallback_scene_pos: [0.0, -34.0, 0.0],
                fallback_scene_rot: 0.0,
                is_wall: false,
            },
            "wardrobe" => FurnSpec {
                nifs: &[
                    r"meshes\clutter\common\wardrobe01.nif",
                    r"meshes\furniture\noble\noblewardrobe01.nif",
                ],
                ignore_mx: false,
                ignore_my: false,
                ignore_mz: false,
                ostim_off: [0.0, -33.0, 0.0],
                ostim_rot: std::f32::consts::PI,
                fallback_scene_pos: [0.0, -33.0, 0.0],
                fallback_scene_rot: std::f32::consts::PI,
                is_wall: true,
            },
            _ => return None,
        };

        let mut nif_bytes = None;
        for &rel in spec.nifs {
            if let Some(b) = self.ensure_bsas_and_read(rel) {
                nif_bytes = Some(b);
                break;
            }
        }
        let nif_bytes = nif_bytes?;
        let parsed = load_animobj_nif_bytes(&nif_bytes, None).ok()?;
        if parsed.shapes.is_empty() {
            return None;
        }

        // Compute OStim's furniture-space scene origin `(scene_pos, scene_yaw)` using BSFurnitureMarkerNode
        let markers = parse_furniture_markers(&nif_bytes);
        let (scene_pos, scene_yaw) = if let Some(m) = markers.first() {
            let mx = if spec.ignore_mx { 0.0 } else { m.offset.x };
            let my = if spec.ignore_my { 0.0 } else { m.offset.y };
            let mz = if spec.ignore_mz { 0.0 } else { m.offset.z };
            // OStim places the scene at `marker_pos + rot_z(marker_heading) * ostim_off`?
            // Note: in OStim Standalone, `offsetX/Y/Z` and `rotation` are applied in furniture space.
            let yaw = m.heading + spec.ostim_rot;
            let sp = Vec3::new(
                mx + spec.ostim_off[0],
                my + spec.ostim_off[1],
                mz + spec.ostim_off[2],
            );
            (sp, yaw)
        } else if key == "table" {
            // Align any static table NIF (vanilla square/thin or modded replacer) so its front
            // edge sits at Y = +17.5 — matching Skyrim's `alchemytable` (+18.3) and
            // `enchantingtable` (+16.7) BSFurnitureMarkerNode alignment.
            let min_y = parsed
                .shapes
                .iter()
                .flat_map(|sh| sh.vertices.iter().map(|v| v.y))
                .fold(f32::MAX, f32::min);
            let scene_y = if min_y.is_finite() {
                min_y - 17.5
            } else {
                spec.fallback_scene_pos[1]
            };
            (
                Vec3::new(spec.fallback_scene_pos[0], scene_y, spec.fallback_scene_pos[2]),
                spec.fallback_scene_rot,
            )
        } else {
            (
                Vec3::new(
                    spec.fallback_scene_pos[0],
                    spec.fallback_scene_pos[1],
                    spec.fallback_scene_pos[2],
                ),
                spec.fallback_scene_rot,
            )
        };

        // Invert `(scene_pos, scene_yaw)` so the furniture sits in OStim scene-origin coordinates!
        // Since `p_furn = scene_pos + rot_z(scene_yaw) * p_scene`,
        // `p_scene = rot_z(-scene_yaw) * (p_furn - scene_pos)`.
        let inv_rot = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), -scene_yaw);
        let shapes: Vec<StaticShape> = parsed
            .shapes
            .into_iter()
            .map(|sh| {
                let vertices = sh
                    .vertices
                    .into_iter()
                    .map(|v| inv_rot.rotate_vec3(v.sub(scene_pos)))
                    .collect();
                StaticShape {
                    vertices,
                    triangles: sh.triangles,
                }
            })
            .collect();

        Some(FurnitureMesh {
            shapes,
            is_wall: spec.is_wall,
        })
    }
}

/// Normalize any OStim furniture type / subtype string into one of our canonical mesh keys.
pub fn normalize_furniture_type(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "chair" => "chair",
        "bench" => "bench",
        "bed" => "bed",
        "doublebed" => "doublebed",
        "singlebed" => "singlebed",
        "bedroll" => "bedroll",
        "table" | "tableleanmarker" | "tableleanmarkerbbls" | "counter" => "table",
        "alchemytable" => "alchemytable",
        "enchantingtable" => "enchantingtable",
        "shelf" => "shelf",
        "cookingpot" => "cookingpot",
        "wall" => "wall",
        "wardrobe" | "wardrobethick" | "wardrobethin" => "wardrobe",
        _ => "",
    }
}

/// Pose a loaded `FurnitureMesh` into the scene coordinate frame, applying the inverse of the
/// OStim top-level scene `"offset"` `(sx, sy, sz, sr_deg)` so the furniture sits at the exact
/// in-game spot relative to actors whose HKX animations are at scene `(0, 0, 0)`.
pub fn pose_furniture_mesh(
    furn: &FurnitureMesh,
    scene_offset: [f32; 4],
    aid: usize,
    compute_normals: bool,
) -> Vec<PosedMesh> {
    // In OStim, `p_furn_scene = scene_off + rot_z(sr) * p_actor_local`
    // So in actor-local space, furniture vertices sit at `rot_z(-sr) * (v_furn - scene_off)`.
    // Wait: Skyrim/OStim Z rotation (`r` degrees) is clockwise in Gamebryo (`-r` CCW math)!
    let s_off = Vec3::new(scene_offset[0], scene_offset[1], scene_offset[2]);
    let inv_rot = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), scene_offset[3].to_radians());

    let mut out = Vec::with_capacity(furn.shapes.len());
    for shape in &furn.shapes {
        let nv = shape.vertices.len();
        let mut positions = Vec::with_capacity(nv);
        for &v in &shape.vertices {
            positions.push(inv_rot.rotate_vec3(v.sub(s_off)));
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
                *n = if len > 1e-8 {
                    n.scale(1.0 / len)
                } else {
                    Vec3::new(0.0, 0.0, 1.0)
                };
            }
            nrms
        } else {
            Vec::new()
        };
        out.push(PosedMesh {
            positions,
            normals,
            triangles: Arc::clone(&shape.triangles),
            actor_index: aid,
            is_prop: true,
            is_furniture: true,
            tri_zones: Arc::from([]),
            default_zone: BodyZone::Prop,
        });
    }
    out
}

/// Clean slim Skyrim architectural timber-framed wall panel at `Y = -28..-34` (behind OStim wall actors).
fn build_procedural_wall_mesh() -> FurnitureMesh {
    let mut verts = Vec::new();
    let mut tris = Vec::new();

    let mut add_box = |x0: f32, x1: f32, y0: f32, y1: f32, z0: f32, z1: f32| {
        let base = verts.len() as u32;
        verts.extend_from_slice(&[
            Vec3::new(x0, y0, z0),
            Vec3::new(x1, y0, z0),
            Vec3::new(x1, y1, z0),
            Vec3::new(x0, y1, z0),
            Vec3::new(x0, y0, z1),
            Vec3::new(x1, y0, z1),
            Vec3::new(x1, y1, z1),
            Vec3::new(x0, y1, z1),
        ]);
        let faces: [[u32; 3]; 12] = [
            // +Y front face (actor-facing)
            [3, 2, 6], [3, 6, 7],
            // -Y back face
            [0, 5, 1], [0, 4, 5],
            // -X left
            [0, 3, 7], [0, 7, 4],
            // +X right
            [1, 6, 2], [1, 5, 6],
            // +Z top
            [4, 7, 6], [4, 6, 5],
            // -Z bottom
            [0, 1, 2], [0, 2, 3],
        ];
        for [a, b, c] in faces {
            tris.push([base + a, base + b, base + c]);
        }
    };

    // Main wall slab behind actors (front surface at Y = -28, leaving clean clearance behind
    // leaning actors whose Spine2 sits around Y = -13..-16 and mesh back/hair reaches Y = -24..-26)
    add_box(-52.0, 52.0, -34.0, -28.0, 0.0, 148.0);
    // Timber side posts & baseboard/header beams for unmistakable Skyrim architectural wall readability
    add_box(-56.0, -48.0, -36.0, -26.5, 0.0, 152.0);
    add_box(48.0, 56.0, -36.0, -26.5, 0.0, 152.0);
    add_box(-56.0, 56.0, -36.0, -26.5, 0.0, 9.0);
    add_box(-56.0, 56.0, -36.0, -26.5, 142.0, 152.0);

    FurnitureMesh {
        shapes: vec![StaticShape {
            vertices: verts,
            triangles: Arc::from(tris),
        }],
        is_wall: true,
    }
}

/// Extract `BSFurnitureMarkerNode` positions from raw Skyrim SE NIF bytes.
pub fn parse_furniture_markers(d: &[u8]) -> Vec<FurnitureMarker> {
    let mut out = Vec::new();
    let Some(nl) = d.iter().position(|&b| b == b'\n') else {
        return out;
    };
    let mut pos = nl + 1;
    let Ok(_ver) = r_u32(d, &mut pos) else { return out };
    let Ok(_endian) = r_u8(d, &mut pos) else { return out };
    let Ok(_uver) = r_u32(d, &mut pos) else { return out };
    let Ok(nblk) = r_u32(d, &mut pos) else { return out };
    let nblk = nblk as usize;
    let Ok(bs_ver) = r_u32(d, &mut pos) else { return out };
    for _ in 0..3 {
        let Ok(l) = r_u8(d, &mut pos) else { return out };
        pos += l as usize;
    }
    if bs_ver == 130 {
        let Ok(l) = r_u8(d, &mut pos) else { return out };
        pos += l as usize;
    }
    let Ok(ntypes) = r_u16(d, &mut pos) else { return out };
    let mut types = Vec::with_capacity(ntypes as usize);
    for _ in 0..ntypes {
        let Ok(l) = r_u32(d, &mut pos) else { return out };
        let l = l as usize;
        if pos + l > d.len() {
            return out;
        }
        types.push(String::from_utf8_lossy(&d[pos..pos + l]).into_owned());
        pos += l;
    }
    let mut type_idxs = Vec::with_capacity(nblk);
    for _ in 0..nblk {
        let Ok(ti) = r_u16(d, &mut pos) else { return out };
        type_idxs.push(ti as usize);
    }
    let mut block_sizes = Vec::with_capacity(nblk);
    for _ in 0..nblk {
        let Ok(sz) = r_u32(d, &mut pos) else { return out };
        block_sizes.push(sz as usize);
    }
    let Ok(nstrs) = r_u32(d, &mut pos) else { return out };
    let Ok(_) = r_u32(d, &mut pos) else { return out };
    for _ in 0..nstrs {
        let Ok(l) = r_u32(d, &mut pos) else { return out };
        pos += l as usize;
    }
    let Ok(ngrp) = r_u32(d, &mut pos) else { return out };
    pos += (ngrp as usize) * 4;

    let mut cur = pos;
    for i in 0..nblk {
        let sz = block_sizes[i];
        if types.get(type_idxs[i]).map(|s| s.as_str()) == Some("BSFurnitureMarkerNode") {
            let mut p = cur;
            let bend = cur + sz;
            if let (Ok(_name_idx), Ok(n_pos)) = (r_i32(d, &mut p), r_u32(d, &mut p)) {
                let n_pos = n_pos as usize;
                // Skyrim (`bs_ver >= 83`) FurniturePosition is 24 bytes:
                // offset(12) + orientation(2) + pos_ref_1(1) + pos_ref_2(1) + heading(4) + anim_type(2) + entry_props(2)
                // Wait: some Skyrim NIFs store 20 bytes (no orientation/pos_refs: offset(12)+heading(4)+anim_type(2)+entry_props(2))!
                let stride = if n_pos > 0 && bend >= p {
                    (bend - p) / n_pos
                } else {
                    0
                };
                for _ in 0..n_pos {
                    if p + stride > bend || stride < 20 {
                        break;
                    }
                    let mut mp = p;
                    let Ok(x) = r_f32(d, &mut mp) else { break };
                    let Ok(y) = r_f32(d, &mut mp) else { break };
                    let Ok(z) = r_f32(d, &mut mp) else { break };
                    let (heading, anim_type) = if stride >= 24 {
                        mp += 4; // skip orientation(2) + pos_ref_1(1) + pos_ref_2(1)
                        let h = r_f32(d, &mut mp).unwrap_or(0.0);
                        let at = r_u16(d, &mut mp).unwrap_or(0);
                        (h, at)
                    } else {
                        let h = r_f32(d, &mut mp).unwrap_or(0.0);
                        let at = r_u16(d, &mut mp).unwrap_or(0);
                        (h, at)
                    };
                    out.push(FurnitureMarker {
                        offset: Vec3::new(x, y, z),
                        heading,
                        anim_type,
                    });
                    p += stride;
                }
            }
        }
        cur += sz;
    }
    out
}

#[inline]
fn r_u8(b: &[u8], pos: &mut usize) -> Result<u8> {
    let v = *b.get(*pos).ok_or_else(|| anyhow!("EOF u8"))?;
    *pos += 1;
    Ok(v)
}
#[inline]
fn r_u16(b: &[u8], pos: &mut usize) -> Result<u16> {
    let s: [u8; 2] = b.get(*pos..*pos + 2).ok_or_else(|| anyhow!("EOF u16"))?.try_into()?;
    *pos += 2;
    Ok(u16::from_le_bytes(s))
}
#[inline]
fn r_i32(b: &[u8], pos: &mut usize) -> Result<i32> {
    let s: [u8; 4] = b.get(*pos..*pos + 4).ok_or_else(|| anyhow!("EOF i32"))?.try_into()?;
    *pos += 4;
    Ok(i32::from_le_bytes(s))
}
#[inline]
fn r_u32(b: &[u8], pos: &mut usize) -> Result<u32> {
    let s: [u8; 4] = b.get(*pos..*pos + 4).ok_or_else(|| anyhow!("EOF u32"))?.try_into()?;
    *pos += 4;
    Ok(u32::from_le_bytes(s))
}
#[inline]
fn r_f32(b: &[u8], pos: &mut usize) -> Result<f32> {
    let s: [u8; 4] = b.get(*pos..*pos + 4).ok_or_else(|| anyhow!("EOF f32"))?.try_into()?;
    *pos += 4;
    Ok(f32::from_le_bytes(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires local Skyrim SE Data/Skyrim - Meshes0.bsa"]
    fn verify_skyrim_bsa_furniture_extraction_and_markers() {
        let Some(data_dir) = autodetect_skyrim_data_dir(Path::new("")) else {
            return;
        };
        let cache = FurnitureMeshCache::new(Some(data_dir), PathBuf::new());
        for ftype in [
            "chair",
            "bench",
            "bed",
            "doublebed",
            "singlebed",
            "bedroll",
            "table",
            "alchemytable",
            "enchantingtable",
            "shelf",
            "cookingpot",
            "wardrobe",
            "wall",
        ] {
            let mesh = cache
                .get_for_type(ftype)
                .unwrap_or_else(|| panic!("Failed to load vanilla furniture mesh for '{}'", ftype));
            assert!(!mesh.shapes.is_empty(), "Empty shapes for '{}'", ftype);
            let mut bmin = Vec3::new(f32::MAX, f32::MAX, f32::MAX);
            let mut bmax = Vec3::new(f32::MIN, f32::MIN, f32::MIN);
            let mut vtot = 0usize;
            for sh in &mesh.shapes {
                vtot += sh.vertices.len();
                for &v in &sh.vertices {
                    bmin.x = bmin.x.min(v.x);
                    bmin.y = bmin.y.min(v.y);
                    bmin.z = bmin.z.min(v.z);
                    bmax.x = bmax.x.max(v.x);
                    bmax.y = bmax.y.max(v.y);
                    bmax.z = bmax.z.max(v.z);
                }
            }
            println!(
                "FURN {:16}: shapes={:2} verts={:5} X=[{:6.1},{:6.1}] Y=[{:6.1},{:6.1}] Z=[{:6.1},{:6.1}]",
                ftype, mesh.shapes.len(), vtot, bmin.x, bmax.x, bmin.y, bmax.y, bmin.z, bmax.z
            );
            if ftype == "table" {
                assert!(
                    (15.0..=20.0).contains(&bmin.y),
                    "Table front edge Y={:.1} should match Skyrim table markers (~17.5)",
                    bmin.y
                );
            }
        }
    }
}
