# G-Master 架构（v1.5）

> **状态：** 与当前版本（Tauri 桌面端 + Windows 安装包 + 内容/驱动插件）对齐。本文档描述目标架构，并明确标注当前仓库已经实现的部分。
>
> 当前仓库已覆盖 Linux 与 Windows 两条宿主路径；第二款真实设备仍未接入，Windows 安装包待真机验收。`cooler-cli`（命令名 `cooler`）是首个切片留下的历史命名，现在只是宿主命令行，不含任何设备代码；首个样机的驱动已迁为 `plugins/deepcool.spartacus/`。
>
> **定位前提：G-Master 不围绕任何一款产品设计。** 驱动插件是唯一的设备扩展单位。SPARTACUS（L086）只是随发行包附带的示例驱动插件（sidecar 进程），不是平台主轴，也不享有插件无法获得的特权；`crates/` 下不出现它的名字。任何把某一款产品的包格式、端点、分辨率写进平台契约的做法都是架构错误。

## 1. 产品定位

G-Master 是 **Universal Display Runtime & Management Platform**，不是单一的 Universal USB Driver。

它统一：

- 设备生命周期管理；
- 显示能力描述；
- 显示任务与帧提交接口；
- 图像渲染与调度；
- Widget、主题和布局系统；
- 驱动发现、安装和版本管理。

它不强行统一：

- 不同控制器的 USB 命令；
- 不同设备的初始化序列；
- 厂商私有数据包；
- 设备端固件、解码和资源管理；
- 设备特有的高级功能。

平台也不围绕任何一款设备设计：`gm-core` / `gm-runtime` / `gm-render` 里没有 SPARTACUS、没有 L086 的包格式，也没有“第一款设备”的默认参数。示例驱动的设备事实只存在于它自己的实现与设备文档中。

**V1 的非目标：** 接管风扇 / 水泵 / RGB、在线驱动市场、完整插件沙箱、视频播放、云同步、用户账号、自动固件刷写。

## 2. 设计原则

1. **统一体验，不统一底层协议。** 设备差异由 Adapter 封装，上层只依赖能力描述和显示接口。
2. **分层抽象，避免过度抽象。** USB HID / Bulk 只是传输类别，不等于统一设备协议。
3. **驱动与内容解耦。** Driver 负责通信、初始化、编码、传输；Runtime 负责调度、生命周期、能力管理和错误隔离；Render Engine 负责生成帧；Widget / Layout 负责内容定义。
4. **能力协商优于型号硬编码。** 设备连接后由 Adapter 报告能力，Runtime 据此决定帧率、格式和刷新策略。
5. **本地优先与可诊断性。** 默认不上传设备数据，错误可诊断，日志不记录不必要的个人信息。
6. **先验证硬件，再扩展平台。** 未经过真机验证的协议和参数必须标注 `unverified`，不能用模拟器通过测试来宣称真实兼容。

## 3. 目标分层

```text
G-Master
├── Desktop Application (Tauri 2 + React + TypeScript)
│   ├── Devices
│   ├── Studio
│   ├── Widgets / Themes
│   └── Extensions
│
├── Runtime Core (Rust)
│   ├── Device Manager
│   ├── Display Manager
│   ├── Capability Registry
│   ├── Render Engine
│   ├── Display Scheduler
│   ├── Driver Manager / Registry
│   ├── Configuration Manager
│   └── Diagnostics / Logging
│
├── Data Providers
│   ├── System Metrics Provider (Windows)
│   └── Future External Providers
│
├── Driver Plugins
│   ├── Bundled example: DeepCool SPARTACUS (single product, not core)
│   ├── Vendor / first-party plugins
│   └── Community plugins
│
└── Transport Backends
    ├── WinUSB / USB Bulk (nusb)
    ├── USB HID
    ├── Serial / CDC
    └── Vendor SDK / Other local API
```

依赖规则：

