# 抓包记录：DeepCool 官方应用的 USB 调用

目标：拿到 SPARTACUS（3633:0027，应用内部代号 `l086`）的厂商私有命令语义。

## 环境坑（都已绕过，值得记下来）

| 现象 | 原因 | 处理 |
|---|---|---|
| `DeepCool.exe` 启动即退出，ExitCode 0，无日志 | 环境继承了 `ELECTRON_RUN_AS_NODE=1`，Electron 被当成 Node 跑 | 启动前 `Remove-Item Env:ELECTRON_RUN_AS_NODE` |
| 传 Chromium 参数报 `bad option` | 同上，参数被当 Node 参数解析 | 同上 |
| `NODE_OPTIONS=--require` 不生效 | 安装包关掉了 Electron 的 nodeOptions fuse | 改用 `--inspect-brk` + CDP 注入 |
| CDP 求值报 `process is not defined` | 默认执行上下文不是主进程主脚本上下文 | 枚举 `Runtime.executionContextCreated`，逐个试到能看见 `process` 的那个 |

## 注入点（node-usb 2.14.0）

第一次挂 `Endpoint.prototype.transfer` 完全无效，因为：

* 基类 `Endpoint` **没有** `transfer`，它定义在 `InEndpoint` / `OutEndpoint` 子类里；
* 两者共用 `Endpoint.prototype.makeTransfer`，返回的 `Transfer` 对象再 `.submit(buffer)`；
* `device.js` 导出的类是 `ExtendedDevice`，不是 `Device`。

最终挂载点：

```js
Endpoint.prototype.makeTransfer   // 包一层：记录 submit 的 buffer + 完成回调
ExtendedDevice.prototype.controlTransfer  // 沿原型链找到真正持有者
```

在运行中的应用里验证过生效：`endpointHooked: true, deviceHooked: true`。

## 实际抓到的流量

应用启动后约 1 秒，只有 3 条控制传输（识别设备）：

```json
{"k":"ctl","type":128,"req":6,"val":769,"idx":1033,"len":255,"vid":13875}
{"k":"ctl","type":128,"req":6,"val":770,"idx":1033,"len":255,"vid":13875}
{"k":"ctl","type":128,"req":6,"val":771,"idx":1033,"len":255,"vid":13875}
```

即 `GET_DESCRIPTOR(STRING)` 读厂商/产品/序列号，`vid=13875=0x3633`。

之后**没有任何 bulk 传输**：应用开了设备（我们的 driver 此时打不开，报 error 5），但不发帧。

## 为什么没有帧

应用自身处于半初始化状态：

* `l086/changeDisplayMode` → `设置通用配置-更改布局失败`
* `l086/getPreset` → `code:10000, Failed to obtain preset`
* 日志：`获取主主题 undefined:undefined 过程中：未找到当前的主题：undefined_preset_undefinedNotFound`
* 启动页 `launch.html` 的引导链（`worker/loadusb` → `worker/ready`）在调试实例里没有正常完成

也就是说：**技术上注入是通的，卡在应用状态**（主题/预设丢失），不是卡在钩子。

## 顺带拿到的情报：`l086` 的功能通道

从主进程 `ipcMain._invokeHandlers` 读到的完整通道表（与 SPARTACUS 相关部分）：

```
l086/playerConfigurationSearch | Set | List
l086/modelConfigurationSearch  | Set | List
l086/changeDisplayMode
l086/setElementDataCurrent | getElementDataCurrent | defaultElementDataCurrent | delElementDataCurrent
l086/getPreset | setPreset | delPreset | renamePreset | listPreset | presetThumbnail | getPresetActiveStatus
l086/checkFirstEnter | completeGuide
l086/deleteOneMedia | modifyMedia | modifyVideo | uploadSelectedMedia | uploadSelectedVideo
l086/image-transmission
l086/getAllMedia | get-fan-speed
l086/mirrorFlipElements | getMirrorStatus
l086-linker/getLinkerInfo | setLinkerInfo | getAllRpm | saveAllConfig
```

这张表本身很有用：它给出了这个型号的全部功能面（换布局、预设、图片/视频上传、镜像翻转、风扇、Linker 配置），
即使还没有字节级协议，也能据此设计驱动的能力模型。

## 下一步选项

1. **USBPcap 内核过滤驱动**（推荐）：不关心 I/O 发生在哪个进程，只要官方应用正常上传一帧就能抓到；
   需要装驱动（可能重启）。
2. **先修复应用状态**：把应用正常打开、确认 LCD 页显示正常、切换一次内容，再用 `--inspect` 注入抓包。
3. 让应用把一帧推下来再抓：用注入后的进程调用 `l086/image-transmission`（参数形状未知，需要试）。

## 最后是怎么成的（2026-12-03 夜）

重启之后 USBPcap 的过滤驱动终于挂到了 AMD 控制器上，`\\.\USBPcap1` 能抓到屏幕：

* 12 秒抓到 52,484 个 512 字节 bulk OUT 包、289 帧，协议当场就解出来了；
* 同一时间也定位到了官方驱动本体 `resources/L086/index.node`（Rust + rusb + Neon），
  里面的 `send start/file/finish command failed` 字符串与抓包三段式完全对得上；
* 又补抓了一次"应用启动瞬间"：首帧之前只有一条 0x04 上的 46 字节命令
  （`AA 2E 05 01 … DE 00`），这是开流命令；
* 实机验证还发现：屏幕是**实时镜像 sink**，推流时显示，断开就恢复自带画面。
  单帧推送看起来"没反应"就是这个原因。

完整帧格式、校验算法和逐帧验证结果见 [`protocol-l086.md`](protocol-l086.md)。

## 工具

仓库只保留通用工具，取证期写的一次性脚本（应用内注入、按现场环境抓包）不入库。

```
tools/asar-extract.mjs     从 app.asar 按路径抽文件
tools/asar-list.mjs        列 app.asar 条目（可带正则）
tools/asar-find.mjs        在 app.asar 里定位字符串并映射回文件
tools/strings.mjs          二进制字符串提取（ASCII + UTF-16）
tools/usbpcap/*.ps1        抓特定 hub 与"应用启动瞬间"的 USBPcap 流程
tools/usbpcap/*.mjs        pcap → jsonl → 端点统计 / 帧切分 / 校验复算
```

这些工具都只作用于**你自己机器上的文件与自己设备的流量**。注入官方应用的那几个脚本
（CDP 连接、preload 钩子）已从仓库移除：它们与互操作性无关，且离"规避技术措施"太近，
不再分发。
