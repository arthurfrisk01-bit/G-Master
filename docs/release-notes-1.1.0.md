# G-Master 1.1.0

**社区市场版本（预发布，待 Windows 真机复验）。** 桌面端接入公共市场：社区浏览、
下载、校验和安装闭环；公共市场服务端 v0.1 已部署上线，并预置三款驱动插件供试用。

## 本版新增

- **桌面端“社区”页**：按主题 / 场景 / 驱动筛选，支持搜索、游标分页、详情、预览图与
  安装状态；详情展示发布者、版本、平台、API 版本、包大小、SHA-256 与来源。
- **下载与本地校验**：Rust 侧后台下载，校验 `packageSize` 与 `sha256`；安装前重新
  解析 `plugin.toml`，核对 id / version / kind / apiVersion；拒绝越界路径、反斜杠、
  符号链接/特殊文件、加密条目、大小写重名，以及主题/场景包中的可执行文件。
- **安装与回滚**：暂存目录校验通过后原子替换用户插件目录，旧版本保留备份供失败恢复；
  主题/场景安装后本地目录刷新，驱动安装需用户明确确认，推流运行中不热替换。
- **公共市场服务端 v0.1**：目录 / 详情 / 下载 / 预览 API、发布者令牌投稿、人工审核、
  yank，以及浏览 / 投稿 / 管理网页；契约与部署见 [marketplace.md](marketplace.md)。
- **市场预置驱动**：
  - `deepcool.spartacus`（Windows x64，DeepCool SPARTACUS L086 屏驱动）
  - `deepcool.assassin-v`（Windows x64，DeepCool ASSASSIN V VISION H623 屏驱动）
  - `acme.sidecar`（Linux x64，最小 Python sidecar 示例驱动）
- **源配置**：默认 `https://g-master.teacross.cc/v1/market`，可用环境变量
  `GMASTER_MARKET_URL` 覆盖；设为空字符串表示禁用社区。

## 已知限制

- 本版是**预发布**：社区页与下载/安装闭环尚未在 Windows 真机上完成安装级复验。
- 市场第一版只支持同一 `(kind, id, version)` 一个包；两款 DeepCool 驱动当前只发布
  `windows-x64` 包，Linux 包待后续版本发布。
- 市场没有插件签名、沙箱与自动恶意软件扫描；客户端只校验结构与摘要，不代表发布者可信。
- `acme.sidecar` 是 Python 示例驱动，仅适用于 `linux-x64`，Windows 客户端会显示不兼容。
- 24 fps 真机长稳推流、桌面端 UI 自动化、多设备并发等 V1 遗留项仍在
  [status.md](status.md) 跟踪。

## 安装

Windows 从 [GitHub Releases](https://github.com/arthurfrisk01-bit/G-Master/releases)
下载 `G-Master-1.1.0-Setup-x64.exe`；绿色版 `G-Master-1.1.0-windows-x64.zip` 也在同一
发布页。桌面端细节见 [desktop.md](desktop.md)，社区市场见
[marketplace.md](marketplace.md)。

## 许可

- 代码：[GPL-3.0-or-later](../LICENSE) + [GPLv3 §7(b) 署名条款](../LICENSE-ADDITIONAL-TERMS.md)；
- 文档：[CC BY 4.0](LICENSE-DOCS.md)；
- 驱动骨架与示例：MIT-0；
- 名称与 Logo 不在许可范围，见 [TRADEMARK.md](../TRADEMARK.md)。

第三方驱动插件是独立 sidecar 进程，不受 GPL 约束，可自选许可。
本项目与任何设备厂商无关，产品名与商标归各自所有者，见 [NOTICE](../NOTICE)。
