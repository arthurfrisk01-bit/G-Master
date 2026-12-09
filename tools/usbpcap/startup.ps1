# 抓官方应用启动瞬间的 USB 流量（需要管理员）。
# 先启动 USBPcap，再拉起 DeepCool.exe，采一段后把应用和抓包都停掉。
# 用法: powershell -File startup.ps1 [-Seconds 20] [-App C:\DeepCool\DeepCool.exe]
param(
    [int]$Seconds = 20,
    [string]$App = 'C:\DeepCool\DeepCool.exe'
)

$ErrorActionPreference = 'Continue'
$d = Split-Path -Parent $MyInvocation.MyCommand.Path
$log = Join-Path $d 'startup.log'
Start-Transcript -Path $log -Force | Out-Null

$cmd = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
if (-not (Test-Path $cmd)) { Write-Host 'USBPcapCMD missing'; Stop-Transcript; exit 1 }

# 确保没有旧实例（否则单实例机制会让新进程直接退出）
Get-Process -Name DeepCool -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 800

$procs = @()
for ($i = 1; $i -le 2; $i++) {
    $out = Join-Path $d ("startup{0}.pcap" -f $i)
    Remove-Item $out -ErrorAction SilentlyContinue
    $p = Start-Process -FilePath $cmd -ArgumentList @('-A', '--inject-descriptors', '-d', "\\.\USBPcap$i", '-o', $out) -PassThru -WindowStyle Hidden
    Start-Sleep -Milliseconds 250
    if ($p.HasExited) {
        Write-Host ("USBPcap{0}: unavailable (exit {1})" -f $i, $p.ExitCode)
    } else {
        $procs += , @($i, $p)
        Write-Host ("USBPcap{0}: capturing" -f $i)
    }
}
if ($procs.Count -eq 0) { Write-Host 'NO CAPTURE DEVICE'; Stop-Transcript; exit 1 }

Write-Host "== launching app after capture is up =="
Remove-Item Env:ELECTRON_RUN_AS_NODE -ErrorAction SilentlyContinue
Remove-Item Env:NODE_OPTIONS -ErrorAction SilentlyContinue
$appProc = Start-Process -FilePath $App -PassThru
Write-Host ("app pid={0}" -f $appProc.Id)

Start-Sleep -Seconds $Seconds

foreach ($t in $procs) { try { if (-not $t[1].HasExited) { $t[1].Kill() } } catch {} }
Start-Sleep -Milliseconds 500
Get-Process -Name DeepCool -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500

Write-Host '== sizes =='
for ($i = 1; $i -le 2; $i++) {
    $f = Join-Path $d ("startup{0}.pcap" -f $i)
    if (Test-Path $f) { Write-Host ("startup{0}.pcap  {1} bytes" -f $i, (Get-Item $f).Length) }
}
Stop-Transcript | Out-Null
