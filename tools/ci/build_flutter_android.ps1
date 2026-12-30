<#
.SYNOPSIS
Build and verify the Flutter Android release APK (arm64-v8a, R8, 16 KiB aligned, zero Python).
#>
param(
    [string]$VersionName = '',
    [int]$VersionCode = 0
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path "$PSScriptRoot/../..").Path
Set-Location $root
. "$PSScriptRoot/android_version_code.ps1"

if (-not $VersionName) { $VersionName = (Get-Content -LiteralPath VERSION -Raw).Trim() }
if ($VersionName -notmatch '^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$') {
    throw 'Use a patch version such as 1.6.1.1'
}
if ($VersionCode -eq 0) { $VersionCode = Get-AndroidVersionCode -Version $VersionName }
if ($VersionCode -lt 1 -or $VersionCode -gt 2100000000) { throw "Android versionCode is out of range: $VersionCode" }

function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed with exit code $LASTEXITCODE" }
}

$python = if (Test-Path '.venv/Scripts/python.exe') {
    (Resolve-Path '.venv/Scripts/python.exe').Path
} else {
    (Get-Command python).Source
}

$sdk = $env:ANDROID_HOME
if (-not $sdk) { throw 'ANDROID_HOME is required' }
$ndk = Join-Path $sdk 'ndk/28.2.13676358'
if (-not (Test-Path $ndk)) { throw "Pinned NDK 28.2.13676358 not found at $ndk" }

New-Item -ItemType Directory -Force artifacts | Out-Null

# 1. Verify generated Flutter UI tokens/strings/fonts are up to date.
Invoke-Checked $python @('rust/generators/flutter_ui.py', '--check')

# 2. Cross-compile hokace-bridge and hokace-adb-jni for aarch64-linux-android with NDK r28 (16 KiB aligned via
#    rust/hokace/.cargo/config.toml, running from rust/hokace so rustup uses its pinned toolchain) and stage
#    both into jniLibs/arm64-v8a so Gradle packages them into the APK.
$ndkBin = Join-Path $ndk 'toolchains/llvm/prebuilt/windows-x86_64/bin'
$linker = Join-Path $ndkBin 'aarch64-linux-android29-clang.cmd'
$ar = Join-Path $ndkBin 'llvm-ar.exe'
if (-not (Test-Path $linker)) { throw "NDK clang linker not found at $linker" }

$prevLinker = $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER
$prevCc = $env:CC_aarch64_linux_android
$prevAr = $env:AR_aarch64_linux_android
Push-Location (Join-Path $root 'rust/hokace')
try {
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $linker
    $env:CC_aarch64_linux_android = $linker
    $env:AR_aarch64_linux_android = $ar
    Invoke-Checked 'cargo' @(
        'build',
        '-p', 'hokace-bridge',
        '-p', 'hokace-adb-jni',
        '--release',
        '--locked',
        '--target', 'aarch64-linux-android'
    )
} finally {
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $prevLinker
    $env:CC_aarch64_linux_android = $prevCc
    $env:AR_aarch64_linux_android = $prevAr
    Pop-Location
}

$bridgeSo = 'rust/hokace/target/aarch64-linux-android/release/libhokace_bridge.so'
if (-not (Test-Path $bridgeSo)) { throw "Built bridge library missing: $bridgeSo" }
$adbSo = 'rust/hokace/target/aarch64-linux-android/release/libhokace_adb_rs.so'
if (-not (Test-Path $adbSo)) { throw "Built ADB pairing library missing: $adbSo" }
$jniDir = 'flutter/android/app/src/main/jniLibs/arm64-v8a'
New-Item -ItemType Directory -Force $jniDir | Out-Null
Copy-Item -LiteralPath $bridgeSo -Destination (Join-Path $jniDir 'libhokace_bridge.so') -Force
Copy-Item -LiteralPath $adbSo -Destination (Join-Path $jniDir 'libhokace_adb_rs.so') -Force

# 3. Build arm64-only release APK (never --split-per-abi, trap T5). HOKACE_LOG_RELAY is the public address of
#    tools/log_relay; without it the app does not offer to send the log.
$logRelay = "$env:HOKACE_LOG_RELAY".Trim()
if ($logRelay -and $logRelay -notmatch '^https://[^\s"]+$') { throw 'HOKACE_LOG_RELAY must be an https:// address' }
if (-not $logRelay) { Write-Host 'HOKACE_LOG_RELAY is not set; the app will not offer Send log.' }
Push-Location 'flutter'
try {
    Invoke-Checked 'flutter' @(
        'build', 'apk', '--release',
        '--target-platform', 'android-arm64',
        '--build-name', $VersionName,
        '--build-number', "$VersionCode",
        "--dart-define=HOKACE_LOG_RELAY=$logRelay"
    )
} finally {
    Pop-Location
}

$apk = 'flutter/build/app/outputs/flutter-apk/app-release.apk'
if (-not (Test-Path $apk)) { throw "Expected Flutter APK is missing at $apk" }
$badging = (& "$sdk/build-tools/35.0.0/aapt2.exe" dump badging $apk) -join "`n"
if ($LASTEXITCODE -ne 0) { throw 'aapt2 dump badging failed' }
if ($badging -notmatch "versionCode='$VersionCode'") { throw "APK versionCode does not match $VersionCode" }
if ($badging -notmatch "versionName='$([regex]::Escape($VersionName))'") { throw "APK versionName does not match $VersionName" }

# 4. Sign with v3 lineage key if release keystore env vars are configured.
if ($env:ANDROID_RELEASE_KEYSTORE) {
    & "$PSScriptRoot/sign_android.ps1" -Apk $apk
    Invoke-Checked "$sdk/build-tools/35.0.0/apksigner.bat" @('verify', '--print-certs', '-v', $apk)
} else {
    Write-Host 'ANDROID_RELEASE_KEYSTORE is not set; skipping release v3 lineage signing (APK remains debug-signed).'
}

