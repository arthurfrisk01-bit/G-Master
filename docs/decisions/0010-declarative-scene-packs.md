# ADR 0010：声明式场景包——一到四张指标卡

- 状态：已接受
- 日期：2026-12-04
- 相关：[ADR 0009](0009-plugin-foundation.md)、[ADR 0004](0004-m4-headless-render-engine.md)

## 背景

主题包证明了插件链路，但"内容产品"真正需要的是**布局**：不同厂商/店铺希望面板有自己的标题、品牌色和指标组合，而不是只能换配色。

直接做通用布局语言（任意嵌套、绝对定位、拖拽）会引入一个 UI 引擎和一套新数据模型，远超当前需要，也违背"轻量"。ADR 0004 当时刻意没有把场景 JSON 化，原因是交互需求未明确。

## 决策

### 1. 场景包 = 品牌头尾 + 1..4 张指标卡

```toml
kind = "scene"

[scene]
title = "ACME STATION"
subtitle = "CUSTOM"
footer = "ACME LABS / G-MASTER"
accent = "#ff8a5c"

[[tile]]
label = "CPU LOAD"
metric = "cpu_percent"

[[tile]]
label = "CPU TEMP"
metric = "cpu_temp"
max = 95
color = "#ff8a5c"
```

- `title` / `subtitle` / `footer` / `accent` 定义品牌；
- 每张 tile 绑定一个白名单指标（`cpu_percent`、`cpu_temp`、`gpu_percent`、`gpu_temp`、`mem_used`、`mem_percent`、`fan_rpm`、`net_down`、`net_up`、`uptime`），可覆盖 `label`、`unit`、`max`、`color`；
- 2 张卡一行、3 张为 2+1、4 张为 2×2；1 张占满整行；
- 不是通用布局：没有嵌套容器、绝对定位、图表选择或任意控件。需要更复杂布局时再扩展格式，而不是现在猜。

### 2. 数据模型在 `gm-render`，解析在 `gm-plugin`

- `gm-render::SceneSpec` / `TileSpec` / `Metric` 是渲染层认识的类型，`SceneSpec::build` 只使用现有 `Card`/`Row`/`Column`/`Meter`；
- `Catalog::register_scene_spec` 统一校验并注册，内置场景仍走 `register_scene`；
- `gm-plugin` 严格解析 `[scene]` 与 `[[tile]]`，白名单指标，`max > 0`，1..=4 张卡，标题长度受限；
- `Text::dynamic` / `Meter::new` 从函数指针改为 `Arc<dyn Fn + Send + Sync>`，让 tile 捕获自己的指标；仍是零分配绘制路径（闭包在场景构建时创建，不是每帧）。

### 3. 与主题、配置、控制台的关系

- 场景包与主题包相互独立，可以任意组合；
- 配置的 `display.scene` 和控制台的 `/api/scenes` 都来自同一个 Catalog，因此插件场景可直接持久化、预览、切换；
- `cooler plugin list` 同时显示主题与场景，`doctor` 的“插件”检查统计两类。

## 后果

**得到：**

- 第三方可以发布"品牌仪表盘"内容包，不需要重编译，也不需要写 Rust；
- 格式小、可严格校验，解析错误带行号；
- 场景包继承现有渲染/布局能力，输出仍是 480×480 JPEG/PNG；
- 新增 `gm-render` 4 项、`gm-plugin` 3 项测试；全量 195 项。

**代价 / 未解决：**

- 只有固定网格模板，无法做任意布局/图表组合；
- 指标白名单固定，第三方数据源要等 provider 插件；
- 没有场景级资源（图片/字体/图标），因为当前字体与图像层不支持插件资源；
- 场景包不能携带代码，能力仅限声明式布局。

## 不做什么

- 不引入 JSON/描述式布局引擎；
- 不允许场景包引用本地文件或网络资源；
- 不让场景包执行代码或访问设备。
