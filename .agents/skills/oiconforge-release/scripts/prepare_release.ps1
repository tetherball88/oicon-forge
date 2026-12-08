param(
    [Parameter(Mandatory = $true)]
    [string]$Version,

    [ValidateSet("auto", "all", "skse", "studio")]
    [string]$Scope = "auto",

    [string]$BaseTag = "",

    [switch]$ApplyVersion
)

$ErrorActionPreference = "Stop"

# Resolve OIconForge repo root from .agents/skills/oiconforge-release/scripts/prepare_release.ps1
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot  = Resolve-Path (Join-Path $ScriptDir "..\..\..\..") | Select-Object -ExpandProperty Path

# Parse version/tag: accept "v1.2.3", "1.2.3", "studio-v1.1.1", "skse-v1.1.1", "v1.2.0-beta.1", etc.
$RawVersion = $Version.Trim()
if ($RawVersion -notmatch '^(?:(studio|skse)-)?v?(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z.-]+)?$') {
    throw "Invalid version '$Version'. Expected semantic tag/version like 'v1.2.0', 'studio-v1.1.1', 'skse-v1.1.1', or 'v1.2.0-beta.1'."
}
$TagPrefix    = if ($Matches[1]) { $Matches[1] } else { "" }
$Major        = [int]$Matches[2]
$Minor        = [int]$Matches[3]
$Patch        = [int]$Matches[4]
$PreRelease   = if ($Matches[5]) { $Matches[5] } else { "" }
$CoreVersion  = "$Major.$Minor.$Patch"
$CleanVersion = "$CoreVersion$PreRelease"
$VersionTag   = "v$CleanVersion"
$WinVersion   = "$Major.$Minor.$Patch.0"
$RcCommaVer   = "$Major,$Minor,$Patch,0"

if ($Scope -ne "auto" -and $TagPrefix -and $Scope -ne $TagPrefix) {
    throw "Version '$Version' implies scope '$TagPrefix', which conflicts with -Scope '$Scope'."
}
$ResolvedScope = if ($Scope -ne "auto") { $Scope } elseif ($TagPrefix) { $TagPrefix } else { "all" }
$IncludeSkse   = $ResolvedScope -in @("all", "skse")
$IncludeStudio = $ResolvedScope -in @("all", "studio")
$GitTag        = switch ($ResolvedScope) {
    "studio" { "studio-$VersionTag" }
    "skse"   { "skse-$VersionTag" }
    default  { $VersionTag }
}

$script:FailCount = 0
$script:WarnCount = 0
$script:PassCount = 0

function Write-Check {
    param(
        [ValidateSet("PASS", "WARN", "FAIL", "INFO")]
        [string]$Status,
        [string]$Message
    )
    $color = switch ($Status) {
        "PASS" { $script:PassCount++; "Green" }
        "WARN" { $script:WarnCount++; "Yellow" }
        "FAIL" { $script:FailCount++; "Red" }
        "INFO" { "Cyan" }
    }
    Write-Host ("[{0}] {1}" -f $Status.PadRight(4), $Message) -ForegroundColor $color
}

function Write-Utf8NoBom {
    param([string]$Path, [string]$Content)
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($Path, $Content, $utf8NoBom)
}

function Replace-Once {
    param(
        [string]$Path,
        [string]$Pattern,
        [string]$Replacement,
        [string]$Label
    )
    $raw = [System.IO.File]::ReadAllText($Path)
    $regex = [regex]::new($Pattern, [System.Text.RegularExpressions.RegexOptions]::Multiline)
    if (-not $regex.IsMatch($raw)) {
        throw "Could not locate $Label in '$Path' using pattern: $Pattern"
    }
    $updated = $regex.Replace($raw, $Replacement, 1)
    if ($updated -ne $raw) {
        Write-Utf8NoBom -Path $Path -Content $updated
        return $true
    }
    return $false
}

function Check-RegexValue {
    param(
        [string]$RelPath,
        [string]$Pattern,
        [string]$Expected,
        [string]$Label
    )
    $full = Join-Path $RepoRoot $RelPath
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) {
        Write-Check "FAIL" "Missing file: $RelPath"
        return
    }
    $raw = [System.IO.File]::ReadAllText($full)
    $m = [regex]::Match($raw, $Pattern, [System.Text.RegularExpressions.RegexOptions]::Multiline)
    if (-not $m.Success) {
        Write-Check "FAIL" "$Label not found in $RelPath"
        return
    }
    $actual = $m.Groups[1].Value
    if ($actual -eq $Expected) {
        Write-Check "PASS" "$RelPath ($Label) = $actual"
    } else {
        Write-Check "FAIL" "$RelPath ($Label) = '$actual' (expected '$Expected')"
    }
}

