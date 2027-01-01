# Downloads and extracts the prebuilt KDE Craft Qt 6 + KDE Frameworks 6 (KF6) + Breeze + Kirigami 6
# SDK for Windows x64 (MSVC 2022) from https://files.kde.org/craft/Qt6/.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/fetch-windows-kf6.ps1 [-Prefix <dir>] [-CacheDir <dir>] [-IncludeWebEngine]
#
# By default, extracts into `target\craft-kf6` and caches downloaded `.7z` archives in `target\craft-cache`.

param(
    [string] $Prefix = "",
    [string] $CacheDir = "",
    [string] $CraftBaseUrl = "https://files.kde.org/craft/Qt6/26.10/windows/cl/msvc2022/x86_64/RelWithDebInfo",
    [switch] $NoWebEngine
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$root = Split-Path -Parent $PSScriptRoot
if (-not $Prefix) { $Prefix = Join-Path $root 'target\craft-kf6' }
if (-not $CacheDir) { $CacheDir = Join-Path $root 'target\craft-cache' }

New-Item -ItemType Directory -Force -Path $Prefix | Out-Null
New-Item -ItemType Directory -Force -Path $CacheDir | Out-Null

function Get-Sha256Hex([string]$filePath) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $fs = [System.IO.File]::OpenRead($filePath)
        try {
            $bytes = $sha.ComputeHash($fs)
            return ([System.BitConverter]::ToString($bytes) -replace '-', '').ToLowerInvariant()
        } finally {
            $fs.Dispose()
        }
    } finally {
        $sha.Dispose()
    }
}

# Locate 7z.exe
$sevenZip = @(
    (Get-Command 7z.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source),
    'C:\Program Files\7-Zip\7z.exe',
    'C:\Program Files (x86)\7-Zip\7z.exe'
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1

if (-not $sevenZip) {
    throw "7-Zip (7z.exe) not found. Please install 7-Zip or add 7z.exe to PATH."
}

$manifestUrl = "$CraftBaseUrl/manifest.json"
$manifestPath = Join-Path $CacheDir 'manifest.json'
Write-Host "Fetching Craft manifest: $manifestUrl"
Invoke-WebRequest -UseBasicParsing -Uri $manifestUrl -OutFile $manifestPath
$manifest = (Get-Content -Raw -Path $manifestPath) | ConvertFrom-Json

$abiProp = $manifest.packages.PSObject.Properties | Select-Object -First 1
$pkgMap = @{}
foreach ($entry in $abiProp.Value) {
    $pkgMap[$entry.name] = $entry
}

$packages = @(
    # Core runtime libraries required by Qt 6 & KF6
    'libs/zlib',
    'libs/libb2',
    'libs/libbzip2',
    'libs/liblzma',
    'libs/libzstd',
    'libs/brotli',
    'libs/expat',
    'libs/openssl',
    'libs/iconv',
    'libs/icu',
    'libs/libxml2',
    'libs/libunistring',
    'libs/gettext',
    'libs/pcre2',
    'libs/freetype',
    'libs/harfbuzz',
    'libs/libpng',
    'libs/libjpeg-turbo',
    'libs/tiff',
    'libs/webp',
    'libs/dbus',
    'libs/sqlite',
    'libs/shared-mime-info',
    'libs/pthreads',
    # Qt 6
    'libs/qt6/qtbase',
    'libs/qt6/qtshadertools',
    'libs/qt6/qtdeclarative',
    'libs/qt6/qtsvg',
    'libs/qt6/qtimageformats',
    'libs/qt6/qt5compat',
    'libs/qt6/qtwebchannel',
    'libs/qt6/qtpositioning',
    # KDE Frameworks 6 + Kirigami + Breeze + Notifications
    'kde/frameworks/tier1/breeze-icons',
    'kde/frameworks/tier1/karchive',
    'kde/frameworks/tier1/kcodecs',
    'kde/frameworks/tier1/kconfig',
    'kde/frameworks/tier1/kcoreaddons',
    'kde/frameworks/tier1/kguiaddons',
    'kde/frameworks/tier1/ki18n',
    'kde/frameworks/tier1/kirigami',
    'kde/frameworks/tier1/kwidgetsaddons',
    'kde/frameworks/tier1/kwindowsystem',
    'kde/frameworks/tier1/sonnet',
    'kde/frameworks/tier2/kcolorscheme',
    'kde/frameworks/tier2/kstatusnotifieritem',
    'kde/frameworks/tier3/kconfigwidgets',
    'kde/frameworks/tier3/kiconthemes',
    'kde/frameworks/tier3/knotifications',
    'kde/frameworks/tier3/qqc2-desktop-style',
    'kde/frameworks/tier4/frameworkintegration',
    'kde/plasma/breeze',
    'dev-utils/snoretoast'
)

if (-not $NoWebEngine) {
    $packages += 'libs/qt6/qtwebengine'
}

foreach ($pkgName in $packages) {
    if (-not $pkgMap.ContainsKey($pkgName)) {
        Write-Warning "Package not found in Craft manifest (skipping): $pkgName"
        continue
    }
    $build = $pkgMap[$pkgName].build | Select-Object -First 1
    $binFile = $build.files.Binary
    if (-not $binFile -or -not $binFile.fileName) {
        Write-Warning "No Binary archive for $pkgName (skipping)"
        continue
    }
    $relFile = $binFile.fileName
    $expectedSha = $binFile.checksum
    $archiveName = Split-Path -Leaf $relFile
    $localArchive = Join-Path $CacheDir $archiveName
    $markerFile = Join-Path $Prefix (".extracted_" + ($pkgName -replace '[/\\]', '_') + "_" + $build.version)

    $needDownload = $true
    if (Test-Path $localArchive) {
        if ($expectedSha) {
            $actualSha = Get-Sha256Hex $localArchive
            if ($actualSha -eq $expectedSha.ToLowerInvariant()) {
                $needDownload = $false
            }
        } else {
            $needDownload = $false
        }
    }

    if ($needDownload) {
        $url = "$CraftBaseUrl/$relFile"
        Write-Host "Downloading $pkgName ($($build.version))..."
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $localArchive
        if ($expectedSha) {
            $actualSha = Get-Sha256Hex $localArchive
            if ($actualSha -ne $expectedSha.ToLowerInvariant()) {
                Remove-Item -Force $localArchive
                throw "SHA-256 mismatch for $pkgName (expected $expectedSha, got $actualSha)"
            }
        }
    }

    if (-not (Test-Path $markerFile)) {
        Write-Host "Extracting $pkgName ($($build.version))..."
        & $sevenZip x -y "-o$Prefix" $localArchive | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "7z extraction failed for $localArchive ($LASTEXITCODE)"
        }
        Set-Content -Path $markerFile -Value $build.version -Encoding ascii
    }
}

