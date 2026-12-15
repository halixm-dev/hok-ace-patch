<#
.SYNOPSIS
Build, verify, and package the Flutter Windows release folder with hokace-cli and VC++ runtime DLLs.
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

# 5. Run hokace-cli.exe --smoketest against a temporary directory and verify ok: true.
$smokeDir = Join-Path ([IO.Path]::GetTempPath()) ("hokace-smoke-" + [Guid]::NewGuid().ToString('N'))
try {
    $stagedCli = (Resolve-Path (Join-Path $releaseDir 'hokace-cli.exe')).Path
    Invoke-Checked $stagedCli @('--smoketest', $smokeDir)
    $report = Get-Content (Join-Path $smokeDir 'smoketest.json') -Raw | ConvertFrom-Json
    $report.passed | ForEach-Object { Write-Host "  ok  $_" }
    if (-not $report.ok) { throw 'hokace-cli --smoketest reported ok=false' }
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
} finally {
    Remove-Item -LiteralPath $stageParent -Recurse -Force -ErrorAction SilentlyContinue
}

$hash = (Get-FileHash 'artifacts/hok-ace-patch-windows-x64.zip' -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content 'artifacts/windows-SHA256SUMS' "$hash  hok-ace-patch-windows-x64.zip" -Encoding ascii
Write-Host "Flutter Windows portable zip ready: artifacts/hok-ace-patch-windows-x64.zip ($hash)"
