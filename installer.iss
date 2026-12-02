; Inno Setup script: packs dist\MeetingTranslator (from PyInstaller) into one Setup.exe.
; Built by build.bat; by hand: ISCC.exe installer.iss [/DMyAppVersion=1.2.0]

#define MyAppName "Meeting Translator"
#define MyAppExe "MeetingTranslator.exe"
#ifndef MyAppVersion
  #define MyAppVersion "1.0.0"
#endif
; VB-Audio's page for its virtual cables (VB-Cable, A+B, Hi-Fi Cable): opened when one is missing
#define CableUrl "https://vb-audio.com/Cable/"

[Setup]
; Keep this AppId across versions: it is how an update finds the installed copy.
AppId={{6F1B7C2E-4A8D-4E57-9C3B-2D5E8A1F0B94}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
DefaultDirName={autopf}\MeetingTranslator
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
; Per-user install (%LOCALAPPDATA%\Programs): no admin rights needed.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=dist
OutputBaseFilename=MeetingTranslator-Setup-{#MyAppVersion}
SetupIconFile=assets\app.ico
UninstallDisplayIcon={app}\{#MyAppExe}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Process loopback capture needs Windows 10 build 20348 / Windows 11; the rest runs on Windows 10.
MinVersion=10.0
; The app holds this mutex while running (app.py): setup and uninstall ask to close it first.
AppMutex=MeetingTranslator.SingleInstance
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "dist\MeetingTranslator\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExe}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent
; The virtual cables are VB-Audio's drivers, not ours to ship (their licence): a cable this PC does not
; have gets its download page, opened from the last page. Installing a driver needs admin rights and a
; restart, so the user does it with VB-Audio's own setup.
Filename: "{#CableUrl}"; Description: "Mở trang tải VB-Audio Virtual Cable (chiều Nói cần, máy chưa có)"; Flags: postinstall shellexec skipifsilent nowait; Check: NeedSpeakCable
Filename: "{#CableUrl}"; Description: "Mở trang tải cáp thứ hai: Hi-Fi Cable hoặc VB-Cable A+B (chỉ cần cho Nghe ""Qua cáp ảo"")"; Flags: postinstall shellexec skipifsilent nowait unchecked; Check: NeedListenCable

[Messages]
FinishedLabel=Setup has finished installing [name].%n%nCài đặt và khoá API lưu trong %APPDATA%\MeetingTranslator và Windows Credential Manager, không bị xoá khi gỡ app.

[Code]
// Which VB-Audio cables this PC has: the playback endpoints Windows lists, by their driver's name
// (PKEY_DeviceInterface_FriendlyName, as "VB-Audio Virtual Cable", "VB-Audio Hi-Fi Cable"). One that
// was uninstalled is still listed, as not present: it does not count.
const
  RenderKey = 'SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render';
  IfaceName = '{b3f8fa53-0004-438e-9003-51a46e139bfc},6';
  DEVICE_STATE_NOTPRESENT = 4;

var
  Checked, SpeakCable, ListenCable: Boolean;
  CablePage: TOutputMsgWizardPage;

function HasCable(Driver: String): Boolean;
var
  Keys: TArrayOfString;
  I: Integer;
  State: Cardinal;
  Name: String;
begin
  Result := False;
  if not RegGetSubkeyNames(HKLM64, RenderKey, Keys) then
    Exit;
  for I := 0 to GetArrayLength(Keys) - 1 do
  begin
    if not RegQueryDWordValue(HKLM64, RenderKey + '\' + Keys[I], 'DeviceState', State) then
      State := 1;
    if (State and $F) = DEVICE_STATE_NOTPRESENT then
      Continue;
    if RegQueryStringValue(HKLM64, RenderKey + '\' + Keys[I] + '\Properties', IfaceName, Name) and
       (CompareText(Name, Driver) = 0) then
    begin
      Result := True;
      Exit;
    end;
  end;
end;

procedure CheckCables;
begin
  if Checked then
    Exit;
  Checked := True;
  SpeakCable := HasCable('VB-Audio Virtual Cable');
  // "Qua cáp ảo": any other cable than the speak direction's (mt.audio.cable_key)
  ListenCable := HasCable('VB-Audio Hi-Fi Cable') or HasCable('VB-Audio Cable A') or
                 HasCable('VB-Audio Cable B');
end;

function NeedSpeakCable: Boolean;
begin
  CheckCables;
  Result := not SpeakCable;
end;

function NeedListenCable: Boolean;
begin
  CheckCables;
  Result := not ListenCable;
end;

procedure InitializeWizard;
var
  Msg: String;
begin
  CheckCables;
  if SpeakCable and ListenCable then
    Exit;
  Msg := '';
  if not SpeakCable then
    Msg := Msg + '• VB-Audio Virtual Cable: CẦN cho chiều Nói. App phát giọng dịch vào "CABLE Input", ' +
           'và trong Teams / Zoom bạn chọn micro là "CABLE Output". Chưa có thì chiều Nói không phát được vào cuộc họp.' + #13#10#13#10;
  if not ListenCable then
    Msg := Msg + '• Cáp thứ hai (VB-Audio Hi-Fi Cable, hoặc VB-Cable A+B): chỉ cần khi chiều Nghe dùng "Qua cáp ảo". ' +
           'Các cách nghe khác (âm thanh hệ thống, một ứng dụng, loa) không cần.' + #13#10#13#10;
  Msg := Msg + 'Đây là driver của VB-Audio (donationware, vb-audio.com), không đi kèm file cài này. ' +
         'Ở trang cuối có ô để mở trang tải. Tải về, giải nén, chuột phải vào VBCABLE_Setup_x64.exe → ' +
         'Run as administrator → Install Driver, rồi khởi động lại máy.' + #13#10#13#10 +
         'Meeting Translator vẫn cài và chạy bình thường khi chưa có cáp; có thể cài cáp sau.';
  CablePage := CreateOutputMsgPage(wpSelectTasks, 'Cáp âm thanh ảo',
    'Máy này chưa có cáp âm thanh ảo mà app cần.', Msg);
end;