Write-Host ""
Write-Host "============================================================" -ForegroundColor Cyan
Write-Host " OIconForge Release Audit / Prep -- $GitTag (scope: $ResolvedScope, core $CoreVersion)" -ForegroundColor Cyan
Write-Host " Repo: $RepoRoot" -ForegroundColor DarkGray
Write-Host "============================================================" -ForegroundColor Cyan

# ---------------------------------------------------------------------------
# 1. Optional -ApplyVersion update across in-scope version files
# ---------------------------------------------------------------------------
if ($ApplyVersion) {
    Write-Host ""
    Write-Host "--- Applying version $CleanVersion ($GitTag, scope=$ResolvedScope) ---" -ForegroundColor Cyan

    $targets = @()
    if ($IncludeStudio) {
        $targets += @(
            @{ Rel = "package.json";              Pat = '("version"\s*:\s*")[^"]+(")';                        Rep = "`${1}$CleanVersion`${2}"; Label = "package.json version" }
            @{ Rel = "src-tauri\Cargo.toml";      Pat = '(?s)(\[package\].*?^version\s*=\s*")[^"]+(")';       Rep = "`${1}$CleanVersion`${2}"; Label = "src-tauri/Cargo.toml version" }
            @{ Rel = "src-tauri\tauri.conf.json"; Pat = '("version"\s*:\s*")[^"]+(")';                        Rep = "`${1}$CleanVersion`${2}"; Label = "tauri.conf.json version" }
            @{ Rel = "src\components\TopBar.tsx"; Pat = '(\bv)\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(\s*</span>)'; Rep = "`${1}$CleanVersion`${2}"; Label = "TopBar.tsx badge" }
        )
    }
    if ($IncludeSkse) {
        $targets += @(
            @{ Rel = "skse-plugin\CMakeLists.txt";       Pat = '(project\s*\(\s*OIconForge\s+VERSION\s+)\d+\.\d+\.\d+'; Rep = "`${1}$CoreVersion";             Label = "CMakeLists.txt project VERSION" }
            @{ Rel = "skse-plugin\vcpkg.json";           Pat = '("version-string"\s*:\s*")[^"]+(")';                    Rep = "`${1}$CleanVersion`${2}";       Label = "vcpkg.json version-string" }
            @{ Rel = "skse-plugin\rust-core\Cargo.toml"; Pat = '(?s)(\[package\].*?^version\s*=\s*")[^"]+(")';          Rep = "`${1}$CleanVersion`${2}";       Label = "rust-core/Cargo.toml version" }
            @{ Rel = "skse-plugin\src\OStimApiHook.cpp"; Pat = '(REL::Version\s*\()\s*\d+\s*,\s*\d+\s*,\s*\d+\s*(\))';  Rep = "`${1}$Major, $Minor, $Patch`${2}"; Label = "OStimApiHook.cpp REL::Version" }
        )
    }

    foreach ($t in $targets) {
        $p = Join-Path $RepoRoot $t.Rel
        $changed = Replace-Once -Path $p -Pattern $t.Pat -Replacement $t.Rep -Label $t.Label
        if ($changed) {
            Write-Check "INFO" "Updated $($t.Rel) ($($t.Label))"
        } else {
            Write-Check "INFO" "Unchanged $($t.Rel) ($($t.Label) already up to date)"
        }
    }

    if ($IncludeSkse) {
        # Update skse-plugin/version.rc (4 version fields)
        $rcPath = Join-Path $RepoRoot "skse-plugin\version.rc"
        $rcRaw = [System.IO.File]::ReadAllText($rcPath)
        $rcNew = $rcRaw
        $rcNew = [regex]::Replace($rcNew, '(?m)^(\s*FILEVERSION\s+)\d+,\d+,\d+,\d+', "`${1}$RcCommaVer")
        $rcNew = [regex]::Replace($rcNew, '(?m)^(\s*PRODUCTVERSION\s+)\d+,\d+,\d+,\d+', "`${1}$RcCommaVer")
        $rcNew = [regex]::Replace($rcNew, '(VALUE\s+"FileVersion"\s*,\s*")[^"]+(")', "`${1}$WinVersion`${2}")
        $rcNew = [regex]::Replace($rcNew, '(VALUE\s+"ProductVersion"\s*,\s*")[^"]+(")', "`${1}$WinVersion`${2}")
        if ($rcNew -ne $rcRaw) {
            Write-Utf8NoBom -Path $rcPath -Content $rcNew
            Write-Check "INFO" "Updated skse-plugin\version.rc (FILEVERSION/PRODUCTVERSION -> $WinVersion)"
        } else {
            Write-Check "INFO" "Unchanged skse-plugin\version.rc (already $WinVersion)"
        }
    }

    $rebuildList = @()
    if ($IncludeSkse) { $rebuildList += "OIconForge.dll" }
    if ($IncludeStudio) { $rebuildList += @("oiconforge.exe", "oiconforge-cli.exe") }
    Write-Check "WARN" "Remember to rebuild $($rebuildList -join ', ') after bumping versions."
}

