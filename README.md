<div align="center">

<img src="assets/branding/ai-terminal.png" width="96" alt="AI Terminal 图标">

# AI Terminal

**在一个窗口里管理多个 Agent，随时打开对应项目的终端、文件和 Git 差异。**

AI Terminal 是 Windows 原生多会话终端，支持 Codex、Claude Code、Qoder、Qoder CN、Kimi Code、ZCode、TRAE CLI 和 Antigravity CLI。部分 Agent 支持远程对话，离开电脑后能用微信或飞书接着聊，回来后可在原终端继续。

[![GitHub Release](https://img.shields.io/github/v/release/FengLP5263/ai-terminal?label=release)](https://github.com/FengLP5263/ai-terminal/releases/latest)
[![Rust line coverage](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FFengLP5263%2Fai-terminal%2Fcoverage-badge%2Fcoverage.json)](https://github.com/FengLP5263/ai-terminal/actions/workflows/windows-ci.yml?query=branch%3Amain+event%3Apush)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078D4)](#快速开始)
[![License](https://img.shields.io/badge/license-MIT-5c8a66)](LICENSE)

**[GitHub 下载](https://github.com/FengLP5263/ai-terminal/releases/latest) · [Gitee 下载](https://gitee.com/fenglp5263/ai-terminal/releases)**

[快速开始](#快速开始) · [会话工作区](#会话工作区) · [远程对话](#远程对话) · [支持的 Agent](#支持的-agent) · [常见问题](#常见问题) · [更新日志](CHANGELOG.md)

简体中文 | [English](README.en.md)

</div>

![左侧查看各项目的任务状态，中间跟进登录修复，右侧检查 Git 更改](assets/readme/workspace.png)

## 快速开始

1. **安装 AI Terminal**。在 [GitHub](https://github.com/FengLP5263/ai-terminal/releases/latest) 或 [Gitee](https://gitee.com/fenglp5263/ai-terminal/releases) 选择 Windows x64 安装程序，或完整解压免安装 ZIP 后运行 `ai-terminal.exe`。目前原生界面只支持 Windows x64。
2. **打开项目**。点左上角「＋」选择 PowerShell、CMD 或 Git Bash。也可以按 `Ctrl+Shift+N` 新建 PowerShell。
3. **运行已经安装的 Agent**。换成自己的项目路径和 [CLI 命令](#支持的-agent)，按该工具的提示登录、确认信任和权限。也可以直接把它当作普通终端使用。

```powershell
cd 'C:\path\to\your-project'
codex
```

顶部出现绿色箭头时，可以查看更新说明、下载并校验新版。先保存工作，再选择「立即重启」。[安装与更新说明](docs/installation.md)

## 会话工作区

如果项目目录被移动或删除，可以在原会话里点「选择目录」定位新位置，或点「返回默认目录」使用提示中的目录。磁盘暂时离线时，等它恢复后点「重试」即可。

### 在同一会话里手动跑测试

假设 Codex 正在改登录页面，你想自己跑一遍测试。点顶栏缩放比例左侧的 **「终端＋」**，在该会话的当前目录打开另一个 PowerShell、CMD 或 Git Bash。命令在这个新终端执行，原来的 Agent 继续运行。

![同一会话下并排打开主终端、登录表单、测试文件和 PowerShell，三条登录测试通过](assets/readme/session-tabs.png)

- **左上角「＋」新建独立会话**，适合切换项目。**顶栏「终端＋」添加当前会话的标签**，适合跑测试、启动服务和执行 Git 命令。
- 单击文件或 Git 差异，复用当前会话的斜体预览标签。双击标签将它保留，可编辑的文件随即进入编辑模式。
- 主会话固定在最左侧。文件、Git 差异和手动终端标签可以混合拖动排序，按 `Esc` 取消拖动。关闭最后一个附加标签后，标签栏自动隐藏。
- 切换会话时保留正在运行的终端和编辑草稿。关闭手动终端标签会结束该终端及其子进程。

### 找出需要你处理的任务

侧栏可收起为头像栏。点头像栏底部的双左箭头可完全隐藏侧栏，点会话标题左侧的按钮恢复。

侧栏显示各会话的任务状态。**绿点表示本轮已完成、你还没查看**，进入会话后消失。按 `Ctrl+Shift+K` 搜索名称、项目、分组或 Agent，按运行中、未读或需要处理筛选，按 `Enter` 切换。

在编辑器或浏览器里工作时，可开启置顶浮窗。切换应用后，如果普通窗口遮住了浮窗中心，AI Terminal 会核对窗口顺序并尝试恢复显示，保留其他置顶窗口的优先级。点击会话头像或分组中的成员，直接回到第一个智能体标签。已打开的文件和其他终端会保留。

![浮窗中的会话头像和任务状态](assets/readme/floating.png)

<details>
<summary>会话分组、头像和浮窗设置</summary>

右键侧栏会话，选择「分组」来新建或加入队伍。成员共用工牌，各自保留名称、颜色和会话历史。分组首位代表全组显示在浮窗中。拖动会话可调整顺序，解散分组会保留会话。

「会话头像」提供六款动态伙伴，也支持上传 PNG、JPEG 或 WebP。上传后可跨会话复用，删除自定义头像会恢复跟随 Agent 显示。[伙伴头像](assets/readme/companion-avatars.png) · [分组菜单](assets/readme/session-groups.png) · [角色设计与来源](assets/companions/SOURCE.json)

浮窗一次最多显示 10 个头像，横拖查看更多，按住片刻后拖动可移动浮窗。`Ctrl+滚轮` 分别调节浮窗或主窗口缩放。在设置中可调整浮窗透明度、边框、界面语言和终端字体，修改自动保存。默认终端字体为 JetBrains Mono，也可以用 `ai-terminal.exe --settings` 直接打开设置。

![字体、预览、Git 差异视图和浮窗设置](assets/readme/settings.png)

</details>

### 检查文件和 Git 差异

点顶栏文件夹浏览项目，按名称或路径搜索。右键文件或文件夹可复制完整路径和项目相对路径。点击分支名切换到 Git 面板，查看更改、提交历史和文件差异。差异默认并排显示，可在「设置 → Git → 差异视图」中改为行内。在并排差异里悬停本地改动，可逐块暂存、取消暂存或确认还原。提交和推送仍在终端完成。

单击终端里带下划线的项目文件路径可打开文件，拖动仍可选中文字。遇到 `.cmd` 或 `.bat`，先核对完整路径，再选择「查看源码」或「运行脚本」。只运行可信脚本。

![登录表单的 Git 差异，保留行号、语法配色与增删标记](assets/readme/git-diff.png)

| 文件 | 可以直接在标签页里做什么 |
| --- | --- |
| 源码与配置 | 编辑文本、查看高亮和缩进，按 `Ctrl+S` 保存。标签圆点表示有未保存的修改。 |
| Markdown | 在源码和预览之间切换，按章节跳转或折叠，查看表格、项目插图、代码块及离线数学公式。 |
| 网页 | 点击会话顶栏的地球图标，输入网址或本地 HTML 文件的完整路径，或按住 Ctrl 单击终端中的 HTTP(S) 链接。在网页标签中前进、后退或刷新。 |
| HTML | 可信页面打开后可直接操作并加载在线资源。可随时切换到源码，也可在默认浏览器中打开。 |
| PDF 与图片 | 连续阅读 PDF、跳页和缩放。图片支持适应窗口、原尺寸和透明背景查看。 |
| 音频与视频 | 直接播放，切回标签后可从上次位置继续。格式支持取决于 Windows 解码器。 |

主界面使用 Rust、egui 和 ConPTY。网页标签和本地 HTML 预览按需调用系统 WebView2，安装包不捆绑浏览器内核。**页面会自动执行脚本并可向外部发送数据，请只打开可信的 HTML。**

[文件与编辑说明](docs/files.md) · [Markdown 示例](assets/readme/markdown-preview.png) · [图片示例](assets/readme/image-preview.png) · [Git 面板说明](docs/git.md) · [提交历史示例](assets/readme/git-history.png)

## 远程对话

**在微信里问当前分支和工作区有哪些变化，回到电脑直接追问「具体是哪三个文件？」** 两轮对话都在原来的 Codex 终端里。

![微信和飞书图标并排显示在工牌左边，Codex 在同一个终端里回答手机提问和电脑追问](assets/readme/remote-chat.png)

微信、飞书、钉钉和企业微信可以共用一个会话，也可以分别指定不同的会话。**谁发起，答复和附件就只回到谁的私聊。** 处理中可在原私聊继续补充。其他渠道或其他发送者会收到忙碌提示，等任务结束后再发。不同会话可以同时工作。电脑单独发起的问答保留在本机。

在侧栏打开 **远程对话**，选渠道并连接。没有运行中的 Agent 也能保持在线。选中可用会话就开始转发，选择 **不转发** 可保留连接。Codex 有多个候选时按标题选择，用 `/resume` 恢复其他目录的对话后请核对目录。其他智能体需要连接状态通知，接收消息时请保持输入框为空并滚动到底部。

| 渠道 | 如何连接 |
| --- | --- |
| 个人微信 | 用手机扫码并确认，按需输入验证码。通过 ClawBot 私聊。 |
| 飞书 | 填写自建机器人的 App ID 和 App Secret。 |
| 钉钉 | 选择企业内部机器人的 Stream 模式，在桌面填写应用凭据。 |
| 企业微信 | 使用 API 长连接智能机器人，在桌面填写 Bot ID 和 Secret。 |

**请在机器人平台限制可用范围。** 飞书、钉钉和企业微信允许私聊机器人的用户都能向已选会话发起任务，共享该会话的上下文。群聊和群内 @ 不会转发。机器人凭据在本机加密保存，重启后点「重新连接」并选择会话。微信需重新扫码。

支持文字、图片、文件、语音和视频。需要原文件时，直接告诉智能体“把这张图发给我”。[AI Terminal Skill](docs/skills.md) 引导智能体用 `im current` 查询本轮，再用 `im send-file` 将指定文件交给网关。正文中的路径、链接和图片生成记录都不会触发上传。

[连接、切换会话与附件限制](docs/remote-chat.md) · [通过 CLI 和技能管理远程对话](docs/cli.md#远程对话与附件)

## 支持的 Agent

AI Terminal 使用你已安装的 Windows CLI。登录、模型、权限和对话历史由各 CLI 管理。以下命令可直接在受管终端里运行。

| 图标 | Agent | Windows 启动命令 | 任务状态 |
| --- | --- | --- | --- |
| <img src="assets/readme/agent-codex.png" width="32" height="32" alt="Codex CLI"> | [Codex CLI](https://github.com/openai/codex) | `codex` | 原生事件，旧版兼容 hook |
| <img src="assets/readme/agent-claude.png" width="32" height="32" alt="Claude Code"> | [Claude Code](https://docs.anthropic.com/en/docs/claude-code/overview) | `claude` | 会话级 hook |
| <img src="assets/readme/agent-qoder-cn.png" width="32" height="32" alt="Qoder CN CLI"> | [Qoder CN CLI](https://docs.qoder.cn/en/cli/installation) | `qodercn` / `qoderclicn` | 会话级 hook |
| <img src="assets/readme/agent-qoder-cn.png" width="32" height="32" alt="Qoder CLI"> | [Qoder CLI](https://docs.qoder.com/cli/cli-reference) | `qoder` / `qodercli` | 会话级 hook |
| <img src="assets/readme/agent-kimi.png" width="32" height="32" alt="Kimi Code CLI"> | [Kimi Code CLI](https://www.kimi.com/code/docs/) | `kimi` | 原生事件 |
| <img src="assets/readme/agent-zcode.png" width="32" height="32" alt="ZCode"> | [ZCode](https://zcode.z.ai/) | `zcode` | 部分事件支持 hook |
| <img src="assets/readme/agent-trae.png" width="32" height="32" alt="TRAE CLI"> | [TRAE CLI](https://docs.trae.cn/cli_about-trae-code-cli-2) | `traecli` | 需在 CLI 内审查 hook 信任 |
| <img src="assets/readme/agent-antigravity.png" width="32" height="32" alt="Antigravity CLI"> | [Antigravity CLI](https://antigravity.google/docs/cli/reference/) | `agy` | 会话级状态栏通知 |

状态来自 CLI 的生命周期通知、会话级 hook 和进程退出。没有收到通知时会显示「等待任务通知」。安装或升级后，请在新启动的 CLI 中检查集成，并按需审查 hook。

<details>
<summary>各 CLI 的状态支持和限制</summary>

- **Codex** 默认使用原生生命周期通知。旧版可在独立模式下使用兼容 hook，独立模式不支持远程对话。
- **Kimi Code** 通过受管进程的 OSC 7501 通知报告工作、等待、完成和失败。显式设置 `PI_PROGRAM_STATUS=0` 会关闭通知。
- **TRAE CLI** 按企业版 CLI 接入，需要相应的企业账号和 PAT。启动后在 `/hooks` 中审查信任。远端服务可能不支持本机 hook。
- **Antigravity CLI** 用 `agy` 启动，`agy --continue` 继续最近的对话，`agy --conversation ID` 恢复指定对话。AI Terminal 通过[状态栏](https://antigravity.google/docs/cli/statusline/)接收状态，保留已有的自定义状态栏和显式 `--settings`。暂不支持远程对话。
- **ZCode** 测试使用社区发行的 [zcode-app-cli](https://github.com/kingsword09/zcode-cli) 3.17.2-44 和运行时 0.17.1，可报告开始、工具调用、提问和完成。部分等待、中断和失败可能停留在上一次状态。已有自定义 hook、MCP 或插件配置、配置不兼容或已设置 `ZCODE_CLI_SETTINGS_FILE` 时会跳过接入。

</details>

## 常见问题

**关闭应用后能继续之前的对话吗？**

重启后恢复会话列表和界面设置。终端进程、屏幕内容和手动终端标签不会恢复。继续对话请用对应 CLI 的恢复功能。Codex 共享后台里的任务可能继续运行。

**为什么找不到已安装的命令？**

检查 Windows 的 `PATH` 中是否有对应的 `.exe`、`.cmd` 或 `.bat`。仅在 WSL 内安装或只设置 PowerShell 别名时，Windows 启动器可能找不到它。Git Bash 需要 Git for Windows，也可选择 PowerShell 或 CMD。

**如何回看输出、粘贴图片？**

终端保留最近 5000 行历史。全屏程序接管滚轮时，用 `Shift+滚轮` 查看本地历史。在支持的 CLI 中按 `Ctrl+V` 或 `Shift+Insert` 粘贴位图或图片文件。可在「设置 → 终端」开启默认关闭的「粘贴图片预览」，实际附件支持取决于 CLI。[缩略图示例](assets/readme/pasted-image-strip.png)

**本地保存哪些数据？**

默认数据目录为 `%LOCALAPPDATA%/ai-terminal`。管理器保存会话元数据、界面偏好和临时 hook 配置，不保存提示词、对话正文或 API Key。各 CLI 和消息平台有各自的历史记录。需要排查问题时，可在设置中查看「运行诊断」并复制脱敏报告。报告包含当前浮窗状态和本次运行最近 12 条浮窗事件。数据目录下的 `diagnostics/floating.log` 记录异常和恢复过程，单个文件上限 128 KiB，另保留一份旧日志。

## CLI 与 Agent 技能

安装包自带 `ai-terminal-cli`。可以让主 Agent 创建、分组和排序会话，显式启动其他 Agent，或打开文件和 Git 视图。在 AI Terminal 的终端里运行以下只读命令查看当前实例支持的操作。

下例第二条命令用于列出飞书的可用目标，需实例支持 `im_routing`。

```powershell
ai-terminal-cli instance capabilities --json
ai-terminal-cli im targets --channel feishu
```

[管理 CLI](docs/cli.md) · [独立技能包与安装](docs/skills.md) · [团队编排示例](skills/ai-terminal/references/teams.md)

## 从源码开发

需要 Windows x64、Rust stable MSVC、Visual Studio C++ Build Tools、包含 `rc.exe` 的 Windows SDK 和 Python 3.11+。

```powershell
git clone https://github.com/FengLP5263/ai-terminal.git
cd ai-terminal
rustup component add rustfmt clippy
.\scripts\windows\project.ps1 ci
.\scripts\windows\project.ps1 run
```

`ci` 执行仓库治理、格式检查、Clippy 和 Rust、Python 测试，不调用模型。[开发脚本](scripts/README.md)

## 参与贡献

[文档目录](docs/README.md) · [贡献指南](CONTRIBUTING.md) · [协作规范](AGENTS.md) · [反馈问题](https://github.com/FengLP5263/ai-terminal/issues)

截图由原生组件和固定样例生成，任务、对话及 Git 数据均为模拟内容。各图对应版本见[截图来源](assets/readme/SOURCE.json)。反馈问题时请移除私人对话和凭据。

项目使用 [MIT 许可证](LICENSE)。[第三方组件、字体和图标声明](THIRD_PARTY_NOTICES.md)
