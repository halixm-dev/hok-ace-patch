<#
.SYNOPSIS
Build, verify, and package the Flutter Windows release as a portable zip and single-file portable exe with hokace-cli and VC++ runtime DLLs.
#>
param(
    [string]$VersionName = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path "$PSScriptRoot/../..").Path
Set-Location $root

if (-not $VersionName) { $VersionName = (Get-Content -LiteralPath VERSION -Raw).Trim() }

function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed with exit code $LASTEXITCODE" }
}

$python = if (Test-Path '.venv/Scripts/python.exe') {
    (Resolve-Path '.venv/Scripts/python.exe').Path
} else {
    (Get-Command python).Source
}

New-Item -ItemType Directory -Force artifacts | Out-Null

# 1. Verify generated Flutter UI tokens/strings/fonts are up to date.
Invoke-Checked $python @('rust/generators/flutter_ui.py', '--check')

# 1.5. Ensure MSVC toolchain (link.exe) is on PATH when running outside a VS Developer Prompt.
if (-not (Get-Command link.exe -ErrorAction SilentlyContinue)) {
    $vcvars = Get-ChildItem -Path 'C:\Program Files\Microsoft Visual Studio', 'C:\Program Files (x86)\Microsoft Visual Studio' `
        -Filter 'vcvars64.bat' -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName
    if ($vcvars) {
        $envOut = cmd /c "`"$vcvars`" >nul && set"
        foreach ($line in $envOut) {
            if ($line -match '^([^=]+)=(.*)$') {
                [Environment]::SetEnvironmentVariable($Matches[1], $Matches[2], 'Process')
            }
        }
    }
}

# 2. Build hokace-bridge and hokace-cli for x86_64-pc-windows-msvc.
Invoke-Checked 'cargo' @(
    'build',
    '--manifest-path', 'rust/hokace/Cargo.toml',
    '-p', 'hokace-bridge',
    '-p', 'hokace-cli',
    '--release',
    '--target', 'x86_64-pc-windows-msvc'
)

$rustOut = 'rust/hokace/target/x86_64-pc-windows-msvc/release'
$bridgeDll = Join-Path $rustOut 'hokace_bridge.dll'
$cliExe = Join-Path $rustOut 'hokace-cli.exe'
if (-not (Test-Path $bridgeDll)) { throw "Missing $bridgeDll" }
if (-not (Test-Path $cliExe)) { throw "Missing $cliExe" }

# 3. Build Flutter Windows release runner.
# Windows Runner.rc expects 3-part MAJOR.MINOR.PATCH in --build-name and an integer --build-number.
$buildArgs = @('build', 'windows', '--release')
if ($VersionName -match '^(\d+\.\d+\.\d+)\.(\d+)$') {
    $buildArgs += @('--build-name', $Matches[1], '--build-number', $Matches[2])
} elseif ($VersionName -match '^\d+\.\d+\.\d+$') {
    $buildArgs += @('--build-name', $VersionName)
}
# HOKACE_LOG_RELAY is the public address of tools/log_relay; without it the app does not offer to send the log.
$logRelay = "$env:HOKACE_LOG_RELAY".Trim()
if ($logRelay -and $logRelay -notmatch '^https://[^\s"]+$') { throw 'HOKACE_LOG_RELAY must be an https:// address' }
if (-not $logRelay) { Write-Host 'HOKACE_LOG_RELAY is not set; the app will not offer Send log.' }
$buildArgs += "--dart-define=HOKACE_LOG_RELAY=$logRelay"
Push-Location 'flutter'
try {
    Invoke-Checked 'flutter' $buildArgs
} finally {
    Pop-Location
}

$releaseDir = 'flutter/build/windows/x64/runner/Release'
if (-not (Test-Path $releaseDir)) { throw "Expected Flutter Windows release directory missing: $releaseDir" }

# 4. Stage hokace_bridge.dll, hokace-cli.exe, and VC++ runtime DLLs (trap T12).
Copy-Item -LiteralPath $bridgeDll -Destination (Join-Path $releaseDir 'hokace_bridge.dll') -Force
Copy-Item -LiteralPath $cliExe -Destination (Join-Path $releaseDir 'hokace-cli.exe') -Force

