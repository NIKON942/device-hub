# Встановлює останній реліз із GitHub поверх уже встановленої програми, без вікон і запитань.
# Запуск із кореня: ./scripts/install.ps1, з -Again - поставити ту саму версію ще раз.
# Запущену програму інсталятор закриє сам і відкриє знову. Налаштування лишаються, їхня копія - в
# target/install. Не запускати, поки програма пише в пристрій.
param([switch]$Again)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Device Hub'
$old = Get-ItemProperty $key -ErrorAction SilentlyContinue
if (-not $old) { throw 'Device Hub is not installed: run the installer once by hand.' }

$release = Invoke-RestMethod 'https://api.github.com/repos/NIKON942/device-hub/releases/latest' -Headers @{ 'User-Agent' = 'device-hub' }
$version = $release.tag_name.TrimStart('v')
if (-not $Again -and [version]$old.DisplayVersion -ge [version]$version) { "Already $($old.DisplayVersion)"; return }

$folder = Join-Path $PSScriptRoot '../target/install'
New-Item -ItemType Directory -Force $folder | Out-Null
$folder = (Resolve-Path $folder).Path
$name = "DeviceHub-$version-setup.exe"
foreach ($file in $name, 'SHA256SUMS.txt') {
    $from = "https://github.com/NIKON942/device-hub/releases/download/v$version/$file"
    Invoke-WebRequest $from -OutFile "$folder\$file" -UseBasicParsing
}
$line = Get-Content "$folder\SHA256SUMS.txt" | Where-Object { $_.EndsWith("  $name") }
$sum = (Get-FileHash "$folder\$name" -Algorithm SHA256).Hash
if (-not $line -or $line.Split(' ')[0] -ne $sum) { throw 'The sum does not match, nothing was installed.' }

$settings = "$env:APPDATA\DeviceHub"
if (Test-Path $settings) {
    $copy = "$folder\settings-$($old.DisplayVersion)"
    if (Test-Path $copy) { Remove-Item $copy -Recurse }
    Copy-Item $settings $copy -Recurse
}
# /S - без вікон, /UPDATE - не чіпати ярликів і налаштувань, /R - запустити знову.
$done = Start-Process "$folder\$name" '/S /UPDATE /R /ARGS --hidden' -PassThru
# Не -Wait: він чекав би й на запущену інсталятором програму. Без Handle код виходу буде порожній.
$null = $done.Handle
if (-not $done.WaitForExit(120000)) { throw 'The installer is still running after two minutes.' }
if ($done.ExitCode -ne 0) { throw "The installer failed: $($done.ExitCode)" }
Start-Sleep 3
$now = Get-ItemProperty $key
$file = $now.InstallLocation.Trim('"') + '\device-hub.exe'
"Installed $($old.DisplayVersion) -> $($now.DisplayVersion), file $((Get-Item $file).VersionInfo.ProductVersion)"
"Running: $(@(Get-Process device-hub -ErrorAction SilentlyContinue | Where-Object Path -eq $file).Count)"
"Settings files: $(@(Get-ChildItem $settings).Count)"
