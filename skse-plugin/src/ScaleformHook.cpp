#include "ScaleformHook.h"
#include "EngineManager.h"

namespace OIconForge {
namespace {

constexpr const char* kOStimSceneMenuName = "OstimSceneMenu";
constexpr const char* kOrigAssignDataProp = "__oifOrigAssignData";

void ThemeMenuSelectorButtons(RE::GFxValue& selector) {
    if (!selector.IsObject()) {
        return;
    }
    auto* mgr = EngineManager::GetSingleton();
    if (!mgr || !mgr->IsRunning()) {
        return;
    }

    RE::GFxValue options;
    if (!selector.GetMember("options", &options) || !options.IsArray()) {
        return;
    }

    const std::uint32_t count = options.GetArraySize();
    for (std::uint32_t i = 0; i < count; ++i) {
        RE::GFxValue opt;
        if (!options.GetElement(i, &opt) || !opt.IsObject()) {
            continue;
        }
        RE::GFxValue imgVal;
        if (!opt.GetMember("ImagePath", &imgVal) || !imgVal.IsString() || !imgVal.GetString()) {
            continue;
        }
        const char* curImg = imgVal.GetString();
        if (curImg[0] == '\0') {
            continue;
        }

        const char* replacement = mgr->ResolveStaticIcon(curImg);
        if (!replacement || _stricmp(curImg, replacement) == 0) {
            continue;
        }

        opt.SetMember("ImagePath", RE::GFxValue{replacement});

        RE::GFxValue loader;
        RE::GFxValue texContainer;
        if (opt.GetMember("TextureLoader", &loader) && loader.IsObject() &&
            opt.GetMember("textureContainer", &texContainer) && !texContainer.IsUndefined() && !texContainer.IsNull()) {
            RE::GFxValue loadArgs[2]{RE::GFxValue{replacement}, texContainer};
            loader.Invoke("loadClip", nullptr, loadArgs, 2);
        }
    }
}

class AssignDataWrapper final : public RE::GFxFunctionHandler {
public:
    void Call(Params& a_params) override {
        if (a_params.thisPtr) {
            RE::GFxValue selector;
            if (a_params.thisPtr->GetMember("menuselector_mc", &selector) && selector.IsObject()) {
                ThemeMenuSelectorButtons(selector);
            } else {
                RE::GFxValue parent;
                if (a_params.thisPtr->GetMember("_parent", &parent) && parent.IsObject() &&
                    parent.GetMember("menuselector_mc", &selector) && selector.IsObject()) {
                    ThemeMenuSelectorButtons(selector);
                }
            }
        }

        if (a_params.argCount >= 1 && a_params.args && a_params.args[0].IsArray()) {
            RE::GFxValue& menuValues = a_params.args[0];
            const std::uint32_t count = menuValues.GetArraySize();
            auto* mgr = EngineManager::GetSingleton();

            struct PendingElem {
                RE::GFxValue elem;
                std::string nodeId;
                std::string curImg;
                std::string desc;
            };
            std::vector<PendingElem> elems;
            elems.reserve(count);

            for (std::uint32_t i = 0; i < count; ++i) {
                RE::GFxValue elem;
                if (!menuValues.GetElement(i, &elem) || !elem.IsObject()) {
                    continue;
                }
                RE::GFxValue nodeIdVal;
                const char* nodeId = "";
                if (elem.GetMember("NodeID", &nodeIdVal) && nodeIdVal.IsString() && nodeIdVal.GetString()) {
                    nodeId = nodeIdVal.GetString();
                }

                RE::GFxValue imgVal;
                const char* curImg = "";
                if (elem.GetMember("ImagePath", &imgVal) && imgVal.IsString() && imgVal.GetString()) {
                    curImg = imgVal.GetString();
                }

                RE::GFxValue descVal;
                const char* desc = "";
                if (elem.GetMember("Description", &descVal) && descVal.IsString() && descVal.GetString()) {
                    desc = descVal.GetString();
                }

                if (nodeId[0] == '\0' && curImg[0] == '\0') {
                    continue;
                }

                elems.push_back(PendingElem{std::move(elem), std::string(nodeId), std::string(curImg), std::string(desc)});
            }

            if (!elems.empty()) {
                std::vector<OifNavQueryC> queries;
                queries.reserve(elems.size());
                for (const auto& e : elems) {
                    if (!e.nodeId.empty()) {
                        queries.push_back(OifNavQueryC{e.nodeId.c_str(), e.curImg.c_str(), e.desc.c_str()});
                    }
                }
                if (!queries.empty()) {
                    mgr->PrepareBatch(queries);
                }

                for (auto& e : elems) {
                    if (const char* replacement = mgr->ResolveIcon(e.nodeId.c_str(), e.curImg.c_str(), e.desc.c_str())) {
                        e.elem.SetMember("ImagePath", RE::GFxValue{replacement});
                    }
                }
            }
        }

        if (a_params.thisPtr) {
            a_params.thisPtr->Invoke(
                kOrigAssignDataProp,
                a_params.retVal,
                a_params.args,
                a_params.argCount);
        }
    }
};

}  // namespace

void ScaleformHook::Register() {
    if (_registered.exchange(true)) {
        return;
    }
    if (auto* ui = RE::UI::GetSingleton()) {
        ui->AddEventSink<RE::MenuOpenCloseEvent>(this);
        SKSE::log::info("ScaleformHook: Registered MenuOpenCloseEvent listener for '{}'.", kOStimSceneMenuName);
    }
    ScheduleInstall();
}

void ScaleformHook::ScheduleInstall() {
    if (auto* task = SKSE::GetTaskInterface()) {
        task->AddUITask([]() {
            ScaleformHook::GetSingleton()->TryInstallOnUIThread();
        });
    }
}

void ScaleformHook::TryInstallOnUIThread() {
    auto* ui = RE::UI::GetSingleton();
    if (!ui) {
        return;
    }

    auto menu = ui->GetMenu(kOStimSceneMenuName);
    if (!menu || !menu->uiMovie) {
        return;
    }

    auto& movie = menu->uiMovie;
    RE::GFxValue root;
    if (!movie->GetVariable(&root, "_root") || !root.IsObject()) {
        return;
    }

    RE::GFxValue container;
    if (!root.GetMember("optionBoxesContainer", &container) || !container.IsObject()) {
        return;
    }

    RE::GFxValue menuSelector;
    if (container.GetMember("menuselector_mc", &menuSelector) && menuSelector.IsObject()) {
        ThemeMenuSelectorButtons(menuSelector);
    }

    RE::GFxValue optionBoxes;
    if (!container.GetMember("optionBoxes", &optionBoxes) || !optionBoxes.IsObject()) {
        return;
    }

    if (optionBoxes.HasMember(kOrigAssignDataProp)) {
        return;  // Already hooked on this movie instance
    }

    RE::GFxValue origAssignData;
    if (!optionBoxes.GetMember("AssignData", &origAssignData) ||
        origAssignData.IsUndefined() || origAssignData.IsNull()) {
        return;
    }

    optionBoxes.SetMember(kOrigAssignDataProp, origAssignData);

    RE::GFxValue wrappedFn;
    auto handler = RE::make_gptr<AssignDataWrapper>();
    movie->CreateFunction(&wrappedFn, handler.get());
    optionBoxes.SetMember("AssignData", wrappedFn);

    SKSE::log::info("ScaleformHook: Attached AssignData icon wrapper to '{}'.", kOStimSceneMenuName);
}

RE::BSEventNotifyControl ScaleformHook::ProcessEvent(
    const RE::MenuOpenCloseEvent* a_event,
    RE::BSTEventSource<RE::MenuOpenCloseEvent>*) {
    if (a_event && a_event->opening && a_event->menuName == kOStimSceneMenuName) {
        ScheduleInstall();
    }
    return RE::BSEventNotifyControl::kContinue;
}

}  // namespace OIconForge
