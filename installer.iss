; Скрипт установки для Inno Setup
; Компиляция: ISCC.exe installer.iss

#define AppName "DC Tools"
#define AppVersion "1.91.00"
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

{ Возвращает установленную версию DC Tools из реестра Uninstall-записи.
  Пустая строка — программа не установлена (или запись не создана). }
function GetInstalledVersion(): String;
var
  S: String;
begin
  Result := '';
  // AppId в реестре хранится с суффиксом "_is1" в HKCU\...\Uninstall.
  if RegQueryStringValue(HKCU,
     'Software\Microsoft\Windows\CurrentVersion\Uninstall\{9F4E2C1A-5B31-4C8E-9A2D-7F3B2C0A6D11}_is1',
     'DisplayVersion', S) then
    Result := S;
end;

{ Разбирает строку версии вида "1.9.68" на три числа. }
procedure ParseVersion(const S: String; var A, B, C: Integer);
var
  Tmp: String;
  P: Integer;
begin
  A := 0; B := 0; C := 0;
  Tmp := S;
  P := Pos('.', Tmp);
  if P > 0 then
  begin
    A := StrToIntDef(Copy(Tmp, 1, P - 1), 0);
    Delete(Tmp, 1, P);
    P := Pos('.', Tmp);
    if P > 0 then
    begin
      B := StrToIntDef(Copy(Tmp, 1, P - 1), 0);
      Delete(Tmp, 1, P);
      C := StrToIntDef(Tmp, 0);
    end
    else
      B := StrToIntDef(Tmp, 0);
  end
  else
    A := StrToIntDef(Tmp, 0);
end;

{ Сравнивает версии. Возвращает -1, 0 или 1 как Int64-сравнение. }
function CompareVersions(const A, B: String): Integer;
var
  A1, A2, A3, B1, B2, B3: Integer;
begin
  ParseVersion(A, A1, A2, A3);
  ParseVersion(B, B1, B2, B3);
  if A1 < B1 then Result := -1
  else if A1 > B1 then Result := 1
  else if A2 < B2 then Result := -1
  else if A2 > B2 then Result := 1
  else if A3 < B3 then Result := -1
  else if A3 > B3 then Result := 1
  else Result := 0;
end;

{ Проверяет, установлена ли программа, и сравнивает версии ещё до показа мастера:
  - не установлена      -> обычная установка;
  - установлена старая  -> предложить обновить;
  - установлена свежая  -> сообщить и завершить установку. }
function InitializeSetup(): Boolean;
var
  InstalledVer: String;
  SetupVer: String;
  Cmp: Integer;
begin
  Result := True;
  SetupVer := '{#AppVersion}';
  InstalledVer := GetInstalledVersion();

  // не установлена — просто продолжаем установку
  if InstalledVer = '' then
    Exit;

  Cmp := CompareVersions(InstalledVer, SetupVer);

  if Cmp >= 0 then
  begin
    // установлена актуальная или более новая версия
    MsgBox('У вас уже установлена актуальная версия DC Tools ' + InstalledVer + '.'#13#10#13#10 +
           'Установка будет завершена.'#13#10 +
           'Если нужно переустановить программу — сначала удалите её через ' +
           '«Параметры → Приложения», затем запустите этот установщик.',
           mbInformation, MB_OK);
    Result := False;
    Exit;
  end;

  // установлена старая версия — предлагаем обновить (в тихом режиме обновляем молча)
  if WizardSilent then
    Exit;
  if MsgBox('Установлена более старая версия DC Tools ' + InstalledVer + '.'#13#10#13#10 +
            'Обновить программу до версии ' + SetupVer + '?', mbConfirmation,
            MB_YESNO) <> IDYES then
    Result := False;
end;

{ Мягко закрывает DCTools.exe, давая приложению сохранить конфиг, и
  гарантирует, что процесс завершён (файл EXE больше не занят). }
procedure SafeCloseDCTools();
var
  ResultCode: Integer;
  i: Integer;
