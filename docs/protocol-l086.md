> **这是一款产品的驱动文档，不是平台协议。** SPARTACUS（L086）是 G-Master 随发行包附带的
> 示例驱动插件（`plugins/deepcool.spartacus/`，sidecar 进程），不是平台主轴；下面的包格式、端点、分辨率和帧率只适用于这一款。新设备不许
> 照抄，平台代码也不许把它们当默认值（见 [ADR 0013](decisions/0013-l086-is-a-plugin-not-the-axis.md)）。

# SPARTACUS（L086）真实 USB 协议 — 已确认

> 结论：屏幕协议是 **L086 的 512 字节定长包**（`Start` / `trans` / `DCLdfinish`），
> 不是同厂 MYSTIQUE 的 48 字节 `AA 2E … HIDC` 帧。
> 字段已在 **289 帧真机抓包**上逐帧校验通过，并用本项目自己的驱动实机写入成功。

## 抓包方法（这次是对的）

```
USBPcap 1.5.4.0 → 安装后重启 → \\.\USBPcap1 / USBPcap2 可用
```

* USBPcap1 覆盖 AMD 控制器（`PCIROOT(0)#PCI(0102)`），屏幕、CH360、Linker 都在这个根集线器上；
* USBPcap2 覆盖另一颗控制器（鼠标、外置光驱）。

命令：

```powershell
# 管理员
& 'C:\Program Files\USBPcap\USBPcapCMD.exe' -A --inject-descriptors -d \\.\USBPcap1 -o hub1.pcap
```

2026-12-03 23:32 抓了 **12 秒**：pcap 34,384,551 字节 → 53,876 条有效记录。
其中屏幕是 `dev5`，端点为 **0x02 OUT bulk**，12 秒里写了 **52,484 个 512 字节包（26.9 MB）**，
共 **289 帧**，约 24 fps —— 当时官方应用正在播放视频。

## 启动序列与命令通道（0x04）

抓"应用启动瞬间"时（先开 USBPcap，再拉起 DeepCool.exe），在首帧之前只看到一条
**46 字节的 bulk 写，端点是 0x04**：

```
aa 2e 05 01 00 00 … 00 de 00
└magic┘ cmd payload(41)  └sum16┘
       0x05  0x01 开头
```

* 通用命令帧：`AA 2E | cmd | payload(41) | sum16`，共 **46 字节**；
* 校验和覆盖前 44 字节（这条样例的 sum16 = 0x00DE）；
* 官方应用在打开设备后、推第一帧前发一次 `cmd=0x05, payload=0x01`，之后不再重复；
* 我们把这叫作"开流命令"（`L086_CMD_START_STREAM`）。

应用启动时的完整序列（USBPcap 记录，按时间）：

```
GET_DESCRIPTOR × 7（设备/配置/字符串/接口）
SET_CONFIGURATION
0x04 OUT 46 字节   AA 2E 05 01 … DE 00     ← 开流命令
0x02 OUT 512 字节  "Start" …
0x02 OUT 512 字节  "trans" 01 …
...
```

## 帧结构

所有 USB 传输都是 **512 字节**（High-Speed bulk 的 max packet size），主机只写不读。

### Start 包（每帧第一个包）

```
偏移  长度  内容
0     5     "Start"
5     1     0x01                版本/格式字节，抓包中恒为 1
6     4     len   u32 LE        JPEG 字节数
10    2     sum16 u16 LE        全部 JPEG 字节的 16 位回绕和
12    2     count u16 LE        数据包个数 = ceil(len / 505)
14    498   0x00 填充
```

### trans 包（每帧中间的数据包）

```
偏移  长度  内容
0     5     "trans"
5     2     seq u16 LE          从 1 开始，逐包 +1（每帧都重新从 1 开始）
7     505   图像数据（最后一包补 0 到 512）
```

### finish 包（每帧最后一个包）

```
偏移  长度  内容
0     10    "DCLdfinish"
10    502   0x00 填充
```

一轮传输固定是 `1 个 Start + count 个 trans + 1 个 finish`。

## 校验结果

对 289 帧全部做了独立复算：

| 检查项 | 结果 |
|---|---|
| `sum16 == Σ bytes mod 65536` | 289/289 |
| `count == ceil(len / 505)` | 289/289 |
| `seq == 1..=count` | 289/289 |
| 最后一包按 `len` 截断后剩余字节为 0 | 289/289 |
| Start / finish 包其余字节为 0 | 289/289 |

第一帧的黄金样本（`frame-0000.jpg`，90,264 字节）：

