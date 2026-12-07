[CmdletBinding()]
param(
    [string]$BinaryPath
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $BinaryPath) {
    $BinaryPath = Join-Path $repoRoot 'target\release\EgoistSwitcher.exe'
}
$BinaryPath = [IO.Path]::GetFullPath($BinaryPath)
if (-not (Test-Path -LiteralPath $BinaryPath)) {
    throw "Не найден бинарник: $BinaryPath. Сначала выполните 'cargo build --release --workspace'."
}

# Мягко останавливаем старый LangSwitcher, чтобы два хука клавиатуры не конфликтовали за Pause/Break.
Get-Process -Name LangSwitcher -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue

$installDir = [IO.Path]::GetFullPath((Join-Path $env:LOCALAPPDATA 'Programs\EgoistSwitcher'))
$installedExe = Join-Path $installDir 'EgoistSwitcher.exe'

$running = @(Get-Process -Name EgoistSwitcher -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $installedExe })
if ($running.Count -gt 0) {
    $quit = Start-Process -FilePath $installedExe -ArgumentList '--quit' -WindowStyle Hidden -PassThru
    $null = $quit.WaitForExit(6000)
    foreach ($p in $running) {
        if (-not $p.HasExited -and -not $p.WaitForExit(3000)) {
            $p.Kill()
            $null = $p.WaitForExit(5000)
        }
    }
    Start-Sleep -Milliseconds 250
}

New-Item -ItemType Directory -Path $installDir -Force | Out-Null
Copy-Item -LiteralPath $BinaryPath -Destination $installedExe -Force

$licenseSrc = Join-Path $repoRoot 'LICENSE'
if (Test-Path -LiteralPath $licenseSrc) {
    Copy-Item -LiteralPath $licenseSrc -Destination (Join-Path $installDir 'LICENSE.txt') -Force
}
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'Uninstall.ps1') -Destination (Join-Path $installDir 'Uninstall.ps1') -Force

# Автозапуск Egoist Switcher и отключение конкурирующего автозапуска старого Lang Switcher
$runPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if (-not (Test-Path -LiteralPath $runPath)) {
    New-Item -Path $runPath -Force | Out-Null
}
Set-ItemProperty -LiteralPath $runPath -Name 'EgoistSwitcher' -Value ('"' + $installedExe + '"')
Remove-ItemProperty -LiteralPath $runPath -Name 'LangSwitcher' -ErrorAction SilentlyContinue
Remove-ItemProperty -LiteralPath $runPath -Name 'Lang Switcher' -ErrorAction SilentlyContinue

$approvedPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
if (Test-Path -LiteralPath $approvedPath) {
    Remove-ItemProperty -LiteralPath $approvedPath -Name 'EgoistSwitcher' -ErrorAction SilentlyContinue
}

# Регистрация в Параметрах Windows -> Приложения
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\EgoistSwitcher'
if (-not (Test-Path -LiteralPath $uninstallKey)) {
    New-Item -Path $uninstallKey -Force | Out-Null
}
Set-ItemProperty -LiteralPath $uninstallKey -Name 'DisplayName' -Value 'Egoist Switcher'
Set-ItemProperty -LiteralPath $uninstallKey -Name 'DisplayVersion' -Value '1.4.0'
Set-ItemProperty -LiteralPath $uninstallKey -Name 'Publisher' -Value 'Egoist AI'
Set-ItemProperty -LiteralPath $uninstallKey -Name 'InstallLocation' -Value $installDir
Set-ItemProperty -LiteralPath $uninstallKey -Name 'DisplayIcon' -Value $installedExe
Set-ItemProperty -LiteralPath $uninstallKey -Name 'NoModify' -Value 1 -Type DWord
Set-ItemProperty -LiteralPath $uninstallKey -Name 'NoRepair' -Value 1 -Type DWord
Set-ItemProperty -LiteralPath $uninstallKey -Name 'UninstallString' -Value ("powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"" + (Join-Path $installDir 'Uninstall.ps1') + "`"")

# Ярлык в меню Пуск
$startMenuDir = Join-Path ([Environment]::GetFolderPath('Programs')) 'Egoist Switcher'
New-Item -ItemType Directory -Path $startMenuDir -Force | Out-Null
$wsh = New-Object -ComObject WScript.Shell
$shortcut = $wsh.CreateShortcut((Join-Path $startMenuDir 'Egoist Switcher.lnk'))
$shortcut.TargetPath = $installedExe
$shortcut.WorkingDirectory = $installDir
$shortcut.Description = 'Умный автопереключатель раскладки'
$shortcut.Save()

Write-Host "Установлено в $installDir"
