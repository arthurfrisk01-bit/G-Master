# Capture with device descriptors injected, so addresses can be mapped to VID/PID.
$ErrorActionPreference = 'Continue'
$d = Split-Path -Parent $MyInvocation.MyCommand.Path
$cmd = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
$out = Join-Path $d 'ident.pcap'
Remove-Item $out -ErrorAction SilentlyContinue
$p = Start-Process -FilePath $cmd -ArgumentList @('-A','--inject-descriptors','-d','\\.\USBPcap1','-o',$out) -PassThru -WindowStyle Hidden
Start-Sleep -Seconds 10
try { $p.Kill() } catch {}
Write-Host "pcap bytes: $(if (Test-Path $out) { (Get-Item $out).Length } else { 0 })"
