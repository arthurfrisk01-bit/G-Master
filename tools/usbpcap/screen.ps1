# Capture on USBPcap2 (the controller hosting the cooler) with descriptors.
$ErrorActionPreference = 'Continue'
$d = Split-Path -Parent $MyInvocation.MyCommand.Path
$cmd = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
$out = Join-Path $d 'screen.pcap'
Remove-Item $out -ErrorAction SilentlyContinue
$p = Start-Process -FilePath $cmd -ArgumentList @('-A','--inject-descriptors','-d','\\.\USBPcap2','-o',$out) -PassThru -WindowStyle Hidden
Start-Sleep -Seconds 15
try { $p.Kill() } catch {}
Write-Host "pcap bytes: $(if (Test-Path $out) { (Get-Item $out).Length } else { 0 })"
