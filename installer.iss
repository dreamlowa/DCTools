; Скрипт установки для Inno Setup
; Компиляция: ISCC.exe installer.iss

#define AppName "DC Tools"
#define  AppVersion "1.9.66"
#define AppExe "DCTools.exe"

[Setup]
AppId={{9F4E2C1A-5B31-4C8E-9A2D-7F3B2C0A6D11}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=ООО Дельфин центр
AppPublisherURL=
AppVerName={#AppName} {#AppVersion}
DefaultDirName={localappdata}\Programs\DC Tools
DisableProgramGroupPage=yes
DefaultGroupName=DC Tools
OutputDir=output
OutputBaseFilename=dctools_setup
SetupIconFile=centrdelfin.ico
UninstallDisplayIcon={app}\{#AppExe}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
WizardSizePercent=110,120
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
DisableWelcomePage=no
ArchitecturesInstallIn64BitMode=x64compatible
; Без прав администратора
MinVersion=10.0
; НЕ давать Inno самому закрывать приложение: на Tk-программе он зависает на
; «Закрытие приложений...». Вместо этого [Code] PrepareToInstall детерминированно
; завершает запущенный DCTools.exe (сначала мягко, потом принудительно).
CloseApplications=no
RestartApplications=no

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
  i: Integer;
begin
  Result := '';
  NeedsRestart := False;
  // 1) мягкое закрытие DCTools.exe: приложение успевает сохранить конфиг
  Exec('taskkill.exe', '/IM DCTools.exe /T', '', SW_HIDE,
       ewWaitUntilTerminated, ResultCode);
  // 2) гарантированное завершение: ждём до 4 секунд, при необходимости
  //    принудительно (иначе EXE занят и установка не идёт)
  for i := 0 to 3 do
  begin
    Exec('taskkill.exe', '/IM DCTools.exe /T /F', '', SW_HIDE,
         ewNoWait, ResultCode);
    Sleep(1000);
  end;
end;

[Tasks]
Name: "desktopicon"; Description: "Создать ярлык на рабочем столе"; GroupDescription: "Дополнительно:"; Flags: checkedonce

[Files]
Source: "dist\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\updater_helper.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "zint.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "Читать.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "centrdelfin.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "logo.png"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\centrdelfin.ico"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\centrdelfin.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "Запустить {#AppName}"; Flags: nowait postinstall skipifsilent




