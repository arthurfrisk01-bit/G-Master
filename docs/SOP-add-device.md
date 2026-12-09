# SOP：接入新设备并交付驱动插件（V1 正式版）

> 版本：1.0 · 适用：`plugin api_version = 1`、sidecar 协议 v1 · 更新：2026-12-08
>
> 这份 SOP 是一份**可执行清单**：照着做，任何第三方设备都能变成 `plugins/` 下的一个
> sidecar 插件，并且评审能逐条复核。顺序是**证据优先**——先拿到设备行为，再写代码。
> 任何“先写个驱动试试”的做法都会把猜测固化成接口。

---

## 0. 铁律（评审必查）

1. **不猜命令号、不暴力枚举。** 只重放抓到的命令；未知命令的副作用可能是恢复出厂。
2. **不刷固件、不擦除设备存储。** 没有签名与回退的 bootloader 不在范围内。
3. **`verified` 只能来自真机证据。** 清单里不允许写 `verified`；能力参数没有实测就
   保持 `unverified: true`。
4. **`probe` 默认不写设备。** `--frames`、`push`、`runtime` 会写；运行前确认官方应用
   已退出（它通常独占设备）。
5. **抓包、固件、序列号、照片原图不进仓库。** `evidence/` 只放摘要、命令输出和小截图；
   大文件写路径。
6. **只改插件目录。** 第三方设备一律走 sidecar；不要为了一个设备改 `crates/`。
7. **“跑通了”必须贴命令输出。** 没有输出（`--json` / 日志 / 照片）就不算验证。
8. **设备没有回执就不要写 `acknowledged: true`。** 这是能力诚实性的一部分。
9. **平台不变量优先于方便。** `scripts/check-platform.sh` 与 CI 会挡住把设备参数写进
   `crates/` 的提交；不要绕过它。

---

## 1. 两条路径，选一条

| 路径 | 适用 | 时间 | 入口 |
|---|---|---|---|
| **快速路径** | 已有同族设备证据、只想验证链路 | 30 分钟 | §2 → §6 → §7.1 |
| **完整路径** | 新协议 / 新厂商 / 要对外发布 | 1–3 天 | §2 起逐步走完 |

两条路径的**验收门槛相同**（§7），差别只在取证深度。

---

## 2. 产出定义

```text
plugins/<vendor.name>/
  plugin.toml            # 清单：id / name / version / kind = "driver" / [driver]
  bin/<executable>       # sidecar 可执行文件（Rust 产物；Python 需 PyInstaller）
  README.md              # 设备、协议、构建与验证说明
  evidence/              # probe JSON、runtime 日志、面板照片（小文件）
  rust_sidecar/          # 可选：Rust 模板源码（py 模板没有）
```

验收门槛（全部通过才算“接入完成”）：

| # | 命令 | 通过标准 |
|---|---|---|
| 1 | `cooler plugin list --plugin-dir <root>` | 该插件 `0 个错误`，匹配规则/置信度正确 |
| 2 | `cooler plugin probe <id> --plugin-dir <root>` | 握手/能力成功，**不写设备、不推帧**（会话初始化只在 `--frames` 时做，因为有些驱动的初始化本身会写设备） |
| 3 | `cooler plugin probe <id> --plugin-dir <root> --frames 5 --json` | 5 个回执，`bytes` 合理，`acknowledged` 诚实 |
| 4 | 故障注入（§7.2） | 插件崩溃/超时后设备进 `Error`，重连成功 |
| 5 | `cooler runtime --plugin-dir <root> --repeat 240 --fps 24` | 真机按 fps 推流，`snapshot` 无错误，面板显示正确 |

---

## 3. 阶段 1：设备取证（先有事实）

先把“设备是什么”写清楚，再碰协议。填完这张表再继续：

