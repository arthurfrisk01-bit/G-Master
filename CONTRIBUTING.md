# 参与贡献

先读 [AGENTS.md](AGENTS.md)（硬规则）与 [docs/SOP-add-device.md](docs/SOP-add-device.md)
（接新设备的完整流程）。这份文档只说"提交的东西要满足什么"。

## 三类贡献

| 类型 | 放在哪 | 要求 |
|---|---|---|
| 新设备驱动 | `plugins/<vendor>.<name>/` + `docs/protocol-<code>.md` | 真机证据齐全，按 SOP 三级验证；不得改 `crates/` |
| 平台功能 | `crates/` | 不得出现任何产品名、包格式、端点、分辨率（硬规则 4，CI 会拦） |
| 文档 / 示例 | `docs/` | 不写没验证过的能力参数；未验证标 `unverified: true` |

**不要**提交：抓包原始文件（`.pcap` / `.jsonl`）、厂商应用提取物、固件、序列号、整机照片、
大体积素材。`evidence/` 只放摘要与小文件。

## 提交前自检

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
./scripts/check-platform.sh
./scripts/check-versions.sh
./scripts/check-plugin.sh <插件 id> --plugin-dir plugins   # 改了驱动插件时
pnpm --dir apps/desktop build                             # 改了桌面端时
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml   # 改了桌面端时
```

CI 会再跑一遍，外加 Windows 目标的 clippy。全绿才会合并。

## 签名（DCO）

本项目采用 [Developer Certificate of Origin 1.1](https://developercertificate.org/)。
每个提交都必须带签署行：

```bash
git commit -s -m "feat(plugin): 接入 <vendor> <model>"
```

即提交信息末尾要有：

```text
Signed-off-by: 你的名字 <你的邮箱>
```

带不上的提交不会被合并。**当前没有 CLA**，你保留自己贡献的版权，按下列许可证授权给本项目使用：

| 你交的东西 | 授权 |
|---|---|
| 平台代码（`crates/`、`apps/`、`scripts/`、`tools/`） | [GPL-3.0-or-later](LICENSE) + [§7(b) 署名条款](LICENSE-ADDITIONAL-TERMS.md) |
| 文档、协议记录（`docs/`） | [CC BY 4.0](docs/LICENSE-DOCS.md) |
| 驱动插件（`plugins/`） | 你自选。宿主是 GPL，但驱动是独立进程，**不受 GPL 约束** |

第三条很重要：因为驱动走 sidecar 协议（独立可执行文件 + stdin/stdout JSON），
**第三方驱动可以闭源、可以商用、可以自选许可证**，我们不会要求你也用 GPL。
平台对任何设备零知识这件事，靠的是这条边界，不是靠许可证传染。

将来如果引入 CLA，只对之后的贡献生效。

## 分支与合并

- `main` 是唯一主线，永远绿。
- 有推送权限的账号直接提交 `main`；其他贡献者开一个短命分支 `feat/<主题>` 提 PR，
  合并后立即删除。
- 一个 PR 只做一件事。改驱动插件的 PR 请附上 `check-plugin.sh` 的输出。

## 行为

技术讨论对准事实与证据，不对人。没有证据就说"没有证据"，不要用"应该差不多"推断兼容性。
