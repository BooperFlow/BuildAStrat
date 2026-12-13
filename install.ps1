# Установка BuildAStrat для Windows: скачивает и запускает установщик.
# Запуск:  irm https://raw.githubusercontent.com/BooperFlow/BuildAStrat/main/install.ps1 | iex
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$url = 'https://github.com/BooperFlow/BuildAStrat/releases/latest/download/BuildAStrat-Setup-x86_64.exe'
$setup = Join-Path $env:TEMP 'BuildAStrat-Setup.exe'
Write-Host 'Загрузка установщика BuildAStrat...'
Invoke-WebRequest $url -OutFile $setup
Start-Process -FilePath $setup -ArgumentList '/S' -Wait
Remove-Item $setup -ErrorAction SilentlyContinue
Write-Host "Готово: игра в $env:LOCALAPPDATA\Programs\BuildAStrat (сохранения — в папке saves рядом)"
