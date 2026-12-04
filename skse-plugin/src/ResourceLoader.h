#pragma once

#include "Config.h"

#include <cstdint>
#include <filesystem>
#include <string>
#include <utility>
#include <vector>

namespace OIconForge {

struct LoadedAssets {
    std::vector<std::uint8_t> skeletonHkx;
    std::vector<std::uint8_t> femaleBodyNif;
    std::vector<std::uint8_t> femaleHandsNif;
    std::vector<std::uint8_t> femaleFeetNif;
    std::vector<std::uint8_t> femaleHeadNif;
    std::vector<std::uint8_t> maleBodyNif;
    std::vector<std::uint8_t> maleHandsNif;
    std::vector<std::uint8_t> maleFeetNif;
    std::vector<std::uint8_t> maleHeadNif;
    std::vector<std::uint8_t> maleSchlongNif;
    std::vector<std::pair<std::string, std::string>> gameAnios;
};

class ResourceLoader {
public:
    /// Resolve Skyrim's `Data` directory robustly even if a launcher altered the process CWD.
    static std::filesystem::path GetSkyrimDataDir();

    /// Must be called on Skyrim's main thread at kDataLoaded.
    /// Reads base skeleton, female/male character NIFs, optional schlong NIF via Skyrim's
    /// loose Data/ + RE::BSResourceNiBinaryStream (BSA-aware), and collects TESObjectANIO records.
    static bool LoadBaseAssets(const PluginConfig& cfg, LoadedAssets& out);

    /// Read a file relative to Skyrim's Data/ folder (e.g. "meshes\\actors\\...\\femalebody_1.nif")
    /// checking loose override first, then Skyrim's BSResource stream (loose + BSAs).
    static bool ReadSkyrimAsset(const std::string& relPath, std::vector<std::uint8_t>& outBytes);
};

}  // namespace OIconForge
