[CmdletBinding()]
param(
    [switch]$PurgeData
)

$ErrorActionPreference = 'SilentlyContinue'
$installDir = [IO.Path]::GetFullPath((Join-Path $env:LOCALAPPDATA 'Programs\EgoistSwitcher'))
$installedExe = Join-Path $installDir 'EgoistSwitcher.exe'

if (Test-Path -LiteralPath $installedExe) {
    $quit = Start-Process -FilePath $installedExe -ArgumentList '--quit' -WindowStyle Hidden -PassThru
    $null = $quit.WaitForExit(5000)
}
Get-Process -Name EgoistSwitcher | Where-Object { $_.Path -eq $installedExe } | ForEach-Object {
    if (-not $_.HasExited) {
        $_.Kill()
        $null = $_.WaitForExit(3000)
    }
}

Remove-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'EgoistSwitcher'
Remove-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run' -Name 'EgoistSwitcher'
Remove-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\EgoistSwitcher' -Recurse -Force
Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath('Programs')) 'Egoist Switcher') -Recurse -Force
Remove-Item -LiteralPath $installDir -Recurse -Force

if ($PurgeData) {
    Remove-Item -LiteralPath (Join-Path $env:LOCALAPPDATA 'EgoistSwitcher') -Recurse -Force
}

Write-Host "Egoist Switcher удалён"
