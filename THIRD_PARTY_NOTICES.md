# 第三方来源

简体中文 | [English](THIRD_PARTY_NOTICES.en.md)

| 组件／资产 | 声明 | 来源与原许可证 |
| --- | --- | --- |
| egui_term 本地快照 | MIT | vendor/egui_term/LICENSE、UPSTREAM.md，固定上游 revision |
| Alacritty terminal | Apache-2.0 | Cargo.lock 锁定；上游 https://github.com/alacritty/alacritty |
| egui / eframe | MIT OR Apache-2.0 | Cargo.lock 锁定；上游 https://github.com/emilk/egui |
| Cascadia Mono v2407.24 四种字形（可选） | SIL Open Font License 1.1 | 微软官方发布包；assets/fonts/LICENSE-Cascadia.txt、SOURCE.json |
| Hack v3.003 四种字形（可选） | 以原文件为准（MIT／Bitstream Vera 条款） | assets/fonts/LICENSE.md、SOURCE.json |
| 其他 Rust 依赖 | 以各 Cargo 元数据和原文件为准 | package 清单记录版本、声明与可找到的许可证 |

Windows 系统字体只在运行时读取，不随包复制。项目 LICENSE 适用于本项目代码，不替代第三方许可。
本地 package 流程生成 dependencies.json，收集可获得的 LICENSE/COPYING/NOTICE 并保留未找到项。
这份清单记录来源和收集范围，不声称已经完成所有依赖、运行时或发行方式的法律审查。

## Agent icons

- winit 0.30.13：本地 Windows 拖动 DPI 兼容补丁，Apache-2.0。见 [补丁来源](vendor/winit/UPSTREAM.zh.md) 和原始 LICENSE；制品依赖清单收集该本地依赖及许可证。

