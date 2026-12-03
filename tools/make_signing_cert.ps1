<#
.SYNOPSIS
    Создаёт самоподписанный сертификат подписи кода для внутреннего развёртывания DC Tools.

.DESCRIPTION
    Сертификат выпускается в хранилище текущего пользователя и экспортируется:
      signing\dctools-codesign.cer — открытая часть, её ставят на ПК организации;
      signing\dctools-codesign.pfx — закрытый ключ для подписи сборок (в git не попадает).

    Подпись убирает «Неизвестный издатель» на ПК, где установлен сертификат.
    SmartScreen для файлов, скачанных из интернета, сам сертификат не обходит:
    внутри организации файлы нужно раздавать из сетевой папки (без метки
    «из интернета») или через GPO/Intune — тогда предупреждения нет.

.EXAMPLE
    .\tools\make_signing_cert.ps1
    .\build_exe.ps1 -PfxPath signing\dctools-codesign.pfx -BuildInstaller
#>
[CmdletBinding()]
param(
    [string]$Subject = "CN=ООО Дельфин центр, O=ООО Дельфин центр, C=RU",
    [string]$OutDir = "",
    [int]$Years = 5,
    [string]$FriendlyName = "DC Tools code signing",
    [System.Security.SecureString]$PfxPassword
)

$ErrorActionPreference = "Stop"

if (-not $PfxPassword -and $env:DC_TOOLS_PFX_PASSWORD) {
    $PfxPassword = ConvertTo-SecureString $env:DC_TOOLS_PFX_PASSWORD -AsPlainText -Force
}

if (-not $OutDir) {
    $OutDir = Join-Path (Split-Path -Parent $PSScriptRoot) "signing"
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$cert = New-SelfSignedCertificate `
    -Type CodeSigningCert `
    -Subject $Subject `
    -FriendlyName $FriendlyName `
    -KeyAlgorithm RSA `
    -KeyLength 3072 `
    -HashAlgorithm SHA256 `
    -KeyExportPolicy Exportable `
    -CertStoreLocation "Cert:\CurrentUser\My" `
    -NotAfter (Get-Date).AddYears($Years)

$cerPath = Join-Path $OutDir "dctools-codesign.cer"
$pfxPath = Join-Path $OutDir "dctools-codesign.pfx"

Export-Certificate -Cert $cert -FilePath $cerPath -Type CERT | Out-Null

if (-not $PfxPassword) {
    $PfxPassword = Read-Host -AsSecureString "Пароль для PFX (понадобится при сборке)"
}
Export-PfxCertificate -Cert $cert -FilePath $pfxPath -Password $PfxPassword | Out-Null

Write-Host ""
Write-Host "Сертификат создан:"
Write-Host "  Subject:    $($cert.Subject)"
Write-Host "  Отпечаток:  $($cert.Thumbprint)"
Write-Host "  Действует:  до $($cert.NotAfter.ToString('dd.MM.yyyy'))"
Write-Host "  Открытая:   $cerPath"
Write-Host "  С ключом:   $pfxPath"
Write-Host ""
Write-Host "Дальше:"
Write-Host "  1. Соберите подписанную версию:"
Write-Host "     `$env:DC_TOOLS_PFX_PASSWORD = '<пароль PFX>'"
Write-Host "     .\build_exe.ps1 -PfxPath signing\dctools-codesign.pfx -BuildInstaller"
Write-Host "  2. Раздайте dctools-codesign.cer на ПК организации:"
Write-Host "     GPO: Computer Configuration -> Policies -> Windows Settings -> Security Settings"
Write-Host "          -> Public Key Policies -> Trusted Root Certification Authorities"
Write-Host "          и Trusted Publishers (оба хранилища компьютера), затем gpupdate /force."
Write-Host "     Вручную: certutil -addstore -f Root dctools-codesign.cer"
Write-Host "              certutil -addstore -f TrustedPublisher dctools-codesign.cer"
Write-Host "  3. Храните .pfx и пароль отдельно от репозитория (signing/ уже в .gitignore)."
