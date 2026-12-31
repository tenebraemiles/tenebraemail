; Inno Setup script for the Windows 11 installer. Built by scripts/package-windows.ps1, which
; passes the version and the folder with the deployed application:
;     ISCC /DAppVersion=0.4.1 /DDistDir=..\..\target\dist\tenebraemail /O<output> tenebraemail.iss
; Installs for the current user or for everyone (the installer asks), adds a Start menu entry,
; and registers the AppUserModelId so Windows notifications show the app's name and icon.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef DistDir
  #define DistDir "..\..\target\dist\tenebraemail"
#endif
#define AppId "TenebraeMail.TenebraeMail"

[Setup]
AppId={{8C4E2B19-5A7F-4D3E-B910-7F3E2A6C4B8D}
AppName=TenebraeMail
AppVersion={#AppVersion}
AppPublisher=TenebraeMail Contributors
AppPublisherURL=https://github.com/tenebraemiles/tenebraemail
DefaultDirName={autopf}\TenebraeMail
DefaultGroupName=TenebraeMail
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
LicenseFile=..\..\LICENSE
SetupIconFile=..\..\data\tenebraemail.ico
UninstallDisplayIcon={app}\tenebraemail.exe
OutputBaseFilename=tenebraemail-{#AppVersion}-windows11-x64-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#DistDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\TenebraeMail"; Filename: "{app}\tenebraemail.exe"; AppUserModelID: "{#AppId}"
Name: "{autodesktop}\TenebraeMail"; Filename: "{app}\tenebraemail.exe"; AppUserModelID: "{#AppId}"; Tasks: desktopicon

[Registry]
; Windows toast notifications look up the app's name and icon under its AppUserModelId.
Root: HKA; Subkey: "Software\Classes\AppUserModelId\{#AppId}"; ValueType: string; ValueName: "DisplayName"; ValueData: "TenebraeMail"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\AppUserModelId\{#AppId}"; ValueType: string; ValueName: "IconUri"; ValueData: "{app}\tenebraemail.ico"

[Run]
Filename: "{app}\tenebraemail.exe"; Description: "{cm:LaunchProgram,TenebraeMail}"; Flags: nowait postinstall skipifsilent
