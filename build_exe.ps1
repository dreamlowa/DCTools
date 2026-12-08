param(
    [string]$PfxPath = "",
    [string]$FeedbackTokenFile = "",
    [string]$FeedbackUserIdFile = "",
    [switch]$BuildInstaller
)

$ErrorActionPreference = "Stop"

$ProjectDirectory = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location -LiteralPath $ProjectDirectory

# --- Встроенный токен бота MAX --------------------------------------------
# Файл копируется в корень проекта как feedback_token.txt (он в .gitignore),
# DCTools.spec забирает его в сборку — пользователю ничего настраивать не нужно.
if ($FeedbackTokenFile) {
    if (-not (Test-Path -LiteralPath $FeedbackTokenFile)) {
        throw "Файл с токеном не найден: $FeedbackTokenFile"
    }
    $tokenDest = Join-Path $ProjectDirectory "feedback_token.txt"
    $tokenSrc = (Resolve-Path -LiteralPath $FeedbackTokenFile).Path
    if ($tokenSrc -ne $tokenDest) {
        Copy-Item -LiteralPath $tokenSrc -Destination $tokenDest -Force
    }
    Write-Host "Токен бота MAX будет встроен в сборку."
}

if ($FeedbackUserIdFile) {
    if (-not (Test-Path -LiteralPath $FeedbackUserIdFile)) {
        throw "Файл с ID получателя не найден: $FeedbackUserIdFile"
    }
    $idDest = Join-Path $ProjectDirectory "feedback_user_id.txt"
    $idSrc = (Resolve-Path -LiteralPath $FeedbackUserIdFile).Path
    if ($idSrc -ne $idDest) {
        Copy-Item -LiteralPath $idSrc -Destination $idDest -Force
    }
    Write-Host "ID получателя MAX будет встроен в сборку."
}

function Get-BasePythonCommand {
    $candidates = @(
        "C:\Python313\python.exe",
        "C:\Python312\python.exe",
        "C:\Python311\python.exe",
        "C:\Python310\python.exe"
    )
    foreach ($c in $candidates) {
        if (Test-Path -LiteralPath $c) { return ,@("&", $c) }
    }
    $py = Get-Command py.exe -ErrorAction SilentlyContinue
    if ($py) { return ,@("&", "py", "-3") }
    $python = Get-Command python.exe -ErrorAction SilentlyContinue
    if ($python) { return ,@("&", $python.Source) }
    throw "Не найден Python. Установите Python 3.10+ или укажите путь в build_exe.ps1."
}

# --- Подпись кода (Authenticode) -------------------------------------------
# Пароль PFX берётся из переменной окружения DC_TOOLS_PFX_PASSWORD.
# Если её нет — читаем пароль из signing\pfx_password.dpapi: это hex-строка
# DPAPI-блоба (создаётся tools\make_signing_cert.ps1); расшифровывается через
# CryptUnprotectData. Не спрашиваем интерактивно в headless-сборках.