$vcDllNames = @('msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll')
$vcSearchDirs = @()
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (Test-Path $vswhere) {
    $vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($vsPath) {
        $crtDirs = Get-ChildItem -Path (Join-Path $vsPath 'VC\Redist\MSVC') -Directory -Recurse -Filter 'Microsoft.VC*.CRT' -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match '\\x64\\' }
        foreach ($d in $crtDirs) { $vcSearchDirs += $d.FullName }
    }
}
$vcSearchDirs += (Join-Path $env:SystemRoot 'System32')

foreach ($dll in $vcDllNames) {
    $found = $null
    foreach ($dir in $vcSearchDirs) {
        $candidate = Join-Path $dir $dll
        if (Test-Path $candidate) {
            $found = $candidate
            break
        }
    }
    if (-not $found) { throw "Could not locate VC++ runtime DLL: $dll" }
    Copy-Item -LiteralPath $found -Destination (Join-Path $releaseDir $dll) -Force
    Write-Host "Staged VC++ runtime DLL: $dll (from $found)"
}

# 4.5. Stage self-contained runtime resources, VERSION, and third-party notices.
foreach ($staleDir in @((Join-Path $releaseDir 'resources'), (Join-Path $releaseDir 'notices'))) {
    if (Test-Path -LiteralPath $staleDir) {
        Remove-Item -LiteralPath $staleDir -Recurse -Force
    }
}

if (-not (Test-Path -LiteralPath 'VERSION')) { throw 'Missing VERSION file' }
Copy-Item -LiteralPath 'VERSION' -Destination (Join-Path $releaseDir 'VERSION') -Force

$resOut = Join-Path $releaseDir 'resources'
New-Item -ItemType Directory -Force $resOut | Out-Null
foreach ($sub in @('adb', 'catalog', 'catalog_id', 'sprites', 'catalog_supplement')) {
    $srcSub = Join-Path 'resources' $sub
    if (-not (Test-Path -LiteralPath $srcSub)) { throw "Missing required resource directory: $srcSub" }
    Copy-Item -LiteralPath $srcSub -Destination (Join-Path $resOut $sub) -Recurse -Force
}

$keyOut = Join-Path $resOut 'key'
New-Item -ItemType Directory -Force $keyOut | Out-Null
foreach ($keyFile in @('cert.der', 'key.pk8')) {
    $srcKey = Join-Path 'resources/key' $keyFile
    if (-not (Test-Path -LiteralPath $srcKey)) { throw "Missing required key file: $srcKey" }
    Copy-Item -LiteralPath $srcKey -Destination (Join-Path $keyOut $keyFile) -Force
}

$noticesMap = @(
    @{ Src = 'resources/notices/GPL-3.0.txt'; Dst = 'GPL-3.0.txt' },
    @{ Src = 'resources/notices/THIRD_PARTY.md'; Dst = 'THIRD_PARTY.md' },
    @{ Src = 'resources/notices/Apache-2.0.txt'; Dst = 'Apache-2.0.txt' },
    @{ Src = 'rust/hokace/oodle/NOTICE.md'; Dst = 'oodle/NOTICE.md' },
    @{ Src = 'rust/hokace/astcenc/NOTICE'; Dst = 'astcenc/NOTICE' },
    @{ Src = 'rust/hokace/codecs/src/astc/LICENSE-MIT'; Dst = 'astc/LICENSE-MIT' },
    @{ Src = 'rust/hokace/codecs/src/bc7/rustbcx/LICENSE'; Dst = 'rustbcx/LICENSE' },
    @{ Src = 'rust/hokace/codecs/src/bc7/rustbcx/NOTICE'; Dst = 'rustbcx/NOTICE' },
    @{ Src = 'rust/hokace/codecs/src/bc7/rustbcx/LICENSE-bc7enc_rdo.txt'; Dst = 'rustbcx/LICENSE-bc7enc_rdo.txt' }
)
$noticesOut = Join-Path $releaseDir 'notices'
foreach ($item in $noticesMap) {
    if (-not (Test-Path -LiteralPath $item.Src)) { throw "Missing required notice file: $($item.Src)" }
    $dstPath = Join-Path $noticesOut $item.Dst
    $dstParent = Split-Path -Parent $dstPath
    New-Item -ItemType Directory -Force $dstParent | Out-Null
    Copy-Item -LiteralPath $item.Src -Destination $dstPath -Force
}

