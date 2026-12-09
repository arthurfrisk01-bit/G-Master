# 使用说明

安装、命令、控制台与插件的完整用法。想知道"现在到哪、下一步做什么"看
[status.md](status.md)；想接新设备看 [SOP-add-device.md](SOP-add-device.md)。

## 安装

需要 Rust 1.80+。Linux x86_64 构建与验证；Windows 用原生窗口 + 系统指标。

Linux / macOS：

```bash
./scripts/install.sh            # 构建 release 并安装到 ~/.local/bin/cooler
./scripts/package.sh            # 生成 dist/g-master-<version>-<target>.tar.gz + sha256
```

Windows（PowerShell，不需要 bash 脚本）：

```powershell
cargo build --release --locked -p cooler-cli
.\target\release\cooler.exe doctor    # 自检
.\target\release\cooler.exe gui       # 原生控制窗口（Win32 + GDI）
.\target\release\cooler.exe runtime   # 渲染并推流到真机
```

没有 Rust 工具链时，解压发布包后把 `bin/cooler` 放进 `PATH` 即可；发布包同时带
README、CHANGELOG、许可证和文档。装好的发行包不需要 `--plugin-dir`：`cooler` 会从自己
旁边的 `../plugins` 加载随包附带的驱动插件，用户插件目录里的同 id 插件优先。

## 命令速查

下列命令用 `cargo run --` 便于直接从源码跑；`./scripts/install.sh` 之后把
`cargo run --` 换成 `cooler` 即可。

```bash
# 无硬件即可跑
cargo test                                             # 全工作区测试（含 doc test 与示例驱动插件）
cargo run -- doctor                                    # 一键自检（配置/插件/渲染/指标/驱动/USB/可写）
cargo run -- web --open                                # Studio 控制台（浏览器实时预览）
cargo run -- config                                    # 查看配置（不存在则用默认值）
cargo run -- config init                               # 生成 ~/.config/g-master/config.toml
cargo run -- config set display.scene clock            # 改默认场景，之后 studio/runtime 生效
cargo run -- runtime --mock                            # 完整运行时链路（无硬件）
cargo run -- runtime --mock --devices 4 --repeat 240   # 多设备并发（无硬件）
cargo run -- studio --out preview.png                  # 渲染预览（无硬件）
cargo run -- studio --scene clock --out preview.jpg    # 换场景，直接出 JPEG
cargo run -- metrics                                   # 真实指标 + 传感器来源
cargo run -- studio --real --out real.png              # 用本机真实指标渲染
cargo run -- runtime --mock --real --render --repeat 48  # 真实指标 → 编码 → 入队 → 提交
cargo run -- runtime --mock --render --repeat 24 --log gm.log  # 推流并写轮转日志

# 旧版桌面工作台（Windows，已被 Tauri 版取代，保留一版）
cargo run -- gui                                              # 概览页
cargo run -- gui --page scenes                                # 场景库
cargo run -- gui --page overview --demo --screenshot workbench.png  # 可复现截图

# 插件
cargo run -- plugin list --plugin-dir docs/examples/plugins     # 发现插件（含驱动的匹配规则）
cargo run -- plugin probe acme.sidecar --plugin-dir docs/examples/plugins  # sidecar 握手/能力体检
cargo run -- plugin new acme.panel --vid 0x2e3c --pid 0x0001 --lang rust   # 新设备插件骨架
cargo run -- studio --plugin-dir docs/examples/plugins --theme acme.synthwave --out theme.png
cargo run -- studio --plugin-dir docs/examples/plugins --scene acme.station --out station.png

# 真机（驱动来自插件；源码运行时先把附带插件的二进制放进 plugins/<id>/bin/）
./scripts/bundle-plugins.sh plugins debug              # 构建附带驱动插件（bin/ 不入库）
cargo run -- list --plugin-dir plugins                 # 枚举 USB，标出认领它的驱动插件
cargo run -- plugin probe <id> --plugin-dir plugins    # 握手/能力体检，不推帧
cargo run -- runtime --plugin-dir plugins              # 驱动插件认领真机，渲染并推流
cargo run -- runtime --plugin-dir plugins --file a.jpg --repeat 240  # 或推一张现成图片
```