| 字段 | 怎么拿 | 示例 |
|---|---|---|
| VID / PID | `cooler list`、设备管理器 → 硬件 ID | `2e3c:0001` |
| 接口号 / 端点 | 设备管理器 / USBPcap | interface 0, OUT `0x02` |
| 传输类型 | USBPcap | Bulk / HID / Serial |
| 数据方向 | 抓包 | 主机 → 设备（显示是 sink） |
| 帧格式 | 抓包 | JPEG 直通 / RGB565 原始 |
| 帧大小 / 分包 | 抓包 | 512 字节定长包，`1 + ceil(len/505) + 1` |
| 校验 | 抓包对比 | sum16 over payload |
| 会话命令 | 抓包（只出现一次） | 开流命令 `0x04` |
| 断开行为 | 拔线/停流观察 | 屏幕恢复自带画面 |
| 驱动绑定 | 设备管理器 → 驱动程序 | WinUSB（无需管理员） |
| 固件 / 型号 | 设备字符串 | `1.2` / `ST-9` |

工具：

- `cooler list`：枚举 USB + 哪个已注册驱动插件认领它；
- Wireshark + USBPcap：抓官方应用的 bulk 流量；
- `tools/asar-extract.mjs`、`tools/strings.mjs`：从官方 Electron 应用里提取协议线索；
- [protocol-l086.md](protocol-l086.md)：一份**示例设备**的协议文档，可参考写法，
  不是平台标准。

产出：

- `evidence/device.md`（内部）：上面这张表 + 设备照片缩略图；
- `docs/protocol-<name>.md`（可公开）：命令表、帧布局、黄金样本、复现步骤。
  L086 只是示例，参数一律以本设备实测为准。

---

## 4. 阶段 2：协议分析（找最小可显示序列）

目标不是理解全部命令，而是**给定一张 JPEG，如何变成线上字节流**：

1. 抓一次“应用启动 → 显示一张图 → 正常退出”的完整流量；
2. 标出：会话初始化（通常只在开头一次）、每帧数据、结束/保活；
3. 把第一帧逐字节对齐，记下长度、分包边界、校验算法；
4. 用同一张测试图重复 3 次，确认只有帧内容在变，头/尾稳定；
5. 写出 `write_frame` 的伪代码——这就是 sidecar 要实现的东西。

**不要把模拟器输出当成真机结论。** 没有面板照片/视频的证据只能标 `unverified`。

---

## 5. 阶段 3：选接入路径

| 条件 | 路径 |
|---|---|
| 第三方设备、跨语言、需要崩溃隔离 | **sidecar 插件（本 SOP 主路径，唯一推荐）** |
| 第一方长期维护 | 同样走 sidecar；确需随发行包附带时，只能作为 bundled plugin，与第三方同契约、无特权，单独评审 |
| 只有主题/布局需求，没有新协议 | 内容插件（主题包 / 场景包，见 ADR 0009/0010） |

**不要**为了接入一台设备去改 `crates/` 下的任何东西，也不要照抄附带示例插件
`plugins/deepcool.spartacus/` 的 `PROFILES` / `ProtocolKind` 或 L086 的包长、端点、帧率。
那是第一款样机的证据，不是平台接口（ADR 0013/0014）。

sidecar 的已知边界（不要在 README 里承诺超出这些的能力）：

- 帧走 base64 文本，没有共享内存 / 二进制通道；
- 每次调用 5 秒超时；
- 没有沙箱与签名；
- `runtime` 每次只自动挑一台设备；
- 宿主不解析设备私有语义，能力全由清单 + `capabilities` 提供。

---

## 6. 阶段 4：生成骨架

```bash
# Rust（Windows 默认；产物是 .exe，推荐）
cooler plugin new acme.panel --name "ACME Panel" --vid 0x2e3c --pid 0x0001 \
    --out plugins/acme.panel --lang rust

# Python（Linux/macOS 快速验证；零依赖）
cooler plugin new acme.panel --name "ACME Panel" --vid 0x2e3c --pid 0x0001 \
    --out plugins/acme.panel --lang py

# 还没有识别出 vid/pid 时（模拟器；low 置信度，runtime 不会自动挑）
cooler plugin new acme.sim --name "Simulator" --match-any --out plugins/acme.sim --lang rust
```

生成物里的协议层已经接好，只需要实现三个函数：

| 函数 | 位置 | 要做的事 |
|---|---|---|
| `connect(descriptor)` | `main.rs` / `panel.py` | 打开串口/HID/厂商 SDK；校验 vid/pid 与 descriptor 一致 |
| `write_frame(raw)` | 同上 | 分包、校验、发送；返回 `(bytes, packets, acknowledged)` |
| `command(name, payload)` | 同上 | 可选；不支持就返回 `unsupported` |

