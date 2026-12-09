# DeepCool SPARTACUS 驱动插件（`deepcool.spartacus`）

G-Master 随发行包附带的示例驱动插件。它和第三方插件走完全相同的契约：
`plugin.toml`（`kind = "driver"`）+ 可执行文件 + stdio JSON 行协议 v1
（[`docs/protocol-sidecar.md`](../../docs/protocol-sidecar.md)）。宿主不认识它，也不为它特判。

**它只服务这一款产品，不是新设备的接入模板。** 新设备请走
[`docs/SOP-add-device.md`](../../docs/SOP-add-device.md)：先取证，再用 `cooler plugin new` 生成骨架。

## 设备事实

全部来自真机 USBPcap 抓包，详见 [`docs/protocol-l086.md`](../../docs/protocol-l086.md)：

- VID:PID `3633:0027`，WinUSB 独占；
- 命令端点 `0x04`（46 字节命令，开流命令 `AA 2E 05 01 … sum16`，每会话一次）；
- 图像端点 `0x02`：`Start` + `ceil(len/505)` 个 `trans` + `DCLdfinish`，全部 512 字节定长包，sum16 校验；
- 480×480 JPEG，约 24 fps；设备只写不读，所以回执一律 `acknowledged = false`；
- 同厂 MYSTIQUE 的 48 字节命令帧只作对照保留，`verified = false`，插件不认领它。

## 目录

```text
plugins/deepcool.spartacus/
  plugin.toml          清单（vid/pid/confidence = high）
  README.md            本文件
  bin/                 构建产物（不入库；发行包里有）
  driver/              Rust crate `deepcool-spartacus`（在根 workspace 里，CI 覆盖）
    src/protocol.rs    L086 编解码 / 分包 / sum16（+ MYSTIQUE 参考，未验证）
    src/profile.rs     型号档案
    src/usb.rs         nusb 传输
    src/driver.rs      gm_core::DisplayDriver 实现
    src/main.rs        sidecar 主循环（gm_sidecar::serve）+ 诊断子命令
```

## 构建与自检（开发期）

```bash
cargo build -p deepcool-spartacus
mkdir -p plugins/deepcool.spartacus/bin
cp target/debug/deepcool-spartacus plugins/deepcool.spartacus/bin/   # Windows: .exe，并改清单 executable

cooler plugin list --plugin-dir plugins
cooler plugin probe deepcool.spartacus --plugin-dir plugins          # 不写设备
```

发行包与 `scripts/install.sh` 会自动构建并放好二进制，装完开箱即用。

## 诊断子命令

无子命令时它是 sidecar（宿主调用）。以下子命令是这款设备的专用诊断，
原先是 `cooler list/probe/push/selftest/raw`：

```bash
deepcool-spartacus list                         # 列出 USB 设备，标出登记型号
deepcool-spartacus probe                        # 打开设备做只读体检（不写设备）
deepcool-spartacus selftest -n 24               # 内存假设备上校验分包，无需硬件
deepcool-spartacus push --file a.jpg --yes      # 推流（会写设备；先退出官方应用）
deepcool-spartacus raw --hex AA2E... --yes      # 原始字节（调试；会写设备）
```