# ---------------------------------------------------------------------------
# 2. Git context (optional -- handles uninitialized repos cleanly)
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "--- Git Context ---" -ForegroundColor Cyan

function Invoke-GitSafe {
    param([string[]]$GitArgs)
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $out = & git @GitArgs 2>&1
        $code = $LASTEXITCODE
        $lines = @($out | Where-Object { $_ -isnot [System.Management.Automation.ErrorRecord] } | ForEach-Object { $_.ToString() })
        return [PSCustomObject]@{ ExitCode = $code; Output = $lines }
    } finally {
        $ErrorActionPreference = $prev
    }
}

$gitDir = Join-Path $RepoRoot ".git"
if (Test-Path -LiteralPath $gitDir) {
    Push-Location $RepoRoot
    try {
        $branchRes = Invoke-GitSafe @("symbolic-ref", "--short", "HEAD")
        if ($branchRes.ExitCode -ne 0 -or -not $branchRes.Output) {
            $branchRes = Invoke-GitSafe @("rev-parse", "--abbrev-ref", "HEAD")
        }
        if ($branchRes.ExitCode -eq 0 -and $branchRes.Output) {
            Write-Check "INFO" "Branch: $($branchRes.Output[0].Trim())"
        }

        $hasHead = (Invoke-GitSafe @("rev-parse", "--verify", "HEAD")).ExitCode -eq 0
        if (-not $hasHead) {
            Write-Check "INFO" "Repository initialized with no commits yet (initial release)."
        } else {
            $statusRes = Invoke-GitSafe @("status", "--short")
            if ($statusRes.Output.Count -gt 0) {
                Write-Check "WARN" "Working tree has $($statusRes.Output.Count) uncommitted path(s)."
            } else {
                Write-Check "PASS" "Working tree is clean."
            }

            if (-not $BaseTag) {
                $tagRes = Invoke-GitSafe @("describe", "--tags", "--abbrev=0")
                if ($tagRes.ExitCode -eq 0 -and $tagRes.Output.Count -gt 0) {
                    $BaseTag = $tagRes.Output[0].Trim()
                }
            }
            if ($BaseTag) {
                Write-Check "INFO" "Base tag: $BaseTag"
                $logRes = Invoke-GitSafe @("log", "$BaseTag..HEAD", "--oneline")
                if ($logRes.ExitCode -eq 0 -and $logRes.Output.Count -gt 0) {
                    Write-Check "INFO" "Commits since ${BaseTag}: $($logRes.Output.Count)"
                    $logRes.Output | Select-Object -First 20 | ForEach-Object { Write-Host "       $_" -ForegroundColor DarkGray }
                } else {
                    Write-Check "INFO" "No commits since $BaseTag."
                }
            } else {
                Write-Check "INFO" "No previous git tags found (initial release)."
            }
        }

        $tagCheck = Invoke-GitSafe @("tag", "-l", $GitTag)
        if ($tagCheck.ExitCode -eq 0 -and $tagCheck.Output.Count -gt 0) {
            Write-Check "WARN" "Git tag '$GitTag' already exists locally."
        } else {
            Write-Check "PASS" "Git tag '$GitTag' is available."
        }
    } finally {
        Pop-Location
    }
} else {
    Write-Check "INFO" "Git repository not initialized yet (.git not found); skipping git history checks."
}

