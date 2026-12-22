<div align="center">

<img src="docs/images/logo.png" width="520" alt="G-Master" />

**PC DIY屏幕配件的终极开源解决方案。**

一个开源屏幕驱动框架：设备管理、渲染、帧调度由它统一负责，
不同厂家的不同设备设备，交给模块化的驱动插件。

![Rust](https://img.shields.io/badge/Rust-1.80%2B-dea584?logo=rust)
![License](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)
![Status](https://img.shields.io/badge/status-1.2.0-orange)

</div>

## 一些前言

你是否曾经历过：

- 水冷一块屏、机箱一块屏、副屏一块屏，出自三家，就得装三套软件，互相还打不开；
- 后台一堆驱动常驻，内存和 CPU 高占用，模板各有各的丑法；
- 想让几块屏显示同一套东西，或者换个主题，结果发现只能用它给的模板；
- 你是开发者或厂家，只想让屏显示自己的内容，但不想为此再写一套工具。

如果有，那你一定需要G-Master!

## 它是什么

G-Master 接手"管理一块小屏"这件事，把它拆成三层：

- **运行时**负责发现设备、连接、断线重连、多设备并发，以及每一帧怎么排期；
- **渲染层**负责画什么：画布、布局、场景、主题，能输出 PNG 预览，也能编成 JPEG 帧；
- **驱动插件**负责这块屏具体怎么说话：初始化序列、包格式、校验、端点、帧率。

好处是：平台对任何一款产品都是零知识，`crates/` 里出现产品名，CI 直接红。
所以接一块新屏，你写插件就行，不用改平台，也不用等我们排期。

## 能做什么

- **Windows 桌面工作台**：装好就能用，不用管理员权限。系统状态、硬件配置、社区浏览器、全局设置四页；按设备独立保存屏幕设置，启动后自动尝试推流并在异常退出后重试，实时预览、真实指标、推流启停、开机自启都在一个窗口里。
- **命令行（Linux / Windows）**：`cooler doctor` 自检、`cooler list` 找设备、`cooler runtime` 推流、`cooler studio` 出图。
- **备用网页控制台**：`cooler web` 起一个页面，看预览和指标曲线、切场景切主题，接口是 JSON。
- **指标读取与显示**：Windows 用系统自带接口，并可从 AMD ADL、LibreHardwareMonitor / OpenHardwareMonitor 的 WMI 数据源或可选的本地采集进程读取温度；Linux 读 `/proc`、hwmon 和 `nvidia-smi`。读不到的传感器会老实标"不可用"，不编数。
- **万物即插件生态**：主题包、场景包、驱动。驱动是独立进程，你想用什么语言写都行，它崩了也只影响那一台屏。

<p align="center">
  <img src="docs/images/desktop-overview.png" width="49%" alt="工作台 · 系统状态：面板预览与实时指标" />
  <img src="docs/images/desktop-hardware.png" width="49%" alt="工作台 · 硬件配置：选中即切换" />
</p>

## 现在到哪了

**V1.2.0 已发布（V3 桌面工作台）。** 在 1.1.0 社区市场版本基础上重做工作台：系统状态、硬件配置、社区浏览器与全局设置；按设备独立保存设置；启动后自动推流并重试；驱动安装前暂停、完成后恢复；Windows 温度可从 ADL / WMI / 可选本机采集进程读取。

真机验证过的两款 DeepCool 设备（SPARTACUS、ASSASSIN V VISION），都跑通了"设备识别 → 连续推流"；另随包提供 TCOMAS CF500 插件，但尚未在真机回归。
Windows 安装包已在真机复验：操作顺滑，全程没有控制台弹窗。
渲染热路径已经重写，480×480 的 mock 渲染+编码从约 61 ms/帧降到约 8 ms/帧，为 24 fps 目标留出了余量。

还没做或尚未真机复验：拖拽式布局编辑器、插件市场沙箱与签名、安装包代码签名、多台设备并行、在线换驱动全流程和全新系统安装。
公共市场（服务端目录/下载/投稿/审核 + 桌面端社区浏览器、校验与安装）已上线：
<https://g-master.teacross.cc/market>；代码与部署文件在
[services/market](services/market/)，契约与运维见 [docs/marketplace.md](docs/marketplace.md)。

一五一十的进度和下一步，都在 [docs/status.md](docs/status.md)。

## 装上跑跑

Windows 用户从 [Releases](https://github.com/arthurfrisk01-bit/G-Master/releases) 下载 `G-Master-<version>-Setup-x64.exe`，双击装，按用户安装，不需要管理员权限。同一页还有 Windows 绿色版和 Linux 包。

从源码跑需要 Rust 1.80+：

```bash
git clone https://github.com/arthurfrisk01-bit/G-Master.git g-master
cd g-master

cargo run -- doctor                     # 自检：配置、插件、渲染、指标、USB
cargo run -- web --open                 # 浏览器控制台（演示数据，不碰设备）
cargo run -- studio --out preview.png   # 渲染一帧 PNG，不需要硬件
```

接真机（**先在任务管理器里关掉厂商软件**，很多屏会被官方应用独占）：

```bash
./scripts/bundle-plugins.sh plugins debug   # 编译随包的示例驱动
cargo run -- list --plugin-dir plugins      # 枚举，看哪个插件认领了你的屏
cargo run -- runtime --plugin-dir plugins   # 画起来并推过去
```

全部命令和控制台接口见 [docs/usage.md](docs/usage.md)。

## 自己接一块屏

接新设备的推荐做法：让AI帮你写插件。
本项目自备agents.md，让agent读取SOP后自动抓包分析并确认通信逻辑，总花费预估不到15分钟
如果你接入了设备，也欢迎你考虑 PR，或投稿到正在建设的社区市场

```bash
cooler plugin new acme.panel --vid 0x2e3c --pid 0x0001
```

这个命令它会生成一份清单，说明这块屏怎么认、用哪个可执行文件。插件和宿主之间用 stdin/stdout 传 JSON 行：
握手、报能力、收帧、执行命令。设备由插件自己打开，宿主不代持句柄。

取证、写驱动、三级验证的完整流程在 [docs/SOP-add-device.md](docs/SOP-add-device.md)，协议细节在 [docs/protocol-sidecar.md](docs/protocol-sidecar.md)。
仓库里带了两个真实设备的驱动，它们和你的插件走同一套契约——这是"平台零设备知识"的验收方式，不是抄的模板。

## 想一起做

这个项目目前主要是一个人维护，最缺的不是想法，是**能上手的样本**和**能一起扛的人**。

- **测试**：手上至少有一款带屏的 PC DIY 产品，能配合抓包、跑验证、回传结果。
- **开发**：会一点编程，知道 git 怎么协作，能照着 SOP 把一台设备接进来。
- **做驱动而不想进群也行**：按 [docs/SOP-add-device.md](docs/SOP-add-device.md) 走完，提个 PR 就是贡献。

有意向就写清你的设备和联系方式，发到 **teacross@naamtaan1008.com**，或者直接开 issue。

## 文档

| 文档 | 内容 |
|---|---|
| [docs/status.md](docs/status.md) | 现在到哪、V1 要什么、下一步做什么（**唯一事实来源**） |
| [docs/marketplace.md](docs/marketplace.md) | 公共市场服务：资源契约、投稿/审核接口、部署与运维 |
| [docs/usage.md](docs/usage.md) | 安装、全部命令、控制台 API |
| [docs/architecture.md](docs/architecture.md) | 分层、crate 边界、不变量 |
| [docs/SOP-add-device.md](docs/SOP-add-device.md) | 接一台新设备：取证 → 插件 → 验证 |
| [docs/protocol-sidecar.md](docs/protocol-sidecar.md) | 驱动 sidecar 协议 v1 |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 贡献流程与 DCO 签名 |
| [SECURITY.md](SECURITY.md) | 漏洞报告 |

## 免责声明

**使用前请读一遍。开始用就代表你接受下面这些。**

1. **硬件风险自负。** 本程序会直接往 USB 设备里写数据。因使用本程序（包括第三方驱动插件）导致设备不可逆损坏、数据丢失、固件异常或保修失效，作者和贡献者概不负责。
2. **不推荐的操作。** 不推荐刷固件，不推荐往设备发来源不明的命令，不推荐把控制台绑到 `0.0.0.0`（控制台没有鉴权）。接真机前请先退出厂商软件。
3. **按现状提供。** 不附带任何明示或暗示的担保，包括适销性和特定用途适用性。
4. **与厂商无关。** 本项目与任何设备厂商无关，产品名和商标归各自所有者，详见 [NOTICE](NOTICE)。第三方驱动由它的作者负责。

## 许可

- **代码**：[GPL-3.0-or-later](LICENSE)，另附 [§7(b) 署名条款](LICENSE-ADDITIONAL-TERMS.md)。可以自由使用、修改、再分发（含商用），但要保留 **G-Master** 的署名，衍生版本不能闭源，改了名就别再叫 G-Master（见 [TRADEMARK.md](TRADEMARK.md)）。
- **文档**（`docs/`）：[CC BY 4.0](docs/LICENSE-DOCS.md)。
- **驱动骨架与示例**：MIT-0，随便拿去改。
- **第三方驱动插件**：独立进程，许可证你自选。

免费、开源，没有任何"官方认证收费"。觉得好用就去折腾，觉得难用就来提——带上设备型号和日志，比什么都管用。