# 5. Run hokace-cli.exe --smoketest against a temporary directory and verify ok: true.
$smokeDir = Join-Path ([IO.Path]::GetTempPath()) ("hokace-smoke-" + [Guid]::NewGuid().ToString('N'))
try {
    New-Item -ItemType Directory -Force $smokeDir | Out-Null
    $stagedCli = (Resolve-Path (Join-Path $releaseDir 'hokace-cli.exe')).Path
    $hadResEnv = Test-Path Env:HOKACE_RESOURCES_DIR
    $prevResEnv = if ($hadResEnv) { $env:HOKACE_RESOURCES_DIR } else { $null }
    if ($hadResEnv) { Remove-Item Env:HOKACE_RESOURCES_DIR }
    Push-Location $smokeDir
    try {
        Invoke-Checked $stagedCli @('--smoketest', $smokeDir)
    } finally {
        Pop-Location
        if ($hadResEnv) { $env:HOKACE_RESOURCES_DIR = $prevResEnv }
    }
    $report = Get-Content (Join-Path $smokeDir 'smoketest.json') -Raw | ConvertFrom-Json
    $report.passed | ForEach-Object { Write-Host "  ok  $_" }
    if (-not $report.ok) { throw 'hokace-cli --smoketest reported ok=false' }
    if ($report.passed -notcontains 'catalogs') { throw "hokace-cli --smoketest missing 'catalogs' check" }
    if ($report.passed -notcontains 'catalog supplement') { throw "hokace-cli --smoketest missing 'catalog supplement' check" }
} finally {
    Remove-Item -LiteralPath $smokeDir -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath "$smokeDir.log" -Force -ErrorAction SilentlyContinue
}

