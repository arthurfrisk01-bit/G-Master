<div align="center">

# G-Master

**把水冷屏、机箱屏、副屏从厂商软件里接出来。**

一个开源的 USB 小屏运行时：设备管理、渲染、帧调度由平台统一负责，
每款设备怎么说话，封在可插拔的驱动插件里。

![Rust](https://img.shields.io/badge/Rust-1.80%2B-dea584?logo=rust)
![License](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)
![Status](https://img.shields.io/badge/status-1.0.0--alpha-orange)

![G-Master 工作台 · 概览](docs/images/desktop-overview.png)

</div>

---

## 这是什么

Windows 用户可以直接下载 `G-Master-<version>-Setup-x64.exe` 安装：按用户安装、开箱即用的
工作台 + 运行时，不需要管理员权限。桌面端细节见 [docs/desktop.md](docs/desktop.md)。

买一块带屏的水冷、机箱屏或者副屏，通常得装厂商的一整套软件：只认自家产品、后台常驻、
独占 USB、换个系统就用不了。G-Master 想做的事很简单——**屏幕归你，软件不用归厂商**。

它把"管理一块小屏"拆成三层：

- **运行时**管设备的发现、连接、断线重连、多设备并发，以及每一帧怎么排期；
- **渲染层**管画什么：画布、布局、场景、主题，输出 PNG 预览或 JPEG 帧；
- **驱动插件**管具体设备怎么说话：初始化序列、包格式、校验、端点、帧率，全在插件里。

平台对任何一款产品零知识——`crates/` 下出现产品名，CI 直接红。

## 现在能做什么

- **桌面工作台**：Windows 安装包开箱即用（Tauri 2 + 系统自带 WebView2），四页：概览、场景库、
  设备、设置；实时预览、真实指标、推流启停、登录自启都在同一个窗口里。
- **命令行**：`cooler doctor` 自检、`cooler list` 枚举设备、`cooler runtime` 推流、`cooler studio` 出图。
- **本地控制台**：`cooler web` 起一个网页，实时看预览和指标曲线，切换场景、主题，接口是 JSON。
- **真实指标**：Linux 读 `/proc`、hwmon、`nvidia-smi`；Windows 用 `GetSystemTimes`、`GlobalMemoryStatusEx`、`GetIfTable2`。读不到的传感器标成"不可用"，不编数。
- **三类插件**：主题包、声明式场景包、驱动 sidecar。驱动是独立进程，用任何语言写都行，崩了也只影响那一台设备。
- **无硬件也能跑**：`--mock` 走完整链路，测试不需要插设备。

还没做到的，说在前面：真机验证过两台设备（DeepCool SPARTACUS、ASSASSIN V VISION），
更广泛的设备与第二种通信方案还在等硬件；真机推流约 14 fps，目标是 24 fps；拖拽式布局编辑器、
插件市场与插件沙箱还没做，安装包也还没有代码签名。进度与差额始终以
[docs/status.md](docs/status.md) 为准。

## 桌面工作台

`apps/desktop/` 是产品的工作台（Tauri 2 + TypeScript + Vite）：预览、场景、设备和设置放在
同一个无边框窗口里，窗口本身不碰 USB——点"启动推流"时它拉起 `cooler runtime` 子进程，
停止时一起结束。场景缩略图由 `gm-render` 现场生成，点哪张换哪张。

<p align="center">
  <img src="docs/images/desktop-overview.png" width="49%" alt="工作台 · 概览" />
  <img src="docs/images/desktop-scenes.png" width="49%" alt="工作台 · 场景库" />
</p>

```bash
pnpm --dir apps/desktop install
pnpm --dir apps/desktop build          # tsc + vite，产物在 apps/desktop/dist
```

Windows 安装包由 `scripts/package-desktop.sh` 在 Linux 上交叉构建（NSIS、按用户安装、
WebView2 兜底）。旧的 `cooler gui`（Win32 + GDI+ 手绘窗口）仍留着一版，Tauri 版验收后再删，
细节见 [docs/desktop.md](docs/desktop.md)。

## 跑起来

需要 Rust 1.80+：

```bash
git clone https://git.teacross.cc/cross/g-master
cd g-master

cargo run -- doctor                     # 自检：配置、插件、渲染、指标、USB
cargo run -- web --open                 # 浏览器控制台（演示数据，不碰设备）
cargo run -- studio --out preview.png   # 渲染一帧 PNG，同样不需要硬件
```

接真机（先退出厂商软件，很多设备会被官方应用独占）：

```bash
./scripts/bundle-plugins.sh plugins debug                 # 编译随包的示例驱动
cargo run -- list --plugin-dir plugins                    # 枚举，标出哪个插件认领了设备
cargo run -- runtime --plugin-dir plugins                 # 渲染并推流
```

想装到 `PATH` 里就用 `./scripts/install.sh`，之后把上面的 `cargo run --` 换成 `cooler`。
Windows 不需要 bash 脚本：`cargo build --release -p cooler-cli`，然后跑 `target\release\cooler.exe`。

全部命令、控制台 API、插件目录布局见 [docs/usage.md](docs/usage.md)。

## 写一个驱动

接新设备只有一条路：写插件，不改平台。

```bash
cooler plugin new acme.panel --vid 0x2e3c --pid 0x0001
```

生成的清单说明设备怎么认、用哪个可执行文件：

```toml
id = "acme.panel"
kind = "driver"
api_version = 1

[driver]
executable = "bin/panel.py"
transport = "stdio"
vid = 0x2e3c
pid = 0x0001
```

插件进程和宿主之间用 stdin/stdout 传 JSON 行：握手、报能力、收帧、执行命令。设备由插件自己打开，
宿主不代持 USB 句柄。取证、实现、三级验证的完整流程在
[docs/SOP-add-device.md](docs/SOP-add-device.md)，协议细节在
[docs/protocol-sidecar.md](docs/protocol-sidecar.md)。

仓库里附带了两款真实设备的驱动（各自的设备参数只在 `plugins/` 与 `docs/protocol-*.md`），
随发行包装好即可认领设备。它们和第三方插件走同一份清单、同一个协议，
宿主里没有针对它们的特殊分支——这是平台"零产品知识"的验收方式，不是新设备的模板。

## 设计上的三个选择

1. **不为某一款屏幕设计。** 平台不知道任何产品的包格式、端点、分辨率；这些只写在对应驱动插件和它自己的设备文档里。
2. **证据先于兼容。** 没有真机验证过的能力参数标 `unverified`，不拿同厂型号、模拟器或"应该差不多"来推断。
3. **故障隔离到设备。** 每台设备一个 worker、一个有界队列；一台设备超时、卡死、断开，不影响其他设备，也不拖垮运行时。

分层、crate 边界和不变量见 [docs/architecture.md](docs/architecture.md)。

## 文档

| 从哪开始 | 内容 |
|---|---|
| [docs/usage.md](docs/usage.md) | 安装、全部命令、控制台 API、插件示例 |
| [docs/status.md](docs/status.md) | 现在到哪、V1 要什么、下一步做什么（**唯一事实来源**） |
| [docs/architecture.md](docs/architecture.md) | 分层、模块职责、crate 边界、不变量 |
| [docs/SOP-add-device.md](docs/SOP-add-device.md) | 接一台新设备：取证 → 生成插件 → 三级验证 |
| [docs/protocol-sidecar.md](docs/protocol-sidecar.md) | 驱动 sidecar 协议 v1、错误码 |
| [AGENTS.md](AGENTS.md) | 给 coding agent 的入口与硬规则 |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 提交驱动 / 功能前的要求、自检命令、DCO 签名 |
| [SECURITY.md](SECURITY.md) | 漏洞怎么私下报告、哪些边界不算漏洞 |

完整目录（含 ADR、release notes、审核记录、示例插件）在 [docs/README.md](docs/README.md)。

## 边界

- **不刷固件**：bootloader 无签名、无回退，风险不可接受。
- **不黑盒试探未知命令**：同厂设备之间存在"恢复出厂""清空全部图片"这类命令。
- **不把风扇 / 水泵 / RGB 放进 V1**：先把显示做好。
- **控制台没有鉴权**：默认只监听回环，不要绑到 `0.0.0.0`；要暴露到局域网得先加认证。
- **不上传设备数据**：本地优先，日志不记录序列号等不必要的信息。

## 许可

**代码**以 [GPL-3.0-or-later](LICENSE) 授权，另附 [GPLv3 §7(b) 的署名条款](LICENSE-ADDITIONAL-TERMS.md)：
你可以自由使用、修改、再分发（含商用），但分发时必须保留来自 **G-Master** 的署名，
并且不能让衍生版本闭源。

- **名字不是自由的**：修改后请改名，可以如实写"基于 G-Master"，见 [TRADEMARK.md](TRADEMARK.md)；
- **文档**（`docs/`）以 [CC BY 4.0](docs/LICENSE-DOCS.md) 授权，署名即可转载；
- **驱动骨架与示例**（`cooler plugin new` 生成的模板、`docs/examples/plugins/`）是 MIT-0，
  随便拿去改，不需要署名也不需要跟着 GPL；
- **第三方驱动插件**是独立进程（sidecar），不受 GPL 约束，可自选任何许可证。

本项目与任何设备厂商无关，产品名与商标归各自所有者，详见 [NOTICE](NOTICE)。
贡献流程用 DCO 签署（`git commit -s`），见 [CONTRIBUTING.md](CONTRIBUTING.md)。
