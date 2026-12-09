# ADR 0015：桌面 GUI 换成 Tauri，安装包用自带 NSIS 在 Linux 上交叉构建

- 状态：已接受
- 日期：2026-12-08
- 相关：[架构 §12](../architecture.md)、[ADR 0014](0014-bundled-driver-as-sidecar.md)、[SOP-add-device](../SOP-add-device.md)

## 背景

插件化之前，Windows 唯一的产品界面是 `cooler gui`：Win32 + GDI+ 手绘的无边框窗口，
约 4,900 行 FFI/绘制代码。它证明了三件事——真实指标能进界面、`gm-render` 能实时预览、
运行时子进程能被控制——但也把成本写在了明面上：

- 每个控件（下拉、滚动、文本换行、悬停、缩放）都要自己实现；
- 界面与 CLI 绑在同一个二进制里，`crates/` 的构建因此带上 Win32 目标；
- 没有安装包：用户拿到的是 `dist/` 里的 tar.gz，Windows 用户要自己解压、自己建快捷方式；
- V1 条件 4 要求的“原生工作台 + 安装包/登录自启”只完成了前半句。

用户要求“尽快获得一个接近成品的 Windows 安装包，安装后是接近成品的 GUI（使用 Tauri）”。
这同时改变了 UI 技术栈和交付形态，需要一条 ADR 把边界写清楚，避免下一个人再走回手绘控件。

## 决策

### 1. 桌面 GUI 用 Tauri 2，放在 `apps/desktop/`

```text
apps/desktop/                     # 独立 pnpm 项目 + 独立 Cargo workspace
  index.html  src/                # 静态 TypeScript + Vite，无 UI 框架
  src-tauri/                      # gm-desktop：Tauri 壳
    src/main.rs  state.rs  commands.rs  autostart.rs
  installer/installer.nsi         # 自带 NSIS 脚本（中文、按用户安装）
```

- 前端是零运行时依赖的 TypeScript：`invoke` 通过 `withGlobalTauri` 暴露的
  `window.__TAURI__.core` 调用，不引入 React/Vue，也不引入 `@tauri-apps/api`。
- Rust 侧只是一层壳：`gm-host` 装载配置与插件，`gm-render` 出预览帧，
  `gm-metrics` 出真实指标，推流仍交给 `cooler runtime` 子进程。宿主与协议一行没变。
- 无边框窗口由前端自绘标题栏，最小化/最大化/关闭/拖动四个命令走 Tauri `Window`，
  不申请额外 capability。
- 浏览器里直接打开 `pnpm dev` 会进入 mock 模式（数据全部标 `DEMO`、设备列表为空），
  只用于布局评审，**不作为任何能力证据**。

### 2. 安装包：NSIS，按用户安装，不依赖 Tauri bundler

Tauri 官方的 `--bundles nsis` 在 Linux 上会去 GitHub 下载 `nsis_tauri_utils`
并写 `$HOME` 缓存；本机缓存只读且该下载不稳定。与其把发布链路绑在一个网络请求上，
不如直接用系统 NSIS：

- 安装到 `%LOCALAPPDATA%\G-Master`，`RequestExecutionLevel user`，全程不需要管理员；
- 安装 `g-master.exe`（GUI）、`cooler.exe`（运行时/CLI）、`plugins/`、`docs/`；
- 检测 WebView2 Evergreen，缺失时静默运行随包的 `MicrosoftEdgeWebview2Setup.exe`；
- 快捷方式、卸载项（HKCU）、可选桌面图标、可选登录自启（计划任务 `G-Master Desktop`）；
- 卸载保留用户配置与用户插件目录，只删安装目录内的文件。

构建在 Linux 上完成：`cargo-xwin` + MSVC 目标 + 自带 LLVM（`clang-cl`/`lld-link`/`llvm-rc`）
+ `makensis`。工具全部在 `.tools/`（已忽略），`scripts/package-desktop.sh` 一条命令产出
`G-Master-<version>-Setup-x64.exe`。

### 3. Win32 工作台退役

`cooler gui` 的 Win32 实现（`crates/cooler-cli/src/gui/`）在 Tauri 版功能对齐后删除，
避免两个 GUI 两套维护。**已于 1.0.0-alpha 执行**：模块、`cooler gui` 子命令与对应的评审截图
（`docs/images/workbench-*.png`）一并移除。CLI 保留 `cooler runtime`、`preview`、`plugin` 等无界面命令。

## 后果

**正面**

- 界面迭代成本从“改 GDI+ 绘制”降到“改 HTML/CSS”；四页布局、悬停、滚动、缩放由
  WebView 负责。
- `crates/` 重新与 GUI 工具链无关；`cargo test --workspace` 不需要 WebView 依赖。
- 安装包可复现、可按用户安装、可卸载；发布不再要求 Windows 构建机。

**代价与约束**

- 引入 WebView2 运行时依赖（Windows 10/11 绝大多数已预装；安装包会兜底）。
- `apps/desktop` 是独立 workspace：根 `cargo test/clippy` 不覆盖它，需要单独的构建检查；
  前端有 `tsc --noEmit` 与 `vite build` 两道静态门。
- 交叉构建被 Tauri 官方标注为 experimental：签名、部分 Windows 特有打包能力仍要求在
  Windows 主机上做。首版发布不签名，安装包哈希随 release 公布。
- 前端 mock 模式是评审工具，不能被当成“已支持某设备”的证据（硬规则 1 不变）。

## 备选方案

| 方案 | 为什么不选 |
|---|---|
| 继续 Win32 + GDI+ | 控件与安装包都要自己写；人力成本已经证明不划算 |
| egui / Slint 等 Rust 原生 UI | 二进制小、无 WebView，但中文排版、滚动与主题表现要重新踩坑，且远离“接近成品”的视觉要求 |
| 只做 Web 控制台 | 无法登录自启、无桌面集成，不满足 V1 条件 4 |
| Electron | 安装包大一个数量级，与“驱动/运行时都用 Rust”的栈不一致 |
