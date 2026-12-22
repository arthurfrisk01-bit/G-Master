# G-Master 现状与目标

> **这份文档回答三个问题：现在在哪、V1 要在哪、下一步做什么。**
> 架构细节见 [architecture.md](architecture.md)，决策依据见 [decisions/](decisions/)，
> 本版发行说明见 [release-notes-1.2.0.md](release-notes-1.2.0.md)。
>
> 版本：1.2.0 · 更新：2026-12-22 · 维护者：cross（人 + coding agent 协作）
>
> **维护规则：每个里程碑状态变化、每次合并分支、每次发布，都要回来改这张表。**

## 1. 一句话现状

2026-12-22：**发布 v1.2.0（V3 桌面工作台）。** 在 v1.1.0（社区市场预发布）基础上
重做桌面工作台（系统状态 / 硬件配置 / 社区浏览器 / 全局设置）、按设备独立配置、启动后
自动推流与异常重试、驱动安装前暂停与完成后恢复、Windows 温度采集；随包新增
TCOMAS CF500 驱动插件。五条 V1 退出条件仍然成立；Windows 真机交接验证覆盖单台设备
150 帧推流与工作台启停，多设备并行、在线换驱动全流程和全新系统安装尚未实测。

- 示例驱动与宿主彻底分离：`plugins/deepcool.spartacus/`、`plugins/deepcool.assassin-v/`、
  `plugins/tcomas.cf500/` 随包但走同一套 sidecar 契约，`crates/` 零设备知识（V1 条件 1/2 ✅）；
- Windows 真机复验（2026-12-21，维护者）：安装 → 工作台 → 指标/预览 → 切页与设置 →
  启停推流，全程无控制台弹窗、操作顺滑（V1 条件 3 ✅）；
- GitHub Releases 发布 v1.0.1（安装包、绿色版、Linux 包与 sha256），对应 CHANGELOG 与
  release notes（V1 条件 4 ✅）；
- CI 运行在 GitHub Actions，test、clippy（Linux + Windows 目标）、平台守卫、版本同步
  与桌面端构建都纳入（V1 条件 5 ✅）；
- 渲染热路径：`fill_rect` / `fill_round_rect` 跳过直边 SDF。480×480 q82 的 mock 基准中
  `pixel` 的渲染+编码从约 61 ms/帧降到约 8 ms/帧，`dashboard` 从约 19 ms 降到约 13 ms；
  输出像素不变；
- `cargo test --workspace` 315 通过 / 0 失败；`scripts/check-platform.sh` 通过；
- **公共市场客户端已接通**：社区页支持目录浏览、搜索、详情、预览、下载、SHA-256 校验
  与安装到用户插件目录；驱动安装需用户确认、推流中不热替换驱动，主题/场景安装后
  本地目录热刷新。服务端 `https://g-master.teacross.cc/v1/market` 已部署，客户端
  默认连接它（`GMASTER_MARKET_URL` 可覆盖或禁用）。

V1 之后的主线回到社区设备接入和外设扩展，不再把发布本身当门槛。

## 2. 事实基线（可复核）

