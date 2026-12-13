# Установка BuildAStrat для Windows: в %LOCALAPPDATA%\Programs\BuildAStrat + ярлыки.
# Запуск:  irm https://raw.githubusercontent.com/BooperFlow/BuildAStrat/main/install.ps1 | iex
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\BuildAStrat'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$base = 'https://github.com/BooperFlow/BuildAStrat/releases/latest/download'
Write-Host 'Загрузка BuildAStrat...'
Invoke-WebRequest "$base/buildastrat-windows-x86_64.exe" -OutFile (Join-Path $dir 'BuildAStrat.exe')
Invoke-WebRequest "$base/buildastrat-server-windows-x86_64.exe" -OutFile (Join-Path $dir 'buildastrat-server.exe')
$shell = New-Object -ComObject WScript.Shell
foreach ($folder in @([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop'))) {
    $lnk = $shell.CreateShortcut((Join-Path $folder 'BuildAStrat.lnk'))
    $lnk.TargetPath = Join-Path $dir 'BuildAStrat.exe'
    $lnk.WorkingDirectory = $dir
    $lnk.Save()
}
Write-Host "Готово: $dir\BuildAStrat.exe (ярлыки в меню Пуск и на рабочем столе)"