- `Runtime Core` 不直接访问 USB，也不依赖 `nusb` / `hidapi`；
- `Desktop Application` 只通过 IPC 调用 Runtime，不直接打开设备；
- `Driver Adapter` 依赖 `Transport` 和 Runtime 提供的帧/能力模型，不依赖 UI；
- `Transport Backend` 只搬字节，不理解设备业务协议；
- 单个设备的阻塞、超时或断连不得影响其他设备或全局 Runtime；
- 平台不变量不得描述任何一款产品的包格式、端点、分辨率或帧率；这些只能由该设备的驱动报告。

## 4. 模块职责

| 模块 | 负责 | 不负责 |
|---|---|---|
| Device Manager | 设备发现、识别、连接状态、重连 | 图像绘制 |
| Transport Backend | 底层字节收发、端点访问、超时 | 设备业务协议 |
| Driver Adapter | 握手、初始化、命令、数据封装、编码、传输 | 用户界面和主题 |
| Capability Registry | 保存设备能力及驱动匹配信息 | 直接控制 USB |
| Render Engine | Widget 合成、缩放、像素格式转换 | USB 通信 |
| Display Scheduler | 帧队列、刷新节奏、背压和任务隔离 | 用户布局编辑 |
| Data Provider | CPU/GPU/温度/内存等数据采集 | 屏幕协议 |
| Driver Manager | 驱动包发现、版本和依赖管理 | 具体设备协议 |
| UI | 设备管理、布局编辑、配置 | 直接访问 USB |

## 5. 当前实现映射

| 目标模块 | 当前实现 | 状态 |
|---|---|---|
| Desktop Application | `gm-web`：本地 HTTP + JSON API + 内嵌浏览器 Studio（预览/指标/场景切换）；Tauri 原生壳未做 | 🟡 浏览器控制台 |
| Device Manager | `gm-core::DeviceManager`：状态机、每设备会话、恢复；`gm-runtime`：每设备 worker 线程、监督与生命周期 | ✅ M1 + M3（mock 验证） |
| Capability Registry | `DisplayCapabilities` schema v1 + `DriverRegistry` 置信度仲裁 | ✅ M1 |
| Render Engine | `gm-render`：RGBA 画布、8×8 文字、Row/Column/Card 布局、`dashboard` / `minimal` / `clock` / `compact` / `dual` 场景、PNG/JPEG 编码 | ✅ M4 第一刀（无头，确定性） |
| Display Scheduler | `gm-runtime` 每设备有界队列 + 溢出策略（`DropOldest` 默认，`Still` 帧不丢）；CLI `Pacer` 保留 | ✅ M3（逻辑）/ ⚠️ 真机未验 |
| Driver Manager / Registry | `DriverRegistry` + `DriverFactory` + `MatchResult`（置信度排序） | ✅ M1 |
| Configuration Manager | `gm-config`：TOML 子集、范围校验、未知键容忍、原子保存；`cooler config` 查看/生成/修改 | ✅ M5 第一刀 |
| Data Provider | `gm-metrics::SystemProvider`（Linux `/proc` + hwmon/sysfs + `nvidia-smi`，1 Hz 节流、来源诊断）；`gm-render::DemoProvider` 仍负责确定性预览 | ✅ Linux 真实指标 / ❌ Windows |
| Driver Plugin | 全部是 sidecar：`gm-sidecar`（宿主侧代理 + 插件侧 `serve()`）；附带示例 `plugins/deepcool.spartacus/`（单产品） | ✅ M2 / M6 逻辑落地；宿主无内置真实驱动 |
| Transport Backend | 由各驱动插件自带（示例插件内的 nusb / WinUSB 传输）；平台只有 `gm-usb` 枚举 | ✅ 真机验证（示例） |
| Diagnostics | `DeviceSnapshot` + `StateChange` + `cooler doctor`（配置/渲染/指标/USB/可写，JSON 输出）+ `gm-log` 轮转日志 | ✅ M5 |
| Mock Driver | `gm-core::MockDisplayDriver`（记录调用、注入故障） | ✅ M1 |

