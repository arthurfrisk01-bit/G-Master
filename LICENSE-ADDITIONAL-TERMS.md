# 附加许可条款（GPLv3 §7）

本项目整体以 **GNU GPL v3.0 或更新版本**（`GPL-3.0-or-later`）授权，全文见 [LICENSE](LICENSE)。

在此基础上，依 GPLv3 第 7 条 *(b)* 项，作者附加以下条款。它们是对"保留署名"的要求，
不限制、也不额外约束 GPLv3 已经授予的任何分发、修改或商业使用自由：

## 必须有

分发本作品的原样副本或衍生作品时，必须保留：

1. **来源标识**：在显著位置（README、关于页、`--version` 输出或包元数据）注明
   "基于 G-Master"（英文可作 `Based on G-Master`）并附项目地址；
2. **版权声明**：保留源码文件中的版权头与 `LICENSE` 文件，不得移除或替换成他人的名字；
3. **变更说明**：若你修改过，需在显著位置说明"已修改"及修改日期（GPLv3 §5(a)）。

## 不必须有

- 不是衍生作品、只是与本项目通信的独立程序（例如通过 sidecar 协议与宿主交互的第三方
  驱动插件），**不受本许可证约束**，可自行选择任何许可证，包括闭源。
  sidecar 边界见 [docs/protocol-sidecar.md](docs/protocol-sidecar.md)。
- 用 `cooler plugin new` 生成的骨架代码按 `MIT-0` 授权，见
  [crates/cooler-cli/templates/LICENSE](crates/cooler-cli/templates/LICENSE)。

## 名称与商标

本许可证不授予任何商标权。项目名称、Logo 与"官方"身份的使用规则见
[TRADEMARK.md](TRADEMARK.md)。简而言之：**改了代码请改名**，但可以如实说明基于 G-Master。

## 源码文件推荐头

```text
Copyright (C) 2026 G-Master contributors

This program is free software: you can redistribute it and/or modify it under
the terms of the GNU General Public License as published by the Free Software
Foundation, either version 3 of the License, or (at your option) any later
version, together with the additional attribution terms in
LICENSE-ADDITIONAL-TERMS.md (GPLv3 §7(b)).

This program is distributed in the hope that it will be useful, but WITHOUT ANY
WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A
PARTICULAR PURPOSE. See the GNU General Public License for more details.
```
