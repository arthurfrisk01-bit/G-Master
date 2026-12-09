# ADR 0014：附带驱动也是 sidecar 插件——宿主新增“附带插件目录”

- 状态：已接受
- 日期：2026-12-04
- 相关：[ADR 0012](0012-driver-sidecars.md)、[ADR 0013](0013-l086-is-a-plugin-not-the-axis.md)、[架构 §6.1](../architecture.md)

## 背景

ADR 0013 把 SPARTACUS（L086）定位成单产品示例驱动，但留了一笔债：它仍编译在宿主里。
`gm-host` 直接 `register(L086Factory)`，`cooler-cli` 依赖 `cooler-core` / `cooler-usb`，
写死 `DEFAULT_VID/PID`，`list/probe/push/selftest/raw` 五个子命令是这一款设备的专用诊断，
`cooler doctor` 报告“L086 适配器”。V1 退出条件 3（驱动全部外部化）因此不成立：

- 宿主有一条第三方拿不到的通道（进程内、Verified 置信度、编译期 feature）；
- 删掉示例驱动，宿主编译不过；
- `grep -rliE 'spartacus|l086' crates/` 命中 12 个文件。

要搬出去，有两个问题必须先回答：搬成什么形态，以及装好之后它怎么还能“开箱即用”。

## 决策

### 1. 示例驱动 = `plugins/deepcool.spartacus/` 下的 sidecar 插件

- `plugin.toml`：`kind = "driver"`，`executable = "bin/deepcool-spartacus"`，
  `vid = 0x3633`、`pid = 0x0027`，`confidence = "high"`（清单能写的最高值；
  `verified` 只能来自证据，清单不能自称）；
- `driver/`：Rust crate `deepcool-spartacus`，加入根 workspace，所以 CI 的
  `cargo test --workspace` 继续覆盖它。原 `cooler-core`（编解码、档案、Transport、
  LoopbackTransport，含 MYSTIQUE 参考码且保持 unverified）、`cooler-usb` 的传输部分、
  `gm-adapter-l086` 的 `L086Driver` 全部搬进来，测试一并搬来；
- 无子命令时它讲协议 v1；`probe|push|selftest|raw|list` 作为它自己的子命令保留。

它与第三方插件走完全相同的契约：清单 + 可执行文件 + stdio JSON 行协议 v1。宿主对它
没有任何特判，`crates/` 下不出现它的名字。

不选的方案：保留进程内 crate、只把注册挪到一个“内置插件表”。那样删掉它宿主仍编译不过，
也仍是第三方拿不到的进程内通道，等于换个名字保留特权。

### 2. `gm_sidecar::serve`：插件侧的通用服务循环

Rust 写的驱动插件只需实现 `gm_core::DisplayDriver`，在 `main` 里调用
`gm_sidecar::serve(&mut driver, name)`。它把 `hello/connect/capabilities/begin_session/
submit/command/disconnect` 一一映射到 trait 方法，负责信封、base64 和错误码，stdin 关闭时
尽力 `disconnect`。它不含任何设备知识，`gm-sidecar-demo` 也改用它。

### 3. 宿主新能力：随发行包附带的插件目录

插件发现扫描两处，**同 id 时前者覆盖后者**：

1. 用户插件目录：`--plugin-dir` → `GMASTER_PLUGIN_DIR` → 平台数据目录；
2. 附带插件目录：`GMASTER_BUNDLED_PLUGIN_DIR`（空值禁用）→ `<可执行文件目录>/../plugins`（存在时）。

`gm_plugin::discover_all` 做分层合并，`Manifest.dir` 记录每个插件的来源目录，
`gm_sidecar::from_plugins` 按它解析可执行文件。被覆盖的目录记入 `PluginSet::shadowed`
（不算错误），`cooler plugin list` 会标出来。这是宿主的通用能力，任何插件都能放进
附带目录，宿主不区分“官方”和“第三方”。

发行包布局是 `bin/cooler` + `plugins/<id>/{plugin.toml,README.md,bin/…}`；
`scripts/bundle-plugins.sh` 构建 `plugins/*/driver` 并放进 `<dest>/<id>/bin/`，
`package.sh` 和 `install.sh` 调用它，装好即可认领。Windows 目标会给可执行文件加 `.exe`，
并改写清单里的 `executable`，因为 `resolve_executable` 按字面解析路径，不猜扩展名。

### 4. 平台只保留通用 USB 枚举：`gm-usb`

`cooler list`、`cooler doctor` 和真机 `cooler runtime` 需要枚举 USB 来生成
`DeviceDescriptor`。`cooler-usb` 里通用的枚举部分留在平台，改名为 `gm-usb`：
`list()` 返回描述信息，不打开设备、没有 Transport、不依赖任何驱动。`cooler list`
改为列出所有设备，并标出哪个已注册驱动认领它。

### 5. `Host::driver_registry(real, mock)` 的真实驱动只来自插件

删除 `driver_registry_with_plugins`。`real = true` 注册所有解析成功的插件驱动；
`runtime --mock` 传 `real = false`，仍然不启动任何插件进程（ADR 0012 的约束不变）。
`usb_backend_enabled` 改为平台语义，即 `gm-usb` 是否可用。`--mock` 的描述符改用中性
测试值 `1209:0001` Acme/TestPanel。

### 6. 守卫收紧为零容忍

`scripts/check-platform.sh` 的 allow-list 清空，pattern 扩为
`spartacus|l086|deepcool|mystique|0x3633`；依赖检查改为：平台 crate（核心三 crate、
`gm-host`、`gm-sidecar`、`gm-plugin`、`cooler-cli`）不得依赖 `deepcool-spartacus`，
`cargo tree` 失败本身也判失败。

## 后果

**得到：**

- V1 条件 3 的代码部分成立：`grep -rliE 'spartacus|l086|deepcool|mystique|0x3633' crates/`
  为空，宿主里没有任何内置真实驱动，删掉 `plugins/deepcool.spartacus/` 不影响平台编译与测试；
- 附带驱动的每一项能力（清单、置信度仲裁、超时、崩溃隔离、`plugin probe`），第三方插件都能拿到；
- 用户可以用同 id 插件替换附带驱动，不用改宿主；
- 原有行为都保留：L086 编解码、分包、sum16、会话命令去重、`acknowledged = false`、
  未验证档案带 `unverified`，测试也一起搬走了。

**代价 / 未解决：**

- 示例驱动从进程内调用变成每帧一次管道往返加 base64（ADR 0012 已评估，约 0.1 ms/帧）；
  24 fps 的真机回归仍待 Windows；
- 宿主自动挑选要求 `Medium` 以上置信度。示例清单写 `high`，比原来进程内的 `Verified`
  低一级：真机证据仍在，只是清单不能自称 verified。项目方如何授予 verified，留待签名
  与来源校验阶段决定；
- 插件进程按描述符自己打开设备，目前固定 interface 0（与旧行为一致）；
- `cooler probe/push/selftest/raw` 不再存在，文档和习惯要改成插件命令；
- 源码开发时，`plugins/<id>/bin/` 需要先跑 `./scripts/bundle-plugins.sh plugins debug`
  （`bin/` 已加入 `.gitignore`，不提交二进制）。

## 不做什么

- 不在宿主里保留“附带插件 id 白名单”或任何按 id 的分支；
- 不让 `resolve_executable` 猜扩展名或去 `target/` 里找二进制：宿主只认清单写的路径，
  开发期的便利由脚本提供；
- 不为附带插件提供签名豁免或更高的默认置信度。
