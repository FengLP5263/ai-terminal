# 原生管理 CLI

简体中文 | [English](cli.en.md)

从 0.14.0 开始，ai-terminal-cli.exe 允许人和 Agent 管理运行中的 AI Terminal。它与主程序、hook helper 一同交付；0.13.0 及以前的管理器不提供此接口。完整 Windows 发行包包含 CLI，可另行下载独立 Agent 技能包。

## 快速使用

先打开对应版本的 ai-terminal.exe。在它创建的 Shell 或 Agent 内：

```powershell
ai-terminal-cli instance info --json
ai-terminal-cli session list --json
ai-terminal-cli session rename current --name '主协调' --json
```

创建并显式启动一个成员：

```powershell
$r = ai-terminal-cli session create --name '前端 ✨' --directory $PWD.Path --color blue --json | ConvertFrom-Json
if (-not $r.ok) { throw $r.error.message }
ai-terminal-cli session run $r.result.results[0].id --agent codex --json
```

普通创建不启动进程；session start 启动 Shell，session run 在没有运行终端的会话中启动指定 Agent。管理器重启后不会自动再次启动 Agent。登录、信任和模型任务沿用 CLI 自己的交互；管理器不自动提交提示词或确认授权。

继续原任务需要恢复 Agent 自己的历史对话，不能把“Agent 已启动”等同于“原对话已恢复”。未发布增量提供 `session resume <会话UUID> --agent codex --conversation-id <Codex对话UUID>`；先查询 agent_resume 能力，0.14.0 正式版不支持该命令。已有 Shell 的安全恢复步骤、不同 ID 和验收要求见[会话参考](../skills/ai-terminal/references/sessions.md#启动与恢复历史对话)。

外部调用用完整程序路径，必要时加 --data-dir 指定管理器的元数据目录。该路径不是项目目录。不写用户级 PATH；受管子进程临时获得命令路径和 AI_TERMINAL_CLI。current 始终是调用者会话，而非界面选中项；外部调用先查询完整 UUID。

## 命令与团队编排

- [会话命令参考](../skills/ai-terminal/references/sessions.md)：查询、创建、改名、配色、启动、切换、关闭。
- [分组与排序](../skills/ai-terminal/references/groups.md)：同组代表由全局会话顺序决定。
- [团队计划](../skills/ai-terminal/references/teams.md)：一次创建成员、引用当前主会话、建组、排序，支持 dry-run 和 revision 冲突检查。
- [协议与排错](../skills/ai-terminal/references/protocol.md)：JSON、退出码、请求回执、多实例与限额。
- [安装和使用 Agent Skill](skills.md)。

批量元数据先完整校验，再原子保存并同步界面；失败不留下半套队伍。已有运行终端保持原进程。启动与关闭是单独命令，运行会话关闭需要 --force。解散组保留成员。本版提供显式终端读取／输入；仅在任务需要时调用，不保存正文，不代理模型。

## 原生操作覆盖

0.14.0 将 CLI 扩展到现有工作区的主要原生操作。先 `instance capabilities` 确认 native_controls，再执行：

```powershell
ai-terminal-cli floating set --enabled true --transparency 50
ai-terminal-cli settings set --language zh_cn --scale 114
ai-terminal-cli panel open files
ai-terminal-cli file open --path README.md
```

- [设置与窗口](../skills/ai-terminal/references/settings.md)：全部可见设置、浮窗开关／透明度／边框／缩放／位置，侧栏，窗口状态和截图。
- [文件／Git／媒体](../skills/ai-terminal/references/viewing.md)：惰性文件树、分页阅读、PDF 只读预览、HTML 静态预览、Markdown 渲染、图片缩放、音视频播放及只读 Git。
- [终端交互](../skills/ai-terminal/references/terminal.md)：显式视口读取、文字／按键／本地滚动、停止／重启和未读确认。

这些接口使用现有原生实现；设置先校验再保存，立即生效。文件／Git／媒体异步排队，用 loading／error 和实际结果核实。CLI 不接管系统文件选择器、安装卸载、其他应用或用户的剪贴板，也不提供界面本就没有的 Git 写操作。命令完整列表见 `--help`。

未发布增量将右侧文件／Git 面板状态按会话 UUID 保存：切换时恢复各自的文件页签、Git 页签或收起状态；新会话默认收起。CLI 的 panel open／close 只影响当前选中的会话。

未发布增量还把提问提醒与生命周期分开：收到 Codex OSC9 `Question:` 通知后，在侧栏／浮窗显示黄色未读提问标记，Agent 可同时保持“进行中”。session list／show 的 question_unread 表示未查看提醒，查看／acknowledge 后清除，不代表已回答。问题正文不保存。

Codex 0.167 的 Auto 通知对未识别的终端可能只响铃；铃声没有可分类的提问信息。要启用这条提醒路径，由用户在 Codex 选择 `tui.notification_method = "osc9"`；需要在终端仍有焦点时也发出通知，可选择 `tui.notification_condition = "always"`，使用通知白名单时加入 async-question。管理器不改写用户配置，也不为此注入会让 Codex 退出共享后台的 -c 选项。来源：[异步提问通知](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/chatwidget/notifications.rs)、[通知后端](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/notifications/mod.rs)。

## 远程对话与附件

先确认 `instance info` 返回 `capabilities.im_gateway=true`。以下命令按需选用，渠道可填 `wechat` 或 `feishu`。

```powershell
ai-terminal-cli instance info
ai-terminal-cli im status
ai-terminal-cli im connect --channel wechat
ai-terminal-cli session list
ai-terminal-cli im route current --channel wechat
ai-terminal-cli im attachment "reports/项目报告.pdf"
ai-terminal-cli im pause --channel wechat
ai-terminal-cli im disconnect --channel wechat
```

- `im status` 只查渠道、连接状态、目标管理器 UUID 和媒体限制。账号与会话独立。每个渠道最多一个目标，两个渠道不能共用一个目标。
- `connect` 打开配对窗口。让用户本人扫码或私聊配对并在电脑确认。不要读取或转述二维码、验证码、私聊身份或凭据。
- `route` 预选目标。可将 `current` 换为查到的管理器 UUID。仅 Codex 可另传 `--thread <对话 UUID>`，来源是目标终端的 `/status`。收到 `confirmation_required` 后等待用户确认，回读状态为 `forwarding` 或 `working` 并核对 `session_id`。若为 `paused`，可以重新指定会话，无需重新配对。
- `pause` 停止转发并保留配对，`disconnect` 断开该渠道。已提交任务可能继续运行。仅按用户要求变更。
- 仅在用户要求回传文件时，核对文件内容可交给该私聊后，将 `im attachment` 返回的 `markdown` 原样放在本轮最终答复中，例如 `[附件](architecture.md)`。命令只生成标记，`sent=false`，发送时再校验路径和内容大小。不要用代码块包裹。图片用 `![结果](images/rendering-0.4.9/after.png)`。电脑本地发起的任务不会回传。
- 项目内文件每个最多 20 MiB，图片最多 8 MiB。每轮合计最多 4 件、32 MiB。微信优先使用语音转写，其他录音、视频和文件以临时路径交给 Agent。微信 SILK 语音发送待实测，飞书使用 Ogg Opus。其他音频按文件发送。不要自动运行附件或把临时路径当作可回传的项目文件。

## 从源码验证

```powershell
.\scripts\windows\project.ps1 build
.\target\debug\ai-terminal-cli.exe --help
```

构建生成三个独立入口。开发与测试命令见[脚本目录](../scripts/README.md)，架构见[运行与配置](../.agents/architecture/runtime.md)。
