# Capture all available USBPcap root hubs with device descriptors injected.
# Requires elevation (UAC). Writes hub1.pcap, hub2.pcap ... plus hubs.log.
param(
    [int]$Seconds = 12
)

$ErrorActionPreference = 'Continue'
$d = Split-Path -Parent $MyInvocation.MyCommand.Path
$log = Join-Path $d 'hubs.log'
Start-Transcript -Path $log -Force | Out-Null

$cmd = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
if (-not (Test-Path $cmd)) { Write-Host "USBPcapCMD missing"; Stop-Transcript; exit 1 }

$procs = @()
for ($i = 1; $i -le 4; $i++) {
    $out = Join-Path $d ("hub{0}.pcap" -f $i)
    Remove-Item $out -ErrorAction SilentlyContinue
    $p = Start-Process -FilePath $cmd -ArgumentList @('-A', '--inject-descriptors', '-d', "\\.\USBPcap$i", '-o', $out) -PassThru -WindowStyle Hidden
    Start-Sleep -Milliseconds 250
    if ($p.HasExited) {
        Write-Host ("USBPcap{0}: unavailable (exit {1})" -f $i, $p.ExitCode)
    } else {
        Write-Host ("USBPcap{0}: capturing -> {1}" -f $i, $out)
        $procs += , @($i, $p)
    }
}
if ($procs.Count -eq 0) { Write-Host 'NO USBPcap DEVICE AVAILABLE'; Stop-Transcript; exit 1 }

Start-Sleep -Seconds $Seconds

foreach ($t in $procs) { try { if (-not $t[1].HasExited) { $t[1].Kill() } } catch {} }
Start-Sleep -Milliseconds 600

Write-Host '== sizes =='
for ($i = 1; $i -le 4; $i++) {
    $f = Join-Path $d ("hub{0}.pcap" -f $i)
    if (Test-Path $f) {
        Write-Host ("hub{0}.pcap  {1} bytes" -f $i, (Get-Item $f).Length)
    }
}
Stop-Transcript | Out-Null
