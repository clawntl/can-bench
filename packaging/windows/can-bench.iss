; Inno Setup script for the CAN Bench Windows installer.
; Built by CI (build.yml):  ISCC /DAppVersion=0.2.0 /DSourceDir=<folder with can-bench.exe> /DOutputDir=<dist> can-bench.iss
; Installs per user by default (no admin rights needed), so in-app updates can run without UAC;
; the setup offers "install for all users" as well.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\app\target\release"
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif

[Setup]
AppId={{8D3C2B9E-6A41-4F0D-9C7E-CA4B3E5C2B10}
AppName=CAN Bench
AppVersion={#AppVersion}
AppVerName=CAN Bench {#AppVersion}
AppPublisher=clawntl
AppPublisherURL=https://github.com/clawntl/can-bench
AppSupportURL=https://github.com/clawntl/can-bench/issues
AppUpdatesURL=https://github.com/clawntl/can-bench/releases
DefaultDirName={autopf}\CAN Bench
DefaultGroupName=CAN Bench
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#OutputDir}
OutputBaseFilename=can-bench-{#AppVersion}-windows-x64-setup
UninstallDisplayIcon={app}\can-bench.exe
SetupIconFile=can-bench.ico
UninstallDisplayName=CAN Bench
; force: a silent update must not stop to ask about files in use
CloseApplications=force
RestartApplications=no
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
LicenseFile=..\..\LICENSE
VersionInfoVersion={#AppVersion}
VersionInfoProductName=CAN Bench

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\can-bench.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\..\profiles\*"; DestDir: "{app}\profiles"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\CAN Bench"; Filename: "{app}\can-bench.exe"
Name: "{autodesktop}\CAN Bench"; Filename: "{app}\can-bench.exe"; Tasks: desktopicon

[Code]
// CAN Bench starts this installer to update itself and quits straight away. Wait until it is
// really gone (it holds the mutex below while running), so can-bench.exe is not in use when it
// is replaced; a silent install that finds it in use gives up, and nothing starts again.
function InitializeSetup(): Boolean;
var
  Waited: Integer;
begin
  Waited := 0;
  while CheckForMutexes('CanBench.Running') and (Waited < 20000) do
  begin
    Sleep(250);
    Waited := Waited + 250;
  end;
  Result := True;
end;

[Run]
; no "skipifsilent": after an in-app update (silent setup) CAN Bench starts again by itself
Filename: "{app}\can-bench.exe"; Description: "{cm:LaunchProgram,CAN Bench}"; Flags: nowait postinstall
