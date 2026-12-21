# TCOMAS CF500（FLW 星珀）驱动插件

G-Master 的第三方设备驱动插件：把 TCOMAS CF500 机箱副屏接进 Runtime。
它和仓库里的所有驱动走同一套契约（`plugin.toml` + sidecar 可执行文件 +
stdio JSON 行协议 v1），宿主代码里没有这款设备的任何知识。

```text
VID:PID   1A2C:1529
产品      TCOMAS CF500（枚举名 `TCOMAS CF500`，型号 FLW 星珀）
面板      1024×600，机箱内 7 英寸副屏
传输      两路 vendor-defined HID（Usage Page 0xFF06）
  MI_00   Usage 0x0001，441 B，只写，命令通道
  MI_01   Usage 0x0002，1025 B，只写，图像通道
帧格式    JPEG，按 1020 B 切片；每片前加 5 B 头，最后一包补 0
帧头      [00][08][seq][00][flag]；第 0 包 seq=N、flag=0x80，第 i 包 seq=i
上限      单字节 seq → 一帧最多 255 包 = 260,100 B JPEG
回执      设备不回包，`acknowledged` 恒为 false
```

协议细节与命令表见 [docs/protocol-cf500.md](../../docs/protocol-cf500.md)。

## 状态

- 协议来自 2026-12-04 的真机抓包与官方应用逆向
  （`TCOMAS-CF500-protocol-kit`，Windows 11，官方软件 T'OWEI Installer 2.1.37）。
- 本插件的分帧、sidecar 握手、错误路径已有单元/集成测试；
  **当前实现尚未在真机上回归**，因此：
  - `plugin.toml` 的 `confidence = "medium"`；
  - `capabilities.unverified = true`；
  - 真机 `probe --frames` / `runtime` 与故障注入仍需在 Windows + CF500 上补跑。
- 命令通道（亮度/方向/开关屏/灯效）在 v1 不实现，`command` 返回 `unsupported`。
  帧流不需要开流命令，打开设备后直接推帧。

## 构建

```bash
# 本机（Linux 只用于测试与 Windows 交叉编译检查）
cargo test -p tcomas-cf500

# Windows 目标（发布用 MSVC，和仓库其他插件一致）
# 工具链环境与 scripts/package-desktop.sh 相同：cargo-xwin、LLVM 与 .tools/xwin-cache
export CARGO_HOME="$PWD/.cargo-home"
export XWIN_CACHE_DIR="$PWD/.tools/xwin-cache"
export PATH="$PWD/.tools/root/usr/lib/llvm-21/bin:$PWD/.cargo-home/bin:$PATH"
export CARGO_XWIN=1
./scripts/bundle-plugins.sh plugins release x86_64-pc-windows-msvc
```

接真机前先退出官方软件 T'OWEI；它和插件会同时打开 HID，画面会互相抢帧。

## 诊断子命令

```bash
tcomas-cf500 selftest     # 用内存假设备跑完整分帧逻辑
tcomas-cf500 --version
tcomas-cf500 --help
```

宿主侧的 `cooler plugin list` / `plugin probe` / `runtime` 会以 sidecar 方式启动本程序。

## 已知限制

- 仅 Windows：图像接口通过 Windows HID API 打开，其他平台会在 `connect` 报
  `transport`。
- 一帧超过 260,100 字节的 JPEG 会被拒绝（`capability`）；建议保持质量 70 左右，
  1024×600 一帧约 43 KB。
- 官方软件和本插件可同时打开设备，但会互相覆盖画面；推流前退出 T'OWEI。
- 强杀正在传输的进程可能让 OUT 管道卡住，需拔插 USB 恢复；插件对单次 HID 写入
  设了 500 ms 超时，超时会返回错误而不是一直挂起。
- 多台 CF500 同时接入时，插件打开第一个匹配 `1A2C:1529` 的图像接口；不做多设备
  路由（宿主本身按单设备 sidecar 设计）。

## 证据

- `evidence/device.md`：设备取证摘要（不含序列号与原始抓包）
- `evidence/selftest.log`：内存假设备自检输出
- 原始协议包、抓包与脚本不随仓库提交；需要时按 issue 中的路径向维护者索取。
