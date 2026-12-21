# 社区市场公共服务器（g-master.teacross.cc/v1/market）

- 状态：服务端 v0.1 已部署，代码与部署文件在 `services/market/`；地址是
  `https://g-master.teacross.cc`，市场 API 在 `/v1/market`，网页在 `/market`；
  运行在深圳节点 `120.79.240.137`（本机 nginx → `127.0.0.1:18092`）。
- 边界：这里是**公共服务器**的契约与运维说明。桌面端“社区浏览器”页面、Tauri 侧
  HTTP 客户端与安装器已接通，映射与行为见本文第 5 节。
- 相关文档：[sidecar 协议](protocol-sidecar.md)、[桌面端](desktop.md)、
  [插件清单解析](../crates/gm-plugin/src/lib.rs)、[服务端 README](../services/market/README.md)。

**路由规划**

```text
g-master.teacross.cc
  /                         302 -> /market
  /market                   市场网页：浏览
  /market/submit            市场网页：投稿
  /market/admin             市场网页：管理
  /v1/market/*              市场 API
  /v1/<name>                预留给后续公共服务的模块
```

同一域名下只把 `/v1/market` 划给市场；以后新增账号、设备同步或其他公共 API 时使用
新的 `/v1/<name>`，不需要再改市场路由。静态市场页固定在 `/market`，不占用根路径。

## 1. 它做什么，不做什么

服务器只做三件事：

1. 提供已通过审核的主题 / 场景 / 驱动插件目录、详情、预览图与 ZIP 下载；
2. 接收发布者投稿，并在上传阶段完成结构校验；
3. 给管理员提供人工审核、发布者令牌管理和版本撤回（yank）接口。

它**不执行、不加载、不渲染**任何投稿内容。驱动可执行文件只在用户机器上下载后
由客户端安装；服务端只检查清单、路径、体积和文件是否存在。人工审核、客户端
确认与操作系统的权限边界仍然是安全链条的一部分。

第一版不包含：用户账号 / OAuth、发布者自助注册、自动恶意软件扫描、插件签名、
客户端投票 / 下载量统计、删除已发布版本（只支持 yank）。数据规模暂时按“单进程
+ 一个 JSON 状态文件 + 内容寻址文件”设计，API 不暴露存储实现，后续可以换成数据库。

## 2. 资源模型

资源类型（`kind`）：`theme`、`scene`、`driver`。

`id` 来自 `plugin.toml` 的 `id`（`vendor.name`），`version` 来自清单的
`version`（`x.y.z`），`apiVersion` 来自清单的 `api_version`（当前只接受 `1`）。

**同一个 id 只能属于一种类型。** 客户端按 id 建插件目录，如果某个 id 同时是
主题和驱动，安装时会互相覆盖，因此服务端在投稿和审核阶段都拒绝跨类型复用。
被拒绝或撤回的投稿不占用 id；已发布版本即使被 yank 也继续占用 id。

目录只返回每个 `(kind, id)` 下**版本号最高且未 yank**的版本。版本比较按
`x.y.z` 数字段进行；yank 掉最新版本后，较旧的可用版本会重新成为最新。

## 3. 投稿包格式与校验

投稿接口接收**原始 ZIP 字节**（不是 multipart）。ZIP 根目录必须包含
`plugin.toml`，或者只有一个顶层目录且 `plugin.toml` 在其中；后者会在服务端被
去掉顶层目录，下载到的是规范化后的包。

服务端会执行这些检查：

| 项目 | 规则 |
| --- | --- |
| 包体 | 上传与规范化后的 ZIP 不超过 32 MiB |
| 解压 | 总解压体积不超过 64 MiB，条目不超过 2048 个 |
| 路径 | 不允许绝对路径、`\`、`..`、`.` 段、控制字符、Windows 保留名、大小写不敏感重名、文件/目录同名冲突 |
| 特殊文件 | 拒绝符号链接、设备文件、加密条目、非 UTF-8 条目名 |
| 清单 | 使用宿主同一个 `gm_plugin::parse_manifest` 严格解析；拒绝 `provider` 类型 |
| 主题 / 场景 | 只允许 `plugin.toml`、`README.md`、`LICENSE`、`LICENSE.md`、`CHANGELOG.md`、`NOTICE`、`preview.png/jpg/jpeg/webp` |
| 驱动 | `plugin.toml` 中的 `executable` 必须位于包内且不是 `plugin.toml`；规范化时给入口补上 Unix 执行位；包内其他文件不限制 |
| 预览 | 最多一个 `preview.*`；按文件头识别 PNG / JPEG / WebP，与扩展名不一致则拒绝，上限 2 MiB |
| 元数据 | 名称 ≤ 120 字符，描述 ≤ 2000 字符；来源地址只接受 `https://` |

