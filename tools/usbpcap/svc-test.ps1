# Stop the DeepCool helper service, capture 12s, then restart it.
$ErrorActionPreference = 'Continue'
$d = Split-Path -Parent $MyInvocation.MyCommand.Path
$svc = Get-Service | Where-Object { $_.Name -match 'Deep' -or $_.DisplayName -match 'Deep' }
$svc | ForEach-Object { Write-Host "found: $($_.Name) [$($_.DisplayName)] $($_.Status)" }

foreach ($s in $svc) {
    try {
        if ($s.Status -eq 'Running') { Stop-Service -Name $s.Name -Force -ErrorAction Stop; Write-Host "stopped $($s.Name)" }
    } catch { Write-Host "stop failed $($s.Name): $($_.Exception.Message)" }
}
Start-Sleep -Seconds 2

$cmd = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
$out = Join-Path $d 'svc-off.pcap'
Remove-Item $out -ErrorAction SilentlyContinue
$p = Start-Process -FilePath $cmd -ArgumentList @('-A','-d','\\.\USBPcap1','-o',$out) -PassThru -WindowStyle Hidden
Start-Sleep -Seconds 12
try { $p.Kill() } catch {}
Start-Sleep -Seconds 1

foreach ($s in $svc) {
    try { Start-Service -Name $s.Name -ErrorAction Stop; Write-Host "restarted $($s.Name)" } catch { Write-Host "restart failed: $($_.Exception.Message)" }
}
Write-Host "pcap: $(if (Test-Path $out) { (Get-Item $out).Length } else { 'none' })"