当前 crate 的边界：

```text
gm-core/          无 OS 依赖：DisplayDriver、DriverRegistry、DeviceManager、
                  DisplayCapabilities、DisplayFrame；mock 驱动在 testing feature 后
gm-runtime/       运行时监督层：每设备 worker 线程 + 有界帧队列 + 退避恢复；
                  只有它允许 spawn/sleep/阻塞，gm-core 保持无 OS 依赖
gm-render/        渲染层：RGBA 画布 + 位图文字 + Widget/布局 + 场景；
                  不依赖 OS/USB/运行时，只产出 Canvas 与 PNG/JPEG
gm-metrics/       数据层：SampleSource 的真实实现，读 /proc、hwmon/sysfs、
                  按秒轮询并维护 48 点历史；缺失传感器标记为不可用
gm-config/        配置层：TOML 子集解析、场景/主题/范围校验、原子保存；
                  `--config` / `GMASTER_CONFIG` / 系统默认路径三级解析
gm-json/          序列化层：确定性 JSON（Web API / doctor --json），无 parser
gm-log/           日志层：UTC 行格式、4 MiB 单代轮转、写失败不致命
gm-web/           接入层：std HTTP + JSON API + 内嵌控制台；渲染线程只读最新帧，
                  默认回环监听，不直接打开 USB
gm-plugin/        插件层：目录发现、严格 plugin.toml 解析、主题包 + 场景包注册；
                  不执行第三方代码，驱动清单仅占位
gm-host/          组合根：插件发现（用户目录 + 附带目录）→ Catalog → 配置校验 → 驱动注册；
                  没有任何内置真实驱动，真实驱动全部是插件
gm-usb/           平台 USB 枚举：list() → 设备描述信息，供驱动认领；
                  不打开设备、不收发字节、不依赖任何驱动
gm-sidecar/       驱动插件边界：宿主侧 SidecarDriver/Factory + 插件侧 serve()
cooler-cli/       命令行入口：list / runtime / studio / metrics / config / doctor / web / plugin

apps/desktop/     桌面工作台（独立 Cargo workspace，不进根 workspace）：
                  Tauri 2 壳 + 静态 TypeScript 前端；只经 gm-host/gm-render/gm-metrics
                  取数据，推流交给 cooler runtime 子进程。crates/ 不依赖 WebView。

plugins/deepcool.spartacus/   随发行包附带的单产品驱动插件：plugin.toml + driver/
                  （crate deepcool-spartacus：L086 编解码、档案、nusb 传输、DisplayDriver、
                  sidecar 主循环与 probe/push/selftest/raw 诊断子命令）
```

`gm-core` 不依赖 `nusb`、不读文件、不创建线程、不 sleep；驱动插件是唯一同时认识
设备协议与平台模型的层，示例里线上错误到 `gm_core::Error` 的翻译发生在插件自己的
`driver` 模块里，再经协议 v1 的错误码传给宿主。

## 6. 驱动插件边界：平台契约 vs 设备事实

平台只定义四样东西：`DisplayDriver` 生命周期、`DisplayCapabilities` 能力描述、
`DisplayFrame` / `FrameReceipt` 帧契约、`Error` 分类。设备事实——包长、校验算法、
端点号、会话命令、分辨率、帧率——属于驱动，平台不提供默认值，也不替任何一款设备
做假设。

判据：把 SPARTACUS 整个删掉，`gm-core` / `gm-runtime` / `gm-render` 应该仍能编译、
测试通过，只是少一个驱动。做不到，就说明设备知识漏进了平台。