规范化后的 ZIP 具有固定规则：`plugin.toml` 在根、条目按路径排序、不含目录条目、
固定 ZIP 时间戳（1980-01-01）。因此同一内容会得到稳定的 SHA-256。目录和下载
接口返回的是这个规范化包的摘要与大小。

第一版每个 `(kind, id, version)` 只有一个包。驱动如果要为不同平台提供不同
可执行文件，需要在包里放一个统一的启动器，或按不同版本发布；不能为同一
`id + version` 上传两个平台包。

## 4. 公开 API

API 基础地址：`https://g-master.teacross.cc/v1/market`。所有 JSON 响应使用
`application/json; charset=utf-8`。错误格式：

```json
{"error":{"code":"validation_error","message":"..."}}
```

常见状态码：`400` 参数错误、`401` 令牌无效、`403` 令牌被停用或权限不足、
`404` 资源不存在、`409` 版本/id 冲突、`413` 包体过大、`422` 包校验失败、
`429` nginx 限流、`500` 服务器内部错误。

### 4.1 健康检查与服务元数据

```http
GET /v1/market/health
GET /v1/market/meta
```

`/v1/market/health` 返回 `ok`、服务名、版本、API 版本和当前 UTC 时间。`/v1/market/meta` 返回
支持的 `kinds`、`platforms`、`maxPackageBytes` 和 `apiVersion`。

平台 token：`any`、`windows-x64`、`windows-arm64`、`linux-x64`、`linux-arm64`、
`macos-x64`、`macos-arm64`。`any` 只适用于纯数据包；驱动必须声明具体平台。

### 4.2 目录

```http
GET /v1/market/resources?kind=theme&q=synth&limit=24&cursor=...&platform=windows-x64&apiVersion=1
```

| 参数 | 说明 |
| --- | --- |
| `kind` | 可选：`theme` / `scene` / `driver` |
| `q` | 可选，≤100 字符，按 id / 名称 / 描述 / 发布者做不区分大小写的子串搜索 |
| `limit` | 1–100，默认 24 |
| `cursor` | 上一页响应的 `nextCursor`；不透明，客户端原样回传 |
| `platform` | 可选；传入后按客户端平台计算 `compatible` / `reason` |
| `apiVersion` | 可选；传入后与资源的 `apiVersion` 比较 |

响应：

```json
{
  "schemaVersion": 1,
  "items": [
    {
      "id": "acme.synthwave",
      "version": "1.0.0",
      "kind": "theme",
      "name": "Synthwave",
      "publisher": "ACME Labs",
      "description": "Neon grid palette",
      "apiVersion": 1,
      "platforms": ["any"],
      "previewKey": "<sha256>",
      "packageSize": 12345,
      "sha256": "<zip sha256>",
      "sourceUrl": "https://github.com/acme/synthwave",
      "license": "MIT",
      "changelog": "…",
      "publishedAt": "2026-12-21T09:52:11Z",
      "compatible": true
    }
  ],
  "nextCursor": "..."
}
```

`previewKey`、`sourceUrl`、`license`、`changelog`、`nextCursor` 都是可选字段，
没有时省略。`compatible` 在没传 `platform` / `apiVersion` 时按“未发现不兼容”
返回 `true`；客户端应始终带上自己的平台和 API 版本，并仍以本地校验为准。
`reason` 只在 `compatible=false` 时出现。

### 4.3 详情、版本、下载与预览

```http
GET /v1/market/resources/{kind}/{id}
GET /v1/market/resources/{kind}/{id}?platform=linux-x64&apiVersion=1
GET /v1/market/resources/{kind}/{id}/versions
GET /v1/market/resources/{kind}/{id}/{version}
GET /v1/market/resources/{kind}/{id}/{version}/download
GET /v1/market/previews/{previewKey}
```

- 不带版本号返回最新可用版本；`/versions` 返回该资源所有未 yank 版本，按版本号
  从高到低。
- `/download` 返回 `application/zip`，带
  `Content-Disposition: attachment; filename="<id>-<version>.zip"`、
  `ETag: "<sha256>"` 与长期不可变缓存头。ZIP 的 `sha256` 与详情中的一致。
- 预览图只能是已发布版本引用的 `previewKey`；待审核/已拒绝的预览不会公开。
- 已 yank 的版本在最新、版本列表和下载接口里都不可见，返回 `404`。

### 4.4 投稿

认证：`Authorization: Bearer <发布者令牌>`。

