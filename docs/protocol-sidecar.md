# 驱动 sidecar 协议 v1

- 状态：已实现
- 对应代码：`crates/gm-sidecar`（宿主侧代理 + 插件侧 `serve()`）、
  `crates/gm-sidecar/src/bin/demo.rs`（Rust 参考）、
  `docs/examples/plugins/acme.sidecar/bin/panel.py`（Python 参考）、
  `plugins/deepcool.spartacus/`（随发行包附带的真实设备插件，走同一协议）
- 决策记录：[ADR 0012](decisions/0012-driver-sidecars.md)

## 1. 边界

驱动插件是**独立进程**，宿主通过它的 stdin/stdout 交换 JSON 行。宿主从不把插件代码
加载进自己的地址空间，因此：

- 插件可以用任何语言写，不需要 Rust ABI；
- 插件崩溃 / 卡死只影响自己那台设备；
- 设备由插件按描述符自己打开，宿主不代持 USB 句柄，也不借出句柄；
- 宿主只负责匹配、调度和把已编码的帧交给插件。

这不是沙箱：插件以当前用户身份运行，能读写用户能读写的一切。签名、安装器、
权限声明（例如只允许某 VID/PID）仍是后续阶段。

## 2. 传输

| 项目 | 规则 |
|---|---|
| 通道 | 子进程的 `stdin`（宿主 → 插件）与 `stdout`（插件 → 宿主） |
| 编码 | UTF-8，一行一个完整 JSON 对象，`\n` 结尾 |
| 单行上限 | 4 MiB（`MAX_LINE_BYTES`），超限视为协议错误 |
| stderr | 透传给宿主终端，只用于日志；**不得**写协议数据 |
| 并发 | 同一进程内**只有一个在途请求**；应答必须带相同 `id` |
| 超时 | 默认 5 秒/请求；超时即杀掉进程，之后所有调用返回 `Transport` 错误 |
| 帧数据 | base64（标准字母表，带 `=` 填充） |

启动方式：

```text
<plugin-dir>/<vendor.name>/plugin.toml   [driver] executable = "bin/panel.py"
```

宿主以插件目录为工作目录之外的位置启动可执行文件（当前不设置 cwd），只传环境变量
继承；可执行文件必须真实存在且位于插件目录内（解析符号链接后校验）。

插件目录按优先级扫描两处，同 id 时前者覆盖后者：

1. 用户插件目录：`--plugin-dir`，否则 `GMASTER_PLUGIN_DIR`，否则平台数据目录
   （Linux `~/.local/share/g-master/plugins`，Windows `%APPDATA%\g-master\plugins`）；
2. 随发行包附带的插件目录：`GMASTER_BUNDLED_PLUGIN_DIR`（空值表示禁用），否则
   `<cooler 所在目录>/../plugins`（存在时）。

两处的插件走完全相同的清单校验、可执行文件解析和注册表仲裁；宿主不区分“附带”与“第三方”。
`executable` 按字面解析，Windows 发行包里的清单写 `bin/<name>.exe`（`scripts/bundle-plugins.sh`
打包时自动改写）。

## 3. 信封

请求：

```json
{"id":1,"method":"capabilities","params":{}}
```

成功应答：

```json
{"id":1,"result":{...}}
```

失败应答：

```json
{"id":1,"error":{"code":"driver","message":"面板没有响应"}}
```

规则：

- `id` 必须是非负整数且与请求一致；不匹配是致命协议错误；
- `result` 与 `error` 只能出现一个；
- 未知字段忽略（向前兼容）；未知 `error.code` 按 `driver` 处理；
- 宿主不接受空行以外的任何非 JSON 输出。

## 4. 握手：`hello`

宿主在进程启动后立刻发送：

```json
{"id":1,"method":"hello","params":{"protocol":1,"driver":"acme.panel"}}
```

插件应答：

```json
{"id":1,"result":{"protocol":1,"name":"ACME Panel"}}
```

- `protocol` 必须等于宿主支持的版本（当前 `1`），否则宿主杀掉进程并报错；
- `name` 可选，用于日志和 `cooler plugin probe` 展示；
- `hello` 之外的任何方法在握手前调用都属于插件 bug，宿主不会这样调用。

## 5. 方法

### 5.1 `connect`

```json
{"id":2,"method":"connect","params":{"descriptor":{
  "vid":12092,"pid":1,"interface":0,
  "vendor":"ACME","model":"ST-9","serial":"S1","revision":"1.2"
}}}
```

`result` 为 `null`。`serial` / `revision` 可能为 `null`。插件应在此打开设备或建立
自己的传输；失败用 `error` 返回。每次重连宿主都会重新 `hello` + `connect`。

### 5.2 `capabilities`

`params` 为空对象，`result`：

```json
{
  "schema_version": 1,
  "width": 480,
  "height": 480,
  "formats": ["jpeg"],
  "orientation": [0],
  "preferred_fps": 24,
  "max_fps": 24,
  "supports_partial_update": false,
  "still_image": true,
  "animation": true,
  "video": false,
  "brightness": false,
  "unverified": false
}
```

