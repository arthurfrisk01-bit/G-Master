# acme.sidecar — 最小驱动插件（Python）

这个目录是一个完整的驱动插件：

```text
acme.sidecar/
  plugin.toml          # 清单：kind = "driver"，[driver] executable = "bin/panel.py"
  bin/panel.py         # 插件本体：stdin/stdout 上的 JSON 行协议
```

它不依赖 Rust、不需要编译，用来演示"驱动插件 = 独立进程"这条边界。

## 试一下

在仓库根目录：

```bash
# 列出插件：驱动会显示可执行文件、匹配规则和置信度
cargo run -p cooler-cli -- plugin list --plugin-dir docs/examples/plugins

# 握手 → 能力 → begin_session → 断开（不推帧）
cargo run -p cooler-cli -- plugin probe acme.sidecar --plugin-dir docs/examples/plugins

# 机器可读输出
cargo run -p cooler-cli -- plugin probe acme.sidecar --plugin-dir docs/examples/plugins --json
```

`probe` 的预期输出：

```text
== sidecar 驱动 acme.sidecar ==
  可执行: .../docs/examples/plugins/acme.sidecar/bin/panel.py
  匹配: 任意设备 · 置信度: low · 探测耗时: 34.5 ms
  面板: 320x320 · [Jpeg] · 10 fps（上限 10）· 未验证（侧车自报）
  ✓ 握手、能力查询、会话初始化完成，已断开
```

需要 `python3` 在 `PATH` 中；Windows 上把 `bin/panel.py` 换成 `python bin/panel.py`
或一个 `.exe` 即可（v1 的 `[driver]` 还不支持额外参数，需要自行包一层启动器）。

## 换成真实设备时要改什么

1. `plugin.toml`：把 `match_any = true` 换成真实的 `vid` / `pid`，`confidence`
   按证据填 `medium` / `high`；不再用 `low`（`low` 不参与 `runtime` 自动挑选）；
2. `bin/panel.py`：在 `connect` 里打开自己的传输（串口、HID、厂商 SDK……），
   在 `submit` 里把 base64 帧写到设备，并如实返回 `acknowledged`；
3. 能力参数没有真机证据时保持 `unverified: true`，不要为了"看起来完整"改成 `false`。

协议全文见 [`docs/protocol-sidecar.md`](../../../protocol-sidecar.md)；从零接入新设备的
完整流程（取证 → 生成骨架 → 三级验证 → 评审）见
[`docs/SOP-add-device.md`](../../../SOP-add-device.md)。
