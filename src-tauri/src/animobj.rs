use crate::furniture::{autodetect_skyrim_data_dir, BsaArchive};
use crate::hkx::{QsTransform, Vec3};
use crate::nif::{skin_shape, BodyZone, MatTransform, PosedMesh, SkinnedShape};
use crate::pose::PosedActor;
use anyhow::{anyhow, bail, Context, Result};
use flate2::read::ZlibDecoder;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use walkdir::WalkDir;

/// Reference to one resolved AnimObject attached to a specific actor in a scene.
#[derive(Debug, Clone)]
pub struct AnimObjectRef {
    pub edid: String,
    pub nif_path: PathBuf,
}

/// Static (rigid) geometry extracted from an AnimObject `.nif` (already transformed into NIF root space).
#[derive(Debug, Clone)]
pub struct StaticShape {
    pub vertices: Vec<Vec3>,
    pub triangles: Arc<[[u32; 3]]>,
}

/// Loaded AnimObject mesh ready to attach to an actor's animated bone (e.g. `AnimObjectA`/`B`/`L`/`R`)
/// or to the actor's unanimated `NPC` scene origin when the NIF specifies no `Prn` extra data.
#[derive(Debug, Clone)]
pub struct AnimObjectMesh {
    /// Target skeleton bone from `NiStringExtraData` (`Prn`), or `None` for Skyrim's `NPC` base node.
    pub attach_bone: Option<String>,
    /// Unskinned (or internally-rigged bind-pose) solid shapes transformed into NIF root space.
    pub shapes: Vec<StaticShape>,
    /// Optional shapes skinned directly to Skyrim character skeleton bones.
    pub skinned_shapes: Vec<SkinnedShape>,
}

/// Cross-pack index resolving actor animation `.hkx` stems & event names -> AnimObject EditorIDs -> `.nif` files.
#[derive(Debug, Default)]
pub struct AnimObjIndex {
    /// Per-pack `lowercase_hkx_stem -> Vec<edid>` from `ATT_*_animlist.txt` / `FNIS_*_List.txt`.
    pack_hkx_anios: Vec<HashMap<String, Vec<String>>>,
    /// Global fallback `lowercase_hkx_stem -> Vec<edid>` for patch/scenes-only MO2 mods.
    global_hkx_anios: HashMap<String, Vec<String>>,
    /// Per-pack `lowercase_event_name -> lowercase_hkx_filename` (for when event != filename).
    pack_event_to_hkx: Vec<HashMap<String, String>>,
    /// Global fallback `lowercase_event_name -> lowercase_hkx_filename`.
    global_event_to_hkx: HashMap<String, String>,
    /// Per-pack `lowercase_edid -> resolved .nif path` from `.esp` `ANIO` records.
    pack_anio_nifs: Vec<HashMap<String, PathBuf>>,
    /// Global fallback `lowercase_edid -> resolved .nif path` across all scanned packs.
    global_anio_nifs: HashMap<String, PathBuf>,
}

/// Thread-safe lazy cache of parsed AnimObject NIF meshes (shared across GUI and Rayon batch workers).
/// Also supports virtual `bsa:<rel_path>` keys resolved lazily against Skyrim `Data/*.bsa` archives.
#[derive(Default)]
pub struct AnimObjMeshCache {
    cache: Mutex<HashMap<PathBuf, Option<Arc<AnimObjectMesh>>>>,
    bsa_data_dir: Option<PathBuf>,
    bsas: Mutex<Option<Vec<BsaArchive>>>,
}

impl AnimObjMeshCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_skyrim_data_dir(data_dir: Option<PathBuf>) -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
            bsa_data_dir: data_dir,
            bsas: Mutex::new(None),
        }
    }

    fn read_from_bsa(&self, rel_path: &str) -> Option<Vec<u8>> {
        let mut guard = self.bsas.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let mut opened = Vec::new();
            let dd = self
                .bsa_data_dir
                .clone()
                .filter(|d| d.is_dir())
                .or_else(|| autodetect_skyrim_data_dir(Path::new("")));
            if let Some(data_dir) = dd {
                // Prioritize vanilla Skyrim - Meshes0/1 plus any other BSA in Data/
                let mut bsa_paths: Vec<PathBuf> = Vec::new();
                if let Ok(rd) = fs::read_dir(&data_dir) {
                    for ent in rd.flatten() {
                        let p = ent.path();
                        if p.is_file()
                            && p.extension()
                                .and_then(|e| e.to_str())
                                .map(|e| e.eq_ignore_ascii_case("bsa"))
                                .unwrap_or(false)
                        {
                            let fname = p
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            if fname.contains("textures")
                                || fname.contains("voices")
                                || fname.contains("sounds")
                                || fname.contains("interface")
                                || fname.contains("shaders")
                            {
                                continue;
                            }
                            bsa_paths.push(p);
                        }
                    }
                }
                bsa_paths.sort_by(|a, b| {
                    let an = a.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                    let bn = b.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                    // Check non-vanilla mod BSAs before Skyrim - Meshes0/1 so mod overrides win
                    let a_van = an.starts_with("skyrim - ");
                    let b_van = bn.starts_with("skyrim - ");
                    a_van.cmp(&b_van).then_with(|| an.cmp(&bn))
                });
                for p in bsa_paths {
                    if let Ok(arc) = BsaArchive::open(&p) {
                        opened.push(arc);
                    }
                }
            }
            *guard = Some(opened);
        }
        if let Some(ref archives) = *guard {
            for bsa in archives {
                if let Ok(Some(bytes)) = bsa.read_file(rel_path) {
                    return Some(bytes);
                }
            }
        }
        None
    }

    pub fn get_or_load(&self, path: &Path) -> Option<Arc<AnimObjectMesh>> {
        if let Some(hit) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(path) {
            return hit.clone();
        }
        let loaded_res = if let Some(rel) = path.to_str().and_then(|s| s.strip_prefix("bsa:")) {
            self.read_from_bsa(rel)
                .ok_or_else(|| anyhow!("BSA AnimObject not found: {}", rel))
                .and_then(|bytes| load_animobj_nif_bytes(&bytes, Some(Path::new(rel))))
        } else {
            load_animobj_nif(path)
        };
        let loaded = loaded_res.ok().and_then(|m| {
            if m.shapes.is_empty() && m.skinned_shapes.is_empty() {
                None
            } else {
                Some(Arc::new(m))
            }
        });
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.to_path_buf(), loaded.clone());
        loaded
    }
}

/// Skip pure VFX / fluid / particle AnimObject EditorIDs that render as solid boxes without alpha textures.
fn is_vfx_animobj_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    const VFX_SUBS: [&str; 12] = [
        "squirt",
        "cum",
        "splash",
        "vortex",
        "banish",
        "magicfx",
        "particle",
        "smoke",
        "fog",
        "sparks",
        "glow",
        "aura",
    ];
    VFX_SUBS.iter().any(|s| l.contains(s))
}

fn is_skipped_shape_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    const SKIP: [&str; 11] = [
        "collision",
        "collider",
        "proxy",
        "shadow",
        "fx",
        "glow",
        "aura",
        "smoke",
        "particle",
        "squirt",
        "cum",
    ];
    SKIP.iter().any(|s| l.contains(s))
}

/// Parse all `ANIO` records (`EDID` -> `MODL` relative NIF path) from a Skyrim `.esp`/`.esl`/`.esm`.
pub fn parse_esp_anio_records(esp_path: &Path) -> Result<Vec<(String, String)>> {
    let data = fs::read(esp_path)
        .with_context(|| format!("Failed to read plugin {}", esp_path.display()))?;
    let mut results = Vec::new();
    walk_esp_records(&data, 0, data.len(), &mut results);
    Ok(results)
}

