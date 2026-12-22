# Changelog

All notable changes to G-Master. Versions follow [Semantic Versioning](https://semver.org/).

## [1.2.0] - 2026-12-22

### Added

- **V3 桌面工作台**：`系统状态` 页展示 CPU / GPU / 内存、性能趋势、设备匹配与推流状态；
  `硬件配置` 页支持按设备独立保存场景、主题、帧率与 JPEG 画质，并可先本地预览再应用；
  `全局设置` 页保留画质、深色模式、登录自启、目录与运行时日志。
- **独立设备配置**：以序列号（缺失时用 USB 端口路径）的哈希作为设备标识，配置保存在
  `<配置目录>/devices/<key>.toml`，不会因为同一型号多台设备而串配置。
- **自动推流与重试**：工作台启动后自动尝试推流，运行时异常退出约 5 秒后重试；手动停止后
  本次会话保持停止。安装 / 更新驱动前自动暂停推流，完成后按用户意图恢复。
- **Windows 温度采集**：支持 AMD ADL PMLog、LibreHardwareMonitor / OpenHardwareMonitor
  的 WMI 数据源，以及可选的本地传感器 TCP feed。缺少读数时如实显示不可用，不再用
  GPU 温度冒充 CPU 温度，也不把 ACPI 热区当作 CPU 温度。
- **独立 CPU 采集脚本**：`docs/Start-CpuSensor.ps1`（需手动安装签名版 PawnIO）下载并
  校验 LibreHardwareMonitor，通过当前会话共享内存提供 CPU 温度；G-Master 不会自动安装
  内核驱动。
- **TCOMAS CF500（FLW 星珀）驱动插件**：走同一套 sidecar 契约，协议与能力来自真机抓包
  和官方应用逆向；当前 `confidence = "medium"`、`unverified = true`，真机回归待补跑。
- **CLI**：`cooler runtime --device-path` 可指定单个物理端口；目标帧率受设备上报上限约束；
  进度行在帧提交后输出，避免渲染阻塞时提前刷屏。
- **验证脚本**：`scripts/check-windows-gnu.ps1` 在 Windows GNU 宿主工具链下跑市场 / 桌面
  测试、Clippy 和前端内嵌校验。

### Changed

- **配置写入更安全**：每次保存使用独立临时文件，写入失败不再删除最后一份可用的配置；
  Windows 上替换失败也不会先删掉旧配置。
- **安装包**：不再按进程名 `taskkill` 无关的 `g-master.exe` / `cooler.exe`，改为检测目标
  安装目录中的文件是否被占用；卸载同样先提示退出应用。可选复制 `WebView2Loader.dll`。
- **预览**：工作台预览改为 JPEG 并支持画质参数，避免 PNG 编码开销；切换场景 / 主题时丢弃
  过期的异步预览结果。
- **运行时查找**：桌面端只使用安装目录配套的 `cooler` 或显式 `GMASTER_CLI`，不再从 `PATH`
  自动回退到未知二进制。
- **绿色版打包**：Windows 绿色版改用 Python `zipfile` 生成并自检，避免依赖 tar 的 Windows
  路径与权限行为。

### Known limits

- 交接记录中的 Windows 真机验证覆盖单台设备 150 帧推流与工作台启停；多台设备并行、在线
  换驱动全流程、全新系统安装尚未实测。
- 独立 CPU 采集需要用户手动安装 PawnIO 并保持采集窗口运行；重新登录后需再次启动。
- TCOMAS CF500 插件尚未在真机回归，本版不把它当作已验证设备。

## [1.1.0] - 2026-12-21

### Added

- **公共市场服务端 v0.1**（`services/market/`，独立 workspace）：发布
  `https://g-master.teacross.cc/v1/market` 的目录/详情/下载/预览 API、发布者令牌
  投稿、人工审核与 yank，以及浏览 / 投稿 / 管理网页；nginx、systemd、安装与打包
  脚本随附。契约与部署见 [docs/marketplace.md](docs/marketplace.md)。
- **公共市场客户端**（`apps/desktop/`）：新增“社区”页，支持主题/场景/驱动的目录
  浏览、搜索、分页、详情与预览；Rust 侧后台下载并校验 `packageSize` / `sha256`，
  重新解析清单核对 id/version/kind/apiVersion，拒绝越界路径与数据包中的可执行文件，
  暂存校验通过后原子安装并保留失败回滚；驱动安装需用户确认，推流运行中不热替换。
  默认连接 `https://g-master.teacross.cc/v1/market`，可用 `GMASTER_MARKET_URL`
  覆盖或禁用。

## [1.0.1] - 2026-12-21

V1 正式版。Windows 安装包完成真机复验，V1 的五条退出条件全部满足；仓库、CI 与发布
渠道迁移到 GitHub。

### Highlights

- **渲染热路径**：`gm-render` 的矩形与圆角矩形填充改为按行直填，只在圆角区域计算
  SDF。480×480 的 mock 渲染 + JPEG 编码从约 61 ms/帧降到约 8 ms/帧（`pixel`），
  `dashboard` 从约 19 ms 降到约 13 ms；像素输出不变。
- **Windows 真机复验完成（2026-12-21）**：安装、工作台交互、指标与预览、场景/设置
  切换、推流启停全程无控制台弹窗、操作顺滑。
- **sidecar 错误码**：`not_ready` 与 `already_known` 按协议文档 §6 往返映射，不再被
  降级成 `Driver`。
- **CLI 拆分**：`cooler-cli` 的 2,331 行 `main.rs` 拆成按子命令组织的模块，命令与
  输出保持不变，仍然不依赖 clap。
- **版本同步守卫**：新增 `scripts/check-versions.sh`，CI 与打包脚本校验 workspace、
  随包插件清单和桌面端版本一致。
- **仓库迁移**：移除 Forgejo 工作流与文档引用，CI 改用 GitHub Actions，issue/PR
  模板与发布渠道迁移到 GitHub。

### Known limits

- 真机吞吐基准与 10 分钟连续推流的 24 fps 记录仍以真机实测为准；本版完成了渲染热路径
  优化，但没有把 mock 基准当作真机承诺。
- 插件沙箱/签名/权限声明、安装包代码签名、拖拽式布局编辑器、真机多设备并发仍未做。
- 风扇 / 水泵 / RGB 不在 V1 范围。

## [1.0.0-alpha] - 2026-12-09

首次公开发布。alpha 阶段：能用，但接口与配置格式仍可能变，真机覆盖两台设备。
功能清单、真机证据与已知限制见 [release notes](docs/release-notes-1.0.0-alpha.md)。

### What is in it

- **Platform core** (`gm-core` / `gm-runtime` / `gm-render` / `gm-metrics` / `gm-config` /
  `gm-plugin` / `gm-sidecar` / `gm-usb` / `gm-web` / `gm-host` / `gm-json` / `gm-log`):
  device model and capability model, per-device worker with bounded queue and isolation,
  deterministic render engine, real system metrics for Linux and Windows, plugin
  discovery, stdio sidecar driver protocol v1, local JSON console.
- **Two real drivers, both external**: DeepCool SPARTACUS (L086) and DeepCool ASSASSIN V
  VISION (H623, 480x854 portrait, 180-degree mount handled in the plugin). They ship as
  sidecar plugins under `plugins/` and use the same manifest + protocol as any third-party
  driver; `crates/` contains no product knowledge and CI enforces that.
- **Command line** `cooler`: `doctor`, `list`, `runtime`, `studio`, `web`, `plugin new`,
  `plugin probe`, `config`, `selftest`.
- **Desktop workbench** (`apps/desktop/`, Tauri 2 + TypeScript + Vite): four pages, live
  preview, real metrics, runtime start/stop, login autostart, single instance, and an NSIS
  installer built on Linux for Windows (per-user install, WebView2 bootstrapper).
- **Docs**: architecture and invariants, device onboarding SOP with three verification
  levels, sidecar protocol v1, per-device protocol records, 15 ADRs.

### Removed

- The legacy Win32/GDI+ workbench (`cooler gui`). The Tauri app is the only desktop
  surface now; keeping a second hand-drawn GUI meant two implementations to maintain.
  The module (about 4.9k lines), the subcommand and its review screenshots are gone.

### Known limits

- Throughput is ~13.6 fps on real hardware against a 24 fps target; the bottleneck is
  per-pixel rendering and encoding in `gm-render`.
- The Windows installer works but the interaction latency / console-window fixes are not
  yet re-verified on hardware.
- No plugin sandbox, signing or permission declarations; no installer code signing.
- Multi-device concurrency is covered by mock tests only; fan, pump and RGB are out of scope.

### License

- Code: `GPL-3.0-or-later` with GPLv3 §7(b) attribution terms
  (`LICENSE-ADDITIONAL-TERMS.md`); derivative works stay open and keep "based on G-Master".
- Docs: CC BY 4.0 (`docs/LICENSE-DOCS.md`). Plugin skeletons and examples: MIT-0.
- Name and logo are not licensed: forks rename, see `TRADEMARK.md`.