示例设备的证据（实时镜像 sink、WinUSB 独占、无 ACK、512 字节定长包、46 字节命令、
480×480 JPEG、约 24 fps）记录在 [protocol-l086.md](protocol-l086.md)。它们**只用于
这一款**，不是接入模板：新设备必须先取证，再写自己的插件，不能照着 L086 抄参数。

附带示例也不该有特殊通道：它能拿到的 `DisplayDriver` 契约、注册表仲裁和运行时隔离，
第三方 sidecar 必须同样能拿到。“附带”只表示随发行包提供，不表示平台为它特判。
示例已经是 `plugins/deepcool.spartacus/` 下的 sidecar 插件（[ADR 0014](decisions/0014-bundled-driver-as-sidecar.md)），
宿主侧不再出现它的名字，`scripts/check-platform.sh` 守着 `crates/` 零命中。

### 6.1 附带插件目录（宿主能力）

宿主扫描两处插件目录，**同 id 时前者覆盖后者**：

1. 用户插件目录：`--plugin-dir` → `GMASTER_PLUGIN_DIR` → 平台数据目录；
2. 随发行包附带的插件目录：`GMASTER_BUNDLED_PLUGIN_DIR`（空值禁用）→
   `<可执行文件所在目录>/../plugins`（存在时）。

发行包布局 `bin/cooler` + `plugins/<id>/{plugin.toml,README.md,bin/…}`，装好即可认领附带
插件支持的设备；用户想换驱动版本，只需在自己的插件目录放一个同 id 插件。两处插件走同一套
`gm_plugin::discover_all` → `gm_sidecar::from_plugins` → `DriverRegistry` 仲裁，宿主不区分来源；
`cooler doctor` 报告“已注册 N 个驱动（来自哪些目录）”，`cooler plugin list` 标出覆盖关系。

## 7. 设备模型与能力（目标）

### 7.1 设备识别

不能只靠品牌名或产品名。建议综合：

- USB VID / PID；
- Interface Number；
- Endpoint 描述；
- USB Class / Subclass / Protocol；
- 可获取的序列号（仅本地使用）；
- Firmware Revision（若设备提供）；
- Adapter 自身的协议匹配规则。

同一 VID/PID 可能对应不同固件或硬件修订，识别结果应允许**置信度、版本范围和人工选择**。

### 7.2 DisplayCapabilities

目标模型至少包含：

```json
{
  "schema_version": 1,
  "device_id": "local-device-id",
  "display": {
    "width": 320,
    "height": 240,
    "supported_pixel_formats": ["RGB565", "RGB888"],
    "orientation": [0, 90, 180, 270]
  },
  "refresh": {
    "preferred_fps": 15,
    "max_fps": 30,
    "supports_partial_update": false
  },
  "content": {
    "still_image": true,
    "animation": true,
    "video": false
  },
  "controls": {
    "brightness": false
  },
  "transport": {
    "type": "usb-bulk"
  }
}
```

约束：

- `max_fps` 必须由实测或可靠设备资料支持；
- `supports_partial_update`、`video` 不能凭分辨率或控制器型号推断；
- 可选能力用明确的 feature/capability 表达，不能当成默认能力；
- 未验证字段必须带 `unverified` 标记或版本范围。

当前 `Profile` 只覆盖 `panel.width/height`、`PanelFormat::Jpeg`、端点、`chunk`、`max_packet`、`verified`，距离这个模型还有明显差距。M1 应先把 `DisplayCapabilities` 作为独立类型和 JSON Schema 落地，再让 Adapter 报告它。

### 7.3 设备状态机

目标状态：

```text
Discovered → Matched → Connecting → Initializing → Ready → Streaming
                                                       │
                                                       └→ Disconnecting → Disconnected

异常路径：
Connecting / Initializing / Ready / Streaming → Error → Recovering → Connecting
```

要求：

- 每台设备拥有独立任务、独立队列和独立错误状态；
- 单设备超时、断连、异常不得阻塞全局 Runtime；
- 断连后及时释放句柄；
- 重连后重新执行必要的初始化；
- 帧队列有界，慢设备采用背压或丢帧策略。

