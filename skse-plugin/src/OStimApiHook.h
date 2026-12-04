#pragma once

namespace OIconForge {

/// Optionally hooks OStim's public `IThreadInterface::GetNavigationOptions` (when present, e.g.
/// alongside OStim Prism / public-API OStim builds) so non-Scaleform UIs automatically receive
/// forged pose icons as well. Gracefully no-ops on vanilla OStim builds without that export.
class OStimApiHook {
public:
    static void TryInstall();
};

}  // namespace OIconForge

extern "C" {
/// Public C export allowing external SKSE mods (e.g. OStim Navigator / custom UIs) to resolve
/// forged pose icons directly. Returns nullptr if the original icon should be preserved.
__declspec(dllexport) const char* OIconForge_ResolveSceneIcon(
    const char* sceneId,
    const char* currentIconPath);
}