| 项 | 值 | 复核方式 |
|---|---|---|
| 版本 | 1.2.0（tag `v1.2.0`；GitHub Releases 带安装包 + 绿色版 + Linux 包 + sha256；`v1.1.0` 为社区市场预发布，`v1.0.1` 为上一个正式版） | `git tag -l`、GitHub Releases |
| main 头 | 以 `git log -1` 为准 | `git log --oneline -1` |
| crate | 13 个 | `ls crates` |
| 插件 | `plugins/deepcool.spartacus/` + `plugins/deepcool.assassin-v/` + `plugins/tcomas.cf500/`（随发行包附带、workspace 成员）+ 3 个文档示例 | `ls plugins docs/examples/plugins` |
| Rust 代码量 | 约 2.6 万行（`crates/`、`plugins/`、`apps/desktop/src-tauri/src`） | `find crates plugins apps/desktop/src-tauri/src -name '*.rs' \| xargs wc -l` |
| 测试 | 333 通过 / 0 失败；`clippy -D warnings` 在 Linux 与 `x86_64-pc-windows-gnu` 两个目标上干净 | `cargo test --workspace`、`cargo clippy …` |
| 桌面端测试 | 13 通过 / 0 失败（市场下载→校验→安装闭环、路径/摘要/清单校验、驱动确认、回滚保护、独立设备配置与推流重试）；另有 1 个 `#[ignore]` 线上市场联调测试 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml`、`cargo test … -- --ignored` |
| 平台守卫 | `scripts/check-platform.sh` 零容忍：`crates/` 不得出现示例驱动名、不得依赖驱动插件、不得跟踪抓包/二进制 | 该脚本 |
| 版本守卫 | `scripts/check-versions.sh`：workspace、随包插件清单、桌面端版本必须一致；CI 与打包脚本都会跑 | 该脚本 |
| 文档 | 含本文、SOP、协议记录、release notes 与 ADR；文档入口见 [README.md](README.md) | `ls docs/*.md docs/decisions` |
| 真机证据 | 2 台。① DeepCool SPARTACUS（L086）——289 帧抓包逐帧复核 + 2026-12-04 Windows 实物面板照片；插件化后 GUI/CLI 各跑通一次真机推流。② DeepCool ASSASSIN V VISION（H623，`3633:0033`）——官方 addon 反汇编 + 真机 900 帧连续推流，见 `plugins/deepcool.assassin-v/evidence/` 与 [protocol-h623.md](protocol-h623.md)。**Windows 安装包 2026-12-09 首次真机安装成功，2026-12-21 维护者完成复验**（条件 3 ✅）。TCOMAS CF500（`1A2C:1529`）只有真机抓包与内存假设备自检，插件标注 `unverified = true`，真机回归未完成 | [protocol-l086.md](protocol-l086.md)、release notes |
| 分支 | 只有 `main` | `git branch -a` |
| Windows 产物 | `dist/G-Master-1.2.0-Setup-x64.exe`（含 WebView2 引导器）、`G-Master-1.2.0-windows-x64.zip` 与 sha256，由 `scripts/package-desktop.sh` 在 Linux 上交叉构建；脚本断言 GUI 里嵌了 Vite 入口，防止再发 dev 构建 | 脚本 + `file` 识别为 NSIS |
| Linux 产物 | `dist/g-master-1.2.0-x86_64-unknown-linux-gnu.tar.gz` 与 sha256 | `scripts/package.sh` |
| 社区市场 | 服务端 v0.1 已部署到 `g-master.teacross.cc`；公开目录预置 3 个驱动：`deepcool.spartacus`、`deepcool.assassin-v`（`windows-x64`）与 `acme.sidecar` 示例（`linux-x64`） | `GET https://g-master.teacross.cc/v1/market/resources` |
| CI / 协作 | GitHub Actions：test、clippy（Linux + Windows 目标）、平台守卫、版本同步、桌面端类型检查与构建；issue/PR 模板在 `.github/`；`main` 已开启分支保护（要求 `check` 与 `desktop-ui`） | GitHub Actions、仓库分支保护设置 |

## 3. 里程碑现状

| 里程碑 | 目标 | 状态 | 差额 |
|---|---|---|---|
| **M0** Hardware Proof | 至少一台真实设备成功显示 | ✅ 完成 | — |
| **M1** Runtime Skeleton | DeviceManager、状态机、Driver API、能力模型、Mock Driver | ✅ 完成（mock 验证） | — |
| **M2** First Driver Plugin | 首个真实设备驱动以插件形式稳定显示 | ✅ 完成 + 真机回归（ADR 0014） | 渲染热路径已优化；真机 10 分钟 24 fps 连续推流记录仍建议补 |
| **M3** Multi-device | 第二个驱动、第二套协议、真机多设备 | 🟡 进行中 | 第二款设备已接入（ASSASSIN V VISION，独立插件）；真机多设备并发未测 |
| **M4** Display Studio | 布局、Widget、预览、真实指标 | ✅ 完成 | Tauri 工作台、实时预览、指标与运行时控制均已落地；Windows 真机复验完成 |
| **M5** MVP Release | 配置、日志、Web 控制台、安装包、文档 | ✅ 完成 | v1.0.1 发布；签名与插件市场不在 V1 |
| **M6** Plugin Foundation | 注册表、清单、内容包、驱动插件 | ✅ 完成 | 安装、签名、权限声明未做（V1 非目标） |

`Phase 0` 研究门槛（3 款设备 / 2 种通信方案 / 完整协议分析 / Windows 驱动绑定结论）
仍未达标；第三台设备已明确不作为 V1 门槛，改为社区目标。

### 3.1 能力清单（逐项）

| 能力 | 状态 |
|---|---|
| USB 传输层（nusb / WinUSB） | ✅ 真机验证（两款设备） |
| 枚举与端点识别 | ✅ 真机验证 |
| `DisplayDriver` 契约 + 注册表仲裁 | ✅ M1 落地，mock + 示例驱动双实现 |
| `DeviceManager` 状态机 / 故障隔离 / 恢复 | ✅ 状态机测试（mock） |
| 能力模型 `DisplayCapabilities` | ✅ schema v1，真机数据 + `unverified` 标记 |
| 多设备并发调度（线程 / 队列 / 背压） | 🟡 M3 逻辑与 mock 验证；真机多设备未测 |
| 渲染引擎（画布 / 文字 / 布局 / 场景） | ✅ 确定性输出；矩形/圆角快速路径（1.0.1） |
| 真实指标 —— Linux | ✅ `/proc` + sysfs + `nvidia-smi`，来源可诊断 |
| 真实指标 —— Windows | ✅ `GetSystemTimes` / `GlobalMemoryStatusEx` / `GetIfTable2`，数据源标签已按平台修正 |
| GPU 占用率 / GPU 温度 | 🟡 NVIDIA / AMD 可用；Intel i915 多数内核不暴露 |
| 风扇转速 | 🟡 有 hwmon 风扇才可用；容器 / 笔记本常缺 |
| Web 控制台（浏览器） | ✅ 实时预览 + 指标 + 场景/主题切换 |
| 桌面工作台 | ✅ Tauri 四页（概览 / 场景 / 设备 / 设置），安装包已安装并完成真机复验 |
| 真机推流吞吐 | 🟡 渲染热路径已修复（mock 480×480 约 8 ms/帧）；真机 10 分钟 24 fps 记录待补 |
| 插件：主题包 / 场景包 / 驱动 sidecar | ✅ 全链路；安装、签名、沙箱未做 |
| 组合根 `gm-host` | ✅ 插件 / Catalog / 配置 / 驱动装配集中一处，CLI 只做展示 |
| 桌面 UI / 交互式布局编辑 | 🟡 无边框工作台；拖拽布局编辑器 ❌ |
| 风扇 / RGB / Linker | ❌ 未逆向，V1 前不做 |

> 两台真机各有自己的插件与协议文档：DeepCool SPARTACUS（L086，[protocol-l086.md](protocol-l086.md)）与
> DeepCool ASSASSIN V VISION（H623，[protocol-h623.md](protocol-h623.md)）。它们的包格式、端点、
> 分辨率和帧率只属于自己，不是平台协议基线，新设备不得复用。

## 4. V1 的目标（可验证的退出条件）

V1 = **"第三方设备能自己接进来，用户能装上就用"**。五条全部满足才算 V1；2026-12-21
起全部成立。

| # | 退出条件 | 验证方式 | 现状（2026-12-21） |
|---|---|---|---|
| 1 | **平台零设备知识**：核心三 crate 不依赖示例驱动，独立编译、测试通过 | `cargo test -p gm-core -p gm-runtime -p gm-render` | ✅ 由 `scripts/check-platform.sh` 在 CI 里守住 |
| 2 | **驱动全部外部化**：示例驱动搬到 `plugins/`，宿主不再出现它的名字 | `grep -rliE 'spartacus\|l086\|deepcool\|0x3633' crates/` 为空 | ✅ 空；宿主无任何内置真实驱动（ADR 0014） |
| 3 | **Windows 可用**：原生工作台 + 真实指标 + 安装包/登录自启，且**操作不卡、无控制台弹窗** | 安装包真机安装 + 一轮交互实测 | ✅ 2026-12-21 维护者真机复验完成 |
| 4 | **可发布**：GitHub Releases 有 release（带产物），与 CHANGELOG、release notes 对应 | GitHub Releases 列表 | ✅ v1.0.1（安装包 + 绿色版 + Linux 包 + sha256） |
| 5 | **可协作**：main 永远绿，改动经 CI 把关（默认直接提交 main，必要时短命分支），issue 记录真机取证任务 | GitHub Actions / issue 列表 | ✅ CI 覆盖 test、clippy、守卫与桌面构建；模板在 `.github/`；`main` 已开启分支保护 |

明确**不在 V1 内**：风扇/水泵/RGB、固件刷写、在线驱动市场、插件沙箱与签名、多语言 UI。

### 4.1 V1 之后：靠社区补齐的部分

第三台设备 / 更多协议族不是 V1 门槛。公开发布后按两条走：

- 在 GitHub Issues 提设备取证任务，写清"我们需要的接口形态"（HID / Serial / 别家 bulk
  各自怎么取证）；任何人按 [SOP-add-device.md](SOP-add-device.md) 跑通一台，就等于补一条
  `docs/protocol-*.md` + 一个 `plugins/<vendor>.<name>/`；
- 平台承诺不变：插件契约与 `crates/` 的零设备知识由 CI 守住，社区驱动与官方示例走同一条路。

同期还要补的前置条件（对外大规模收驱动前必须做）：插件签名 / 沙箱 / 权限声明，
以及 `verified` 的"项目方授予"机制（硬规则 1 的落地缺口，ADR 0014 已记）。

## 5. 当前战线

### A. 1.0.1 的六项收尾（已完成）

1. **渲染热路径** —— [canvas.rs](../crates/gm-render/src/canvas.rs) 的 `fill_rect` /
   `fill_round_rect` / `stroke_round_rect` 改用快速路径，只在圆角算 SDF；新增旧算法对照
   测试与 `crates/gm-render/examples/render_bench.rs` 基准。480×480 q82 的 mock 基准：
   `pixel` 约 61 → 8 ms，`dashboard` 约 19 → 13 ms。
2. **Windows 真机复验** —— 2026-12-21 完成，V1 条件 3 闭合（详见 §3、§5.C）。
3. **sidecar 错误码** —— `not_ready` / `already_known` 按协议文档 §6 往返映射，
   `not_ready` 附带可选 `device` / `state` 字段，未知 code 仍降级 `Driver`（旧问题 #9）。
4. **CLI 拆模块** —— `crates/cooler-cli/src/main.rs` 从 2,331 行拆到 118 行，按子命令
   分成 16 个模块；行为与输出不变，仍不引入 clap（旧问题 #6）。
5. **版本同步守卫** —— 新增 `scripts/check-versions.sh`，CI 与打包脚本都调用。
6. **迁移到 GitHub** —— 删除 Forgejo 工作流/模板与文档引用；CI、issue/PR 模板、发布
   改到 GitHub；`origin` 指向 GitHub。

### B. 真机推流基线（2026-12-06）

插件装进用户插件目录后 `cooler list` 以 High 认领；CLI 与桌面端各跑通一次
「启动 → 推流 → 停止」。持续 480 帧 / 35.3 s ≈ 13.6 fps（配置 24 fps 未达标）；
当时的基准显示瓶颈在 `gm-render` 渲染而不是管道。1.0.1 的快速路径已把 mock 渲染
成本降了一个数量级，**下一次真机长稳推流要补 24 fps 记录**。

### C. Tauri 桌面端与 Windows 安装包

- 新 GUI：`apps/desktop/`（Tauri 2 + 零依赖 TypeScript + Vite），四页、实时预览、真实指标、
  运行时子进程、登录自启；`crates/` 仍与 GUI 工具链无关（独立 workspace）。
- 安装包：自带 NSIS 脚本（中文、按用户安装、WebView2 兜底、卸载项、可选自启），
  由 `scripts/package-desktop.sh` 在 Linux 上交叉构建；打包脚本断言 GUI 里嵌了
  Vite 入口，防止再发 dev 构建。
- **2026-12-09 首次真机安装**成功，同时暴露操作迟滞与每秒控制台弹窗；根因是 UI 线程
  被占住（指标同步采样、Tauri 同步命令、每秒重算预览）。修复为后台采样线程 +
  阻塞线程池 + 子进程一律 `CREATE_NO_WINDOW` + 预览降到 1 fps。
- **2026-12-21 维护者完成本版真机复验**：安装、打开工作台、指标与预览、切页与设置、
  启停推流全程无控制台弹窗，操作顺滑；条件 3 闭合。

### D. 公共市场客户端（2026-12-21 接通）

- **社区页**：目录按主题/场景/驱动筛选，支持搜索、游标分页、详情、来源/版本/平台/
  API 兼容性/包大小/摘要展示与预览图；无服务时显示错误与重试，不影响本地能力。
- **下载与校验**：Rust 侧用后台任务下载到用户插件目录的 `.gm-staging/downloads/`，
  校验 `packageSize` 与 `sha256`；前端只传资源标识，不接收任意 URL 或落盘路径。
- **本地校验与安装**：重新解析 `plugin.toml` 核对 id/version/kind/apiVersion；拒绝
  越界路径、反斜杠、符号链接/特殊文件、加密条目、大小写重名与主题/场景包里的可执行
  文件；暂存校验通过后原子替换旧版本，失败恢复备份；驱动安装需确认且推流中禁止热替换。
- **源配置**：默认 `https://g-master.teacross.cc/v1/market`，
  `GMASTER_MARKET_URL` 可覆盖，设为空字符串表示禁用。浏览器 mock 目录标 `DEMO`，
  下载/安装直接报错。

### E. 公开发布之后：第三台设备与社区驱动

第三台设备不作为 V1 门槛。公开后按 [SOP-add-device.md](SOP-add-device.md) 由社区补：
取证 → `cooler plugin new` → 三级验证，每台产出一份 `docs/protocol-*.md` +
一个 `plugins/<vendor>.<name>/`。GitHub Issues 继续跟踪接口形态。

## 6. 问题与优先级

| 级别 | 问题 | 状态 / 为什么现在做 |
|---|---|---|
| ~~P1~~ | ~~真机吞吐受 `gm-render` 逐像素 SDF 拖累~~ | ✅ 1.0.1 修复；mock 基准 `pixel` 61→8 ms。真机 10 分钟 24 fps 记录仍待补 |
| ~~P1~~ | ~~sidecar `not_ready` 被解成 `Driver`（旧 #9）~~ | ✅ 1.0.1 修复：错误码往返测试覆盖全部 code |
| ~~P1~~ | ~~`cooler-cli/src/main.rs` 约 2,300 行（旧 #6）~~ | ✅ 1.0.1 拆为 16 个模块，main.rs 118 行 |
| ~~P1~~ | ~~`plugin.toml` 版本与 workspace 手动同步~~ | ✅ 1.0.1 加 `scripts/check-versions.sh`，CI 与打包都跑 |
| **P1** | 真机 10 分钟 24 fps 连续推流记录 | 渲染成本已降下来；还缺一份真机长稳数据 |
| **P1** | Tauri 前端无自动化 UI 测试 | 仍只有 `tsc` + 构建 + 人工截图；关键交互靠手测 |
| **P1** | 清单最高只能声明 `high`；"项目方授予 verified"没有机制 | 硬规则 1 的落地缺口（ADR 0014 已记） |
| ~~P1~~ | ~~公共市场客户端尚未接通~~ | ✅ 2026-12-21 接通：社区页、下载/校验、安装/回滚闭环；服务端 v0.1 已部署到 `g-master.teacross.cc`（API `/v1/market`，网页 `/market`） |
| **P2** | 单设备自动挑选、keepalive 1 s 未实测 | 真机多设备阶段 |
| **P2** | 插件无签名/沙箱/权限声明 | 对外接受社区驱动前的前置条件 |
| **P2** | 控制台仍无鉴权（已有 Host/Origin 守卫，挡 rebinding 与跨站写入） | 对外暴露到非回环地址前必须加认证（见 `SECURITY.md`） |
| **P2** | 桌面端 CSP 已从 `null` 改为白名单策略 | 真机启动已确认界面、预览、IPC 正常；后续改动继续回归 |
| **P2** | 第三台设备 / 第二种通信方案 | V1 之后由社区按 SOP 补 |
| ~~P2~~ | ~~GitHub `main` 分支保护尚未开启~~ | ✅ 1.0.1 迁移时开启：要求 `check` 与 `desktop-ui`，禁止 force push 与删除 |

## 7. 下一步（按顺序，含验收）

1. **真机 24 fps 长稳记录**（P1）——连续推流 10 分钟，记录实际 fps；验收：稳定 ≥24 fps，
   且与 1.0.1 的渲染基准对照。
2. **桌面端 UI 自动化**（P1）——至少覆盖启动、切页、场景切换、启停推流的冒烟流程。
3. **插件签名 / 沙箱 / 权限声明**与 `verified` 授予机制（P2，社区驱动前置）。
4. **第三台设备**（社区，GitHub Issues 跟踪）——按 SOP 取证并新增协议文档与插件。
5. **真机多设备并发**与 keepalive 1 s 实测（P2）。
6. **社区市场端到端复验**——公开目录已预置 3 个驱动；需要在 Windows 真机走完
   安装新版工作台 → 社区页下载 → 校验 → 安装 → 设备识别的完整流程，并补一个主题
   的投稿 → 审核 → 客户端安装闭环。
## 8. 仓库与协作约定

- 仓库以 `https://github.com/arthurfrisk01-bit/G-Master` 为准，`main` 是唯一发布分支；
  旧的自托管站点（Forgejo / `git.teacross.cc`）已退役，不再作为发布或协作入口；
- CI 运行在 GitHub Actions：test、clippy（Linux + Windows 目标）、平台守卫、版本同步、
  桌面端类型检查与构建。push/PR 都会触发；`main` 已开启分支保护，要求 `check` 与
  `desktop-ui` 通过，禁止 force push 与删除；
- issue / PR 模板在 `.github/`；真机取证任务用 issue 跟踪，结论写进
  `docs/protocol-<name>.md`，大文件不进仓库；
- 发版：`Cargo.toml` → `CHANGELOG` → `release-notes` → `scripts/package.sh` →
  `scripts/package-desktop.sh` → tag → GitHub Release（产物挂安装包 / 绿色版 / 源码包 +
  sha256）。版本同步由 `scripts/check-versions.sh` 兜底。

## 9. 变更记录

| 日期 | 变化 |
|---|---|
| 2026-12-22 | **发布 v1.2.0（V3 桌面工作台）**。桌面端重做为系统状态 / 硬件配置 / 社区浏览器 / 全局设置，按设备保存独立配置，启动后自动推流并在异常退出后重试，驱动安装前后暂停与恢复推流；Windows 温度支持 ADL PMLog、LHM/OHM WMI 与可选本机采集进程；配置写入更安全，安装 / 卸载不再按进程名强杀。交接记录覆盖单台设备 150 帧推流与工作台启停，多设备并行与全新系统安装待补测。 |
| 2026-12-22 | **随包新增 TCOMAS CF500（FLW 星珀）驱动插件**。仅 Windows，协议来自真机抓包与官方应用逆向；当前 `confidence = "medium"`、`unverified = true`，真机回归待补。 |
| 2026-12-21 | **发布 v1.1.0（预发布，社区市场版本）**。桌面端新增社区浏览器与下载/校验/安装闭环；公共市场服务端 v0.1 上线；市场目录预置 `deepcool.spartacus`、`deepcool.assassin-v`（Windows x64）与 `acme.sidecar`（Linux x64）三个驱动包。该版本待 Windows 真机复验社区流程。 |
| 2026-12-21 | **公共市场客户端接通**。桌面端新增“社区”页：目录浏览/搜索/分页、详情与预览、后台下载、包大小与 SHA-256 校验、清单/路径/类型本地校验、暂存与原子安装/回滚；驱动安装需确认且推流中不热替换；源可用 `GMASTER_MARKET_URL` 覆盖或禁用。`apps/desktop` 新增 11 个单元/联调测试（含本地 mock 市场的下载→校验→安装闭环）。 |
| 2026-12-21 | **公共市场服务端 v0.1 上线**。部署到 `g-master.teacross.cc`：API `/v1/market`、网页 `/market`；nginx 反代 `127.0.0.1:18092`，systemd `gm-market` 自启，Let's Encrypt 证书已签发，公开健康检查与管理端鉴权已验。客户端 V3 社区页与安装闭环仍未接通。 |
| 2026-12-21 | **公共市场服务端 v0.1 备好**。新增独立 workspace `services/market/`：目录/详情/下载/预览 API、发布者令牌投稿、人工审核与 yank、静态浏览/投稿/管理页、nginx/systemd/安装脚本；路由规划为 `g-master.teacross.cc/v1/market`（网页 `/market`）。契约与部署见 `docs/marketplace.md`。尚未生产部署，客户端社区页未接通。 |
| 2026-12-21 | **V1 完成并发布 `v1.0.1`**。Windows 安装包真机复验通过（操作顺滑、无控制台弹窗）；`gm-render` 渲染热路径改为按行直填 + 圆角 SDF（mock `pixel` 61→8 ms）；sidecar 错误码修正；`cooler-cli` 拆成 16 个模块；新增版本同步守卫；仓库、CI、模板、发布渠道从 Forgejo 迁到 GitHub，并开启 `main` 分支保护（要求 `check` 与 `desktop-ui`）；删除 Forgejo 工作流、模板与旧站点链接 |
| 2026-12-09 | **首次公开发布 `v1.0.0-alpha`**。公开前完成：仓库整理（`NOTICE` / `CONTRIBUTING`（DCO，无 CLA）/ `SECURITY` / `TRADEMARK`）、`cooler web` 的 Host/Origin 守卫、桌面端 CSP 白名单、证据日志与文档脱敏；许可证定为 `GPL-3.0-or-later` + GPLv3 §7(b) 署名条款，文档 CC BY 4.0，驱动骨架 MIT-0。历史重写为单条提交，本版即首个公开提交。同批删掉旧 Win32 工作台（`cooler gui`，约 4.9k 行）与取证期的一次性脚本、未引用素材 |

### 2026-12-09 之前（开发期，未公开）

| 阶段 | 内容 |
|---|---|
| M0–M1 | 第一台真机 SPARTACUS（L086）点亮；`DeviceManager` 状态机、`DisplayDriver` 契约、能力模型、mock 驱动 |
| M2 | 首个真实驱动以插件形式稳定显示；定位吞吐瓶颈为渲染+编码（62 ms/帧），24 fps 目标转为 P1 |
| M3 | 第二台真机 ASSASSIN V VISION（H623，480×854 竖屏）接入，独立插件 + 协议文档 + 180° 旋转 |
| M4–M5 | 渲染引擎、真实指标（Linux `/proc` + hwmon + `nvidia-smi`，Windows `GetSystemTimes` 等）、本地 JSON 控制台、Tauri 桌面端与 NSIS 安装包 |
| M6 | 插件基础：清单、内容包、驱动 sidecar 协议 v1；示例驱动外部化（ADR 0014） |
| 治理 | CI（test + clippy Linux/Windows + 平台守卫）、分支保护、issue/PR 模板、设备接入 SOP v1.0 |