现状：状态机在 `gm-core::DeviceManager`（M1）；独立任务/队列/错误隔离由
`gm-runtime` 每设备 worker 实现（M3，mock 验证）。真机上的超时与断连恢复
仍待 Windows 回归。

## 8. 数据流

目标：

```text
Widget / Layout
      ↓
Render Engine
      ↓
Logical Frame
      ↓
Display Scheduler
      ↓
Per-device Frame Queue
      ↓
Driver Adapter
      ↓
Pixel Conversion / Compression / Packetization
      ↓
Transport Backend
      ↓
USB Display Device
```

当前：

```text
DemoProvider / CLI 采样（Sample）
      ↓
gm-render：Widget 树 → Canvas(RGBA) → JPEG
      ↓
DisplayFrame（已编码字节）
      ↓
gm-runtime 有界队列 → 驱动插件（示例：SPARTACUS 分包）
      ↓
Transport Backend（示例：NusbTransport）
      ↓
显示设备
```

也就是说，目标链路除"真实系统指标 Provider"和"Studio UI"外已经连通：

- `cooler studio` 把同一场景写成 PNG/JPEG，无需硬件即可检查；
- `cooler runtime` 真机默认渲染 `dashboard` 后推流，`--mock --render` 在无硬件下跑通
  渲染 → 编码 → 入队 → 提交；
- `Sample` 目前由确定性的 `DemoProvider` 提供，CPU/GPU/温度仍是演示数据，
  不是系统真实指标。

## 9. 多设备与调度

目标要求：

- 至少 2 台设备同时显示；
- 每台设备独立设置刷新频率；
- 每个设备独立帧队列，队列有界；
- 写入超时、部分写、断连都按设备隔离；
- 一个设备传输阻塞不导致全局 UI 卡死；
- 应用退出时可靠释放设备资源。

M3 的并发部分已由 `gm-runtime` 落地（mock 验证）：

- `Runtime` 为每台设备启动一条 worker 线程、一个 `DeviceManager`、一个有界队列；
- 设备之间没有共享锁，一个 worker 阻塞在 USB 写上不影响其他 worker 或调用方；
- 溢出策略 `DropOldest`（默认）/`DropNewest`/`Block`；消费者保留所有 `Still`
  帧、只保留最新 `Video` 帧，丢弃数与队列深度进入 `RuntimeSnapshot`；
- 失败后指数退避重连，连续恢复仍无成功提交则停在 Error（句柄保留、拒收新帧）；
- `shutdown`/`Drop` 逐个 join worker 并释放句柄；
- `cooler runtime --mock --devices N` 可在无硬件环境复现上述行为。

仍未完成（真机门槛）：

- 至少 2 台真实设备同时显示；
- 真机上的刷新节奏、keep-alive 间隔（当前 1 s 是推断值）与 24 fps 稳定性；
- 第二款设备 / 第二套协议。

CLI 不再有设备专用命令：原 `cooler push/probe/selftest/raw` 是示例设备的诊断，已作为
插件可执行文件的子命令随插件提供（`deepcool-spartacus push …`），默认 VID/PID 也只在那里。

## 10. 安全与扩展

- 首版不需要管理员权限的功能优先用普通用户权限；
- 不默认替换系统设备驱动；
- 不执行来源不明的固件；
- 设备命令必须经过 Adapter 边界，UI 不允许任意发送原始 USB 数据；
- `raw` 是开发调试命令，产品构建中应移除或 feature-gate；
- 驱动包未来需要 manifest、权限声明、文件哈希 / 签名和已验证设备列表；
- 早期版本仍是内置驱动注册表，不包含在线市场或插件加载器；
- 首版不引入 WASM、动态库 ABI 或复杂插件沙箱。

### 10.1 插件化准备度

