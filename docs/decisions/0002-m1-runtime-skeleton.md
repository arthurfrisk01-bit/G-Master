# ADR 0002：M1 运行时骨架——DisplayDriver 契约与设备状态机

- 状态：已接受
- 日期：2026-12-04
- 关联：[ADR 0001](0001-platform-target-and-first-slice.md)、`docs/architecture.md`

## 背景

ADR 0001 保留了 cooler-* 纵向切片。切片验证了协议，但把单设备假设固化在
CLI 里：`push` 直接 `expect` 档案、同步打开推流退出、错误即崩溃。
M1 的任务是在此之上长出运行时骨架，同时不推翻已被真机验证的传输与协议层。

## 决策

### 1. 新增 `gm-core`，而不是改 `cooler-core`

`gm-core` 从零开始实现目标契约（`DisplayDriver` / `DriverRegistry` /
`DeviceManager` / `DisplayCapabilities`），保持零 OS 依赖；`cooler-core`
继续承载经过真机验证的传输抽象与协议编解码，不做破坏性重构。
两个核心 crate 并存到 M2/M3 稳定后再收敛。

### 2. 适配器层作为唯一的桥

新增 `gm-adapter-l086`：实现 `gm_core::DisplayDriver`，内部委托
`cooler_core::ScreenProtocol`（L086）。设备私有知识（端点、512 字节包、
sum16、会话命令）继续留在 cooler 层；错误翻译
（`cooler_core::Error` → `gm_core::Error`）只发生在适配器边界。
`gm-core` 不知道 L086 的存在。

### 3. 状态机显式编码转换规则

`DeviceState::allows(next)` 把架构文档 §7.3 的图编码成代码：
非法转换（如 Discovered → Streaming）直接返回 `Error::NotReady`，
而不是靠调用方自觉。Error 可从任何活动状态进入；Disconnected 后允许
重新 Connecting（设备重新插拔）。

### 4. 恢复语义 = 新会话

`recover()` 走 Error → Recovering → connect（重新执行握手 + 能力协商）。
mock 驱动把 per-session 提交计数在 `connect` 时清零，与真机语义一致：
重连后是一个新的 USB 会话，旧的传输状态不再可信。

### 5. mock 驱动是一等公民

`MockDisplayDriver` 记录完整调用序列、支持注入式故障（connect /
begin_session / submit / disconnect、第 N 帧后传输死亡），
与真机驱动实现同一个 trait。`DeviceInfo::mock` 让 UI 与测试能明确
区分"模拟器通过"与"真机通过"，落实"不用模拟器宣称真机兼容"的边界。

### 6. 能力协商优于型号硬编码

`DisplayCapabilities`（schema v1）由适配器在 `connect` 之后报告，
`DeviceSession` 持有并校验。真机测得的数字（480×480、24 fps）只写在
适配器里；推断参数必须带 `unverified` 标记（如 MYSTIQUE 档案）。

### 7. CLI 增加 `runtime` 命令作为 headless IPC 前身

`cooler runtime` 走完整链路：枚举 → 注册表仲裁（打印每个驱动的
匹配理由与置信度）→ claim/connect → 推帧 → `DeviceSnapshot`。
`--mock` 强制走 mock 驱动（绕过 Verified 置信度仲裁），在无硬件
机器上验证状态机与提交路径。这条命令就是未来 IPC 的函数形状。

## 后果

- 正面：状态机、隔离、恢复都有测试护栏（19 项）；加第二个适配器不需要
  动 gm-core；`DeviceSnapshot` 直接可序列化为 IPC 消息。
- 负面：两个核心 crate 并存产生桥接代码与两套错误类型，M3 后需要收敛；
  `cooler-cli` 同时链接两套运行时，二进制变大（可后续拆 feature）。
- 真机回归（Windows + SPARTACUS）尚未执行：适配器的 USB 后端逻辑
  已由 loopback 测试覆盖，但推帧显示效果仍需真机验证，M2 才算完成。