# ---------------------------------------------------------------------------
# 3. Version Synchronization Audit (in-scope files + MAJOR.MINOR alignment)
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "--- Version Metadata Sync ($ResolvedScope) ---" -ForegroundColor Cyan

if ($IncludeStudio) {
    Check-RegexValue "package.json"              '"version"\s*:\s*"([^"]+)"'                                  $CleanVersion "version"
    Check-RegexValue "src-tauri\Cargo.toml"      '(?s)\[package\].*?^version\s*=\s*"([^"]+)"'                 $CleanVersion "package.version"
    Check-RegexValue "src-tauri\tauri.conf.json" '"version"\s*:\s*"([^"]+)"'                                  $CleanVersion "version"
    Check-RegexValue "src\components\TopBar.tsx" '\b(v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)\s*</span>'           $VersionTag   "UI badge"
}
if ($IncludeSkse) {
    Check-RegexValue "skse-plugin\CMakeLists.txt"       'project\s*\(\s*OIconForge\s+VERSION\s+(\d+\.\d+\.\d+)' $CoreVersion  "CMake VERSION"
    Check-RegexValue "skse-plugin\version.rc"           '^\s*FILEVERSION\s+(\d+,\d+,\d+,\d+)'                   $RcCommaVer   "FILEVERSION"
    Check-RegexValue "skse-plugin\version.rc"           '^\s*PRODUCTVERSION\s+(\d+,\d+,\d+,\d+)'                $RcCommaVer   "PRODUCTVERSION"
    Check-RegexValue "skse-plugin\version.rc"           'VALUE\s+"FileVersion"\s*,\s*"([^"]+)"'                 $WinVersion   "FileVersion"
    Check-RegexValue "skse-plugin\version.rc"           'VALUE\s+"ProductVersion"\s*,\s*"([^"]+)"'              $WinVersion   "ProductVersion"
    Check-RegexValue "skse-plugin\vcpkg.json"           '"version-string"\s*:\s*"([^"]+)"'                      $CleanVersion "version-string"
    Check-RegexValue "skse-plugin\rust-core\Cargo.toml" '(?s)\[package\].*?^version\s*=\s*"([^"]+)"'            $CleanVersion "package.version"
    Check-RegexValue "skse-plugin\src\OStimApiHook.cpp" 'REL::Version\s*\(\s*(\d+\s*,\s*\d+\s*,\s*\d+)\s*\)'    "$Major, $Minor, $Patch" "REL::Version"
}

if ($ResolvedScope -eq "studio") {
    $cmakePath = Join-Path $RepoRoot "skse-plugin\CMakeLists.txt"
    if (Test-Path -LiteralPath $cmakePath -PathType Leaf) {
        $mOther = [regex]::Match([System.IO.File]::ReadAllText($cmakePath), 'project\s*\(\s*OIconForge\s+VERSION\s+(\d+)\.(\d+)\.(\d+)')
        if ($mOther.Success) {
            $otherVer = "$($mOther.Groups[1].Value).$($mOther.Groups[2].Value).$($mOther.Groups[3].Value)"
            if ([int]$mOther.Groups[1].Value -eq $Major -and [int]$mOther.Groups[2].Value -eq $Minor) {
                Write-Check "PASS" "Component MAJOR.MINOR alignment: Studio $CleanVersion matches SKSE $otherVer"
            } else {
                Write-Check "WARN" "Component MAJOR.MINOR differs (Studio $CleanVersion vs SKSE $otherVer) -- feature releases touching rendering/overrides should use unified tag '$VersionTag'."
            }
        }
    }
} elseif ($ResolvedScope -eq "skse") {
    $pkgPath = Join-Path $RepoRoot "package.json"
    if (Test-Path -LiteralPath $pkgPath -PathType Leaf) {
        $mOther = [regex]::Match([System.IO.File]::ReadAllText($pkgPath), '"version"\s*:\s*"(\d+)\.(\d+)\.(\d+)[^"]*"')
        if ($mOther.Success) {
            $otherVer = "$($mOther.Groups[1].Value).$($mOther.Groups[2].Value).$($mOther.Groups[3].Value)"
            if ([int]$mOther.Groups[1].Value -eq $Major -and [int]$mOther.Groups[2].Value -eq $Minor) {
                Write-Check "PASS" "Component MAJOR.MINOR alignment: SKSE $CleanVersion matches Studio $otherVer"
            } else {
                Write-Check "WARN" "Component MAJOR.MINOR differs (SKSE $CleanVersion vs Studio $otherVer) -- feature releases touching rendering/overrides should use unified tag '$VersionTag'."
            }
        }
    }
}

