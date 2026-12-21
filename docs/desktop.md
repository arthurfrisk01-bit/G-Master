# 桌面工作台（Tauri）

G-Master 的 Windows 桌面端：面板预览、真实指标、场景切换、设备与插件诊断、运行时控制。
技术栈与原因见 [ADR 0015](decisions/0015-tauri-desktop-and-installer.md)。

![概览](images/desktop-overview.png)

> 布局评审截图来自浏览器 mock 模式（数据标 `DEMO`）。下面这张是 **Linux 上真实运行**
> 的窗口（WebKitGTK + 真实 `/proc` 指标 + `gm-render` 预览），用于验证壳与引擎的接线：
> `apps/desktop` 在 Linux 上 `--selftest` 会依次渲染六个场景、采样指标并拉起
> `cooler runtime` 子进程（无设备时如实报错）。
>
> ![Linux 实跑](images/desktop-live-linux.png)

## 安装

从 [GitHub Releases](https://github.com/arthurfrisk01-bit/G-Master/releases) 下载 `G-Master-<version>-Setup-x64.exe`，双击安装：

- 按当前用户安装到 `%LOCALAPPDATA%\G-Master`，不需要管理员权限；
- 自动检测 WebView2，缺失时静默安装随包运行时；
- 安装目录下 `bin\g-master.exe`（工作台）与 `bin\cooler.exe`（运行时 / CLI），插件在 `plugins\`；
- 可选桌面快捷方式、可选登录自启（计划任务 `G-Master Desktop`）；
- 卸载保留用户配置与用户插件目录。

安装包之外的另一种形态是 `G-Master-<version>-windows-x64.zip`（绿色版，解压即用）。

## 五个页面

| 页面 | 内容 |
|---|---|
| **概览** | 面板实时预览（`gm-render` 逐帧渲染）、CPU/GPU/内存/风扇/网络、驱动与设备计数、一键启停推流 |
| **场景** | 六个内置场景 + 主题切换，缩略图由同一渲染引擎生成，点击即应用 |
| **设备** | USB 枚举、驱动认领与置信度、插件目录、插件错误诊断 |
| **社区** | 浏览 / 搜索社区主题、场景与驱动插件；查看来源、版本、兼容性、包大小与安装状态；下载、校验并安装到用户插件目录 |
| **设置** | 场景/主题/帧率/画质/分辨率、登录自启、配置与插件目录、运行时日志、版本信息 |

![场景](images/desktop-scenes.png)
![设备](images/desktop-devices.png)
![设置](images/desktop-settings.png)

## 数据从哪来

- 预览与推流共用 `gm-render` 的同一套场景与主题；
- 指标来自 `gm-metrics`（Windows：`GetSystemTimes` / `GlobalMemoryStatusEx` / `GetIfTable2`）；
  没有传感器时界面明确标 `DEMO`，不冒充真实数据；
- 设备与驱动来自 `gm-host` + `gm-usb` 与 `plugins/` 下的 sidecar；
- 社区目录来自公共市场 API（默认 `https://g-master.teacross.cc/v1/market`，可用
  `GMASTER_MARKET_URL` 覆盖；空前禁用）。网络请求、下载、SHA-256 与包内路径/清单校验
  都在 Rust 侧完成，前端只传资源标识、只接收受控的 JSON 与 `data:` 图片；
  详细契约与命令见 [marketplace.md](marketplace.md)。驱动安装前必须由用户明确确认，
  推流运行中不热替换驱动；安装主题/场景后刷新本地目录，不会自动改变正在推流的内容；
- 推流由 `cooler runtime` 子进程执行，界面只做启动/停止与日志展示——和 CLI 是同一条路径。

## 从源码构建

前端（零运行时依赖，Vite + TypeScript）：

```bash
pnpm --dir apps/desktop install
pnpm --dir apps/desktop build
pnpm --dir apps/desktop dev      # 浏览器预览（mock 数据，只用于评审布局）
```

Windows 安装包（在 Linux 上交叉构建，工具在 `.tools/`，不入库）：

```bash
./scripts/package-desktop.sh
# -> dist/G-Master-<version>-Setup-x64.exe
# -> dist/G-Master-<version>-windows-x64.zip
```

脚本做的事：`pnpm build` → `cargo xwin build`（GUI + CLI，MSVC 目标）→
`bundle-plugins.sh` 打 sidecar → 收集文档与 WebView2 引导器 → `makensis` 生成安装包。

> **GUI 必须带 `--features custom-protocol`。** Tauri 的 `dev` 标志就是
> “没有开 custom-protocol”（见 `tauri/build.rs`）：不带这个 feature 编出来的 exe
> 不会把 `dist/` 嵌进去，运行时去连 `http://localhost:1420`，装到用户机器上只会看到
> “localhost 拒绝连接”。`package-desktop.sh` 已经带上，并在打包前断言 exe 里确实有
> Vite 产物（`dist/assets/index-*.js` 的文件名），防止再发一次 dev 构建。
> 手动交叉编译时也要加：`cargo xwin build --release --features custom-protocol --manifest-path apps/desktop/src-tauri/Cargo.toml`。

## 已知边界

- 交叉构建被 Tauri 标注为 experimental；首版未签名，安装包哈希随 release 公布；
- 窗口内容跑在严格 CSP 下（`default-src 'self'`，图片只允许 `data:`/`blob:`，只连 Tauri IPC），
  不加载任何远程资源（社区目录与预览图也由 Rust 获取后经 IPC 传入）；改前端时如果用
  内联脚本或远程字体，会被 CSP 拦掉；
- 浏览器 mock 模式不是能力证据：它永远显示空设备列表，指标标 `DEMO`；
- 社区浏览器在浏览器 mock 模式下显示标 `DEMO` 的演示目录，下载/安装会明确报错，
  不伪造成功；真实安装只在 Tauri 壳里发生；
- 登录自启目前启动的是 `g-master.exe --silent`（窗口隐藏、推流由用户在界面里控制），
  后续版本再补“静默即推流”。
