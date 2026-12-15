<#
.SYNOPSIS
Verify flutter_rust_bridge v2 version pins and confirm generated bridge code is up to date.
#>
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$cargoToml = Get-Content (Join-Path $root 'rust\hokace\bridge\Cargo.toml') -Raw
$pubspec = Get-Content (Join-Path $root 'flutter\packages\hokace_bridge\pubspec.yaml') -Raw

if ($cargoToml -notmatch 'flutter_rust_bridge\s*=\s*"=([^"]+)"') {
    throw 'Could not find pinned flutter_rust_bridge version in rust/hokace/bridge/Cargo.toml'
}
$rustVersion = $Matches[1]

if ($pubspec -notmatch 'flutter_rust_bridge:\s*([^\s#]+)') {
    throw 'Could not find pinned flutter_rust_bridge version in flutter/packages/hokace_bridge/pubspec.yaml'
}
$dartVersion = $Matches[1]

$codegenRaw = (& flutter_rust_bridge_codegen --version) 2>&1
if ($LASTEXITCODE -ne 0) {
    throw "flutter_rust_bridge_codegen --version failed: $codegenRaw"
}
if ($codegenRaw -notmatch '(\d+\.\d+\.\d+(?:-[^\s]+)?)') {
    throw "Could not parse flutter_rust_bridge_codegen version: $codegenRaw"
}
$codegenVersion = $Matches[1]

if ($rustVersion -ne $dartVersion -or $rustVersion -ne $codegenVersion) {
    throw "FRB version mismatch (trap T1): Cargo.toml=$rustVersion, pubspec.yaml=$dartVersion, codegen=$codegenVersion"
}
Write-Host "FRB version pins match: $rustVersion"

Push-Location (Join-Path $root 'flutter\packages\hokace_bridge')
try {
    & flutter_rust_bridge_codegen generate
    if ($LASTEXITCODE -ne 0) {
        throw "flutter_rust_bridge_codegen generate failed with exit code $LASTEXITCODE"
    }
} finally {
    Pop-Location
}

& git -C $root diff --exit-code -- rust/hokace/bridge/src/frb_generated.rs flutter/packages/hokace_bridge/lib/src/rust
if ($LASTEXITCODE -ne 0) {
    throw 'Generated flutter_rust_bridge files are out of date; run flutter_rust_bridge_codegen generate and commit the result.'
}

Write-Host 'Bridge codegen is reproducible and up to date.'