# ---------------------------------------------------------------------------
# 4. Changelog & Required Files
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "--- Changelog & Release Files ---" -ForegroundColor Cyan

$changelogPath = Join-Path $RepoRoot "CHANGELOG.md"
if (Test-Path -LiteralPath $changelogPath -PathType Leaf) {
    $clLines = Get-Content -LiteralPath $changelogPath
    $inSection = $false
    $sectionBody = @()
    $acceptedHeaders = if ($ResolvedScope -eq "all") {
        @($VersionTag, $CleanVersion)
    } else {
        @($GitTag)
    }
    foreach ($line in $clLines) {
        if ($line -match '^##\s+(.+?)\s*$') {
            if ($inSection) { break }
            $hdr = $Matches[1].Trim()
            $matched = $false
            foreach ($cand in $acceptedHeaders) {
                if ($hdr -eq $cand -or $hdr.StartsWith("$cand ") -or $hdr.StartsWith("$cand-")) {
                    $matched = $true
                    break
                }
            }
            if ($matched) {
                $inSection = $true
                continue
            }
        } elseif ($inSection) {
            if ($line.Trim() -and $line.Trim() -ne "---") {
                $sectionBody += $line
            }
        }
    }
    if ($inSection -and $sectionBody.Count -gt 0) {
        Write-Check "PASS" "CHANGELOG.md has non-empty section for $GitTag ($($sectionBody.Count) non-empty lines)"
    } elseif ($inSection) {
        Write-Check "FAIL" "CHANGELOG.md section for $GitTag is empty"
    } else {
        Write-Check "FAIL" "CHANGELOG.md is missing a '## $GitTag' section"
    }
} else {
    Write-Check "FAIL" "CHANGELOG.md not found"
}

$requiredFiles = @(
    "LICENSE",
    "README.md",
    "CHANGELOG.md",
    "NEXUS_DESCRIPTION.bbcode",
    "tag-push.bat",
    "scripts\package-release.ps1",
    ".github\workflows\main-release.yml"
)
if ($IncludeSkse) {
    $requiredFiles += @(
        "skse-plugin\README.md",
        "skse-plugin\config\OIconForge.ini",
        "skse-plugin\dist\SKSE\Plugins\OIconForge.ini",
        "skse-plugin\dist\SKSE\Plugins\OIconForge.dll",
        "skse-plugin\include\OIconForge_PublicAPI.h"
    )
}
if ($IncludeStudio) {
    $requiredFiles += @(
        "bin\oiconforge.exe",
        "bin\oiconforge-cli.exe"
    )
}

foreach ($rf in $requiredFiles) {
    $full = Join-Path $RepoRoot $rf
    if (Test-Path -LiteralPath $full -PathType Leaf) {
        Write-Check "PASS" "Exists: $rf"
    } else {
        Write-Check "FAIL" "Missing required file: $rf"
    }
}

# ---------------------------------------------------------------------------
# 5. License Hygiene (MIT CommonLibSSE-NG guard)
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "--- License & Legal Hygiene ---" -ForegroundColor Cyan

if ($IncludeSkse) {
    $clibRoot = if ($env:COMMONLIB_SSE_FOLDER -and (Test-Path -LiteralPath $env:COMMONLIB_SSE_FOLDER)) {
        $env:COMMONLIB_SSE_FOLDER
    } elseif (Test-Path -LiteralPath "E:/Skyrim/development/mods/_Sources/CommonLibVR") {
        "E:/Skyrim/development/mods/_Sources/CommonLibVR"
    } else {
        Join-Path $RepoRoot "skse-plugin\extern\CommonLibSSE-NG"
    }
    $gplFiles = @("COPYING", "COPYING.txt") | Where-Object { Test-Path -LiteralPath (Join-Path $clibRoot $_) }
    if ($gplFiles.Count -gt 0) {
        Write-Check "FAIL" "GPL file(s) found in CommonLib at '$clibRoot': $($gplFiles -join ', ')! Must use MIT CommonLib."
    } else {
        $clibLic = Join-Path $clibRoot "LICENSE"
        if ((Test-Path -LiteralPath $clibLic) -and ((Get-Content -LiteralPath $clibLic -Raw) -match 'MIT License')) {
            Write-Check "PASS" "CommonLib at '$clibRoot' is verified MIT-licensed (no COPYING/COPYING.txt)"
        } else {
            Write-Check "FAIL" "CommonLib LICENSE missing at '$clibLic' or does not contain MIT License text"
        }
    }
} else {
    Write-Check "INFO" "Skipping CommonLib license check (scope=$ResolvedScope)"
}

