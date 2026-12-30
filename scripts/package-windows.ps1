# Builds TenebraeMail for Windows 11 and packages it: a folder that runs as it is
# (target\dist\tenebraemail), a portable zip of it, and an installer if Inno Setup is installed.
#
# Run from a Visual Studio developer shell ("x64 Native Tools" or "Developer PowerShell for VS",
# for the compiler and the C++ runtime), with Qt's bin folder given or on PATH:
#     pwsh scripts/package-windows.ps1 -QtBin C:\Qt\6.8.3\msvc2022_64\bin
# Options: -SkipBuild (package what's in target\release), -NoInstaller, -Iscc <path to ISCC.exe>.

param(
    [string] $QtBin = "",
    [switch] $SkipBuild,
    [switch] $NoInstaller,
    [string] $Iscc = ""
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not $QtBin) { $QtBin = Split-Path -Parent (Get-Command qmake.exe -ErrorAction Stop).Source }
$env:QMAKE = Join-Path $QtBin 'qmake.exe'
$env:PATH = "$QtBin;$env:PATH"
if (-not $env:VCToolsRedistDir) { throw 'Run this from a Visual Studio developer shell (VCToolsRedistDir is not set).' }

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
"TenebraeMail $version"

if (-not $SkipBuild) {
    cargo build --release --locked --bin tenebraemail
    if ($LASTEXITCODE) { throw "cargo build failed ($LASTEXITCODE)" }
}

# The application folder.
$dist = Join-Path $root 'target\dist\tenebraemail'
Remove-Item -Recurse -Force $dist -ErrorAction Ignore
New-Item -ItemType Directory -Force $dist | Out-Null
Copy-Item target\release\tenebraemail.exe $dist

# Qt's libraries, plugins, and QML modules imported by crates/tenebraemail-ui/qml.
# The C++ runtime is copied below, so skip the redistributable's installer.
& (Join-Path $QtBin 'windeployqt.exe') --release --qmldir crates\tenebraemail-ui\qml `
    --no-translations --no-opengl-sw --no-system-d3d-compiler --no-system-dxc-compiler `
    --no-compiler-runtime (Join-Path $dist 'tenebraemail.exe')
if ($LASTEXITCODE) { throw "windeployqt failed ($LASTEXITCODE)" }

# Copy the MSVC C++ runtime next to the executable so no separate VC++ Redistributable is needed.
$crt = Get-ChildItem (Join-Path $env:VCToolsRedistDir 'x64') -Directory -Filter 'Microsoft.VC*.CRT' | Select-Object -First 1
if (-not $crt) { throw "C++ runtime not found in $env:VCToolsRedistDir" }
Copy-Item (Join-Path $crt.FullName '*.dll') $dist

# Icon (for shortcuts & notifications) and license notices.
if (Test-Path 'data\tenebraemail.ico') {
    Copy-Item 'data\tenebraemail.ico' $dist
}
Copy-Item 'crates\tenebraemail-ui\icons\tenebraemail.svg' $dist
$licenses = Join-Path $dist 'licenses'
New-Item -ItemType Directory -Force $licenses | Out-Null
Copy-Item LICENSE (Join-Path $dist 'LICENSE.txt')
if (Test-Path 'THIRD-PARTY-NOTICES.md') {
    Copy-Item 'THIRD-PARTY-NOTICES.md' $licenses
}
@"
Qt $((& $env:QMAKE -query QT_VERSION)) (https://www.qt.io) is used under the GNU Lesser General Public
License version 3 (LGPL-3.0). Qt's source code is available from
https://download.qt.io/official_releases/qt/. The Qt libraries in this folder (Qt6*.dll and
the plugins) are unmodified and can be replaced with other builds of the same Qt version.

The Microsoft Visual C++ runtime libraries (msvcp140*.dll, vcruntime140*.dll, concrt140.dll)
are redistributed under the Visual Studio license terms for redistributable code.
"@ | Set-Content -Encoding utf8 (Join-Path $licenses 'Qt-and-runtime.txt')

# Portable zip.
$out = Join-Path $root 'target\dist'
$zip = Join-Path $out "tenebraemail-$version-windows-x64.zip"
Remove-Item -Force $zip -ErrorAction Ignore
Compress-Archive -Path $dist -DestinationPath $zip
"wrote $zip"

# Installer (optional, via Inno Setup 6 or 7).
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
        & $Iscc /Q "/DAppVersion=$version" "/DDistDir=$dist" "/O$out" packaging\windows\tenebraemail.iss
        if ($LASTEXITCODE) { throw "ISCC failed ($LASTEXITCODE)" }
        "wrote $(Join-Path $out "tenebraemail-$version-windows-x64-setup.exe")"
    }
}
