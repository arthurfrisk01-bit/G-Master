# G-Master — agent 指南

给在本仓库工作的编码 agent。动手前先读：

- [docs/architecture.md](docs/architecture.md)：分层、crate 边界与不变量
- [docs/SOP-add-device.md](docs/SOP-add-device.md)：接入新设备、生成驱动插件、验证
- [docs/protocol-sidecar.md](docs/protocol-sidecar.md)：驱动 sidecar 协议 v1
- [docs/desktop.md](docs/desktop.md)：Tauri 桌面端与 Windows 安装包
- [docs/marketplace.md](docs/marketplace.md)：公共市场服务、投稿/审核契约与部署
- [CONTRIBUTING.md](CONTRIBUTING.md)：提交 PR 的要求与 DCO 签名

## 常用命令

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release -p cooler-cli

cooler doctor
cooler plugin list --plugin-dir plugins
cooler plugin new <vendor.name> --vid 0x.. --pid 0x..   # 生成驱动骨架
cooler plugin probe <id> --plugin-dir plugins --frames 5
./scripts/check-plugin.sh <id> --plugin-dir plugins      # list + probe + frames，留下验证记录
./scripts/bundle-plugins.sh plugins debug                # 构建附带的驱动插件
./scripts/check-platform.sh                              # 检查 crates/ 里没有设备专属内容

# 社区市场服务端（独立 workspace，不在 cargo test --workspace 里）
cargo test --manifest-path services/market/Cargo.toml
cargo clippy --manifest-path services/market/Cargo.toml --all-targets -- -D warnings
services/market/deploy/package.sh                        # 打包 linux-x64 静态部署件

# 桌面端（独立 workspace，不在 cargo test --workspace 里）
pnpm --dir apps/desktop install && pnpm --dir apps/desktop build
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml
cargo clippy --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
```

## 规则

1. **新设备走插件。** 接入第三方设备只写 `plugins/<vendor>.<name>/`，不改 `crates/`。确实需要宿主提供新能力时，先开 issue 讨论。
2. **平台不含设备知识。** `crates/` 与平台文档里不写任何产品的私有参数（包长、端点、分辨率、帧率、品牌名）。这些只出现在对应插件目录和它自己的 `docs/protocol-*.md` 里。附带的两个 DeepCool 插件是示例，不是新设备的模板。
3. **能力要有证据。** 没在真机上验证过的能力参数标 `unverified: true`，不拿同厂型号或模拟器推断。
4. **不推荐冒险操作设备。** 不推荐猜测命令号、枚举未知命令、刷写固件或擦除设备存储，这些可能让设备永久损坏。
5. **注意哪些命令会写设备。** `plugin probe` 默认只读；加 `--frames`、`runtime` 以及插件自带的 `push`/`raw` 会写设备，运行前先退出厂商软件。
6. **不提交大文件和隐私。** 抓包、固件、序列号、大照片不进仓库；`evidence/` 只放摘要和小文件。
7. **改完要验证。** 跑 `cargo test` 与 `clippy`；改了插件再跑 `plugin list` 和 `plugin probe --frames`，把输出贴进 PR。

## 架构约束

- `gm-core` / `gm-render` 不碰操作系统、文件和 USB。
- 宿主只通过 `gm-sidecar` 认识驱动，没有内置的真实驱动。附带示例和第三方插件走同一套契约（清单 + 可执行文件 + 协议 v1），不做特判。
- `apps/desktop` 是独立的 Cargo workspace，`crates/` 不得依赖 Tauri 或 WebView。
- 社区市场的网络请求、下载、校验与安装只放在 `apps/desktop/src-tauri/src/community.rs`；
  前端只传资源标识，不直接访问远程 URL，CSP 保持只连 Tauri IPC。
- `services/market` 是公共市场服务端的独立 workspace；服务端只做目录、下载、
  投稿与审核，不执行投稿代码，市场目录也不写任何设备型号知识。
- `dist/`、`plugins/*/bin/`、`apps/desktop/{node_modules,dist,src-tauri/target}` 是构建产物，不要提交。
