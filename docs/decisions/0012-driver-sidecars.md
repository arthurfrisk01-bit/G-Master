# ADR 0012：驱动插件——独立进程 + stdio JSON-RPC

- 状态：已接受
- 日期：2026-12-04
- 相关：[ADR 0009](0009-plugin-foundation.md)、[ADR 0011](0011-composition-root.md)、[架构 §10.1](../architecture.md)

## 背景

ADR 0009 把内容插件（主题包、场景包）做成纯数据，并明确把驱动插件留到后面。到
插件化之前，`Host::driver_registry` 里仍然只有编译进二进制的 L086 与 mock：第三方
设备想接入，必须改 core 的 `Profile` 或拿到本仓库的提交权限，这与"很多产品以插件
下载"的方向直接冲突。

驱动插件比内容插件危险得多：它要碰 USB、要处理 24 fps 的帧流、可能崩溃或卡死。
可选形态大致有三种：

| 形态 | 隔离 | 语言 | 代价 |
|---|---|---|---|
| 动态库（cdylib） | 无（同进程崩溃） | 需要 Rust ABI / C ABI | 版本、panic、double free |
| WASM | 强 | 需 WASM 运行时与 USB 授权模型 | 性能与生态都不成熟 |
| **独立进程（sidecar）** | 进程级 | 任意 | 一次管道往返 / 帧 |

## 决策

### 1. 驱动插件 = 子进程 + stdio JSON-RPC

- 一行一个 JSON 对象，UTF-8，带请求 `id`，同一进程内只有一个在途请求；
- 方法只有 `hello` / `connect` / `capabilities` / `begin_session` / `submit` /
  `command` / `disconnect`；
- 帧以 base64 传输。30 KB 的一帧膨胀到约 40 KB，本地管道往返在 0.1 ms 量级，
  相对 24 fps（41 ms/帧）可以忽略；
- 协议全文见 [`docs/protocol-sidecar.md`](../protocol-sidecar.md)。

选择单在途请求而不是多路复用：设备本来就只有一条命令流，顺序语义比吞吐重要；
宿主因此可以把"响应 id 不匹配"直接当致命错误，而不是维护乱序缓冲。

### 2. 清单只描述"怎么启动"和"认领谁"

```toml
kind = "driver"

[driver]
executable = "bin/panel.py"   # 相对插件目录，禁止绝对路径与 ..
transport = "stdio"           # v1 只有 stdio
vid = 0x2e3c                  # 或 match_any = true（模拟器）
pid = 0x0001
confidence = "high"           # low / medium / high
```

- `executable` 在解析时做语法校验，在发现后做 canonicalize + "必须仍在插件目录内"
  校验，防止符号链接逃逸；
- `confidence` 没有 `verified`：真机证据只能由项目方授予，manifest 不能自称；
- `match_any` 与 `vid/pid` 互斥；不写 `match_any` 时至少要有一个 USB id。

### 3. 宿主是唯一知道 sidecar 的地方

- `gm-sidecar` 只依赖 `gm-core` / `gm-json` / `gm-plugin`，不知道 L086 或 CLI；
- `gm-host` 在装配时调用 `from_plugins`，把可执行文件解析成 `SidecarFactory`，
  失败进 `plugin_errors`（非致命）；
- `Host::driver_registry` 保持"只含内置驱动"，新增
  `Host::driver_registry_with_plugins` 显式加入插件驱动。

分开两个方法是有意的：`runtime --mock` 必须保持进程内、可重复、不启动第三方进程；
真机 runtime 才使用插件注册表。

### 4. 自动挑选只接受 `Medium` 以上置信度

`cooler runtime` 枚举 USB 后，让注册表认领设备，而不是继续用内置型号表过滤——
否则插件设备永远进不了运行时。但自动挑选会跳过 `Low` 置信度的认领：
`match_any` 的模拟器、从兄弟型号推断的参数都不应该悄悄接管一台真实设备。
`cooler plugin probe` 不受此限制，它本来就是显式操作。

### 5. 每次调用有超时，超时就杀进程

读 stdin/stdout 由独立线程完成，调用方用 `recv_timeout` 等待。默认 5 秒；超时后
kill 子进程并把后续调用固定为 `Transport` 错误，而不是留下一个半读的管道。`Drop`
时再 kill + wait 一次，避免残留进程。

## 后果

**得到：**

- 第三方设备可以只发一个目录 + 一个可执行文件接入，不需要改 core、不需要重编译；
- 插件崩溃 / 死循环不会拖垮宿主，只会让该设备进入 `Error` 并可 `recover()`；
- 协议有 Python 与 Rust 两份参考实现，语言不是门槛；
- `cooler plugin list` 显示驱动的可执行文件、匹配规则和置信度；
  `cooler plugin probe <id>` 做握手 / 能力的端到端体检，不写设备、不推帧；会话初始化属于会写设备的动作，只在 `--frames` / `runtime` 时做。

**代价 / 未解决：**

- 每帧多一次序列化 + base64 + 管道写；30 KB 帧约 40 KB，尚未做二进制通道或共享内存；
- 没有 sandbox：插件以用户身份运行，签名、来源校验、权限声明（只允许某 VID/PID）、
  安装/卸载/更新都还没有；
- 没有 stderr 收集与日志轮转整合，插件日志直接透传到宿主终端；
- 一次只能自动挑一台被认领的设备（与 M2/M3 的单设备假设一致）；
- Windows 下不隐藏控制台窗口，且示例 Python 插件依赖系统 Python。

## 不做什么

- 不加载动态库、不引入 WASM、不做进程内脚本解释器；
- 不跨进程传递 USB 句柄——插件按描述符自己打开设备，宿主只传描述符与已编码帧；
- 不做插件市场、评分、自动更新、静默安装；
- 不把 `match_any` 的插件放进自动挑选路径。
