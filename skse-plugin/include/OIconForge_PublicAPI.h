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

/// Resolve an OStim scene icon path (`"OStim/icons/..."`) via OIconForge if loaded.
/// Returns nullptr if OIconForge has no replacement for `sceneId` / `currentIconPath`.
inline const char* ResolveSceneIcon(const char* sceneId, const char* currentIconPath = "") noexcept {
    const auto fn = GetResolveSceneIcon();
    return fn ? fn(sceneId, currentIconPath) : nullptr;
}

}  // namespace OIconForgeAPI
