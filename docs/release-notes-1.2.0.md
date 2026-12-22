# G-Master 1.2.0

**V3 桌面工作台版本。** 在 1.1.0（社区市场预发布）基础上重做桌面工作台，加入按设备
独立配置、自动推流与重试、驱动安装暂停/恢复、Windows 温度采集，以及第三个随包驱动
插件 TCOMAS CF500。

## 本版新增

- **三块工作台页面**：
  - `系统状态`：CPU / GPU / 内存、性能趋势、设备匹配与推流状态；
  - `硬件配置`：选择设备或本地预览，切换场景与主题，调整帧率与 JPEG 画质，应用或撤销；
  - `全局设置`：JPEG 画质、深色模式、登录自启、目录、运行时日志与版本信息。
- **独立设备配置**：设备以序列号哈希标识，没有序列号时退回 USB 端口路径哈希；配置单独
  保存在 `devices/<key>.toml`，同型号多台设备不再共用一份设置。
- **自动推流**：工作台启动后自动尝试推流所有匹配到驱动的设备；运行时异常退出约 5 秒后
  重试。手动停止后本次会话保持停止，直到再次点击启动。安装 / 更新驱动前暂停推流，完成后
  按用户意图恢复。
- **Windows 温度**：AMD 显卡通过 ADL PMLog 读取；CPU 可从 LibreHardwareMonitor /
  OpenHardwareMonitor 的 WMI 数据源读取，或使用 `docs/Start-CpuSensor.ps1` 启动的独立
  采集进程（需手动安装签名版 PawnIO）。读不到时如实显示“不可用”，不用 GPU 温度冒充
  CPU 温度，也不使用 ACPI 热区。
- **TCOMAS CF500（FLW 星珀）驱动插件**：随包提供，协议来自真机抓包与官方应用逆向；
  当前标注 `confidence = "medium"`、`unverified = true`，等待真机回归。
- **CLI 与脚本**：`cooler runtime --device-path`、`scripts/check-windows-gnu.ps1`；工作台
  预览改为 JPEG 并支持画质参数。

## 行为变化

- 桌面端启动（包括登录自启的 `--silent`）后会持续尝试推流；退出工作台会结束运行时的
  子进程。推流前请退出占用设备的厂商软件。
- 驱动安装不再要求在界面里手动停止推流：桌面端会先暂停，安装完成后恢复原意图。
- 安装 / 卸载不再按进程名强制结束无关进程；如果目标目录里的程序正在运行，会先提示退出。
- 配置保存失败时不会删除最后一份可用配置；桌面端只启动安装目录或 `GMASTER_CLI` 指定的
  `cooler`，不再从 `PATH` 猜测。

## 验证边界

本版在 Linux 上完成 workspace / 桌面 / 市场测试与 Clippy、前端构建和平台 / 版本守卫。
Windows 真机记录来自交接：单台设备 150 帧推流与工作台启停通过；多台设备并行、在线换
驱动全流程和全新系统安装尚未实测。TCOMAS CF500 插件尚未在真机上回归。
独立 CPU 采集需要手动安装 PawnIO 并保持采集窗口运行，重新登录后需再次启动。

## 安装

Windows 从 [GitHub Releases](https://github.com/arthurfrisk01-bit/G-Master/releases)
下载 `G-Master-1.2.0-Setup-x64.exe`；绿色版 `G-Master-1.2.0-windows-x64.zip` 也在同一
发布页。桌面端细节见 [desktop.md](desktop.md)，社区市场见 [marketplace.md](marketplace.md)。

## 许可

- 代码：[GPL-3.0-or-later](../LICENSE) + [GPLv3 §7(b) 署名条款](../LICENSE-ADDITIONAL-TERMS.md)；
- 文档：[CC BY 4.0](LICENSE-DOCS.md)；
- 驱动骨架与示例：MIT-0；
- 名称与 Logo 不在许可范围，见 [TRADEMARK.md](../TRADEMARK.md)。

第三方驱动插件是独立 sidecar 进程，不受 GPL 约束，可自选许可。
本项目与任何设备厂商无关，产品名与商标归各自所有者，见 [NOTICE](../NOTICE)。
