; Установщик Rust-версии DCTools (отдельно от Python-версии).
; Сначала соберите приложение: pwsh -File .\rust\pack.ps1
; Компиляция: ISCC.exe installer-rust.iss

#define AppName "DC Tools Rust"
#define AppVersion "3.0.27"
#define AppExe "DCTools-rust.exe"

[Setup]
AppId={{B7C4E2D1-8A45-4F0B-B6E3-2D5A9C7E1F42}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=ООО Дельфин центр
AppPublisherURL=
AppVerName={#AppName} {#AppVersion}
DefaultDirName={localappdata}\Programs\DC Tools Rust
DisableProgramGroupPage=yes
DefaultGroupName=DC Tools Rust
OutputDir=output
OutputBaseFilename=dctools-rust_setup
SetupIconFile=icons\dc-tools-3.ico
UninstallDisplayIcon={app}\dc-tools-3.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
WizardSizePercent=110,120
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
DisableWelcomePage=no
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "Создать ярлык на рабочем столе"; GroupDescription: "Дополнительно:"

[Files]
; pack.ps1 кладёт сюда exe, pdfium.dll, zint.exe, dctools-jasper.jar
; и шаблоны jasperreports\*.jrxml.
Source: "output\rust-dctools\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "icons\dc-tools-3.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\dc-tools-3.ico"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\dc-tools-3.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "Запустить {#AppName}"; Flags: nowait postinstall