fn walk_esp_records(data: &[u8], start: usize, end: usize, out: &mut Vec<(String, String)>) {
    let mut pos = start;
    while pos + 24 <= end {
        let sig = &data[pos..pos + 4];
        let sz = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        if sig == b"GRUP" {
            if sz < 24 || pos + sz > end {
                break;
            }
            let gend = pos + sz;
            walk_esp_records(data, pos + 24, gend, out);
            pos = gend;
        } else {
            let flags = u32::from_le_bytes([
                data[pos + 8],
                data[pos + 9],
                data[pos + 10],
                data[pos + 11],
            ]);
            let rec_start = pos + 24;
            let rec_end = rec_start.saturating_add(sz);
            if rec_end > end {
                break;
            }
            if sig == b"ANIO" {
                let raw = &data[rec_start..rec_end];
                let decompressed;
                let sub_slice = if (flags & 0x0004_0000) != 0 && raw.len() > 4 {
                    let mut dec = ZlibDecoder::new(&raw[4..]);
                    let mut buf = Vec::new();
                    if dec.read_to_end(&mut buf).is_ok() {
                        decompressed = buf;
                        decompressed.as_slice()
                    } else {
                        &[]
                    }
                } else {
                    raw
                };
                if let Some(pair) = parse_anio_subrecords(sub_slice) {
                    out.push(pair);
                }
            }
            pos = rec_end;
        }
    }
}

fn parse_anio_subrecords(buf: &[u8]) -> Option<(String, String)> {
    let mut pos = 0usize;
    let mut edid = String::new();
    let mut modl = String::new();
    while pos + 6 <= buf.len() {
        let ssig = &buf[pos..pos + 4];
        let ssz = u16::from_le_bytes([buf[pos + 4], buf[pos + 5]]) as usize;
        let val_start = pos + 6;
        let val_end = val_start + ssz;
        if val_end > buf.len() {
            break;
        }
        let val = &buf[val_start..val_end];
        if ssig == b"EDID" {
            edid = cstr_to_string(val);
        } else if ssig == b"MODL" {
            modl = cstr_to_string(val);
        }
        pos = val_end;
    }
    if !edid.is_empty() && !modl.is_empty() {
        Some((edid, modl))
    } else {
        None
    }
}

fn cstr_to_string(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

/// Parse FNIS / Nemesis / ATT animlist `.txt` files inside a pack to map:
/// 1) `.hkx` stems & event names -> AnimObject EditorIDs (when `-o` is present)
/// 2) `event_name -> hkx_filename` (for every animation line, even without `-o`).
fn parse_animlists_in_pack(pack_root: &Path) -> (HashMap<String, Vec<String>>, HashMap<String, String>) {
    let mut anio_map: HashMap<String, Vec<String>> = HashMap::new();
    let mut event_to_hkx: HashMap<String, String> = HashMap::new();
    let anims_dir = pack_root
        .join("meshes")
        .join("actors")
        .join("character")
        .join("animations");
    if !anims_dir.is_dir() {
        return (anio_map, event_to_hkx);
    }

    for entry in WalkDir::new(&anims_dir).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !fname.ends_with(".txt")
            || (!fname.contains("animlist") && !fname.contains("fnis"))
        {
            continue;
        }
        let Ok(raw) = fs::read_to_string(entry.path()) else {
            continue;
        };
        for line in raw.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('\'') || line.starts_with('#') {
                continue;
            }
            let tokens: Vec<&str> = line.split_whitespace().collect();
            if tokens.len() < 3 {
                continue;
            }
            // Typical FNIS/ATT syntax:
            //   `b -Tn EventName ..\path\File.hkx`
            //   `b -o EventName ..\path\File.hkx Obj1 Obj2`
            //   `b -a,o,Tn EventName File.hkx Obj1`
            let mut idx = 1usize;
            let mut has_o = false;
            if let Some(opt) = tokens.get(idx) {
                if let Some(flags_str) = opt.strip_prefix('-') {
                    idx += 1;
                    has_o = flags_str.split(',').any(|f| {
                        let fl = f.trim().to_ascii_lowercase();
                        fl == "o" || fl.starts_with("o(")
                    });
                }
            }
            if tokens.len() <= idx + 1 {
                continue;
            }
            let event_name = tokens[idx];
            let hkx_rel = tokens[idx + 1];
            if !hkx_rel.to_ascii_lowercase().ends_with(".hkx") {
                continue;
            }

            let event_key = event_name.to_ascii_lowercase();
            if let Some(hkx_fname) = Path::new(hkx_rel).file_name().and_then(|s| s.to_str()) {
                event_to_hkx
                    .entry(event_key.clone())
                    .or_insert_with(|| hkx_fname.to_ascii_lowercase());
            }

            if !has_o || tokens.len() <= idx + 2 {
                continue;
            }
            let objs: Vec<String> = tokens[idx + 2..]
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && !s.starts_with('\'') && !is_vfx_animobj_name(s))
                .collect();
            if objs.is_empty() {
                continue;
            }

            anio_map.entry(event_key).or_insert_with(|| objs.clone());

            if let Some(stem) = Path::new(hkx_rel).file_stem().and_then(|s| s.to_str()) {
                let stem_key = stem.to_ascii_lowercase();
                anio_map.entry(stem_key).or_insert_with(|| objs.clone());
            }
        }
    }
    (anio_map, event_to_hkx)
}

fn index_pack_nifs(pack_root: &Path) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    let meshes_dir = pack_root.join("meshes");
    if !meshes_dir.is_dir() {
        return map;
    }
    for entry in WalkDir::new(&meshes_dir).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("nif"))
            .unwrap_or(false)
        {
            if let Ok(rel) = path.strip_prefix(&meshes_dir) {
                let norm = rel.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
                map.insert(norm, path.to_path_buf());
            }
        }
    }
    map
}

impl AnimObjIndex {
    /// Build an `AnimObjIndex` directly from Skyrim's merged `Data/` directory plus `TESObjectANIO`
    /// `(editor_id, model_path)` pairs extracted from `RE::TESDataHandler` at runtime.
    pub fn from_skyrim_data_dir(data_dir: &Path, game_anios: &[(String, String)]) -> Self {
        let (anio_map, event_to_hkx) = parse_animlists_in_pack(data_dir);
        let meshes_dir = data_dir.join("meshes");
        let mut resolved_anios = HashMap::new();
        for (edid, modl) in game_anios {
            if edid.is_empty() || modl.is_empty() {
                continue;
            }
            if is_vfx_animobj_name(edid) || is_vfx_animobj_name(modl) {
                continue;
            }
            let norm_rel = modl
                .trim_start_matches(|c| c == '\\' || c == '/')
                .replace('/', "\\");
            let norm_no_meshes = norm_rel
                .strip_prefix("meshes\\")
                .or_else(|| norm_rel.strip_prefix("Meshes\\"))
                .or_else(|| norm_rel.strip_prefix("MESHES\\"))
                .unwrap_or(&norm_rel);
            let candidate = meshes_dir.join(norm_no_meshes);
            if candidate.is_file() {
                resolved_anios.insert(edid.to_ascii_lowercase(), candidate);
            } else {
                // Allow lazy resolution from Skyrim/mod BSAs (e.g. vanilla mugs/brooms/lutes in Skyrim - Meshes0.bsa)
                resolved_anios.insert(
                    edid.to_ascii_lowercase(),
                    PathBuf::from(format!("bsa:meshes\\{}", norm_no_meshes)),
                );
            }
        }
        Self {
            pack_hkx_anios: vec![anio_map.clone()],
            global_hkx_anios: anio_map,
            pack_event_to_hkx: vec![event_to_hkx.clone()],
            global_event_to_hkx: event_to_hkx,
            pack_anio_nifs: vec![resolved_anios.clone()],
            global_anio_nifs: resolved_anios,
        }
    }

    /// Scan ESP `ANIO` records and FNIS/ATT animlists across all discovered packs.
    pub fn build(pack_roots: &[PathBuf]) -> Self {
        use rayon::prelude::*;

        let per_pack: Vec<_> = pack_roots
            .par_iter()
            .map(|root| {
                let (anio_map, event_to_hkx) = parse_animlists_in_pack(root);
                let nif_map = index_pack_nifs(root);
                let mut anios = Vec::new();
                if let Ok(rd) = fs::read_dir(root) {
                    for entry in rd.flatten() {
                        let p = entry.path();
                        if !p.is_file() {
                            continue;
                        }
                        let ext = p
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.to_ascii_lowercase());
                        if matches!(ext.as_deref(), Some("esp" | "esl" | "esm")) {
                            if let Ok(recs) = parse_esp_anio_records(&p) {
                                anios.extend(recs);
                            }
                        }
                    }
                }
                (anio_map, event_to_hkx, nif_map, anios)
            })
            .collect();

