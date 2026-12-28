#ifndef Stage
  #error Run packaging/windows-installer.ps1
#endif
#define Client Stage + "\Macdows.exe"
#define AppVersion GetStringFileInfo(Client, "ProductVersion")
#define FileVersion GetStringFileInfo(Client, "FileVersion")

[Setup]
AppId=dev.macdows.desktop
AppName=Macdows
AppVersion={#AppVersion}
AppPublisher=Macdows Contributors
AppPublisherURL=https://github.com/Dryzk/macdows
AppSupportURL=https://github.com/Dryzk/macdows/issues
VersionInfoVersion={#FileVersion}
VersionInfoProductVersion={#FileVersion}
DefaultDirName={autopf}\Macdows
DefaultGroupName=Macdows
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.19045
SetupIconFile=..\macdows.ico
UninstallDisplayIcon={app}\Macdows.exe
OutputDir={#Destination}
OutputBaseFilename=Macdows-{#AppVersion}-Windows-x64-Setup
SetupMutex=Global\MacdowsSetup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UsePreviousTasks=no
CloseApplications=no
RestartApplications=no
AllowCancelDuringInstall=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zh"; MessagesFile: "{#Stage}\ChineseSimplified.isl"

[CustomMessages]
en.DisplayTitle=Windows virtual display
zh.DisplayTitle=Windows 虚拟显示器
en.DisplaySubtitle=Move Windows apps to your Mac
zh.DisplaySubtitle=把 Windows 应用窗口拖到 Mac 上使用
en.Existing=ZakoVDD is already installed. Setup will leave the current driver and settings in place.
zh.Existing=已检测到 ZakoVDD。安装程序会跳过驱动安装，保留现有版本和配置。
en.Uncertain=Setup could not confirm the display status. The driver will be skipped. Check Settings › Virtual display in Macdows after installation.
zh.Uncertain=暂时无法确认驱动状态，已跳过驱动安装。完成后可以在 Macdows 的「设置 → 虚拟显示器」中重新检测。
en.Offer=ZakoVDD lets more Windows apps respond to clicks, scrolling and typing on your Mac. Keyboard, mouse and clipboard sharing work without it.
zh.Offer=使用 ZakoVDD 后，更多 Windows 应用能在 Mac 上正常响应点击、滚动和键盘输入。只共享键鼠和剪贴板可以跳过此项。
en.InstallVdd=Install ZakoVDD 0.18.4 (optional)
zh.InstallVdd=安装 ZakoVDD 0.18.4（可选）
en.Trust=This third-party driver uses a test certificate. Windows may ask you to trust it in this computer's Trusted Root store. Trust extends to other code signed with this certificate. You can cancel the wizard and still use Macdows.%n%nUninstalling Macdows leaves the driver and certificate in place.
zh.Trust=该第三方驱动使用测试证书。Windows 可能会请你将其加入本机的受信任根证书列表，信任范围包括使用该证书签名的其他代码。取消证书导入仍可使用 Macdows。%n%n卸载 Macdows 时会保留驱动和证书。
en.NoDriver=Macdows was installed. The virtual display setup was canceled. You can run Setup again to add it later.
zh.NoDriver=Macdows 已安装。虚拟显示器安装已取消，之后可以重新运行安装包添加。
en.Failed=Macdows was installed. ZakoVDD setup could not finish. Check Settings › Virtual display in Macdows or use the driver guide on GitHub.
zh.Failed=Macdows 已安装。ZakoVDD 未能完成安装，请在「设置 → 虚拟显示器」中检查状态，或查看 GitHub 上的驱动安装指南。
en.Reboot=Restart Windows when convenient to finish setting up the virtual display.
zh.Reboot=请在方便时重启 Windows，完成虚拟显示器安装。
en.Launch=Open Macdows
zh.Launch=打开 Macdows

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Stage}\DriverSetup.exe"; Flags: dontcopy
Source: "{#Stage}\ZakoVDD.inf"; Flags: dontcopy
Source: "{#Stage}\zakovdd.cat"; Flags: dontcopy
Source: "{#Stage}\ZakoVDD.dll"; Flags: dontcopy
Source: "{#Stage}\ZakoVDD.cer"; Flags: dontcopy
Source: "{#Client}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"
Source: "{#Stage}\THIRD-PARTY.txt"; DestDir: "{app}"
Source: "{#Stage}\ZakoVDD-LICENSE.txt"; DestDir: "{app}"

[Icons]
Name: "{autoprograms}\Macdows"; Filename: "{app}\Macdows.exe"
Name: "{autodesktop}\Macdows"; Filename: "{app}\Macdows.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Macdows.exe"; Description: "{cm:Launch}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[Code]
const
  Present = 0;
  Missing = 1;
  Unknown = 2;
  Declined = 4;
  Restart = 6;
  Installed = 7;
var
  DisplayPage: TInputOptionWizardPage;
  OfferDriver: Boolean;

function Helper(const Argument: String): Integer;
var
  Code: Integer;
begin
  Result := Unknown;
  if Exec(ExpandConstant('{tmp}\DriverSetup.exe'), Argument, ExpandConstant('{tmp}'),
          SW_SHOWNORMAL, ewWaitUntilTerminated, Code) then
    Result := Code;
end;

procedure InitializeWizard;
var
  State: Integer;
  Info: String;
begin
  OfferDriver := False;
  if WizardSilent then exit;
  State := Unknown;
  try
    ExtractTemporaryFile('DriverSetup.exe');
    State := Helper('--probe');
  except
    Log('Display probe unavailable.');
  end;
  OfferDriver := State = Missing;
  if State = Present then
    Info := CustomMessage('Existing')
  else if OfferDriver then
    Info := CustomMessage('Offer') + #13#10#13#10 + CustomMessage('Trust')
  else
    Info := CustomMessage('Uncertain');
  DisplayPage := CreateInputOptionPage(wpSelectDir, CustomMessage('DisplayTitle'),
    CustomMessage('DisplaySubtitle'), Info, False, False);
  if OfferDriver then begin
    DisplayPage.Add(CustomMessage('InstallVdd'));
    DisplayPage.Values[0] := False;
  end else
    DisplayPage.CheckListBox.Visible := False;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  State: Integer;
begin
  if CurStep <> ssPostInstall then exit;
  if WizardSilent or not OfferDriver then exit;
  if not DisplayPage.Values[0] then exit;
  try
    State := Helper('--probe');
    if State = Missing then begin
      ExtractTemporaryFile('ZakoVDD.inf');
      ExtractTemporaryFile('zakovdd.cat');
      ExtractTemporaryFile('ZakoVDD.dll');
      ExtractTemporaryFile('ZakoVDD.cer');
      State := Helper('--install');
    end;
  except
    State := Unknown;
  end;
  case State of
    Present, Installed: Log('Display component available.');
    Declined: MsgBox(CustomMessage('NoDriver'), mbInformation, MB_OK);
    Restart: MsgBox(CustomMessage('Reboot'), mbInformation, MB_OK);
  else
    MsgBox(CustomMessage('Failed'), mbInformation, MB_OK);
  end;
end;
