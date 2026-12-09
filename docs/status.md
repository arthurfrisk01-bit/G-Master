# G-Master 现状与目标

> **这份文档回答三个问题：现在在哪、V1 要在哪、下一步做什么。**
> 架构细节见 [architecture.md](architecture.md)，决策依据见 [decisions/](decisions/)，
> 本版发行说明见 [release-notes-1.0.0-alpha.md](release-notes-1.0.0-alpha.md)。
>
> 版本：1.0.0-alpha · 更新：2026-12-09 · 维护者：cross（人 + coding agent 协作）
>
> **维护规则：每个里程碑状态变化、每次合并分支、每次发布，都要回来改这张表。**

## 1. 一句话现状

2026-12-09：Windows 安装包第一次装进了真机（V1 条件 4 的主体成立），但首轮实测暴露了
**不可接受的使用体验**——每次操作都明显迟滞，并且大约每秒弹一次控制台窗口。根因是三条叠加：
`nvidia-smi` 在 UI 线程同步跑、Tauri 同步命令把整帧渲染压在主线程、指标与预览每秒重算。
本版已修（后台采样线程 + 命令下放到阻塞线程池 + 子进程一律 `CREATE_NO_WINDOW`），
等真机复验。

同时 **V1 从 6 条收缩为 5 条**：第三台设备不再作为 V1 门槛（没有硬件就无法验证），
改为公开发布后由社区按 SOP 接入的第一批目标。

- 仓库只保留协议结论与取证脚本：原始抓包、官方应用提取物与 USBPcap 安装包都不入库；
  历史里也没有（`scripts/check-platform.sh` 在 CI 里守住复发）；
- 示例驱动搬成了 `plugins/deepcool.spartacus/` sidecar 插件，`crates/` 对它零提及（V1 条件 2 ✅）；
- 站点上有首个 release、标签、里程碑、issue/PR 模板与分支保护，CI 在自托管 runner 上跑
  test + clippy（Linux 与 Windows 目标）+ 平台守卫（V1 条件 5 ✅）；
- Windows 侧真实指标 → 渲染 → 推流 → 1024×600 实物面板已跑通并有照片证据（V1 条件 3 的主体）；
- **第二台真机接入完成**：DeepCool ASSASSIN V VISION（`3633:0033`，480×854 竖屏）作为
  `plugins/deepcool.assassin-v/` 跑通 L1 + L3（runtime 900 帧 / 约 64 s，`err=None`，屏幕目视确认）。
- **Windows 安装包首次真机安装成功（2026-12-09）**：`custom-protocol` 修复生效，
  装完开箱就是工作台，不再连 `localhost:1420`。

剩下的：把本版装到同一台真机上，确认卡顿与控制台弹窗消失——这是 V1 的最后一颗门闩。

## 2. 事实基线（可复核）

