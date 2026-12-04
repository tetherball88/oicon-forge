#pragma once

namespace OIconForge {

/// Hooks OStim Standalone's Scaleform `OstimSceneMenu` (`optionBoxes.AssignData`) using
/// pure CommonLibSSE-NG `GFxFunctionHandler` (100% version-independent across SE/AE/VR).
class ScaleformHook : public RE::BSTEventSink<RE::MenuOpenCloseEvent> {
public:
    static ScaleformHook* GetSingleton() {
        static ScaleformHook instance;
        return &instance;
    }

    void Register();

    /// Safe to call from any thread — dispatches to Skyrim's UI thread via `AddUITask`.
    void ScheduleInstall();

    /// Must run on Skyrim's UI thread. Idempotent: checks `__oifOrigAssignData` guard.
    void TryInstallOnUIThread();

    RE::BSEventNotifyControl ProcessEvent(
        const RE::MenuOpenCloseEvent* a_event,
        RE::BSTEventSource<RE::MenuOpenCloseEvent>* a_source) override;

private:
    ScaleformHook() = default;
    std::atomic<bool> _registered{false};
};

}  // namespace OIconForge