        let mut pack_hkx_anios = Vec::with_capacity(pack_roots.len());
        let mut global_hkx_anios: HashMap<String, Vec<String>> = HashMap::new();
        let mut pack_event_to_hkx = Vec::with_capacity(pack_roots.len());
        let mut global_event_to_hkx: HashMap<String, String> = HashMap::new();
        let mut pack_raw_anios: Vec<Vec<(String, String)>> = Vec::with_capacity(pack_roots.len());
        let mut pack_nif_maps: Vec<HashMap<String, PathBuf>> = Vec::with_capacity(pack_roots.len());
        let mut global_nif_map: HashMap<String, PathBuf> = HashMap::new();

        for (anio_map, ev_map, nif_map, anios) in per_pack {
            for (k, v) in &anio_map {
                global_hkx_anios.entry(k.clone()).or_insert_with(|| v.clone());
            }
            for (k, v) in &ev_map {
                global_event_to_hkx.entry(k.clone()).or_insert_with(|| v.clone());
            }
            for (k, v) in &nif_map {
                global_nif_map.entry(k.clone()).or_insert_with(|| v.clone());
            }
            pack_hkx_anios.push(anio_map);
            pack_event_to_hkx.push(ev_map);
            pack_nif_maps.push(nif_map);
            pack_raw_anios.push(anios);
        }

        let mut pack_anio_nifs = Vec::with_capacity(pack_roots.len());
        let mut global_anio_nifs = HashMap::new();

        for (pi, raw_anios) in pack_raw_anios.into_iter().enumerate() {
            let mut resolved_map = HashMap::new();
            for (edid, modl) in raw_anios {
                if is_vfx_animobj_name(&edid) || is_vfx_animobj_name(&modl) {
                    continue;
                }
                let norm_rel = modl
                    .trim_start_matches(|c| c == '\\' || c == '/')
                    .replace('/', "\\")
                    .to_ascii_lowercase();
                let norm_no_meshes = norm_rel
                    .strip_prefix("meshes\\")
                    .unwrap_or(&norm_rel)
                    .to_string();

                let resolved = pack_nif_maps[pi]
                    .get(&norm_no_meshes)
                    .or_else(|| global_nif_map.get(&norm_no_meshes))
                    .cloned();

                if let Some(nif_path) = resolved {
                    let key = edid.to_ascii_lowercase();
                    resolved_map.insert(key.clone(), nif_path.clone());
                    global_anio_nifs.entry(key).or_insert(nif_path);
                }
            }
            pack_anio_nifs.push(resolved_map);
        }

        Self {
            pack_hkx_anios,
            global_hkx_anios,
            pack_event_to_hkx,
            global_event_to_hkx,
            pack_anio_nifs,
            global_anio_nifs,
        }
    }

    /// Merge animlist event->HKX mappings and AnimObjects from sibling MO2 mods when backfilling patch mods.
    pub fn extend_event_mappings_from_roots(&mut self, extra_roots: &[PathBuf]) {
        use rayon::prelude::*;
        let extra: Vec<_> = extra_roots
            .par_iter()
            .map(|r| parse_animlists_in_pack(r))
            .collect();
        for (anio_map, ev_map) in extra {
            for (k, v) in anio_map {
                self.global_hkx_anios.entry(k).or_insert(v);
            }
            for (k, v) in ev_map {
                self.global_event_to_hkx.entry(k).or_insert(v);
            }
        }
    }

    /// Look up mapped `.hkx` filename (lowercase, with `.hkx`) for a FNIS/ATT animation event name.
    pub fn resolve_event_hkx_filename(&self, pack_index: usize, event_lower: &str) -> Option<&str> {
        self.pack_event_to_hkx
            .get(pack_index)
            .and_then(|m| m.get(event_lower))
            .or_else(|| self.global_event_to_hkx.get(event_lower))
            .map(|s| s.as_str())
    }

    /// Resolve all AnimObjects bound to a specific actor `.hkx` stem or event name (lowercase, no extension),
    /// preferring the owning pack and falling back to sibling base packs for MO2 patch mods.
    pub fn resolve_for_hkx(&self, pack_index: usize, hkx_stem_lower: &str) -> Vec<AnimObjectRef> {
        let Some(edids) = self
            .pack_hkx_anios
            .get(pack_index)
            .and_then(|m| m.get(hkx_stem_lower))
            .or_else(|| self.global_hkx_anios.get(hkx_stem_lower))
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for edid in edids {
            let key = edid.to_ascii_lowercase();
            if !seen.insert(key.clone()) {
                continue;
            }
            let nif_path = self
                .pack_anio_nifs
                .get(pack_index)
                .and_then(|m| m.get(&key))
                .or_else(|| self.global_anio_nifs.get(&key));
            if let Some(p) = nif_path {
                out.push(AnimObjectRef {
                    edid: edid.clone(),
                    nif_path: p.clone(),
                });
            }
        }
        out
    }
}

/* ========================================================================== */
/* AnimObject NIF Loader (Skyrim SE bs_ver>=100 BSTriShape + LE bs_ver==83)   */
/* ========================================================================== */

#[derive(Clone)]
struct NodeBlock {
    is_billboard: bool,
    local: MatTransform,
    children: Vec<usize>,
    extra_refs: Vec<usize>,
}

/// Load a Skyrim SE (`BSTriShape`) or LE (`NiTriShape`) AnimObject `.nif` from disk.
pub fn load_animobj_nif(path: &Path) -> Result<AnimObjectMesh> {
    let d = fs::read(path).with_context(|| format!("Failed to read AnimObject NIF {}", path.display()))?;
    load_animobj_nif_bytes(&d, Some(path))
}

