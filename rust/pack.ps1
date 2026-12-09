<#
.SYNOPSIS
  Собирает Rust-приложение DCTools и раскладывает его с pdfium.dll и zint.exe.

.EXAMPLE
  pwsh -ExecutionPolicy Bypass -File .\rust\pack.ps1
#>
[CmdletBinding()]
param(
    [string]$Destination = ""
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
