# Diagnose USBPcap availability after install (no reboot).
$ErrorActionPreference = 'Continue'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
Start-Transcript -Path (Join-Path $here 'diag.log') -Force | Out-Null

$cmd = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
Write-Host "exists: $(Test-Path $cmd)"
Get-Service -Name 'USBPcap*' -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "service $($_.Name) => $($_.Status)" }

for ($i = 1; $i -le 4; $i++) {
    $dev = "\\.\USBPcap$i"
    $out = Join-Path $here ("diag{0}.pcap" -f $i)
    Remove-Item $out -ErrorAction SilentlyContinue
    $err = Join-Path $here ("diag{0}.err.txt" -f $i)
    Write-Host "--- trying $dev"
    $p = Start-Process -FilePath $cmd -ArgumentList @('-d', $dev, '-o', $out) -PassThru -WindowStyle Hidden -RedirectStandardError $err -RedirectStandardOutput (Join-Path $here ("diag{0}.out.txt" -f $i))
    Start-Sleep -Seconds 3
    if ($p.HasExited) {
        Write-Host "    exited early, code=$($p.ExitCode)"
    } else {
        try { $p.Kill(); $p.WaitForExit(2000) | Out-Null } catch {}
        Write-Host "    ran 3s, killed"
    }
    if (Test-Path $out) {
        Write-Host ("    pcap size = {0} bytes" -f (Get-Item $out).Length)
    } else {
        Write-Host '    no pcap produced'
    }
    Get-Content $err -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "    stderr: $_" }
}

Write-Host '== diag done =='
Stop-Transcript | Out-Null