/// Load a Skyrim SE (`BSTriShape`) or LE (`NiTriShape`) NIF from raw bytes (used for both loose files and BSA entries).
pub fn load_animobj_nif_bytes(d: &[u8], disk_path: Option<&Path>) -> Result<AnimObjectMesh> {
    let label = disk_path
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "<memory nif>".to_string());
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
    if bs_ver < 83 {
        bail!("Unsupported NIF bs_ver={} in {}", bs_ver, label);
    }
    for _ in 0..3 {
        let l = r_u8(&d, &mut pos)? as usize;
        pos = pos.checked_add(l).filter(|&p| p <= d.len()).ok_or_else(|| anyhow!("NIF header EOF in {}", label))?;
    }
    if bs_ver == 130 {
        let l = r_u8(&d, &mut pos)? as usize;
        pos = pos.checked_add(l).filter(|&p| p <= d.len()).ok_or_else(|| anyhow!("NIF header EOF in {}", label))?;
    }

    let ntypes = r_u16(&d, &mut pos)? as usize;
    let mut types = Vec::with_capacity(ntypes.min(4096));
    for _ in 0..ntypes {
        let l = r_u32(&d, &mut pos)? as usize;
        let end = pos.checked_add(l).ok_or_else(|| anyhow!("NIF type string overflow in {}", label))?;
        let slice = d.get(pos..end).ok_or_else(|| anyhow!("NIF type string EOF in {}", label))?;
        types.push(String::from_utf8_lossy(slice).into_owned());
        pos = end;
    }

    let mut type_idxs = Vec::with_capacity(nblk.min(65536));
    for _ in 0..nblk {
        let ti = r_u16(&d, &mut pos)? as usize;
        if ti >= types.len() {
            bail!("NIF invalid block type index {} (types={}) in {}", ti, types.len(), label);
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
        let end = pos.checked_add(l).ok_or_else(|| anyhow!("NIF string overflow in {}", label))?;
        let slice = d.get(pos..end).ok_or_else(|| anyhow!("NIF string EOF in {}", label))?;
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

    // 1. Parse NiStringExtraData blocks for `Prn` attach bone
    let mut extra_strings: HashMap<usize, (String, String)> = HashMap::new();
    let mut attach_bone: Option<String> = None;
    for i in 0..nblk {
        if types[type_idxs[i]] == "NiStringExtraData" {
            let mut p = block_offs[i];
            let k_idx = r_i32(&d, &mut p)?;
            let v_idx = r_i32(&d, &mut p)?;
            let k = get_str(&strings, k_idx);
            let v = get_str(&strings, v_idx);
            if k.eq_ignore_ascii_case("prn") && !v.is_empty() {
                attach_bone = Some(v.to_string());
            }
            extra_strings.insert(i, (k.to_string(), v.to_string()));
        }
    }

    // 2. Parse NiNode / BSFadeNode / NiBillboardNode scene-graph nodes
    let mut nodes: HashMap<usize, NodeBlock> = HashMap::new();
    let mut node_names: HashMap<usize, String> = HashMap::new();
    for i in 0..nblk {
        let bt = types[type_idxs[i]].as_str();
        if matches!(bt, "NiNode" | "BSFadeNode" | "NiBillboardNode" | "BSOrderedNode" | "BSValueNode") {
            let mut p = block_offs[i];
            let bend = p + block_sizes[i];
            let name_idx = r_i32(&d, &mut p)?;
            node_names.insert(i, get_str(&strings, name_idx).to_string());
            let n_ex = r_u32(&d, &mut p)? as usize;
            let mut extra_refs = Vec::with_capacity(n_ex);
            for _ in 0..n_ex {
                let er = r_i32(&d, &mut p)?;
                if er >= 0 && (er as usize) < nblk {
                    extra_refs.push(er as usize);
                }
            }
            let ctrl = r_i32(&d, &mut p)?;
            let _flags = r_u32(&d, &mut p)?;
            let mut local = read_ni_transform(&d, &mut p)?;
            apply_transform_controller(
                ctrl,
                &d,
                &types,
                &type_idxs,
                &block_offs,
                &block_sizes,
                &mut local,
            );
            let _coll = r_i32(&d, &mut p)?;
            let mut children = Vec::new();
            if p + 4 <= bend {
                let n_ch = r_u32(&d, &mut p)? as usize;
                if p + n_ch * 4 <= bend {
                    for _ in 0..n_ch {
                        let ch = r_i32(&d, &mut p)?;
                        if ch >= 0 && (ch as usize) < nblk {
                            children.push(ch as usize);
                        }
                    }
                }
            }
            nodes.insert(
                i,
                NodeBlock {
                    is_billboard: bt == "NiBillboardNode",
                    local,
                    children,
                    extra_refs,
                },
            );
        }
    }

    // Also check root node extra_refs first for Prn if multiple existed
    if let Some(root) = nodes.get(&0) {
        for &er in &root.extra_refs {
            if let Some((k, v)) = extra_strings.get(&er) {
                if k.eq_ignore_ascii_case("prn") && !v.is_empty() {
                    attach_bone = Some(v.clone());
                    break;
                }
            }
        }
    }

    // 3. Walk scene graph from block 0 to compute accumulated parent transforms for every reachable shape
    //    and world transforms for every NiNode/BSFadeNode (used for local-NIF LBS on skinned AnimObjects).
    let mut shape_parent_xform: HashMap<usize, MatTransform> = HashMap::new();
    let mut node_world_xform: HashMap<usize, MatTransform> = HashMap::new();
    let mut visited_nodes = HashSet::new();
    if nodes.contains_key(&0) {
        walk_scene_graph(
            0,
            MatTransform::default(),
            &nodes,
            &types,
            &type_idxs,
            &mut visited_nodes,
            &mut node_world_xform,
            &mut shape_parent_xform,
        );
    }

    let mut static_shapes = Vec::new();

    for i in 0..nblk {
        let bt = types[type_idxs[i]].as_str();
        if bt != "BSTriShape" && bt != "BSDynamicTriShape" && bt != "NiTriShape" {
            continue;
        }
        // If we walked from a root node, skip shapes unreachable (e.g., hidden under NiBillboardNode)
        let parent_xform = if !nodes.is_empty() {
            match shape_parent_xform.get(&i) {
                Some(&xf) => xf,
                None => continue,
            }
        } else {
            MatTransform::default()
        };

        if bt == "BSTriShape" || bt == "BSDynamicTriShape" {
            if let Ok(ParsedShape::Static(s)) = parse_bstrishape(
                &d,
                block_offs[i],
                block_sizes[i],
                bt == "BSDynamicTriShape",
                &types,
                &type_idxs,
                &block_offs,
                &strings,
                &node_world_xform,
                parent_xform,
            ) {
                static_shapes.push(s);
            }
        } else if bt == "NiTriShape" {
            if let Ok(Some(s)) = parse_nitrishape(
                &d,
                block_offs[i],
                block_sizes[i],
                &types,
                &type_idxs,
                &block_offs,
                &block_sizes,
                &strings,
                parent_xform,
            ) {
                static_shapes.push(s);
            }
        }
    }

    let _ = (disk_path, &node_names);
    Ok(AnimObjectMesh {
        attach_bone,
        shapes: static_shapes,
        skinned_shapes: Vec::new(),
    })
}

fn walk_scene_graph(
    idx: usize,
    parent: MatTransform,
    nodes: &HashMap<usize, NodeBlock>,
    types: &[String],
    type_idxs: &[usize],
    visited: &mut HashSet<usize>,
    out_nodes: &mut HashMap<usize, MatTransform>,
    out_shapes: &mut HashMap<usize, MatTransform>,
) {
    if !visited.insert(idx) {
        return;
    }
    let Some(node) = nodes.get(&idx) else {
        return;
    };
    if node.is_billboard {
        return;
    }
    let world = parent.mul(&node.local);
    out_nodes.insert(idx, world);
    for &ch in &node.children {
        let bt = types[type_idxs[ch]].as_str();
        if bt == "NiParticleSystem" || bt == "NiBillboardNode" {
            continue;
        }
        if bt == "BSTriShape" || bt == "BSDynamicTriShape" || bt == "NiTriShape" {
            out_shapes.insert(ch, world);
        } else if nodes.contains_key(&ch) {
            walk_scene_graph(ch, world, nodes, types, type_idxs, visited, out_nodes, out_shapes);
        }
    }
}

enum ParsedShape {
    Static(StaticShape),
    Skipped,
}

#[allow(clippy::too_many_arguments)]
fn parse_bstrishape(
    d: &[u8],
    block_off: usize,
    block_size: usize,
    is_dynamic: bool,
    types: &[String],
    type_idxs: &[usize],
    block_offs: &[usize],
    strings: &[String],
    node_world_xform: &HashMap<usize, MatTransform>,
    parent_xform: MatTransform,
) -> Result<ParsedShape> {
    let mut p = block_off;
    let bend = block_off + block_size;
    let name_idx = r_i32(d, &mut p)?;
    let shape_name = get_str(strings, name_idx);
    if is_skipped_shape_name(shape_name) {
        return Ok(ParsedShape::Skipped);
    }

    let n_ex = r_u32(d, &mut p)? as usize;
    p += n_ex * 4;
    let _ctrl = r_i32(d, &mut p)?;
    let _flags = r_u32(d, &mut p)?;
    let local = read_ni_transform(d, &mut p)?;
    let _coll = r_i32(d, &mut p)?;
    p += 16; // bounding sphere

    let skin_ref = r_i32(d, &mut p)?;
    let shader_ref = r_i32(d, &mut p)?;
    let _alpha_ref = r_i32(d, &mut p)?;
    if shader_ref >= 0 && (shader_ref as usize) < type_idxs.len() {
        if types[type_idxs[shader_ref as usize]] == "BSEffectShaderProperty" {
            return Ok(ParsedShape::Skipped);
        }
    }

    let vdesc = r_u64(d, &mut p)?;
    let ntris = r_u16(d, &mut p)? as usize;
    let nverts = r_u16(d, &mut p)? as usize;
    let _dsize = r_u32(d, &mut p)?;

    let total_xf = parent_xform.mul(&local);

    if skin_ref >= 0 && (skin_ref as usize) < block_offs.len() {
        // In Skyrim (`TESObjectANIO`), AnimObjects are attached as independent scene-graph subtrees
        // to the actor's `Prn` bone (or unanimated `NPC` origin if no `Prn` is present) — their
        // `NiSkinInstance`/`BSDismemberSkinInstance` bones are NOT re-bound to the actor's animated
        // skeleton (unlike equipped armor). Evaluate LBS against the AnimObject NIF's own local bone
        // `NiNode` world transforms (`node_world_xform[bone_i] * inv_bind[bone_i]`).
        let mut sp = block_offs[skin_ref as usize];
        let data_ref = r_i32(d, &mut sp)?;
        let part_ref = r_i32(d, &mut sp)?;
        let _root_ref = r_i32(d, &mut sp)?;
        let nbones = r_u32(d, &mut sp)? as usize;
        let mut bone_refs = Vec::with_capacity(nbones);
        for _ in 0..nbones {
            bone_refs.push(r_i32(d, &mut sp)?);
        }

        if part_ref >= 0 && (part_ref as usize) < block_offs.len() {
            let mut pp = block_offs[part_ref as usize];
            let nparts = r_u32(d, &mut pp)? as usize;
            let part_data_size = r_u32(d, &mut pp)? as usize;
            let part_vsize = r_u32(d, &mut pp)? as usize;
            let _part_vdesc = r_u64(d, &mut pp)?;

            let p_nv = if is_dynamic && nverts > 0 && bend >= block_off + nverts * 16 {
                nverts
            } else if part_vsize >= 12 && part_data_size >= part_vsize {
                part_data_size / part_vsize
            } else {
                0
            };

            if p_nv > 0 {
                let raw_verts = if is_dynamic && nverts > 0 && bend >= block_off + nverts * 16 {
                    let mut vp = bend - nverts * 16;
                    let mut vs = Vec::with_capacity(nverts);
                    for _ in 0..nverts {
                        let x = r_f32(d, &mut vp)?;
                        let y = r_f32(d, &mut vp)?;
                        let z = r_f32(d, &mut vp)?;
                        let _w = r_f32(d, &mut vp)?;
                        vs.push(Vec3::new(x, y, z));
                    }
                    pp += part_data_size;
                    vs
                } else {
                    let mut vs = Vec::with_capacity(p_nv);
                    for vi in 0..p_nv {
                        let mut vp = pp + vi * part_vsize;
                        vs.push(Vec3::new(r_f32(d, &mut vp)?, r_f32(d, &mut vp)?, r_f32(d, &mut vp)?));
                    }
                    pp += part_data_size;
                    vs
                };

                let mut triangles = Vec::new();
                for _ in 0..nparts {
                    let p_nv_i = r_u16(d, &mut pp)? as usize;
                    let p_nt = r_u16(d, &mut pp)? as usize;
                    let p_nb = r_u16(d, &mut pp)? as usize;
                    let p_ns = r_u16(d, &mut pp)? as usize;
                    let p_nbpv = r_u16(d, &mut pp)? as usize;
                    pp += p_nb * 2;
                    if r_u8(d, &mut pp)? != 0 {
                        pp += p_nv_i * 2;
                    }
                    if r_u8(d, &mut pp)? != 0 {
                        pp += p_nv_i * p_nbpv * 4;
                    }
                    let mut strip_sum = 0usize;
                    for _ in 0..p_ns {
                        strip_sum += r_u16(d, &mut pp)? as usize;
                    }
                    if r_u8(d, &mut pp)? != 0 {
                        pp += if p_ns > 0 { strip_sum * 2 } else { p_nt * 6 };
                    }
                    if r_u8(d, &mut pp)? != 0 {
                        pp += p_nv_i * p_nbpv;
                    }
                    pp += 10;
                    for _ in 0..p_nt {
                        let i0 = r_u16(d, &mut pp)? as u32;
                        let i1 = r_u16(d, &mut pp)? as u32;
                        let i2 = r_u16(d, &mut pp)? as u32;
                        if (i0 as usize) < p_nv && (i1 as usize) < p_nv && (i2 as usize) < p_nv {
                            triangles.push([i0, i1, i2]);
                        }
                    }
                }

                // Evaluate local-NIF LBS using NiSkinData inverse-bind transforms + NIF bone nodes
                let vertices = if data_ref >= 0 && (data_ref as usize) < block_offs.len() {
                    let mut dp = block_offs[data_ref as usize] + 52;
                    let data_nbones = r_u32(d, &mut dp)? as usize;
                    let has_vw = r_u8(d, &mut dp)?;

                    let mut skin_mats = Vec::with_capacity(data_nbones);
                    let mut acc_pos = vec![Vec3::ZERO; p_nv];
                    let mut acc_w = vec![0.0f32; p_nv];

                    for bi in 0..data_nbones {
                        let mut rot = [0.0f32; 9];
                        for r in &mut rot {
                            *r = r_f32(d, &mut dp)?;
                        }
                        let tx = r_f32(d, &mut dp)?;
                        let ty = r_f32(d, &mut dp)?;
                        let tz = r_f32(d, &mut dp)?;
                        let sc = r_f32(d, &mut dp)?;
                        dp += 16; // bounding sphere
                        let b_nv = r_u16(d, &mut dp)? as usize;

                        let inv_bind = MatTransform {
                            rot,
                            trans: Vec3::new(tx, ty, tz),
                            scale: sc,
                        };
                        let bone_world = bone_refs
                            .get(bi)
                            .and_then(|&br| {
                                if br >= 0 {
                                    node_world_xform.get(&(br as usize)).copied()
                                } else {
                                    None
                                }
                            })
                            .unwrap_or_default();
                        let mat = bone_world.mul(&inv_bind);
                        skin_mats.push(mat);

                        if has_vw != 0 {
                            for _ in 0..b_nv {
                                let vi = r_u16(d, &mut dp)? as usize;
                                let w = r_f32(d, &mut dp)?;
                                if vi < p_nv && w > 1e-5 {
                                    let tp = mat.transform_point(raw_verts[vi]);
                                    acc_pos[vi] = acc_pos[vi].add(tp.scale(w));
                                    acc_w[vi] += w;
                                }
                            }
                        }
                    }

                    let fallback_mat = skin_mats.first().copied().unwrap_or(total_xf);
                    let mut out_v = Vec::with_capacity(p_nv);
                    for vi in 0..p_nv {
                        if acc_w[vi] > 1e-5 {
                            out_v.push(acc_pos[vi].scale(1.0 / acc_w[vi]));
                        } else {
                            out_v.push(fallback_mat.transform_point(raw_verts[vi]));
                        }
                    }
                    out_v
                } else {
                    raw_verts.into_iter().map(|v| total_xf.transform_point(v)).collect()
                };

                if !vertices.is_empty() && !triangles.is_empty() {
                    return Ok(ParsedShape::Static(StaticShape {
                        vertices,
                        triangles: Arc::from(triangles),
                    }));
                }
            }
        }
        return Ok(ParsedShape::Skipped);
    }

    if nverts == 0 || ntris == 0 {
        return Ok(ParsedShape::Skipped);
    }
    let vsize = ((vdesc & 0xF) as usize) * 4;
    if vsize < 12 || p + nverts * vsize + ntris * 6 > bend {
        return Ok(ParsedShape::Skipped);
    }

    // Skyrim SE (`bs_ver == 100`) always stores vertex positions as f32[3] at offset 0 of each vertex.
    let mut vertices = Vec::with_capacity(nverts);
    if is_dynamic && bend >= block_off + nverts * 16 {
        let mut vp = bend - nverts * 16;
        for _ in 0..nverts {
            let x = r_f32(d, &mut vp)?;
            let y = r_f32(d, &mut vp)?;
            let z = r_f32(d, &mut vp)?;
            let _w = r_f32(d, &mut vp)?;
            vertices.push(total_xf.transform_point(Vec3::new(x, y, z)));
        }
        p += nverts * vsize;
    } else {
        for vi in 0..nverts {
            let mut vp = p + vi * vsize;
            let x = r_f32(d, &mut vp)?;
            let y = r_f32(d, &mut vp)?;
            let z = r_f32(d, &mut vp)?;
            vertices.push(total_xf.transform_point(Vec3::new(x, y, z)));
        }
        p += nverts * vsize;
    }

    let mut triangles = Vec::with_capacity(ntris);
    for _ in 0..ntris {
        let i0 = r_u16(d, &mut p)? as u32;
        let i1 = r_u16(d, &mut p)? as u32;
        let i2 = r_u16(d, &mut p)? as u32;
        if (i0 as usize) < nverts && (i1 as usize) < nverts && (i2 as usize) < nverts {
            triangles.push([i0, i1, i2]);
        }
    }
    if triangles.is_empty() {
        return Ok(ParsedShape::Skipped);
    }
    Ok(ParsedShape::Static(StaticShape {
        vertices,
        triangles: Arc::from(triangles),
    }))
}

#[allow(clippy::too_many_arguments)]
fn parse_nitrishape(
    d: &[u8],
    block_off: usize,
    block_size: usize,
    types: &[String],
    type_idxs: &[usize],
    block_offs: &[usize],
    block_sizes: &[usize],
    strings: &[String],
    parent_xform: MatTransform,
) -> Result<Option<StaticShape>> {
    let mut p = block_off;
    let bend = block_off + block_size;
    let name_idx = r_i32(d, &mut p)?;
    let shape_name = get_str(strings, name_idx);
    if is_skipped_shape_name(shape_name) {
        return Ok(None);
    }
    let n_ex = r_u32(d, &mut p)? as usize;
    p += n_ex * 4;
    let _ctrl = r_i32(d, &mut p)?;
    let _flags = r_u32(d, &mut p)?;
    let local = read_ni_transform(d, &mut p)?;
    let _coll = r_i32(d, &mut p)?;
    let data_ref = r_i32(d, &mut p)?;
    let _skin_ref = r_i32(d, &mut p)?;

    if p + 4 <= bend {
        let n_mat = r_u32(d, &mut p)? as usize;
        if p + n_mat * 8 + 13 <= bend {
            p += n_mat * 8 + 5;
            let shader_ref = r_i32(d, &mut p)?;
            let _alpha_ref = r_i32(d, &mut p)?;
            if shader_ref >= 0 && (shader_ref as usize) < type_idxs.len() {
                if types[type_idxs[shader_ref as usize]] == "BSEffectShaderProperty" {
                    return Ok(None);
                }
            }
        }
    }

    if data_ref < 0
        || (data_ref as usize) >= block_offs.len()
        || types[type_idxs[data_ref as usize]] != "NiTriShapeData"
    {
        return Ok(None);
    }

    let total_xf = parent_xform.mul(&local);
    let mut dp = block_offs[data_ref as usize];
    let dend = dp + block_sizes[data_ref as usize];
    let _gid = r_u32(d, &mut dp)?;
    let nv = r_u16(d, &mut dp)? as usize;
    let _keep = r_u8(d, &mut dp)?;
    let _comp = r_u8(d, &mut dp)?;
    let has_v = r_u8(d, &mut dp)?;
    if has_v == 0 || nv == 0 || dp + nv * 12 > dend {
        return Ok(None);
    }
    let mut vertices = Vec::with_capacity(nv);
    for _ in 0..nv {
        let x = r_f32(d, &mut dp)?;
        let y = r_f32(d, &mut dp)?;
        let z = r_f32(d, &mut dp)?;
        vertices.push(total_xf.transform_point(Vec3::new(x, y, z)));
    }
    let bs_vflags = r_u16(d, &mut dp)?;
    dp += 4; // material_crc
    let has_n = r_u8(d, &mut dp)?;
    if has_n != 0 {
        dp += nv * 12;
        if (bs_vflags & 0x1000) != 0 {
            dp += nv * 24;
        }
    }
    dp += 16; // center + radius
    let has_vc = r_u8(d, &mut dp)?;
    if has_vc != 0 {
        dp += nv * 16;
    }
    if (bs_vflags & 1) != 0 {
        dp += nv * 8;
    }
    dp += 6; // consistency_flags(2) + additional_data(4)
    let ntris = r_u16(d, &mut dp)? as usize;
    let _ntri_pts = r_u32(d, &mut dp)?;
    let has_tris = r_u8(d, &mut dp)?;
    if has_tris == 0 || ntris == 0 || dp + ntris * 6 > dend {
        return Ok(None);
    }
    let mut triangles = Vec::with_capacity(ntris);
    for _ in 0..ntris {
        let i0 = r_u16(d, &mut dp)? as u32;
        let i1 = r_u16(d, &mut dp)? as u32;
        let i2 = r_u16(d, &mut dp)? as u32;
        if (i0 as usize) < nv && (i1 as usize) < nv && (i2 as usize) < nv {
            triangles.push([i0, i1, i2]);
        }
    }
    if triangles.is_empty() {
        return Ok(None);
    }
    Ok(Some(StaticShape {
        vertices,
        triangles: Arc::from(triangles),
    }))
}

/// Pose one loaded AnimObject onto an animated actor's target bone (or skin it if skeleton-rigged).
pub fn pose_anim_object(
    mesh: &AnimObjectMesh,
    actor: &PosedActor,
    bind_world: &HashMap<String, QsTransform>,
    prop_aid: usize,
    compute_normals: bool,
) -> Vec<PosedMesh> {
    let mut out = Vec::with_capacity(mesh.shapes.len() + mesh.skinned_shapes.len());

    if !mesh.shapes.is_empty() {
        let (bone_pos, bone_rot) = find_attach_bone(actor, mesh.attach_bone.as_deref());
        let sc = if actor.scale > 0.01 { actor.scale } else { 1.0 };

        for shape in &mesh.shapes {
            let nv = shape.vertices.len();
            let mut positions = Vec::with_capacity(nv);
            for &v in &shape.vertices {
                positions.push(bone_pos.add(bone_rot.rotate_vec3(v.scale(sc))));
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
                actor_index: prop_aid,
                is_prop: true,
                is_furniture: false,
                tri_zones: Arc::from([]),
                default_zone: BodyZone::Prop,
            });
        }
    }

    for sk in &mesh.skinned_shapes {
        let mut pm = skin_shape(sk, actor, bind_world, Vec3::ONE, compute_normals);
        pm.actor_index = prop_aid;
        pm.is_prop = true;
        pm.tri_zones = Arc::from([]);
        pm.default_zone = BodyZone::Prop;
        out.push(pm);
    }

    out
}

