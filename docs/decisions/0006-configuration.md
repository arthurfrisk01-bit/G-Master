# ADR 0006：配置持久化——手写 TOML 子集

- 状态：已接受
- 日期：2026-12-04
- 相关：[ADR 0001](0001-platform-target-and-first-slice.md)、[ADR 0004](0004-m4-headless-render-engine.md)、[ADR 0005](0005-real-system-metrics.md)

## 背景

到 M4 结束，所有可调参数都还散在命令行参数和代码默认值里：场景、主题、帧率、JPEG 质量、画布尺寸、指标轮询间隔、历史长度。每次启动都要重复输入，`runtime` 和 `studio` 的默认值还各写一份，未来 Web 控制台需要同样的参数。

M5 的第一件事不是 UI，而是让"这台机器想怎么显示"有一个稳定、可检查、可版本化的存放位置。

## 决策

### 1. 新增 `gm-config`

```text
~/.config/g-master/config.toml   （Linux）
%APPDATA%\g-master\config.toml   （Windows，待验证）
```

- `Config` 由 `version`、`[display]`、`[metrics]`、`[web]` 四部分组成；
- 所有字段都有默认值，缺文件只产生一条警告，不阻止启动；
- `GMASTER_CONFIG` 环境变量、`--config FILE` 可以覆盖路径，便于测试和多实例；
- 字段校验与渲染层共享同一份事实：`display.scene` 直接对 `gm_render::scene_names()` 校验，主题对 `gm_render::Theme` 校验，避免"配置写对了、渲染时才发现不认识"。

### 2. TOML 子集，手写解析器

只支持当前真正需要的东西：

```toml
version = 1

[display]
scene = "dashboard"
theme = "dark"
fps = 24

[metrics]
poll_seconds = 1.0
history = 48

[web]
bind = "127.0.0.1:3088"
```

- 段名、`key = value`、双引号字符串（`\" \\ \n \t` 转义）、整数、小数；
- `#` 注释，字符串里的 `#` 不算注释；
- 未知段/未知键只警告，不失败——新版本配置可以安全地给旧版本读；
- 错误带行号，例如 `第 7 行: display.fps 必须在 1..=60 之间`。

不引入 `serde` / `toml` 的原因：workspace 目前零第三方依赖（除硬件与图像编码），这是 ADR 0004 已经确定的取舍；而且我们需要的是"带行号、带范围校验、未知键容忍"的解析器，现成库仍然要写一层校验。

### 3. 解析即校验，写入是原子的

- 每个字段先写进候选 `Config`，整体 `validate()` 通过后才替换当前值；
- `save_to` 先写 `config.toml.tmp` 再 `rename`，中途崩溃不会留下半个文件；
- Windows 上 `rename` 不能覆盖已存在文件，失败时删除旧文件后重试（窗口极小，可接受）。

### 4. CLI 入口

```text
cooler config                 查看路径、警告与完整配置
cooler config path            只打印路径（脚本用）
cooler config init [--force]  生成默认配置
cooler config set K V         修改一个键并立即校验/保存
cooler config reset           恢复默认值
```

`studio` / `runtime` / `metrics` 在未显式传参时使用配置里的默认值；显式参数始终优先。主题解析顺序：`--theme` > `--midnight` 别名 > 配置文件 > `dark`。

### 5. 与未来 Web 控制台的关系

`[web] bind` 现在只是配置中的地址，下一刀会由 `gm-web` 读取它；这样"改端口"不需要改代码或新增一套配置格式。

## 后果

**得到：**

- 用户改一次配置，所有入口行为一致；
- 校验错误可定位到行，未知键不会让旧构建无法启动；
- 配置写入原子化，崩溃不会破坏已有配置；
- 测试覆盖解析、转义、注释、未知键、版本、校验、原子保存与缺失文件（gm-config 11 项）。

**代价 / 未解决：**

- TOML 子集不支持数组、嵌表、多行字符串、日期；当前没有字段需要它们；
- 没有 `config edit`（调用 `$EDITOR`），先让用户直接用编辑器；
- 没有配置迁移框架，`version` 字段先占位，等真的有不兼容变更再写迁移；
- Windows 默认路径与覆盖写行为未在 Windows 上验证。

## 不做什么

- 不把配置塞进环境变量（除路径例外）：可读、可 diff 的文件优先；
- 不做热重载：先保证重启语义清晰，热重载需要处理半更新状态；
- 不让配置决定 USB 端点/协议参数：那些属于 Adapter 的能力报告，不是用户偏好。
