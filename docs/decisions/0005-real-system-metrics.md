# ADR 0005：M4 第二刀——真实系统指标 Provider

- 状态：已接受
- 日期：2026-12-04
- 相关：[ADR 0001](0001-platform-target-and-first-slice.md)、[ADR 0002](0002-m1-runtime-skeleton.md)、[ADR 0003](0003-m3-concurrent-runtime.md)、[ADR 0004](0004-m4-headless-render-engine.md)

## 背景

ADR 0004 之后，`Widget → Render → Logical Frame → Adapter` 这条链路已经打通，但它前面还缺一段：

```text
System Metrics → Sample → Render → Frame → Adapter → USB
^^^^^^^^^^^^^^ 这一段之前是正弦波
```

`gm-render::DemoProvider` 是故意做成确定性正弦曲线的：预览、黄金测试、mock 运行时都靠它复现同一帧。但面板上显示的是"演示数据"还是"这台机器"，决定了 G-Master 是渲染 demo 还是产品。

M4 的原计划里还有 Tauri Studio。真实指标比 UI 更靠前：UI 只是把这些数字画到桌面上，没有真实数据，UI 也只是一个更花哨的预览器。同时当前开发机是 Linux，真机验证在 Windows，先把**与 UI 无关、可独立测试**的数据层做掉，收益最大。

## 决策

### 1. `SampleSource` 放在 `gm-render`

`gm-render` 新增一个最小 trait：

```rust
pub trait SampleSource {
    fn sample(&mut self) -> Sample;
}
```

- 渲染层因此不依赖任何具体 Provider；场景、布局、编码完全不变；
- `&mut self` 是因为真实 Provider 要保存 CPU jiffies、网卡字节数、历史环形缓冲；
- `DemoProvider` 与 `SystemProvider` 都实现它，帧循环只认 trait（当前 CLI 用一个内部 enum 避免动态分发，未来 Studio 可以换成 `Box<dyn SampleSource>`）。

### 2. 新增 `gm-metrics`，零新增第三方依赖

`gm-metrics` 只依赖 `gm-render`（为了 `Sample`），采集全部用标准库：

| 指标 | 来源（Linux） |
|---|---|
| CPU 占用 | `/proc/stat` 聚合行，两次采样的 busy/total 增量 |
| CPU 温度 | `/sys/class/hwmon/*/temp*_input`，优先 `coretemp` / `k10temp` 的 Package/Tctl 标签；回退 `/sys/class/thermal` |
| 内存 | `/proc/meminfo`：`MemTotal - MemAvailable` |
| 风扇 | hwmon 的 `fan*_input`，优先标签含 "cpu" 的，否则第一个非零值 |
| 网络 | `/proc/net/dev` 非 loopback 接口的 rx/tx 字节增量 |
| 运行时长 | `/proc/uptime`（启动时读一次，之后用 `Instant` 递增） |
| GPU | NVIDIA `nvidia-smi` → AMD `gpu_busy_percent` → Intel `engine/rcs0/busy` |

解析和增量计算全部是纯函数（`gm-metrics::parse`），用固定文本 fixture 测试；`SystemProvider` 只是"读文件 → 调 parse"。

### 3. 按秒节流，帧循环可以是 24 fps

- 传感器默认每秒读一次，渲染循环每帧调用 `sample()` 时复用缓存；
- 墙钟（`wall_secs`）和 uptime 每帧都前进，时钟场景仍然流畅；
- Intel `i915` 在多数内核上不暴露 engine busy 文件，此时 GPU 占用率明确报告"不可用"，不猜测、不用 0 冒充。

历史曲线是 48 个点的环形缓冲，首帧用当前值预填成平线，避免刚启动时 Sparkline 空白或跳变。

### 4. 没有传感器不是错误

`SystemProvider::probe_sources()` 逐项返回可用性与来源，`cooler metrics` 原样打印：

```text
[OK] CPU 温度   coretemp · Package id 0 · 64.0 C
[--] 风扇       不可用（未找到对应传感器）
```

缺传感器时 `Sample` 对应字段为 0，UI 显示 0，但诊断命令会明确说"不可用"。这条规则来自 ADR 0001 的"不用模拟器宣称真机兼容"：宁可显示缺失，也不编造读数。

### 5. 三个入口

- `cooler metrics [--watch N] [--interval MS]`：打印来源表与实时读数，用于诊断"为什么温度是 0"；
- `cooler studio --real`：用真实指标渲染 PNG/JPEG 预览；
- `cooler runtime --real`（可配 `--mock`）：运行时帧源换成真实指标；真机默认仍是 demo，避免第一次接屏幕就依赖传感器。

> 2026-12-04 追加：`runtime` 在 Linux 真机上默认使用真实指标，`--demo`
> 回退演示曲线；`cooler web` 同样默认真实指标。`--mock` 保持演示数据，保证测试与
> 预览的确定性。其余决策不变。

## 后果

**得到：**

- 面板第一次显示当前主机的真实 CPU / 温度 / 内存 / 网络 / uptime；
- 数据层可离线测试（parse fixture + 真实 `/proc` 冒烟测试），不依赖屏幕和 USB；
- Windows 后端的实现边界清楚：只需要实现同一套 `platform` 接口（PDH/WMI + 传感器库），`gm-render` 与运行时不用改；
- 无新依赖，`gm-metrics` 在 release 下没有可感知的启动或 CPU 开销（1 Hz 轮询）。

**代价 / 未解决：**

- 只在 Linux 实现；非 Linux 构建会明确拒绝 `--real`，而不是静默回退 demo；
- GPU 覆盖有限：NVIDIA 依赖 `nvidia-smi` 进程，AMD 依赖 sysfs，Intel 多数平台拿不到占用率；GPU 温度也只在能定位到 hwmon 时可用；
- 笔记本 / 容器 / 虚拟机经常没有风扇转速，显示为 0 并在诊断中标为不可用；
- 没有平滑、没有多 Provider 合并、没有配置持久化（采样频率目前写死 1 Hz）；
- 时区仍是 UTC：`Sample.wall_secs` 是 Unix 秒，时钟场景按 UTC 渲染，本地时区留给配置层。

## 不做什么

- 不引入 `sysinfo`：其温度/风扇/GPU 覆盖依赖平台和版本，且会把"不可用"变成静默 0，与第 4 条冲突；
- 不做进程级指标、不做每核曲线、不读 `nvidia-smi` 之外的厂商 SDK；
- 不在 `gm-core` 或 `gm-render` 里读 `/proc`：OS 访问只允许出现在 `gm-metrics`；
- 不声称 Linux 能跑通 = Windows 能跑通；Windows 的真实指标仍需单独实现和验证。