function Read-PfxPassword {
    $plain = $env:DC_TOOLS_PFX_PASSWORD
    if ($plain) { return $plain }
    $dpapiFile = Join-Path $ProjectDirectory "signing\pfx_password.dpapi"
    if (-not (Test-Path -LiteralPath $dpapiFile)) {
        throw "Нет пароля PFX: задайте DC_TOOLS_PFX_PASSWORD или создайте signing\pfx_password.dpapi"
    }
    $raw = [IO.File]::ReadAllText($dpapiFile).Trim()
    $blob = [Convert]::FromHexString($raw)
    Add-Type -AssemblyName System.Security
    try {
        $pwd = [Security.Cryptography.ProtectedData]::Unprotect(
            $blob, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
    } catch {
        # Чаще всего «Недопустимые данные» = блоб создан на другой машине/под
        # другим пользователем, либо файл повреждён. Пересоздать его просто.
        throw ("Не удалось расшифровать signing\pfx_password.dpapi: {0}`n" +
               "Пересоздайте файл: .\tools\make_signing_cert.ps1 (или задайте " +
               "переменную DC_TOOLS_PFX_PASSWORD).") -f $_.Exception.Message
    }
    # Пароль в DPAPI-файле пишется как UTF-16LE (Unicode). Простая попытка
    # UTF-8 даёт строку с \x00 между символами — она не подходит к PFX и
    # подпись падает с «Сетевой пароль указан неверно». Детектируем нули и
    # декодируем как Unicode.
    $utf8 = [Text.Encoding]::UTF8.GetString($pwd)
    if ($utf8.Contains([char]0)) {
        return [Text.Encoding]::Unicode.GetString($pwd)
    }
    return $utf8
}

function Get-SigningCertificate {
    param([string]$Path)

    $plain = Read-PfxPassword

    # PowerShell 7 / .NET: X509Certificate неизменяем ("is immutable on this
    # platform"), поэтому загружаем PFX через конструктор X509Certificate2.
    $flags = [System.Security.Cryptography.X509Certificates.X509KeyStorageFlags]::Exportable
    $resolved = (Resolve-Path -LiteralPath $Path).Path
    return [System.Security.Cryptography.X509Certificates.X509Certificate2]::new(
        $resolved, $plain, $flags)
}

function Invoke-CodeSign {
    param([string]$FilePath, $Certificate)

    $sig = Set-AuthenticodeSignature -FilePath $FilePath -Certificate $Certificate `
        -HashAlgorithm SHA256 -TimestampServer "http://timestamp.digicert.com"
    if (-not $sig.TimeStamperCertificate) {
        Write-Host "  метка времени не поставлена ($($sig.StatusMessage)) — подписываю без неё"
        $sig = Set-AuthenticodeSignature -FilePath $FilePath -Certificate $Certificate `
            -HashAlgorithm SHA256
    }
    if (-not $sig.SignerCertificate) {
        throw "Не удалось подписать $FilePath : $($sig.StatusMessage)"
    }
    Write-Host "Подписано: $FilePath"
    Write-Host "  издатель: $($sig.SignerCertificate.Subject)"
}

