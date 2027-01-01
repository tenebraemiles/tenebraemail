# Builds TenebraeMail for Windows 11 with native KDE Frameworks 6 (Kirigami 6, Breeze style,
# Breeze Icons, qqc2-desktop-style, KCoreAddons, KI18n, KIconThemes, KNotifications + SnoreToast,
# KStatusNotifierItem) and QtWebEngine, then packages:
#   - Standalone folder (target\dist\tenebraemail)
#   - Portable zip (target\dist\tenebraemail-<ver>-windows-x64.zip)
#   - Windows 11 Inno Setup installer (target\dist\tenebraemail-<ver>-windows11-x64-setup.exe)
#
# Run from a Visual Studio developer shell ("x64 Native Tools" or "Developer PowerShell for VS"):
#     powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1
#
# Options:
#   -CraftPrefix <dir>  Path to KDE Craft Qt6+KF6 prefix (defaults to target\craft-kf6; auto-fetched if absent)
#   -SkipBuild          Reuse target\release\tenebraemail.exe
#   -NoZip              Skip creating the portable .zip
#   -NoInstaller        Skip creating the Inno Setup installer
#   -Iscc <path>        Explicit path to ISCC.exe
#   -OutDir <dir>       Output directory for zip & installer (defaults to target\dist)
#   -Version <ver>      Override version string (defaults to Cargo.toml version)

param(
    [string] $CraftPrefix = "",
    [switch] $SkipBuild,
    [switch] $NoZip,
    [switch] $NoInstaller,
    [string] $Iscc = "",
    [string] $OutDir = "",
    [string] $Version = ""
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not $CraftPrefix) {
    if ($env:KF6_PREFIX -and (Test-Path (Join-Path $env:KF6_PREFIX 'bin\qmake.exe'))) {
        $CraftPrefix = $env:KF6_PREFIX
    } else {
        $CraftPrefix = Join-Path $root 'target\craft-kf6'
    }
}

if (-not (Test-Path (Join-Path $CraftPrefix 'bin\qmake.exe')) -or -not (Test-Path (Join-Path $CraftPrefix 'qml\org\kde\kirigami\qmldir'))) {
    Write-Host "Fetching KDE Craft Qt6 + KF6 SDK into $CraftPrefix..."
    & (Join-Path $PSScriptRoot 'fetch-windows-kf6.ps1') -Prefix $CraftPrefix
    if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) { throw "fetch-windows-kf6.ps1 failed ($LASTEXITCODE)" }
}

$qtBin = Join-Path $CraftPrefix 'bin'
$env:KF6_PREFIX = $CraftPrefix
$env:QMAKE = Join-Path $qtBin 'qmake.exe'
$env:PATH = "$qtBin;$env:PATH"

if (-not $Version) {
    $Version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
}
Write-Host "TenebraeMail $Version (Qt $((& $env:QMAKE -query QT_VERSION)) + KDE Frameworks 6 from $CraftPrefix)"

if (-not $SkipBuild) {
    cargo build --release --locked --bin tenebraemail
    if ($LASTEXITCODE) { throw "cargo build failed ($LASTEXITCODE)" }
}

# Pure .NET PE64/PE32 import table reader so we copy every required transitive DLL cleanly
# without needing dumpbin or bloating the package with unused SDK DLLs.
Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.IO;
using System.Text;