结论：**代码分层良好，但"可下载插件"还没开始**。这是 V1 的范围决定，不是无意的遗漏；若要把大量产品作为插件分发，需要先做结构性改造。

插件化第二步：`gm-render::Catalog` 取代静态场景/主题名单，`gm-config`/`gm-web` 改为 catalog-aware，`gm-plugin` 可发现并加载声明式**主题包**与**场景包**（品牌头尾 + 1–4 张指标卡），组合根抽到 `gm-host`（CLI 不再装配/注册驱动）。

插件化第三步：驱动插件落地为 **sidecar 进程 + stdio JSON-RPC**（`gm-sidecar`，见 §10.2）。清单、版本检查、启动/超时/回收、能力校验与 `plugin probe` 都有了；安装/卸载、签名、权限声明仍未做。

直接复用的部分：

- `DisplayDriver` / `DriverFactory` / `Transport` 契约已经和设备实现解耦；
- `DisplayCapabilities.schema_version`、`FrameReceipt`、`Error` 是可版本化的边界数据；
- `gm-runtime` 的每设备线程/队列本身就是隔离单元，适合承载外部进程代理；
- `gm-web` 的 JSON API 已经是进程边界，sidecar 可以复用同一套序列化风格。

原先必须先改的阻碍，1.3/1.4 的处理情况：

- ~~静态场景/主题名单~~：`Catalog` 取代 `SCENES`/`THEMES`，配置与 Web 改为 catalog-aware；
- ~~CLI 是唯一组合根~~：`gm-host` 收拢插件 → Catalog → 配置 → 驱动；CLI 只做展示；
- ~~没有 manifest / 崩溃隔离~~：`gm-plugin` 严格清单 + `gm-sidecar` 进程边界；
- 首个样机的 `ProtocolKind` / `Profile` 封闭枚举已随示例驱动迁进它自己的插件，只服务那一款；
  新协议一律走 sidecar；
- 安装/卸载、签名、来源校验、权限声明（只允许某 VID/PID）仍缺失。

目标边界（建议）：

| 扩展类型 | 形态 | 理由 |
|---|---|---|
| 设备驱动 / 数据源 | sidecar 进程 + JSON-RPC（stdio 或本地 socket） | 无 Rust ABI 绑定、可崩溃隔离、权限可限 VID/PID；24 fps × 30 KB 对本地 IPC 压力很小 |
| 场景 / 主题 / Widget | 声明式内容包（manifest + JSON 布局 + 资源） | 内容产品数量最多，必须数据化；ADR 0004 当时刻意没做 JSON 场景，插件化时绕不开 |
| UI 扩展 | 后续再定（Web 组件/iframe 沙箱） | 先保证驱动与内容两类插件 |

内置实现也应以 "bundled plugin" 走同一套注册表，避免"官方走特判、第三方走另一条路"的双轨制。

### 10.2 驱动 sidecar

```text
cooler runtime
   └─ Host::driver_registry(real = true)
        ├─ SidecarFactory(<附带插件>) ──spawn──▶ <cooler>/../plugins/<id>/bin/…
        ├─ SidecarFactory(acme.panel) ──spawn──▶ bin/panel
        │      hello → connect → capabilities → begin_session → submit* → disconnect
        └─ MockFactory（仅 --mock）
```

- 传输：子进程 stdin/stdout，一行一个 JSON 对象，UTF-8；同一进程内单在途请求；
  帧用 base64；默认 5 秒/调用超时，超时 kill；`Drop` 再 kill + wait；
- 清单：`kind = "driver"` + `[driver] executable/transport/vid/pid/match_any/confidence`；
  `executable` 必须 canonicalize 后仍在插件目录内；`confidence` 无 `verified`；
