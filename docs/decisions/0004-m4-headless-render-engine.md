# ADR 0004：M4 第一刀——无头渲染引擎与内置场景

- 状态：已接受
- 日期：2026-12-04
- 相关：[ADR 0001](0001-platform-target-and-first-slice.md)、[ADR 0002](0002-m1-runtime-skeleton.md)、[ADR 0003](0003-m3-concurrent-runtime.md)

## 背景

M1/M3 之后，目标数据流只剩最后两段是空的：

```text
Widget / Layout → Render Engine → Logical Frame → Scheduler → Adapter → USB
                   ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ 这一段没有
```

`gm-runtime` 已经能按设备调度帧，L086 适配器也验证了 JPEG → 512 字节包的路径，但每一帧都来自 CLI 读取的现成图片或测试用假 JPEG。没有渲染引擎，平台就仍然只是"协议驱动"，不是 G-Master。

M4 的原计划是桌面 Studio（Tauri UI）。直接上 UI 会同时引入 Tauri、前端工程、IPC 和交互设计，任何一层出问题都难以判断是渲染数据错了还是 UI 错了；而且当前开发机是 Linux，真机在 Windows 上，UI 也无法替代硬件验证。

因此把 M4 切成两刀：先做**可静态验证的渲染引擎**，再做 UI。

## 决策

### 1. 新增 `gm-render`，只认识像素

- 依赖只有 `font8x8`、`jpeg-encoder`、`png`，不依赖 USB、`gm-runtime`、文件系统或 OS API；
- 输入是 `Sample`（一次采样）和 `Theme`，输出是 `Canvas`（RGBA）以及 PNG / JPEG 字节；
- 由调用方（CLI、未来的 Studio、未来的真实 System Metrics Provider）填充 `Sample`。

这样预览图、运行时帧和测试走的是同一条渲染路径，`cargo test` 就能验证"屏幕上会长什么样"的数据，而不需要硬件。

### 2. 画布：整数混色 + SDF 抗锯齿

- 所有颜色运算是整数，保证同一输入在不同平台产生逐位相同的像素；
- 圆角矩形/描边/圆弧用有符号距离场（SDF）计算覆盖率，不引入 GPU、窗口或 Canvas 2D 依赖；
- 只实现当前需要的图元（矩形、圆角、渐变、线段、圆弧、文字），不预造通用 2D 库。

### 3. 文字：8×8 位图字体

- 用 `font8x8` 的内置 ASCII 字体，按整数倍缩放绘制；
- 好处是零字体文件、零光栅化、像素完全确定，适合 480×480 与固定帧预算；
- 代价是没有矢量排版、没有 CJK 字形（未知字符回退 `?`）、没有自动换行（只提供按字符格换行的工具函数）。

### 4. 布局：只做三件事

`Row` / `Column` / `Card` / `Backdrop` 支持：

1. 子节点上报固有尺寸（intrinsic measure）；
2. 主轴剩余空间按 `grow` 权重分配；
3. 交叉轴 `Start` / `Center` / `End` / `Stretch` 对齐。

不实现通用 flexbox：没有 wrap、没有基线对齐、没有绝对定位。布局是显式的 Rust 代码，场景就是组合 Widget。等 Studio 需要拖拽布局时，再评估是否引入约束求解，而不是现在猜。

**测量语义（踩过的坑）**：`Meter` / `Sparkline` / `Divider` / `Spacer` 这类"填充型"组件在 `measure` 时返回宽度 0，由容器在绘制时给出实际宽度。否则它们会把"可用宽度"当成固有宽度，导致父容器在测量阶段被撑满整行。

### 5. Widget 无状态，数据用 `Sample` 传入

- Widget 只保存样式与数据选择器（`fn(&Sample) -> String/f32`），不持有可变状态；
- `DemoProvider::sample_at(t)` 是纯函数，同一时刻渲染结果完全确定；
- 未来接真实 CPU/GPU/温度数据时，新增 Provider 即可，场景和布局不用改。

### 6. 内置两个场景

- `dashboard`：CPU 圆环 + 温度/内存/风扇卡片 + CPU 历史曲线；
- `minimal`：大号温度 + 曲线，用于验证同一套组件能组成完全不同的视觉。

两张 480×480 预览在 `docs/images/` 下。

> 2026-12-04 追加 `clock`（UTC 大时钟）、`compact`（2×2 数据块）、`dual`（CPU/GPU 双环）三个场景；决策不变：场景仍是 Rust 组合，不是运行时数据格式。

### 7. 两条接入路径

- `cooler studio --out preview.png`：无硬件预览，PNG/JPEG 由后缀决定；
- `cooler runtime`：真机默认渲染 `dashboard` 并推流（之前真机链路推的是假 JPEG，只验证了提交路径）；`--mock --render` 可在无硬件时跑完整"渲染 → 编码 → 提交"链路；`--file` 仍可指定现成 JPEG。

## 后果

**得到：**

- 目标数据流的前半段（Widget → Render → Logical Frame）第一次真实存在；
- 渲染结果可离线检查（PNG）、可逐帧复现（确定性）、可直接进入运行时（JPEG）；
- 测试覆盖布局、绘制、编码、场景与运行时链路（追加场景后共 121 项）；
- 480×480 一帧 JPEG（q82）约 29 KB；x86 release 下单帧渲染 + 编码约 25–30 ms，满足 24 fps 的帧预算，24 fps 推流约 7 MB/s，远低于 L086 的 USB 实测吞吐。

**代价 / 未解决：**

- 字体只有 ASCII/Latin-1 子集；CJK 文案需要换字体或嵌入子集；
- 全量重绘，没有脏矩形/局部更新；低端 ARM 设备上的余量未测；
- 没有动画插值、滚动、命中测试与事件系统——这些属于 Studio 交互层；
- 真实系统指标 Provider、配置持久化、Tauri UI 仍未开始；
- 真机回归仍需 Windows + SPARTACUS。

## 不做什么

- 不在 `gm-core` 里加渲染/图像依赖；
- 不把场景定义成运行时数据格式（JSON）——在交互需求明确前，场景就是 Rust 组合；
- 不声称"渲染通过 = 真机显示通过"；真机验证仍需在 Windows 上完成。
