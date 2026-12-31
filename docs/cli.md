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

会话因目录失效而启动失败时，先检查 `instance capabilities` 中的 `session_directory_recovery`。用 `session show ID` 查看原路径 `directory` 和建议的默认目录 `recovery_directory`。原路径已恢复时用 `session start ID` 重试。需要更换时，运行 `session recover ID --default` 或 `session recover ID --directory PATH`。管理器会保存新路径并启动原会话的 Shell，结果中的 `running` 和 `directory` 可用于核对。会话正在运行或原目录可用时拒绝更换。旧管理器需要升级后才能更换失效目录。

使用 `ai-terminal-cli session run ID --agent agy` 启动 Antigravity CLI，使用 `ai-terminal-cli session resume ID --agent agy --conversation-id CHAT_ID` 恢复指定对话。`antigravity` 是 `agy` 的别名。可用 `agy conversations list` 核对对话 ID。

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

每个会话的文件和 Git 差异共用一个只读预览标签。先用 `ai-terminal-cli instance capabilities` 确认 `capabilities.preview_tabs=true`。用 `file show` 或 `git diff` 核对路径和 `preview_tab`。要保留当前标签，执行 `ai-terminal-cli file pin` 或 `ai-terminal-cli git pin`，相当于双击标签。文件加载完成后用 `file show` 查看 `editing`。可编辑文件进入源码编辑。对于 Markdown、HTML 和已保留的文本 SVG，可用 `file source` 与 `file preview` 切换显示。位图、PDF 和差异保持只读。当前标签类型不匹配时返回 `not_found`。旧管理器沿用原来的打开行为，无需执行 pin。

`git more` 无更多记录时返回 `queued=false`。`git inspect` 和 `git open-diff` 必须使用已加载的提交或工作区更改。请求失败时原差异仍然打开，按块操作前须核对当前路径和版本。

当 `capabilities.word_wrap=true` 时，在当前文本视图执行 `file wrap --enabled true` 或 `file wrap --enabled false`，等效于按需切换 Alt+Z。`file show` 的 `document.word_wrap` 返回当前状态，无法换行的视图返回 `null`。可编辑 SVG 的源码也支持换行。

当 `capabilities.json_preview=true` 时，打开完整且符合预览限制的 JSON 后，`file show` 返回 `document.kind=json` 和 `document.source=false`。`file formatted` 读取全部格式化行，`file folds` 列出折叠范围的起始行 `line`、结束行 `end` 和折叠状态 `collapsed`。两条命令均可用 `--offset 0 --limit 100` 分页。按格式化行号执行 `file fold --line 2` 或 `file unfold --line 2`，行号从 1 开始且必须是可折叠的起始行。折叠只影响显示。`file source` 切回原文，`file preview` 返回预览，`file read` 始终读取源码页。旧管理器缺少对应能力时使用 `file read`。两种查询的结果都不进入操作回执缓存。

- 管理器支持 `capabilities.animated_images` 时，`file open --path RELATIVE` 在当前图片标签自动播放 GIF、动态 WebP 和 APNG。`file show` 的 `document.animation` 返回 `state`（`loading`、`playing`、`finished` 或 `failed`）、`frame` 和 `iteration`（帧与轮次均从 1 开始）。识别为静态图片后该字段为 `null`，旧管理器可能没有此字段。
当 `instance capabilities` 返回 `capabilities.html_interactive_default=true` 时，`file open` 打开可预览的 HTML 和 `file preview` 返回预览都会自动执行脚本并允许联网。只打开可信页面。用 `file show` 查看 `document.html_preview`，取值为 `pending`（等待显示）、`starting`（正在启动）、`interactive`（已启动）、`stopped`（已停止）、`unavailable`（不可用）或 `source`（源码）。用 `file source` 切换到源码并结束预览。旧管理器可能需要手动启动，且不返回此状态。若支持 `html_preview_stop`，可用 `file stop-preview` 停止当前 HTML 标签的交互。切换标签或会话后仍保持停止，`file preview` 可重新启动。旧管理器可用 `file source` 退出交互。

先运行 `ai-terminal-cli instance capabilities`。`capabilities.git_diff_layout` 为 true 时可用 `--git-diff-layout side_by_side|inline` 设置所有会话的差异视图，默认并排。`capabilities.preview_settings` 为 true 时可用 `--pasted-image-preview` 切换粘贴图片预览。旧管理器缺少对应能力时，跳过该操作。

```powershell
ai-terminal-cli settings set --git-diff-layout side_by_side
ai-terminal-cli settings set --pasted-image-preview true
ai-terminal-cli settings show
```