约定：

- 日志只写 stderr；stdout 只允许 JSON 协议行；
- `connect` 必须可重复调用（宿主每次重连都重新 spawn + hello）；
- `disconnect` 必须可重复调用且不 panic；
- 帧处理不要 sleep 超过 5 秒（会触发宿主超时并杀进程）。

### 6.1 能力字段怎么填

| 字段 | 规则 |
|---|---|
| `width` / `height` | 面板真实分辨率；不确定就按厂商资料并在 README 注明 |
| `formats` | 只写真正支持的：`jpeg` / `rgb565` / `rgb888` |
| `max_fps` | **实测**上限；不要用“应该能到 60”填 |
| `preferred_fps` | ≤ `max_fps` |
| `unverified` | 有任何参数不是实测就 `true` |
| `acknowledged` | 设备没有回执就是 `false` |

### 6.2 错误码

| 情况 | code |
|---|---|
| 设备没打开就 submit | `not_ready` |
| 设备/串口打不开、USB 传输失败 | `transport` |
| 协议/回执/校验失败 | `driver` |
| 帧为空或不满足能力 | `capability` |
| 命令通道没实现 | `unsupported` |

### 6.3 Windows 注意

- 宿主不能直接执行 `.py`（CreateProcess 不走文件关联）——用 `--lang rust`，
  或用 PyInstaller 把 `bin/panel.py` 打成 `bin/panel.exe` 并改清单里的 `executable`；
- 可执行文件放在插件目录内，清单写相对路径；绝对路径和 `..` 会被拒绝；
- 内置 demo 在 Windows 上会短暂闪控制台窗口，属已知现象；
- 路径分隔符用 `/` 也能工作，但建议按平台写；
- 官方应用通常用 WinUSB 独占设备：先退出它，再 `probe --frames` / `runtime`。

构建并放到清单指定的位置：

```bash
# Rust
cargo build --release --manifest-path plugins/acme.panel/rust_sidecar/Cargo.toml
cp plugins/acme.panel/rust_sidecar/target/release/panel plugins/acme.panel/bin/panel
# Windows
copy ...\target\release\panel.exe ...\bin\panel.exe
```

---

## 7. 阶段 5：三级验证

一键体检（把三条命令、退出码和证据目录一次跑完）：

```bash
./scripts/check-plugin.sh acme.panel --plugin-dir plugins
```

### 7.1 L1：无硬件契约测试

```bash
cooler plugin list --plugin-dir plugins
cooler plugin probe acme.panel --plugin-dir plugins --json
cooler plugin probe acme.panel --plugin-dir plugins --frames 5 --json
```

通过标准：

- `list` 里该插件不报错，`match` / `confidence` 与清单一致；
- `probe` 返回 `ok: true`，能力对象通过校验（`max_fps > 0`、尺寸非零）；
- `--frames 5` 返回 5 个回执，`bytes` 与帧长一致（分包前），`acknowledged` 诚实；
- 命令退出码为 0；stderr 里允许插件自己的日志。

> `--frames` 会真正调用 `submit`，但不经过 `runtime` 的重连/队列逻辑；
> 端到端在 7.3。

### 7.2 L2：故障注入（不需要真机）

1. `probe --frames 100`，中途 kill 掉 sidecar 进程 →
   宿主应报 `transport` 错误、退出码非 0，且不挂死；
2. 在 `write_frame` 里临时 `sleep(6)` → 宿主 5 秒超时杀进程，报
   “等待 sidecar `submit` 响应超时”；
3. 把 `capabilities.max_fps` 改成 0 → `probe` 报 `capability` 错误（宿主校验）。

三条都必须留下输出，贴进 `evidence/l2-faults.log`。

### 7.3 L3：真机

先退出官方应用，然后：

```bash
# 让注册表认领设备：confidence 必须是 medium 或 high，且 vid/pid 匹配
cooler runtime --plugin-dir plugins --repeat 240 --fps 24
```

观察：

