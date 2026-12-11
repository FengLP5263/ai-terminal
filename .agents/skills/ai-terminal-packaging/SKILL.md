---
name: ai-terminal-packaging
description: 构建、归档和回读校验 ai-terminal 的本地 Windows ZIP，记录版本、源码身份、依赖与许可证，不自动发布。
---

# 本地制品

简体中文 | [English](SKILL.en.md)

先读根 AGENTS.md、数据与资产记录。Windows x64，Python 3.11+，Rust 与 C++/SDK 已就绪。
先运行 ci 与对应版本原生 smoke；视觉／输入修改还要真实截图验收。

```powershell
.\scripts\windows\project.ps1 package
.\scripts\windows\project.ps1 verify-package -Path .\output\packages\<package>.zip
```

POSIX 配对入口可跨平台 verify-package；原生 build/package 需要 Windows。
package 会调用 Cargo release 构建，生成独立版本目录和 ZIP，记录实际 Git/dirty、编译器、源输入及文件哈希，
归档 manager/helper 与许可证，再回读核验；源码身份包括 build.rs 与 assets/branding，正式图标已内嵌于主程序。默认拒绝未提交改动；治理／本地验收显式 AllowDirty 且 manifest 标记。
不覆盖正在运行的 preview、不改用户数据、不创建标签、远端或上传。
依赖许可证收集缺口须在 manifest/第三方清单明确，不把自动收集当作完整法律审查。
打包从已验证的 Windows x64 ZIP 生成 `<ZIP 同名>.release/ai-terminal-windows-x64-update.json`，包含版本、大小、SHA-256 和双语摘要。正式发行须同时附上干净的 ZIP 和对应更新清单，保留附件文件名；双源功能发布后将相同标签、ZIP 和清单镜像至 Gitee，先 ZIP 后清单，并回读公开附件的版本、大小和 SHA-256；回读 ZIP 时核对同目录结构中的清单。代码签名与发行操作各自遵循授权。
变更打包规则时同步 Python 回归、Windows/POSIX 入口、scripts/README.md、README 和数据/资产记录。


打包从 Cargo metadata 的 target_directory 读取本次 release 二进制，遵循标准 CARGO_TARGET_DIR／build.target-dir。默认构建目录的 EXE 被正在运行的预览占用时，可在当前命令环境设置 CARGO_TARGET_DIR 为另一个忽略的构建目录再执行相同 package 入口；不会覆盖已打开的程序，也不会从旧默认目录误取 EXE。

制品源码身份还须覆盖本地 egui_glow 的 Cargo 清单、Rust 源码与 GLSL 着色器；相关许可证通过 Cargo metadata 收集。

原生控制台升级后，新包使用 format_version 2；必须包含 conpty.dll、OpenConsole.exe、微软原始许可证及来源记录，并覆盖到源码身份。打包前核对 assets/windows/conpty 的固定哈希；缺失组件不能交付，也不从其他预览目录补拷。保留对旧格式 ZIP 的只读校验。

打包前校验 CHANGELOG.md／CHANGELOG.en.md 含 Cargo 当前版本唯一、同日期、分类且非空的条目；缺失时拒绝构建。ZIP 附带完整双语更新日志，其字节也计入源码身份。更新日志校验可通过既有 governance、ci、package 入口执行，Windows／POSIX 的入口参数不变。

本地 winit 补丁的 Cargo 清单、build.rs、Rust 源码及嵌入资产也必须计入源码身份；保留上游 Apache-2.0 许可证和双语 UPSTREAM 来源记录，并通过 Cargo metadata 收集进依赖许可证清单。

图标来源和可获得的原始许可保存在 ZIP 的 agent-icons/，双语 THIRD_PARTY_NOTICES 也随包携带。按 SOURCE.json 的逐文件来源核查许可范围，不把独立官方品牌资产套用 Lobe MIT；回读包内清单与许可原文。统一 Windows／POSIX 入口和参数不变。

0.4.9 的 alacritty_terminal／vte 本地协议补丁也纳入 Cargo 清单与 Rust 源文件摘要，原始 Apache-2.0／MIT 许可通过依赖清单收集。打包回归必须证明修改这两个 crate 的生产源码会改变 source_sha256。