用 `ai-terminal-cli settings show` 核对 `settings.git_diff_layout` 和 `settings.pasted_image_preview`。窗口过窄时临时显示行内差异，保存的布局不变。

- [设置与窗口](../skills/ai-terminal/references/settings.md)：全部可见设置、浮窗开关／透明度／边框／缩放／位置，侧栏收起、完全隐藏与恢复，窗口状态和截图。`floating status` 返回浮窗设置。置顶开启后，管理器会在切换应用等事件后复查遮挡，命令无需重复执行。
- 网页标签需要 `web_tabs`。在选中的会话中用 `web open [URL]` 新建，`web list` 查看标签 ID，`web select ID` 切换，`web close [ID]` 关闭。用 `web navigate URL`、`web back`、`web forward`、`web reload` 操作当前网页，再用 `web show` 查询实际地址、标题、加载状态和前进后退能力。
- 在网页标签打开本地 HTML 还需要 `web_local_html`。例如 `web open "C:\demo\页面.html"` 新建标签，`web navigate "file:///C:/demo/页面.html"` 在当前标签打开。只传入用户指定的可信 HTML。用 `web show` 检查 `url` 和 `state`，本地地址返回编码后的 `file:///` URL。路径格式无效返回 `invalid_url`，文件无法加载时状态为 `failed`。
- 网页缩放需要 `web_zoom`。用 `web zoom 125` 将当前网页设为 125%，范围为 25% 到 500%。`web zoom 100` 恢复原始比例。用 `web show` 核对 `zoom_percent`。
- `web clear-address` 需要 `web_clear_address`，清空并聚焦地址栏，保留当前网页。窗口在后台时保持空白，回到前台后聚焦地址栏。用 `web show` 核对 `address_empty` 和 `url`。
- [文件／Git／媒体](../skills/ai-terminal/references/viewing.md)：惰性文件树、分页阅读、PDF 只读预览、HTML 交互预览、Markdown 渲染、图片缩放、音视频播放、Git 差异和按块操作。用 `git blocks` 查询块编号和版本，再用 `git stage-block`、`git unstage-block` 或 `git restore-block` 操作指定块。还原会修改工作区，需明确授权并传入 `--force`。
- [终端交互](../skills/ai-terminal/references/terminal.md)：显式视口读取、文字／按键／本地滚动、停止／重启和未读确认。

这些接口使用现有原生实现；设置先校验再保存，立即生效。文件／Git／媒体异步排队，用 loading／error 和实际结果核实。CLI 不接管系统文件选择器、安装卸载、其他应用或用户的剪贴板，也不提供界面本就没有的 Git 写操作。命令完整列表见 `--help`。

历史差异加载完成后，若管理器支持 `git_diff_base`，`git diff` 返回的 `base_commit` 和 `source.Commit` 分别是比较基准和所选提交的完整 ID。合并提交以第一父提交为基准，根提交的 `base_commit` 为 `null`。本地更改不返回该字段。旧版管理器可用 `git inspect --commit <完整SHA>` 后查询 `git commit`，核对 `commit.id`，取 `commit.parents[0]` 作为基准。

未发布增量将右侧文件／Git 面板状态按会话 UUID 保存：切换时恢复各自的文件页签、Git 页签或收起状态；新会话默认收起。CLI 的 panel open／close 只影响当前选中的会话。

未发布增量还把提问提醒与生命周期分开：收到 Codex OSC9 `Question:` 通知后，在侧栏／浮窗显示黄色未读提问标记，Agent 可同时保持“进行中”。session list／show 的 question_unread 表示未查看提醒，查看／acknowledge 后清除，不代表已回答。问题正文不保存。

Codex 0.167 的 Auto 通知对未识别的终端可能只响铃；铃声没有可分类的提问信息。要启用这条提醒路径，由用户在 Codex 选择 `tui.notification_method = "osc9"`；需要在终端仍有焦点时也发出通知，可选择 `tui.notification_condition = "always"`，使用通知白名单时加入 async-question。管理器不改写用户配置，也不为此注入会让 Codex 退出共享后台的 -c 选项。来源：[异步提问通知](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/chatwidget/notifications.rs)、[通知后端](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/notifications/mod.rs)。

## 远程对话与附件

普通文字由网关回复。发送原文件需要 `capabilities.im_send_file=true`。操作前确认 `instance info` 返回 `capabilities.im_gateway=true`。用 `im status` 核对当前实例提供的渠道。新版还会在 `capabilities.im_channels` 返回列表。0.35.0 支持 `wechat`、`feishu`，0.36.0 起还支持 `dingtalk` 和 `wecom`。