| 项 | 值 | 复核方式 |
|---|---|---|
| 版本 | 1.0.0-alpha（tag `v1.0.0-alpha`，站点 1 条 release，带安装包 + 绿色版 + sha256） | `git tag -l`、站点 release 列表 |
| main 头 | 以 `git log -1` 为准（本轮基线见 §9） | `git log --oneline -1` |
| crate | 13 个（`gm-adapter-l086` / `cooler-core` / `cooler-usb` 已并入插件或被 `gm-usb` 取代） | `ls crates` |
| 插件 | `plugins/deepcool.spartacus/` + `plugins/deepcool.assassin-v/`（均随发行包附带、workspace 成员）+ 3 个文档示例 | `ls plugins docs/examples/plugins` |
| Rust 代码量 | 约 29,600 行 | `git ls-files '*.rs' \| xargs wc -l` |
| 测试 | main 299 / 0；`clippy -D warnings` 在 Linux 与 `x86_64-pc-windows-gnu` 两个目标上干净 | `cargo test --workspace`、`cargo clippy …` |
| 平台守卫 | `scripts/check-platform.sh` 零容忍：`crates/` 不得出现示例驱动名、不得依赖驱动插件、不得跟踪抓包/二进制 | 该脚本 |
| 文档 | 22 份文档（含本文、SOP、协议与两份审核）+ 15 份 ADR；仓库根另有 `CONTRIBUTING.md`、`SECURITY.md`、`NOTICE`、`TRADEMARK.md`、`LICENSE-ADDITIONAL-TERMS.md` | `ls docs/*.md docs/decisions` |
| 真机证据 | 2 台。① DeepCool SPARTACUS（L086）——289 帧抓包逐帧复核 + 2026-12-04 Windows 实物面板照片（[issue #2](https://git.teacross.cc/cross/g-master/issues/2)）；2026-12-06 插件化后 GUI/CLI 各跑通一次真机推流（480 帧 / 35.3 s，约 13.6 fps）。② DeepCool ASSASSIN V VISION（H623，`3633:0033`）——官方 addon 反汇编 + 真机 900 帧连续推流，见 `plugins/deepcool.assassin-v/evidence/` 与 [protocol-h623.md](protocol-h623.md)。**安装包 2026-12-09 真机安装成功**（开箱可用，条件 3 的"能装、能开"成立）；同一轮实测暴露出卡顿与每秒控制台弹窗，本版修复后待复验 | [protocol-l086.md](protocol-l086.md) |
| 分支 | 只有 `main`，单条历史（本版即首个公开提交） | `git branch -a`、`git log --oneline` |
| Windows 产物 | `dist/G-Master-1.0.0-alpha-Setup-x64.exe`（含 WebView2 引导器）与绿色版 zip，由 `scripts/package-desktop.sh` 在 Linux 上交叉构建；脚本断言 GUI 里嵌了 Vite 入口，防止再发 dev 构建 | 脚本 + `file` 识别为 NSIS |
| CI / 协作 | Actions 自托管 runner（docker 执行器）；main 受保护（push whitelist），CI 含 Windows 目标 clippy | 站点 Actions 与分支设置 |

## 3. 里程碑现状

| 里程碑 | 目标 | 状态 | 差额 |
|---|---|---|---|
| **M0** Hardware Proof | 至少一台真实设备成功显示 | ✅ 完成 | — |
| **M1** Runtime Skeleton | DeviceManager、状态机、Driver API、能力模型、Mock Driver | ✅ 完成（mock 验证） | — |
| **M2** First Driver Plugin | 首个真实设备驱动以插件形式稳定显示 | ✅ 代码完成 + 真机回归（ADR 0014） | 吞吐约 13.6 fps，低于 24 fps 目标；瓶颈在渲染/编码，见 §6 |
| **M3** Multi-device | 第二个驱动、第二套协议、真机多设备 | 🟡 进行中 | 第二款设备已接入（ASSASSIN V VISION，独立插件）；真机多设备并发未测 |
| **M4** Display Studio | 布局、Widget、预览、真实指标 | 🟡 收尾 | Tauri 工作台已落地（四页 + 实时预览 + 指标 + 运行时控制），安装包已真机装通；卡顿与控制台弹窗本版已修，待复验 |
| **M5** MVP Release | 配置、日志、Web 控制台、安装包、文档 | 🟡 收尾 | 安装包已真机装通；待本版复验；签名未做（V1 非目标） |
| **M6** Plugin Foundation | 注册表、清单、内容包、驱动插件 | ✅ 完成 | 安装、签名、权限声明未做（V1 非目标） |

`Phase 0` 门槛（3 款设备 / 2 种通信方案 / 完整协议分析 / Windows 驱动绑定结论）**未达标**，
M0 达标不等于 Phase 0 达标。

### 3.1 能力清单（逐项）

原先在 README 的进度表，按"单一事实来源"并到这里；README 只保留一段"现在能做什么"。

| 能力 | 状态 |
|---|---|
| USB 传输层（nusb / WinUSB） | ✅ 真机验证（两款设备） |
| 枚举与端点识别 | ✅ 真机验证 |
| `DisplayDriver` 契约 + 注册表仲裁 | ✅ M1 落地，mock + 示例驱动双实现 |
| `DeviceManager` 状态机 / 故障隔离 / 恢复 | ✅ 状态机测试（mock） |
| 能力模型 `DisplayCapabilities` | ✅ schema v1，真机数据 + `unverified` 标记 |
| 多设备并发调度（线程 / 队列 / 背压） | 🟡 M3 逻辑与 mock 验证；真机多设备未测 |
| 渲染引擎（画布 / 文字 / 布局 / 场景） | ✅ M4 第一刀，确定性输出 |
| 真实指标 —— Linux | ✅ `/proc` + sysfs + `nvidia-smi`，来源可诊断 |
| 真实指标 —— Windows | ✅ `GetSystemTimes` / `GlobalMemoryStatusEx` / `GetIfTable2`，数据源标签已按平台修正 |
| GPU 占用率 / GPU 温度 | 🟡 NVIDIA / AMD 可用；Intel i915 多数内核不暴露 |
| 风扇转速 | 🟡 有 hwmon 风扇才可用；容器 / 笔记本常缺 |
| Web 控制台（浏览器） | ✅ 实时预览 + 指标 + 场景/主题切换 |
| 桌面工作台 | 🟡 Tauri 四页（概览 / 场景 / 设备 / 设置），安装包已真机装通；卡顿与控制台弹窗本版已修，待复验 |
| 旧 Win32 工作台 `cooler gui` | 🟡 保留一版（功能对齐后删除），见 ADR 0015 |
| 真机推流吞吐 | 🟡 ~13.6 fps（480 帧 / 35.3 s），目标 24 fps；瓶颈在渲染+编码 |
| 插件：主题包 / 场景包 / 驱动 sidecar | ✅ 全链路；安装、签名、沙箱未做 |
| 组合根 `gm-host` | ✅ 插件 / Catalog / 配置 / 驱动装配集中一处，CLI 只做展示 |
| 桌面 UI / 交互式布局编辑 | 🟡 无边框工作台；拖拽布局编辑器 ❌ |
| 风扇 / RGB / Linker | ❌ 未逆向，V1 前不做 |

> 两台真机各有自己的插件与协议文档：DeepCool SPARTACUS（L086，[protocol-l086.md](protocol-l086.md)）与
> DeepCool ASSASSIN V VISION（H623，[protocol-h623.md](protocol-h623.md)）。它们的包格式、端点、
> 分辨率和帧率只属于自己，不是平台协议基线，新设备不得复用。

## 4. V1 的目标（可验证的退出条件）

V1 = **"第三方设备能自己接进来，用户能装上就用"**。五条全部满足才算 V1：

| # | 退出条件 | 验证方式 | 现状（2026-12-09） |
|---|---|---|---|
| 1 | **平台零设备知识**：核心三 crate 不依赖示例驱动，独立编译、测试通过 | `cargo test -p gm-core -p gm-runtime -p gm-render` | ✅ 由 `scripts/check-platform.sh` 在 CI 里守住 |
| 2 | **驱动全部外部化**：示例驱动搬到 `plugins/`，宿主不再出现它的名字 | `grep -rliE 'spartacus\|l086\|deepcool\|0x3633' crates/` 为空 | ✅ 空；宿主无任何内置真实驱动（ADR 0014） |
| 3 | **Windows 可用**：原生工作台 + 真实指标 + 安装包/登录自启，且**操作不卡、无控制台弹窗** | 安装包真机安装 + 一轮交互实测 | 🟡 安装包已真机装通；卡顿与每秒 cmd 弹窗已定位并修复，**等本版真机复验** |
| 4 | **可发布**：站点上有 release（带产物），与 CHANGELOG、release notes 对应 | 站点 release 列表 | ✅ 1 条 release（v1.0.0-alpha），挂安装包 + 绿色版 + sha256 |
| 5 | **可协作**：main 永远绿，改动经 CI 把关（默认直接提交 main，必要时短命分支），issue 记录真机取证任务 | 站点 Actions / issue 列表 | ✅ 分支保护 + CI 必过；issue 覆盖待办 |

当前 **4 / 5**，唯一未闭合的是条件 3 的复验。明确**不在 V1 内**：风扇/水泵/RGB、固件刷写、
在线驱动市场、插件沙箱与签名、多语言 UI。

### 4.1 V1 之后：靠社区补齐的部分

**第三台设备 / 更多协议族不再作为 V1 门槛**（2026-12-09 决定）：没有硬件就无法安排验证，
把它当门槛只会卡住发布。公开发布后按下面两条走，效果与"自己攒够三台"等价：

- issue #4 保持开放，写清"我们需要的接口形态"（HID / Serial / 别家 bulk 各自怎么取证），
  任何人按 [SOP-add-device.md](SOP-add-device.md) 跑通一台，就等于补一条 `docs/protocol-*.md`
  + 一个 `plugins/<vendor>.<name>/`；
- 平台承诺不变：插件契约与 `crates/` 的零设备知识由 CI 守住，社区驱动与官方示例走同一条路。

同期还要补的前置条件（对外大规模收驱动前必须做）：插件签名 / 沙箱 / 权限声明，
以及 `verified` 的"项目方授予"机制（硬规则 1 的落地缺口，ADR 0014 已记）。

## 5. 当前战线

### A. 已经关闭的三条

1. **仓库合规** —— 原始抓包、USBPcap 安装包、官方应用提取二进制与反汇编导出都不入库，
   历史里也没有残留；`.gitignore` 与 `check-platform.sh` 在 CI 里挡住复发。
2. **CI 与守卫** —— `.forgejo/workflows/ci.yml`：test、clippy（Linux + Windows 目标）、平台守卫；
   仓库级 runner 由 systemd 托管（`forgejo-runner.service`）。main 已设分支保护。
3. **站点** —— 描述、标签、V1 里程碑、issue/PR 模板；release 都挂产物。

### B. 旧 Win32 工作台（保留一版，待删除）

PR #7 合并进 `main`（`c2b886a`）后，本轮把窗口壳从「一个能预览的 Win32 窗口」重做成完整的
无边框工作台：DWM 圆角/阴影、自绘标题栏与侧栏、概览/场景/设备/设置四页、`gm-render` 实时预览、
真实指标、USB 枚举与插件认领、`cooler runtime` 子进程启停与 sidecar 日志、登录自启开关。
窗口用 Win32 + GDI+ 手绘，`crates/` 仍无 GUI 依赖；`--screenshot` 与窗口共用同一条绘制路径，
所以评审截图就是窗口本身（`docs/images/workbench-*.png`）。

真机回归（2026-12-06）：插件装进用户插件目录后 `cooler list` 以 High 认领；CLI 与工作台各跑通一次
「启动 → 推流 → 停止」。持续 480 帧 / 35.3 s ≈ **13.6 fps**（配置 24 fps 未达标）；mock 渲染+编码
62 ms/帧，sidecar 往返再加约 11 ms，瓶颈在 `gm-render` 的逐像素渲染，不在管道。推流结束后屏幕恢复官方画面。

### C. Tauri 桌面端与 Windows 安装包（2026-12-08 起，2026-12-09 真机首测）

- 新 GUI：`apps/desktop/`（Tauri 2 + 零依赖 TypeScript + Vite），四页、实时预览、真实指标、
  运行时子进程、登录自启；`crates/` 仍与 GUI 工具链无关（独立 workspace）。
- 安装包：自带 NSIS 脚本（中文、按用户安装、WebView2 兜底、卸载项、可选自启），
  由 `scripts/package-desktop.sh` 在 Linux 上交叉构建；打包脚本断言 GUI 里嵌了
  Vite 入口，防止再发 dev 构建。
- **真机首测（2026-12-09）**：安装包装进 Windows 真机，开箱即工作台，条件 3 的"能装、能开"
  成立。但同一轮实测发现两个不可接受的缺陷：
  1. **操作极度迟滞** —— 每个交互都要等；
  2. **约每秒弹一次控制台窗口** —— 屏幕被反复打断。

**根因（本版修复）**：三个问题叠加，全部在"UI 线程被占住"这条线上：

| 根因 | 修复 |
|---|---|
| `gm-metrics` 每秒 spawn 一次 `nvidia-smi`，GUI 是无控制台子系统，子进程会弹窗 | 所有 `nvidia-smi`、sidecar、`schtasks` 子进程加 `CREATE_NO_WINDOW` |
| 指标采样在命令里同步跑（`nvidia-smi` 单次 50–400 ms），命令又持有全局状态锁 | 采样搬到独立线程，每秒刷新缓存；命令只克隆缓存值 |
| Tauri 同步命令在主线程执行，预览渲染 + PNG 编码 + base64 每秒一次全压在主线程 | 所有重命令改 `async` + `spawn_blocking`；预览降到 1 fps，窗口隐藏时暂停轮询 |
| 标题栏 `backdrop-filter: blur(20px)` 与整窗重绘叠加 | 换成纯色背景 |

- 旧 Win32 工作台暂留一版，Tauri 版验收后删除（ADR 0015）。

还差：**本版真机复验**（安装 → 操作顺滑 → 无弹窗 → 截图）、**吞吐优化**（13.6 → 24 fps，见 §6/§7）。

### D. 公开发布之后：第三台设备与社区驱动

第三台设备已从 V1 退出（2026-12-09）：没有硬件就无法安排验证，把它当门槛只会卡住发布。
公开后按 [SOP-add-device.md](SOP-add-device.md) 由社区补：取证 → `cooler plugin new` → 三级验证，
每台产出一份 `docs/protocol-*.md` + 一个 `plugins/<vendor>.<name>/`。issue #4 继续跟踪，
写清想要的接口形态（HID / Serial / 别家 bulk）。

## 6. 问题与优先级

| 级别 | 问题 | 为什么现在做 |
|---|---|---|
| ~~P0~~ | ~~公开仓库跟踪抓包/安装包/官方应用提取代码~~ → **已清除历史** | 已关闭；守卫在 CI 里防止复发 |
| ~~P0~~ | ~~`gm-host` 硬依赖示例驱动~~ → **已外部化** | 已关闭（ADR 0014） |
| ~~P0~~ | ~~无 CI~~ → **已上线并设分支保护** | 已关闭 |
| ~~P0~~ | ~~Windows 分支冲突与硬规则 4 违规~~ → **已整改并合并**（PR #7） | 剩真机截图 |
| ~~P0~~ | ~~Tauri 安装包真机安装验证~~ → **已真机安装（2026-12-09）** | 开箱可用，条件 3 的"能装"成立 |
| **P0** | 本版真机复验（卡顿 + 控制台弹窗） | 已定位并修复；不复验就不能算"用户能装上就用" |
| **P1** | Tauri 前端无自动化 UI 测试 | 目前只有 `tsc` + 人工截图；关键交互（启停、保存设置）靠手测 |
| **P1** | 真机吞吐 ~13.6 fps（480 帧 / 35.3 s），低于 24 fps 目标 | mock 渲染+编码 62 ms/帧、sidecar 往返再加 ~11 ms；瓶颈是 `gm-render` 逐像素 SDF，不是 base64 管道 |
| **P1** | `plugin.toml` 的 `version` 与 workspace 版本要手动同步 | 发版时容易漏 |
| **P1** | 清单最高只能声明 `high`；"项目方授予 verified"没有机制 | 硬规则 1 的落地缺口（ADR 0014 已记） |
| **P1** | sidecar 的 `not_ready` 错误码被宿主解成 `Driver`，与协议文档 §6 不一致 | issue #9，改动前就存在 |
| **P1** | `cooler-cli/src/main.rs` 约 2,300 行承载全部子命令 | issue #6 |
| **P2** | 单设备自动挑选、keepalive 1 s 未实测 | 真机多设备阶段 |
| **P2** | 插件无签名/沙箱/权限声明 | 对外接受社区驱动前的前置条件 |
| **P2** | 控制台仍无鉴权（已有 Host/Origin 守卫，挡 rebinding 与跨站写入） | 对外暴露到非回环地址前必须加认证（见 `SECURITY.md`） |
| **P2** | 桌面端 CSP 已从 `null` 改为白名单策略，但只在构建期验证过 | 下次真机启动要确认界面、预览、IPC 全部正常 |
| **P2** | 第三台设备 / 第二种通信方案 | V1 之后由社区按 SOP 补（issue #4，见 §4.1） |

## 7. 下一步（按顺序，含验收）

1. **本版真机复验**（P0，issue #5）——在 Windows 上装 `G-Master-1.0.0-alpha-Setup-x64.exe`，
   验收：安装 → 打开工作台 → 指标/预览正常 → 切换页签与设置不迟滞 → **全程无控制台弹窗**
   → 启停推流 → 截图回传。失败项按日志继续修。
2. **真机吞吐优化**（P1）——验收：渲染+编码降到约 30 ms/帧，连续推流 10 分钟稳定 ≥24 fps；
   当前 13.6 fps。
3. **发 V1**（P0，复验通过后）——打 `v1.0.0`（去掉 alpha 后缀），
   写 release notes，站点 release 挂安装包 + 绿色版 + sha256，README 面向公众更新。
4. **SOP v1.0 落地自检**（P1）——用 `plugins/deepcool.spartacus` 走一遍
   `scripts/check-plugin.sh`，把输出补进 `evidence/`，确认 SOP 里的命令都可执行。
5. **补 minor 债**（P1）——`not_ready` 映射（#9）、`plugin.toml` 版本同步、CLI 拆模块（#6）、
   删除旧 Win32 工作台（Tauri 验收后）。

## 8. 站点与协作约定

- 仓库以 `git.teacross.cc/cross/g-master` 为准，`main` 是唯一发布分支；
- 默认直接提交 `main`（push whitelist 账号）；确需 PR 时只开一个短命分支，`cargo test` + `clippy` 通过后
  合并并立即删除；
- 真机取证任务用 issue 跟踪，结论写进 `docs/protocol-<name>.md`，大文件不进仓库；
- 发版：`Cargo.toml` → CHANGELOG → release notes → `scripts/package.sh` → `scripts/package-desktop.sh`
  → tag → 站点 release（产物挂安装包 / 绿色版 / tarball + sha256）。

## 9. 变更记录

| 日期 | 变化 |
|---|---|
| 2026-12-09 | **首次公开发布 `v1.0.0-alpha`**。公开前完成：仓库整理（`NOTICE` / `CONTRIBUTING`（DCO，无 CLA）/ `SECURITY` / `TRADEMARK`）、`cooler web` 的 Host/Origin 守卫、桌面端 CSP 白名单、证据日志与文档脱敏；许可证定为 `GPL-3.0-or-later` + GPLv3 §7(b) 署名条款，文档 CC BY 4.0，驱动骨架 MIT-0。历史重写为单条提交，本版即首个公开提交 |

### 2026-12-09 之前（开发期，未公开）

| 阶段 | 内容 |
|---|---|
| M0–M1 | 第一台真机 SPARTACUS（L086）点亮；`DeviceManager` 状态机、`DisplayDriver` 契约、能力模型、mock 驱动 |
| M2 | 首个真实驱动以插件形式稳定显示；定位吞吐瓶颈为渲染+编码（62 ms/帧），24 fps 目标转为 P1 |
| M3 | 第二台真机 ASSASSIN V VISION（H623，480×854 竖屏）接入，独立插件 + 协议文档 + 180° 旋转 |
| M4–M5 | 渲染引擎、真实指标（Linux `/proc` + hwmon + `nvidia-smi`，Windows `GetSystemTimes` 等）、本地 JSON 控制台、Tauri 桌面端与 NSIS 安装包 |
| M6 | 插件基础：清单、内容包、驱动 sidecar 协议 v1；示例驱动外部化（ADR 0014） |
| 治理 | CI（test + clippy Linux/Windows + 平台守卫）、`main` 分支保护、issue/PR 模板、设备接入 SOP v1.0 |