`runtime` 会写设备，先退出设备的官方应用（很多设备的官方应用独占 USB）。设备专用诊断
——只读体检、推流、原始字节——在插件自己的可执行文件里，见各插件目录的 README。

## 渲染与场景

`cooler studio` 默认用内置演示数据渲染，无需硬件；`--real` 换成当前主机的真实指标。
内置五个场景：

<p align="center">
  <img src="images/dashboard.png" width="300" alt="dashboard 场景" />
  <img src="images/clock.png" width="300" alt="clock 场景" />
  <br />
  <img src="images/compact.png" width="300" alt="compact 场景" />
  <img src="images/dual.png" width="300" alt="dual 场景" />
</p>

同一份 `Canvas` 可以直接编码成 PNG（预览）或 JPEG（交给驱动插件）。默认画面来自确定性的
演示数据，`--real` 时来自 `gm-metrics`（CPU、温度、内存、网络、GPU/风扇视平台而定）；
`clock` 显示 UTC，时区留给配置层。

## 真实指标

`cooler metrics` 不渲染，只回答"这些数字从哪来"：

```text
$ cooler metrics --watch 2
== G-Master metrics（真实系统指标）==
  [OK] CPU 占用   /proc/stat 聚合
  [OK] CPU 温度   coretemp · Package id 0 · 64.0 C
  [OK] 内存       3.6 / 11.0 GiB（/proc/meminfo）
  [--] 风扇       不可用（未找到对应传感器）
  [OK] 网络       rx 757054350459 / tx 925952580535 字节（/proc/net/dev）
  [OK] 运行时长   18:44:09
  [--] GPU       未检测到可用 GPU 占用率来源（NVIDIA / AMD sysfs / Intel engine）

  [1/2] CPU 6% 64.0C | GPU -- | MEM 3.6/11 GiB | FAN -- | NET ↓0.2 ↑0.2 Mbps | UP 18:44:14
  [2/2] CPU 9% 63.0C | GPU -- | MEM 3.6/11 GiB | FAN -- | NET ↓0.3 ↑0.2 Mbps | UP 18:44:15
```

缺失的传感器不会被编造：`Sample` 里对应字段是 0，诊断输出里是 `[--]`，来源栏写明原因。
GPU 依次尝试 NVIDIA `nvidia-smi`、AMD `gpu_busy_percent`、Intel `engine/rcs0/busy`；
Intel 在多数内核上不暴露占用率，就显示不可用。

## Studio 控制台

`cooler web` 启动一个本地控制台（默认 `http://127.0.0.1:3088`）：浏览器里实时看面板、
真实指标与历史曲线，直接切换场景和主题。界面是三个静态文件编进二进制，无 CDN、无构建步骤；
接口是 JSON。桌面端另有无边框原生工作台，见下一节。

![Studio 控制台](images/studio.png)

```bash
cargo run -- web --open          # 演示数据 + 自动打开浏览器
cargo run -- web --real          # 用本机真实指标
cargo run -- web --port 8080     # 换端口，等价于改配置 [web] bind
```

| 接口 | 说明 |
|---|---|
| `GET /api/status` | 场景、主题、帧数、数据源、指标、历史曲线 |
| `GET /api/metrics` | 指标子集 |
| `GET /api/scenes` | 场景列表与当前值 |
| `GET /api/config` | 生效配置、路径与解析警告 |
| `GET /preview.png` | 最新一帧 PNG |
| `POST /api/scene?name=clock` | 切换场景（立即生效，不落盘） |
| `POST /api/theme?name=midnight` | 切换主题（立即生效，不落盘） |