```powershell
ai-terminal-cli instance info
ai-terminal-cli im status
ai-terminal-cli im current --json
ai-terminal-cli im status current
ai-terminal-cli im connect --channel wechat
ai-terminal-cli im targets --channel wechat
ai-terminal-cli im bind current --channel wechat --thread <CODEX_UUID>
ai-terminal-cli im send-file "reports/report.pdf" --turn TURN_ID --json
ai-terminal-cli im delivery DELIVERY_ID --json
ai-terminal-cli im pause --channel wechat
ai-terminal-cli im disconnect --channel wechat
```

- 用 `im status` 查看连接与转发。`connected=true` 且 `paused` 表示已连接、未转发。`reconnecting` 时等待恢复。每个渠道可绑定一个会话，多个渠道可共用同一会话。只有发起私聊的人能在原渠道追加同一任务的消息，其他来源等空闲后重发。回执、回复和附件只回原私聊。
- `im current`（等同于 `im status current`）返回调用会话的绑定状态。`bound` 和 `working_channel` 均不能证明当前可以发送。只有网关确认输入已提交后才开放回传。受管终端通过会话标识定位。缺少该标识的共享 Codex 仅在原生 `CODEX_THREAD_ID` 唯一匹配当前绑定时可用。切换、暂停、退出或本轮结束都会使旧 TURN_ID 失效。
- `im connect --channel NAME` 打开桌面连接页。支持 `capabilities.im_routing=true` 时可用以下直接操作。仅按用户明确要求改变连接、凭据或转发。旧实例仍可用 `im route ID --channel NAME` 推荐目标，收到 `confirmation_required` 后由用户在桌面选择。
- `im reconnect --channel NAME` 使用已保存的机器人凭据，微信会打开二维码，需本人扫码确认。`im status` 的 `saved` 表示有可复用的机器人配置。连接成功后单独选择目标。断开后用 `im forget --channel NAME` 清除该机器人的本机凭据。
- 飞书、钉钉和企业微信可用 `im configure --channel NAME --stdin` 首次连接或更换机器人。仅从可信的本地程序用管道输入 UTF-8 JSON 对象，字段为 `id` 和 `secret`，最多 4096 字节。验证成功后才替换保存值。不要把密钥写入参数、环境变量、对话或日志。不要读取或转述二维码、验证码、私聊身份或凭据。
- `im targets --channel NAME` 列出可用对话，按 `label` 和 `directory` 确认目标。`im bind ID --channel NAME` 直接选择列表里的 `session_id`，受管会话可用 `current`。Codex 必须附加 `--thread UUID`，值取同一条目的完整 `thread_id`。其他 Agent 省略此项。`codex_lookup_failed=true` 时重查列表，不能猜测 ID。
- `validating` 表示正在核对。回读 `im status` 的 `session_id`、`thread_id` 和 `forwarding` 或 `working` 确认结果。受管 Codex 使用原生标识时，`/resume` 后自动跟随。若 `route_error=true`，重新查询目标。`im pause --channel NAME` 只停止转发，`im disconnect --channel NAME` 断开连接。已提交任务可能继续执行。
- 用户明确要求发送、回传或重发某个文件时，先调用 `ai-terminal-cli im current --json`。仅当本次查询成功且 `result.can_send_file=true`，取 `result.turn_id` 作为 TURN_ID。使用 `ai-terminal-cli im send-file "文件路径" --turn TURN_ID --json` 提交一件原文件。每次重发都重新查询。无需选择聊天对象或平台。没有活动的 IM 请求时保持本地交付，不自行绑定或群发。
- 只有 `ok=true` 且 `result.sent=true` 才能报告渠道已接受。状态不明且有 DELIVERY_ID 时用 `im delivery DELIVERY_ID` 查询，禁止盲目重发。拒收或投递失败时说明原因，避免在私聊正文暴露本机路径。投递记录只在当前实例内存中保留最近 64 个待查或已结束的请求。
- 使用当前对话目录的相对路径或本机盘符绝对路径。可以指定桌面或之前生成的文件。网络地址、父级跳转和重解析点不可用。当 `attachments.limits=channel` 时，网关不设单件大小、单轮件数或总大小上限。每件调用一次，按渠道回执确认。收到 `channel_limit` 时说明平台限制，不自动打包、拆分或重试。用 `--as-file` 将图片或媒体按原文件发送。零字节文件保持原样，飞书返回 `empty_file`。网关不打包，不从正文、Markdown 或生成记录推断附件。`im attachment PATH` 仅兼容生成本地链接 `reply_markdown`。

## 从源码验证

```powershell
.\scripts\windows\project.ps1 build
.\target\debug\ai-terminal-cli.exe --help
```

构建生成三个独立入口。开发与测试命令见[脚本目录](../scripts/README.md)，架构见[运行与配置](../.agents/architecture/runtime.md)。