- 认领：`Host::driver_registry(real, mock)` 的真实驱动**只来自插件**（用户目录 + 附带目录，
  见 §6.1）；`runtime --mock` 传 `real = false`，不启动任何插件进程。附带示例与第三方插件走同一套
  `DriverFactory` / 置信度仲裁，不允许在认领逻辑里按 id 特判（插件化后的
  `driver_registry_with_plugins` 已删除）；
- 挑选：`cooler runtime` 让注册表认领枚举到的设备（不再用内置型号表过滤），但自动
  挑选跳过 `Low` 置信度，避免 `match_any` 模拟器接管真实硬件；
- 体检：`cooler plugin probe <id>` 做握手 + 能力 + `begin_session` + 断开，不推帧。

协议见 [`protocol-sidecar.md`](protocol-sidecar.md)，决策见 [ADR 0012](decisions/0012-driver-sidecars.md)。

## 11. 里程碑与 M1 差距

| 阶段 | 计划产出 | 状态 |
|---|---|---|
| M0 Hardware Proof | 设备档案、USB 分析、首张测试图像 | ✅ 单设备完成 |
| M1 Runtime Skeleton | Rust Core、设备状态机、Driver API、Mock Driver | ✅ 完成（见下方清单） |
| M2 First Driver Plugin | 首个真实设备驱动插件，稳定显示 | 🟡 SPARTACUS 示例落地并迁为 sidecar 插件，真机回归待 Windows |
| M3 Multi-device | 第二个驱动插件、多设备调度 | 🟡 并发运行时落地（mock 验证）；第二个驱动与真机多设备未做 |
| M4 Display Studio | 布局、Widget、预览 | 🟡 无头渲染引擎 + 五个场景 + Linux 真实指标 + CLI 预览落地；Tauri UI / 布局编辑 / Windows 指标未做 |
| M5 MVP Release | 安装包、日志、恢复机制、文档 | ✅ Linux MVP；Windows 指标与插件化已补 |
| M6 Plugin Foundation | 注册表、清单、内容包、驱动插件 | ✅ 主题包 + 场景包 + 组合根 + 驱动 sidecar；安装/签名/权限未做 |

### M1 交付物核对

1. ✅ `DeviceDescriptor`、`DeviceInfo`、`DisplayCapabilities`、`DisplayFrame`、`FrameReceipt` 数据模型（`gm-core/src/device.rs` / `capability.rs` / `frame.rs`）；
2. ✅ 正式 `DisplayDriver` trait（握手、连接、能力、提交帧、命令、断开）（`gm-core/src/driver.rs`）；
3. ✅ `DriverRegistry` 与 `MatchResult`（VID/PID + Interface + Revision + 置信度）；
4. ✅ `DeviceManager` 状态机，每设备独立会话 / 错误 / 历史（`gm-core/src/manager.rs`）；
5. ✅ `MockDisplayDriver`，`DeviceInfo::mock` 明确区分 mock 与真实硬件；
6. ✅ `begin_session` 语义：`connect` 每次会话调用、`DeviceSession` 保证只在初始化路径发；
7. ✅ headless 契约：CLI `runtime` 命令 + `DeviceSnapshot`（IPC 的 JSON 形状待定）；
8. ✅ 状态转换、断连重连、单设备故障隔离测试（`gm-core/tests/manager.rs`，19 项）；
9. ✅ 对应 ADR 与架构文档更新（本文档 + ADR 0001/0002）。

**Phase 0 还缺：**

- 至少再取得 2 款不同厂商 / 不同控制器的样本；
- 至少 1 种不同通信方案（HID / Serial / 另一套 Bulk 协议）；
- 每款样本的 VID/PID、Interface、Endpoint、控制器、固件、数据格式、刷新机制记录；
- Windows 下每款设备的驱动绑定结论；
- 兼容性矩阵和每款设备的主要技术风险。

在这些完成前，不能把任何新协议参数标成 `verified`，也不能用模拟器结果替代真机验收。

### M1 建议交付物

