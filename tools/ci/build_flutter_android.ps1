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

# 3. Build arm64-only release APK (never --split-per-abi, trap T5).
Push-Location 'flutter'
try {
    Invoke-Checked 'flutter' @(
        'build', 'apk', '--release',
        '--target-platform', 'android-arm64',
        '--build-name', $VersionName,
        '--build-number', "$VersionCode"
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
Invoke-Checked $python @('tools/research/check_android_native.py', $apk, '--report', 'artifacts/flutter-android-native-alignment.json')
Invoke-Checked "$sdk/build-tools/35.0.0/zipalign.exe" @('-c', '-P', '16', '-v', '4', $apk)

# 6. Verify libhokace_bridge.so + libhokace_adb_rs.so, engine assets (manifest + EN/ID catalogs + sprites + supplement + stable key),
#    and zero Chaquopy/Python files are packaged.
$verifyPy = @"
import json, sys, zipfile
apk = sys.argv[1]
with zipfile.ZipFile(apk) as zf:
    names = set(zf.namelist())
    required = [
        'lib/arm64-v8a/libhokace_bridge.so',
        'lib/arm64-v8a/libhokace_adb_rs.so',
        'assets/engine/manifest.json',
        'assets/engine/catalog/catalog.json.gz.payload',
        'assets/engine/catalog_id/catalog.json.gz.payload',
        'assets/engine/key/cert.der.payload',
        'assets/engine/key/key.pk8.payload',
    ]
    missing = [r for r in required if r not in names]
    if missing:
        raise SystemExit(f'APK is missing required files: {missing}')
    if 'lib/arm64-v8a/libhokace_adb.so' in names:
        raise SystemExit('APK unexpectedly contains legacy libhokace_adb.so')
    if not any(n.startswith('assets/engine/sprites/') for n in names):
        raise SystemExit('APK is missing assets/engine/sprites/ payloads')
    if not any(n.startswith('assets/engine/catalog_supplement/') for n in names):
        raise SystemExit('APK is missing assets/engine/catalog_supplement/ payloads')
    manifest = json.loads(zf.read('assets/engine/manifest.json'))
    if manifest.get('schema') != 1 or not manifest.get('files') or not manifest.get('producer_inputs'):
        raise SystemExit('APK assets/engine/manifest.json is invalid or empty')
    bad = [
        n for n in sorted(names)
        if any(k in n.lower() for k in ('chaquopy', 'python', 'libpython'))
        or n.lower().endswith(('.py', '.pyc', '.imy'))
    ]
    if bad:
        raise SystemExit(f'APK contains unexpected Python/Chaquopy entries: {bad[:10]}')
    print(
        f'Verified {len(names)} APK entries: libhokace_bridge.so + libhokace_adb_rs.so + '
        f'{len(manifest["files"])} engine manifest files present, 0 Python/Chaquopy entries.'
    )
"@
Invoke-Checked $python @('-c', $verifyPy, $apk)

Copy-Item -LiteralPath $apk -Destination 'artifacts/hok-ace-patch.apk' -Force
$hash = (Get-FileHash 'artifacts/hok-ace-patch.apk' -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content 'artifacts/SHA256SUMS' "$hash  hok-ace-patch.apk" -Encoding ascii
Write-Host "Flutter Android APK ready: artifacts/hok-ace-patch.apk ($hash)"