# 6. Package portable zip under artifacts/.
$stageParent = Join-Path ([IO.Path]::GetTempPath()) ("hokace-win-pkg-" + [Guid]::NewGuid().ToString('N'))
$bundleDir = Join-Path $stageParent 'HOK ACE Language Patcher'
try {
    New-Item -ItemType Directory -Force $bundleDir | Out-Null
    Copy-Item -Path (Join-Path $releaseDir '*') -Destination $bundleDir -Recurse -Force
    $zipPath = Join-Path $root 'artifacts/hok-ace-patch-windows-x64.zip'
    if (Test-Path $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
    Compress-Archive -Path $bundleDir -DestinationPath $zipPath -CompressionLevel Optimal
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
    try {
        $bundlePrefix = 'HOK ACE Language Patcher/'
        $entries = New-Object 'System.Collections.Generic.List[string]'
        foreach ($entry in $zip.Entries) {
            $norm = $entry.FullName -replace '\\', '/'
            if ($norm.StartsWith($bundlePrefix)) {
                $norm = $norm.Substring($bundlePrefix.Length)
            }
            if ($norm) { [void]$entries.Add($norm) }
        }
        $entrySet = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::Ordinal)
        foreach ($e in $entries) { [void]$entrySet.Add($e) }
        $required = @(
            'hokace_bridge.dll',
            'hokace-cli.exe',
            'msvcp140.dll',
            'vcruntime140.dll',
            'vcruntime140_1.dll',
            'VERSION',
            'resources/adb/adb.exe',
            'resources/adb/AdbWinApi.dll',
            'resources/adb/AdbWinUsbApi.dll',
            'resources/catalog/catalog.json.gz',
            'resources/catalog_id/catalog.json.gz',
            'resources/catalog_supplement/texts.json',
            'resources/catalog_supplement/leaderboards.json',
            'resources/key/cert.der',
            'resources/key/key.pk8',
            'notices/GPL-3.0.txt',
            'notices/THIRD_PARTY.md',
            'notices/Apache-2.0.txt',
            'notices/oodle/NOTICE.md',
            'notices/astcenc/NOTICE',
            'notices/astc/LICENSE-MIT',
            'notices/rustbcx/LICENSE',
            'notices/rustbcx/NOTICE',
            'notices/rustbcx/LICENSE-bc7enc_rdo.txt'
        )
        $missing = @($required | Where-Object { -not $entrySet.Contains($_) })
        if ($missing.Count -gt 0) {
            throw "Windows zip missing required entries: $($missing -join ', ')"
        }
        $hasSprites = @($entries | Where-Object { $_.StartsWith('resources/sprites/') -and -not $_.EndsWith('/') }).Count -gt 0
        if (-not $hasSprites) {
            throw 'Windows zip missing resources/sprites/ entries'
        }
        $forbidden = New-Object 'System.Collections.Generic.List[string]'
        $badNameRe = '(?i)(python|pyinstaller|chaquopy|__pycache__|base_library\.zip)'
        $badExtRe = '(?i)\.(py|pyc|pyd|imy)$'
        foreach ($e in $entries) {
            $leaf = Split-Path -Leaf $e
            $ignoreCase = [System.StringComparison]::OrdinalIgnoreCase
            if ($e.StartsWith('resources/runtime/', $ignoreCase) -or $e.StartsWith('resources/qtsvfs/', $ignoreCase) -or $leaf -eq 'hok-ace-english.jks') {
                [void]$forbidden.Add($e)
                continue
            }
            $segments = $e -split '/'
            $badSeg = $false
            foreach ($seg in $segments) {
                if ($seg -match $badNameRe) { $badSeg = $true; break }
            }
            if ($badSeg -or ($e -match $badExtRe)) {
                [void]$forbidden.Add($e)
            }
        }
        if ($forbidden.Count -gt 0) {
            $sample = ($forbidden | Select-Object -First 20) -join ', '
            throw "Windows zip contains forbidden entries ($($forbidden.Count)): $sample"
        }
        Write-Host "Verified $($entries.Count) Windows zip entries: all required resources/notices present, 0 forbidden/Python entries."
    } finally {
        $zip.Dispose()
    }
} finally {
    Remove-Item -LiteralPath $stageParent -Recurse -Force -ErrorAction SilentlyContinue
}

# 7. Wrap the verified portable zip in one portable exe that extracts once to
#    %LOCALAPPDATA%\HOK ACE Language Patcher\app and launches hokace_patcher.exe.
$bundleZip = (Resolve-Path 'artifacts/hok-ace-patch-windows-x64.zip').Path
$hadBundleEnv = Test-Path Env:HOKACE_BUNDLE_ZIP
$prevBundleEnv = if ($hadBundleEnv) { $env:HOKACE_BUNDLE_ZIP } else { $null }
$env:HOKACE_BUNDLE_ZIP = $bundleZip
try {
    Invoke-Checked 'cargo' @(
        'build',
        '--manifest-path', 'rust/hokace/Cargo.toml',
        '-p', 'hokace-bootstrap',
        '--release',
        '--target', 'x86_64-pc-windows-msvc',
        '--locked'
    )
} finally {
    if ($hadBundleEnv) {
        $env:HOKACE_BUNDLE_ZIP = $prevBundleEnv
    } else {
        Remove-Item Env:HOKACE_BUNDLE_ZIP -ErrorAction SilentlyContinue
    }
}
$bootstrapExe = 'rust/hokace/target/x86_64-pc-windows-msvc/release/hokace-bootstrap.exe'
if (-not (Test-Path -LiteralPath $bootstrapExe)) { throw "Missing built single-file bootstrap: $bootstrapExe" }
Copy-Item -LiteralPath $bootstrapExe -Destination 'artifacts/hok-ace-patch-windows-x64.exe' -Force