function Find-Iscc {
    $candidates = @(
        (Join-Path $env:LOCALAPPDATA "Programs\Inno\ISCC.exe"),
        (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
        (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
        (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe")
    )
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) { return $candidate }
    }
    $iscc = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($iscc) { return $iscc.Source }
    throw "Не найден ISCC.exe (Inno Setup 6). Установите Inno Setup или соберите установщик вручную."
}

$Python = Join-Path $ProjectDirectory ".venv-build\Scripts\python.exe"
if (-not (Test-Path -LiteralPath $Python)) {
    $Base = Get-BasePythonCommand
    & $Base[1..($Base.Count - 1)] -m venv ".venv-build"
    if (-not (Test-Path -LiteralPath $Python)) {
        throw "Не удалось создать .venv-build"
    }
}

& $Python -m pip install --upgrade pip
& $Python -m pip install -r "requirements-build.txt"

# Python 3.14 хранит библиотеки tcl/tk как zip-архивы; для сборки нужна
# распакованная папка tcltk/ (кладутся в spec как _tcl_data/_tk_data).
# Если её нет — создаём автоматически из установленных архивов Python.
if (-not (Test-Path -LiteralPath "tcltk")) {
    Write-Host "Распаковываю tcl/tk в tcltk/ ..."
    # Ищем zip-архивы tcl/tk в папках базовых Python (venv сам их не содержит).
    $basePy = Get-BasePythonCommand
    $baseExe = & $basePy[1..($basePy.Count-1)] -c "import sys; print(sys.executable)" 2>$null
    $searchDirs = @("$PSScriptRoot\.venv-build") + @()
    if ($baseExe) {
        $searchDirs += (Split-Path $baseExe -Parent)
        $searchDirs += (Join-Path (Split-Path $baseExe -Parent) "tcl")
    }
    $searchDirsStr = $searchDirs -join ";"
    & $Python -c "import glob, zipfile, pathlib, sys
import os
paths = r'$searchDirsStr'.split(';')
target = pathlib.Path('tcltk'); target.mkdir(exist_ok=True)
found = False
for d in paths:
    if not os.path.isdir(d): continue
    for z in sorted(glob.glob(os.path.join(d, 'libtcl*.zip')) + glob.glob(os.path.join(d, 'libtk*.zip'))):
        try:
            with zipfile.ZipFile(z) as zf: zf.extractall(target); found = True
        except Exception as e:
            print('  skip', z, e)
if not found:
    raise SystemExit('Не найдены zip tcl/tk среди: ' + paths)
print('tcltk распакован из:', paths)
"
    if (-not (Test-Path -LiteralPath "tcltk\tcl_library")) {
        throw "Не удалось распаковать tcl/tk. Проверьте установку Python 3.14."
    }
}

# Сначала собираем вспомогательный процесс обновления
& $Python -m PyInstaller `
    --noconfirm `
    --clean `
    --onefile `
    --windowed `
    --noupx `
    --name "updater_helper" `
    "updater_helper.py"

# Затем основной EXE — собираем ЧЕРЕЗ SPEC (DCTools.spec), где корректно
# включены данные tcl/tk (Python 3.14 хранит их как zip; их нужно распаковать
# в папку tcltk/ и добавить как данные). CLI-сборка --add-data tkinter не
# находит физическую папку tcl, что даёт ошибку "_tcl_data not found".
& $Python -m PyInstaller `
    --noconfirm `
    --clean `
    "DCTools.spec"

Write-Host ""
Write-Host "EXE created: $ProjectDirectory\dist\DCTools.exe"

# Проверяем, что собранный EXE действительно несёт версию из version.py:
# иначе легко залить в релиз старый/чужой бинарник.
$expected = (Select-String -Path "$ProjectDirectory\version.py" -Pattern 'APP_VERSION\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$actual = & $Python "$ProjectDirectory\tools\exe_version.py" "$ProjectDirectory\dist\DCTools.exe"
if ($LASTEXITCODE -ne 0) {
    throw "Не удалось прочитать версию собранного EXE"
}
$actual = ([string]($actual | Select-Object -First 1)).Trim()
if ($actual -ne $expected) {
    throw "Версия EXE ($actual) не совпадает с version.py ($expected). Пересоберите с --clean."
}
Write-Host "Version check OK: $actual"

# Смоук-тест обновления (норма AGENTS.md): helper реально заменяет EXE и
# запускает его. Без зелёного смоук-теста релиз не публикуется — делаем его
# частью сборки, чтобы нельзя было «забыть прогнать».
Write-Host ""
Write-Host "Прогоняю смоук-тест обновления..."
& $Python "$ProjectDirectory\tools\update_smoke_test.py"
if ($LASTEXITCODE -ne 0) {
    throw "Смоук-тест обновления завершился с кодом $LASTEXITCODE — релиз запрещён."
}
Write-Host "Смоук-тест обновления PASS"

$signingCert = $null
if ($PfxPath) {
    if (-not (Test-Path -LiteralPath $PfxPath)) {
        throw "PFX не найден: $PfxPath"
    }
    $signingCert = Get-SigningCertificate -Path $PfxPath
    # Подписываем ОСНОВНОЙ EXE и helper самообновления одним сертификатом:
    # неподписанный updater_helper.exe может блокироваться политиками
    # приложений (AppLocker/WDAC) и ломать доставку обновлений.
    Invoke-CodeSign -FilePath (Join-Path $ProjectDirectory "dist\DCTools.exe") -Certificate $signingCert
    $helperPath = Join-Path $ProjectDirectory "dist\updater_helper.exe"
    if (Test-Path -LiteralPath $helperPath) {
        Invoke-CodeSign -FilePath $helperPath -Certificate $signingCert
        Write-Host "Подписано: $helperPath"
    }
    Write-Host ""
    Write-Host "Самоподписанный сертификат действует только на ПК, где он установлен:"
    Write-Host "  GPO -> Trusted Root Certification Authorities и Trusted Publishers."
} else {
    Write-Host ""
    Write-Host "Подпись пропущена (сборка без сертификата)."
    Write-Host "Для внутреннего развёртывания: .\tools\make_signing_cert.ps1,"
    Write-Host "затем .\build_exe.ps1 -PfxPath signing\dctools-codesign.pfx -BuildInstaller"
}

if ($BuildInstaller) {
    $iscc = Find-Iscc
    Write-Host ""
    Write-Host "Собираю установщик..."
    & $iscc (Join-Path $ProjectDirectory "installer.iss")
    if ($LASTEXITCODE -ne 0) {
        throw "ISCC завершился с кодом $LASTEXITCODE"
    }
    $setupPath = Join-Path $ProjectDirectory "output\dctools_setup.exe"
    if (-not (Test-Path -LiteralPath $setupPath)) {
        throw "Установщик не найден: $setupPath"
    }
    if ($signingCert) {
        Invoke-CodeSign -FilePath $setupPath -Certificate $signingCert
    }
    Write-Host "Установщик: $setupPath"
}