$rootLic = Join-Path $RepoRoot "LICENSE"
if ((Test-Path -LiteralPath $rootLic) -and ((Get-Content -LiteralPath $rootLic -Raw) -match 'tetherball88')) {
    Write-Check "PASS" "Root LICENSE attributes author 'tetherball88'"
} else {
    Write-Check "FAIL" "Root LICENSE missing or does not attribute 'tetherball88'"
}

# ---------------------------------------------------------------------------
# 6. SKSE INI Parity & Dist Package Hygiene
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "--- SKSE Dist & Theme Symbols Hygiene ---" -ForegroundColor Cyan

if ($IncludeSkse) {
    $cfgIni  = Join-Path $RepoRoot "skse-plugin\config\OIconForge.ini"
    $distIni = Join-Path $RepoRoot "skse-plugin\dist\SKSE\Plugins\OIconForge.ini"
    if ((Test-Path -LiteralPath $cfgIni) -and (Test-Path -LiteralPath $distIni)) {
        $h1 = (Get-FileHash -LiteralPath $cfgIni -Algorithm SHA256).Hash
        $h2 = (Get-FileHash -LiteralPath $distIni -Algorithm SHA256).Hash
        if ($h1 -eq $h2) {
            Write-Check "PASS" "skse-plugin/dist/SKSE/Plugins/OIconForge.ini matches config/OIconForge.ini"
        } else {
            Write-Check "FAIL" "OIconForge.ini mismatch between skse-plugin/config/ and skse-plugin/dist/SKSE/Plugins/"
        }
    }

    $expectedThemes = @("clay", "minimal-white", "neon", "ostim", "parchment", "skyrim-gold")
    $expectedCoreSubdirs = @("action", "clothes", "detail", "objects", "positional", "symbols")
    $iconsBase = Join-Path $RepoRoot "skse-plugin\dist\Interface\OStim\icons\OIconForge"
    $totalCoreIcons = 0
    $missingCore = @()
    foreach ($th in $expectedThemes) {
        $ostimDir = Join-Path $iconsBase "$th\OStim"
        if (-not (Test-Path -LiteralPath $ostimDir -PathType Container)) {
            $missingCore += "$th (missing OStim dir)"
            continue
        }
        foreach ($sub in $expectedCoreSubdirs) {
            $subDir = Join-Path $ostimDir $sub
            if (-not (Test-Path -LiteralPath $subDir -PathType Container)) {
                $missingCore += "$th/OStim/$sub (missing)"
                continue
            }
            $cnt = (Get-ChildItem -LiteralPath $subDir -Recurse -File -Filter "*.dds").Count
            $totalCoreIcons += $cnt
            if ($cnt -eq 0) {
                $missingCore += "$th/OStim/$sub (0 .dds)"
            }
        }
    }
    if ($missingCore.Count -eq 0) {
        Write-Check "PASS" "All 6 themes have full OStim core icons in skse-plugin/dist ($totalCoreIcons .dds total across $($expectedCoreSubdirs -join '/'))"
    } else {
        Write-Check "FAIL" "Missing OStim core icons in skse-plugin/dist: $($missingCore -join ', ')"
    }

    $distRoot = Join-Path $RepoRoot "skse-plugin\dist"
    if (Test-Path -LiteralPath (Join-Path $iconsBase "Auto")) {
        Write-Check "FAIL" "Stray generated cache directory found: skse-plugin/dist/Interface/OStim/icons/OIconForge/Auto"
    } else {
        Write-Check "PASS" "No stray OIconForge/Auto cache in skse-plugin/dist"
    }

    $distOverrides = Join-Path $distRoot "SKSE\Plugins\OIconForge\overrides"
    if (Test-Path -LiteralPath $distOverrides) {
        $ovFiles = Get-ChildItem -LiteralPath $distOverrides -Recurse -File
        if ($ovFiles.Count -gt 0) {
            Write-Check "FAIL" "Unexpected overrides in skse-plugin/dist ($($ovFiles.Count) file(s)); overrides belong per animation pack, not in the base SKSE zip."
        } else {
            Write-Check "PASS" "No stray overrides in skse-plugin/dist"
        }
    } else {
        Write-Check "PASS" "No stray overrides in skse-plugin/dist"
    }

    $junkFiles = Get-ChildItem -LiteralPath $distRoot -Recurse -File | Where-Object {
        $_.Extension -in @(".pdb", ".log", ".tmp", ".bak", ".exp", ".lib")
    }
    if ($junkFiles.Count -gt 0) {
        Write-Check "FAIL" "Stray debug/temp files in skse-plugin/dist: $(($junkFiles | Select-Object -ExpandProperty Name) -join ', ')"
    } else {
        Write-Check "PASS" "No debug/temp junk files (.pdb/.log/.tmp/.bak) in skse-plugin/dist"
    }
} else {
    Write-Check "INFO" "Skipping SKSE dist hygiene checks (scope=$ResolvedScope)"
}