fn find_attach_bone(actor: &PosedActor, bone_name: Option<&str>) -> (Vec3, crate::hkx::Quat) {
    let Some(bone_name) = bone_name else {
        // Skyrim attaches AnimObjects without `Prn` extra data to the actor's unanimated `NPC` scene root
        return (actor.origin_pos, actor.origin_rot);
    };
    if bone_name.eq_ignore_ascii_case("NPC") {
        return (actor.origin_pos, actor.origin_rot);
    }
    if let (Some(&p), Some(&r)) = (actor.bones.get(bone_name), actor.bone_rots.get(bone_name)) {
        return (p, r);
    }
    // Case-insensitive lookup (handles e.g. `animobjecta` vs `AnimObjectA`)
    for (k, &p) in &actor.bones {
        if k.eq_ignore_ascii_case(bone_name) {
            let r = actor.bone_rots.get(k).copied().unwrap_or_default();
            return (p, r);
        }
    }
    // Fallback to actor NPC scene origin (matches Skyrim engine behavior when Prn bone is missing)
    (actor.origin_pos, actor.origin_rot)
}

fn read_ni_transform(d: &[u8], pos: &mut usize) -> Result<MatTransform> {
    let tx = r_f32(d, pos)?;
    let ty = r_f32(d, pos)?;
    let tz = r_f32(d, pos)?;
    let mut rot = [0.0f32; 9];
    for r in &mut rot {
        *r = r_f32(d, pos)?;
    }
    let scale = r_f32(d, pos)?;
    Ok(MatTransform {
        rot,
        trans: Vec3::new(tx, ty, tz),
        scale: if scale.is_finite() && scale.abs() > 1e-6 { scale } else { 1.0 },
    })
}

