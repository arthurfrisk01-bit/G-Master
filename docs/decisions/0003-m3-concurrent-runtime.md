# ADR 0003：M3 运行时并发——每设备 worker、有界队列与监督恢复

- 状态：已接受
- 日期：2026-12-04
- 关联：[ADR 0002](0002-m1-runtime-skeleton.md)、`docs/architecture.md` §8/§9

## 背景

M1 的 `DeviceManager` 是一个同步对象：所有设备的 `connect` / `submit` /
`recover` 都在调用者线程上执行。它证明了状态机与隔离语义，但有两个硬限制：

1. 一台设备的 USB 写入阻塞，会拖住调用者，也就拖住所有设备；
2. 没有帧队列，调用方必须自己按设备节奏推帧，慢设备没有背压/丢帧策略。

架构文档 §9 对 M3 的要求是：至少 2 台设备同时显示、每台设备独立刷新频率、
每台设备独立有界队列、单设备阻塞不拖垮全局、退出可靠释放资源。

同时，M2 的真机回归仍阻塞在“Windows + SPARTACUS”上。M3 的并发语义恰好
可以完全用 mock 驱动验证，不需要等硬件。

## 决策

### 1. 新增 `gm-runtime`，而不是把线程塞进 `gm-core`

`gm-core` 的不变量是“不 sleep、不起线程、不读文件、不依赖 OS crate”。
这条不变量让适配器、CI 和状态机测试保持确定性，不能为了并发破坏它。

线程、阻塞、重试、退避、关闭全部放进新 crate `gm-runtime`。它只通过
`DeviceManager` 接触设备，因此无法绕过适配器边界或状态机。

```text
caller ──submit──▶ 有界队列 ──▶ worker 线程 ──▶ DeviceManager ──▶ adapter
                        │              │
                   溢出策略        快照/统计
```

### 2. 一台设备 = 一条线程 + 一个队列

`DisplayDriver` 的所有方法都是 `&mut self`，且设备只有一条命令流。
让 worker 独占 `DeviceManager`，天然满足这个约束，不需要给每个设备加锁。

设备之间没有共享锁：一个 worker 卡在 USB 写上，其他 worker 和调用方都不受影响。
这是 M3 “故障隔离”承诺的实现方式，而不是靠超时猜测。

### 3. 队列有界，按“显示 sink”的语义丢帧

默认 `DropOldest`：显示设备只关心最新画面，宁可跳帧也不要显示陈旧帧。
消费者按批取帧：**所有 `Still` 帧保留**，`Video` 帧只留最新一个；
被跳过的视频帧计入 `dropped`，不会被静默抹掉。

`DropNewest`（拒绝新帧）与 `Block`（阻塞生产者）保留给离线/批处理场景。
`Block` 明确不适合 UI 线程。

### 4. 恢复是显式的、有退避的、有上限的

`auto_recover` 打开时，submit 失败 → 指数退避重连 → 重跑 `begin_session`。
连续恢复都没有换来一次成功提交时，设备被“停泊”在 Error：句柄保留用于诊断，
新帧返回错误，而不是无限重连刷屏。队列容量与失败计数都可在
`RuntimeConfig` 调整。

### 5. 注册表改成共享工厂

`DriverRegistry` 的工厂从 `Box` 改为 `Arc`，注册表可 `Clone`：每个 worker
拿到一份注册表副本，调用方保留自己的副本做匹配诊断。`DriverFactory`
新增 `is_mock()` 默认方法，`MockFactory` 返回 true，`DeviceSnapshot` 增加
`mock` 字段——UI 永远能区分“模拟器通过”和“真机通过”。

### 6. 统计进入快照，而不是日志

`RuntimeSnapshot = DeviceSnapshot + queue_depth + pushed + dropped + recoveries`。
这是未来 IPC/UI 需要的形状，也让测试能断言“丢了多少、恢复了几次”，
不依赖日志文本。

## 后果

- 正面：多设备并发、背压、恢复、优雅关闭都有 mock 测试护栏（13 项新增）；
  CLI `runtime --mock --devices N` 无硬件可复现；`gm-core` 仍然干净。
- 负面：`attach` 仍在调用者线程做 connect（真机打开慢时会阻塞调用方），
  后续应改为异步 attach 或超时；每设备一条线程的模型适合桌面级设备数，
  不适合上百台设备；`gm-core` 与 `cooler-core` 两套错误类型的收敛仍未做。
- 未验证：`realtime_display()` 的 1 秒 keep-alive 只是合理推断，
  没有真机证据；M3 的真机多设备与 24 fps 稳定性仍要等 Windows 回归。
