# ADR 0001：以 G-Master 平台为目标，保留首个纵向切片

- **状态：** Accepted
- **日期：** 2026-12-04
- **决策者：** G-Master 项目
- **相关文档：** G-Master 项目计划书 v0.1.0-draft

## 背景

仓库里已经有一个可运行的单设备驱动：`cooler-core` / `cooler-usb` / `cooler-cli`，打通了 DeepCool SPARTACUS（`3633:0027`）的 L086 协议，并完成真机推流。

但 G-Master 的项目目标是**通用 USB 显示设备管理平台**：多厂商、多设备、统一桌面体验、Widget / 布局、按需取用的驱动库。当前实现只是这个平台的一个纵向切片。

两者之间存在明显的定位差异：

- 当前 README / 代码命名是“cooler”，面向 PC 散热器屏幕，CLI 优先，单设备；
- 计划书要求的是“Universal Display Runtime & Management Platform”，桌面 UI，多设备，驱动与内容解耦；
- 当前路线图曾把风扇 / RGB 列入后续阶段，而计划书把设备控制列为 V1 非目标。

如果不记录这次定位选择，后续开发很容易在“继续打磨单设备 CLI”和“搭平台骨架”之间来回漂移。

## 决策

1. **采用 G-Master 平台作为产品目标。** “cooler”只作为第一个 Adapter / Phase 0 硬件验证切片的代号，不再作为最终产品名。
2. **保留当前 `cooler-*` 代码，不重写。** 它的 `Transport` / `Profile` / `ScreenProtocol` 分层和 L086 真机证据是平台的起点；重写会丢掉已经验证过的硬件结论。
3. **暂不立即重命名 crate。** 平台骨架（M1）完成前保留 `cooler-*`，避免一次文档更新变成大规模机械重命名；M1 后再迁移为 `gm-*` / `drivers/*`。
4. **Windows 传输继续使用 nusb + WinUSB。** 它直接复用系统已绑定的 WinUSB 驱动，符合计划书“WinUSB 优先”的方向，也避免 libusb DLL 依赖。后续如需 HID / Serial，新增 Transport Backend，而不是改协议层。
5. **第一个 Adapter 只接受已编码 JPEG。** 480×480 JPEG 是 SPARTACUS 的真机事实；不在 core 里引入 `image` / 字体依赖。图像准备、缩放、传感器面板放到未来的 Render / Provider 层。
6. **CLI 保留为调试和验收工具。** 产品化界面必须是 Desktop Application + IPC，不允许 UI 直接打开 USB；`raw` 命令只用于开发，产品构建中移除或 feature-gate。
7. **V1 不做风扇 / 水泵 / RGB。** 先完成显示平台和至少两种设备方案；设备控制留到平台稳定之后，避免产品滑向“散热器控制中心”。
8. **V1 使用内置驱动注册表，不做在线市场。** 驱动包 manifest、签名、权限声明和版本兼容是后续阶段；首版先把 Adapter 边界和 `verified` 语义做对。

## 影响

### 正面

- 当前硬件验证成果被保留，并有了明确的平台归属；
- 后续工作顺序清晰：M1 平台骨架 → 第二款真机 / 第二协议 → 桌面 UI；
- 文档可以诚实区分“已实现”与“目标”，不再把单设备切片说成平台；
- 为社区驱动库保留了 `DisplayDriver` / Driver Registry 的演进路径。

### 代价

- 短期内仓库名、crate 名、文档名不完全一致（`cooler-*` vs G-Master）；
- M1 需要新增一层平台抽象，现有 CLI 的 `DEFAULT_VID/PID`、`ProtocolKind` 枚举和 `raw` 命令都要逐步收口；
- 在 M1 完成前，新增第二种协议仍会触碰 core，不能宣称“只加一条档案”。

### 风险与缓解

| 风险 | 缓解 |
|---|---|
| 平台骨架拖延，继续打磨单设备 CLI | 把 M1 设为下一阶段唯一主线；M2 之后的设备扩展必须等 M1 接口稳定 |
| 文档过度承诺 | README / architecture 明确标注“当前 / 目标”；未验证能力标 `unverified` |
| 命名迁移造成大面积 diff | M1 完成后一次性迁移；迁移前用文档说明 `cooler-*` 的历史含义 |
| `raw` 被产品误用 | 开发构建可用，发布构建 feature-gate 或移除 |
| 开源许可不完整 | 发布前补齐 `LICENSE-MIT` / `LICENSE-APACHE`，确定 CLA / DCO 与驱动签名策略 |

## 备选方案

1. **把项目定位改成纯 cooler 工具。** 放弃多厂商平台、Widget / 布局和驱动库。这样当前代码几乎不用动，但与项目计划书的目标相反，否决。
2. **立即重命名为 gm-* 并重构目录。** 视觉上更一致，但会把时间花在机械改动上，且 M1 接口未定，容易二次返工。推迟到 M1 之后。
3. **先做 Tauri UI，再补 Runtime。** 能把界面快速做出来，但会把单设备、单协议假设固化进 UI，后续多设备 / 多协议要重写。否决。
4. **把风扇 / RGB 与显示平台一起做。** 扩大首版范围，违背计划书非目标。推迟到 V1 之后。

## 后续行动

- [ ] M1：落地 `DisplayDriver` trait、`DisplayCapabilities`、`DeviceManager` 状态机、`MockDisplayDriver`、IPC 契约。
- [ ] Phase 0：再取得至少 2 款不同设备，覆盖至少 2 种通信方案。
- [ ] 把 L086 从 `cooler-core` 收进独立 Adapter 模块，core 不再出现 `ProtocolKind::L086`。
- [ ] 设计 `raw` 的 feature gate / 移除方案。
- [ ] 补齐 LICENSE 与贡献指南。
- [ ] 更新 README 的目录结构，反映最终的 `apps/`、`crates/`、`drivers/`、`providers/`、`schemas/` 布局。
