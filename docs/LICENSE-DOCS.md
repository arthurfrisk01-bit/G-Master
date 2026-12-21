# 文档许可

本仓库的**文档**（`docs/` 下除代码外的全部 `.md` 与协议表格）以
**Creative Commons 署名 4.0 国际（CC BY 4.0）** 授权：

- 人类可读摘要：https://creativecommons.org/licenses/by/4.0/deed.zh-hans
- 法律文本：https://creativecommons.org/licenses/by/4.0/legalcode.zh-hans

你可以自由复制、转载、改编、商用，唯一条件是**署名**：

> 来源：G-Master，https://github.com/arthurfrisk01-bit/G-Master （CC BY 4.0）

## 适用范围

| 路径 | 许可 |
|---|---|
| `docs/**/*.md`（含协议、SOP、ADR、release notes） | CC BY 4.0 |
| `README.md`、`CHANGELOG.md`、`CONTRIBUTING.md`、`SECURITY.md`、`NOTICE`、`TRADEMARK.md` | CC BY 4.0 |
| 代码（`crates/`、`plugins/*/driver/`、`apps/`、`scripts/`、`tools/`） | [GPL-3.0-or-later](../LICENSE) + [附加条款](../LICENSE-ADDITIONAL-TERMS.md) |
| `crates/cooler-cli/templates/`、`docs/examples/plugins/`（骨架与示例） | [MIT-0](../crates/cooler-cli/templates/LICENSE) |

## 协议文档的特殊说明

`docs/protocol-*.md` 记录的是**互操作性所需的事实**（端点、包长、校验、会话命令）。
这些事实本身不是著作权保护的客体（《计算机软件保护条例》第六条：保护不延及思想、处理过程、
操作方法）。我们按 CC BY 4.0 发布，是为了让社区能自由整理、核对、补充，而不是主张对这些
事实的独占权。设备厂商对这些协议事实的主张，与本仓库的许可无关。
