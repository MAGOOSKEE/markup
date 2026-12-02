; Inno Setup script for the Windows installer.
; Build it with scripts/package-windows.sh, which passes the version and the build folder.

#ifndef AppVersion
  #error AppVersion must be defined, for example /DAppVersion=0.1.0
#endif
#ifndef NumericVersion
  #define NumericVersion AppVersion
#endif
#ifndef BuildDir
  #define BuildDir "..\..\target\release"
#endif

[Setup]
AppId={{6F0E4C52-8A1B-4D2E-9C57-3B7A1E5D9F24}
AppName=Markup
AppVersion={#AppVersion}
AppVerName=Markup {#AppVersion}
AppPublisher=MAGOOSKEE
AppPublisherURL=https://github.com/MAGOOSKEE/markup
AppSupportURL=https://github.com/MAGOOSKEE/markup
AppUpdatesURL=https://github.com/MAGOOSKEE/markup/releases
VersionInfoVersion={#NumericVersion}
DefaultDirName={autopf}\Markup
DefaultGroupName=Markup
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\markup.exe
SetupIconFile=Markup.ico
LicenseFile=..\..\LICENSE.md
OutputDir=..\..\dist
OutputBaseFilename=Markup-{#NumericVersion}-windows-x86_64-setup
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "fileassoc"; Description: "Offer Markup when opening Markdown files (.md)"; Flags: unchecked

[Files]
Source: "{#BuildDir}\markup.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BuildDir}\markup-mcp.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Markup"; Filename: "{app}\markup.exe"
Name: "{autodesktop}\Markup"; Filename: "{app}\markup.exe"; Tasks: desktopicon

[Registry]
; Adds Markup to the Open with list for .md files without taking over the default.
Root: HKA; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "Markup.md"; ValueData: ""; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKA; Subkey: "Software\Classes\Markup.md"; ValueType: string; ValueName: ""; ValueData: "Markdown document"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKA; Subkey: "Software\Classes\Markup.md\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\markup.exe,0"; Tasks: fileassoc
Root: HKA; Subkey: "Software\Classes\Markup.md\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\markup.exe"" ""%1"""; Tasks: fileassoc

[Run]
Filename: "{app}\markup.exe"; Description: "Start Markup"; Flags: nowait postinstall skipifsilent
; An update started from inside Markup passes /RELAUNCH=1 to open the new version afterwards.
Filename: "{app}\markup.exe"; Flags: nowait; Check: StartAgain

[Code]
function StartAgain: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;
