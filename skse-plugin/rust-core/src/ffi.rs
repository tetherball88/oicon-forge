use crate::mesh_render::{parse_hex_rgb_opt, ActorColorOverrides, MeshTheme};
use crate::runtime::{
    GenderOverride, GenerationMode, LogFn, OwnedAssetBundle, RuntimeConfig, RuntimeEngine,
    RuntimeStatsSnapshot, LOG_ERROR,
};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::path::PathBuf;
use std::ptr;
use std::slice;
use std::sync::Arc;

pub type OifLogCallback = Option<extern "C" fn(level: u8, msg: *const c_char)>;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OifByteSlice {
    pub data: *const u8,
    pub len: usize,
}

#[repr(C)]
pub struct OifAnioPair {
    pub edid: *const c_char,
    pub modl: *const c_char,
}

#[repr(C)]
pub struct OifNavQueryC {
    pub node_id: *const c_char,
    pub current_image_path: *const c_char,
    pub nav_desc: *const c_char,
}

#[repr(C)]
pub struct OifConfigC {
    pub data_dir: *const c_char,
    pub theme: *const c_char,
    pub generation_mode: *const c_char,
    pub exclude_packs_csv: *const c_char,
    pub icon_size: u32,
    pub sample_time: f32,
    pub worker_threads: u32,
    pub on_demand_wait_ms: i32,
    pub schlong_scale: f32,
    pub skip_shipped_oiconforge_icons: bool,
    pub forge_all_scenes: bool,
    pub skip_hubs: bool,
    pub theme_ostim_symbols: bool,
    pub replace_stage_symbols_with_poses: bool,
    pub include_schlong: bool,
    pub schlong_only_on_interaction: bool,
    pub include_furniture: bool,
    pub include_anim_objects: bool,
    pub auto_body_focus: bool,
    pub include_magic_badge: bool,
    pub include_climax_badge: bool,
    pub include_intent_badge: bool,
    pub include_activity_badge: bool,
    pub include_pack_badge: bool,
    pub force_gender: *const c_char,
    pub actor_genders_csv: *const c_char,
    pub male_color: *const c_char,
    pub female_color: *const c_char,
    pub actor_colors_csv: *const c_char,
    pub log_cb: OifLogCallback,
}

#[repr(C)]
pub struct OifAssetsC {
    pub skeleton_hkx: OifByteSlice,
    pub female_body_nif: OifByteSlice,
    pub female_hands_nif: OifByteSlice,
    pub female_feet_nif: OifByteSlice,
    pub female_head_nif: OifByteSlice,
    pub male_body_nif: OifByteSlice,
    pub male_hands_nif: OifByteSlice,
    pub male_feet_nif: OifByteSlice,
    pub male_head_nif: OifByteSlice,
    pub male_schlong_nif: OifByteSlice,
    pub anios: *const OifAnioPair,
    pub anio_count: usize,
}

#[repr(C)]
#[derive(Default)]
pub struct OifStatsC {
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

pub struct OifEngineHandle {
    engine: RuntimeEngine,
}

unsafe fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    CStr::from_ptr(ptr).to_string_lossy().into_owned()
}

unsafe fn slice_to_vec(s: OifByteSlice) -> Vec<u8> {
    if s.data.is_null() || s.len == 0 {
        return Vec::new();
    }
    slice::from_raw_parts(s.data, s.len).to_vec()
}

fn wrap_log_cb(cb: OifLogCallback) -> Option<LogFn> {
    cb.map(|f| -> LogFn {
        Arc::new(move |level: u8, msg: &str| {
            let clean = msg.replace('\0', " ");
            if let Ok(c) = CString::new(clean) {
                f(level, c.as_ptr());
            }
        })
    })
}