1. `DeviceDescriptor`、`DeviceInfo`、`DisplayCapabilities`、`DisplayFrame`、`FrameReceipt` 数据模型；
2. 正式 `DisplayDriver` trait（握手、连接、能力、提交帧、命令、断开）；
3. `DriverRegistry` 与 `MatchResult`（VID/PID + Interface + Revision + 置信度）；
4. `DeviceManager` 状态机，每设备独立任务 / 队列 / 超时；
5. `MockDisplayDriver`，且 UI / 测试能明确区分 mock 与真实硬件；
6. `Session` 生命周期封装，保证 `begin_session` 只发一次、断开可恢复；
7. Runtime 与 UI 的 IPC 契约（先 headless 测试，不要求 Tauri 完成）；
8. 状态转换、断连重连、单设备故障隔离的测试；
9. 对应 ADR 与架构文档更新。

M1 不要求完成 Tauri UI，也不要求第二款真机；但 M1 的接口必须能容纳它们，否则会再次把单设备假设固化。

## 12. 不变量

写代码前先记住。这里只写**平台与驱动的边界**；任何一款产品的具体数值都不属于平台：

1. `gm-core` / `gm-runtime` / `gm-render` 不出现任何设备的包格式、端点、分辨率或
   帧率；这些只能由驱动实现或 `DisplayCapabilities` 报告；
2. 设备初始化、会话命令和分包只由驱动发出；平台只调用 `begin_session` /
   `submit` / `command` 契约，不替设备决定时序；
3. 未知命令号不试探；`verified` 只由真机证据改；
4. `core` 里不 sleep、不起线程、不读文件、不依赖 OS crate；`gm-render` 同样
   不碰 OS/USB/文件，只做确定性像素运算；
5. 驱动不抢官方应用正在使用的设备；具体退让方式由该驱动负责；
6. “断开后设备如何表现”是设备语义，写在设备文档里，平台不假设；
7. UI 不直接访问 USB，所有设备命令经过驱动插件；
8. 没有真机证据的兼容性，不得写成“支持”；
9. 附带示例驱动不得拥有第三方插件拿不到的特权；它的参数不得成为其它驱动的默认值。

## 13. 决策记录

- [ADR 0001：以 G-Master 平台为目标，保留首个纵向切片](decisions/0001-platform-target-and-first-slice.md)
- [ADR 0002：M1 运行时骨架——DisplayDriver 契约与设备状态机](decisions/0002-m1-runtime-skeleton.md)
- [ADR 0003：M3 运行时并发——每设备 worker、有界队列与监督恢复](decisions/0003-m3-concurrent-runtime.md)
- [ADR 0004：M4 第一刀——无头渲染引擎与内置场景](decisions/0004-m4-headless-render-engine.md)
- [ADR 0005：M4 第二刀——真实系统指标 Provider](decisions/0005-real-system-metrics.md)
- [ADR 0006：M5 配置持久化——手写 TOML 子集](decisions/0006-configuration.md)
- [ADR 0007：M5 诊断与日志——doctor、gm-log、gm-json](decisions/0007-diagnostics-and-logging.md)
- [ADR 0008：M5 本地 API 与 Web 控制台](decisions/0008-local-api-and-web-console.md)
- [ADR 0009：插件基础 v0——注册表、清单与主题包](decisions/0009-plugin-foundation.md)
- [ADR 0010：声明式场景包——1–4 张指标卡](decisions/0010-declarative-scene-packs.md)
- [ADR 0011：组合根抽离——`gm-host`](decisions/0011-composition-root.md)
- [ADR 0012：驱动插件——独立进程 + stdio JSON-RPC](decisions/0012-driver-sidecars.md)
- [ADR 0013：L086 是单产品示例驱动，不是平台主轴](decisions/0013-l086-is-a-plugin-not-the-axis.md)
- [ADR 0014：附带驱动也是 sidecar 插件——附带插件目录](decisions/0014-bundled-driver-as-sidecar.md)
