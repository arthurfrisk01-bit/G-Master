#Requires -RunAsAdministrator
# Windows PowerShell 5.1. Keep this process separate from user plugins.
param([string]$Archive)
$ErrorActionPreference = 'Stop'
if (!(Get-Service PawnIO -ErrorAction SilentlyContinue)) { throw 'Install signed PawnIO first.' }
$dir = Join-Path $env:ProgramFiles 'G-Master-CPU-0.9.6'
$zip = Join-Path $dir 'lhm.zip'
$hash = '086D9F1B5A99E643EDC2CFAAAC16051685B551E4C5AC0B32A57C58C0E529C001'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
if ($Archive) { Copy-Item -LiteralPath $Archive -Destination $zip -Force }
if (!(Test-Path $zip) -or (Get-FileHash $zip).Hash -ne $hash) {
    Invoke-WebRequest -UseBasicParsing -Uri 'https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/download/v0.9.6/LibreHardwareMonitor-net472.zip' -OutFile $zip
}
if ((Get-FileHash $zip).Hash -ne $hash) { throw 'Invalid LibreHardwareMonitor archive.' }
$map = [IO.MemoryMappedFiles.MemoryMappedFile]::CreateNew('Local\GMasterCpuV1', 16)
try {
    Expand-Archive -LiteralPath $zip -DestinationPath $dir -Force
    [void][Reflection.Assembly]::LoadFrom("$dir\LibreHardwareMonitorLib.dll")
    $computer = New-Object LibreHardwareMonitor.Hardware.Computer
    $computer.IsCpuEnabled = $true
    $computer.Open()
    $view = $map.CreateViewAccessor()
    Write-Host 'G-Master CPU sensor active. Press Ctrl+C to stop.'
    while ($true) {
        $value = 0
        foreach ($hardware in $computer.Hardware) {
            $hardware.Update()
            foreach ($sensor in $hardware.Sensors) {
                if ($sensor.SensorType -eq 'Temperature' -and $sensor.Name -match 'Package|Tctl|Tdie' -and
                    $sensor.Value -gt $value -and $sensor.Value -le 150) { $value = $sensor.Value }
            }
        }
        $view.Write(0,[double]$value)
        $view.Write(8,[DateTime]::UtcNow.Ticks)
        Start-Sleep -Seconds 2
    }
} finally {
    if ($view) { $view.Dispose() }
    if ($computer) { $computer.Close() }
    $map.Dispose()
}
