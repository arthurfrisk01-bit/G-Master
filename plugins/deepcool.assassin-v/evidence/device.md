# 取证表：DeepCool ASSASSIN V VISION（H623）

> 内部记录。序列号已脱敏；抓包原始文件、固件、整机照片不入库。

| 字段 | 值 | 怎么拿的 |
|---|---|---|
| VID / PID | `3633:0033` | `Get-PnpDevice` / `deepcool-assassin-v list` |
| 型号字符串 | `ASSASSIN V VISION` | USB 字符串描述符（`DEVPKEY_Device_BusReportedDeviceDesc`） |
| 序列号 | `<redacted>`（不入库） | 描述符；完整值只留在本机 |
| 接口 | 单接口，`MI_00` 无（设备不复合），class `FF/FF/00` | `probe` |
| 端点 | `0x02` OUT bulk、`0x81` IN、`0x04` OUT、`0x83` IN，maxPacket 512 | `probe` |
| 传输类型 | Bulk（WinUSB） | `probe` + 设备管理器驱动程序 `winusb.inf` |
| 数据方向 | 主机 → 设备（显示是 sink） | 真机推流；IN 端点无流量 |
| 帧格式 | JPEG（`FF D8 … FF D9`） | 官方 addon 反汇编 + 真机 |
| 分包 | 512 B = `"trans"`(5) + seq(2) + 数据(505) | 反汇编 `send_file`（常量 `0x1F9`） |
| 校验 | `sum16`（字节累加，16 位回绕），写在 Start 包 10..12 | 反汇编 `send_start` |
| 会话命令 | `0x04` 端点 46 字节 `AA 2E 05 01 …` | 同厂 L086 抓包样本 + 真机开流成功 |
| 断开行为 | 主机断开后屏恢复设备自带画面 | 真机 |
| 驱动绑定 | 系统自带 `winusb.inf`（`USB\MS_COMP_WINUSB`），无需厂商驱动 | 设备属性 `DEVPKEY_Device_Service = WINUSB` |
| 面板尺寸 | 480×854（竖装） | 官方 media 素材尺寸 + 真机目视 |
| 安装朝向 | 图像坐标系相对面板转 180° | 真机目视（正立图上下颠倒，转 180° 后正常） |
| 固件 | 未读取（不在 v1 范围） | — |
| 官方应用 | DeepCool 1.2.17，`C:\DeepCool\resources\app.asar.unpacked\resources\H623\AssassinV.node` | 安装目录 |

## 官方 addon 的导出面

```text
sendImageData(sn, buffer)      → send_start / send_file / send_finish
sendGeneralCommand(sn, bytes)  → AA 2E | payload(42) | sum16
closeDevice(sn)
refreshDevice()
sendFanCommand(...)            → 风扇控制，v1 不做
```

crate 名 `napi_l136`（复用了 L136 的 USB 层），`rusb 0.9.4`，PDB 名 `napi_l136.pdb`。

## 与 L086（SPARTACUS）的差异

| 维度 | SPARTACUS | ASSASSIN V VISION |
|---|---|---|
| 面板 | 480×480 | 480×854（竖装，需 180° 修正） |
| 帧封装 | 512 B 三段式 | 同左（逐字段一致） |
| 命令帧 | `AA 2E cmd payload(41) sum16` | 同左 |
| 驱动形态 | `plugins/deepcool.spartacus` | `plugins/deepcool.assassin-v` |
