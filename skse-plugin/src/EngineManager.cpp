#include "EngineManager.h"

namespace OIconForge {
namespace {

void RustLogBridge(std::uint8_t level, const char* msg) {
    if (!msg) return;
    switch (level) {
        case 0:
            SKSE::log::info("[Core] {}", msg);
            break;
        case 1:
            SKSE::log::warn("[Core] {}", msg);
            break;
        case 2:
            SKSE::log::error("[Core] {}", msg);
            break;
        default:
            SKSE::log::debug("[Core] {}", msg);
            break;
    }
}

OifByteSlice ToSlice(const std::vector<std::uint8_t>& vec) {
    return OifByteSlice{
        vec.empty() ? nullptr : vec.data(),
        vec.size(),
    };
}

}  // namespace

bool EngineManager::Start(const PluginConfig& cfg, const LoadedAssets& assets) {
    std::unique_lock lock(_handleMutex);
    if (_handle) {
        return true;
    }

    std::vector<OifAnioPair> anioPairs;
    anioPairs.reserve(assets.gameAnios.size());
    for (const auto& [edid, modl] : assets.gameAnios) {
        anioPairs.push_back(OifAnioPair{edid.c_str(), modl.c_str()});
    }

    const std::string dataDirUtf8 = ResourceLoader::GetSkyrimDataDir().string();

    auto joinCsv = [](const auto& arr) {
        std::string out;
        for (std::size_t i = 0; i < arr.size(); ++i) {
            if (i > 0) out.push_back(',');
            out += arr[i];
        }
        return out;
    };
    const std::string actorGendersCsv = joinCsv(cfg.actorGenders);
    const std::string actorColorsCsv = joinCsv(cfg.actorColors);

    OifConfigC cCfg{};
    cCfg.data_dir = dataDirUtf8.c_str();
    cCfg.theme = cfg.theme.c_str();
    cCfg.generation_mode = cfg.generationMode.c_str();
    cCfg.exclude_packs_csv = cfg.excludePacks.c_str();
    cCfg.icon_size = cfg.iconSize;
    cCfg.sample_time = cfg.sampleTime;
    cCfg.worker_threads = cfg.workerThreads;
    cCfg.on_demand_wait_ms = cfg.onDemandWaitMs;
    cCfg.schlong_scale = cfg.schlongScale;
    cCfg.skip_shipped_oiconforge_icons = cfg.skipShippedOIconForgeIcons;
    cCfg.forge_all_scenes = cfg.forgeAllScenes;
    cCfg.skip_hubs = cfg.skipHubs;
    cCfg.theme_ostim_symbols = cfg.themeOStimSymbols;
    cCfg.replace_stage_symbols_with_poses = cfg.replaceStageSymbolsWithPoses;
    cCfg.include_schlong = cfg.includeSchlong;
    cCfg.schlong_only_on_interaction = cfg.schlongOnlyOnInteraction;
    cCfg.include_furniture = cfg.includeFurniture;
    cCfg.include_anim_objects = cfg.includeAnimObjects;
    cCfg.auto_body_focus = cfg.autoBodyFocus;
    cCfg.include_magic_badge = cfg.includeMagicBadge;
    cCfg.include_climax_badge = cfg.includeClimaxBadge;
    cCfg.include_intent_badge = cfg.includeIntentBadge;
    cCfg.include_activity_badge = cfg.includeActivityBadge;
    cCfg.include_pack_badge = cfg.includePackBadge;
    cCfg.force_gender = cfg.forceGender.c_str();
    cCfg.actor_genders_csv = actorGendersCsv.c_str();
    cCfg.male_color = cfg.maleColor.c_str();
    cCfg.female_color = cfg.femaleColor.c_str();
    cCfg.actor_colors_csv = actorColorsCsv.c_str();
    cCfg.log_cb = &RustLogBridge;

    OifAssetsC cAssets{};
    cAssets.skeleton_hkx = ToSlice(assets.skeletonHkx);
    cAssets.female_body_nif = ToSlice(assets.femaleBodyNif);
    cAssets.female_hands_nif = ToSlice(assets.femaleHandsNif);
    cAssets.female_feet_nif = ToSlice(assets.femaleFeetNif);
    cAssets.female_head_nif = ToSlice(assets.femaleHeadNif);
    cAssets.male_body_nif = ToSlice(assets.maleBodyNif);
    cAssets.male_hands_nif = ToSlice(assets.maleHandsNif);
    cAssets.male_feet_nif = ToSlice(assets.maleFeetNif);
    cAssets.male_head_nif = ToSlice(assets.maleHeadNif);
    cAssets.male_schlong_nif = ToSlice(assets.maleSchlongNif);
    cAssets.anios = anioPairs.empty() ? nullptr : anioPairs.data();
    cAssets.anio_count = anioPairs.size();

    _handle = oif_engine_start(&cCfg, &cAssets);
    if (!_handle) {
        SKSE::log::error("oif_engine_start returned null.");
        return false;
    }

    _running.store(true, std::memory_order_release);
    SKSE::log::info("OIconForge runtime background engine started.");
    return true;
}

void EngineManager::Shutdown() {
    OifEngineHandle* h = nullptr;
    {
        std::unique_lock lock(_handleMutex);
        _running.store(false, std::memory_order_release);
        h = _handle;
        _handle = nullptr;
    }
    if (h) {
        oif_engine_shutdown(h);
    }
}

void EngineManager::SignalProcessExit() {
    // Runs during DllMain(DLL_PROCESS_DETACH) under the Windows Loader Lock.
    // Never acquire mutexes or join background threads here; only set the lock-free stop flag.
    _running.store(false, std::memory_order_release);
    if (auto* h = _handle) {
        oif_engine_signal_stop(h);
    }
}

const char* EngineManager::InternString(std::string_view sv) {
    {
        std::shared_lock lock(_internMutex);
        auto it = _internIndex.find(sv);
        if (it != _internIndex.end()) {
            return it->second;
        }
    }
    std::unique_lock lock(_internMutex);
    auto it = _internIndex.find(sv);
    if (it != _internIndex.end()) {
        return it->second;
    }
    const std::string& stored = _internPool.emplace_back(sv);
    const char* ptr = stored.c_str();
    _internIndex.emplace(std::string_view(ptr, stored.size()), ptr);
    return ptr;
}

void EngineManager::PrepareBatch(const std::vector<OifNavQueryC>& items) {
    if (items.empty() || !_running.load(std::memory_order_acquire)) {
        return;
    }
    std::shared_lock lock(_handleMutex);
    if (!_handle) {
        return;
    }
    oif_engine_prepare_batch(_handle, items.data(), items.size());
}

const char* EngineManager::ResolveIcon(const char* nodeId, const char* currentImagePath, const char* navDesc) {
    if (!_running.load(std::memory_order_acquire)) {
        return nullptr;
    }
    const bool hasNode = nodeId && nodeId[0] != '\0';
    const bool hasImg = currentImagePath && currentImagePath[0] != '\0';
    if (!hasNode && !hasImg) {
        return nullptr;
    }
    char buf[512];
    int written = 0;
    {
        std::shared_lock lock(_handleMutex);
        if (!_handle) {
            return nullptr;
        }
        written = oif_engine_resolve_icon(
            _handle,
            hasNode ? nodeId : "",
            hasImg ? currentImagePath : "",
            navDesc ? navDesc : "",
            buf,
            sizeof(buf));
    }
    if (written <= 0) {
        return nullptr;
    }
    return InternString(std::string_view(buf, static_cast<std::size_t>(written)));
}

const char* EngineManager::ResolveStaticIcon(const char* currentImagePath) {
    if (!_running.load(std::memory_order_acquire) || !currentImagePath || currentImagePath[0] == '\0') {
        return nullptr;
    }
    char buf[512];
    int written = 0;
    {
        std::shared_lock lock(_handleMutex);
        if (!_handle) {
            return nullptr;
        }
        written = oif_engine_resolve_static_icon(
            _handle,
            currentImagePath,
            buf,
            sizeof(buf));
    }
    if (written <= 0) {
        return nullptr;
    }
    return InternString(std::string_view(buf, static_cast<std::size_t>(written)));
}

bool EngineManager::GetStats(OifStatsC& outStats) const {
    if (!_running.load(std::memory_order_acquire)) {
        return false;
    }
    std::shared_lock lock(_handleMutex);
    if (!_handle) return false;
    return oif_engine_get_stats(_handle, &outStats);
}

void EngineManager::LogStatusSummary() const {
    OifStatsC s{};
    if (!GetStats(s)) return;
    SKSE::log::info(
        "Status: scenes={} | ready(cached={}, forged={}) | pending={} | skipped(shippedOIF={}, hub/sym={}, excl={}, noHkx={}) | failed={} | done={}",
        s.total_scenes,
        s.cached_ready,
        s.forged_now,
        s.pending,
        s.skipped_shipped_oiconforge,
        s.skipped_symbols_or_hubs,
        s.skipped_excluded_pack,
        s.skipped_missing_hkx,
        s.failed,
        s.all_finished);
}

}  // namespace OIconForge
