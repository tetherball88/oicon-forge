param(
    [string]$Tag = "",
    [ValidateSet("auto", "all", "skse", "studio")]
    [string]$Scope = "auto",
    [string]$OutDir = "out",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$RepoRoot   = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$SkseRoot   = Join-Path $RepoRoot "skse-plugin"
$TauriRoot  = Join-Path $RepoRoot "src-tauri"

if (-not $Tag) {
    $pkg = Get-Content (Join-Path $RepoRoot "package.json") -Raw | ConvertFrom-Json
    $Tag = "v$($pkg.version)"
}
$Tag = $Tag.Trim()
if ($Tag -notmatch '^[A-Za-z0-9._-]+$') {
    throw "Invalid release tag: '$Tag'"
}

$InferredScope = if ($Tag -match '^studio-v') {
    "studio"
} elseif ($Tag -match '^skse-v') {
    "skse"
} else {
    "all"
}

if ($Scope -ne "auto" -and $InferredScope -ne "all" -and $Scope -ne $InferredScope) {
    throw "Tag '$Tag' implies scope '$InferredScope', which conflicts with -Scope '$Scope'."
}
$ResolvedScope = if ($Scope -ne "auto") { $Scope } else { $InferredScope }
$IncludeSkse   = $ResolvedScope -in @("all", "skse")
$IncludeStudio = $ResolvedScope -in @("all", "studio")

$VersionTag = if ($Tag -match '^(?:studio|skse)-(v.+)$') { $Matches[1] } else { $Tag }

$OutPath = if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $RepoRoot $OutDir }
New-Item -ItemType Directory -Force -Path $OutPath | Out-Null

Write-Host ("=== Packaging OIconForge ({0}, scope={1}, version={2}) ===" -f $Tag, $ResolvedScope, $VersionTag) -ForegroundColor Cyan

if (-not $SkipBuild) {
    if ($IncludeSkse) {
        Write-Host "=== [SKSE] Building SKSE Plugin (OIconForge.dll, Release) ===" -ForegroundColor Cyan
        & (Join-Path $SkseRoot "build-all.ps1") -Configuration Release
        if ($LASTEXITCODE -ne 0) { throw "SKSE build failed (exit $LASTEXITCODE)" }
    } else {
        Write-Host "=== [SKSE] Skipped (scope=$ResolvedScope) ===" -ForegroundColor DarkGray
    }

    if ($IncludeStudio) {
        Write-Host "=== [Studio] Building Desktop Studio GUI (oiconforge.exe, Release) ===" -ForegroundColor Cyan
        Push-Location $RepoRoot
        try {
            npm run tauri build -- --no-bundle
            if ($LASTEXITCODE -ne 0) { throw "Tauri GUI build failed (exit $LASTEXITCODE)" }
        } finally {
            Pop-Location
        }

        Write-Host "=== [CLI] Building Headless CLI (oiconforge-cli.exe, Release) ===" -ForegroundColor Cyan
        Push-Location $TauriRoot
        try {
            cargo build --release --bin oiconforge-cli
            if ($LASTEXITCODE -ne 0) { throw "CLI build failed (exit $LASTEXITCODE)" }
        } finally {
            Pop-Location
        }

        # Sync prebuilt Studio & CLI binaries into tracked bin/ directory for commit & Actions zip
        $binDir = Join-Path $RepoRoot "bin"
        New-Item -ItemType Directory -Force -Path $binDir | Out-Null
        Copy-Item -LiteralPath (Join-Path $TauriRoot "target\release\oiconforge.exe") -Destination (Join-Path $binDir "oiconforge.exe") -Force
        Copy-Item -LiteralPath (Join-Path $TauriRoot "target\release\oiconforge-cli.exe") -Destination (Join-Path $binDir "oiconforge-cli.exe") -Force
    } else {
        Write-Host "=== [Studio/CLI] Skipped (scope=$ResolvedScope) ===" -ForegroundColor DarkGray
    }
}

Write-Host "=== Packaging Release ZIPs ($Tag -> $VersionTag) ===" -ForegroundColor Cyan

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

