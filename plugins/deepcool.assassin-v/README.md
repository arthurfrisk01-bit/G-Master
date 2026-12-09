# DeepCool ASSASSIN V VISION（H623）驱动插件

G-Master 的第二个真实设备驱动插件：把 DeepCool ASSASSIN V VISION 风冷散热器上的
**480×854 竖屏**接进 Runtime。和第三方插件走完全相同的契约（`plugin.toml` +
sidecar 可执行文件 + stdio JSON 行协议 v1），宿主不认识这款设备。

```text
VID:PID   3633:0033
产品      ASSASSIN V VISION
接口      单个 vendor-defined 接口（class FF/FF/00），WinUSB
端点      0x02 OUT / 0x81 IN（图像），0x04 OUT / 0x83 IN（46 字节命令）
面板      480×854 JPEG，竖装
朝向      面板相对图像转了 180°：插件在进线前把画面转正
帧封装    512 字节定长包：1×Start + N×trans + 1×DCLdfinish（每包 505 字节图像数据）
命令      开流前向 0x04 发一条 46 字节 `AA 2E 05 01 …`
```

## 这台设备是怎么摸出来的

1. **设备取证**：`deepcool-assassin-v list` / `probe` 读出 VID/PID、接口、端点；
   官方 DeepCool 1.2.17 安装目录里 `resources/H623/AssassinV.node` 是这块屏的
   native addon（Rust + rusb），导出 `sendImageData` / `sendGeneralCommand`。
2. **协议**：反汇编 `AssassinV.node` 得到 `Start` / `trans` / `DCLdfinish` 三段式
   512 字节包（分包常量 `0x1F9` = 505）、`Start` 的 len/sum16/count 字段位置；
   官方 media 里横向素材 854×480、竖向素材 480×854，说明面板是竖屏。
3. **真机**：直接推 480×854 正立画面，屏幕上是上下颠倒的；把画面先转 180° 再推
   就正了（2026-12-08 目视确认）。因此 `rotate.rs` 在进线前做一次 180° 旋转，
   静态画面走一帧缓存。

详见 [docs/protocol-h623.md](../../docs/protocol-h623.md)。

## 构建

```bash
cargo build --release -p deepcool-assassin-v
mkdir -p plugins/deepcool.assassin-v/bin
cp target/release/deepcool-assassin-v{,.exe} plugins/deepcool.assassin-v/bin/ 2>/dev/null || true
```

或者用 `scripts/bundle-plugins.sh` 一次性构建并放进 `plugins/*/bin/`。

## 诊断子命令

```bash
deepcool-assassin-v list                     # 枚举 USB，标出本插件登记的型号
deepcool-assassin-v probe                    # 打开设备做体检（只读，不写设备）
deepcool-assassin-v push --file a.jpg --seconds 30 --yes
deepcool-assassin-v selftest                 # 内存假设备跑完整上传逻辑
deepcool-assassin-v raw --hex AABB --ep 0x02 --yes
```

`push` 与驱动走同一条路径（同样会先转 180°），所以屏幕上看到的就是"正立"的效果。

## 已知限制

- **官方应用独占设备**：推流前先退出 DeepCool.exe，否则 `connect` 报
  `transport: failed to open device (error 5)`。
- **每帧一次解码 + 重编码**：180° 修正在插件里做（不改宿主渲染器）。静态画面
  命中缓存；逐帧变化的画面（仪表盘）约 20–40 ms/帧。
- **只做图像**：亮度 / 温度单位 / 横竖切换走 `sendGeneralCommand`
  （`AA 2E | 04 | model | brightness | temp`），v1 不实现。
- `max_fps = 24` 来自真机连续推流实测；更高帧率未验证。

## 证据

- `evidence/device.md`：取证表（接口、端点、序列号脱敏说明）
- `evidence/probe.json` / `evidence/probe-frames5.json`：L1 输出
- `evidence/runtime-240.log`、`evidence/runtime-900-dashboard.log`：L3 连续推流日志
- `evidence/fault-injection-*.{json,txt}`：故障注入（路径逃逸 / 能力伪造 / 超时 / kill）
- `evidence/panel.jpg`：没有。面板照片与整机照片按硬规则 6 不入库，只在 issue 里引用