```http
POST /v1/market/submissions?platforms=windows-x64&sourceUrl=https%3A%2F%2Fgithub.com%2Facme%2Fpanel&license=MIT&changelog=...
Content-Type: application/zip

<ZIP 二进制>
```

查询参数都是可选的，但驱动必须通过 `platforms` 声明具体平台（逗号分隔，例如
`windows-x64,linux-x64`）；主题/场景不传时默认 `any`。`sourceUrl` 只接受
`https://`。`license` ≤ 64 字符，`changelog` ≤ 500 字符（元数据走查询参数，
避免 URL 过长）。

成功返回 `201`：

```json
{
  "id": "uuid",
  "status": "pending",
  "kind": "theme",
  "pluginId": "acme.synthwave",
  "version": "1.0.0",
  "name": "Synthwave",
  "sha256": "...",
  "packageSize": 493,
  "previewKey": "..."
}
```

同一 `(kind, id, version)` 只要还在待审或已发布，就不能再次投稿；被拒绝或撤回的
版本可以修改后重新提交。版本一经审核通过不可覆盖，只能发新版本。

最小命令行投稿：

```sh
curl -sS -X POST \
  'https://g-master.teacross.cc/v1/market/submissions?platforms=any&sourceUrl=https%3A%2F%2Fexample.com%2Fplugin' \
  -H "Authorization: Bearer $PUBLISHER_TOKEN" \
  -H 'Content-Type: application/zip' \
  --data-binary @acme.synthwave.zip
```

网页入口是 `https://g-master.teacross.cc/market`，投稿页是
`/market/submit`，管理员页是 `/market/admin`。

### 4.5 发布者查看 / 撤回投稿

```http
GET /v1/market/submissions?status=pending&limit=50&cursor=...
GET /v1/market/submissions/{id}
POST /v1/market/submissions/{id}/withdraw
```

发布者令牌只能看到和撤回自己的投稿；管理员令牌在 `GET /v1/market/submissions` 与
`GET /v1/market/submissions/{id}` 上可以看到全部投稿。`withdraw` 只允许待审核状态。

## 5. 与桌面端 V3 `Community` 接口的映射

交接文档里的客户端适配接口不需要理解服务端存储细节，按下面映射：

| V3 客户端方法 | 服务端调用 | 说明 |
| --- | --- | --- |
| `list({kind, query, cursor})` | `GET /v1/market/resources?...&platform=...&apiVersion=1` | 由 Rust 侧补上当前平台与 API 版本；响应映射到 `ResourceItem` |
| `detail(ref)` | `GET /v1/market/resources/{kind}/{id}/{version}` | 资源标识由客户端传入，不接收任意 URL |
| `download(ref)` | 客户端任务：`GET /v1/market/resources/{kind}/{id}/{version}/download` | 成功后校验 `sha256` 与 `packageSize`，再交给安装器 |
| 预览 | `GET /v1/market/previews/{previewKey}` | 由 Rust 获取图片字节，前端接收受控缩略图数据 |
| `install(jobId)` | 客户端本地操作 | 暂存、校验清单/路径/平台/API 版本、安装到用户插件目录、保留旧版本回滚 |

客户端安装时至少还要做：

1. 用宿主现有解析器重新解析 `plugin.toml`，核对 `id` / `version` / `kind` /
   `apiVersion` 与服务端响应一致；
2. 拒绝越界路径、符号链接、类型不符文件；主题/场景不得夹带可执行入口；
3. 驱动在运行前明确提示“以当前用户身份运行第三方程序”，由用户确认；
4. 运行中的驱动不要热替换；需要重启的明确提示；
5. 下载完成不自动改变正在推流的内容（与 V3 交互方向一致）。

`compatible` / `reason` 只是展示辅助，不能替代客户端本地的 API、平台和文件校验。

### 5.1 桌面端实现（2026-12-21 接通）

- 代码位置：`apps/desktop/src-tauri/src/community.rs`（网络、下载任务、校验与安装）、
  `apps/desktop/src-tauri/src/commands.rs`（`community_*` Tauri 命令）、
  `apps/desktop/src/pages.ts` 的社区页与 `apps/desktop/src/api.ts` 的类型化桥接。
- 社区源：默认 `https://g-master.teacross.cc/v1/market`；用环境变量
  `GMASTER_MARKET_URL` 覆盖，设为空字符串表示禁用社区（界面明确提示，不退回演示成功）。
  浏览器 mock 模式的目录标 `DEMO`，下载/安装直接报错，不伪造成功。