# 5. Verify 16 KiB ELF alignment on every .so and 16 KiB ZIP alignment on the APK (trap T14).
$apkPath = (Resolve-Path -LiteralPath $apk).Path
$alignmentReport = (Join-Path (Get-Location).Path 'artifacts/flutter-android-native-alignment.json')
Push-Location (Join-Path $root 'rust/hokace')
try {
    Invoke-Checked 'cargo' @(
        'run',
        '--locked',
        '-p', 'hokace-core',
        '--bin', 'check_android_native',
        '--', $apkPath, '--report', $alignmentReport
    )
} finally {
    Pop-Location
}
Invoke-Checked "$sdk/build-tools/35.0.0/zipalign.exe" @('-c', '-P', '16', '-v', '4', $apk)

# 6. Verify libhokace_bridge.so + libhokace_adb_rs.so, engine assets (manifest + EN/ID catalogs + sprites + supplement + stable key),
#    third-party/GPL notices, and zero Chaquopy/Python files are packaged.
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [System.IO.Compression.ZipFile]::OpenRead($apkPath)
try {
    $names = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::Ordinal)
    foreach ($entry in $archive.Entries) { [void]$names.Add($entry.FullName) }
    $required = @(
        'lib/arm64-v8a/libhokace_bridge.so',
        'lib/arm64-v8a/libhokace_adb_rs.so',
        'assets/engine/manifest.json',
        'assets/engine/catalog/catalog.json.gz.payload',
        'assets/engine/catalog_id/catalog.json.gz.payload',
        'assets/engine/key/cert.der.payload',
        'assets/engine/key/key.pk8.payload',
        'assets/notices/GPL-3.0.txt',
        'assets/notices/THIRD_PARTY.md',
        'assets/notices/Shizuku-API-MIT.txt',
        'assets/notices/Apache-2.0.txt',
        'assets/notices/Wireless-debugging-NOTICES.txt',
        'assets/notices/oodle/NOTICE.md',
        'assets/notices/astcenc/NOTICE',
        'assets/notices/astc/LICENSE-MIT',
        'assets/notices/rustbcx/LICENSE',
        'assets/notices/rustbcx/NOTICE',
        'assets/notices/rustbcx/LICENSE-bc7enc_rdo.txt'
    )
    $missing = @($required | Where-Object { -not $names.Contains($_) })
    if ($missing.Count -gt 0) { throw "APK is missing required files: $($missing -join ', ')" }
    if ($names.Contains('lib/arm64-v8a/libhokace_adb.so')) { throw 'APK unexpectedly contains legacy libhokace_adb.so' }
    $hasSprites = $false
    $hasSupplement = $false
    $bad = [System.Collections.Generic.List[string]]::new()
    foreach ($name in $names) {
        if ($name.StartsWith('assets/engine/sprites/')) { $hasSprites = $true }
        if ($name.StartsWith('assets/engine/catalog_supplement/')) { $hasSupplement = $true }
        $lower = $name.ToLowerInvariant()
        if ($lower.Contains('chaquopy') -or $lower.Contains('python') -or $lower.Contains('libpython') -or
            $lower.EndsWith('.py') -or $lower.EndsWith('.pyc') -or $lower.EndsWith('.imy')) {
            $bad.Add($name)
        }
    }
    if (-not $hasSprites) { throw 'APK is missing assets/engine/sprites/ payloads' }
    if (-not $hasSupplement) { throw 'APK is missing assets/engine/catalog_supplement/ payloads' }
    $manifestEntry = $archive.GetEntry('assets/engine/manifest.json')
    if (-not $manifestEntry) { throw 'APK is missing assets/engine/manifest.json' }
    $reader = [System.IO.StreamReader]::new($manifestEntry.Open())
    try { $manifest = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
    function Get-JsonMapCount($value) {
        if ($null -eq $value) { return 0 }
        if ($value -is [array]) { return $value.Count }
        if ($value -is [string] -or $value -is [ValueType]) { return 0 }
        return @($value.PSObject.Properties).Count
    }
    $schema = $manifest.PSObject.Properties['schema']
    $schemaIsOne = $false
    if ($schema -and ($schema.Value -is [int] -or $schema.Value -is [long])) { $schemaIsOne = ($schema.Value -eq 1) }
    $files = $manifest.PSObject.Properties['files']
    $inputs = $manifest.PSObject.Properties['producer_inputs']
    $fileCount = if ($files) { Get-JsonMapCount $files.Value } else { 0 }
    $inputCount = if ($inputs) { Get-JsonMapCount $inputs.Value } else { 0 }
    if (-not $schemaIsOne -or $fileCount -eq 0 -or $inputCount -eq 0) {
        throw 'APK assets/engine/manifest.json is invalid or empty'
    }
    if ($bad.Count -gt 0) {
        $bad = @($bad | Sort-Object)
        throw "APK contains unexpected Python/Chaquopy entries: $(@($bad | Select-Object -First 10) -join ', ')"
    }
    Write-Host "Verified $($names.Count) APK entries: libhokace_bridge.so + libhokace_adb_rs.so + $fileCount engine manifest files + notices present, 0 Python/Chaquopy entries."
} finally {
    $archive.Dispose()
}

Copy-Item -LiteralPath $apk -Destination 'artifacts/hok-ace-patch.apk' -Force
$hash = (Get-FileHash 'artifacts/hok-ace-patch.apk' -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content 'artifacts/SHA256SUMS' "$hash  hok-ace-patch.apk" -Encoding ascii
Write-Host "Flutter Android APK ready: artifacts/hok-ace-patch.apk ($hash)"
