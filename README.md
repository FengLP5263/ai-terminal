<div align="center">

<img src="assets/branding/ai-terminal.png" width="96" alt="AI Terminal 图标">

# AI Terminal

**给多个 AI 会话，一个清爽的工作空间。**

在熟悉的终端里使用 Codex、Claude Code、Qoder／Qoder CN、Kimi Code、ZCode 和 TRAE CLI，随时查看会话状态，需要时一键返回。

[![GitHub Release](https://img.shields.io/github/v/release/FengLP5263/ai-terminal?label=release)](https://github.com/FengLP5263/ai-terminal/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078D4)](#平台支持)
[![License](https://img.shields.io/badge/license-MIT-5c8a66)](LICENSE)

[下载使用](#快速开始) · [功能介绍](#为多会话而设计) · [伙伴头像](#自定义会话头像) · [Git 工作区](#查看-git-更改与历史) · [支持的 Agent](#支持的-agent) · [CLI 与技能](#cli-与-agent-技能) · [更新日志](CHANGELOG.md) · [常见问题](#常见问题) · [参与贡献](CONTRIBUTING.md)

简体中文 | [English](README.en.md)

</div>

## 为什么做 AI Terminal？

AI 任务可能运行很久。打开多个窗口后，来回确认哪个会话还在工作、哪个需要处理，很容易打断手头的事。AI Terminal 把终端会话和状态集中起来，让你继续使用自己熟悉的 Shell 和 Agent，需要时再回到对应会话。

它是一个 Windows 原生终端工作区，不内置模型服务，也不要求你改变现有 CLI 的登录、权限或工作习惯。

## 看看界面

![AI Terminal 多会话工作区：侧栏显示多个会话，右侧是终端](assets/readme/workspace.png)

开启浮窗后，可以在其他工作窗口上方查看会话头像和状态，点击头像回到对应会话：

![AI Terminal 浮窗示意](assets/readme/floating.png)

> 截图使用真实原生组件；逐图版本与来源见 [SOURCE.json](assets/readme/SOURCE.json)。会话、终端文本、Git 元数据及任务状态均为展示样例，不包含真实用户数据或私人对话。点击图片可查看原始分辨率。

## 为多会话而设计

| 功能 | 你可以做什么 |
| --- | --- |
| **真正的终端** | 新建 PowerShell、CMD 或 Git Bash，在里面直接运行已安装的命令行工具。 |
| **会话分组** | 右键会话新建或加入队伍，用紧凑的白底黑字工牌识别同组会话；浮窗显示组内第一个头像及简化工牌，悬停按“组名 × N”查看带原有配色的成员并点击切换。 |
| **Agent 会话识别** | 启动 Codex、Claude Code、Qoder／Qoder CN、Kimi Code、ZCode 或 TRAE CLI 后默认显示对应 Agent 图标，其他命令可作为普通终端使用。 |
| **任务状态** | 在侧栏和浮窗中查看支持的 Agent 的进行中、需要处理、完成或失败状态。状态来自支持的生命周期通知和进程退出，并非对所有 CLI 的通用推断。 |
| **置顶浮窗** | 只显示会话头像和状态，一次最多显示 10 个；在头像上直接横拖可查看更多会话，点击头像返回会话；在浮窗内按住左键片刻后拖动可移动浮窗；缩放独立于主窗口，可在设置或浮窗上的 Ctrl + 滚轮调整；背景透明度可在设置中即时调节，头像和状态标记保持清晰。 |
| **快速切换会话** | 点击侧栏搜索图标或 Ctrl + Shift + K，按名称、项目、分组和 Agent 搜索，筛选运行中、未读或需要处理的会话；方向键选择、Enter 切换。 |
| **整理自己的工作区** | 拖动会话排序、重命名、设置颜色、收起侧栏；使用 Ctrl + 滚轮调整整个界面大小。 |
| **熟悉的终端体验** | 支持中文、ANSI 颜色和系统彩色 emoji；Codex／Claude Code／Qoder CN CLI 可使用剪贴板图片，具体交互由对应 CLI 处理。 |
| **项目文件** | 在右侧浏览项目文件树，可预览语法高亮、行号与 emoji，也可编辑项目内的文本文件。文件与 Git 共用切换页和标准图标。见[项目文件](docs/files.md)。 |
| **Git 工作区** | 顶部查看当前分支及增删行数；右侧可收起面板查看文件更改和当前分支的提交历史，随终端目录更新。详见 [Git 面板](docs/git.md)。 |
| **快速定位长输出** | 拖动终端右侧历史滚动条或点击轨道，回看之前的内容；最多保留 5000 行历史。 |
| **只读文件差异** | 点击本地更改或提交文件，查看完整正文、语法高亮及红绿增删背景。 |
| **终端字体** | 默认 JetBrains Mono，设置修改立即生效并自动保存；可切换 Cascadia Mono、Hack 及两款可用的 Windows 字体；运行会话保持连接，已保存的选择不变。 |
| **中英双语** | 自动跟随系统语言，也可在设置中手动选择简体中文或 English。 |

## 自定义会话头像

右键侧栏中的会话，打开「会话头像」即可选择芽芽、小晴、泡泡、团团、星星或小炭。从 0.21.0 起，可在「自定义头像」中上传 PNG、JPEG 或 WebP，应用会居中裁成圆形。上传一次，其他会话就能直接选用。点「管理」可删除保存的头像，使用它的会话会恢复为「随 Agent 显示」。

每个会话独立保存头像，重启后恢复。侧栏和浮窗显示同一款头像。悬停时，六款伙伴各有自己的表情和头部动作。浮窗会在动效开始时显示会话信息或分组成员列表。 [原始提示词、角色描述与重绘模板](assets/companions/SOURCE.json)

![AI Terminal 的会话头像菜单与六款卡通伙伴](assets/readme/companion-avatars.png)

## 将会话组成队伍

右键会话 →“分组”，新建队伍或加入已有分组。成员卡片会显示相同的白底黑字工牌；仍可单独重命名、改色与拖动排序，也可移出、重命名或解散分组。解散会保留所有会话。

浮窗只显示每组排序第一的头像，角标与收起侧栏使用同款极简工牌。鼠标移到头像时，伙伴开始做表情，同时显示“组名 × N”和所有成员的头像、标题及状态，点击进入对应终端。首位下方有中性细分隔线，其余卡片保留配色和间距；排序仅帮助你组织队伍，不赋予额外权限或合并会话历史。

![AI Terminal 会话分组菜单：创建、移出、重命名和解散演示小组](assets/readme/session-groups.png)

组内需要处理或未读的状态仍会在浮窗提示。分组、移出与解散不会重启终端；关闭或移出首位后，浮窗按现有顺序使用下一位头像。

## 浏览项目文件

点击终端顶部的文件夹图标，在右侧“文件”页浏览当前项目的目录结构；可与“Git”切换。拖动面板左侧分隔线调整宽度，拖到窗口右边缘附近即可收起面板。文件夹按需展开，支持刷新和全部收起，普通目录也能使用。Git 忽略项以灰色名称和图标区分，仍可展开、查看，悬停显示说明。

点击文件页顶部的放大镜，可按名称或路径搜索文件和文件夹。搜索在后台建立索引，连续输入时复用索引。

打开支持的文本文件即可在当前标签页修改源码。编辑时保留行号、Qoder Dark 语法配色、缩进线和彩色 emoji。标签上的圆点提示未保存，按 Ctrl+S 保存。普通文件和 Git 差异可在同一会话的标签栏中打开，切换时保留阅读位置。点击最左侧固定的会话标签即可返回原终端，打开的文件和草稿都会保留。只剩主会话时，标签栏自动隐藏。点击顶部缩放比例左侧的「终端＋」图标，可在当前会话目录下另开 PowerShell、CMD 或 Git Bash，手动运行命令。文件、Git 差异和终端标签可以混合拖拽排序。读取边界与编码支持见[项目文件说明](docs/files.md)。

PDF 可在标签页内连续阅读、跳页和缩放。支持图片缩放查看及 Markdown 渲染／源码切换；超过 2 MiB 的文本可以翻页继续查看。Word 等 Office 文档不预览，远程图片不自动下载。

![AI Terminal 项目文件浏览：文件树、标准文件夹图标与只读语法高亮](assets/readme/project-files.png)

Markdown 支持渲染与源码切换，代码块按语言着色，项目内插图直接展示；行内 `$...$` 与块级 `$$...$$` LaTeX 数学公式离线原生排版。

![Markdown 渲染、表格、代码配色与项目插图](assets/readme/markdown-preview.png)

图片可适应窗口、查看原尺寸或缩放，透明区域使用棋盘底色，按 Esc 退出预览。

[查看图片预览截图](assets/readme/image-preview.png)

图片和音视频预览在内容区居中。视频控件叠在画面底部，播放时会随指针闲置淡出。切回音视频标签时恢复播放位置和音量，可手动继续播放。格式支持取决于 Windows 解码器。

## 查看 Git 更改与历史

在 Git 仓库中工作时，终端顶部会与会话名称、路径一起显示当前分支及增删行数。点击分支名打开右侧 Git 面板，可在“更改”和“提交历史”之间切换；面板支持调宽和收起，终端会话继续运行。

“更改”展示文件状态和相对 HEAD 的净增删，合并已暂存与未暂存的净差异；未跟踪文件只列出 U；“提交历史”展示当前分支可达的提交、作者、日期和提交 ID，每次加载 50 条，最多 300 条。历史以圆点连线展示，悬停查看提交详情并复制完整 ID，点击展开该次提交的更改文件。切换终端目录或修改仓库后自动刷新，也可点击“刷新”。

![AI Terminal 的 Git 提交历史：分支、增删统计与右侧历史面板](assets/readme/git-history.png)

需要已安装 Git for Windows。面板提供只读查看，暂存、提交、拉取和推送仍在终端执行。二进制、内容过滤文件和大文件的统计边界见 [Git 面板说明](docs/git.md)。

终端右侧的历史滚动条支持拖动滑块和点击轨道，快速定位之前的输出；保留 5000 行历史，滚动操作不会向 CLI 发送方向键。

点击“更改”中的文件，查看当前文件相对 HEAD 的净变化，包含已暂存与未暂存修改；未跟踪文件显示整份新增，并以绿色 U 标记，悬停说明“未跟踪”。点击展开提交下的文件，可查看该次提交的差异。两者都从首行展示到末行，带旧／新行号、按文件类型的语法高亮（含 PowerShell、Shell、TS/TSX、JSON、Markdown 等）、缩进参考线、彩色 emoji 及当前文件指示；红绿背景标记增删，代码文字保留语法颜色。拖选差异正文后按 Ctrl+C 可复制所选文本及换行。

![AI Terminal 只读文件差异：语法高亮、完整行号与增删背景](assets/readme/git-diff.png)

Git 差异视图保持只读。编码、二进制、大小与链接等读取边界见 [Git 面板](docs/git.md)。

## 设置与浮窗

设置修改立即生效并自动保存。浮窗默认显示细边框，可单独关闭；浮窗缩放与主窗口独立，背景透明度可在 0%–100% 间调整，头像和状态标记保持清晰。设置、重命名及确认弹窗使用与桌面界面协调的紧凑文字和控件。

![AI Terminal 设置：字体、独立浮窗缩放与背景透明度](assets/readme/settings.png)

## 支持的 Agent

| 图标 | Agent | Windows 启动命令 | 头像与启动／退出识别 | 自动任务状态 |
| --- | --- | --- | --- | --- |
| <img src="assets/readme/agent-codex.png" width="32" height="32" alt="Codex CLI"> | [Codex CLI](https://github.com/openai/codex) | `codex` | 支持 | 原生生命周期；旧版兼容 hook |
| <img src="assets/readme/agent-claude.png" width="32" height="32" alt="Claude Code"> | [Claude Code](https://docs.anthropic.com/en/docs/claude-code/overview) | `claude` | 支持 | 会话级 hook |
| <img src="assets/readme/agent-qoder-cn.png" width="32" height="32" alt="Qoder CN CLI"> | [Qoder CN CLI](https://docs.qoder.cn/en/cli/installation) | `qodercn` / `qoderclicn` | 支持 | 会话级 hook |
| <img src="assets/readme/agent-qoder-cn.png" width="32" height="32" alt="Qoder CLI"> | [Qoder CLI](https://docs.qoder.com/cli/cli-reference) | `qoder` / `qodercli` | 支持 | 会话级 hook；通过公开 `qodercli` 入口与 IDE 区分。 |
| <img src="assets/readme/agent-kimi.png" width="32" height="32" alt="Kimi Code CLI"> | [Kimi Code CLI](https://www.kimi.com/code/docs/) | `kimi` | 支持 | 原生生命周期（Kimi Code 2.5.0） |
| <img src="assets/readme/agent-zcode.png" width="32" height="32" alt="ZCode"> | [ZCode](https://zcode.z.ai/) | `zcode` | 支持 | 会话级 hook：开始／工具／完成；有配置边界，见下文 |
| <img src="assets/readme/agent-trae.png" width="32" height="32" alt="TRAE CLI"> | [TRAE CLI](https://docs.trae.cn/cli_about-trae-code-cli-2) | `traecli` | 支持 | 会话级 hook；需在 CLI 内审查信任 |

状态只来自明确生命周期、hook 与进程退出；未收到事件时保持“等待任务通知”，不根据终端文字或静默猜测完成。新增集成从 0.4.8 提供，启动核查、合成事件与真实模型回合分开记录；0.4.7 的三款新增 CLI 仍仅识别头像与启停。

- Kimi：受管 `kimi` 入口为本次进程启用原生 OSC 7501，区分工作、授权／问题／登录等待、完成与失败；忽略子 Agent 记录和消息正文。显式 `PI_PROGRAM_STATUS=0` 保持关闭。
- TRAE：当前企业版 CLI 需要 TRAE 企业旗舰版账号及其 PAT，个人订阅或第三方模型 API Key 不能替代。参见[官方 CLI 说明](https://docs.trae.cn/cli_about-trae-code-cli-2)。本次 `-c` 参数提供生命周期 hook，不改用户／项目配置；启动后在 `/hooks` 中审查信任。显式后续配置仍由 CLI 解释，远端服务不承诺本机 hook 可用。
- ZCode：仅针对社区 zcode-app-cli 3.17.2-44／运行时 0.17.1。支持开始、工具、问题工具与完成；状态直接跟随已收到的 hook：开始／工具执行显示进行中，问题交互显示需要处理，Stop 显示完成。当前接口缺少部分授权等待、任务失败及中断事件；没有后续通知时保留上次状态，明确失败或非正常退出才显示失败。通过 `ZCODE_CLI_SETTINGS_FILE` 选择本次进程的基础设置快照，仅允许无凭据的基础选项；已有 hook、非空自定义列表、MCP／插件定义、未知设置或显式该环境变量时保留原配置并跳过接入。不会打开 provider／凭据文件。快照内的设置修改仅对本次调用有效；原配置有自定义内容时，状态连接说明会提示该边界。

已有 CLI 需退出后重新启动，才能应用本次会话集成。登录、目录与 hook 信任由你在 Agent 内确认。

ZCode 本次实测的是社区发行 [zcode-app-cli](https://github.com/kingsword09/zcode-cli) 3.17.2-44（运行时 0.17.1），不作为 Z.ai 官方独立 CLI 验收。管理器转发已安装的公开 `zcode` 入口，不捆绑或自动安装任何 Agent。图标复用正式界面组件，以深色底衬保证在 README 的浅色／深色页面中均可辨识；品牌来源见[第三方说明](THIRD_PARTY_NOTICES.md)。

## 通过个人微信连接 Agent

1. 右键左侧正在运行的会话，选择「微信 / 飞书对话…」中的「微信」。Codex 需要先输入 `/status`，复制并粘贴当前会话 ID。Claude Code、Qoder CN、Qoder、Kimi Code、ZCode 和 TRAE 会直接使用所选终端，等状态连接后即可获取二维码。
2. 点击「获取微信二维码」，用支持[腾讯 iLink](https://github.com/Tencent/openclaw-weixin/blob/main/docs/protocol.md) 的个人微信扫码并在手机确认。若手机显示验证码，请在电脑输入。核对项目、目标会话和扫码账号，确认是你本人操作后点击「允许连接」。
3. 在微信 ClawBot 私聊发送文字或图片。切换标签不影响目标。关闭弹窗仍保持连接，点击顶栏「微信」可断开。一次只连接一个会话，重启需重新扫码。

**Codex** 使用本机 [App Server](https://developers.openai.com/codex/app-server/) 共享会话。独立模式（`--no-daemon`）不可用。同一目录下有多个会话时请核准 ID。

**其他 Agent** 请保持输入框为空、终端滚动到底部。发送简短文字（最多 2 KiB），换行会转为空格。AI Terminal 直接粘贴消息，核对完整草稿后提交，不添加编号或格式指令。遇到未提交的草稿请先核对，避免重复发送。检测到对话 ID 变化会断开连接。

**只有微信发起的提问会收到回复。** 电脑上的其他问答不会同步到微信。Claude Code、Qoder CN、Qoder、ZCode 和 TRAE 使用 CLI 的提交与结束通知，直接读取本轮最终答复，回复长度不受终端窗口大小影响。需要 CLI 版本提供对应字段。若缺少正文、回合被打断或归属不明，请在电脑上查看。微信长回复按 UTF-8 分成最多 8 段，每段最多 3,500 字节，超过时会提示截断。

**Kimi Code** 绑定运行实例，换对话前请先断开。当前接入的完成通知不含回复正文。AI Terminal 在收到完成通知后核对本轮提问和最终答复，最多检查 512 行。中途在电脑输入、问题或答案滚出范围、答复超过 16 KiB 或布局无法识别时，请在电脑上查看。

只接收扫码账号连接后发来的私聊文字和图片，忽略群聊和其他附件。忙碌时请稍后重发。任务沿用该会话的权限，可能修改项目、产生模型费用或在回复中包含项目内容。授权仍在电脑上处理。断开不会撤销已提交的任务。AI Terminal 不把微信凭据或消息写入磁盘，微信和各 Agent 的历史记录规则仍然适用。

## 通过飞书机器人连接 Agent

1. 在 Windows 上安装并配置[官方 lark-cli](https://github.com/larksuite/cli)，使用支持 event consume 的版本。用默认配置的自建应用启用机器人，选择长连接并订阅接收消息事件 im.message.receive_v1。开通单聊消息读取、以应用身份发消息和图片资源权限，发布应用并确认自己在可用范围内。请使用专用测试机器人，避免与现有长连接争抢事件。
2. 右键运行中的会话，选择「微信 / 飞书对话…」→「飞书」。Codex 同样需要会话 ID。点击「连接飞书机器人」，在 3 分钟内把配对码私聊发给机器人，在电脑核对后确认。配对码不会提交给智能体。
3. 用同一账号在原私聊发送任务。一次只连接一个渠道和会话，切换前请先断开。飞书只收到从该私聊发起的任务答复，关闭应用后需重新配对。授权仍在电脑上处理。AI Terminal 不读取或保存飞书应用密钥。

### 两个渠道的图片

- 直接发一张 PNG、JPEG、WebP 或 GIF 图片。微信也支持同一条消息中的一图一段文字。单图及转换后的 PNG 各不超过 8 MiB，最多 2400 万像素，长边缩至最多 2048 像素，动画仅取首帧。图片单独发送会启动一个任务。
- Codex 接收原生图片输入。其他智能体接收临时 PNG 的路径，能否看图取决于 CLI、模型和文件访问权限。处理结束或断开时清理临时文件。智能体可能记录路径或图片。
- 最终答复中使用 Markdown 图片语法，例如 `![结果](docs/images/rendering-0.4.9/after.png)`。只发送项目内的本地图片和该 Codex 会话生成目录中的图片，每次最多四张。普通链接、网页地址、隐藏目录、越界路径和符号链接不作为图片发送。连接前请确认允许机器人接收这些内容。

## 平台支持

| 平台 | 状态 |
| --- | --- |
| Windows x64 | 支持 |
| macOS / Linux | 暂不支持原生 GUI |

## 快速开始

### 1. 下载并启动

从 GitHub Releases 选择 Windows x64 安装程序或免安装 ZIP。使用 ZIP 时，**完整解压**后运行 `ai-terminal.exe`，并保留同目录下的其他程序文件。[GitHub 下载](https://github.com/FengLP5263/ai-terminal/releases/latest) · [Gitee ZIP 镜像](https://gitee.com/fenglp5263/ai-terminal/releases)

检测到新版时，点击顶部的绿色箭头查看版本说明，选择「下载更新」，校验完成后再选择「立即重启」。设置中的「运行诊断」可查看管理器内存、CPU、会话状态和更新状态，按需复制脱敏报告。[安装和应用内更新说明](docs/installation.md)

### 2. 创建终端，启动 Agent

点击左上角 **＋** 选择 Shell，或按 <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>N</kbd> 新建 PowerShell。在终端中进入项目目录，输入已安装的 CLI 命令（将示例路径替换为自己的路径）：

```powershell
cd 'C:\path\to\your-project'
codex
# 或运行 claude / qoder / qodercn / kimi / zcode / traecli
```

请事先自行安装并配置 [Codex CLI](https://github.com/openai/codex)、[Claude Code](https://docs.anthropic.com/en/docs/claude-code/overview)、[Qoder CN CLI](https://docs.qoder.cn/cli/installation)、Kimi Code、ZCode 或 TRAE CLI。AI Terminal 沿用 CLI 自己的登录、模型、信任和权限设置。

### 3. 按自己的方式管理

在左上角齿轮中设置语言、终端字体和浮窗；悬停会话头像可查看信息，点击即可切换。在浮窗内按住左键片刻，出现拖动光标后即可移动浮窗。浮窗可在设置中关闭。按住 <kbd>Ctrl</kbd> 滚动鼠标滚轮可缩放整个界面。

会话使用默认 Agent 图标时，在受管终端里交互式启动 `powershell`、`cmd` 或 `bash` 会显示当前 Shell 的图标；`exit` 逐层恢复。启动 Codex／Claude／Qoder／Qoder CN／Kimi Code／ZCode／TRAE CLI 时优先显示 Agent 头像，退出后恢复当前 Shell。单次脚本命令和 Agent 内部的工具命令不会因此改变 Shell 头像。

终端默认使用内嵌 **JetBrains Mono** 与系统**微软雅黑 UI**，已有字体选择保持不变；设置中还可选择 Cascadia Mono、Hack 及可用的 Windows 字体。保持原来的自然渲染方式，内置字体的常规、粗体、斜体和粗斜体随程序提供。来源和许可见[第三方说明](THIRD_PARTY_NOTICES.md)。

## 常见问题

### 已经安装 CLI，为什么提示找不到命令？

请确认 Windows 可从当前或用户／系统 `PATH` 找到对应的 `.exe`、`.cmd` 或 `.bat` 启动器。仅安装在 WSL 中的程序或 PowerShell 别名不属于受支持的 Windows 入口。

### 没有安装 Git Bash 也能使用吗？

可以直接使用 PowerShell 或 CMD。Git Bash 是可选依赖；选择后若未找到安装，界面会提供切换到可用 Shell 的按钮。便携版 Git 需将 `cmd` 或 `bin` 目录加入 `PATH`。Git Bash 会加载其系统／用户启动配置，保留提示符、别名和补全。

### 为什么 Agent 没有显示状态？

状态依赖 CLI 明确的生命周期通知。Codex 默认使用原生状态并保留共享 agents 总览；旧版可显式运行 `codex --no-daemon` 使用兼容 hook。Claude Code 和 Qoder CN 通过会话级 hook 接入。稳定版 0.4.7 的 Kimi Code、ZCode 与 TRAE CLI 仅识别头像和启停；0.4.8 的接入范围见上方表格。未接收到通知时显示“等待任务通知”，ZCode 收到开始事件后显示“进行中”，后续随 hook 更新。管理器不替你信任 hook，也不修改用户或项目的 hook 配置。

### 重启后可以继续之前的对话吗？

程序恢复的是会话列表和界面设置，不会恢复原先运行的进程或终端屏幕内容。要继续 AI 对话，请使用对应 CLI 自带的会话恢复功能。退出只回收本程序拥有的终端及 helper；Codex 共享后台中的任务可能继续运行，由 Codex 自身管理。

### 怎么查看终端历史和粘贴图片？

普通滚轮用于查看历史；全屏应用接管鼠标滚轮时可用 <kbd>Shift</kbd> + 滚轮查看本地历史。识别到 Codex／Claude Code／Qoder／Qoder CN／Kimi Code／ZCode／TRAE CLI 时，可通过 <kbd>Ctrl</kbd> + <kbd>V</kbd> 或 <kbd>Shift</kbd> + <kbd>Insert</kbd> 将剪贴板图片交给 CLI 处理。

从 0.22.0 起，可以在「设置 → 终端」中开启「粘贴图片预览」，默认关闭。在可识别的 CLI 输入框中，缩略图随原生图片占位符顺序排列，删除附件会移除对应缩略图，点击缩略图可查看细节，按 Esc 退出放大预览。预览不设固定图片张数上限，后续粘贴不会挤掉已确认的预览；超出窗口宽度时可横向滚动。缩略图使用小纹理，点击放大时才上传细节纹理，内存压力下优先降低新图片的预览分辨率，不改变 CLI 自身的附件限制。除截图等位图外，也支持从资源管理器复制 PNG、JPEG 等图片文件后粘贴；CLI 接受为原生附件或在输入区保留完整路径时显示预览，删除对应附件或文件路径时同步移除。附件编辑仍由 CLI 管理。当前为 Codex、Claude Code、Qoder 两版、Kimi、ZCode 与 TRAE 的原生输入区提供识别适配；是否显示取决于 CLI 实际接受的附件或文件路径及可识别布局。 [查看 14 张附件的预览示例](assets/readme/pasted-image-strip.png)

### 首次运行会在桌面创建快捷方式吗？

使用默认数据目录首次启动时，程序会尝试在桌面创建 `ai-terminal.lnk`，便于关闭后再次打开；只尝试一次，创建失败不影响启动。使用 `--data-dir` 指定非默认数据目录、隔离 smoke 或工作区读取失败时不会创建，手动删除后也不会自动重建。快捷方式只指向当前 `ai-terminal.exe`，不含命令参数或凭据。

### 会保存我的对话或 API Key 吗？

默认数据位于 `%LOCALAPPDATA%/ai-terminal`，保存会话元数据、界面偏好及临时 hook 配置；不保存提示词、对话正文或 API Key。各 CLI 自己的数据和配置由其各自管理。

## CLI 与 Agent 技能

管理器提供独立原生管理 CLI，可让主 Agent 创建会话、改名配色、分组排序，并显式启动成员 Agent；还支持原生设置、浮窗、窗口、文件／Git 查看、媒体播放及显式终端交互。批量计划支持完整校验、预演和一次保存，已有终端保持运行。[CLI 文档](docs/cli.md) · [Agent 技能包](docs/skills.md)。0.13.0 及以前的管理器不提供此接口。0.15.0 新增显式恢复历史对话、按会话独立的文件／Git 面板与改进的提问提醒，并完善居中图片和音视频预览。


在本版本创建的终端中直接运行：

```powershell
ai-terminal-cli instance capabilities --json
ai-terminal-cli floating set --enabled true --transparency 0
```

CLI 随完整 Windows 软件包交付；Agent 技能可从发行页下载独立 Skill ZIP，解压后将 ai-terminal 文件夹放入对应 Agent 的技能目录。命令不会修改用户级 PATH，受管会话会自动继承本实例的 CLI 入口。外部终端的调用方式与技能安装细节见上方文档。

AI Terminal 管理技能 0.15.2 补充了选择伙伴头像和恢复默认图标的双语说明。技能和应用各自管理版本，头像菜单从应用 0.20.0 起可用。[技能版本与升级](docs/skills.md#版本与升级) · [下载独立技能包](https://github.com/FengLP5263/ai-terminal/releases/download/app-v0.20.0/ai-terminal-skills-v0.15.2-20261202T084403Z-2f3773.zip)

## 从源码开发

需要 Windows x64、Rust stable MSVC、Visual Studio C++ Build Tools、包含 `rc.exe` 的 Windows SDK 和 Python 3.11+。

```powershell
git clone https://github.com/FengLP5263/ai-terminal.git
cd ai-terminal
rustup component add rustfmt clippy
.\scripts\windows\project.ps1 ci
.\scripts\windows\project.ps1 run
```

`ci` 包含治理、格式、Clippy、Rust 和 Python 检查，不调用模型 API。发行包的源码摘要覆盖本地图形补丁、着色器及窗口后端补丁。开发、测试和打包的详细说明见[文档目录](docs/README.md)及[开发脚本](scripts/README.md)。

## 一起完善

欢迎反馈问题、分享想法、改进终端体验和文档！提交之前，请先阅读[贡献指南](CONTRIBUTING.md)和[协作规范](AGENTS.md)。反馈问题时请勿包含凭据或私人对话。

[提交 Issue](https://github.com/FengLP5263/ai-terminal/issues) · [查看贡献指南](CONTRIBUTING.md) · [浏览文档](docs/README.md)

## 许可证

项目代码使用 [MIT License](LICENSE)。第三方组件保留各自的许可证，详见[第三方声明](THIRD_PARTY_NOTICES.md)。

Agent 品牌图标的来源与许可按文件分别记录，详见[第三方说明](THIRD_PARTY_NOTICES.md)；ZIP 的 agent-icons/ 附带来源清单和可获得的原始许可。

## 0.4.9 更新

修复 Qoder 自动审批的错误状态提示、TUI 光标查询与中文块光标、浮窗提示的彩色 emoji，以及偶发文字重叠闪烁。默认字体采用 Cascadia Mono＋微软雅黑 UI，保持自然渲染和原有会话目录。完整范围见[更新日志](CHANGELOG.md)，受控复现截图与用户验收见[0.4.9 渲染核查](docs/rendering-0.4.9.md)。每次发行的 ZIP 均附带中英文日志和第三方许可。

## 安装版与字体设置

0.4.10 新增当前用户安装版与五种终端字体，默认 JetBrains Mono，免安装 ZIP 继续保留。公开下载以发行页实际附件为准。[安装、升级与字体说明](docs/installation.md)。




Windows 下可用 `ai-terminal.exe --settings` 直接打开设置，修改即时生效。

可使用 `ai-terminal.exe --settings` 启动并直接打开设置；语言、字体与浮窗选项修改后立即生效，自动保存。