- 方法映射：
  - `community_list` → `GET /resources`，Rust 侧补 `platform` 与 `apiVersion=1`；
  - `community_detail` → `GET /resources/{kind}/{id}/{version}`；
  - `community_download` → 宿主先取详情，再下载到用户插件目录的
    `.gm-staging/downloads/`，流式写入并校验 `packageSize` 与 `sha256`；
  - `community_job` → 查询后台下载任务状态（下载中 / 校验中 / 可安装 / 失败）；
  - `community_install` → 客户端本地校验与安装，返回 `installed` 与 `restartRequired`；
  - `community_preview` → 仅接受 64 位十六进制 `previewKey`，由 Rust 取图后以 `data:` URL 交给前端；
  - `community_installed` → 扫描用户插件目录，供页面显示“已安装”。
- 本地校验：重新用 `gm_plugin::parse_manifest` 解析，核对 `id` / `version` / `kind` /
  `apiVersion`；拒绝越界路径、反斜杠、绝对路径、符号链接/特殊文件、加密条目、大小写
  重名与文件/目录冲突；主题/场景只允许数据文件白名单，驱动核对其 `executable` 在包内。
- 安装：先解压到用户插件目录下的 `.gm-staging/` 暂存目录，全部校验通过后才原子替换
  `<用户插件目录>/<id>/`；旧版本先移入备份，替换失败会恢复。安装主题/场景后刷新宿主
  目录（无需重启），安装驱动前要求用户确认并拒绝在推流运行中替换。
- 下载完成后用户仍需在详情页点击安装；安装不会自动改变当前场景或正在推流的内容。

## 6. 管理接口

所有 `/v1/market/admin/*` 都需要 `Authorization: Bearer <管理员令牌>`。管理员令牌来自
服务器环境变量 `GM_MARKET_ADMIN_TOKEN`，由部署脚本生成在
`/etc/gm-market.env`（权限 600）。

### 6.1 发布者令牌

```http
POST /v1/market/admin/publishers
Content-Type: application/json
{"name":"ACME Labs"}

GET  /v1/market/admin/publishers
POST /v1/market/admin/publishers/{id}/disable
POST /v1/market/admin/publishers/{id}/enable
```

创建发布者时返回明文 `token`（格式 `gm_pub_...`），**只显示这一次**；服务端只保存
`SHA-256(token)`。发布者名称不区分大小写唯一。停用后该发布者的所有新投稿、
投稿列表与撤回请求都会返回 `403`，已有待审投稿仍可由管理员审核。

```sh
curl -sS -X POST https://g-master.teacross.cc/v1/market/admin/publishers \
  -H "Authorization: Bearer $ADMIN_TOKEN" \
  -H 'Content-Type: application/json' \
  -d '{"name":"ACME Labs"}'
```

### 6.2 审核

```http
GET  /v1/market/admin/submissions/{id}/package
GET  /v1/market/admin/submissions/{id}/preview
POST /v1/market/admin/submissions/{id}/approve
Content-Type: application/json
{"note":"清单与来源已核对"}

POST /v1/market/admin/submissions/{id}/reject
Content-Type: application/json
{"reason":"主题包夹带了可执行文件"}
```

- 审核前应下载包检查并查看预览（网页管理页也提供下载检查）。
- 通过即发布，同 id 的旧版本自动退出“最新”但继续保留在版本列表中。
- 拒绝必须填写原因；被拒绝的投稿不再占用版本，发布者可重新投稿。
- 人工审核是第一版唯一的发布门槛。服务端没有自动病毒扫描，不要把它当作安全
  背书；驱动包尤其需要审查可执行文件、来源和许可证。

### 6.3 撤回 / 恢复版本

```http
POST /v1/market/admin/releases/{kind}/{id}/{version}/yank
{"reason":"发现与设备固件不兼容"}

POST /v1/market/admin/releases/{kind}/{id}/{version}/unyank
```

`yank` 后公开目录、版本列表和下载都不可见；旧数据保留，`unyank` 可恢复。
`yank` 不是删除，也不会从已经安装该版本的客户端移除代码。客户端若要支持
“已安装版本被撤回”的提醒，需要把已安装版本与目录/版本列表比较。

## 7. 部署

构建环境需要 Rust 工具链、`x86_64-unknown-linux-musl` target 和 `musl-gcc`。
发布包是静态链接的 Linux x86_64 可执行文件，不依赖目标机 glibc，也不需要
在目标机安装 Rust。

```sh
# 在仓库根目录
cargo test  --manifest-path services/market/Cargo.toml
cargo clippy --manifest-path services/market/Cargo.toml --all-targets -- -D warnings
services/market/deploy/package.sh

# 产物
# dist/gm-market-0.1.0-linux-x64.tar.gz
# dist/gm-market-0.1.0-linux-x64.tar.gz.sha256
```

