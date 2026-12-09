<div align="center">

<img src="docs/images/logo.png" width="520" alt="G-Master" />

**把水冷屏、机箱屏、副屏从厂商软件里接出来。**

一个开源的 USB 小屏运行时：设备管理、渲染、帧调度由平台统一负责，
每款设备怎么说话，封在可插拔的驱动插件里。

![Rust](https://img.shields.io/badge/Rust-1.80%2B-dea584?logo=rust)
![License](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)
![Status](https://img.shields.io/badge/status-1.0.0--alpha-orange)

</div>

---

## 能做什么

- **Windows 桌面工作台**：安装包开箱即用（Tauri 2 + 系统 WebView2），概览、场景、设备、设置四页；实时预览、真实指标、推流启停、登录自启。
- **命令行**：`cooler doctor` 自检、`cooler list` 枚举设备、`cooler runtime` 推流、`cooler studio` 出图。
- **本地 Web 控制台**：`cooler web` 起浏览器页面，实时预览与指标曲线，JSON API。
- **真实指标**：Linux 读 `/proc`、hwmon、`nvidia-smi`；Windows 用 `GetSystemTimes`、`GlobalMemoryStatusEx`、`GetIfTable2`。读不到的传感器标"不可用"，不编数。
- **驱动插件**：独立进程，任何语言，崩了只影响那一台设备。平台对任何产品零知识——`crates/` 下出现产品名，CI 直接红。
- **无硬件也能跑**：`--mock` 走完整链路，不需要插设备。

真机验证过两款设备（DeepCool SPARTACUS、ASSASSIN V VISION），真机推流约 13.6 fps（目标 24 fps），拖拽布局编辑器与插件沙箱还没做。进度以 [docs/status.md](docs/status.md) 为准。

<p align="center">
  <img src="docs/images/desktop-overview.png" width="49%" alt="工作台 · 概览：面板预览与实时指标" />
  <img src="docs/images/desktop-scenes.png" width="49%" alt="工作台 · 场景库：选中即切换" />
</p>

## 下载

Windows 用户从本仓库的 Git Release 下载 `G-Master-<version>-Setup-x64.exe`，按用户安装，不需要管理员权限。

## 从源码跑

需要 Rust 1.80+：

```bash
git clone <仓库地址> g-master
cd g-master

cargo run -- doctor                     # 自检
cargo run -- web --open                 # 浏览器控制台（演示数据）
cargo run -- studio --out preview.png   # 渲染一帧，不需要硬件
```

接真机（先退出厂商软件）：

```bash
./scripts/bundle-plugins.sh plugins debug   # 编译随包的示例驱动
cargo run -- list --plugin-dir plugins      # 枚举设备
cargo run -- runtime --plugin-dir plugins   # 推流
```

全部命令与 API 见 [docs/usage.md](docs/usage.md)。

## 写一个驱动

接新设备只有一条路：写插件，不改平台。

```bash
cooler plugin new acme.panel --vid 0x2e3c --pid 0x0001
```

插件进程和宿主之间用 stdin/stdout 传 JSON 行：握手、报能力、收帧、执行命令。完整流程见 [docs/SOP-add-device.md](docs/SOP-add-device.md)，协议细节见 [docs/protocol-sidecar.md](docs/protocol-sidecar.md)。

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

**使用前请阅读。使用本程序即表示你已知悉并接受以下内容。**

1. **硬件风险自负。** 本程序会直接向 USB 设备写入数据。因使用本程序（含第三方驱动插件）导致设备发生不可逆损毁、数据丢失、固件异常、保修失效等后果，作者与贡献者概不负责。
2. **不推荐的操作。** 不推荐刷写固件，不推荐向设备发送来源不明的命令，不推荐把控制台绑定到 `0.0.0.0`（控制台没有鉴权）。接真机前请先退出厂商软件。
3. **按现状提供。** 本项目处于 alpha 阶段，不附带任何明示或暗示的担保，包括适销性与特定用途适用性。
4. **与厂商无关。** 本项目与任何设备厂商无关，产品名与商标归各自所有者，详见 [NOTICE](NOTICE)。第三方驱动插件由其作者负责。

### 许可

- **代码**：[GPL-3.0-or-later](LICENSE)，另附 [§7(b) 署名条款](LICENSE-ADDITIONAL-TERMS.md)。可自由使用、修改、再分发（含商用），但须保留 **G-Master** 署名，衍生版本不得闭源，修改后请改名（见 [TRADEMARK.md](TRADEMARK.md)）。
- **文档**（`docs/`）：[CC BY 4.0](docs/LICENSE-DOCS.md)。
- **驱动骨架与示例**：MIT-0。
- **第三方驱动插件**：独立进程，可自选许可证。