# ---------------------------------------------------------------------------
# 7. Binary Freshness & Embedded Version Metadata
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "--- Binary Freshness & Embedded Metadata ($ResolvedScope) ---" -ForegroundColor Cyan

if ($IncludeSkse) {
    $distDll  = Join-Path $RepoRoot "skse-plugin\dist\SKSE\Plugins\OIconForge.dll"
    $buildDll = Join-Path $RepoRoot "skse-plugin\build\release\Release\OIconForge.dll"

    if (Test-Path -LiteralPath $distDll) {
        $fvi = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($distDll)
        if ($fvi.FileVersion -eq $WinVersion) {
            Write-Check "PASS" "OIconForge.dll FileVersion = $($fvi.FileVersion)"
        } else {
            Write-Check "FAIL" "OIconForge.dll FileVersion = '$($fvi.FileVersion)' (expected '$WinVersion') -- rebuild SKSE plugin!"
        }
        if ($fvi.CompanyName -eq "tetherball88") {
            Write-Check "PASS" "OIconForge.dll CompanyName = $($fvi.CompanyName)"
        } else {
            Write-Check "FAIL" "OIconForge.dll CompanyName = '$($fvi.CompanyName)' (expected 'tetherball88')"
        }

        if (Test-Path -LiteralPath $buildDll) {
            $hDist  = (Get-FileHash -LiteralPath $distDll -Algorithm SHA256).Hash
            $hBuild = (Get-FileHash -LiteralPath $buildDll -Algorithm SHA256).Hash
            if ($hDist -eq $hBuild) {
                Write-Check "PASS" "dist OIconForge.dll matches build/release/Release/OIconForge.dll (SHA-256)"
            } else {
                Write-Check "FAIL" "dist OIconForge.dll differs from build/release/Release/OIconForge.dll -- re-run build-all.ps1!"
            }
        }

        $dllTime = (Get-Item -LiteralPath $distDll).LastWriteTimeUtc
        $skseSrcDirs = @(
            (Join-Path $RepoRoot "skse-plugin\src"),
            (Join-Path $RepoRoot "skse-plugin\include"),
            (Join-Path $RepoRoot "skse-plugin\rust-core\src"),
            (Join-Path $RepoRoot "src-tauri\src\core")
        )
        $newerSkse = @()
        foreach ($d in $skseSrcDirs) {
            if (Test-Path -LiteralPath $d) {
                $newerSkse += Get-ChildItem -LiteralPath $d -Recurse -File | Where-Object { $_.LastWriteTimeUtc -gt $dllTime }
            }
        }
        if ($newerSkse.Count -gt 0) {
            Write-Check "FAIL" "OIconForge.dll is older than $($newerSkse.Count) source file(s) (e.g. $($newerSkse[0].Name)) -- rebuild required!"
        } else {
            Write-Check "PASS" "OIconForge.dll is newer than all SKSE C++/Rust core sources"
        }
    }
}

