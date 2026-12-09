# Capture all 4 USBPcap root hubs simultaneously with descriptors injected.
$ErrorActionPreference = 'Continue'
$d = Split-Path -Parent $MyInvocation.MyCommand.Path
$cmd = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
$procs = @()
for ($i = 1; $i -le 4; $i++) {
    $out = Join-Path $d ("all{0}.pcap" -f $i)
    Remove-Item $out -ErrorAction SilentlyContinue
    $p = Start-Process -FilePath $cmd -ArgumentList @('-A','--inject-descriptors','-d',"\\.\USBPcap$i",'-o',$out) -PassThru -WindowStyle Hidden
    Start-Sleep -Milliseconds 250
    if ($p.HasExited) { Write-Host "USBPcap$i unavailable" } else { $procs += $p; Write-Host "USBPcap$i capturing" }
}
Start-Sleep -Seconds 12
foreach ($p in $procs) { try { $p.Kill() } catch {} }
Start-Sleep -Milliseconds 800
Write-Host '== sizes =='
Get-ChildItem $d -Filter 'all*.pcap' | ForEach-Object { Write-Host ("  {0} {1} bytes" -f $_.Name, $_.Length) }
