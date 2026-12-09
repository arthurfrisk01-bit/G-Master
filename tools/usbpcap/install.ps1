# Install USBPcap and try to attach the filter driver without rebooting.
# Must run elevated.
$ErrorActionPreference = 'Continue'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$log = Join-Path $here 'install.log'
Start-Transcript -Path $log -Force | Out-Null

$setup = Join-Path $here 'USBPcapSetup-1.5.4.0.exe'
if (-not (Test-Path $setup)) { throw "installer not found: $setup" }

Write-Host '== installing USBPcap =='
$p = Start-Process -FilePath $setup -ArgumentList '/S' -Wait -PassThru
Write-Host "installer exit code: $($p.ExitCode)"

$exe = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
if (Test-Path $exe) { Write-Host "USBPcapCMD: $exe" } else { Write-Host 'USBPcapCMD missing' }
Get-Service -Name 'USBPcap*' -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "service $($_.Name) => $($_.Status)" }

Write-Host ''
Write-Host '== reloading USB host controllers (no-reboot attempt) =='
$ctrls = Get-PnpDevice -Class USB -Status OK | Where-Object { $_.FriendlyName -match 'Host Controller|xHCI' }
foreach ($c in $ctrls) {
    Write-Host "  $($c.FriendlyName)"
    try {
        Disable-PnpDevice -InstanceId $c.InstanceId -Confirm:$false -ErrorAction Stop
        Start-Sleep -Milliseconds 900
        Enable-PnpDevice -InstanceId $c.InstanceId -Confirm:$false -ErrorAction Stop
        Start-Sleep -Milliseconds 900
    } catch {
        Write-Host "    failed: $($_.Exception.Message)"
    }
}

Write-Host '== done (reboot may still be required) =='
Stop-Transcript | Out-Null