控制台只预览，**不打开 USB 设备**；真机推流仍然走 `cooler runtime`，避免和官方应用抢设备。
场景/主题的持久化用 `cooler config set`。

控制台**只接受本机来源**：`Host` 必须是回环地址（挡 DNS rebinding），带 `Origin` 且不是回环的
请求一律 403（挡跨站写入）。把 `[web] bind` 显式改到非回环地址时 `Host` 检查会放行，但跨站
`Origin` 仍被挡——真要对外提供服务，请在前面加反向代理与认证，控制台本身没有鉴权。

## 桌面工作台

桌面端是 **Tauri 工作台**（`apps/desktop/`），用安装包装好即用，详见
[desktop.md](desktop.md)。下面保留旧版 `cooler gui` 的说明，直到它被删除。

旧版 `cooler gui` 打开无边框窗口（Windows）：标题栏、侧栏、卡片、图标全部由 Win32 + GDI+ 自绘，
不启动浏览器、不嵌入 WebView、不引入 UI 框架。

四个页面：

- **概览**：实时面板预览 + 真实系统指标 + 当前场景/主题/帧率；
- **场景库**：缩略图由 `gm-render` 现场生成，点击即切换；
- **设备**：USB 枚举、插件认领、`cooler runtime` 的 sidecar 日志；
- **设置**：登录自启、面板主题、配置位置。

窗口本身从不直接打开 USB：`启动推流` 拉起 `cooler runtime` 子进程，停止时一起结束；子进程还会
继承窗口解析出的 `--plugin-dir`，所以窗口看到的驱动和推流用的驱动是同一批。

```bash
cargo run -- gui
cargo run -- gui --page scenes
cargo run -- gui --page overview --demo --screenshot workbench.png   # 与窗口同一条绘制路径
cargo run -- gui --page overview --hover 1180,90                      # 悬停态截图
```

快捷键：`1`–`6` 切场景，空格启停推流，`Tab` 切页，`F5` 重扫设备。窗口使用 DWM 圆角与阴影，
支持拖拽、双击最大化、边缘缩放和高 DPI。`--screenshot` 走的就是窗口本身的渲染器，截图即窗口，
所以评审用的图不需要另开截图工具。

![工作台 · 概览](images/workbench-overview.png)

<p align="center">
  <img src="images/workbench-scenes.png" width="49%" alt="工作台 · 场景库" />
  <img src="images/workbench-settings.png" width="49%" alt="工作台 · 设置" />
</p>

## 插件

插件是数据和清单，不是任意代码。把目录放进插件目录即可被 `cooler` 发现：

```text
~/.local/share/g-master/plugins/acme.synthwave/plugin.toml
```

### 主题包

```toml
id = "acme.synthwave"
name = "Synthwave"
version = "1.0.0"
kind = "theme"
api_version = 1

[theme]
background_top = "#0b0221"
# …共 15 个颜色
```

```bash
cooler plugin list --plugin-dir docs/examples/plugins
cooler studio --plugin-dir docs/examples/plugins --theme acme.synthwave --out synthwave.png
cooler config set display.theme acme.synthwave --plugin-dir docs/examples/plugins
cooler web --plugin-dir docs/examples/plugins   # 主题按钮自动出现
```

<p align="center">
  <img src="images/theme-synthwave.png" width="300" alt="Synthwave 主题预览" />
</p>

### 场景包

场景包可以定义品牌头尾与 1–4 张指标卡：

```toml
id = "acme.station"
name = "ACME Station"
version = "1.0.0"
kind = "scene"
api_version = 1

[scene]
title = "ACME STATION"
accent = "#ff8a5c"

[[tile]]
label = "CPU LOAD"
metric = "cpu_percent"
```

```bash
cooler studio --plugin-dir docs/examples/plugins --scene acme.station --out station.png
```

<p align="center">
  <img src="images/station.png" width="300" alt="ACME Station 场景包预览" />
