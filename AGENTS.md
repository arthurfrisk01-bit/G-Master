# G-Master — agent 指南

给编码 agent 的入口。动手前先读：

- [docs/status.md](docs/status.md) —— **现在到哪、V1 要什么、下一步做什么**；动手前先看这里，
  别做已经列进债务的事，也别把一条主线拆成两条
- [docs/SOP-add-device.md](docs/SOP-add-device.md) —— 接入新设备、生成驱动插件、验证与评审
- [docs/protocol-sidecar.md](docs/protocol-sidecar.md) —— 驱动 sidecar 协议 v1
- [docs/architecture.md](docs/architecture.md) —— 分层、crate 边界与不变量
- [docs/desktop.md](docs/desktop.md) —— Tauri 桌面端与 Windows 安装包（ADR 0015）

## 分支与提交：一条主线，不留并行分支

- **`main` 是唯一主线**。有推送权限的账号直接提交 `main` 再 push；其他 agent 最多开一个
  短命分支 `feat/<主题>` 走 PR，合并后立刻删掉（本地和远端都删）。
- 不要为「阶段 / 里程碑 / 设备」铺分支，也不要留「待合并分支」过夜；同一时间最多一个未合并分支。
- push / 合并前本地必须 `cargo test --workspace` 与
  `cargo clippy --workspace --all-targets -- -D warnings` 全绿；`main` 永远绿。
- 每次合并后同步 `docs/status.md`（分支状态、下一步）与 `CHANGELOG.md`。

## 常用命令

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release -p cooler-cli          # Windows 产物 target\release\cooler.exe

cooler doctor
cooler plugin list --plugin-dir plugins
cooler plugin new <vendor.name> --vid 0x.. --pid 0x..   # 生成驱动骨架
cooler plugin probe <id> --plugin-dir plugins --frames 5
./scripts/check-plugin.sh <id> --plugin-dir plugins      # SOP §7 L1：list + probe + frames，留下证据
./scripts/bundle-plugins.sh plugins debug                # 开发期：构建附带驱动插件放进 plugins/<id>/bin/
./scripts/check-platform.sh                              # 平台守卫：crates/ 不许出现示例驱动名

# 桌面端（独立 workspace，不在 cargo test --workspace 里）
pnpm --dir apps/desktop install && pnpm --dir apps/desktop build   # tsc + vite
./scripts/package-desktop.sh                             # Linux 交叉构建 Windows 安装包
cargo xwin build --release --target x86_64-pc-windows-msvc \
  --manifest-path apps/desktop/src-tauri/Cargo.toml       # 只编 GUI
```

## 硬规则

1. `verified` 只能来自真机证据；没有证据的能力参数写 `unverified: true`。
2. 不猜命令号、不枚举未知命令、不刷固件、不擦除设备存储。
3. 第三方设备不改 `crates/`，走 sidecar 插件；宿主要新能力时先问人。
4. 平台代码与平台文档不写任何一款产品的私有参数（包长、端点、分辨率、帧率、品牌名）。
   L086 / SPARTACUS 只是随发行包附带的示例驱动插件（`plugins/deepcool.spartacus/`），
   **不是平台主轴，也不是新设备的接入模板**；它的参数只允许出现在该插件目录与
   `docs/protocol-l086.md` 里，`crates/` 下一处都不许有。
5. `plugin probe` 默认不写设备；`--frames`、`runtime` 与插件自带的 `push`/`raw` 会写，先退出官方应用。
6. 抓包、固件、序列号、大照片不进仓库；`evidence/` 只放摘要与小文件。
7. 改完必须验证：`cargo test` + `clippy`；插件改动再加 `plugin list` 与
   `plugin probe --frames`，并把命令输出贴出来。

## 边界

- `gm-core` / `gm-render` 不碰 OS、文件、USB（见架构 §12）。
- 宿主只通过 `gm-sidecar` 认识驱动，宿主里没有任何内置真实驱动；附带示例与第三方走同一套
  契约（清单 + 可执行文件 + 协议 v1），不允许特判。附带插件目录是 `<cooler>/../plugins`，
  用户插件目录同 id 覆盖它。
- 平台不变量只描述驱动契约与隔离，不描述设备事实；示例驱动的参数不得成为默认值。
- `apps/desktop` 是独立 Cargo workspace：`crates/` 不得依赖 Tauri/WebView；平台卫士只认
  `crates/`，但评审同样要求 GUI 不往核心里塞 OS 代码。
- `dist/`、`.tools/`、`.cargo-home/`、`tools/usbpcap/`、`plugins/*/bin/`、
  `apps/desktop/{node_modules,dist,src-tauri/target}` 已忽略，不要提交。
- 版本发布流程：改 `Cargo.toml` workspace 版本 → CHANGELOG → release notes →
  `scripts/package.sh`（Linux）+ `scripts/package-desktop.sh`（Windows 安装包）→ tag。
