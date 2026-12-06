#pragma once
// OIconForge Public C Interop API Header
// Copyright (c) 2026 tetherball88
//
// SPDX-License-Identifier: MIT
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this Public API file to use, copy, include, compile against, and distribute
// this header within third-party mods, subject to retaining this copyright notice.

#include <Windows.h>

namespace OIconForgeAPI {

using ResolveSceneIconFn = const char* (*)(const char* sceneId, const char* currentIconPath);
using ResolveStaticIconFn = const char* (*)(const char* currentIconPath);

/// Look up `OIconForge_ResolveSceneIcon` exported by `OIconForge.dll` if loaded.
/// Returns nullptr when OIconForge.dll is not installed.
inline ResolveSceneIconFn GetResolveSceneIcon() noexcept {
    const HMODULE hMod = ::GetModuleHandleA("OIconForge.dll");
    if (!hMod) {
        return nullptr;
    }
    return reinterpret_cast<ResolveSceneIconFn>(
        reinterpret_cast<void*>(::GetProcAddress(hMod, "OIconForge_ResolveSceneIcon")));
}

/// Look up `OIconForge_ResolveStaticIcon` exported by `OIconForge.dll` if loaded.
/// Returns nullptr when OIconForge.dll is not installed (or older than static icon export).
inline ResolveStaticIconFn GetResolveStaticIcon() noexcept {
    const HMODULE hMod = ::GetModuleHandleA("OIconForge.dll");
    if (!hMod) {
        return nullptr;
    }
    return reinterpret_cast<ResolveStaticIconFn>(
        reinterpret_cast<void*>(::GetProcAddress(hMod, "OIconForge_ResolveStaticIcon")));
}

/// Resolve an OStim scene icon path (`"OStim/icons/..."`) via OIconForge if loaded.
/// Returns nullptr if OIconForge has no replacement for `sceneId` / `currentIconPath`.
inline const char* ResolveSceneIcon(const char* sceneId, const char* currentIconPath = "") noexcept {
    const auto fn = GetResolveSceneIcon();
    return fn ? fn(sceneId, currentIconPath) : nullptr;
}

/// Resolve a static OStim UI symbol/hub icon path (e.g. `"OStim/symbols/settings"` or
/// `"OStim/icons/OStim/symbols/settings.dds"`) to the active OIconForge theme's `.dds` path.
/// Returns nullptr when OIconForge is not loaded, symbol theming is disabled, or no themed asset exists.
inline const char* ResolveStaticIcon(const char* currentIconPath) noexcept {
    const auto fn = GetResolveStaticIcon();
    return fn ? fn(currentIconPath) : nullptr;
}

}  // namespace OIconForgeAPI
