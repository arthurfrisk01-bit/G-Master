# ADR 0011：组合根抽离——`gm-host`

- 状态：已接受
- 日期：2026-12-04
- 相关：[ADR 0006](0006-configuration.md)、[ADR 0009](0009-plugin-foundation.md)、[ADR 0010](0010-declarative-scene-packs.md)

## 背景

1.0–1.2 期间，`cooler-cli` 同时承担了三种角色：

1. 命令行界面（参数解析、输出）；
2. **组合根**：发现插件、构建 Catalog、加载配置、注册 L086/mock 驱动；
3. 直接依赖几乎所有实现 crate。

这带来两个具体问题：

- 任何新前端（未来的 Tauri/服务端/脚本）都要复制一遍装配顺序，且很容易漏步骤；
- 早期的 `usb` feature 事故就是组合根散落在 CLI 的直接后果：依赖声明与注册逻辑不在同一处，发布包里的真机后端没有被编译进去。

插件化目标要求"宿主只依赖接口、实现由清单/配置装配"，CLI 不应再是唯一知道所有实现的地方。

## 决策

### 1. 新增 `gm-host`

```rust
let host = Host::load(HostOptions {
    config: Some(path),
    plugin_dir: Some(dir),
})?;
let registry = host.driver_registry(real, mock);
```

`Host` 持有：

- `loaded`：已按 Catalog 校验过的配置；
- `catalog`：内置 + 插件场景/主题；
- `plugins` 与 `plugin_errors`：发现结果（不阻塞宿主）；
- `plugin_dir`、`config_error`。

装配顺序固定为 **插件 → Catalog → 配置**：配置可能引用插件场景/主题，顺序反了就会误报"未知场景"。

### 2. 驱动注册只在 `Host::driver_registry`

`Host` 是唯一 import `gm-adapter-l086` 与 `gm_core::mock` 的地方：

```rust
pub fn driver_registry(&self, real: bool, mock: bool) -> DriverRegistry
```

`runtime` 用 `(!mock, mock)`，并发 mock 用 `(false, true)`。CLI 不再知道 `L086Factory`/`MockFactory` 的存在，`usb` feature 由 `gm-host` 统一声明，避免再次出现"CLI 没开 feature"的分裂。

### 3. 严格加载与宽松加载并存

- `Host::load`：配置错误直接返回 `Err`，普通命令失败退出；
- `Host::load_lenient`：装配照常，配置错误回退默认值并放进 `config_error`。

`cooler config show/init/reset` 与 `doctor` 使用宽松模式：配置坏了必须还能被查看、修复和诊断，而不是连修复入口都打不开。

### 4. CLI 只做展示

`cooler-cli` 保留：

- 参数解析与人类可读输出；
- 各命令的业务流程（渲染预览、推流循环、HTTP 控制台）；
- 直接依赖 `gm-render`/`gm-core`/`gm-web` 等**用于展示**的 crate。

它不再负责：插件发现、Catalog 构建、配置校验顺序、驱动注册。`gm-adapter-l086` 已从 CLI 的依赖中移除。

这仍是一个进程内组合根，不是 DI 框架：没有容器、没有反射、没有 async，构造函数就是普通函数。

## 后果

**得到：**

- 新前端只需 `Host::load` + `driver_registry`，不会复制装配逻辑；
- 驱动 feature/注册集中在一处，这类功能开关事故更难复现；
- `config`/`doctor` 在配置损坏时仍可用；
- 新增 6 项 host 测试（装配顺序、坏插件隔离、配置致命/宽松、驱动注册）；全量 201 项。

**代价 / 未解决：**

- `gm-host` 依赖所有实现（包括 adapter），是唯一的"重"crate；这是组合根的本职，但意味着新增驱动仍要改依赖；
- 驱动仍是编译期注册，不是插件发现；sidecar 协议与权限模型未做；
- CLI 仍直接依赖 `gm-render` 等展示相关 crate，尚未把预览/推流也收进 host 服务层。

## 不做什么

- 不引入依赖注入容器或服务定位器；
- 不在 host 中打开设备：设备生命周期仍属于 `gm-runtime`；
- 不把 host 做成网络服务（`gm-web` 负责传输）。