/// Start the OIconForge background forging engine. Returns null on error.
#[no_mangle]
pub unsafe extern "C" fn oif_engine_start(
    cfg_ptr: *const OifConfigC,
    assets_ptr: *const OifAssetsC,
) -> *mut OifEngineHandle {
    let result = std::panic::catch_unwind(|| {
        if cfg_ptr.is_null() || assets_ptr.is_null() {
            return ptr::null_mut();
        }
        let c = &*cfg_ptr;
        let a = &*assets_ptr;

        let log_fn = wrap_log_cb(c.log_cb);
        let data_dir_str = cstr_to_string(c.data_dir);
        let theme_str = cstr_to_string(c.theme);
        let gen_mode_str = cstr_to_string(c.generation_mode);
        let gen_mode = GenerationMode::parse(&gen_mode_str);
        let on_demand_wait_ms: u32 = if c.on_demand_wait_ms < 0 {
            match gen_mode {
                GenerationMode::Prebake => 0,
                GenerationMode::OnDemand => 500,
            }
        } else {
            (c.on_demand_wait_ms as u32).min(10_000)
        };
        let excl_str = cstr_to_string(c.exclude_packs_csv);
        let exclude_packs: Vec<String> = excl_str
            .split([',', ';'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let size_clamped = ((c.icon_size.clamp(64, 256) + 3) / 4 * 4) as usize;
        let sample_time = if c.sample_time.is_finite() {
            c.sample_time.clamp(0.0, 1.0)
        } else {
            0.25
        };
        let schlong_scale = if c.schlong_scale.is_finite() {
            c.schlong_scale.clamp(0.5, 3.0)
        } else {
            1.3
        };
        let force_gender_str = cstr_to_string(c.force_gender);
        let actor_genders_str = cstr_to_string(c.actor_genders_csv);
        let male_color_str = cstr_to_string(c.male_color);
        let female_color_str = cstr_to_string(c.female_color);
        let actor_colors_str = cstr_to_string(c.actor_colors_csv);
        let actor_colors = ActorColorOverrides {
            male: parse_hex_rgb_opt(&male_color_str),
            female: parse_hex_rgb_opt(&female_color_str),
            per_actor: RuntimeConfig::parse_actor_colors_csv(&actor_colors_str),
        };
        let mut cfg = RuntimeConfig {
            data_dir: if data_dir_str.is_empty() {
                PathBuf::from("Data")
            } else {
                PathBuf::from(data_dir_str)
            },
            theme: MeshTheme::Ostim,
            custom_style_slug: None,
            custom_style: None,
            custom_style_hash: 0,
            icon_size: size_clamped,
            sample_time,
            worker_threads: c.worker_threads as usize,
            generation_mode: gen_mode,
            on_demand_wait_ms,
            skip_shipped_oiconforge_icons: c.skip_shipped_oiconforge_icons,
            forge_all_scenes: c.forge_all_scenes,
            skip_hubs: c.skip_hubs,
            theme_ostim_symbols: c.theme_ostim_symbols,
            replace_stage_symbols_with_poses: c.replace_stage_symbols_with_poses,
            exclude_packs,
            include_schlong: c.include_schlong,
            schlong_only_on_interaction: c.schlong_only_on_interaction,
            schlong_scale,
            include_furniture: c.include_furniture,
            include_anim_objects: c.include_anim_objects,
            auto_body_focus: c.auto_body_focus,
            include_magic_badge: c.include_magic_badge,
            include_climax_badge: c.include_climax_badge,
            include_intent_badge: c.include_intent_badge,
            include_activity_badge: c.include_activity_badge,
            include_pack_badge: c.include_pack_badge,
            force_gender: GenderOverride::parse(&force_gender_str),
            actor_genders: RuntimeConfig::parse_actor_genders_csv(&actor_genders_str),
            actor_colors,
        };
        cfg.apply_theme_setting(&theme_str, &log_fn);

        let mut game_anios = Vec::new();
        if !a.anios.is_null() && a.anio_count > 0 {
            let pairs = slice::from_raw_parts(a.anios, a.anio_count);
            game_anios.reserve(pairs.len());
            for pair in pairs {
                let edid = cstr_to_string(pair.edid);
                let modl = cstr_to_string(pair.modl);
                if !edid.is_empty() && !modl.is_empty() {
                    game_anios.push((edid, modl));
                }
            }
        }

        let schlong_vec = slice_to_vec(a.male_schlong_nif);
        let assets = OwnedAssetBundle {
            skeleton_hkx: slice_to_vec(a.skeleton_hkx),
            female_body_nif: slice_to_vec(a.female_body_nif),
            female_hands_nif: slice_to_vec(a.female_hands_nif),
            female_feet_nif: slice_to_vec(a.female_feet_nif),
            female_head_nif: slice_to_vec(a.female_head_nif),
            male_body_nif: slice_to_vec(a.male_body_nif),
            male_hands_nif: slice_to_vec(a.male_hands_nif),
            male_feet_nif: slice_to_vec(a.male_feet_nif),
            male_head_nif: slice_to_vec(a.male_head_nif),
            male_schlong_nif: if schlong_vec.is_empty() {
                None
            } else {
                Some(schlong_vec)
            },
            game_anios,
        };

        match RuntimeEngine::start(cfg, assets, log_fn.clone()) {
            Ok(engine) => Box::into_raw(Box::new(OifEngineHandle { engine })),
            Err(e) => {
                if let Some(ref l) = log_fn {
                    l(LOG_ERROR, &format!("oif_engine_start failed: {:#}", e));
                }
                ptr::null_mut()
            }
        }
    });

    result.unwrap_or(ptr::null_mut())
}

/// Enqueue (in `on-demand` mode) or priority-boost (in `prebake` mode) a batch of visible
/// navigation entries so worker threads forge them in parallel before the menu finishes updating.
#[no_mangle]
pub unsafe extern "C" fn oif_engine_prepare_batch(
    handle: *const OifEngineHandle,
    items: *const OifNavQueryC,
    count: usize,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if handle.is_null() || items.is_null() || count == 0 {
            return;
        }
        let h = &*handle;
        let raw = slice::from_raw_parts(items, count);
        let mut owned: Vec<(String, String, String)> = Vec::with_capacity(raw.len());
        for it in raw {
            let nid = cstr_to_string(it.node_id);
            if nid.is_empty() {
                continue;
            }
            let cur = cstr_to_string(it.current_image_path);
            let desc = cstr_to_string(it.nav_desc);
            owned.push((nid, cur, desc));
        }
        let refs: Vec<(&str, &str, &str)> = owned
            .iter()
            .map(|(a, b, c)| (a.as_str(), b.as_str(), c.as_str()))
            .collect();
        h.engine.prepare_visible_batch_with_desc(&refs);
    }));
}

