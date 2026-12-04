; Скрипт установки для Inno Setup
; Компиляция: ISCC.exe installer.iss

#define AppName "DC Tools"
#define  AppVersion "1.9.67"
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
var
  UninstallSettings: Boolean;

procedure DeleteFilesByMask(const Dir, Mask: String);
var
  FindRec: TFindRec;
  Path: String;
begin
  Path := Dir + '\' + Mask;
  if FindFirst(Path, FindRec) then
  begin
    try
      repeat
        if (FindRec.Attributes and FILE_ATTRIBUTE_DIRECTORY) = 0 then
          DeleteFile(Dir + '\' + FindRec.Name);
      until not FindNext(FindRec);
    finally
      FindClose(FindRec);
    end;
  end;
end;

function InitializeUninstall(): Boolean;
var
  btn: Integer;
begin
  Result := True;
  UninstallSettings := False;
  // Спрашиваем ДО начала удаления: удалять ли сохранённые настройки
  // (конфиг, ключ шифрования, журнал, бэкапы).
  btn := MsgBox(
    'Удалить также сохранённые настройки DC Tools?'#13#10#13#10 +
    'Да — удалить вместе с программой (конфиг, ключ шифрования, журнал, бэкапы).'#13#10 +
    'Нет — оставить настройки на диске на случай повторной установки.',
    mbConfirmation, MB_YESNO);
  if btn = IDYES then
    UninstallSettings := True;
end;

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

[UninstallDelete]
; Удаляем только временные/мусорные файлы, которые не относятся к настройкам:
; старые подменённые EXE. Остальное (конфиг, ключ, журнал, бэкапы) — по
; выбору пользователя в CurUninstallStepChanged (см. выше).

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    if UninstallSettings then
    begin
      // настройки лежат В ПАПКЕ ПРОГРАММЫ (рядом с EXE): конфиг, ключ
      // шифрования, журнал, бэкапы, старые EXE
      DeleteFile(ExpandConstant('{app}\DCTools_config.json'));
      DeleteFile(ExpandConstant('{app}\DCTools_config.key'));
      DeleteFile(ExpandConstant('{app}\DCTools_log.txt'));
      DeleteFilesByMask(ExpandConstant('{app}'), 'DCTools_config.backup.*.json');
      DeleteFilesByMask(ExpandConstant('{app}'), 'PDFDataMatrixToCSV_config.backup.*.json');
      DeleteFile(ExpandConstant('{app}\DCTools.exe.old'));
      DeleteFile(ExpandConstant('{app}\DCTools.exe.bak'));
      DelTree(ExpandConstant('{app}\_backup'), True, True, False);
    end;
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




