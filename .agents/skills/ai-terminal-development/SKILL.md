---
name: ai-terminal-development
description: 在 ai-terminal 仓库进行 Windows 原生终端的本地开发、构建、输入渲染与状态修复，不包含远端发布。
---

# 本地开发

简体中文 | [English](SKILL.en.md)

发行涉及核心工作流程、入口或平台要求变化时，复核中英文 README 的快速开始、界面截图与导航链接。对照发行界面核实步骤，单独注明开发版行为。

## 交互布局

横排标签和筛选项优先用 `chrome::tab_button`。自绘控件先分配固定的点击区域，再在区域内绘制反馈。各状态保持相同的边框占位、内边距、字号与图标槽，变化的计数按最大展示宽度预留空间。悬停时才出现的描边、关闭按钮等不得挤动相邻内容。拖拽排序和切换内容引起的有意重排单独验证。

新增或修改控件时按[交互布局回归](../ai-terminal-testing/SKILL.md#交互布局回归)补测试。

## CLI 和 Skill 同步开发

为每项桌面操作设计 ai-terminal-cli 等价命令和结果查询，共用校验和执行逻辑。同步能力探测、--help、docs/cli 和 skills/ai-terminal 的中英文说明，按改动更新 Skill 独立版本。保留必要的本人确认。

## 开发流程

先读根 AGENTS.md 与架构记录。Windows x64、Rust stable MSVC、C++ Build Tools/SDK；治理和打包需要 Python 3.11+。
工具链优先使用 PATH，可选加载忽略的 .tools/env.ps1；不能把个人工具路径写进源码或文档。

```powershell
.\scripts\windows\project.ps1 governance
.\scripts\windows\project.ps1 build
.\scripts\windows\project.ps1 run
```

POSIX 对应 `sh scripts/posix/project.sh <action>`。Git Bash 可委托 Windows；macOS/Linux 原生动作明确不支持。
默认渲染 OpenGL，替代 DX12 仅用于明确的 A/B 验证，不混用旧二进制结果。
保留源码布局、独立 helper、字体来源和会话级 hook 语义。正常退出只管理自身会话；不杀用户已有 CLI。
Git Bash 加载系统／用户登录配置后再追加会话集成，保留提示符与 PROMPT_COMMAND；不修改用户文件。发现 Git 时支持 PATH、安装记录和环境目录，缺失时显式提供可用 Shell 的回退；测试使用临时 HOME。
修改字体／输入／渲染时做真实截图与操作验收，测试计数不能证明观感或全部输入兼容。
用户可见行为调整时同步维护 `tests/fixtures/preview/` 的样例与覆盖清单。Windows 用 `.\scripts\windows\project.ps1 preview` 从当前工作区构建并打开隔离验收项目；Git Bash 可委托，POSIX 的 `-GenerateOnly` 仅生成数据。

Windows 下重复运行 `project.ps1 preview` 默认复用 `output/preview-current/`。构建未变时聚焦原窗口，构建变化时在原窗口提示「重启更新」。取消保留原进程。确认会结束预览终端，保留工作区和机器人配置，并通过一次性进程管道交接微信登录。新版尝试重连已在线的渠道，请重新选择转发会话。微信登录过期或手动退出后需要重新扫码。

预览工作区生成器会创建 `data/.ai-terminal-preview`。手工准备隔离预览时也要在启动前创建或保留该空文件，核对主窗口标题中的「预览」及本地启动时间。

完成后走 testing 技能；架构／配置／命令变化同步 .agents/architecture 与 scripts/README.md，vendor 补丁更新 UPSTREAM.md。

所有可见调试窗口、浮窗和调试示例 EXE 均使用 assets/branding 中用户选定的 B 图标；不要使用框架默认或早期图标。更新探针时验证窗口图标与 EXE 资源，保留 hook helper 不带 GUI 图标。

原生控制台固定资产见 assets/windows/conpty。build.rs 自动为 Cargo 实际输出目录准备 conpty.dll／OpenConsole.exe；不要用单独两个 ai-terminal EXE 代表完整开发制品。修改原生标题栏只针对自身窗口，不修改系统主题。标准 npm 启动器可做有界字面目标检查，自定义包装器保持不透明，不运行 CLI 健康探测或在非零退出后自动重试。


0.4.10 的字体目录与设置共用 FontChoice；改动不能重启运行终端。内置字体保持来源字节，系统字体仅从 Windows Fonts 读取，不安装或复制。安装版源在 scripts/installer，独立于 Rust GUI／helper；编译工具通过忽略目录或 AI_TERMINAL_NSIS 配置，固定身份后才运行。命令见 scripts/README.md。

通用功能图标优先复用已集成的微软 Codicons，保持字号和缩放一致；新资产保留官方来源、原始许可和哈希。


管理 CLI 在 src/control，App 接入位于 src/app/control.rs；控制台入口 src/bin/ai-terminal-cli.rs 不初始化 GUI。改动要同步 docs/cli、docs/skills 与面向用户的 skills/ai-terminal 双语参考，不能把开发技能当作产品使用技能。build/release 同时生成三个 EXE；用户会话只临时继承本机实例能力。

CLI 原生操作回归由 cli_probe 扩展覆盖：通过真实外部 CLI 核对最小化设置、浮窗 50% 透明度、原 PTY PID、文件分页／Markdown／图片、合成本地静音 WAV 播放／暂停／跳转、只读 Git、显式样例输入和停止／重启。新增原生命令必须走 App::logic，读取内容不写回执，不能在 ctx.input 内再次获取 Context 锁。

session resume 的参数必须经过 control::resume_arguments 校验，经原有 shim 传递；旧管理器通过 agent_resume 能力预检明确拒绝。公开 Skill 的 version.json 与软件 Cargo 版本独立，版本变更需同步包校验和双语指南。右侧文件／Git 状态保存于 Workspace.session_panels，UiSettings 布尔值仅为活动会话投影，不在切换时新增磁盘写入。