0.4.9-preview.3 默认内嵌 Cascadia Mono 四种静态字形，中文用系统 Microsoft YaHei UI；不重新启用 preview.1 的 GDI classic 拟合。package 核对 assets/fonts/SOURCE.json 的全部字节与哈希，并复制原始 Cascadia OFL 和字体来源；verify-package 保留旧包兼容，新包声明 fonts 元数据时要求完整来源与许可。Windows／POSIX 入口和参数不变。


0.4.10 安装版入口为 `project.ps1 installer`，可用 -Path 指向已校验 ZIP；没有 Path 时先构建 ZIP。脏源码／制品仅本地显式 -AllowDirty；生成 EXE、.sha256、.json，记录 ZIP、脚本和完整 NSIS 工具链身份。`verify-installer -Path <json>` 可跨平台只读校验 EXE，不能冒充实际安装或签名验证。-Acceptance／-AcceptanceId 仅用于独立验收身份；原生 smoke 不能运行普通包。系统字体不新增交付字体文件，选项目录保存在 FONT-SOURCE.json；默认家族为 JetBrains Mono，并与运行时及 manifest 保持一致。新动作同步 Windows／POSIX 入口、双语脚本说明及安装文档，不自动提交或发布。

0.8.0-preview.2 的语法许可来自锁定 two-face 的 acknowledgement 数据；升级依赖后用 git_syntax_probe --export-notices 重新导出 assets/syntaxes/LICENSES.json，再更新 SOURCE.json。治理／package 核对锁定版本、Cargo 归档和文件摘要，ZIP 必须携带 Syntax-LICENSES.json 与 SYNTAX-SOURCE.json。Windows／POSIX 动作与参数不变。

0.9.1-preview.3 的 Seti.ttf、字形映射、配色与关联参考保持上游原始字节和固定提交，SOURCE.json 逐文件核验。package 新增 Seti-LICENSE.txt，并列入 fonts.licenses；回读验证不能省略新许可。Windows／POSIX 动作与参数不变。

0.9.1-preview.4 改用 Tabler SVG，package/governance 校验 assets/file-icons/SOURCE.json 全部文件，源码身份覆盖该目录。新包声明 file_icons，并强制携带 FILE-ICONS-SOURCE.json／Tabler-Icons-LICENSE.txt；旧包兼容保持。resvg/usvg/tiny-skia 许可按锁定依赖归档。

可供用户试用的本地 ZIP 从独立目录中的实际包启动；复制会话元数据到唯一 output 目录，使用 `ai-terminal.exe --data-dir <目录> --settings`。不依赖 AI_TERMINAL_DATA_DIR。核对程序在指定目录保存了规范化设置，记录源副本摘要和新进程；不关闭用户正在使用的旧程序。

Tabler 原件必须保持 .gitattributes 的 -text 规则：SVG 和 LICENSE.txt 在 Windows 分支切换后仍须与 SOURCE.json 逐字节一致。发现自动换行转换时从已核对摘要的 Git blob 恢复原字节，不更新摘要来迁就变形资产。


0.14.0 预览新增 ai-terminal-cli.exe、skills/ai-terminal 与 docs 下双语 CLI／技能说明；manifest.management_cli 声明时必须核对这些成员。源码身份覆盖公开技能和说明，不能只复制新 EXE。skill-package 生成独立技能 ZIP，verify-skills 回读逐文件身份与安全成员；旧格式软件 ZIP 保持可校验。

未发布：独立技能 ZIP 从 skills/ai-terminal/version.json 读取技能版本，软件版本仅记录构建环境，不再代替技能版本。schema 2 manifest、技能内版本与最低 CLI 版本须一致；软件 ZIP 的 management_cli 也声明并核对这些版本。保留已发布旧格式包的校验，不覆盖旧制品。

原生 Markdown 数学字体：assets/math-fonts 记录锁定 ratex-katex-fonts crate 的 20 个 TTF 来源哈希及 OFL/MIT 原许可。package 用 Cargo metadata 找到实际 crate 源，检查版本、全部字体字节和原许可再归档 KaTeX/FONT 和 RaTeX/LICENSE 记录；新 manifest.math_fonts 声明对应附件并回读。旧发行 ZIP 仍可验证，命令参数不变。