if ($IncludeStudio) {
    $guiExe      = Join-Path $RepoRoot "bin\oiconforge.exe"
    $cliExe      = Join-Path $RepoRoot "bin\oiconforge-cli.exe"
    $buildGuiExe = Join-Path $RepoRoot "src-tauri\target\release\oiconforge.exe"
    $buildCliExe = Join-Path $RepoRoot "src-tauri\target\release\oiconforge-cli.exe"

    if (Test-Path -LiteralPath $guiExe) {
        $guiFvi = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($guiExe)
        $guiTriplet = "$($guiFvi.FileMajorPart).$($guiFvi.FileMinorPart).$($guiFvi.FileBuildPart)"
        if ($guiTriplet -eq $CoreVersion) {
            Write-Check "PASS" "bin/oiconforge.exe embedded version = $guiTriplet ($($guiFvi.FileVersion))"
        } else {
            Write-Check "FAIL" "bin/oiconforge.exe embedded version = '$guiTriplet' (expected '$CoreVersion') -- rebuild & sync bin/!"
        }

        if (Test-Path -LiteralPath $buildGuiExe) {
            $hBin   = (Get-FileHash -LiteralPath $guiExe -Algorithm SHA256).Hash
            $hBuild = (Get-FileHash -LiteralPath $buildGuiExe -Algorithm SHA256).Hash
            if ($hBin -eq $hBuild) {
                Write-Check "PASS" "bin/oiconforge.exe matches src-tauri/target/release/oiconforge.exe (SHA-256)"
            } else {
                Write-Check "FAIL" "bin/oiconforge.exe differs from src-tauri/target/release/oiconforge.exe -- sync bin/!"
            }
        }

        $guiTime = (Get-Item -LiteralPath $guiExe).LastWriteTimeUtc
        $guiSrcDirs = @(
            (Join-Path $RepoRoot "src"),
            (Join-Path $RepoRoot "src-tauri\src")
        )
        $newerGui = @()
        foreach ($d in $guiSrcDirs) {
            if (Test-Path -LiteralPath $d) {
                $newerGui += Get-ChildItem -LiteralPath $d -Recurse -File | Where-Object { $_.LastWriteTimeUtc -gt $guiTime }
            }
        }
        if ($newerGui.Count -gt 0) {
            Write-Check "FAIL" "bin/oiconforge.exe is older than $($newerGui.Count) source file(s) (e.g. $($newerGui[0].Name)) -- rebuild required!"
        } else {
            Write-Check "PASS" "bin/oiconforge.exe is newer than all frontend & Rust sources"
        }
    }

    if (Test-Path -LiteralPath $cliExe) {
        if (Test-Path -LiteralPath $buildCliExe) {
            $hBin   = (Get-FileHash -LiteralPath $cliExe -Algorithm SHA256).Hash
            $hBuild = (Get-FileHash -LiteralPath $buildCliExe -Algorithm SHA256).Hash
            if ($hBin -eq $hBuild) {
                Write-Check "PASS" "bin/oiconforge-cli.exe matches src-tauri/target/release/oiconforge-cli.exe (SHA-256)"
            } else {
                Write-Check "FAIL" "bin/oiconforge-cli.exe differs from src-tauri/target/release/oiconforge-cli.exe -- sync bin/!"
            }
        }

        $cliTime = (Get-Item -LiteralPath $cliExe).LastWriteTimeUtc
        $newerCli = Get-ChildItem -LiteralPath (Join-Path $RepoRoot "src-tauri\src") -Recurse -File |
            Where-Object { $_.LastWriteTimeUtc -gt $cliTime }
        if ($newerCli.Count -gt 0) {
            Write-Check "FAIL" "bin/oiconforge-cli.exe is older than $($newerCli.Count) Rust source file(s) (e.g. $($newerCli[0].Name)) -- rebuild required!"
        } else {
            Write-Check "PASS" "bin/oiconforge-cli.exe is newer than all Rust sources"
        }
    }
}

# ---------------------------------------------------------------------------
# Summary
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "============================================================" -ForegroundColor Cyan
$summaryColor = if ($script:FailCount -gt 0) { "Red" } elseif ($script:WarnCount -gt 0) { "Yellow" } else { "Green" }
Write-Host (" Summary: {0} PASS | {1} WARN | {2} FAIL" -f $script:PassCount, $script:WarnCount, $script:FailCount) -ForegroundColor $summaryColor
Write-Host "============================================================" -ForegroundColor Cyan

if ($script:FailCount -gt 0) {
    exit 1
}
exit 0
