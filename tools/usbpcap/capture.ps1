# Capture USB traffic with USBPcap (requires elevation).
# Usage: powershell -File capture.ps1 [-Seconds 45] [-OutDir <dir>]
param(
    [int]$Seconds = 45,
    [string]$OutDir = ''
)

$ErrorActionPreference = 'Continue'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not $OutDir) { $OutDir = $here }
New-Item -ItemType Directory -Force $OutDir | Out-Null

$cmd = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
if (-not (Test-Path $cmd)) { throw "USBPcap not installed: $cmd" }

Write-Host '== starting capture on USBPcap1..4 =='
$procs = @()
for ($i = 1; $i -le 4; $i++) {
    $dev = "\\.\USBPcap$i"
    $out = Join-Path $OutDir ("usbcap{0}.pcap" -f $i)
    Remove-Item $out -ErrorAction SilentlyContinue
    $p = Start-Process -FilePath $cmd -ArgumentList @('-A', '-d', $dev, '-o', $out) -PassThru -WindowStyle Hidden
    Start-Sleep -Milliseconds 300
    if ($p.HasExited) {
        Write-Host ("  {0} -> unavailable (exit {1})" -f $dev, $p.ExitCode)
    } else {
        Write-Host ("  {0} -> {1}" -f $dev, $out)
        $procs += $p
    }
}

if ($procs.Count -eq 0) {
    Write-Host 'NO CAPTURE DEVICE - reboot required' -ForegroundColor Red
    Read-Host 'Press Enter to close'
    exit 1
}

Write-Host ''
Write-Host '>>> CHANGE THE LCD CONTENT IN THE APP NOW (theme / image / brightness) <<<' -ForegroundColor Yellow
for ($s = $Seconds; $s -gt 0; $s--) {
    Write-Host "`r${s}s left   " -NoNewline
    Start-Sleep -Seconds 1
}
Write-Host ''

foreach ($p in $procs) {
    try { if (-not $p.HasExited) { $p.Kill(); $p.WaitForExit(3000) | Out-Null } } catch {}
}
Start-Sleep -Milliseconds 800

Write-Host ''
Write-Host '== result =='
Get-ChildItem $OutDir -Filter 'usbcap*.pcap' | ForEach-Object {
    Write-Host ("  {0}  {1} KB" -f $_.Name, [math]::Round($_.Length / 1KB))
}
Write-Host ''
Read-Host 'Capture finished - press Enter to close'
