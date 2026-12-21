# G-Master 1.0.1

**V1 正式版。** 首次公开发布后的第一个稳定版本：Windows 安装包完成真机复验，
渲染热路径重写，已知的 sidecar 错误码与 CLI 维护性问题一并收掉，仓库与发布渠道
切换到 GitHub。

## 本版修复与改进

- **渲染更快**：`gm-render` 的 `fill_rect` / `fill_round_rect` 不再对纯矩形和圆角
  矩形的直边区域逐像素计算 SDF，改为按行直填，只在四个圆角算 SDF。480×480、q82 的
  mock 基准：

  | 场景 | 修复前（渲染 + JPEG） | 修复后（渲染 + JPEG） |
  |---|---:|---:|
  | `pixel` | 约 61 ms | 约 8 ms |
  | `dashboard` | 约 19 ms | 约 13 ms |

  JPEG 产物与旧实现一致，现有渲染测试全部通过。
- **Windows 复验完成**：2026-12-21 维护者在 Windows 真机上完成复验——安装包安装、
  工作台打开、指标与预览、切换页面与设置、启停推流，全程没有控制台弹窗，操作不再
  明显迟滞。V1 的 Windows 条件到此闭合。
- **sidecar 错误码修正**：`not_ready`、`already_known` 现在按协议文档 §6 解回对应的
  `Error` 变体，未知错误码仍兼容地降级成 `Driver`。
- **CLI 拆模块**：`cooler-cli/src/main.rs` 从 2,331 行拆为按子命令划分的模块，命令、
  参数、输出与退出码不变。
- **版本守卫**：新增 `scripts/check-versions.sh`，CI 和打包脚本会检查 workspace、
  随包插件清单与桌面端版本是否一致，避免发版时漏改。
- **迁移到 GitHub**：Forgejo 工作流、模板与文档链接全部移除；CI 运行在 GitHub
  Actions，缺陷与设备取证模板在 `.github/`，安装包与源码包发布在 GitHub Releases。

## 现在能做什么

- **桌面工作台**：Windows 安装包，按用户安装、不需要管理员权限；概览、场景库、设备、
  设置四页，实时预览、真实指标、推流启停、登录自启。
- **命令行**：`cooler doctor` 自检、`cooler list` 枚举设备、`cooler runtime` 推流、
  `cooler studio` 出图。
- **本地控制台**：`cooler web`，实时预览与指标曲线，切场景、切主题，接口是 JSON；
  只接受本机来源。
- **真实指标**：Linux 读 `/proc`、hwmon、`nvidia-smi`；Windows 用 `GetSystemTimes`、
  `GlobalMemoryStatusEx`、`GetIfTable2`。
- **三类插件**：主题包、声明式场景包、驱动 sidecar。驱动是独立进程，任何语言都能写。
- **无硬件也能跑**：`--mock` 走完整链路。

## 真机验证

| 设备 | 协议 | 状态 |
|---|---|---|
| DeepCool SPARTACUS（`3633:0027`） | [L086](protocol-l086.md) | 289 帧抓包逐帧复核 + Windows 实物面板照片；插件化后 CLI/GUI 各跑通一次真机推流 |
| DeepCool ASSASSIN V VISION（`3633:0033`） | [H623](protocol-h623.md) | 官方 addon 反汇编 + 真机 900 帧连续推流，480×854 竖屏（安装方向在插件里转 180°） |

两台都跑通了 L1（`plugin list` 认领）与 L3（`runtime` 连续推流）。Windows 桌面端与
安装包在本版已完成真机复验。

## 已知限制

- **真机长稳吞吐**：渲染热路径已优化，但 24 fps 的 10 分钟连续推流记录仍需以真机
  实测补充；本版不把 mock 基准当成真机承诺。
- **插件沙箱、签名、权限声明**没有；**安装包没有代码签名**。
- **拖拽式布局编辑器**没有；**插件市场**没有。
- **一台设备之外的并发**只有 mock 验证，没有真机多设备数据。
- 风扇 / 水泵 / RGB 未逆向，不在 V1 范围。

## 安装

Windows 从 [GitHub Releases](https://github.com/arthurfrisk01-bit/G-Master/releases)
下载 `G-Master-1.0.1-Setup-x64.exe`。源码构建、命令行用法、控制台接口见
[usage.md](usage.md)；桌面端细节见 [desktop.md](desktop.md)。

## 许可

- 代码：[GPL-3.0-or-later](../LICENSE) + [GPLv3 §7(b) 署名条款](../LICENSE-ADDITIONAL-TERMS.md)；
- 文档：[CC BY 4.0](LICENSE-DOCS.md)；
- 驱动骨架与示例：MIT-0；
- 名称与 Logo 不在许可范围，见 [TRADEMARK.md](../TRADEMARK.md)。

第三方驱动插件是独立 sidecar 进程，不受 GPL 约束，可自选许可。
本项目与任何设备厂商无关，产品名与商标归各自所有者，见 [NOTICE](../NOTICE)。