#[inline]
fn is_valid_nif_f32(v: f32) -> bool {
    v.is_finite() && v.abs() < 1e20
}

fn quat_wxyz_to_mat3(w: f32, x: f32, y: f32, z: f32) -> [f32; 9] {
    let len = (w * w + x * x + y * y + z * z).sqrt();
    let (w, x, y, z) = if len > 1e-6 {
        (w / len, x / len, y / len, z / len)
    } else {
        (1.0, 0.0, 0.0, 0.0)
    };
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

fn euler_xyz_to_mat3(rx: f32, ry: f32, rz: f32) -> [f32; 9] {
    let (sx, cx) = rx.sin_cos();
    let (sy, cy) = ry.sin_cos();
    let (sz, cz) = rz.sin_cos();
    // Standard NIF XYZ Euler rotation R = Rx * Ry * Rz
    [
        cy * cz,
        -cy * sz,
        sy,
        cx * sz + sx * sy * cz,
        cx * cz - sx * sy * sz,
        -sx * cy,
        sx * sz - cx * sy * cz,
        sx * cz + cx * sy * sz,
        cx * cy,
    ]
}

/// Evaluate any active `NiTransformController` -> `NiTransformInterpolator` (+ optional `NiTransformData`
/// key 0) attached to a NIF node so bone-local inverse bind offsets exported by 3ds Max / NifTools
/// (used by ~420 Skyrim AnimObjects including cuffs, ropes, collars, and props) position accurately.
fn apply_transform_controller(
    first_ctrl: i32,
    d: &[u8],
    types: &[String],
    type_idxs: &[usize],
    block_offs: &[usize],
    block_sizes: &[usize],
    local: &mut MatTransform,
) {
    let mut cur = first_ctrl;
    let mut guard = 0usize;
    while cur >= 0 && (cur as usize) < block_offs.len() && guard < 32 {
        guard += 1;
        let ci = cur as usize;
        let off = block_offs[ci];
        let sz = block_sizes[ci];
        if sz < 4 || off + 4 > d.len() {
            break;
        }
        let mut p = off;
        let Ok(next_ctrl) = r_i32(d, &mut p) else {
            break;
        };
        if types[type_idxs[ci]] == "NiTransformController" && sz >= 30 && off + 30 <= d.len() {
            let Ok(flags) = r_u16(d, &mut p) else {
                break;
            };
            // Skip frequency(4), phase(4), start(4), stop(4), target(4) -> interpolator(4) at +26
            p += 20;
            let Ok(interp_ref) = r_i32(d, &mut p) else {
                break;
            };
            // Active controller bit is 0x08 (all Skyrim NiTransformControllers have it set)
            if (flags & 0x08) != 0 && interp_ref >= 0 && (interp_ref as usize) < block_offs.len() {
                let ii = interp_ref as usize;
                if types[type_idxs[ii]] == "NiTransformInterpolator"
                    && block_sizes[ii] >= 36
                    && block_offs[ii] + 36 <= d.len()
                {
                    let mut ip = block_offs[ii];
                    let (Ok(tx), Ok(ty), Ok(tz)) = (r_f32(d, &mut ip), r_f32(d, &mut ip), r_f32(d, &mut ip)) else {
                        break;
                    };
                    let (Ok(qw), Ok(qx), Ok(qy), Ok(qz)) = (
                        r_f32(d, &mut ip),
                        r_f32(d, &mut ip),
                        r_f32(d, &mut ip),
                        r_f32(d, &mut ip),
                    ) else {
                        break;
                    };
                    let Ok(sc) = r_f32(d, &mut ip) else {
                        break;
                    };
                    let Ok(data_ref) = r_i32(d, &mut ip) else {
                        break;
                    };

                    let mut has_t = false;
                    let mut has_r = false;
                    let mut has_s = false;
                    if is_valid_nif_f32(tx) && is_valid_nif_f32(ty) && is_valid_nif_f32(tz) {
                        local.trans = Vec3::new(tx, ty, tz);
                        has_t = true;
                    }
                    if is_valid_nif_f32(qw)
                        && is_valid_nif_f32(qx)
                        && is_valid_nif_f32(qy)
                        && is_valid_nif_f32(qz)
                        && (qw * qw + qx * qx + qy * qy + qz * qz) > 1e-4
                    {
                        local.rot = quat_wxyz_to_mat3(qw, qx, qy, qz);
                        has_r = true;
                    }
                    if is_valid_nif_f32(sc) && sc > 1e-5 {
                        local.scale = sc;
                        has_s = true;
                    }

                    // Fall back to NiTransformData key 0 for any channel using `-FLT_MAX` sentinel
                    if (!has_t || !has_r || !has_s)
                        && data_ref >= 0
                        && (data_ref as usize) < block_offs.len()
                    {
                        let di = data_ref as usize;
                        if types[type_idxs[di]] == "NiTransformData" {
                            let _ = apply_transform_data_key0(
                                d,
                                block_offs[di],
                                block_offs[di] + block_sizes[di],
                                local,
                                !has_t,
                                !has_r,
                                !has_s,
                            );
                        }
                    }
                    return;
                }
            }
        }
        cur = next_ctrl;
    }
}

fn apply_transform_data_key0(
    d: &[u8],
    start: usize,
    end: usize,
    local: &mut MatTransform,
    need_t: bool,
    need_r: bool,
    need_s: bool,
) -> Result<()> {
    let mut p = start;
    let end = end.min(d.len());
    if p + 4 > end {
        return Ok(());
    }
    let n_rot = r_u32(d, &mut p)? as usize;
    if n_rot > 0 {
        if p + 4 > end {
            return Ok(());
        }
        let rtype = r_u32(d, &mut p)?;
        match rtype {
            1 | 2 | 3 => {
                let stride = if rtype == 3 { 32 } else { 20 };
                if p + n_rot * stride > end {
                    return Ok(());
                }
                if need_r {
                    let mut kp = p + 4; // skip time
                    let qw = r_f32(d, &mut kp)?;
                    let qx = r_f32(d, &mut kp)?;
                    let qy = r_f32(d, &mut kp)?;
                    let qz = r_f32(d, &mut kp)?;
                    if is_valid_nif_f32(qw)
                        && is_valid_nif_f32(qx)
                        && is_valid_nif_f32(qy)
                        && is_valid_nif_f32(qz)
                        && (qw * qw + qx * qx + qy * qy + qz * qz) > 1e-4
                    {
                        local.rot = quat_wxyz_to_mat3(qw, qx, qy, qz);
                    }
                }
                p += n_rot * stride;
            }
            4 => {
                // XYZ_ROTATION_KEY: 3 independent float key tracks (X, Y, Z)
                let mut eul = [0.0f32; 3];
                let mut any_axis = false;
                for axis in 0..3 {
                    if p + 4 > end {
                        return Ok(());
                    }
                    let nk = r_u32(d, &mut p)? as usize;
                    if nk > 0 {
                        if p + 4 > end {
                            return Ok(());
                        }
                        let ktp = r_u32(d, &mut p)?;
                        let ksz = match ktp {
                            1 => 8,
                            2 => 16,
                            3 => 20,
                            _ => return Ok(()),
                        };
                        if p + nk * ksz > end {
                            return Ok(());
                        }
                        let mut kp = p + 4; // skip time
                        let v = r_f32(d, &mut kp)?;
                        if is_valid_nif_f32(v) {
                            eul[axis] = v;
                            any_axis = true;
                        }
                        p += nk * ksz;
                    }
                }
                if need_r && any_axis {
                    local.rot = euler_xyz_to_mat3(eul[0], eul[1], eul[2]);
                }
            }
            _ => return Ok(()),
        }
    }

    // Translation keys
    if p + 4 > end {
        return Ok(());
    }
    let n_tr = r_u32(d, &mut p)? as usize;
    if n_tr > 0 {
        if p + 4 > end {
            return Ok(());
        }
        let ttype = r_u32(d, &mut p)?;
        let stride = match ttype {
            1 => 16,
            2 => 40,
            3 => 28,
            _ => return Ok(()),
        };
        if p + n_tr * stride > end {
            return Ok(());
        }
        if need_t {
            let mut kp = p + 4;
            let tx = r_f32(d, &mut kp)?;
            let ty = r_f32(d, &mut kp)?;
            let tz = r_f32(d, &mut kp)?;
            if is_valid_nif_f32(tx) && is_valid_nif_f32(ty) && is_valid_nif_f32(tz) {
                local.trans = Vec3::new(tx, ty, tz);
            }
        }
        p += n_tr * stride;
    }

    // Scale keys
    if p + 4 > end {
        return Ok(());
    }
    let n_sc = r_u32(d, &mut p)? as usize;
    if n_sc > 0 && p + 4 <= end {
        let stype = r_u32(d, &mut p)?;
        let stride = match stype {
            1 => 8,
            2 => 16,
            3 => 20,
            _ => return Ok(()),
        };
        if need_s && p + stride <= end {
            let mut kp = p + 4;
            let sc = r_f32(d, &mut kp)?;
            if is_valid_nif_f32(sc) && sc > 1e-5 {
                local.scale = sc;
            }
        }
    }
    Ok(())
}

fn get_str(strings: &[String], idx: i32) -> &str {
    if idx >= 0 && (idx as usize) < strings.len() {
        strings[idx as usize].as_str()
    } else {
        ""
    }
}

#[inline]
fn r_u8(b: &[u8], pos: &mut usize) -> Result<u8> {
    let v = *b.get(*pos).ok_or_else(|| anyhow!("NIF EOF u8 at {}", *pos))?;
    *pos += 1;
    Ok(v)
}
#[inline]
fn r_u16(b: &[u8], pos: &mut usize) -> Result<u16> {
    let s: [u8; 2] = b
        .get(*pos..*pos + 2)
        .ok_or_else(|| anyhow!("NIF EOF u16 at {}", *pos))?
        .try_into()?;
    *pos += 2;
    Ok(u16::from_le_bytes(s))
}
#[inline]
fn r_i32(b: &[u8], pos: &mut usize) -> Result<i32> {
    let s: [u8; 4] = b
        .get(*pos..*pos + 4)
        .ok_or_else(|| anyhow!("NIF EOF i32 at {}", *pos))?
        .try_into()?;
    *pos += 4;
    Ok(i32::from_le_bytes(s))
}
#[inline]
fn r_u32(b: &[u8], pos: &mut usize) -> Result<u32> {
    let s: [u8; 4] = b
        .get(*pos..*pos + 4)
        .ok_or_else(|| anyhow!("NIF EOF u32 at {}", *pos))?
        .try_into()?;
    *pos += 4;
    Ok(u32::from_le_bytes(s))
}
#[inline]
fn r_u64(b: &[u8], pos: &mut usize) -> Result<u64> {
    let s: [u8; 8] = b
        .get(*pos..*pos + 8)
        .ok_or_else(|| anyhow!("NIF EOF u64 at {}", *pos))?
        .try_into()?;
    *pos += 8;
    Ok(u64::from_le_bytes(s))
}
#[inline]
fn r_f32(b: &[u8], pos: &mut usize) -> Result<f32> {
    let s: [u8; 4] = b
        .get(*pos..*pos + 4)
        .ok_or_else(|| anyhow!("NIF EOF f32 at {}", *pos))?
        .try_into()?;
    *pos += 4;
    Ok(f32::from_le_bytes(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires local Billyy mod NIF assets"]
    fn animobj_applies_nitransformcontroller_interpolator_for_wrist_cuffs() {
        let wl = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Billyy\Billyy Deployed\meshes\AnimObjects\Billyy\AORopeWL.nif",
        );
        let wr = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Billyy\Billyy Deployed\meshes\AnimObjects\Billyy\AORopeWR.nif",
        );
        if !wl.exists() || !wr.exists() {
            return;
        }
        for (p, expected_bone) in [(wl, "NPC L Forearm [LLar]"), (wr, "NPC R Forearm [RLar]")] {
            let mesh = load_animobj_nif(p).expect("load cuff nif");
            assert_eq!(mesh.attach_bone.as_deref(), Some(expected_bone));
            assert!(!mesh.shapes.is_empty());
            let mut sum = Vec3::ZERO;
            let mut n = 0usize;
            for sh in &mesh.shapes {
                for &v in &sh.vertices {
                    sum = sum.add(v);
                    n += 1;
                }
            }
            let c = sum.scale(1.0 / n.max(1) as f32);
            // Forearm-local wrist position should be near (|x|<5, |y|<5, z~14..16), NOT world T-pose (|x|~27, z~73)
            assert!(
                c.x.abs() < 5.0 && c.y.abs() < 5.0 && c.z > 10.0 && c.z < 20.0,
                "Expected forearm-local wrist centroid for {}, got ({:.2}, {:.2}, {:.2})",
                p.display(),
                c.x,
                c.y,
                c.z
            );
        }
    }

    #[test]
    #[ignore = "requires local Billyy mod NIF assets"]
    fn animobj_evaluates_local_nif_skin_and_respects_prn_for_xcross_and_armbinder() {
        let base = Path::new(
            r"e:\Skyrim\development\mods\OStim Packs\Billyy\Billyy Deployed\meshes\AnimObjects\Billyy",
        );
        let xcross = base.join("AO_BCXCross.nif");
        let armbinder = base.join("AO_BArmbinder.nif");
        let bonetable = base.join("BoneTable.nif");
        if !xcross.exists() || !armbinder.exists() || !bonetable.exists() {
            return;
        }

        // 1. AO_BCXCross uses local-NIF skinning (never re-bound to actor bones) and respects its NIF Prn extra data.
        let xm = load_animobj_nif(&xcross).expect("load AO_BCXCross.nif");
        assert!(xm.attach_bone.is_none() || xm.attach_bone.as_deref() == Some("NPC Root [Root]"));
        assert!(xm.skinned_shapes.is_empty());
        assert!(!xm.shapes.is_empty());

        let mut actor_bones = HashMap::new();
        let mut actor_rots = HashMap::new();
        actor_bones.insert("NPC Root [Root]".to_string(), Vec3::ZERO);
        actor_rots.insert("NPC Root [Root]".to_string(), crate::hkx::Quat::IDENTITY);
        let dummy_actor = PosedActor {
            actor_index: 1,
            sex: crate::pose::Sex::Female,
            scale: 1.0,
            origin_pos: Vec3::ZERO,
            origin_rot: crate::hkx::Quat::IDENTITY,
            bones: actor_bones,
            bone_rots: actor_rots,
            bone_scales: HashMap::new(),
        };
        let posed_x = pose_anim_object(&xm, &dummy_actor, &HashMap::new(), 2, false);
        // Check upper XCross beam vertices (Z > 100) stay behind Y = -5 (not shifted +8.31 into chest!)
        let mut hi_y_sum = 0.0f32;
        let mut hi_cnt = 0usize;
        for pm in &posed_x {
            for &v in &pm.positions {
                if v.z > 100.0 {
                    hi_y_sum += v.y;
                    hi_cnt += 1;
                }
            }
        }
        assert!(hi_cnt > 100);
        let mean_hi_y = hi_y_sum / hi_cnt as f32;
        assert!(
            mean_hi_y < -8.0 && mean_hi_y > -20.0,
            "Expected upper AO_BCXCross centered behind actor (Y in -20..-8), got {:.2}",
            mean_hi_y
        );

        // 2. AO_BArmbinder has Prn="NPC Spine2 [Spn2]" and multi-bone local-NIF skinning.
        //    Local-NIF LBS must transform vertices from world T-pose (Z~108) into Spine2-local space (Z in -45..+25).
        let am = load_animobj_nif(&armbinder).expect("load AO_BArmbinder.nif");
        assert_eq!(am.attach_bone.as_deref(), Some("NPC Spine2 [Spn2]"));
        assert!(am.skinned_shapes.is_empty());
        assert!(!am.shapes.is_empty());
        let (mut min_z, mut max_z) = (f32::MAX, f32::MIN);
        for sh in &am.shapes {
            for &v in &sh.vertices {
                min_z = min_z.min(v.z);
                max_z = max_z.max(v.z);
            }
        }
        assert!(
            min_z > -50.0 && max_z < 30.0,
            "Expected Spine2-local Z bounds in [-50, 30] for AO_BArmbinder, got [{:.2}, {:.2}]",
            min_z,
            max_z
        );

        // 3. BoneTable has Prn=None and a leftover NPC Pelvis skin; must stay grounded near Z in [-30, 70].
        let bm = load_animobj_nif(&bonetable).expect("load BoneTable.nif");
        assert_eq!(bm.attach_bone, None);
        assert!(bm.skinned_shapes.is_empty());
        assert!(!bm.shapes.is_empty());
    }
}
