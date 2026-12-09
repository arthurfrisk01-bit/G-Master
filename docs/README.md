# 文档目录

G-Master 的文档都在这里。先看下面这张表，再进具体文件。

| 想做什么 | 看这份 |
|---|---|
| **先跑起来**：安装、命令、控制台、插件示例 | [usage.md](usage.md) |
| **桌面端**：Windows 安装包、四个页面、数据来源、交叉构建 | [desktop.md](desktop.md) |
| **知道现在到哪**：事实基线、里程碑、V1 退出条件、债务与下一步 | [status.md](status.md) —— **唯一事实来源** |
| **理解设计**：分层、模块职责、crate 边界、不变量 | [architecture.md](architecture.md) |
| **接一台新设备**：取证 → 生成插件 → 三级验证 → 评审（v1.0） | [SOP-add-device.md](SOP-add-device.md) |
| **写驱动插件**：sidecar 协议 v1、错误码、参考实现 | [protocol-sidecar.md](protocol-sidecar.md) |
| **查某个决定为什么这么做**：ADR | [decisions/](decisions/) |
| **看版本改了什么**：本版功能、真机证据与已知限制 | [release-notes-1.0.0-alpha.md](release-notes-1.0.0-alpha.md) |
| **看示例配置与插件**：主题、场景、驱动三种 | [examples/](examples/) |

## 面向 coding agent

- [AGENTS.md](../AGENTS.md)：命令、硬规则、边界，动手前先读。
- [status.md](status.md)：别做已经列进债务的事，也别把一条主线拆成两条。

## 仓库根目录的其他入口

- [README.md](../README.md)：项目是什么、为什么做、怎么跑。
- [CHANGELOG.md](../CHANGELOG.md)：按版本记录的变更。
- [CONTRIBUTING.md](../CONTRIBUTING.md)：贡献要求与 DCO 签名。
- [SECURITY.md](../SECURITY.md)：漏洞报告与已知安全边界。
- [NOTICE](../NOTICE)：非官方声明与商标归属。
- [LICENSE](../LICENSE)：代码许可（GPL-3.0-or-later）+ [附加署名条款](../LICENSE-ADDITIONAL-TERMS.md)。
- [LICENSE-DOCS.md](LICENSE-DOCS.md)：文档许可（CC BY 4.0）与各目录的授权范围。
- [TRADEMARK.md](../TRADEMARK.md)：名称与 Logo 的使用规则（分叉请改名）。
