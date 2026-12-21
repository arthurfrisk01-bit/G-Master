## 改了什么

## 验证（贴输出）

- [ ] `cargo test --workspace`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `./scripts/check-platform.sh`
- [ ] 插件改动：`cooler plugin list` 与 `cooler plugin probe --frames 5`

## 硬规则自查（AGENTS.md）

- [ ] 平台代码没有写入任何产品私有参数（包长、端点、分辨率、品牌名）
- [ ] 没有提交抓包、固件、序列号或大文件
- [ ] `verified` 只来自真机证据

关联 issue：#
