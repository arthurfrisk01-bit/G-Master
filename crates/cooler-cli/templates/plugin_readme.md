# {{PLUGIN_NAME}}

由 `cooler plugin new` 生成的驱动插件骨架（id: `{{PLUGIN_ID}}`）。

## 构建

{{BUILD}}

## 跑通

```bash
{{LIST_CMD}}
{{PROBE_CMD}}
```

`probe` 默认只做 hello / connect / capabilities / begin_session，不写设备。
`--frames N` 会推 N 帧测试图（无硬件验证协议用；真机请谨慎）。

## 接下来

1. 在 `{{SOURCE}}` 里实现 `connect()` 与 `write_frame()`（搜索 `TODO`）；
2. 用 `--frames` 验证 base64 帧解码、回执字段和 `acknowledged` 语义；
3. 接真机后把 `plugin.toml` 的 `confidence` 从 `low` 提到 `medium`/`high`，
   并且只填写有证据的能力参数（`width`/`height`/`max_fps`）；
4. 证据（`probe --json` 输出、`runtime` 日志、面板照片）放进 `evidence/`。

完整流程、验收清单与常见故障见 `docs/SOP-add-device.md`。
