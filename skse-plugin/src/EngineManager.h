#pragma once

#include "Config.h"
#include "CoreBridge.h"
#include "ResourceLoader.h"

#include <deque>
#include <shared_mutex>
#include <string>
#include <string_view>
#include <unordered_map>

namespace OIconForge {

class EngineManager {
public:
    static EngineManager* GetSingleton() {
        static EngineManager instance;
        return &instance;
    }

    bool Start(const PluginConfig& cfg, const LoadedAssets& assets);
    void Shutdown();
    /// Lock-free stop signal safe during DLL teardown (`DllMain` / `ExitProcess`).
    void SignalProcessExit();

    /// Enqueue (in on-demand mode) or priority-boost (in prebake mode) a batch of visible
    /// menu entries so worker threads forge them in parallel before ResolveIcon queries them.
    void PrepareBatch(const std::vector<OifNavQueryC>& items);

    /// Resolve a scene/node ID, its current UI icon path, and optional nav description.
    /// Returns a permanent, process-lifetime `const char*` (e.g. "OStim/icons/OIconForge/Auto/ostim/Foo.dds")
    /// if the icon should be replaced, or `nullptr` if the original icon must be kept.
    const char* ResolveIcon(const char* nodeId, const char* currentImagePath, const char* navDesc = "");

    /// Resolve a static UI icon (hub icon, OStim symbol, pack logo, Options menu icon)
    /// against `OIconForge/<active_theme>/...` without scene lookup.
    const char* ResolveStaticIcon(const char* currentImagePath);

    bool GetStats(OifStatsC& outStats) const;
    void LogStatusSummary() const;

    bool IsRunning() const { return _running.load(std::memory_order_acquire); }

private:
    EngineManager() = default;
    ~EngineManager() { SignalProcessExit(); }

    const char* InternString(std::string_view sv);

    mutable std::shared_mutex _handleMutex;
    OifEngineHandle* _handle = nullptr;
    std::atomic<bool> _running{false};
    mutable std::shared_mutex _internMutex;
    std::deque<std::string> _internPool;  // deque guarantees stable c_str() addresses across push_back
    std::unordered_map<std::string_view, const char*> _internIndex;
};

}  // namespace OIconForge
