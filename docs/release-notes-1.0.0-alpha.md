# G-Master 1.0.0-alpha

**首次公开发布。** 一个开源的 USB 小屏运行时：设备管理、渲染、帧调度由平台统一负责，
每款设备怎么说话，封在可插拔的驱动插件里。

这是 alpha——能用，但接口与配置格式仍可能变，真机覆盖只有两台设备。

## 现在能做什么

- **桌面工作台**：Windows 安装包，按用户安装、不需要管理员权限，开箱即用；四页
  （概览 / 场景库 / 设备 / 设置）、实时预览、真实指标、推流启停、登录自启。
- **命令行**：`cooler doctor` 自检、`cooler list` 枚举设备、`cooler runtime` 推流、
  `cooler studio` 出图。
- **本地控制台**：`cooler web` 起一个网页，实时看预览和指标曲线，切场景、切主题，
  接口是 JSON；只接受本机来源（Host/Origin 守卫）。
- **真实指标**：Linux 读 `/proc`、hwmon、`nvidia-smi`；Windows 用 `GetSystemTimes`、
  `GlobalMemoryStatusEx`、`GetIfTable2`。读不到的传感器标成"不可用"，不编数。
- **三类插件**：主题包、声明式场景包、驱动 sidecar。驱动是独立进程，任何语言都能写，
  崩了只影响那一台设备。
- **无硬件也能跑**：`--mock` 走完整链路，测试不需要插设备。

## 真机验证

| 设备 | 协议 | 状态 |
|---|---|---|
| DeepCool SPARTACUS（`3633:0027`） | [L086](protocol-l086.md) | 289 帧抓包逐帧复核 + Windows 实物面板照片；插件化后 CLI/GUI 各跑通一次真机推流（480 帧 / 35.3 s，约 13.6 fps） |
| DeepCool ASSASSIN V VISION（`3633:0033`） | [H623](protocol-h623.md) | 官方 addon 反汇编 + 真机 900 帧连续推流，480×854 竖屏（安装方向在插件里转 180°） |

两台都跑通了 L1（`plugin list` 认领）与 L3（`runtime` 连续推流）。更广泛的设备与第二种
通信方案还在等硬件。

## 已知限制

- **吞吐**：真机约 13.6 fps，目标 24 fps；瓶颈在 `gm-render` 的逐像素渲染与编码，不在管道。
- **Windows 体验刚修完，待复验**：安装包首轮真机测试暴露了操作迟滞与每秒控制台弹窗，
  根因是 UI 线程被占住（指标同步采样、Tauri 同步命令、每秒重算预览）。本版已改为后台
  采样线程 + 阻塞线程池 + 全部子进程 `CREATE_NO_WINDOW`，**但还没有同一台机器上的复验记录**。
- **拖拽式布局编辑器**没有；**插件市场、插件沙箱、插件签名**没有；**安装包没有代码签名**。
- **一台设备之外的并发**只有 mock 验证，没有真机多设备数据。
- 风扇 / 水泵 / RGB 未逆向，不在本版范围。

## 与开发期相比移除的东西

- 旧的 Win32 + GDI+ 工作台（`cooler gui`）：桌面端只有 Tauri 一个界面；
- 取证期写的一次性脚本（应用内注入、按现场环境的抓包脚本）与未被引用的素材。

## 安装

Windows 从 release 页下载 `G-Master-1.0.0-alpha-Setup-x64.exe`。源码构建、命令行用法、
控制台接口见 [usage.md](usage.md)；桌面端细节见 [desktop.md](desktop.md)。

## 许可

- 代码：[GPL-3.0-or-later](../LICENSE) + [GPLv3 §7(b) 署名条款](../LICENSE-ADDITIONAL-TERMS.md)；
- 文档：[CC BY 4.0](LICENSE-DOCS.md)；
- 驱动骨架与示例：MIT-0；
- 名称与 Logo 不在许可范围，见 [TRADEMARK.md](../TRADEMARK.md)。

第三方驱动插件是独立 sidecar 进程，不受 GPL 约束，可自选许可。

本项目与任何设备厂商无关，产品名与商标归各自所有者，见 [NOTICE](../NOTICE)。