# 7.5. Verify the single-file bootstrap exe embeds Windows PE icon resources (RT_ICON=3, RT_GROUP_ICON=14, IDI_APP_ICON=101).
function Assert-PeHasAppIcon([string]$ExePath) {
    $bytes = [IO.File]::ReadAllBytes($ExePath)
    if ($bytes.Length -lt 0x40 -or $bytes[0] -ne 0x4D -or $bytes[1] -ne 0x5A) {
        throw "Not a valid PE executable: $ExePath"
    }
    $peOffset = [BitConverter]::ToInt32($bytes, 0x3C)
    if ($bytes[$peOffset] -ne 0x50 -or $bytes[$peOffset + 1] -ne 0x45 -or $bytes[$peOffset + 2] -ne 0 -or $bytes[$peOffset + 3] -ne 0) {
        throw "Missing PE signature in $ExePath"
    }
    $coff = $peOffset + 4
    $numSections = [BitConverter]::ToUInt16($bytes, $coff + 2)
    $optSize = [BitConverter]::ToUInt16($bytes, $coff + 16)
    $opt = $coff + 20
    $magic = [BitConverter]::ToUInt16($bytes, $opt)
    $dataDirs = if ($magic -eq 0x10B) { $opt + 96 } elseif ($magic -eq 0x20B) { $opt + 112 } else { throw "Unsupported PE optional header magic 0x$($magic.ToString('X')) in $ExePath" }
    $rsrcRva = [BitConverter]::ToUInt32($bytes, $dataDirs + 16)
    $rsrcSize = [BitConverter]::ToUInt32($bytes, $dataDirs + 20)
    if ($rsrcRva -eq 0 -or $rsrcSize -eq 0) {
        throw "Single-file Windows bootstrap has no PE resource table (missing icon): $ExePath"
    }
    $secTable = $opt + $optSize
    $rsrcBase = -1
    for ($i = 0; $i -lt $numSections; $i++) {
        $sec = $secTable + ($i * 40)
        $virtSize = [BitConverter]::ToUInt32($bytes, $sec + 8)
        $virtAddr = [BitConverter]::ToUInt32($bytes, $sec + 12)
        $rawSize = [BitConverter]::ToUInt32($bytes, $sec + 16)
        $rawPtr = [BitConverter]::ToUInt32($bytes, $sec + 20)
        $span = [Math]::Max($virtSize, $rawSize)
        if ($rsrcRva -ge $virtAddr -and $rsrcRva -lt ($virtAddr + $span)) {
            $rsrcBase = [int]($rawPtr + ($rsrcRva - $virtAddr))
            break
        }
    }
    if ($rsrcBase -lt 0) {
        throw "Could not map PE resource directory RVA in $ExePath"
    }
    $numNamed = [BitConverter]::ToUInt16($bytes, $rsrcBase + 12)
    $numId = [BitConverter]::ToUInt16($bytes, $rsrcBase + 14)
    $hasRtIcon = $false
    $hasRtGroupIcon = $false
    $hasAppIconId = $false
    for ($i = $numNamed; $i -lt ($numNamed + $numId); $i++) {
        $entry = $rsrcBase + 16 + ($i * 8)
        $typeId = [BitConverter]::ToUInt32($bytes, $entry)
        $dataOrSubdir = [BitConverter]::ToUInt32($bytes, $entry + 4)
        if ($typeId -eq 3) { $hasRtIcon = $true }
        if ($typeId -eq 14) {
            $hasRtGroupIcon = $true
            if (([int64]$dataOrSubdir -band 0x80000000L) -ne 0) {
                $subdir = $rsrcBase + [int]([int64]$dataOrSubdir -band 0x7FFFFFFFL)
                $subNamed = [BitConverter]::ToUInt16($bytes, $subdir + 12)
                $subId = [BitConverter]::ToUInt16($bytes, $subdir + 14)
                for ($j = $subNamed; $j -lt ($subNamed + $subId); $j++) {
                    $subEntry = $subdir + 16 + ($j * 8)
                    if ([BitConverter]::ToUInt32($bytes, $subEntry) -eq 101) {
                        $hasAppIconId = $true
                    }
                }
            }
        }
    }
    if (-not ($hasRtIcon -and $hasRtGroupIcon -and $hasAppIconId)) {
        throw "Single-file Windows bootstrap is missing expected PE icon resources (RT_ICON=$hasRtIcon, RT_GROUP_ICON=$hasRtGroupIcon, IDI_APP_ICON=$hasAppIconId): $ExePath"
    }
}
Assert-PeHasAppIcon (Resolve-Path 'artifacts/hok-ace-patch-windows-x64.exe').Path
Write-Host 'Verified single-file Windows exe embeds PE icon resources (RT_ICON, RT_GROUP_ICON, IDI_APP_ICON=101).'