begin
  // 1) мягкое закрытие: taskkill без /F посылает WM_CLOSE, Tk-приложение
  //    обрабатывает его через WM_DELETE_WINDOW (_on_close) и УСПЕВАЕТ
  //    сохранить конфиг (DCTools_config.json). Не ждём завершения —
  //    иначе можно зависнуть, если окно занято модальным диалогом.
  Exec('taskkill.exe', '/IM DCTools.exe /T', '', SW_HIDE,
       ewNoWait, ResultCode);
  // 2) даём приложению до 6 секунд: сохранить конфиг и выйти самостоятельно.
  //    Проверяем завершение по коду возврата taskkill (128 = процесс не найден).
  for i := 0 to 11 do
  begin
    Sleep(500);
    Exec('taskkill.exe', '/IM DCTools.exe /T', '', SW_HIDE,
         ewWaitUntilTerminated, ResultCode);
    if ResultCode = 128 then
      Exit;
  end;
  // 3) если процесс всё ещё жив — принудительно завершаем и держим цикл,
  //    пока процесс реально не исчезнет (файл перестанет быть занятым).
  //    Один /F может не успеть освободить файл, поэтому повторяем до 8 раз.
  for i := 0 to 7 do
  begin
    Exec('taskkill.exe', '/IM DCTools.exe /T /F', '', SW_HIDE,
         ewWaitUntilTerminated, ResultCode);
    Sleep(500);
    Exec('taskkill.exe', '/IM DCTools.exe /T', '', SW_HIDE,
         ewWaitUntilTerminated, ResultCode);
    if ResultCode = 128 then
      Exit;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  NeedsRestart := False;
  SafeCloseDCTools();
end;

{ Обновляет все существующие ярлыки DC Tools (рабочий стол — обычный или
  OneDrive, меню «Пуск»): переуказывает на свежий EXE и обновляет иконку. }
procedure RefreshShortcuts();
var
  ExePath: String;
  IconPath: String;
  LnkPath: String;
  Dirs: array of String;
  i: Integer;
  UserDesktop: String;
  PublicDesktop: String;
  StartMenu: String;
begin
  ExePath := ExpandConstant('{app}\{#AppExe}');
  if not FileExists(ExePath) then
    Exit;
  // иконка ярлыка — отдельный мультиразмерный ICO (чёткий на любом размере),
  // а не растровая иконка из EXE
  IconPath := ExpandConstant('{app}\centrdelfin.ico');
  if not FileExists(IconPath) then
    IconPath := ExePath;

  UserDesktop := ExpandConstant('{userdesktop}');
  PublicDesktop := ExpandConstant('{commondesktop}');
  StartMenu := ExpandConstant('{userprograms}\{#AppName}');

  SetArrayLength(Dirs, 5);
  Dirs[0] := UserDesktop;
  Dirs[1] := PublicDesktop;
  // OneDrive-варианты рабочего стола
  Dirs[2] := GetEnv('USERPROFILE') + '\OneDrive\Desktop';
  Dirs[3] := GetEnv('USERPROFILE') + '\OneDrive\Рабочий стол';
  Dirs[4] := GetEnv('USERPROFILE') + '\Desktop';

  for i := 0 to GetArrayLength(Dirs) - 1 do
  begin
    LnkPath := Dirs[i] + '\{#AppName}.lnk';
    if FileExists(LnkPath) then
    begin
      DeleteFile(LnkPath);
      CreateShellLink(LnkPath, '{#AppName}', ExePath, '', '', IconPath, 0, SW_SHOWNORMAL);
    end;
  end;

  // папка в меню «Пуск»
  LnkPath := StartMenu + '\{#AppName}.lnk';
  if FileExists(LnkPath) then
  begin
    DeleteFile(LnkPath);
    CreateShellLink(LnkPath, '{#AppName}', ExePath, '', '', IconPath, 0, SW_SHOWNORMAL);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    RefreshShortcuts();
end;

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





