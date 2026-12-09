$cmd = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
$p = Start-Process -FilePath $cmd -ArgumentList @('-A','-d','\\.\USBPcap1','-o','D:\TeaCross\Documents\G-Master\tools\usbpcap\idle1.pcap') -PassThru -WindowStyle Hidden
Start-Sleep -Seconds 12
try { $p.Kill() } catch {}