- 启动日志里“注册驱动”包含插件 id；“匹配”行显示插件认领；
- 面板按 fps 显示渲染内容，不花屏、不撕裂、不断流；
- 结束快照 `state=disconnected`、`frames`、`bytes` 与预期一致、`err=None`；
- 中途拔线：状态进 `Error`，重新插上后 `recover()` 能恢复（重连会重新 hello）。

证据：`evidence/probe.json`、`evidence/runtime.log`、`evidence/panel.jpg`（照片）。

---

## 8. 阶段 6：评审与交付

提交内容：

- `plugins/<vendor.name>/`（清单、可执行文件或构建说明、README、evidence 摘要）；
- 协议有公开价值时：`docs/protocol-<name>.md`；
- 可选：`docs/devices/<vendor>-<model>.md` 记录样机与固件。

评审清单（逐项勾）：

- [ ] 清单通过 `plugin list`，没有未知字段 / 非法 id / 路径逃逸；
- [ ] `probe` 与 `probe --frames` 通过，回执诚实；
- [ ] 真机 `runtime` 连续 240 帧无错误，面板显示正确；
- [ ] 故障注入表现符合 §7.2；
- [ ] 能力参数都有证据；没有证据的是 `unverified: true`；
- [ ] `confidence` 的提升有对应证据（low → medium/high）；
- [ ] README 写清设备型号、固件、构建方式、已知限制；
- [ ] 没有把抓包/固件/大照片提交进仓库；
- [ ] 没有修改插件目录之外的文件（第一方 adapter 例外，需单独评审）；
- [ ] `./scripts/check-platform.sh` 通过（平台不变量未被破坏）。

提交信息：

```text
feat(plugin): 接入 <vendor> <model>（<vid>:<pid>）

- 协议：<帧格式/分包/校验/会话命令>
- 验证：probe --frames 5、runtime 240 帧、拔线恢复
```

---

## 9. 故障排查

| 现象 | 可能原因 | 处理 |
|---|---|---|
| `plugin list` 报清单错误 | 字段拼错 / 少了 `kind` / id 非法 | 对照 §6.1 与模板，看错误行号 |
| `probe` 报 `executable not found` | 没 build，或清单路径与产物名不一致 | 按 §6.3 构建并放到 `bin/` |
| `probe` 报 `transport` | 设备被官方应用占用 / WinUSB 绑定错 | 退出官方应用；查设备管理器 |
| `probe --frames` 超时 | `write_frame` 阻塞 > 5 s | 异步化，或先返回再发送 |
| `runtime` 说“没有驱动认领的设备” | `confidence = low`（match_any）或 vid/pid 不符 | 提高置信度需证据；核对 vid/pid |
| 面板花屏 / 撕裂 | 分包或帧头字段错 | 用黄金样本逐字节比对 |
| 推流 fps 低于目标 | 渲染/编码是瓶颈，不一定是设备 | 看 `runtime` 日志的每秒统计 |

---

## 10. 兼容与弃用

- 本 SOP 对应 `plugin api_version = 1` 与 sidecar 协议 v1；两者都会在
  [protocol-sidecar.md](protocol-sidecar.md) 与清单校验里冻结；
- 新增字段只能向后兼容（旧宿主忽略未知字段），删除/改义必须升 `api_version`；
- 弃用流程：先在 [CHANGELOG](../CHANGELOG.md) 标注，保留至少一个 minor 版本，
  再在下一个 major 移除；
- 平台不提供“内置驱动”捷径。第三方设备要进发行包，只能作为 bundled plugin，
  与用户插件同契约。

---

## 附录 A：清单字段（最小集）

```toml
id = "acme.panel"          # 反写域名，小写，唯一
name = "ACME Panel"
version = "0.1.0"
kind = "driver"
api_version = 1

[driver]
executable = "bin/panel"   # 相对插件目录，不允许 .. 或绝对路径
vid = 0x2e3c               # 与 pid 成对；match_any 时省略
pid = 0x0001
confidence = "medium"      # low / medium / high；verified 只能由证据授予
```

## 附录 B：证据目录最小集

```text
evidence/
  device.md          # §3 的取证表
  probe.json         # probe --json
  probe-frames.json  # probe --frames 5 --json
  l2-faults.log      # §7.2 三条注入的输出
  runtime.log        # §7.3 的启动/结束快照
  panel.jpg          # 面板照片（缩略图；原图不入库）
```