public static class PeImports {
    public static List<string> GetImportedDlls(string filePath) {
        var result = new List<string>();
        byte[] data = File.ReadAllBytes(filePath);
        if (data.Length < 0x40 || data[0] != 'M' || data[1] != 'Z') return result;
        int peOffset = BitConverter.ToInt32(data, 0x3C);
        if (peOffset < 0 || peOffset + 24 > data.Length) return result;
        if (data[peOffset] != 'P' || data[peOffset + 1] != 'E' || data[peOffset + 2] != 0 || data[peOffset + 3] != 0) return result;

        int numSections = BitConverter.ToUInt16(data, peOffset + 6);
        int optHeaderSize = BitConverter.ToUInt16(data, peOffset + 20);
        int optStart = peOffset + 24;
        if (optStart + optHeaderSize > data.Length) return result;

        ushort magic = BitConverter.ToUInt16(data, optStart);
        int dataDirOffset;
        if (magic == 0x20B) { // PE32+ (64-bit)
            dataDirOffset = optStart + 112;
        } else if (magic == 0x10B) { // PE32 (32-bit)
            dataDirOffset = optStart + 96;
        } else {
            return result;
        }

        // Import Table is DataDirectory[1]
        if (dataDirOffset + 16 > data.Length) return result;
        uint importRva = BitConverter.ToUInt32(data, dataDirOffset + 8);
        if (importRva == 0) return result;

        int sectionsStart = optStart + optHeaderSize;
        Func<uint, int> rvaToOffset = (uint rva) => {
            for (int i = 0; i < numSections; i++) {
                int s = sectionsStart + i * 40;
                if (s + 40 > data.Length) break;
                uint virtSize = BitConverter.ToUInt32(data, s + 8);
                uint virtAddr = BitConverter.ToUInt32(data, s + 12);
                uint rawSize = BitConverter.ToUInt32(data, s + 16);
                uint rawPtr = BitConverter.ToUInt32(data, s + 20);
                uint span = Math.Max(virtSize, rawSize);
                if (rva >= virtAddr && rva < virtAddr + span) {
                    int off = (int)(rawPtr + (rva - virtAddr));
                    return (off >= 0 && off < data.Length) ? off : -1;
                }
            }
            return -1;
        };

        int descOff = rvaToOffset(importRva);
        if (descOff < 0) return result;

        while (descOff + 20 <= data.Length) {
            uint nameRva = BitConverter.ToUInt32(data, descOff + 12);
            uint firstThunk = BitConverter.ToUInt32(data, descOff + 16);
            if (nameRva == 0 && firstThunk == 0) break;
            int nameOff = rvaToOffset(nameRva);
            if (nameOff >= 0) {
                int end = nameOff;
                while (end < data.Length && data[end] != 0) end++;
                if (end > nameOff) {
                    result.Add(Encoding.ASCII.GetString(data, nameOff, end - nameOff));
                }
            }
            descOff += 20;
        }
        return result;
    }
}
"@

# 1. Prepare clean application stage directory.
$out = if ($OutDir) { $OutDir } else { Join-Path $root 'target\dist' }
New-Item -ItemType Directory -Force -Path $out | Out-Null
$dist = Join-Path $out 'tenebraemail'
Remove-Item -Recurse -Force $dist -ErrorAction Ignore
New-Item -ItemType Directory -Force -Path $dist | Out-Null
Copy-Item 'target\release\tenebraemail.exe' $dist

# Ensure Craft's WebEngine resource packs exist under $CraftPrefix\resources for windeployqt.
$craftResDir = Join-Path $CraftPrefix 'resources'
New-Item -ItemType Directory -Force -Path $craftResDir | Out-Null
foreach ($resPat in @('icudtl.dat', 'qtwebengine*.pak', 'v8_context_snapshot*.bin', 'snapshot_blob*.bin')) {
    Get-ChildItem -Path $qtBin -Filter $resPat -ErrorAction SilentlyContinue | ForEach-Object {
        $dstRes = Join-Path $craftResDir $_.Name
        if (-not (Test-Path $dstRes)) {
            Copy-Item -Force $_.FullName $dstRes
        }
    }
}