/// Resolve an icon override for `(node_id, current_image_path, nav_desc)`.
///
/// Writes NUL-terminated replacement path (`"OStim/icons/OIconForge/..."`) into `out_buf`
/// and returns bytes written (excluding NUL), or `0` if the original icon should be kept.
/// `node_id` may be null/empty to resolve static theme overrides (hubs/symbols/options icons).
#[no_mangle]
pub unsafe extern "C" fn oif_engine_resolve_icon(
    handle: *const OifEngineHandle,
    node_id: *const c_char,
    current_image_path: *const c_char,
    nav_desc: *const c_char,
    out_buf: *mut c_char,
    out_buf_cap: usize,
) -> c_int {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if handle.is_null() || out_buf.is_null() || out_buf_cap == 0 {
            return 0;
        }
        let h = &*handle;
        let nid = cstr_to_string(node_id);
        let cur = cstr_to_string(current_image_path);
        let desc = cstr_to_string(nav_desc);
        if nid.is_empty() && cur.is_empty() {
            return 0;
        }

        let Some(resolved) = h.engine.resolve_icon_with_desc(&nid, &cur, &desc) else {
            return 0;
        };
        let bytes = resolved.as_bytes();
        if bytes.len() + 1 > out_buf_cap {
            return 0;
        }
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf as *mut u8, bytes.len());
        *(out_buf.add(bytes.len())) = 0;
        bytes.len() as c_int
    }));

    result.unwrap_or(0)
}

