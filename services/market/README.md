# gm-market

G-Master 社区市场的公共服务器。对外提供资源目录、ZIP 下载、预览图、发布者投稿
与管理员审核接口，同时内嵌一个不依赖外部资源的静态网页（浏览 / 投稿 / 管理）。

公共契约与部署运维说明见 [docs/marketplace.md](../../docs/marketplace.md)。

生产地址：市场网页 `https://g-master.teacross.cc/market`，API 基础地址
`https://g-master.teacross.cc/v1/market`；根路径 `/` 跳转到 `/market`。

## 目录

| 路径 | 内容 |
| --- | --- |
| `src/` | Axum + Tokio 服务端；`archive.rs` 负责投稿 ZIP 规范化与校验 |
| `web/` | 内嵌的浏览、投稿、管理网页（原生 HTML/CSS/JS，无构建步骤） |
| `deploy/` | systemd 单元、nginx 站点、环境文件模板、安装与打包脚本 |
| `tests/` | 路由级集成测试（完整走投稿→审核→下载→yank） |

这是一个独立的 Cargo workspace，不参与根 `cargo test --workspace`，也不会被
Windows 交叉 clippy 连带编译。

## 本地运行

```sh
export GM_MARKET_ADMIN_TOKEN=dev-admin-token-123456
export GM_MARKET_BIND=127.0.0.1:18092
export GM_MARKET_DATA_DIR=/tmp/gm-market

cargo run --manifest-path services/market/Cargo.toml
# 打开 http://127.0.0.1:18092/market
```

网页的“管理”页（`/market/admin`）使用上面的管理员令牌创建发布者、审核投稿；发布者令牌创建时只
显示一次，发布者用它进入“投稿”页提交 ZIP。

## 检查

```sh
cargo test   --manifest-path services/market/Cargo.toml
cargo clippy --manifest-path services/market/Cargo.toml --all-targets -- -D warnings
```

## 发布包

```sh
services/market/deploy/package.sh
# dist/gm-market-0.1.0-linux-x64.tar.gz（静态 musl 二进制 + 部署文件）
```

部署步骤见 [docs/marketplace.md](../../docs/marketplace.md) 第 7 节。

## 存储约定

`GM_MARKET_DATA_DIR` 下：

```text
state.json              # publishers / submissions / releases，原子替换
packages/<sha256>.zip   # 规范化后的投稿包
previews/<sha256>       # 预览图
tmp/                    # 写入临时文件
```

服务是单进程设计；状态文件没有迁移脚本，schema 版本不一致时启动失败。
