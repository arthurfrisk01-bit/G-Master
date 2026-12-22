# 桌面工作台（Tauri）

G-Master 的 Windows 桌面端：面板预览、真实指标、场景切换、设备与插件诊断、运行时控制。
技术栈与原因见 [ADR 0015](decisions/0015-tauri-desktop-and-installer.md)。

## 安装

从 [GitHub Releases](https://github.com/arthurfrisk01-bit/G-Master/releases) 下载 `G-Master-<version>-Setup-x64.exe`，双击安装：

- 按当前用户安装到 `%LOCALAPPDATA%\G-Master`，不需要管理员权限；
- 自动检测 WebView2，缺失时静默安装随包运行时；
- 安装目录下 `bin\g-master.exe`（工作台）与 `bin\cooler.exe`（运行时 / CLI），插件在 `plugins\`；
- 可选桌面快捷方式、可选登录自启（计划任务 `G-Master Desktop`）；
- 卸载保留用户配置与用户插件目录。

安装包之外的另一种形态是 `G-Master-<version>-windows-x64.zip`（绿色版，解压即用）。

## 工作台

| 页面 | 内容 |
|---|---|
| 系统状态 | CPU、GPU、内存、性能趋势、设备匹配与推流状态 |
| 硬件配置 | 选择设备或本地预览，切换场景与主题，调整帧率与 JPEG 画质，应用或撤销更改 |
| 社区浏览器 | 浏览、下载、校验和安装驱动、主题与场景 |
| 全局设置 | JPEG 画质、深色模式、登录自启、目录、运行时日志与版本信息 |

启动前退出占用目标设备的厂商控制界面。启动工作台后自动尝试推流，运行时异常退出后约 5 秒重试。
手动停止后，本次会话保持停止，直到再次点击启动。退出工作台会结束子进程。
预览不会修改设备；点击应用后，所有推流设备使用同一套显示设置。实际帧率受设备上限和传输速度限制。

## 数据从哪来

- 预览与推流共用 `gm-render` 的同一套场景与主题；
- 指标来自 `gm-metrics`（Windows：`GetSystemTimes` / `GlobalMemoryStatusEx` / `GetIfTable2`）；
  Windows 温度来源与验证方法见下文；
- 设备与驱动来自 `gm-host` + `gm-usb` 与 `plugins/` 下的 sidecar；
- 社区目录来自公共市场 API（默认 `https://g-master.teacross.cc/v1/market`，可用
  `GMASTER_MARKET_URL` 覆盖；留空禁用）。网络请求、下载、SHA-256 与包内路径/清单校验
  都在 Rust 侧完成，前端只传资源标识、只接收受控的 JSON 与 `data:` 图片；
  详细契约与命令见 [marketplace.md](marketplace.md)。驱动安装前必须由用户明确确认，
  推流运行中不热替换驱动；安装主题/场景后刷新本地目录，不会自动改变正在推流的内容；
- 推流由 `cooler runtime` 子进程执行，界面只做启动/停止与日志展示——和 CLI 是同一条路径。

## Windows 独立测温

默认无需启动散热器厂商软件。支持 ADL PMLog 的 AMD 显卡可直接从显卡驱动读取温度。
CPU 测温可使用独立采集脚本或 WMI。G-Master 不会自动安装内核驱动。
缺少温度读数时仍可推流，系统 ACPI 热区不会被当作 CPU 温度。

**独立采集（Windows x64）**：安装 [PawnIO 签名版](https://pawnio.eu/)，在安装目录打开管理员 Windows PowerShell 5.1，
运行 `powershell.exe -NoProfile -File .\docs\Start-CpuSensor.ps1`。安装时需勾选文档组件。
首次运行下载并核验 LibreHardwareMonitor 0.9.6，缓存于 `%ProgramFiles%\G-Master-CPU-0.9.6`。
保持该窗口运行，桌面端和插件无需管理员权限。按 Ctrl+C 停止，重新登录后需再次启动。
采集器只共享当前会话中的温度和时间戳，超过 6 秒的样本会被丢弃。卸载应用不会移除 PawnIO 和该缓存。

**已有 WMI 数据源时**，可以跳过上述步骤。

1. 启动支持 WMI 的 LibreHardwareMonitor 或 OpenHardwareMonitor，启用 CPU 监测。
   部分硬件需要管理员权限或额外驱动（如 PawnIO）。先确认监测软件本身显示 CPU 温度。
2. 用运行 G-Master 的普通用户打开 Windows PowerShell，检查相同权限下能否读取传感器。
   以下命令使用 LibreHardwareMonitor 命名空间，另一种提供程序请换成 `root\OpenHardwareMonitor`。

   ```powershell
   Get-CimInstance -Namespace root\LibreHardwareMonitor -ClassName Sensor -Filter "SensorType='Temperature'" |
     Where-Object { $_.Identifier -match '^/(intelcpu|amdcpu)/' } |
     Select-Object Name, Value, Identifier
   ```

3. 确认 Package、Tctl、Tdie 或核心温度有有效数值。若命名空间或类不存在，
   请检查该版本是否发布 WMI 数据。仅安装驱动或监测软件界面能显示温度，均不足以确认兼容性。
   保持提供程序运行，需要开机自动测温时也要让它随系统启动。
4. 验证独立运行时，确保启动 G-Master 的环境未设置 `GMASTER_SENSOR_PORT_FILE`，
   退出厂商软件及其传感器服务，再观察仪表盘温度和推流帧计数是否持续更新。
   该变量仅用于显式指定可选的本机传感器服务端口描述文件。

## 从源码构建

前端（零运行时依赖，Vite + TypeScript）：

```bash
pnpm --dir apps/desktop install
pnpm --dir apps/desktop build
pnpm --dir apps/desktop dev      # 浏览器预览（mock 数据，只用于评审布局）
```

### Windows 本机验证

先安装上面的前端依赖，解压 x64 版 w64devkit。在仓库根目录打开 PowerShell，
将示例路径换成实际的工具目录。这里需要 GNU **宿主**工具链，因为构建脚本也会在本机运行。

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal --component clippy
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
./scripts/check-windows-gnu.ps1 -ToolBin C:\tools\w64devkit\bin
```

脚本构建前端，依次运行市场和桌面端测试及 Clippy，再用 `custom-protocol`
生成内嵌前端的调试程序 `target/windows-gnu-check/debug/g-master.exe`。
脚本在退出时恢复工具搜索路径和构建环境。切换链接工具后，建议用
`-TargetDir target/windows-gnu-fresh` 指定一个空目录，避免复用旧的导入库和构建脚本。
默认跳过需要访问公共市场的在线测试。

### 发布安装包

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
- 登录自启使用 `g-master.exe --silent`。窗口隐藏后仍持续推流，再次打开工作台可显示窗口。