# Write a relocatable qt.conf inside Prefix\bin so qmake, moc, windeployqt, and Qt libraries
# resolve paths relative to $Prefix instead of Craft's original buildPrefix.
$binDir = Join-Path $Prefix 'bin'
$qtConfPath = Join-Path $binDir 'qt.conf'
$relPrefix = $Prefix -replace '\\', '/'
@"
[Paths]
Prefix = ..
ArchData = .
Data = .
Documentation = doc
Headers = include/qt6
Libraries = lib
LibraryExecutables = bin
Binaries = bin
Plugins = plugins
QmlImports = qml
Translations = translations
"@ | Set-Content -Encoding ascii $qtConfPath

# Also check if headers live under include/qt6 or include directly
if (-not (Test-Path (Join-Path $Prefix 'include\qt6\QtCore'))) {
    (Get-Content $qtConfPath) -replace 'Headers = include/qt6', 'Headers = include' | Set-Content -Encoding ascii $qtConfPath
}

# Craft places QtWebEngine resource packs in bin/, while windeployqt expects them under resources/.
$craftResources = Join-Path $Prefix 'resources'
New-Item -ItemType Directory -Force -Path $craftResources | Out-Null
foreach ($pat in @('icudtl.dat', 'qtwebengine*.pak', 'v8_context_snapshot*.bin', 'snapshot_blob*.bin')) {
    Get-ChildItem -Path $binDir -Filter $pat -ErrorAction SilentlyContinue | ForEach-Object {
        $dst = Join-Path $craftResources $_.Name
        if (-not (Test-Path $dst)) {
            Copy-Item -Force $_.FullName $dst
        }
    }
}

Write-Host "KDE Craft Qt6 + KF6 SDK ready at: $Prefix"
& (Join-Path $binDir 'qmake.exe') -query QT_VERSION
& (Join-Path $binDir 'qmake.exe') -query QT_INSTALL_HEADERS
& (Join-Path $binDir 'qmake.exe') -query QT_INSTALL_QML
