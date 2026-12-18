<#
.SYNOPSIS
    Renders HOK ACE Patcher Flutter UI screenshots into a browsable HTML gallery.
.DESCRIPTION
    Ensures generated font assets exist under flutter/assets/fonts, runs the opt-in
    UI capture test suite, and writes PNG screenshots, manifest.json, and index.html.
.PARAMETER OutDir
    Optional output directory (defaults to flutter/build/ui_screenshots).
.PARAMETER Filter
    Optional test name filter passed to `flutter test --plain-name`.
.PARAMETER Open
    Open the generated index.html in the default browser when finished.
#>
[CmdletBinding()]
param(
    [string]$OutDir = '',
    [string]$Filter = '',
    [switch]$Open
)

$ErrorActionPreference = 'Stop'

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$flutterDir = Join-Path $repoRoot 'flutter'
$sourceFontsDir = Join-Path $repoRoot 'resources\fonts'
$destFontsDir = Join-Path $flutterDir 'assets\fonts'

function Test-GeneratedFonts {
    # Keep in sync with SKIP_FONTS in rust/generators/flutter_ui.py.
    $skipFonts = @('sub.ttf')
    $expectedFonts = Get-ChildItem -Path $sourceFontsDir -Filter '*.ttf' -File -ErrorAction Stop |
        Where-Object { $skipFonts -notcontains $_.Name }
    foreach ($font in $expectedFonts) {
        $target = Join-Path $destFontsDir $font.Name
        if (-not (Test-Path -LiteralPath $target)) {
            return $false
        }
    }
    return $true
}

if (-not (Test-GeneratedFonts)) {
    Write-Host 'Generated fonts missing in flutter/assets/fonts; running rust/generators/flutter_ui.py...'
    $venvPython = Join-Path $repoRoot '.venv\Scripts\python.exe'
    $generator = Join-Path $repoRoot 'rust\generators\flutter_ui.py'
    if (Test-Path -LiteralPath $venvPython) {
        & $venvPython $generator
    } else {
        & python $generator
    }
    if ($LASTEXITCODE -ne 0) {
        throw "Font generation failed with exit code $LASTEXITCODE."
    }
    if (-not (Test-GeneratedFonts)) {
        throw 'Expected generated TTF fonts are still missing under flutter/assets/fonts.'
    }
}

if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $resolvedOut = Join-Path $flutterDir 'build\ui_screenshots'
} else {
    if ([System.IO.Path]::IsPathRooted($OutDir)) {
        $resolvedOut = [System.IO.Path]::GetFullPath($OutDir)
    } else {
        $resolvedOut = [System.IO.Path]::GetFullPath((Join-Path (Get-Location).Path $OutDir))
    }
}

if (-not (Test-Path -LiteralPath $resolvedOut)) {
    New-Item -ItemType Directory -Path $resolvedOut -Force | Out-Null
}

$outArg = $resolvedOut -replace '\\', '/'
$exitCode = 1

Push-Location $flutterDir
try {
    $flutterArgs = @(
        'test',
        '--dart-define=HOKACE_UI_CAPTURE=true',
        "--dart-define=HOKACE_UI_CAPTURE_OUT=$outArg"
    )
    if (-not [string]::IsNullOrWhiteSpace($Filter)) {
        $flutterArgs += @('--plain-name', $Filter)
    }
    $flutterArgs += 'test/ui_capture/ui_screenshots_test.dart'

    & flutter @flutterArgs
    $exitCode = $LASTEXITCODE
} finally {
    Pop-Location
}

$indexPath = Join-Path $resolvedOut 'index.html'
if ($exitCode -eq 0) {
    Write-Host "UI screenshot gallery written to: $indexPath"
    if ($Open -and (Test-Path -LiteralPath $indexPath)) {
        Start-Process $indexPath
    }
} else {
    Write-Error "UI screenshot capture failed with exit code $exitCode."
}

exit $exitCode
