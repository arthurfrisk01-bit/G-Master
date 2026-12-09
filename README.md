<div align="center">

<img src="docs/images/logo.png" width="520" alt="G-Master" />

**把水冷屏、机箱屏、副屏，从厂商软件里接出来。**

一个开源的小屏运行时：设备管理、渲染、帧调度由它统一负责，
每款设备怎么说话，交给可插拔的驱动插件。

![Rust](https://img.shields.io/badge/Rust-1.80%2B-dea584?logo=rust)
![License](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)
![Status](https://img.shields.io/badge/status-1.0.0--alpha-orange)

</div>

## 先说人话

你有没有这样过：

- 水冷一块屏、机箱一块屏、副屏一块屏，出自三家，就得装三套软件，互相还打不开；
- 后台一堆驱动常驻，内存和 CPU 都被它们吃着，还各有各的丑；
- 想让几块屏显示同一套东西，或者换个主题，结果发现只能用它给的模板；
- 你是开发者或厂家，只想让屏显示自己的内容，但不想为此再写一套播放工具。

如果有，那这个项目就是为这些事做的。

## 它是什么

G-Master 接手"管理一块小屏"这件事，把它拆成三层：

- **运行时**负责发现设备、连接、断线重连、多设备并发，以及每一帧怎么排期；
- **渲染层**负责画什么：画布、布局、场景、主题，能输出 PNG 预览，也能编成 JPEG 帧；
- **驱动插件**负责这块屏具体怎么说话：初始化序列、包格式、校验、端点、帧率。

好处是：平台对任何一款产品都是零知识，`crates/` 里出现产品名，CI 直接红。
所以接一块新屏，你写插件就行，不用改平台，也不用等我们排期。

## 能做什么

- **Windows 桌面工作台**：装好就能用，不用管理员权限。概览、场景库、设备、设置四页，实时预览、真实指标、推流启停、开机自启都在一个窗口里。
- **命令行**：`cooler doctor` 自检、`cooler list` 找设备、`cooler runtime` 推流、`cooler studio` 出图。
- **本地网页控制台**：`cooler web` 起一个页面，看预览和指标曲线、切场景切主题，接口是 JSON。
- **真实指标**：Windows 用系统自带接口，Linux 读 `/proc`、hwmon 和 `nvidia-smi`。读不到的传感器会老实标"不可用"，不编数。
- **三类插件**：主题包、场景包、驱动。驱动是独立进程，你想用什么语言写都行，它崩了也只影响那一台屏。
- **没有硬件也能跑**：`--mock` 走完整链路，不用插设备也能把界面和渲染看个遍。

<p align="center">
  <img src="docs/images/desktop-overview.png" width="49%" alt="工作台 · 概览：面板预览与实时指标" />
  <img src="docs/images/desktop-scenes.png" width="49%" alt="工作台 · 场景库：选中即切换" />
</p>

## 现在到哪了

坦白说：**alpha**。能用，但接口和配置格式还会变。

真机验证过的只有两款 DeepCool 设备（SPARTACUS、ASSASSIN V VISION），都跑通了"认领设备 → 连续推流"。
真机推流大约 13.6 fps，目标是 24 fps，瓶颈在渲染和编码上，正在优化。

还没做的：拖拽式布局编辑器、插件市场和沙箱、安装包代码签名、真机多设备并发。

一五一十的进度和下一步，都在 [docs/status.md](docs/status.md)。

## 装上跑跑

Windows 用户从本仓库的 Git Release 下 `G-Master-<version>-Setup-x64.exe`，双击装，按用户安装，不需要管理员权限。同一页还有 Windows 绿色版和 Linux 包。

从源码跑需要 Rust 1.80+：

```bash
git clone <仓库地址> g-master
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

接新设备只有一条路：写插件，不改平台。

```bash
cooler plugin new acme.panel --vid 0x2e3c --pid 0x0001
```

它会生成一份清单，说明这块屏怎么认、用哪个可执行文件。插件和宿主之间用 stdin/stdout 传 JSON 行：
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
3. **按现状提供。** 还在 alpha，不附带任何明示或暗示的担保，包括适销性和特定用途适用性。
4. **与厂商无关。** 本项目与任何设备厂商无关，产品名和商标归各自所有者，详见 [NOTICE](NOTICE)。第三方驱动由它的作者负责。

## 许可

- **代码**：[GPL-3.0-or-later](LICENSE)，另附 [§7(b) 署名条款](LICENSE-ADDITIONAL-TERMS.md)。可以自由使用、修改、再分发（含商用），但要保留 **G-Master** 的署名，衍生版本不能闭源，改了名就别再叫 G-Master（见 [TRADEMARK.md](TRADEMARK.md)）。
- **文档**（`docs/`）：[CC BY 4.0](docs/LICENSE-DOCS.md)。
- **驱动骨架与示例**：MIT-0，随便拿去改。
- **第三方驱动插件**：独立进程，许可证你自选。

免费、开源，没有任何"官方认证收费"。觉得好用就去折腾，觉得难用就来提——带上设备型号和日志，比什么都管用。
