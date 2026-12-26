; Inno Setup script. Build with: iscc /DVersion=1.0.0 packaging\windows.iss
[Setup]
AppId={{6B0C5B0E-3B7C-4E0B-9C55-2B8B2E0B7A11}
AppName=Beamy
AppVersion={#Version}
AppPublisherURL=https://github.com/samuelkolozsvari/Beamy
DefaultDirName={autopf}\Beamy
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=Beamy-{#Version}-Windows-Setup
UninstallDisplayIcon={app}\beamy.exe
WizardStyle=modern
SetupIconFile=icon.ico
VersionInfoVersion={#Version}
CloseApplications=yes

[Tasks]
Name: "desktop"; Description: "Create a desktop shortcut"

[Files]
Source: "..\target\release\beamy.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Beamy"; Filename: "{app}\beamy.exe"
Name: "{autodesktop}\Beamy"; Filename: "{app}\beamy.exe"; Tasks: desktop

[Run]
Filename: "{app}\beamy.exe"; Description: "Start Beamy"; Flags: nowait postinstall skipifsilent