# 2. Run windeployqt for Qt Quick / QML / WebEngine base modules.
& (Join-Path $qtBin 'windeployqt.exe') --release --qmldir 'crates\tenebraemail-ui\qml' `
    --plugindir (Join-Path $dist 'plugins') `
    --no-translations --no-opengl-sw --no-system-d3d-compiler --no-system-dxc-compiler `
    --no-compiler-runtime (Join-Path $dist 'tenebraemail.exe')
if ($LASTEXITCODE) { throw "windeployqt failed ($LASTEXITCODE)" }

# 3. Bundle KDE Frameworks 6 QML modules (Kirigami, org.kde.desktop, qqc2desktopstyle, etc.).
$craftQmlKde = Join-Path $CraftPrefix 'qml\org\kde'
$distQmlKde = Join-Path $dist 'qml\org\kde'
New-Item -ItemType Directory -Force -Path $distQmlKde | Out-Null
foreach ($mod in @(
    'kirigami', 'desktop', 'qqc2desktopstyle', 'config', 'coreaddons',
    'guiaddons', 'i18n', 'iconthemes', 'ki18n', 'kwindowsystem', 'notification', 'sonnet'
)) {
    $src = Join-Path $craftQmlKde $mod
    if (Test-Path $src) {
        Copy-Item -Recurse -Force $src (Join-Path $distQmlKde $mod)
    }
}

# 4. Bundle KDE plugins: Breeze widget style, Kirigami platform theme, KIconThemes engine, FrameworkIntegration.
$pluginCopies = @(
    @('plugins\styles\breeze6.dll', 'plugins\styles'),
    @('plugins\kf6\kirigami\platform\org.kde.desktop.dll', 'plugins\kf6\kirigami\platform'),
    @('plugins\kf6\FrameworkIntegrationPlugin.dll', 'plugins\kf6'),
    @('plugins\kiconthemes6\iconengines\KIconEnginePlugin.dll', 'plugins\kiconthemes6\iconengines'),
    @('plugins\iconengines\qsvgicon.dll', 'plugins\iconengines'),
    @('plugins\imageformats\qsvg.dll', 'plugins\imageformats'),
    @('plugins\imageformats\qwebp.dll', 'plugins\imageformats'),
    @('plugins\tls\qopensslbackend.dll', 'plugins\tls'),
    @('plugins\tls\qschannelbackend.dll', 'plugins\tls')
)
foreach ($pair in $pluginCopies) {
    $src = Join-Path $CraftPrefix $pair[0]
    if (Test-Path $src) {
        $dstDir = Join-Path $dist $pair[1]
        New-Item -ItemType Directory -Force -Path $dstDir | Out-Null
        Copy-Item -Force $src $dstDir
    }
}

# 5. Bundle QtWebEngine helper binary, resource packs, and locales.
foreach ($weBin in @('QtWebEngineProcess.exe', 'snoretoast.exe')) {
    $src = Join-Path $qtBin $weBin
    if (Test-Path $src) {
        Copy-Item -Force $src $dist
    }
}
$distResources = Join-Path $dist 'resources'
New-Item -ItemType Directory -Force -Path $distResources | Out-Null
foreach ($resPattern in @('icudtl.dat', 'qtwebengine*.pak', 'v8_context_snapshot*.bin', 'snapshot_blob*.bin')) {
    Get-ChildItem -Path $qtBin -Filter $resPattern -ErrorAction SilentlyContinue | ForEach-Object {
        Copy-Item -Force $_.FullName $distResources
        if ($_.Extension -eq '.bin') {
            # Chromium also probes next to QtWebEngineProcess.exe for V8 snapshots.
            Copy-Item -Force $_.FullName $dist
        }
    }
    $craftRes = Join-Path $CraftPrefix 'resources'
    if (Test-Path $craftRes) {
        Get-ChildItem -Path $craftRes -Filter $resPattern -ErrorAction SilentlyContinue | ForEach-Object {
            Copy-Item -Force $_.FullName $distResources
            if ($_.Extension -eq '.bin') {
                Copy-Item -Force $_.FullName $dist
            }
        }
    }
}
$craftLocales = Join-Path $CraftPrefix 'translations\qtwebengine_locales'
if (Test-Path $craftLocales) {
    $distLocales = Join-Path $dist 'translations\qtwebengine_locales'
    New-Item -ItemType Directory -Force -Path $distLocales | Out-Null
    Copy-Item -Recurse -Force (Join-Path $craftLocales '*') $distLocales
}

# 6. Bundle KDE Breeze color schemes and KNotifications config.
$craftSchemes = Join-Path $CraftPrefix 'bin\data\color-schemes'
if (Test-Path $craftSchemes) {
    $distSchemes = Join-Path $dist 'data\color-schemes'
    New-Item -ItemType Directory -Force -Path $distSchemes | Out-Null
    Copy-Item -Force (Join-Path $craftSchemes '*.colors') $distSchemes
}
if (Test-Path 'data\tenebraemail.notifyrc') {
    $distNotif = Join-Path $dist 'data\knotifications6'
    New-Item -ItemType Directory -Force -Path $distNotif | Out-Null
    Copy-Item -Force 'data\tenebraemail.notifyrc' $distNotif
}

# 7. Write qt.conf so the deployed app resolves plugins, QML, resources, and translations locally.
@"
[Paths]
Prefix = .
Data = .
Plugins = plugins
QmlImports = qml
Translations = translations
"@ | Set-Content -Encoding ascii (Join-Path $dist 'qt.conf')

# 8. Recursively resolve & copy all transitive DLLs from Craft's bin directory.
$visited = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
$queue = New-Object 'System.Collections.Generic.Queue[string]'

Get-ChildItem -Path $dist -Recurse -Include '*.exe', '*.dll' | ForEach-Object {
    if ($visited.Add($_.FullName)) {
        $queue.Enqueue($_.FullName)
    }
}

$copiedCount = 0
while ($queue.Count -gt 0) {
    $cur = $queue.Dequeue()
    foreach ($dllName in [PeImports]::GetImportedDlls($cur)) {
        $dstDll = Join-Path $dist $dllName
        if (Test-Path $dstDll) {
            if ($visited.Add($dstDll)) { $queue.Enqueue($dstDll) }
            continue
        }
        $srcDll = Join-Path $qtBin $dllName
        if (Test-Path $srcDll) {
            Copy-Item -Force $srcDll $dstDll
            $copiedCount++
            if ($visited.Add($dstDll)) { $queue.Enqueue($dstDll) }
        }
    }
}
Write-Host "Resolved and bundled $copiedCount transitive Qt6/KF6/Craft DLLs"

# 9. Bundle MSVC C++ runtime DLLs so users do not need a separate VC++ Redistributable.
$crt = $null
if ($env:VCToolsRedistDir) {
    $crt = Get-ChildItem (Join-Path $env:VCToolsRedistDir 'x64') -Directory -Filter 'Microsoft.VC*.CRT' -ErrorAction SilentlyContinue | Select-Object -First 1
}
if (-not $crt) {
    $crt = Get-ChildItem 'C:\Program Files\Microsoft Visual Studio\*\*\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT' -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
}
if ($crt) {
    Copy-Item -Force (Join-Path $crt.FullName '*.dll') $dist
    Write-Host "Bundled MSVC runtime DLLs from $($crt.FullName)"
} else {
    Write-Warning "MSVC C++ runtime directory not found; skipping CRT bundling."
}

# 10. Icon, README, and license notices.
if (Test-Path 'data\tenebraemail.ico') {
    Copy-Item -Force 'data\tenebraemail.ico' $dist
}
Copy-Item -Force 'crates\tenebraemail-ui\icons\tenebraemail.svg' $dist
Copy-Item -Force 'LICENSE' (Join-Path $dist 'LICENSE.txt')
Copy-Item -Force 'README.md' (Join-Path $dist 'README.md')
$licenses = Join-Path $dist 'licenses'
New-Item -ItemType Directory -Force -Path $licenses | Out-Null
if (Test-Path 'THIRD-PARTY-NOTICES.md') {
    Copy-Item -Force 'THIRD-PARTY-NOTICES.md' $licenses
}
@"
Qt $((& $env:QMAKE -query QT_VERSION)) (https://www.qt.io) is used under the GNU Lesser General Public
License version 3 (LGPL-3.0). Qt's source code is available from
https://download.qt.io/official_releases/qt/.

KDE Frameworks 6, Kirigami 6, Breeze, Breeze Icons, and SnoreToast (https://invent.kde.org) are
used under LGPL-2.0+/LGPL-2.1+/LGPL-3.0+. The bundled libraries are unmodified and can be replaced
with compatible builds.

The Microsoft Visual C++ runtime libraries (msvcp140*.dll, vcruntime140*.dll, concrt140.dll)
are redistributed under the Visual Studio license terms for redistributable code.
"@ | Set-Content -Encoding utf8 (Join-Path $licenses 'Qt-and-KDE.txt')

# 11. Portable zip (optional).
if (-not $NoZip) {
    $zip = Join-Path $out "tenebraemail-$Version-windows-x64.zip"
    Remove-Item -Force $zip -ErrorAction Ignore
    Compress-Archive -Path $dist -DestinationPath $zip
    Write-Host "wrote $zip"
}

# 12. Windows 11 Installer via Inno Setup 6 or 7 (optional).
if (-not $NoInstaller) {
    if (-not $Iscc) {
        $candidates = foreach ($innoVersion in 7, 6) {
            foreach ($dir in $env:ProgramFiles, ${env:ProgramFiles(x86)}, "$env:LOCALAPPDATA\Programs") {
                if ($dir) { Join-Path $dir "Inno Setup $innoVersion\ISCC.exe" }
            }
        }
        $candidates = @($candidates) + @((Get-Command ISCC.exe -ErrorAction Ignore).Source)
        $Iscc = $candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    }
    if (-not $Iscc) {
        Write-Warning 'Inno Setup (ISCC.exe, version 6 or 7) not found: no installer. Install it or pass -Iscc.'
    } else {
        & $Iscc /Q "/DAppVersion=$Version" "/DDistDir=$dist" "/O$out" 'packaging\windows\tenebraemail.iss'
        if ($LASTEXITCODE) { throw "ISCC failed ($LASTEXITCODE)" }
        Write-Host "wrote $(Join-Path $out "tenebraemail-$Version-windows11-x64-setup.exe")"
    }
}
