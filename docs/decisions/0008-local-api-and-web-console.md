# ADR 0008：本地 API 与 Web 控制台

- 状态：已接受
- 日期：2026-12-04
- 相关：[ADR 0004](0004-m4-headless-render-engine.md)、[ADR 0006](0006-configuration.md)、[ADR 0007](0007-diagnostics-and-logging.md)

## 背景

M4 完成了渲染引擎、五个场景和真实指标，但所有交互仍然是命令行参数。目标架构里的 Desktop Application 写的是 Tauri 2 + React + TS，但当前环境没有 WebKitGTK，也没有前端构建链；更重要的是，UI 需要的第一件东西不是窗口，而是**稳定的进程内契约**：状态是什么、指标从哪来、怎么切换场景、预览图怎么取。

如果先上 Tauri，会让"渲染/指标是否对"和"WebView 是否装好"纠缠在一起。先把契约做成 HTTP + JSON，任何浏览器都能验证，Tauri 之后可以只包一层壳。

## 决策

### 1. 新增 `gm-web`，标准库 HTTP 服务器

- `TcpListener` + 每连接一个线程，读完请求头就响应；不引入 `tokio`/`axum`/`hyper`；
- 同时跑一个预览渲染线程：按配置场景/主题以最高 15 fps 生成 480×480 PNG，HTTP 只读最新一帧；
- 静态资源（`index.html` / `style.css` / `app.js`）用 `include_str!` 编进二进制，单文件分发，无 CDN、无构建步骤；
- 默认监听 `127.0.0.1:3088`（`[web] bind` 可改），CLI 对非回环地址打印警告。

### 2. 只读为主的 API

| 方法 | 路径 | 作用 |
|---|---|---|
| GET | `/` `/style.css` `/app.js` | 控制台 |
| GET | `/api/health` | 帧数、uptime、版本 |
| GET | `/api/status` | 场景/主题/帧数/数据源/指标/历史曲线/警告 |
| GET | `/api/metrics` | 指标子集 |
| GET | `/api/scenes` | 场景列表 + 当前值 |
| GET | `/api/config` | 生效配置（含路径与解析警告） |
| GET | `/preview.png` | 最新一帧 PNG |
| POST | `/api/scene?name=` | 切换场景（立即生效，不落盘） |
| POST | `/api/theme?name=` | 切换主题（立即生效，不落盘） |

修改只接受 query 参数，不解析请求体 JSON——少一个 parser 就少一类攻击面。持久化仍归 `cooler config`，API 不写文件。

### 3. 控制台是"预览"，不是设备控制

- 页面页脚明确写"本地预览（未打开 USB 设备）"，设备状态为 `preview/mock`；
- 真机推流仍走 `cooler runtime`，避免浏览器里误操作和官方应用抢 USB；
- 指标可切 `--real`（Linux）或默认演示曲线，右上角与"运行信息"都显示数据源。

### 4. 安全边界

- 默认只监听回环；
- 响应带 `X-Content-Type-Options: nosniff` 与 CSP（`default-src 'self'`，禁止内联脚本/样式、禁止被 iframe）；
- 不做鉴权：本地回环 + 无敏感数据是当前边界；一旦要暴露到局域网，必须先加 token/鉴权（记录为未决项）。

### 5. 测试

- 7 项集成测试直接开 `127.0.0.1:0`，用 `TcpStream` 发原始 HTTP：首页/健康/场景/状态/配置/PNG/404/畸形请求/场景与主题切换/端口释放；
- 查询参数解码单测；
- 用无头 Chromium 截图验证视觉（`docs/images/studio.png`），截图不是测试，只是人工检查。

## 后果

**得到：**

- 浏览器里就能看实时预览、真实指标和曲线，切换场景/主题立即生效；
- JSON API 成为 Tauri 壳、脚本、未来移动端的共同契约；
- 单个 `cooler web` 进程即可演示，无需硬件；
- 新增 8 项测试（gm-web 7 + doc test 1）。

**代价 / 未解决：**

- 只预览不控制真机；"把当前场景推到真机"需要后续把 runtime 会话接入 gm-web；
- 控制台改动不落盘，刷新页面保留但重启丢失；持久化要显式 `cooler config set`；
- 每帧 PNG 编码比 JPEG 贵，因此预览上限 15 fps；
- 没有 WebSocket/SSE，状态靠 1 秒轮询；本地开销可接受；
- 没有鉴权，不能安全地绑定到 `0.0.0.0`。

## 不做什么

- 不引入前端框架或打包器：三个静态文件足够，且能离线构建；
- 不把控制台做成"驱动市场/插件商店"：V1 不做；
- 不在 HTTP 层直接打开 USB：设备生命周期只属于 runtime；
- 不声称 Web 控制台通过 = Tauri 桌面应用完成；原生窗口仍是后续工作。
