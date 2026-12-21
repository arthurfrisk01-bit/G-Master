---
name: 真机取证
about: 新设备接入前的取证任务（证据先于代码）
labels: ["device-evidence"]
---

## 设备

- 品牌 / 型号：
- VID:PID：
- 通信方案（HID / Serial / bulk / 厂商 SDK）：

## 取证清单（按 docs/SOP-add-device.md）

- [ ] 官方应用抓包（原始文件留本地，不入库）
- [ ] 协议摘要写进 `docs/protocol-<name>.md`
- [ ] `cooler plugin new` 生成骨架
- [ ] `cooler plugin probe --frames 5` 输出贴在下面
- [ ] 真机显示照片（小图）

## 证据

```text
（probe 输出）
```
