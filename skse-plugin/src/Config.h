#pragma once

#include <array>
#include <cstdint>
#include <string>

namespace OIconForge {

struct PluginConfig {
    bool enabled = true;
    std::string theme = "ostim";
    std::string generationMode = "prebake";  // "prebake" | "on-demand"
    std::int32_t onDemandWaitMs = -1;        // -1 = auto (0 in prebake, 500 in on-demand)
    std::uint32_t iconSize = 128;
    float sampleTime = 0.25f;
    std::uint32_t workerThreads = 0;

    bool skipShippedOIconForgeIcons = true;
    bool forgeAllScenes = true;
    bool skipHubs = true;
    bool themeOStimSymbols = true;
    bool replaceStageSymbolsWithPoses = true;
    std::string excludePacks;

    bool includeSchlong = true;
    bool schlongOnlyOnInteraction = true;
    float schlongScale = 1.3f;
    bool includeFurniture = true;
    bool includeAnimObjects = true;
    bool autoBodyFocus = true;
    bool includeMagicBadge = true;
    bool includeClimaxBadge = true;
    bool includeIntentBadge = true;
    bool includeActivityBadge = true;
    bool includePackBadge = true;

    std::string forceGender = "auto";           // "auto" | "female" | "male" | "swap"
    std::array<std::string, 6> actorGenders{};  // per-actor-index (0..5) gender overrides
    std::string maleColor;                      // optional #RRGGBB hex
    std::string femaleColor;                    // optional #RRGGBB hex
    std::array<std::string, 6> actorColors{};   // per-actor-index (0..5) #RRGGBB hex overrides

    std::string skeletonPath;
    std::string schlongNifPath;

    static PluginConfig LoadOrCreateDefault();
};

}  // namespace OIconForge
