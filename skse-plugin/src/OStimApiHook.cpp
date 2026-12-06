#include "OStimApiHook.h"
#include "EngineManager.h"
#include "ScaleformHook.h"

namespace OIconForge {
namespace {

// Binary-compatible subset of OstimNG_API::Thread (InterfaceVersion::V1)
enum class OStimInterfaceVersion : std::uint8_t {
    V1 = 0
};

enum class OStimThreadEvent : std::uint8_t {
    ThreadStarted = 0,
    ThreadEnded = 1,
    NodeChanged = 2,
    ControlInput = 3
};

struct OStimNavigationData {
    const char* sceneId;
    const char* destinationId;
    const char* icon;
    const char* description;
    const char* border;
    bool isTransition;
};

struct OStimOptionsMenuItem {
    const char* id;
    const char* title;
    const char* icon;
    const char* border;
    const char* description;
};

using OStimThreadEventCb = void (*)(OStimThreadEvent eventType, std::uint32_t threadID, void* userData);

// Exact vtable slot layout for OstimNG_API::Thread::IThreadInterface (V1)
// Slot 0:  GetPlayerThreadID
// Slot 1:  IsThreadValid
// Slot 2:  GetCurrentSceneID
// Slot 3:  GetActorCount
// Slot 4:  GetActors
// Slot 5:  GetNavigationCount
// Slot 6:  GetNavigationOptions
// Slot 7:  NavigateToScene
// Slot 8:  IsTransition
// Slot 9:  IsInSequence
// Slot 10: IsAutoMode
// Slot 11: IsPlayerControlDisabled
// Slot 12: RegisterEventCallback
// ...
// Slot 27: RebuildOptionsTree
// Slot 28: GetOptionsItemCount
// Slot 29: GetOptionsItems
constexpr std::size_t kSlotGetCurrentSceneID = 2;
constexpr std::size_t kSlotGetNavigationOptions = 6;
constexpr std::size_t kSlotRegisterEventCallback = 12;
constexpr std::size_t kSlotGetOptionsItems = 29;

using RequestPluginAPI_ThreadFn = void* (*)(OStimInterfaceVersion, const char*, REL::Version);
using GetCurrentSceneIDFn = const char* (*)(void* self, std::uint32_t threadID) noexcept;
using GetNavigationOptionsFn = std::uint32_t (*)(void* self, std::uint32_t threadID, OStimNavigationData* buffer, std::uint32_t bufferSize) noexcept;
using GetOptionsItemsFn = std::uint32_t (*)(void* self, OStimOptionsMenuItem* buffer, std::uint32_t bufferSize) noexcept;
using RegisterEventCallbackFn = void (*)(void* self, OStimThreadEventCb cb, void* userData) noexcept;

std::atomic<bool> g_hooked{false};
GetCurrentSceneIDFn g_getCurrentSceneId = nullptr;
GetNavigationOptionsFn g_origGetNavigationOptions = nullptr;
GetOptionsItemsFn g_origGetOptionsItems = nullptr;

// Choose which scene ID an option's icon represents, matching OStim's GraphTableNodes.cpp:
// - Normal transition (`Start -> T -> Goal`): use `destinationId` (`Goal`).
// - Self-loop one-shot transition (`Start -> T -> Start`, e.g. Kiss, Hug, Spank, Climax):
//   `destinationId == currentSceneId`, so use `sceneId` (`T`) itself!
const char* PickTargetSceneId(const OStimNavigationData& item, const char* curSceneId) noexcept {
    const bool hasDest = item.destinationId && item.destinationId[0] != '\0';
    const bool hasScene = item.sceneId && item.sceneId[0] != '\0';
    if (hasDest && hasScene && curSceneId && curSceneId[0] != '\0' &&
        _stricmp(item.destinationId, curSceneId) == 0) {
        return item.sceneId;
    }
    return hasDest ? item.destinationId : item.sceneId;
}

std::uint32_t HookedGetNavigationOptions(
    void* self,
    std::uint32_t threadID,
    OStimNavigationData* buffer,
    std::uint32_t bufferSize) noexcept {
    if (!g_origGetNavigationOptions) {
        return 0;
    }

    const std::uint32_t count = g_origGetNavigationOptions(self, threadID, buffer, bufferSize);
    if (!buffer || count == 0) {
        return count;
    }

    auto* mgr = EngineManager::GetSingleton();
    if (!mgr || !mgr->IsRunning()) {
        return count;
    }

    const char* curSceneId = g_getCurrentSceneId ? g_getCurrentSceneId(self, threadID) : nullptr;

    std::vector<OifNavQueryC> queries;
    queries.reserve(count);
    for (std::uint32_t i = 0; i < count; ++i) {
        const char* targetId = PickTargetSceneId(buffer[i], curSceneId);
        if (!targetId || targetId[0] == '\0') {
            continue;
        }
        queries.push_back(OifNavQueryC{
            targetId,
            buffer[i].icon ? buffer[i].icon : "",
            buffer[i].description ? buffer[i].description : ""});
    }
    mgr->PrepareBatch(queries);

    for (std::uint32_t i = 0; i < count; ++i) {
        const char* targetId = PickTargetSceneId(buffer[i], curSceneId);
        const char* curIcon = buffer[i].icon ? buffer[i].icon : "";
        const char* desc = buffer[i].description ? buffer[i].description : "";
        if (const char* replacement = mgr->ResolveIcon(targetId ? targetId : "", curIcon, desc)) {
            buffer[i].icon = replacement;
        }
    }

    return count;
}

std::uint32_t HookedGetOptionsItems(
    void* self,
    OStimOptionsMenuItem* buffer,
    std::uint32_t bufferSize) noexcept {
    if (!g_origGetOptionsItems) {
        return 0;
    }

    const std::uint32_t count = g_origGetOptionsItems(self, buffer, bufferSize);
    if (!buffer || count == 0) {
        return count;
    }

    auto* mgr = EngineManager::GetSingleton();
    if (!mgr || !mgr->IsRunning()) {
        return count;
    }

    for (std::uint32_t i = 0; i < count; ++i) {
        if (buffer[i].icon && buffer[i].icon[0] != '\0') {
            if (const char* replacement = mgr->ResolveStaticIcon(buffer[i].icon)) {
                buffer[i].icon = replacement;
            }
        }
    }

    return count;
}

bool IsAddressInModule(HMODULE hMod, const void* addr) noexcept {
    if (!hMod || !addr) return false;
    const auto base = reinterpret_cast<std::uintptr_t>(hMod);
    const auto* dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
    if (dos->e_magic != IMAGE_DOS_SIGNATURE) return false;
    const auto* nt = reinterpret_cast<const IMAGE_NT_HEADERS*>(base + static_cast<std::uintptr_t>(dos->e_lfanew));
    if (nt->Signature != IMAGE_NT_SIGNATURE) return false;
    const auto p = reinterpret_cast<std::uintptr_t>(addr);
    return p >= base && p < base + static_cast<std::uintptr_t>(nt->OptionalHeader.SizeOfImage);
}

void OnOStimThreadEvent(OStimThreadEvent eventType, std::uint32_t, void*) {
    if (eventType == OStimThreadEvent::ThreadStarted) {
        ScaleformHook::GetSingleton()->ScheduleInstall();
    }
}

}  // namespace

void OStimApiHook::TryInstall() {
    if (g_hooked.exchange(true)) {
        return;
    }

    const HMODULE hOStim = GetModuleHandleA("OStim.dll");
    if (!hOStim) {
        SKSE::log::info("OStimApiHook: OStim.dll not loaded.");
        return;
    }

    const auto requestApi = reinterpret_cast<RequestPluginAPI_ThreadFn>(
        reinterpret_cast<void*>(GetProcAddress(hOStim, "RequestPluginAPI_Thread")));
    if (!requestApi) {
        SKSE::log::info("OStimApiHook: RequestPluginAPI_Thread not exported (standard OStim build; Scaleform hook active).");
        return;
    }

    void* api = requestApi(OStimInterfaceVersion::V1, "OIconForge", REL::Version(1, 0, 0));
    if (!api) {
        SKSE::log::warn("OStimApiHook: RequestPluginAPI_Thread returned null.");
        return;
    }

    void** vtable = *reinterpret_cast<void***>(api);
    if (!vtable || !IsAddressInModule(hOStim, vtable) || !IsAddressInModule(hOStim, vtable[kSlotGetNavigationOptions])) {
        SKSE::log::warn("OStimApiHook: Invalid IThreadInterface vtable.");
        return;
    }

    DWORD oldProtect = 0;
    if (!VirtualProtect(&vtable[kSlotGetNavigationOptions], sizeof(void*), PAGE_EXECUTE_READWRITE, &oldProtect)) {
        SKSE::log::warn("OStimApiHook: VirtualProtect failed (err={}).", GetLastError());
        return;
    }

    if (IsAddressInModule(hOStim, vtable[kSlotGetCurrentSceneID])) {
        g_getCurrentSceneId = reinterpret_cast<GetCurrentSceneIDFn>(vtable[kSlotGetCurrentSceneID]);
    }
    g_origGetNavigationOptions = reinterpret_cast<GetNavigationOptionsFn>(vtable[kSlotGetNavigationOptions]);
    vtable[kSlotGetNavigationOptions] = reinterpret_cast<void*>(&HookedGetNavigationOptions);

    DWORD unused = 0;
    VirtualProtect(&vtable[kSlotGetNavigationOptions], sizeof(void*), oldProtect, &unused);

    SKSE::log::info("OStimApiHook: Hooked IThreadInterface::GetNavigationOptions (OStim Prism / API UIs supported).");

    if (IsAddressInModule(hOStim, &vtable[kSlotGetOptionsItems]) && IsAddressInModule(hOStim, vtable[kSlotGetOptionsItems])) {
        DWORD oldOptProtect = 0;
        if (VirtualProtect(&vtable[kSlotGetOptionsItems], sizeof(void*), PAGE_EXECUTE_READWRITE, &oldOptProtect)) {
            g_origGetOptionsItems = reinterpret_cast<GetOptionsItemsFn>(vtable[kSlotGetOptionsItems]);
            vtable[kSlotGetOptionsItems] = reinterpret_cast<void*>(&HookedGetOptionsItems);
            DWORD unusedOpt = 0;
            VirtualProtect(&vtable[kSlotGetOptionsItems], sizeof(void*), oldOptProtect, &unusedOpt);
            SKSE::log::info("OStimApiHook: Hooked IThreadInterface::GetOptionsItems (themed Options menu icons supported).");
        }
    }

    if (IsAddressInModule(hOStim, vtable[kSlotRegisterEventCallback])) {
        auto regCb = reinterpret_cast<RegisterEventCallbackFn>(vtable[kSlotRegisterEventCallback]);
        regCb(api, &OnOStimThreadEvent, nullptr);
    }
}

}  // namespace OIconForge

extern "C" __declspec(dllexport) const char* OIconForge_ResolveSceneIcon(
    const char* sceneId,
    const char* currentIconPath) {
    return OIconForge::EngineManager::GetSingleton()->ResolveIcon(sceneId, currentIconPath);
}

extern "C" __declspec(dllexport) const char* OIconForge_ResolveStaticIcon(
    const char* currentIconPath) {
    return OIconForge::EngineManager::GetSingleton()->ResolveStaticIcon(currentIconPath);
}