- `formats` 只接受 `rgb565`、`rgb888`、`jpeg`；未知格式拒绝；
- 宿主执行与内置驱动相同的 `DisplayCapabilities::validate()`（尺寸非零、`max_fps > 0`、
  `preferred_fps <= max_fps`、`video => animation`）；
- 没有真机证据的参数必须 `unverified = true`；把它写成 `false` 等于宣称实测。

### 5.3 `begin_session`

`params` 为空对象，`result` 为 `null`。只在 `connect` 之后、`submit` 之前调用一次；
重连后再次调用。用于发送开流 / 复位等一次性命令。

### 5.4 `submit`

```json
{"id":4,"method":"submit","params":{"frame":{
  "kind":"video","seq":7,"data":"/9j/4AAQSkZJRg..."
}}}
```

- `kind`：`still`（不可丢）或 `video`（可丢）；
- `seq`：设备内单调递增序号，仅用于诊断；
- `data`：base64 编码的完整帧（通常就是 JPEG 字节）。

`result`：

```json
{"bytes":30123,"packets":61,"elapsed_us":1500,"acknowledged":false}
```

- `bytes` / `packets` / `elapsed_us` 缺失按 0 处理，`acknowledged` 缺失按 `false`；
- **只有设备真的确认消费了帧才能写 `acknowledged: true`**。没有回执的传输必须写
  `false`；宁可少报，也不要让宿主的统计变成假的；
- 空帧在宿主侧就被拒绝，不会发到插件。

### 5.5 `command`

```json
{"id":5,"method":"command","params":{"name":"fan","payload":"AAEC"}}
```

`result`：`{"reply":"<base64>"}`，或 `null` 表示无返回。插件不支持该命令时返回
`unsupported` 错误，宿主不会回退到其它通道。

### 5.6 `disconnect`

`params` 为空对象，`result` 为 `null`。宿主随后丢弃该进程（关闭 stdin 并 kill）；
即使插件不应答，宿主也会回收进程。`disconnect` 被视为尽力而为：宿主不会因为它的
失败而改变设备状态机。

## 6. 错误码

| code | 宿主映射 | 含义 |
|---|---|---|
| `not_found` | `Error::NotFound` | 设备 / 资源不存在 |
| `driver` | `Error::Driver` | 驱动层失败（协议、回执、设备错误） |
| `transport` | `Error::Transport` | 字节传输失败 |
| `unsupported` | `Error::Unsupported` | 方法 / 命令未实现 |
| `capability` | `Error::Capability` | 帧或能力违反约定 |
| `not_ready` | `Error::NotReady` | 当前状态不允许该操作 |
| `already_known` | `Error::AlreadyKnown` | 重复设备 |
| `protocol` | `Error::Driver("sidecar 协议错误: …")` | 信封 / 版本问题 |

错误对象至少包含 `code` 与 `message`。`not_ready` 可以额外带可选的
`device` / `state` 字符串字段，让宿主无损还原 `Error::NotReady`；只发
`code` + `message` 的旧 sidecar 仍按规范文本解析，未知 `code` 仍降级为
`Error::Driver`。

## 7. 进程生命周期

```text
spawn → hello → connect → capabilities → begin_session → submit* → disconnect → exit
                     ↑                                        │
                     └──────────── 重连时重新 spawn ──────────┘
```

- 进程退出、写管道失败、响应 id 不匹配、超时：该次调用返回错误，进程被 kill；
- `DeviceSession` 收到错误后进入 `Error`，由运行时决定是否 `recover()`；
- 宿主 `Drop` 时会 kill + wait，避免残留插件进程；
- 插件可以自行退出，宿主会在下一次调用时发现 EOF 并报 `transport` 错误。

## 8. 最小实现

一个能通过 `cooler plugin probe` 的插件只需处理：

1. `hello`（返回 `protocol: 1`）；
2. `connect`（接受 descriptor）；
3. `capabilities`（返回合法能力对象）；
4. `begin_session`、`disconnect`（返回 `null`）；
5. `submit`（接收 base64 帧）。

参考实现：

- Rust：`crates/gm-sidecar/src/bin/demo.rs`（`gm-sidecar-demo`，用于测试与参考）。
  Rust 插件只需实现 `gm_core::DisplayDriver`，在 `main` 里调用
  `gm_sidecar::serve(&mut driver, name)`，信封、握手、base64、错误码都由它处理；
- Python：`docs/examples/plugins/acme.sidecar/bin/panel.py`（约 150 行，零依赖）。

```bash
cargo build -p gm-sidecar
cargo run -p cooler-cli -- plugin probe acme.sidecar --plugin-dir docs/examples/plugins

# 生成自己的骨架（Python 或 Rust），协议层已经接好
cargo run -p cooler-cli -- plugin new acme.panel --vid 0x2e3c --pid 0x0001 --lang rust
```

## 9. 版本化

- `api_version`（清单）与 `protocol`（hello）当前都为 `1`；
- 新增可选字段不升版本；改变字段语义、删除字段或改变握手顺序必须升版本；
- 宿主遇到更高版本会拒绝启动该插件，而不是猜测兼容性。