上传并安装（深圳节点，root）：

```sh
scp dist/gm-market-0.1.0-linux-x64.tar.gz root@120.79.240.137:/root/
ssh root@120.79.240.137
cd /root
tar xzf gm-market-0.1.0-linux-x64.tar.gz
cd gm-market-0.1.0-linux-x64
./install.sh
```

`install.sh` 执行：

1. 创建系统用户 `gm-market`、`/opt/gm-market`、`/var/lib/gm-market`；
2. 安装 systemd 单元，生成 `/etc/gm-market.env`（管理员令牌，权限 600）；
3. 如 `g-master.teacross.cc` 证书不存在，先写临时 HTTP 配置并用 certbot webroot
   签发；需要指定邮箱时用 `CERTBOT_EMAIL=you@example.com ./install.sh`；
4. 安装 `/etc/nginx/conf.d/g-master.teacross.cc.conf`，`nginx -t` 后 reload；
5. 启动 `gm-market` 并检查本机 `/v1/market/health`。

不改动的旧配置会备份到 `/root/gm-market-backup-<时间>/`。升级时同样运行
`install.sh`（沿用已有 `/etc/gm-market.env`），它只替换二进制、单元和 nginx 配置。

部署后检查：

```sh
systemctl status gm-market
curl -fsS https://g-master.teacross.cc/v1/market/health
curl -fsS https://g-master.teacross.cc/v1/market/meta
```

## 8. 运维

### 环境变量

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `GM_MARKET_BIND` | `127.0.0.1:18092` | 只监听回环；由 nginx 对外 |
| `GM_MARKET_DATA_DIR` | `/var/lib/gm-market` | 状态与内容目录 |
| `GM_MARKET_ADMIN_TOKEN` | 必填 | 至少 16 字符；启动时只保留其 SHA-256 |

### 数据目录

```text
/var/lib/gm-market/
  state.json              # 发布者、投稿、发布记录；原子替换
  packages/<sha256>.zip   # 规范化后的包，内容寻址、不可变
  previews/<sha256>       # 预览图，内容寻址、不可变
  tmp/                    # 写入临时文件
```

第一版只允许**一个进程**访问数据目录。`state.json` 每次修改先在 `tmp/` 写完整
文件、fsync 后 rename；包和预览图按内容哈希写入，不覆盖。

### 备份

包与预览图不可变，`state.json` 是原子替换，所以运行中可以直接打包目录：

```sh
tar czf /root/gm-market-backup-$(date +%F-%H%M).tgz -C /var/lib gm-market
```

恢复时先 `systemctl stop gm-market`，解包回 `/var/lib/gm-market`，保持
`gm-market:gm-market` 0700 权限，再启动。建议同时用 systemd timer 或现有备份
任务定期执行。

### 日志与限流

- 应用日志：`journalctl -u gm-market -f`；内部错误只写 stderr，不把路径 / 令牌
  返回给客户端。
- nginx：`/var/log/nginx/g-master.teacross.cc.access.log` 与
  `g-master.teacross.cc.error.log`。
- 限流：普通请求每 IP 30 r/s（突发 40），`/v1/market/submissions` 每 IP 12 r/m（突发 5）。
  包体上限由 nginx 的 33 MiB 放行，再由应用按 32 MiB 精确拒绝。

## 9. 安全模型与已知限制

- **服务端不执行投稿代码。** 校验通过不代表插件安全；驱动仍是在用户机器上以
  当前用户身份运行的第三方程序。
- **令牌。** 发布者令牌只在创建时显示一次，服务端存 SHA-256；管理员令牌只在
  环境变量/环境文件中，启动后内存只保留哈希。两者都应避免进入 shell 历史、
  日志或仓库。
- **下载完整性。** `sha256` 证明“下载到的字节与服务端审核过的包一致”，不是发布者
  身份签名。HTTPS 与受信服务器是当前信任根。
- **没有自动安全扫描。** 需要人工审核包内容、来源、许可证与驱动行为；后续可以
  接入扫描、签名与权限声明。
- **没有删除接口。** 误发布或恶意版本用 yank 撤回；存储文件保留以便恢复和审计。
- **单实例 / JSON 状态。** 适合早期低频投稿；规模变大或需要多副本时，保持 API
  不变后迁移存储即可。
- **客户端侧风险。** 客户端安装器必须独立验证文件与清单，不能直接信任服务端
  `compatible` 字段。V3 关于驱动确认、暂存、回滚、不热替换的约束继续适用。
