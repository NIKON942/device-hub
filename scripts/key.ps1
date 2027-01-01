# Один раз створює ключ підпису оновлень. Запускає лише власник, у своєму терміналі: ./scripts/key.ps1
# keys/device-hub.key - закритий ключ, keys/password.txt - його пароль, зашифрований Windows для
# цього користувача. Обидва поза git. app/update.pub - відкритий ключ, він іде в програму.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$keys = "$root\keys"
$key = "$keys\device-hub.key"
if (Test-Path $key) { throw 'The key already exists. A new one would cut off every installed copy from updates.' }
New-Item -ItemType Directory -Force $keys | Out-Null

# Лише літери й цифри: пароль іде аргументом у tauri.
$letters = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789'
$random = [Security.Cryptography.RandomNumberGenerator]::Create()
$password = ''
while ($password.Length -lt 32) {
    $byte = New-Object byte[] 1
    $random.GetBytes($byte)
    # Відкидаємо хвіст, щоб усі літери були однаково ймовірні.
    if ($byte[0] -lt 256 - 256 % $letters.Length) { $password += $letters[$byte[0] % $letters.Length] }
}
ConvertTo-SecureString $password -AsPlainText -Force | ConvertFrom-SecureString | Set-Content "$keys\password.txt"
node "$root\node_modules\@tauri-apps\cli\tauri.js" signer generate --ci -p $password -w $key | Out-Null
if ($LASTEXITCODE -ne 0 -or -not (Test-Path "$key.pub")) { throw 'The key was not created.' }
Copy-Item "$key.pub" "$root\app\update.pub"

Write-Host ''
Write-Host 'Ключ створено. Тепер збережи копію поза цим ноутбуком:' -ForegroundColor Green
Write-Host "  1. файл $key - на флешку або в інше надійне місце"
Write-Host '  2. цей пароль - у менеджер паролів, окремо від файла:'
Write-Host ''
Write-Host "     $password" -ForegroundColor Yellow
Write-Host ''
Write-Host 'Без них наступні версії доведеться ставити вручну. Нікому їх не показуй, у чат теж.'
Read-Host 'Коли збережеш, натисни Enter: пароль зникне з екрана' | Out-Null
Clear-Host
Write-Host 'Готово.'
