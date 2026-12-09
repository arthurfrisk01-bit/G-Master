# DeepCool ASSASSIN V VISION（H623）屏幕协议

> 结论：这块 480×854 竖屏与同厂 L086（SPARTACUS）共用同一套**三段式 512 字节定长包**
> 显示协议；差别在面板尺寸、朝向（面板相对图像转了 180°）和驱动形态（sidecar 插件）。
> 报文布局来自官方 native addon 的反汇编，并在真机上推流验证。

| 项 | 值 |
|---|---|
| 产品 | DeepCool ASSASSIN V VISION |
| VID:PID | `3633:0033` |
| 内部代号 | H623（官方资源目录 `resources/H623/`，addon 名 `AssassinV.node`） |
| 面板 | 480×854，JPEG 直通，竖装 |
| 传输 | WinUSB，单接口 `class=FF/FF/00`，bulk，maxPacket 512 |
| 帧率 | 线上实测重复帧 58.8 fps；动画内容（含 180° 重编码）约 14–16 fps |
| 驱动绑定 | 系统 `winusb.inf`，无需厂商驱动 |

## 端点

| 端点 | 用途 | 证据 |
|---|---|---|
| `0x02` OUT bulk | 图像流（Start / trans / DCLdfinish） | `probe` 枚举 + 真机推流 |
| `0x81` IN bulk | 图像通道响应方向 | 枚举存在，无流量 |
| `0x04` OUT bulk | 46 字节通用命令 | 枚举 + 真机开流 |
| `0x83` IN bulk | 命令通道响应方向 | 枚举存在，无流量 |

## 帧结构（与 L086 相同）

所有图像传输都是 512 字节定长包，主机只写不读。

### Start 包（每帧第一个包）

```
偏移  长度  内容
0     5     "Start"
5     1     0x01                 版本/格式字节
6     4     len   u32 LE         JPEG 字节数
10    2     sum16 u16 LE         全部 JPEG 字节的 16 位回绕和
12    2     count u16 LE         数据包个数 = ceil(len / 505)
14    498   0x00 填充
```

### trans 包（每个数据包 512 字节）

```
偏移  长度  内容
0     5     "trans"
5     2     seq u16 LE           从 1 开始，逐包 +1（每帧重新从 1 开始）
7     505   图像数据（最后一包补 0 到 512）
```

### finish 包（每帧最后一个包）

```
偏移  长度  内容
0     10    "DCLdfinish"
10    502   0x00 填充
```

一轮传输固定是 `1 个 Start + count 个 trans + 1 个 finish`。

## 命令通道（0x04）

46 字节：`AA 2E | cmd | payload(41) | sum16`，`sum16` 覆盖前 44 字节。

官方应用在设置亮度 / 横竖 / 温度单位时发的是 `cmd = 0x04`，payload 前四字节
`displayModel | brightness | temperatureDisplay`（见官方
`tests/h623-screen-power.test.cjs`：`sendGeneralCommand(sn, [4, model, brightness, temp])`）。
本插件在开流前发一条与 L086 相同的 `cmd=0x05, payload=0x01`：

```
AA 2E 05 01 00 … 00 DE 00
```

## 朝向：面板相对图像转了 180°

真机实测（2026-12-08）：

1. 直接推 `854×480` 横向画面 → 屏幕上是旋转 90° 的；
2. 直接推 `480×854` 竖向正立画面 → 屏幕上是**上下颠倒**的；
3. 先把 `480×854` 画面转 180° 再推 → 显示正立。

我们另外试过发官方设置命令 `displayModel = 0/1`（亮度 100），朝向不变；因此把
180° 修正做在插件里（`driver/src/rotate.rs`），不改宿主渲染器。静态画面命中一帧
缓存，逐帧变化的画面每帧多一次解码 + 重编码（480×854 约 20–30 ms）。

## 证据链

1. **官方应用静态提取**（DeepCool 1.2.17，`C:\DeepCool\resources\app.asar.unpacked\resources\H623\`）：
   - `AssassinV.node` 是 Rust + `rusb` 0.9.4 写的 napi addon（crate 名 `napi_l136`），
     导出 `sendImageData` / `sendGeneralCommand` / `closeDevice` / `refreshDevice` / `sendFanCommand`；
   - `send_image_data` 依次调用 `send_start` / `send_file` / `send_finish`，失败文案为
     `send start command failed` / `send file command failed` / `send finish command failed`；
   - `send_start` 按 `"Start"(5) + 01 + len(u32) + sum16(u16) + count(u16) + 496×00 + 2×00`
     组装 512 字节；
   - `send_file` 组 `"trans" + seq(u16 LE) + 505 字节`，分包常量 `0x1F9`；
   - `send_finish` 组 `"DCLdfinish" + 502×00`；
   - `send_general_command` 组 `AA 2E + payload(42) + sum16`。
2. **官方资源尺寸**：`resources/H623/media/` 里横向素材 854×480、竖向素材 480×854。
3. **真机**：`probe` 枚举端点与上表一致；`push` 推测试图目视确认可用；`runtime`
   连续 900 帧（约 64 s）`state=Streaming`、`err=None`，屏幕显示正立。

## 复现工具

```bash
deepcool-assassin-v list
deepcool-assassin-v probe                 # 只读：枚举 + 端点核对
deepcool-assassin-v push --file a.jpg --seconds 30 --yes
cooler plugin probe deepcool.assassin-v --plugin-dir plugins --frames 5
cooler runtime --plugin-dir plugins --scene dashboard --repeat 240 --fps 16
```

## 已知限制

- 官方 DeepCool 应用（以及它的显示服务）会独占设备，推流前先退出；否则 `connect`
  报 `transport: failed to open device (error 5)`。
- 180° 修正让每帧多一次 JPEG 解码 + 重编码；`preferred_fps = 16`，本机 dashboard
  场景实测约 14 fps。
- 亮度 / 温度单位 / 横竖切换（`cmd=0x04`）v1 不实现。
- 长时间推流偶发 USB 掉线（`device disconnected`），与线材/端口有关；重新插拔后恢复正常。
