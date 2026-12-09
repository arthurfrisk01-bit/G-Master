# ADR 0009：插件基础 v0——注册表、清单与主题包

- 状态：已接受
- 日期：2026-12-04
- 相关：[ADR 0004](0004-m4-headless-render-engine.md)、[ADR 0008](0008-local-api-and-web-console.md)、[架构 §10.1](../architecture.md)

## 背景

1.0.x 的代码是"分层良好的单体"：crate 边界清楚，但场景/主题写死在 `gm-render` 的 `match` 与 `THEMES` 常量里，CLI 是唯一组合根，第三方无法在不重编译的情况下增加内容。

产品方向明确为"很多产品以插件下载"。第一步不碰最危险的驱动/代码加载，而是先把**注册表**和**声明式内容包**做出来：主题包是纯数据、零执行、可以立刻验证整条链路（发现 → 校验 → 注册 → 渲染 → Web 控制台）。

## 决策

### 1. `Catalog` 取代静态场景/主题名单

- `gm-render::Catalog` 同时持有场景构建器与主题；
- 内置 5 场景 + 2 主题也走 `register_scene` / `register_theme`，没有"官方特判"；
- id 规则 `[A-Za-z0-9._-]{1,64}`；插件 id 必须是 `vendor.name`（含点），内置 id 不含点，因此天然不冲突；
- 查找用短数组线性扫描：几百个主题以内比哈希表更快、零依赖；目录在启动时构建一次，帧循环只读。

### 2. 配置与 Web 控制台改为 catalog-aware

- `gm-config` 新增 `parse_with` / `validate_with` / `set_with` / `load_*_with` / `save_to_with`，旧 API 用内置 Catalog 保持兼容；
- 配置里的 `display.scene` / `display.theme` 现在是"当前目录里存在的 id"，不再对照硬编码常量；
- `gm-web::Settings` 携带 Catalog；`/api/scenes`、`/api/themes`、`POST /api/scene|theme` 全部查目录，控制台主题按钮动态生成。

### 3. `gm-plugin`：严格的清单解析与发现

```text
~/.local/share/g-master/plugins/<vendor.name>/plugin.toml
```

- 顶层字段：`id`、`name`、`version`（x.y.z）、`kind`（theme / scene / driver / provider）、`api_version`、`description`；
- 主题包必须有 `[theme]` 的 15 个颜色（`#RRGGBB`）；
- 解析器是**专用严格解析器**，不是通用 TOML：未知键、未知段、缺颜色、重复键都报错并带行号。第三方输入宁可拒绝，也不半渲染；
- 发现只扫一层目录、排序、逐个隔离：坏插件进 `errors`，不影响其他插件；
- 目录解析：`--plugin-dir` > `GMASTER_PLUGIN_DIR` > 平台数据目录。

### 4. v0 不执行任何代码

- `kind = "theme"` 真正生效；
- `scene` / `driver` / `provider` 目前只在 `cooler plugin list` 中出现，作为后续阶段的占位；
- 不引入动态库、WASM、脚本解释器或安装器；没有网络、没有自动更新、没有签名。

### 5. CLI / 控制台接入

```bash
cooler plugin list [--plugin-dir DIR] [--json]
cooler plugin path
cooler studio --theme acme.synthwave --plugin-dir docs/examples/plugins
cooler web --plugin-dir docs/examples/plugins
cooler doctor --plugin-dir docs/examples/plugins   # 新增"插件"检查
```

`load_context` 在每条命令启动时发现插件、注册主题、再用同一 Catalog 校验配置；插件错误打印到 stderr，但不阻止其余功能。

## 后果

**得到：**

- 新增主题不再需要重编译主体：一个目录 + 一个 `plugin.toml`；
- 场景/主题不再有静态名单，为后续场景包/驱动插件留出唯一注册入口；
- 主题包可被配置持久化（`cooler config set display.theme ...`）、Web 控制台列出并即时切换；
- 新增 `gm-plugin` 10 项测试、`Catalog` 4 项测试、Web 插件主题集成测试；全量 188 项。

**代价 / 未解决：**

- 只有主题包可用；场景包需要布局数据模型（ADR 0004 当时刻意推迟），驱动需要 sidecar 协议；
- 没有签名/来源校验、没有 `plugin install/update`、没有版本兼容矩阵（目前只认 `api_version = 1`）；
- 插件目录默认在用户数据目录，当前没有权限声明，主题包能力仅限颜色；
- 每个进程启动做一次目录扫描（一次 `read_dir`），插件数量上千时需要索引/缓存。

## 不做什么

- 不在 v0 加载动态库或执行第三方代码；
- 不把 manifest 做成通用 TOML（严格模式更适合安全边界）；
- 不实现市场、评分、自动更新；
- 不让插件直接打开 USB——驱动插件将来必须经 sidecar 与权限声明。