</p>

### 驱动插件

驱动插件是**独立进程**：宿主通过它的 stdin/stdout 交换 JSON 行，所以插件可以用任何语言写，
崩溃或卡死也只影响自己那台设备；设备由插件按描述符自己打开，宿主不代持 USB 句柄。

```toml
id = "acme.panel"
name = "ACME Panel"
version = "1.0.0"
kind = "driver"
api_version = 1

[driver]
executable = "bin/panel.py"   # 必须在插件目录内
transport = "stdio"
vid = 0x2e3c
pid = 0x0001
confidence = "high"           # low / medium / high；没有 verified
```

```bash
cargo run -- plugin list --plugin-dir docs/examples/plugins    # 驱动的可执行文件/匹配规则
cargo run -- plugin probe acme.sidecar --plugin-dir docs/examples/plugins
cargo run -- runtime --plugin-dir ~/.local/share/g-master/plugins   # 真机 + 插件驱动
```

约束：

- id 必须是 `vendor.name`，与内置 `dark` / `dashboard` 不会冲突；
- 清单是**严格解析**：未知键、缺颜色、错误版本、非法指标、绝对路径或 `..` 都会拒绝并给出行号；
- `kind = "theme"` / `"scene"` / `"driver"` 已生效；`provider` 仍只列出；
- 场景包是固定网格（1–4 张卡），不是任意布局语言；指标来自内置 `Sample`；
- sidecar 每次调用默认 5 秒超时，超时杀进程；`submit` 的 `acknowledged` 必须如实报告；
  示例实现：Rust `gm-sidecar-demo`、Python `docs/examples/plugins/acme.sidecar/`；
- 新设备接入：`cooler plugin new <vendor.name>` 生成清单 + sidecar 骨架，再按
  [SOP-add-device.md](SOP-add-device.md) 取证、实现、三级验证；
- 插件目录：`--plugin-dir` > `GMASTER_PLUGIN_DIR` > 平台数据目录；详见
  [ADR 0009](decisions/0009-plugin-foundation.md)、[ADR 0010](decisions/0010-declarative-scene-packs.md)、
  [ADR 0012](decisions/0012-driver-sidecars.md) 与 [sidecar 协议](protocol-sidecar.md)。

## 目录结构

```text
crates/
  gm-core/         运行时核心：DisplayDriver 契约、注册表、状态机、能力模型（无 OS 依赖）
  gm-render/       渲染引擎：画布、位图文字、布局、内置场景（无 OS / USB 依赖）
  gm-metrics/      真实指标：Linux /proc 与 hwmon、Windows 系统 API，按秒轮询并维护历史
  gm-config/       配置：TOML 子集、校验、原子保存
  gm-json/         确定性 JSON 序列化
  gm-log/          轮转文件日志
  gm-web/          本地 HTTP 服务：JSON API、PNG 预览、内嵌控制台
  gm-plugin/       插件清单：发现、严格解析、主题包 + 场景包 + 驱动清单
  gm-sidecar/      驱动插件边界：stdio JSON-RPC、子进程、DisplayDriver 代理（含 demo）
  gm-host/         组合根：用户插件 + 附带插件 → Catalog → 配置 → 驱动注册
  gm-runtime/      并发运行时：每设备 worker、有界队列、监督恢复
  gm-usb/          平台 USB 枚举（只列设备，不打开）
  cooler-cli/      `cooler` 命令行：list / runtime / studio / gui / metrics / config / doctor / web / plugin
plugins/
  deepcool.spartacus/  随发行包附带的驱动插件：plugin.toml + driver/
docs/
  architecture.md · status.md · usage.md · protocol-*.md · SOP-add-device.md · decisions/
  examples/config.toml · examples/plugins/ · images/
scripts/
  install.sh · package.sh · bundle-plugins.sh · check-platform.sh
```

模块职责与依赖规则见 [architecture.md](architecture.md)。
