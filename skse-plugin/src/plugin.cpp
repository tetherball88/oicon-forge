#include "Config.h"
#include "EngineManager.h"
#include "OStimApiHook.h"
#include "ResourceLoader.h"
#include "ScaleformHook.h"

#include <spdlog/sinks/basic_file_sink.h>
#include <spdlog/spdlog.h>

namespace {

void SetupLogging() {
    auto logDir = SKSE::log::log_directory();
    if (!logDir) {
        return;
    }

    std::filesystem::path logPath = *logDir;
    if (!std::filesystem::is_directory(logPath)) {
        logPath = logPath.parent_path();
    }
    logPath /= "OIconForge.log";

    std::error_code ec;
    std::filesystem::create_directories(logPath.parent_path(), ec);

    auto sink = std::make_shared<spdlog::sinks::basic_file_sink_mt>(logPath.string(), true);
    auto logger = std::make_shared<spdlog::logger>("OIconForge", std::move(sink));
    logger->set_level(spdlog::level::info);
    logger->flush_on(spdlog::level::info);
    logger->set_pattern("[%H:%M:%S.%e] [%l] %v");

    spdlog::set_default_logger(std::move(logger));
}

void OnDataLoaded() {
    const auto cfg = OIconForge::PluginConfig::LoadOrCreateDefault();
    if (!cfg.enabled) {
        SKSE::log::info("OIconForge is disabled in OIconForge.ini.");
        return;
    }

    SKSE::log::info(
        "Config loaded: mode='{}', waitMs={}, theme='{}', size={}, skipShippedOIconForge={}, forgeAll={}, skipHubs={}, themeSymbols={}, stagePoses={}, schlongOnlyOnInteraction={}, excludePacks='{}'",
        cfg.generationMode,
        cfg.onDemandWaitMs,
        cfg.theme,
        cfg.iconSize,
        cfg.skipShippedOIconForgeIcons,
        cfg.forgeAllScenes,
        cfg.skipHubs,
        cfg.themeOStimSymbols,
        cfg.replaceStageSymbolsWithPoses,
        cfg.schlongOnlyOnInteraction,
        cfg.excludePacks);

    OIconForge::LoadedAssets assets;
    if (!OIconForge::ResourceLoader::LoadBaseAssets(cfg, assets)) {
        SKSE::log::error("Failed to load required Skyrim character meshes/skeleton. OIconForge will stay inactive.");
        return;
    }

    if (!OIconForge::EngineManager::GetSingleton()->Start(cfg, assets)) {
        SKSE::log::error("Failed to start OIconForge background engine.");
        return;
    }

    // Attach live UI hooks (both standard Scaleform OstimSceneMenu and OStim Thread API / OStim Prism)
    OIconForge::ScaleformHook::GetSingleton()->Register();
    OIconForge::OStimApiHook::TryInstall();
}

void OnSKSEMessage(SKSE::MessagingInterface::Message* a_msg) {
    if (!a_msg) return;
    switch (a_msg->type) {
        case SKSE::MessagingInterface::kDataLoaded:
            OnDataLoaded();
            break;
        case SKSE::MessagingInterface::kPostLoadGame:
        case SKSE::MessagingInterface::kNewGame:
            OIconForge::ScaleformHook::GetSingleton()->ScheduleInstall();
            OIconForge::EngineManager::GetSingleton()->LogStatusSummary();
            break;
        default:
            break;
    }
}

}  // namespace

SKSEPluginLoad(const SKSE::LoadInterface* a_skse) {
    SKSE::Init(a_skse);
    SetupLogging();

    const auto* plugin = SKSE::PluginDeclaration::GetSingleton();
    SKSE::log::info("{} {} loading...", plugin->GetName(), plugin->GetVersion().string());

    if (const auto* messaging = SKSE::GetMessagingInterface()) {
        if (!messaging->RegisterListener(OnSKSEMessage)) {
            SKSE::log::critical("Failed to register SKSE messaging listener.");
            return false;
        }
    } else {
        SKSE::log::critical("SKSE messaging interface unavailable.");
        return false;
    }

    SKSE::log::info("{} initialized; waiting for kDataLoaded.", plugin->GetName());
    return true;
}