```
len   = 90264 = 0x00016098
sum16 = 0x8414
count = 179
Start = 53 74 61 72 74 01 98 60 01 00 14 84 b3 00 00 …
        S  t  a  r  t  ^  └─ len ─┘  └sum┘ └cnt┘
```

`plugins/deepcool.spartacus/driver/src/protocol.rs` 里的 `l086_start_packet_matches_capture`
测试就是用这一组数做回归。

## 图像格式

* 官方应用送来的是 **480×480 JPEG**（SOI `FF D8`、EOI `FF D9`），单帧 79–94 KB；
* 视频播放时约 24 fps，持续写 512 字节包；
* 屏幕端似乎不需要 ACK：整段抓包里 0x81 IN 没有任何 bulk 流量。

## 显示语义：实时镜像 sink

这是本项目踩过的坑，也是最重要的一条：

* 屏幕把 0x02 上的数据当作**实时画面流**。主机持续推帧时，屏幕显示推来的画面；
* **主机一断开（进程退出 / 关闭设备），屏幕立刻恢复官方应用/设备自带的画面**；
* 因此"只推一帧然后退出"在肉眼看来就是"没反应"——帧可能只闪了几毫秒；
* 官方应用的做法就是一直以约 24 fps 推流；
* 本项目的插件诊断命令 `deepcool-spartacus push`（原 `cooler push`）因此改成显式推流：`--seconds` 保持时长，`--fps` 帧率，
  进程存活期间屏幕保持该图像。

要"永久"显示一张图，就必须有一个常驻进程持续推流（接口层/服务的工作）。

## 端点

| 端点 | 用途 | 抓包中是否出现 |
|---|---|---|
| 0x04 OUT bulk | 46 字节通用命令（开流命令） | 是，启动时 1 条 |
| 0x83 IN bulk | 命令通道的响应方向 | 否（读 0 字节） |
| 0x02 OUT bulk | 图像数据（Start / trans / finish 全在这里） | 是，52,484 包 |
| 0x81 IN bulk | 图像通道的响应方向 | 否 |

所以 `profile.rs` 里 SPARTACUS 的 `command = (0x04, 0x83)`、`stream = (0x02, 0x81)`。

## 旁证：官方应用的原生插件

`resources/L086/index.node`（371,712 字节，`app.asar.unpacked` 里）是官方驱动本体：

* Rust 编写，用 `rusb`（libusb）+ `neon` 暴露 Node 接口；
* 导出 `sendImageData` / `closeDevice` / `refreshDevice` / `sendGeneralCommand`；
* 字符串里有 `send start command failed` / `send file command failed` /
  `send finish command failed`，正好对应 Start / trans / finish 三段；
* 反汇编里能看到把 `DCLdfinish` 直接写进缓冲区的常量（`mov rcx, "DCLdfini"`）。

这也解释了为什么协议是"三段式定长包"而不是单条命令。

## 上一轮为什么抓错

第一次抓到的 `USBC` / `USBS` 流量属于 **Pioneer 外置光驱（08E4:0193）**，
不是屏幕。原因是 USBPcap 安装后没有重启，过滤驱动只挂到了一个根集线器上，
屏幕所在的 AMD 控制器根本没被覆盖。重启后再抓就正常了。

## 复现工具

```
tools/usbpcap/hubs.ps1          管理员：抓 USBPcap1..4（带描述符）
tools/usbpcap/startup.ps1       管理员：先开抓包再拉起官方应用，采启动序列
tools/usbpcap/parse.mjs         pcap → jsonl
tools/usbpcap/analyze.mjs       jsonl → 端点/帧头统计
tools/usbpcap/startup-analyze.mjs  启动序列：设备映射、首帧前的控制/命令报文
tools/usbpcap/list-ep.mjs       列出某端点的全部报文
tools/usbpcap/extract-stream.mjs  抽出某 dev/ep 的 bulk 流（.bin + .idx.jsonl）
tools/usbpcap/decode-frames.mjs   按帧切分、校验 sum16/count/seq、导出 JPEG
tools/usbpcap/checksum-hunt.mjs   校验算法比对
tools/strings.mjs               原生插件字符串提取
tools/asar-list.mjs / asar-find.mjs   app.asar 条目与字符串定位
```

## 用本项目驱动实机

```bash
# 先退出官方 DeepCool 应用（它会独占 WinUSB 设备）
cargo run -- push --file tools/testcard.jpg --seconds 30 --yes
```

推流期间屏幕显示该图像；`--seconds` 到点或 Ctrl+C 后屏幕恢复官方画面。
`--seconds 0` 表示一直推到中断。