# 8. Smoke-test the single-file exe by extracting it into a temporary LOCALAPPDATA
#    and running the extracted hokace-cli --smoketest.
$sfxSmokeRoot = Join-Path ([IO.Path]::GetTempPath()) ("hokace-sfx-smoke-" + [Guid]::NewGuid().ToString('N'))
try {
    New-Item -ItemType Directory -Force $sfxSmokeRoot | Out-Null
    $hadLocalAppData = Test-Path Env:LOCALAPPDATA
    $prevLocalAppData = if ($hadLocalAppData) { $env:LOCALAPPDATA } else { $null }
    $env:LOCALAPPDATA = $sfxSmokeRoot
    try {
        $singleExe = (Resolve-Path 'artifacts/hok-ace-patch-windows-x64.exe').Path
        # The release bootstrap is a GUI-subsystem exe, so wait on the process itself.
        $extractProcess = Start-Process -FilePath $singleExe -ArgumentList '--hokace-extract-only' -Wait -PassThru
        if ($extractProcess.ExitCode -ne 0) { throw "Single-file Windows bootstrap failed to extract (exit $($extractProcess.ExitCode))" }
    } finally {
        if ($hadLocalAppData) {
            $env:LOCALAPPDATA = $prevLocalAppData
        } else {
            Remove-Item Env:LOCALAPPDATA -ErrorAction SilentlyContinue
        }
    }
    $extractedDir = Join-Path $sfxSmokeRoot 'HOK ACE Language Patcher\app'
    $extractedRunner = Join-Path $extractedDir 'hokace_patcher.exe'
    $extractedCli = Join-Path $extractedDir 'hokace-cli.exe'
    if (-not (Test-Path -LiteralPath $extractedRunner)) { throw "Single-file Windows bootstrap did not extract $extractedRunner" }
    if (-not (Test-Path -LiteralPath $extractedCli)) { throw "Single-file Windows bootstrap did not extract $extractedCli" }
    $sfxSmokeOut = Join-Path $sfxSmokeRoot 'smoke'
    New-Item -ItemType Directory -Force $sfxSmokeOut | Out-Null
    Push-Location $sfxSmokeOut
    try {
        Invoke-Checked $extractedCli @('--smoketest', $sfxSmokeOut)
    } finally {
        Pop-Location
    }
    $sfxReport = Get-Content (Join-Path $sfxSmokeOut 'smoketest.json') -Raw | ConvertFrom-Json
    if (-not $sfxReport.ok) { throw 'Extracted hokace-cli --smoketest reported ok=false' }
    Write-Host 'Verified single-file Windows exe: extracted runner and hokace-cli --smoketest ok.'
} finally {
    Remove-Item -LiteralPath $sfxSmokeRoot -Recurse -Force -ErrorAction SilentlyContinue
}

$zipHash = (Get-FileHash 'artifacts/hok-ace-patch-windows-x64.zip' -Algorithm SHA256).Hash.ToLowerInvariant()
$exeHash = (Get-FileHash 'artifacts/hok-ace-patch-windows-x64.exe' -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content 'artifacts/windows-SHA256SUMS' @(
    "$exeHash  hok-ace-patch-windows-x64.exe",
    "$zipHash  hok-ace-patch-windows-x64.zip"
) -Encoding ascii
Write-Host "Flutter Windows portable zip ready: artifacts/hok-ace-patch-windows-x64.zip ($zipHash)"
Write-Host "Flutter Windows single-file portable exe ready: artifacts/hok-ace-patch-windows-x64.exe ($exeHash)"
