#include "ResourceLoader.h"

#include <filesystem>
#include <fstream>

namespace OIconForge {
namespace {

constexpr std::uint32_t kMaxAssetBytes = 64u * 1024u * 1024u;  // 64 MB safety cap

bool ReadDiskFile(const std::filesystem::path& path, std::vector<std::uint8_t>& outBytes) {
    std::error_code ec;
    if (!std::filesystem::is_regular_file(path, ec)) {
        return false;
    }
    std::ifstream f(path, std::ios::binary | std::ios::ate);
    if (!f.is_open()) {
        return false;
    }
    const auto sz = f.tellg();
    if (sz <= 0 || static_cast<std::uint64_t>(sz) > kMaxAssetBytes) {
        return false;
    }
    f.seekg(0, std::ios::beg);
    outBytes.resize(static_cast<std::size_t>(sz));
    if (!f.read(reinterpret_cast<char*>(outBytes.data()), sz)) {
        outBytes.clear();
        return false;
    }
    return true;
}

std::string NormalizeRelBackslash(std::string s) {
    std::replace(s.begin(), s.end(), '/', '\\');
    while (!s.empty() && s.front() == '\\') {
        s.erase(s.begin());
    }
    // Strip leading "data\\" if user supplied it in INI
    if (s.size() >= 5 &&
        (s[0] == 'd' || s[0] == 'D') &&
        (s[1] == 'a' || s[1] == 'A') &&
        (s[2] == 't' || s[2] == 'T') &&
        (s[3] == 'a' || s[3] == 'A') &&
        s[4] == '\\') {
        s.erase(0, 5);
    }
    return s;
}

bool TryReadAny(const std::vector<std::string>& candidates, std::vector<std::uint8_t>& out, std::string& matched) {
    for (const auto& c : candidates) {
        if (c.empty()) continue;
        if (ResourceLoader::ReadSkyrimAsset(c, out)) {
            matched = c;
            return true;
        }
    }
    return false;
}

}  // namespace

std::filesystem::path ResourceLoader::GetSkyrimDataDir() {
    static const std::filesystem::path cached = []() -> std::filesystem::path {
        std::error_code ec;
        std::filesystem::path cwdData("Data");
        if (std::filesystem::is_directory(cwdData, ec)) {
            return cwdData;
        }
        wchar_t exeBuf[MAX_PATH * 4]{};
        const DWORD len = GetModuleFileNameW(nullptr, exeBuf, static_cast<DWORD>(std::size(exeBuf)));
        if (len > 0 && len < std::size(exeBuf)) {
            std::filesystem::path exeData = std::filesystem::path(exeBuf).parent_path() / L"Data";
            if (std::filesystem::is_directory(exeData, ec)) {
                return exeData;
            }
        }
        return cwdData;
    }();
    return cached;
}

bool ResourceLoader::ReadSkyrimAsset(const std::string& relPath, std::vector<std::uint8_t>& outBytes) {
    outBytes.clear();
    const std::string norm = NormalizeRelBackslash(relPath);
    if (norm.empty()) {
        return false;
    }

    const auto dataDir = GetSkyrimDataDir();

    // 1. Check optional OIconForge bundled/user override meshes folder first
    const auto fname = std::filesystem::path(norm).filename();
    if (!fname.empty()) {
        const auto overridePath = dataDir / "SKSE" / "Plugins" / "OIconForge" / "meshes" / fname;
        if (ReadDiskFile(overridePath, outBytes)) {
            return true;
        }
    }

    // 2. Check loose file in virtual Data/ (MO2 USVFS / Vortex hardlinks / manual Data/)
    const auto loosePath = dataDir / norm;
    if (ReadDiskFile(loosePath, outBytes)) {
        return true;
    }

    // 3. Fall back to Skyrim's BSResourceNiBinaryStream (transparently reads all loaded BSAs)
    RE::BSResourceNiBinaryStream stream(norm.c_str());
    if (!stream.good()) {
        return false;
    }

    RE::NiBinaryStream::BufferInfo info{};
    stream.get_info(info);
    std::uint32_t total = info.totalSize;
    if (total == 0 && stream.stream) {
        total = stream.stream->totalSize;
    }
    if (total == 0 || total > kMaxAssetBytes) {
        return false;
    }

    outBytes.resize(total);
    if (!stream.read(reinterpret_cast<char*>(outBytes.data()), total)) {
        outBytes.clear();
        return false;
    }
    return true;
}

bool ResourceLoader::LoadBaseAssets(const PluginConfig& cfg, LoadedAssets& out) {
    std::string matched;

    // 1. Skeleton HKX (XPMSSE or vanilla)
    {
        std::vector<std::string> skelCandidates;
        if (!cfg.skeletonPath.empty()) skelCandidates.push_back(cfg.skeletonPath);
        skelCandidates.emplace_back(R"(meshes\actors\character\character assets\skeleton.hkx)");
        skelCandidates.emplace_back(R"(meshes\actors\character\character assets female\skeleton_female.hkx)");
        if (!TryReadAny(skelCandidates, out.skeletonHkx, matched)) {
            SKSE::log::error("Failed to load character skeleton.hkx from Data/ or BSAs.");
            return false;
        }
        SKSE::log::info("Loaded skeleton: {} ({} bytes)", matched, out.skeletonHkx.size());
    }

    // 2. Female meshes
    if (!TryReadAny({
            R"(meshes\actors\character\character assets\femalebody_1.nif)",
            R"(meshes\actors\character\character assets\femalebody_0.nif)",
        }, out.femaleBodyNif, matched)) {
        SKSE::log::error("Failed to load femalebody NIF.");
        return false;
    }
    SKSE::log::debug("Loaded female body: {} ({} bytes)", matched, out.femaleBodyNif.size());

    if (!TryReadAny({
            R"(meshes\actors\character\character assets\femalehands_1.nif)",
            R"(meshes\actors\character\character assets\femalehands_0.nif)",
        }, out.femaleHandsNif, matched)) {
        SKSE::log::error("Failed to load femalehands NIF.");
        return false;
    }

    if (!TryReadAny({
            R"(meshes\actors\character\character assets\femalefeet_1.nif)",
            R"(meshes\actors\character\character assets\femalefeet_0.nif)",
        }, out.femaleFeetNif, matched)) {
        SKSE::log::error("Failed to load femalefeet NIF.");
        return false;
    }

    if (!TryReadAny({
            R"(meshes\actors\character\character assets\femalehead.nif)",
            R"(meshes\KL\High Poly Head\femalehead.nif)",
        }, out.femaleHeadNif, matched)) {
        SKSE::log::error("Failed to load femalehead NIF.");
        return false;
    }

    // 3. Male meshes
    if (!TryReadAny({
            R"(meshes\actors\character\character assets\malebody_1.nif)",
            R"(meshes\actors\character\character assets\malebody_0.nif)",
        }, out.maleBodyNif, matched)) {
        SKSE::log::error("Failed to load malebody NIF.");
        return false;
    }
    SKSE::log::debug("Loaded male body: {} ({} bytes)", matched, out.maleBodyNif.size());

    if (!TryReadAny({
            R"(meshes\actors\character\character assets\malehands_1.nif)",
            R"(meshes\actors\character\character assets\malehands_0.nif)",
        }, out.maleHandsNif, matched)) {
        SKSE::log::error("Failed to load malehands NIF.");
        return false;
    }

    if (!TryReadAny({
            R"(meshes\actors\character\character assets\malefeet_1.nif)",
            R"(meshes\actors\character\character assets\malefeet_0.nif)",
        }, out.maleFeetNif, matched)) {
        SKSE::log::error("Failed to load malefeet NIF.");
        return false;
    }

    if (!TryReadAny({
            R"(meshes\actors\character\character assets\malehead.nif)",
            R"(meshes\KL\High Poly Head\malehead.nif)",
        }, out.maleHeadNif, matched)) {
        SKSE::log::warn("malehead.nif not found; falling back to femalehead.nif for male silhouette head.");
        out.maleHeadNif = out.femaleHeadNif;
    }

    // 4. Optional male genital NIF (TNG v3/v4+, legacy TNG, SOS, ERF, or live Slot 52 TESObjectARMA discovery)
    if (cfg.includeSchlong) {
        std::vector<std::string> schlongCandidates;
        if (!cfg.schlongNifPath.empty()) schlongCandidates.push_back(cfg.schlongNifPath);

        // Modern The New Gentleman (TNG v3/v4+ & HIMBO Output)
        schlongCandidates.emplace_back(R"(meshes\actors\character\character assets\TNG\r_genitals_1.nif)");
        schlongCandidates.emplace_back(R"(meshes\actors\character\character assets\TNG\r2_genitals_1.nif)");
        schlongCandidates.emplace_back(R"(meshes\actors\character\character assets\TNG\c_genitals_1.nif)");
        schlongCandidates.emplace_back(R"(meshes\actors\character\character assets\TNG\m_genitals_1.nif)");
        schlongCandidates.emplace_back(R"(meshes\actors\character\character assets\TNG\m2_genitals_1.nif)");

        // Legacy TNG / SOS / ERF paths
        schlongCandidates.emplace_back(R"(meshes\TNG\Malegenitals\MaleGenitals_1.nif)");
        schlongCandidates.emplace_back(R"(meshes\TheNewGentleman\Malegenitals\MaleGenitals_1.nif)");
        schlongCandidates.emplace_back(R"(meshes\actors\character\character assets\TNG_Malegenitals_1.nif)");
        schlongCandidates.emplace_back(R"(meshes\ERF_SoS_Whanger\male_whanger_1.nif)");
        schlongCandidates.emplace_back(R"(meshes\actors\character\character assets\SOS\VectorPlexus Regular\Malegenitals_1.nif)");
        schlongCandidates.emplace_back(R"(meshes\actors\character\character assets\SOS\VectorPlexus Muscular\Malegenitals_1.nif)");
        schlongCandidates.emplace_back(R"(meshes\actors\character\character assets\SOS\Smurf Average\Malegenitals_1.nif)");
        schlongCandidates.emplace_back(R"(meshes\actors\character\character assets\SOS\Malegenitals_1.nif)");

        bool foundSchlong = TryReadAny(schlongCandidates, out.maleSchlongNif, matched);

        // Fallback: dynamically inspect loaded Slot 52 (kModPelvisSecondary) TESObjectARMA records
        // matching known male genital naming conventions so custom TNG/SOS/TRX/SAM addons work
        // without accidentally picking up non-genital Slot 52 armor (underwear, belts, tails).
        if (!foundSchlong) {
            if (auto* dh = RE::TESDataHandler::GetSingleton()) {
                std::vector<std::string> preferredModels;
                const auto& armas = dh->GetFormArray<RE::TESObjectARMA>();
                for (const auto* arma : armas) {
                    if (!arma || !arma->HasPartOf(RE::BGSBipedObjectForm::BipedObjectSlot::kModPelvisSecondary)) {
                        continue;
                    }
                    const char* rawModel = arma->bipedModels[RE::SEXES::kMale].GetModel();
                    if (!rawModel || rawModel[0] == '\0') {
                        continue;
                    }
                    std::string m(rawModel);
                    std::string ml = m;
                    std::transform(ml.begin(), ml.end(), ml.begin(), [](unsigned char c) {
                        return static_cast<char>(std::tolower(c));
                    });
                    if (ml.find("blank") != std::string::npos ||
                        ml.find("empty") != std::string::npos ||
                        ml.find("female") != std::string::npos ||
                        ml.find("futa") != std::string::npos ||
                        ml.find("vagina") != std::string::npos ||
                        ml.find("horse") != std::string::npos ||
                        ml.find("canine") != std::string::npos ||
                        ml.find("wolf") != std::string::npos ||
                        ml.find("dog") != std::string::npos ||
                        ml.find("creature") != std::string::npos ||
                        ml.find("argonian") != std::string::npos ||
                        ml.find("khajiit") != std::string::npos) {
                        continue;
                    }
                    std::string rel = (ml.starts_with("meshes\\") || ml.starts_with("meshes/"))
                                          ? m
                                          : ("meshes\\" + m);
                    const bool looksGenital =
                        ml.find("genital") != std::string::npos ||
                        ml.find("schlong") != std::string::npos ||
                        ml.find("penis") != std::string::npos ||
                        ml.find("whanger") != std::string::npos ||
                        ml.find("\\tng\\") != std::string::npos ||
                        ml.find("\\sos\\") != std::string::npos ||
                        ml.find("\\trx\\") != std::string::npos ||
                        ml.find("\\sam\\") != std::string::npos;
                    if (looksGenital) {
                        preferredModels.push_back(std::move(rel));
                    }
                }
                foundSchlong = TryReadAny(preferredModels, out.maleSchlongNif, matched);
            }
        }

        if (foundSchlong) {
            SKSE::log::info("Loaded schlong NIF: {} ({} bytes)", matched, out.maleSchlongNif.size());
        } else {
            SKSE::log::info("No TNG/SOS schlong NIF detected; forging clean capped male silhouettes.");
        }
    }

    // 5. Collect active TESObjectANIO records directly from Skyrim's TESDataHandler (instant, load-order accurate)
    if (cfg.includeAnimObjects) {
        if (auto* dh = RE::TESDataHandler::GetSingleton()) {
            const auto& anios = dh->GetFormArray<RE::TESObjectANIO>();
            out.gameAnios.reserve(anios.size());
            for (const auto* anio : anios) {
                if (!anio) continue;
                const char* edid = anio->GetFormEditorID();
                const char* modl = anio->GetModel();
                if (edid && edid[0] != '\0' && modl && modl[0] != '\0') {
                    out.gameAnios.emplace_back(edid, modl);
                }
            }
            SKSE::log::info("Collected {} active TESObjectANIO records from TESDataHandler.", out.gameAnios.size());
        }
    }

    return true;
}

}  // namespace OIconForge
