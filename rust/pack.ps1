<#
.SYNOPSIS
  Собирает Rust-приложение DCTools и раскладывает его с pdfium.dll и zint.exe.

.EXAMPLE
  pwsh -ExecutionPolicy Bypass -File .\rust\pack.ps1
#>
[CmdletBinding()]
param(
    [string]$Destination = "",
    [switch]$BuildInstaller
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (-not $Destination) {
    $Destination = Join-Path $root "output\rust-dctools"
}

$cargo = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
if (-not (Test-Path $cargo)) {
    $cargo = "cargo"
}

Write-Host "Сборка dctools-ui (release)…"
& $cargo build --manifest-path (Join-Path $root "rust\Cargo.toml") -p dctools-ui --release
if ($LASTEXITCODE -ne 0) { throw "cargo build завершился с ошибкой" }

$exe = Join-Path $root "rust\target\release\dctools-ui.exe"
if (-not (Test-Path $exe)) { throw "Не найден $exe" }

New-Item -ItemType Directory -Force -Path $Destination | Out-Null
Copy-Item $exe (Join-Path $Destination "DCTools-rust.exe") -Force

$pdfium = Join-Path $root "rust\vendor\pdfium\bin\pdfium.dll"
if (Test-Path $pdfium) {
    Copy-Item $pdfium $Destination -Force
} else {
    Write-Warning "pdfium.dll не найден — распознавание PDF работать не будет"
}

$zint = Join-Path $root "zint.exe"
if (Test-Path $zint) {
    Copy-Item $zint $Destination -Force
} else {
    Write-Warning "zint.exe не найден — генерация этикеток работать не будет"
}

Write-Host "Готово: $Destination"
Get-ChildItem $Destination | Select-Object Name, Length

if ($BuildInstaller) {
    $iscc = @(
        (Join-Path $env:LOCALAPPDATA "Programs\Inno\ISCC.exe"),
        (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
        (Join-Path ${env:ProgramFiles(x86)} "Inno\ISCC.exe"),
        (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
        (Join-Path $env:ProgramFiles "Inno\ISCC.exe"),
        (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe")
    ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    if (-not $iscc) {
        Write-Warning "ISCC.exe не найден — установите Inno Setup 6, чтобы собрать установщик"
    } else {
        Write-Host "Сборка установщика (Inno Setup)…"
        & $iscc (Join-Path $root "installer-rust.iss")
        if ($LASTEXITCODE -ne 0) { throw "ISCC завершился с ошибкой" }
        Write-Host "Установщик: $(Join-Path $root 'output\dctools-rust_setup.exe')"
    }
}
