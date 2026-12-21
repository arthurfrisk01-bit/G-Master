# TCOMAS CF500 取证摘要

| 字段 | 值 |
|---|---|
| VID / PID | `1A2C:1529` |
| 产品名 | `TCOMAS CF500`（型号 FLW 星珀） |
| 面板 | 1024 × 600 机箱副屏 |
| 传输 | 两路 vendor-defined HID，Usage Page `0xFF06` |
| 图像接口 | `MI_01` / Usage `0x0002`，输出报告 1025 B |
| 命令接口 | `MI_00` / Usage `0x0001`，输出报告 441 B（v1 插件未实现） |
| 帧格式 | JPEG，5 B 头 + 1020 B 分片 |
| 帧上限 | 255 包 = 260,100 B |
| 回执 | 无 |
| 官方软件 | T'OWEI Installer 2.1.37 |
| 取证日期 | 2026-12-04，Windows 11 |

## 证据来源

- 用户提供的 `TCOMAS-CF500-protocol-kit.zip`（2026-12-04）：官方应用 `app.asar`
  配置线索、提权 Frida `WriteFile` 抓包样本、可运行的推流脚本与协议测绘文档。
- 序列号、原始抓包与官方安装包不进入仓库。

## 当前验证状态

- 已通过：协议分帧单元测试、sidecar 握手与错误路径集成测试（无硬件）。
- 未完成：真机 `cooler plugin probe --frames 5`、`cooler runtime --repeat 240`
  与拔线恢复 / 故障注入（需要 Windows + CF500 实机）。
- 因为本插件实现尚未真机回归，清单 `confidence = "medium"`，
  `capabilities.unverified = true`。
