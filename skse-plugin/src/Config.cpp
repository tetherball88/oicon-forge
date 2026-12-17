#include "Config.h"
#include "ResourceLoader.h"

#include <cctype>
#include <filesystem>
#include <fstream>
#include <sstream>

namespace OIconForge {
namespace {

std::filesystem::path GetIniPath() {
    return ResourceLoader::GetSkyrimDataDir() / "SKSE" / "Plugins" / "OIconForge.ini";
}

std::string Trim(std::string_view sv) {
    std::size_t start = 0;
    while (start < sv.size() && std::isspace(static_cast<unsigned char>(sv[start]))) {
        ++start;
    }
    std::size_t end = sv.size();
    while (end > start && std::isspace(static_cast<unsigned char>(sv[end - 1]))) {
        --end;
    }
    return std::string(sv.substr(start, end - start));
}

std::string ToLower(std::string_view sv) {
    std::string out(sv);
    std::transform(out.begin(), out.end(), out.begin(), [](unsigned char c) {
        return static_cast<char>(std::tolower(c));
    });
    return out;
}

bool ParseBool(std::string_view sv, bool fallback) {
    auto v = ToLower(Trim(sv));
    if (v == "true" || v == "1" || v == "yes" || v == "on") return true;
    if (v == "false" || v == "0" || v == "no" || v == "off") return false;
    return fallback;
}

std::uint32_t ParseUInt(std::string_view sv, std::uint32_t fallback) {
    try {
        auto t = Trim(sv);
        if (t.empty()) return fallback;
        return static_cast<std::uint32_t>(std::stoul(t));
    } catch (...) {
        return fallback;
    }
}

std::int32_t ParseInt(std::string_view sv, std::int32_t fallback) {
    try {
        auto t = Trim(sv);
        if (t.empty()) return fallback;
        return static_cast<std::int32_t>(std::stol(t));
    } catch (...) {
        return fallback;
    }
}

float ParseFloat(std::string_view sv, float fallback) {
    try {
        auto t = Trim(sv);
        if (t.empty()) return fallback;
        return std::stof(t);
    } catch (...) {
        return fallback;
    }
}

void WriteDefaultIni(const std::filesystem::path& path) {
    std::error_code ec;
    std::filesystem::create_directories(path.parent_path(), ec);
    std::ofstream out(path, std::ios::out | std::ios::trunc);
    if (!out.is_open()) {
        SKSE::log::warn("Could not write default INI to {}", path.string());
        return;
    }
    out << "; OIconForge SKSE Plugin Configuration\n"
           "[General]\n"
           "Enabled = true\n"
           "; Themes: ostim | neon | skyrim-gold | minimal-white | parchment | clay\n"
           ";         or any custom style ID exported from Studio into Data/SKSE/Plugins/OIconForge/styles/<id>.json\n"
           "Theme = ostim\n"
           "; GenerationMode:\n"
           ";   prebake   - Forge all missing icons in the background automatically on Skyrim startup\n"
           ";               (with on-demand priority boost if you open a scene before prebake finishes)\n"
           ";   on-demand - Do NOT pre-forge at startup; only forge icons when an OStim menu shows them\n"
           "GenerationMode = prebake\n"
           "; Max wait (ms) for newly queued visible icons on first menu open (-1 = auto: 0 prebake / 500 on-demand; 0 = async)\n"
           "OnDemandWaitMs = -1\n"
           "IconSize = 128\n"
           "SampleTime = 0.25\n"
           "WorkerThreads = 0\n\n"
           "[Filtering]\n"
           "; Skip generating (and preserve/use) pre-baked OIconForge icons shipped with animation packs\n"
           "; (Interface/OStim/icons/OIconForge/... outside OIconForge/Auto/). All other icons (blank,\n"
           "; stock OStim placeholders, and 3rd-party icons) are automatically forged and replaced.\n"
           "SkipShippedOIconForgeIcons = true\n"
           "; true (default) = forge all eligible non-hub scenes; false = only non-symbol navigated scenes\n"
           "ForgeAllScenes = true\n"
           "SkipHubs = true\n"
           "; Restyle OStim's utility symbols (OStim/symbols/*) using matching OIconForge/<theme>/OStim/symbols/ files when installed\n"
           "ThemeOStimSymbols = true\n"
           "; Replace stage progression arrows (Next/Back/Climax/arrow_right/arrow_left/meter_*) with forged pose icons of the target stage\n"
           "ReplaceStageSymbolsWithPoses = true\n"
           "; Optional comma-separated modpacks or scene folders to skip (e.g. OStim)\n"
           "ExcludePacks =\n\n"
           "[Rendering]\n"
           "IncludeSchlong = true\n"
           "; Only render male schlong on scenes whose OStim actions involve penis/testicles interaction (hides it on standing/hugging/kissing/dancing)\n"
           "SchlongOnlyOnInteraction = true\n"
           "SchlongScale = 1.3\n"
           "IncludeFurniture = true\n"
           "IncludeAnimObjects = true\n"
           "AutoBodyFocus = true\n"
           "IncludeMagicBadge = true\n"
           "IncludeClimaxBadge = true\n"
           "IncludeIntentBadge = true\n"
           "IncludeActivityBadge = true\n"
           "IncludePackBadge = true\n\n"
           "[Actors]\n"
           "; Global rendered body gender override: auto | female | male | swap\n"
           "ForceGender = auto\n"
           "; Per-actor-index gender overrides (0..5): auto | female | male | swap (blank = inherit ForceGender)\n"
           "Actor0Gender =\n"
           "Actor1Gender =\n"
           "Actor2Gender =\n"
           "Actor3Gender =\n"
           "Actor4Gender =\n"
           "Actor5Gender =\n"
           "; Optional sex-based color overrides (#RRGGBB hex, blank = theme default)\n"
           "MaleColor =\n"
           "FemaleColor =\n"
           "; Optional per-actor-index color overrides (#RRGGBB hex, takes priority over MaleColor/FemaleColor and theme)\n"
           "Actor0Color =\n"
           "Actor1Color =\n"
           "Actor2Color =\n"
           "Actor3Color =\n"
           "Actor4Color =\n"
           "Actor5Color =\n\n"
           "[Assets]\n"
           "SkeletonPath =\n"
           "SchlongNifPath =\n";
}

}  // namespace

PluginConfig PluginConfig::LoadOrCreateDefault() {
    PluginConfig cfg;
    const std::filesystem::path iniPath = GetIniPath();

    if (!std::filesystem::exists(iniPath)) {
        SKSE::log::info("INI not found at {}, creating default configuration.", iniPath.string());
        WriteDefaultIni(iniPath);
        return cfg;
    }

    std::ifstream in(iniPath);
    if (!in.is_open()) {
        SKSE::log::warn("Failed to open {}, using defaults.", iniPath.string());
        return cfg;
    }

    std::string line;
    while (std::getline(in, line)) {
        // Strip UTF-8 BOM on first line if present
        if (line.size() >= 3 &&
            static_cast<unsigned char>(line[0]) == 0xEF &&
            static_cast<unsigned char>(line[1]) == 0xBB &&
            static_cast<unsigned char>(line[2]) == 0xBF) {
            line.erase(0, 3);
        }

        auto semiPos = line.find(';');
        if (semiPos != std::string::npos) {
            line.erase(semiPos);
        }
        auto trimmed = Trim(line);
        if (trimmed.empty() || trimmed.front() == '[' || trimmed.front() == '#') {
            continue;
        }
        auto eq = trimmed.find('=');
        if (eq == std::string::npos) {
            continue;
        }

        auto key = ToLower(Trim(std::string_view(trimmed).substr(0, eq)));
        auto val = Trim(std::string_view(trimmed).substr(eq + 1));

        if (key == "enabled") cfg.enabled = ParseBool(val, cfg.enabled);
        else if (key == "theme") { if (!val.empty()) cfg.theme = val; }
        else if (key == "generationmode") { if (!val.empty()) cfg.generationMode = val; }
        else if (key == "ondemandwaitms") cfg.onDemandWaitMs = ParseInt(val, cfg.onDemandWaitMs);
        else if (key == "iconsize") cfg.iconSize = ParseUInt(val, cfg.iconSize);
        else if (key == "sampletime") cfg.sampleTime = ParseFloat(val, cfg.sampleTime);
        else if (key == "workerthreads") cfg.workerThreads = ParseUInt(val, cfg.workerThreads);
        else if (key == "skipshippedoiconforgeicons") cfg.skipShippedOIconForgeIcons = ParseBool(val, cfg.skipShippedOIconForgeIcons);
        else if (key == "forgeallscenes") cfg.forgeAllScenes = ParseBool(val, cfg.forgeAllScenes);
        else if (key == "skiphubs") cfg.skipHubs = ParseBool(val, cfg.skipHubs);
        else if (key == "themeostimsymbols" || key == "replaceostimsymbols") cfg.themeOStimSymbols = ParseBool(val, cfg.themeOStimSymbols);
        else if (key == "replacestagesymbolswithposes") cfg.replaceStageSymbolsWithPoses = ParseBool(val, cfg.replaceStageSymbolsWithPoses);
        else if (key == "excludepacks") cfg.excludePacks = val;
        else if (key == "includeschlong") cfg.includeSchlong = ParseBool(val, cfg.includeSchlong);
        else if (key == "schlongonlyoninteraction") cfg.schlongOnlyOnInteraction = ParseBool(val, cfg.schlongOnlyOnInteraction);
        else if (key == "schlongscale") cfg.schlongScale = ParseFloat(val, cfg.schlongScale);
        else if (key == "includefurniture") cfg.includeFurniture = ParseBool(val, cfg.includeFurniture);
        else if (key == "includeanimobjects") cfg.includeAnimObjects = ParseBool(val, cfg.includeAnimObjects);
        else if (key == "autobodyfocus") cfg.autoBodyFocus = ParseBool(val, cfg.autoBodyFocus);
        else if (key == "includemagicbadge") cfg.includeMagicBadge = ParseBool(val, cfg.includeMagicBadge);
        else if (key == "includeclimaxbadge") cfg.includeClimaxBadge = ParseBool(val, cfg.includeClimaxBadge);
        else if (key == "includeintentbadge") cfg.includeIntentBadge = ParseBool(val, cfg.includeIntentBadge);
        else if (key == "includeactivitybadge") cfg.includeActivityBadge = ParseBool(val, cfg.includeActivityBadge);
        else if (key == "includepackbadge") cfg.includePackBadge = ParseBool(val, cfg.includePackBadge);
        else if (key == "forcegender") { if (!val.empty()) cfg.forceGender = val; }
        else if (key == "actor0gender") cfg.actorGenders[0] = val;
        else if (key == "actor1gender") cfg.actorGenders[1] = val;
        else if (key == "actor2gender") cfg.actorGenders[2] = val;
        else if (key == "actor3gender") cfg.actorGenders[3] = val;
        else if (key == "actor4gender") cfg.actorGenders[4] = val;
        else if (key == "actor5gender") cfg.actorGenders[5] = val;
        else if (key == "malecolor") cfg.maleColor = val;
        else if (key == "femalecolor") cfg.femaleColor = val;
        else if (key == "actor0color") cfg.actorColors[0] = val;
        else if (key == "actor1color") cfg.actorColors[1] = val;
        else if (key == "actor2color") cfg.actorColors[2] = val;
        else if (key == "actor3color") cfg.actorColors[3] = val;
        else if (key == "actor4color") cfg.actorColors[4] = val;
        else if (key == "actor5color") cfg.actorColors[5] = val;
        else if (key == "skeletonpath") cfg.skeletonPath = val;
        else if (key == "schlongnifpath") cfg.schlongNifPath = val;
    }

    return cfg;
}

}  // namespace OIconForge
