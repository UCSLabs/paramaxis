; The Windows installer, made with Inno Setup 6 by build.ps1 beside this.
; It installs for the one user unless they choose everyone, and opens
; .paramaxis files with Paramaxis.

#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef Root
  #define Root "..\.."
#endif

[Setup]
AppId={{66042B58-8C01-4820-AAEC-71229EB751AE}
AppName=Paramaxis
AppVersion={#Version}
AppPublisher=UCS Labs
AppPublisherURL=https://github.com/UCSLabs/paramaxis
DefaultDirName={autopf}\Paramaxis
DefaultGroupName=Paramaxis
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible arm64
ArchitecturesInstallIn64BitMode=x64compatible arm64
ChangesAssociations=yes
SetupIconFile=Paramaxis.ico
UninstallDisplayIcon={app}\paramaxis.exe
OutputDir={#Root}\target\windows
OutputBaseFilename=paramaxis-{#Version}-windows-x64
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "{#Root}\target\release\paramaxis.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\target\release\paramaxis-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "Paramaxis.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Paramaxis"; Filename: "{app}\paramaxis.exe"; IconFilename: "{app}\Paramaxis.ico"
Name: "{autodesktop}\Paramaxis"; Filename: "{app}\paramaxis.exe"; IconFilename: "{app}\Paramaxis.ico"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "An icon on the desktop"; Flags: unchecked

[Registry]
Root: HKA; Subkey: "Software\Classes\.paramaxis"; ValueType: string; ValueName: ""; ValueData: "Paramaxis.Project"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.paramaxis\OpenWithProgids"; ValueType: string; ValueName: "Paramaxis.Project"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Paramaxis.Project"; ValueType: string; ValueName: ""; ValueData: "Paramaxis project"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Paramaxis.Project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\Paramaxis.ico,0"
Root: HKA; Subkey: "Software\Classes\Paramaxis.Project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\paramaxis.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\.ifc\OpenWithProgids"; ValueType: string; ValueName: "Paramaxis.Project"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\paramaxis.exe\SupportedTypes"; ValueType: string; ValueName: ".paramaxis"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\paramaxis.exe\SupportedTypes"; ValueType: string; ValueName: ".ifc"; ValueData: ""

[Run]
Filename: "{app}\paramaxis.exe"; Description: "Open Paramaxis"; Flags: nowait postinstall skipifsilent
