#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef AppVersionNumeric
  #define AppVersionNumeric "0.1.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\src-tauri\target\release\twitch-stream-queue-pc.exe"
#endif
#ifndef OutputDirPath
  #define OutputDirPath "..\dist"
#endif
#ifndef ArchSuffix
  #define ArchSuffix ""
#endif
#ifndef ArchAllowed
  #define ArchAllowed "x64compatible"
#endif
#ifndef ArchInstall64
  #define ArchInstall64 "x64compatible"
#endif

[Setup]
AppId={{8F4C2A91-6D3B-4E7A-9B1C-5E2A7F8D3C40}
AppMutex=TwitchStreamQueuePC_SingleInstance_Mutex
AppName=Twitch Stream Queue PC
AppVersion={#AppVersion}
AppVerName=Twitch Stream Queue PC v{#AppVersion}
AppPublisher=Twitch Stream Queue PC
AppPublisherURL=https://github.com/DEADALWAYS-4545/Twitch-stream-trigger-PC
AppSupportURL=https://github.com/DEADALWAYS-4545/Twitch-stream-trigger-PC/releases
AppUpdatesURL=https://github.com/DEADALWAYS-4545/Twitch-stream-trigger-PC/releases
VersionInfoVersion={#AppVersionNumeric}
DefaultDirName={autopf}\Twitch Stream Queue PC
DefaultGroupName=Twitch Stream Queue PC
UsePreviousAppDir=yes
UsePreviousTasks=yes
CloseApplications=yes
RestartApplications=no
OutputDir={#OutputDirPath}
OutputBaseFilename=TwitchStreamQueuePC-Setup-{#AppVersion}{#ArchSuffix}
SetupIconFile=..\src-tauri\icons\icon.ico
UninstallDisplayIcon={app}\twitch-stream-queue-pc.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed={#ArchAllowed}
ArchitecturesInstallIn64BitMode={#ArchInstall64}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "twitch-stream-queue-pc.exe"; Flags: ignoreversion

[Icons]
Name: "{group}\Twitch Stream Queue PC"; Filename: "{app}\twitch-stream-queue-pc.exe"; IconFilename: "{app}\twitch-stream-queue-pc.exe"
Name: "{autodesktop}\Twitch Stream Queue PC"; Filename: "{app}\twitch-stream-queue-pc.exe"; IconFilename: "{app}\twitch-stream-queue-pc.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\twitch-stream-queue-pc.exe"; Flags: nowait runasoriginaluser; Check: IsAppUpdate
Filename: "{app}\twitch-stream-queue-pc.exe"; Description: "Launch Twitch Stream Queue PC"; Flags: nowait postinstall skipifsilent; Check: not IsAppUpdate

[Code]
var
  MaintPage: TInputOptionWizardPage;
  ExistingUninstallExe: String;

function IsAppUpdate: Boolean;
begin
  Result := Pos('/APPUPDATE=1', UpperCase(GetCmdTail)) > 0;
end;

function GetUninstallString: String;
var
  Key: String;
  Val: String;
begin
  Result := '';
  Key := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8F4C2A91-6D3B-4E7A-9B1C-5E2A7F8D3C40}_is1';
  if RegQueryStringValue(HKCU, Key, 'UninstallString', Val) then
    Result := Val
  else if RegQueryStringValue(HKLM, Key, 'UninstallString', Val) then
    Result := Val;
end;

procedure InitializeWizard;
begin
  ExistingUninstallExe := RemoveQuotes(GetUninstallString);
  if (ExistingUninstallExe <> '') and (not WizardSilent) then
  begin
    MaintPage := CreateInputOptionPage(
      wpWelcome,
      'Existing Installation Detected',
      'Choose how you would like to manage Twitch Stream Queue PC.',
      'Your saved channels, settings, and login session are stored separately and will be preserved on Update or Repair.',
      True,
      False
    );
    MaintPage.Add('Update / Reinstall (Recommended — keeps all data)');
    MaintPage.Add('Repair installation (replaces application files)');
    MaintPage.Add('Uninstall Twitch Stream Queue PC');
    MaintPage.SelectedValueIndex := 0;
  end;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  ResultCode: Integer;
begin
  Result := True;
  if Assigned(MaintPage) and (CurPageID = MaintPage.ID) and (MaintPage.SelectedValueIndex = 2) then
  begin
    if FileExists(ExistingUninstallExe) then
    begin
      Exec(ExistingUninstallExe, '', '', SW_SHOWNORMAL, ewNoWait, ResultCode);
      Abort;
    end;
  end;
end;