function New-CleanZip {
    param(
        [string]$ZipPath,
        [hashtable]$Entries # entryName (forward slashes) -> full source file path
    )
    if (Test-Path -LiteralPath $ZipPath) {
        Remove-Item -LiteralPath $ZipPath -Force
    }
    $zip = [System.IO.Compression.ZipFile]::Open($ZipPath, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($key in ($Entries.Keys | Sort-Object)) {
            $srcFile = $Entries[$key]
            if (-not (Test-Path -LiteralPath $srcFile -PathType Leaf)) {
                throw "Missing required file for archive '$ZipPath': $srcFile"
            }
            $entryName = $key.Replace('\', '/').TrimStart('/')
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $zip,
                $srcFile,
                $entryName,
                [System.IO.Compression.CompressionLevel]::Optimal
            ) | Out-Null
        }
    } finally {
        $zip.Dispose()
    }
}

$createdSummary = @()

# ---------------------------------------------------------------------------
# 1. SKSE Mod ZIP (MO2 / Vortex Data/ layout)
# ---------------------------------------------------------------------------
if ($IncludeSkse) {
    $distRoot   = Join-Path $SkseRoot "dist"
    $modDll     = Join-Path $distRoot "SKSE\Plugins\OIconForge.dll"
    $modIni     = Join-Path $distRoot "SKSE\Plugins\OIconForge.ini"
    $symbolsDir = Join-Path $distRoot "Interface\OStim\icons\OIconForge"

    foreach ($req in @($modDll, $modIni)) {
        if (-not (Test-Path -LiteralPath $req -PathType Leaf)) {
            throw "Required SKSE mod artifact missing: $req"
        }
    }
    if (-not (Test-Path -LiteralPath $symbolsDir -PathType Container)) {
        throw "Required themed OStim symbols directory missing: $symbolsDir"
    }

    $modEntries = @{
        "SKSE/Plugins/OIconForge.dll" = $modDll
        "SKSE/Plugins/OIconForge.ini" = $modIni
    }
    $symbolFiles = Get-ChildItem -LiteralPath $symbolsDir -Recurse -File -Filter "*.dds" |
        Where-Object { $_.FullName -notmatch '\\OIconForge\\Auto\\' }
    if ($symbolFiles.Count -eq 0) {
        throw "No themed symbol .dds files found under $symbolsDir"
    }
    foreach ($sf in $symbolFiles) {
        $rel = $sf.FullName.Substring($distRoot.Length).TrimStart('\', '/').Replace('\', '/')
        $modEntries[$rel] = $sf.FullName
    }

    $modZipPath = Join-Path $OutPath "OIconForge_SKSE_${VersionTag}.zip"
    New-CleanZip -ZipPath $modZipPath -Entries $modEntries
    $modInfo = Get-Item -LiteralPath $modZipPath
    $createdSummary += ("  [SKSE Mod]          {0} ({1:N0} bytes, {2} files)" -f $modInfo.FullName, $modInfo.Length, $modEntries.Count)
}

# ---------------------------------------------------------------------------
# 2. Standalone Tool ZIP (Desktop Studio GUI + Headless CLI)
# ---------------------------------------------------------------------------
if ($IncludeStudio) {
    $binDir    = Join-Path $RepoRoot "bin"
    $guiExe    = Join-Path $binDir "oiconforge.exe"
    $cliExe    = Join-Path $binDir "oiconforge-cli.exe"
    $readmeMd  = Join-Path $RepoRoot "README.md"
    $licenseMd = Join-Path $RepoRoot "LICENSE"
    $changeMd  = Join-Path $RepoRoot "CHANGELOG.md"

    $toolEntries = @{
        "oiconforge.exe"     = $guiExe
        "oiconforge-cli.exe" = $cliExe
        "README.md"          = $readmeMd
        "LICENSE"            = $licenseMd
    }
    if (Test-Path -LiteralPath $changeMd -PathType Leaf) {
        $toolEntries["CHANGELOG.md"] = $changeMd
    }

    $toolZipPath = Join-Path $OutPath "OIconForge_Studio_${VersionTag}.zip"
    New-CleanZip -ZipPath $toolZipPath -Entries $toolEntries
    $toolInfo = Get-Item -LiteralPath $toolZipPath
    $createdSummary += ("  [Standalone Tool]   {0} ({1:N0} bytes, {2} files)" -f $toolInfo.FullName, $toolInfo.Length, $toolEntries.Count)
}

Write-Host ""
Write-Host "Release archive(s) created successfully:" -ForegroundColor Green
foreach ($line in $createdSummary) {
    Write-Host $line
}
