<#
.SYNOPSIS
  Собирает бинарную (не релизную) версию DCTools и публикует её в ветку
  rust-binary без установщика и GitHub Release.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File .\rust\publish_binary.ps1
  powershell -ExecutionPolicy Bypass -File .\rust\publish_binary.ps1 -NotesFile .\binary-notes.txt
#>
[CmdletBinding()]
param(
    [string]$BuildId = "",
    [string]$NotesFile = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (-not $BuildId) {
    $BuildId = Get-Date -Format "yyyyMMdd-HHmmss"
}
$env:DCTOOLS_BUILD_ID = $BuildId

$cargo = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
if (-not (Test-Path $cargo)) {
    $cargo = "cargo"
}

Write-Host "Сборка бинарной версии $BuildId…"
& $cargo build --manifest-path (Join-Path $root "rust\Cargo.toml") -p dctools-ui --release
if ($LASTEXITCODE -ne 0) { throw "cargo build завершился с ошибкой" }

$exe = Join-Path $root "rust\target\release\dctools-ui.exe"
if (-not (Test-Path $exe)) { throw "Не найден $exe" }

$work = Join-Path $root "output\binary-publish"
New-Item -ItemType Directory -Force -Path $work | Out-Null
Copy-Item $exe (Join-Path $work "DCTools-rust.exe") -Force

$cargoToml = Get-Content (Join-Path $root "rust\Cargo.toml") -Raw -Encoding UTF8
if ($cargoToml -notmatch '(?ms)\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') {
    throw "Не удалось определить версию из rust\Cargo.toml"
}
$version = $Matches[1]

$notes = if ($NotesFile) {
    (Get-Content $NotesFile -Raw -Encoding UTF8).Trim()
} else {
    (& git -C $root log -1 --pretty=%s).Trim()
}

$manifest = [ordered]@{
    kind = "binary"
    version = $version
    build = $BuildId
    url = "https://raw.githubusercontent.com/dreamlowa/DCTools/rust-binary/DCTools-rust.exe?v=$BuildId"
    notes = $notes
} | ConvertTo-Json -Depth 4
$utf8 = New-Object System.Text.UTF8Encoding($false)
[IO.File]::WriteAllText(
    (Join-Path $work "update-binary.json"),
    $manifest + "`n",
    $utf8
)

$binHash = (& git -C $root hash-object -w -- (Join-Path $work "DCTools-rust.exe")).Trim()
$manifestHash = (& git -C $root hash-object -w -- (Join-Path $work "update-binary.json")).Trim()
$treeInput = "100644 blob $binHash`tDCTools-rust.exe`n100644 blob $manifestHash`tupdate-binary.json`n"
$treeFile = Join-Path $work "tree.txt"
[IO.File]::WriteAllText($treeFile, $treeInput, $utf8)
$tree = (& cmd /c "git -C `"$root`" mktree < `"$treeFile`"").Trim()
if ($LASTEXITCODE -ne 0) { throw "git mktree завершился с ошибкой" }
$commit = (& git -C $root commit-tree $tree -m "binary $version.$BuildId").Trim()
if ($LASTEXITCODE -ne 0) { throw "git commit-tree завершился с ошибкой" }
& git -C $root push --force origin "${commit}:refs/heads/rust-binary"
if ($LASTEXITCODE -ne 0) { throw "git push ветки rust-binary не удался" }

Write-Host "Опубликована бинарная сборка: $version-binary.$BuildId"
Write-Host "Манифест: https://raw.githubusercontent.com/dreamlowa/DCTools/rust-binary/update-binary.json"