- 微信和飞书图标来自 [Arco Design](https://github.com/arco-design/arco-design/tree/f8cc4be8ad838902f14df4ca53892dcaf0343068/icon/_svgs/logo)（MIT），许可原文见 `assets/icons/LICENSE-arco-design`。
- 钉钉图标来自 [Ant Design Icons](https://github.com/ant-design/ant-design-icons/tree/7f2516ac91226d2b41f93b35cb5197c8d94f7189)，采用 MIT 许可，渲染时指定颜色。随包提供 `agent-icons/LICENSE-ant-design-icons`。
- 企业微信使用[企业微信官网](https://work.weixin.qq.com/)的原始彩色图标，仅用于标识对应渠道。相关权利归腾讯所有。
- OpenAI／Claude／Qoder 图标来自 [Lobe Icons](https://github.com/lobehub/lobe-icons)，MIT；原文为 assets/icons/LICENSE-lobe-icons。
- Kimi Code 图标为 [MoonshotAI/kimi-code](https://github.com/MoonshotAI/kimi-code) 官方文档使用的 PNG，固定提交并保留原始字节；仓库声明 MIT，原文为 assets/icons/LICENSE-kimi-code。
- ZCode 图标为 [zai-org/ZCode](https://github.com/zai-org/ZCode) 官方 README 使用的应用 PNG，固定提交并保留原始字节；仓库声明 Apache-2.0，原文为 assets/icons/LICENSE-zcode。
- TRAE 图标来自 [官方 CLI 文档站](https://docs.trae.cn/cli_about-trae-code-cli-2) 所引用的 PNG，仅离线裁去外围留白并缩小；该官方来源未单独声明品牌资产的开源许可，不适用 Lobe Icons 的 MIT 声明。

各品牌图标仅用于识别相应集成，名称与商标归各自所有者；仓库开源许可不授予商标权。逐文件 URL、固定提交、尺寸、处理方式和 SHA-256 见 assets/icons/SOURCE.json；发行包的 agent-icons/ 包含同一来源记录及上述可获得的原始许可证。

- egui-winit 0.35.0: local paste-event compatibility patch, MIT OR Apache-2.0. See vendor/egui-winit/UPSTREAM.md and its included license files. The packaged dependency inventory includes this patched crate.

- egui_glow 0.35.0：本地 OpenGL 缓冲区复用补丁，MIT OR Apache-2.0。见 vendor/egui_glow/UPSTREAM.zh.md 及随附许可证；制品依赖清单记录该补丁。

- Microsoft.Windows.Console.ConPTY 1.25.260930003：MIT，微软官方 x64 原生控制台组件。见 [来源与校验记录](assets/windows/conpty/SOURCE.json) 和[原始许可证](assets/windows/conpty/LICENSE.txt)。发行包包含 conpty.dll、OpenConsole.exe 及许可／来源副本；该依赖单独记录在 manifest.json 的 native_console 中。

## JetBrains Mono

可选终端字体来自 [JetBrains 官方 v2.304](https://github.com/JetBrains/JetBrainsMono/releases/tag/v2.304)，采用 SIL OFL 1.1。四种静态字形与许可保留原始字节，来源和 SHA-256 见 `assets/fonts/SOURCE.json`。源码许可原文为 [LICENSE-JetBrainsMono.txt](assets/fonts/LICENSE-JetBrainsMono.txt)，发行 ZIP 随附 `JetBrainsMono-LICENSE.txt`；系统字体不复制或分发。

## Codicons

Git 分支、提交、复制和文件图标采用微软 [VS Code Codicons](https://github.com/microsoft/vscode-codicons) 官方 `@vscode/codicons` 0.0.45 包的原始字体和 `git-branch`（U+EC6F）、`copy`（U+EBCC）、`git-commit`（U+EAFC）与 `file`（U+EA7B）等分类文件字形，CC BY 4.0。字体、CSS 映射和许可未改动；来源及哈希见 `assets/fonts/SOURCE.json`，原许可为 `assets/fonts/LICENSE-Codicons.txt`，ZIP 随附 `Codicons-LICENSE.txt`。只作为程序内符号使用，不安装系统字体或作为终端字体选项。

## 文件语法高亮

[Syntect 5.3.0](https://github.com/trishume/syntect/tree/v5.3.0) 使用 MIT 许可证；默认语法集随锁定的 crates.io 归档内嵌，未启用默认主题资源，颜色规则由本项目定义。原始 LICENSE.txt 随制品的 licenses/syntect-5.3.0/ 保存，依赖和校验值由 Cargo.lock／dependencies.json 记录；fancy-regex、bincode、bit-set／bit-vec、fnv 等沿用各自声明与原始许可证。

0.8.0-preview.2 改用 [two-face 0.5.2+bat-0.26.1](https://docs.rs/two-face/0.5.2+bat-0.26.1/two_face/)（MIT OR Apache-2.0）的 bat 扩展语法与 Oniguruma；onig/onig_sys 原始许可随依赖清单归档，不加载主题。各语法原许可见 [LICENSES.json](assets/syntaxes/LICENSES.json)，固定来源／摘要见 [SOURCE.json](assets/syntaxes/SOURCE.json)，ZIP 内为 Syntax-LICENSES.json／SYNTAX-SOURCE.json。Shell 头像复用原有 Codicons 0.0.45 的 terminal-powershell、terminal-bash、terminal-cmd；字体原文与 CC BY 4.0 许可不变。

## 文件类型描边图标

文件类型使用 [Tabler Icons](https://github.com/tabler/tabler-icons) 的原始 outline SVG（MIT），仅在运行时应用界面配色。固定提交、逐文件 SHA-256 与原始许可见 [SOURCE.json](assets/file-icons/SOURCE.json) 和 [LICENSE.txt](assets/file-icons/LICENSE.txt)。ZIP 携带 `Tabler-Icons-LICENSE.txt` 与 `FILE-ICONS-SOURCE.json`。

本地 SVG 栅格化使用 resvg／usvg 0.45.1（Apache-2.0 OR MIT）与 tiny-skia 0.11.4（BSD-3-Clause），锁定于 Cargo.lock，原始许可随依赖清单归档。不启用文本、系统字体或光栅图像功能；只渲染随程序内嵌的图标，不加载项目 SVG 或浏览器运行时。

## Markdown 数学排版

[RaTeX](https://github.com/erweixin/RaTeX) 的 parser/layout/svg/types 固定为 0.1.15（MIT），只在文档后台线程生成本地 SVG；复用既有 resvg 栅格化，不引入浏览器或 JavaScript 运行时。数学字形来自锁定的 ratex-katex-fonts 0.1.16 所内嵌的 20 个 KaTeX 原始 TTF（SIL OFL 1.1）。逐文件字节数、SHA-256、crate 修订及原始许可见 [数学字体来源](assets/math-fonts/SOURCE.json)、[KaTeX OFL](assets/math-fonts/OFL.txt)、[字体来源声明](assets/math-fonts/FONT_NOTICE.txt) 与 [RaTeX MIT](assets/math-fonts/RaTeX-LICENSE.txt)。不安装系统字体；仅在公式需要中文时按已知 Windows 字体路径读取回退字体。ZIP 收录来源和原始许可并在打包时核对锁定 crate 的字体字节。

## HTML 交互预览

[webview2-com](https://github.com/wravery/webview2-rs)、webview2-com-sys 与 webview2-com-macros 固定为 0.39.1（MIT）。Windows MSVC 构建使用绑定提供的 Microsoft WebView2Loader 静态库。仅在用户主动开启交互预览时调用系统已安装的 Microsoft Edge WebView2 Runtime，应用不随附该运行时。

## 微信对话

[base64 0.22.1](https://crates.io/crates/base64/0.22.1)、[qrcode 0.14.1](https://crates.io/crates/qrcode/0.14.1) 和 [tungstenite 0.28.0](https://crates.io/crates/tungstenite/0.28.0) 使用 MIT 或 Apache-2.0 许可。[uds_windows 1.2.1](https://crates.io/crates/uds_windows/1.2.1) 使用 MIT 许可。