/// Resolve a static UI icon path (hub icon, OStim symbol, pack logo, Options menu item)
/// against the active theme's `OIconForge/<theme>/...` folder.
#[no_mangle]
pub unsafe extern "C" fn oif_engine_resolve_static_icon(
    handle: *const OifEngineHandle,
    current_image_path: *const c_char,
    out_buf: *mut c_char,
    out_buf_cap: usize,
) -> c_int {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if handle.is_null() || current_image_path.is_null() || out_buf.is_null() || out_buf_cap == 0
        {
            return 0;
        }
        let h = &*handle;
        let cur = cstr_to_string(current_image_path);
        if cur.is_empty() {
            return 0;
        }
        let Some(resolved) = h.engine.resolve_static_icon(&cur) else {
            return 0;
        };
        let bytes = resolved.as_bytes();
        if bytes.len() + 1 > out_buf_cap {
            return 0;
        }
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf as *mut u8, bytes.len());
        *(out_buf.add(bytes.len())) = 0;
        bytes.len() as c_int
    }));

    result.unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn oif_engine_get_stats(
    handle: *const OifEngineHandle,
    out_stats: *mut OifStatsC,
) -> bool {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if handle.is_null() || out_stats.is_null() {
            return false;
        }
        let s: RuntimeStatsSnapshot = (*handle).engine.stats();
        *out_stats = OifStatsC {
            total_scenes: s.total_scenes,
            skipped_shipped_oiconforge: s.skipped_shipped_oiconforge,
            skipped_symbols_or_hubs: s.skipped_symbols_or_hubs,
            skipped_excluded_pack: s.skipped_excluded_pack,
            skipped_missing_hkx: s.skipped_missing_hkx,
            cached_ready: s.cached_ready,
            forged_now: s.forged_now,
            failed: s.failed,
            pending: s.pending,
            scan_finished: s.scan_finished,
            all_finished: s.all_finished,
        };
        true
    }));
    result.unwrap_or(false)
}

/// Lock-free stop signal safe to call during DLL teardown (`DllMain` / `ExitProcess`).
/// Sets the atomic shutdown flag without taking any locks or joining worker threads.
#[no_mangle]
pub unsafe extern "C" fn oif_engine_signal_stop(handle: *const OifEngineHandle) {
    if !handle.is_null() {
        (*handle).engine.signal_stop();
    }
}

#[no_mangle]
pub unsafe extern "C" fn oif_engine_shutdown(handle: *mut OifEngineHandle) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if !handle.is_null() {
            let boxed = Box::from_raw(handle);
            // Drop calls `shutdown()` once (guarded by `shutdown_called`)
            drop(boxed);
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_handles_null_pointers_and_zero_capacities_safely() {
        unsafe {
            assert!(oif_engine_start(ptr::null(), ptr::null()).is_null());
            oif_engine_prepare_batch(ptr::null(), ptr::null(), 0);
            let mut buf = [0 as c_char; 16];
            assert_eq!(
                oif_engine_resolve_icon(
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    buf.as_mut_ptr(),
                    buf.len()
                ),
                0
            );
            assert_eq!(
                oif_engine_resolve_static_icon(ptr::null(), ptr::null(), buf.as_mut_ptr(), 0),
                0
            );
            let mut stats = OifStatsC::default();
            assert!(!oif_engine_get_stats(ptr::null(), &mut stats));
            oif_engine_signal_stop(ptr::null());
            oif_engine_shutdown(ptr::null_mut());
        }
    }
}
