#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

using OifLogCallback = void (*)(std::uint8_t level, const char* msg);

struct OifByteSlice {
    const std::uint8_t* data;
    std::size_t len;
};

struct OifAnioPair {
    const char* edid;
    const char* modl;
};

struct OifNavQueryC {
    const char* node_id;
    const char* current_image_path;
    const char* nav_desc;
};

struct OifConfigC {
    const char* data_dir;
    const char* theme;
    const char* generation_mode;
    const char* exclude_packs_csv;
    std::uint32_t icon_size;
    float sample_time;
    std::uint32_t worker_threads;
    std::int32_t on_demand_wait_ms;
    float schlong_scale;
    bool skip_shipped_oiconforge_icons;
    bool forge_all_scenes;
    bool skip_hubs;
    bool theme_ostim_symbols;
    bool replace_stage_symbols_with_poses;
    bool include_schlong;
    bool schlong_only_on_interaction;
    bool include_furniture;
    bool include_anim_objects;
    bool auto_body_focus;
    bool include_magic_badge;
    bool include_climax_badge;
    bool include_intent_badge;
    bool include_activity_badge;
    bool include_pack_badge;
    const char* force_gender;
    const char* actor_genders_csv;
    const char* male_color;
    const char* female_color;
    const char* actor_colors_csv;
    OifLogCallback log_cb;
};

struct OifAssetsC {
    OifByteSlice skeleton_hkx;
    OifByteSlice female_body_nif;
    OifByteSlice female_hands_nif;
    OifByteSlice female_feet_nif;
    OifByteSlice female_head_nif;
    OifByteSlice male_body_nif;
    OifByteSlice male_hands_nif;
    OifByteSlice male_feet_nif;
    OifByteSlice male_head_nif;
    OifByteSlice male_schlong_nif;
    const OifAnioPair* anios;
    std::size_t anio_count;
};

struct OifStatsC {
    std::size_t total_scenes;
    std::size_t skipped_shipped_oiconforge;
    std::size_t skipped_symbols_or_hubs;
    std::size_t skipped_excluded_pack;
    std::size_t skipped_missing_hkx;
    std::size_t cached_ready;
    std::size_t forged_now;
    std::size_t failed;
    std::size_t pending;
    bool scan_finished;
    bool all_finished;
};

struct OifEngineHandle;

OifEngineHandle* oif_engine_start(const OifConfigC* cfg, const OifAssetsC* assets);

void oif_engine_prepare_batch(
    const OifEngineHandle* handle,
    const OifNavQueryC* items,
    std::size_t count);

int oif_engine_resolve_icon(
    const OifEngineHandle* handle,
    const char* node_id,
    const char* current_image_path,
    const char* nav_desc,
    char* out_buf,
    std::size_t out_buf_cap);

int oif_engine_resolve_static_icon(
    const OifEngineHandle* handle,
    const char* current_image_path,
    char* out_buf,
    std::size_t out_buf_cap);

bool oif_engine_get_stats(const OifEngineHandle* handle, OifStatsC* out_stats);

void oif_engine_signal_stop(const OifEngineHandle* handle);

void oif_engine_shutdown(OifEngineHandle* handle);

}  // extern "C"
