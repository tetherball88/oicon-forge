param(
    [ValidateSet("Release", "Debug")]
    [string]$Configuration = "Release",
    [string]$DeployDir = ""
)

$ErrorActionPreference = "Stop"

$PluginRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$RustCore   = Join-Path $PluginRoot "rust-core"

Write-Host "=== [1/3] Building Rust staticlib (oiconforge_skse_core.lib, Release, /MT) ===" -ForegroundColor Cyan
Push-Location $RustCore
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

$CmakeExe = @(
    "C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe",
    "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1

if (-not $CmakeExe) {
    $cmd = Get-Command cmake -ErrorAction SilentlyContinue
    if ($cmd) { $CmakeExe = $cmd.Source }
}
if (-not $CmakeExe) {
    throw "Could not find cmake.exe. Install Visual Studio 2022 CMake tools or add cmake to PATH."
}

if (-not $env:COMMONLIB_SSE_FOLDER) {
    $sharedClib = "E:/Skyrim/development/mods/_Sources/CommonLibVR"
    $bundledClib = Join-Path $PluginRoot "extern\CommonLibSSE-NG"
    if (Test-Path $sharedClib) {
        $env:COMMONLIB_SSE_FOLDER = $sharedClib
    } elseif (Test-Path $bundledClib) {
        $env:COMMONLIB_SSE_FOLDER = $bundledClib
    } else {
        throw "MIT CommonLibVR not found at $sharedClib and COMMONLIB_SSE_FOLDER is not set."
    }
}

if ($DeployDir) {
    $env:OICONFORGE_DEPLOY_DIR = $DeployDir
}

$preset      = $Configuration.ToLowerInvariant()
$buildPreset = "build-$preset"

Push-Location $PluginRoot
try {
    Write-Host "=== [2/3] Configuring CommonLibSSE-NG SKSE plugin ($preset) ===" -ForegroundColor Cyan
    & $CmakeExe --preset $preset
    if ($LASTEXITCODE -ne 0) { throw "CMake configure failed with exit code $LASTEXITCODE" }

    Write-Host "=== [3/3] Building OIconForge.dll ($Configuration) ===" -ForegroundColor Cyan
    & $CmakeExe --build --preset $buildPreset
    if ($LASTEXITCODE -ne 0) { throw "CMake build failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

$distDll = Join-Path $PluginRoot "dist\SKSE\Plugins\OIconForge.dll"
Write-Host ""
Write-Host "Build succeeded!" -ForegroundColor Green
Write-Host "  Packaged mod folder: $(Join-Path $PluginRoot 'dist')"
if (Test-Path $distDll) {
    $info = Get-Item $distDll
    Write-Host ("  DLL: {0} ({1:N0} bytes)" -f $info.FullName, $info.Length)
}
