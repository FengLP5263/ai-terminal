# 显式终端交互与会话生命周期

简体中文 | [English](terminal.en.md)

要求 native_controls 能力。只有任务需要读取或操作终端内容时才使用；普通建组、配色、改名无须读取屏幕。目标用完整 UUID，受管调用可用 current（调用者，不是界面 active）。这些命令只操作该管理器拥有的真实 PTY。

```powershell
ai-terminal-cli terminal read <UUID> --offset 0 --limit 100
ai-terminal-cli terminal write <UUID> --text '待输入文字'
ai-terminal-cli terminal write <UUID> --file input.txt
ai-terminal-cli terminal write <UUID> --file -
ai-terminal-cli terminal key <UUID> --key escape
ai-terminal-cli terminal scroll <UUID> --lines 20
ai-terminal-cli terminal scroll <UUID> --offset 0
```

read 读取当前可视网格，scope=current_viewport；不会复制全部 5,000 行历史。offset/limit 用于当前屏幕响应分页；滚动历史用 scroll 再 read，正 lines 向旧内容、offset=0 返回底部。这是终端展示文字，不能据此推断任务完成，状态仍用 session show 的原生 activity。

write 文本最多 64 KiB、UTF-8，不含 NUL；--text 与 --file 二选一，文件 `-` 从 stdin 读取。默认只填入文字；显式 `--submit` 再发送回车，可能执行 Shell 命令或提交模型任务，必须符合用户已授权的任务范围。不要自动响应信任／登录／权限，不要为了“让 Agent 启动”把任意输入打进未知运行程序；有专门的 session run。

文本按终端粘贴模式传递（bracketed paste 时移除 ESC，普通模式统一换行为 CR）。不是附件 API，也不模拟系统剪贴板。key 支持 enter、escape、tab、backspace、up/down/left/right、home/end、page_up/page_down、ctrl_c/ctrl_d/ctrl_l/ctrl_z；方向键保留应用光标模式。scroll 只改变本地历史，不向 CLI 发方向键／鼠标；--lines 与 --offset 二选一，范围不超过 5,000。

输入／读取正文只在有界请求或响应中短暂存在，不写日志、工作区或回执。修改回执存 SHA-256 请求指纹与确认信息；读取内容不进入回执缓存。Agent 自己和 Shell 可能按它们的设置保存输入，管理器不会修改这些外部配置。不要把敏感正文写入命令日志；必要时从 stdin／文件传入，并按调用者自身策略管理输入文件。

```powershell
ai-terminal-cli session acknowledge <UUID>
ai-terminal-cli session stop <UUID> --force
ai-terminal-cli session restart <UUID> --force
ai-terminal-cli session start <UUID>
```

acknowledge 只清除未读，不切换会话。stop 停止该会话拥有的进程树但保留 UUID、组、颜色和排序；restart 重新建立 Shell。运行终端停止／重启需要 --force；未运行时 restart 不需要。要重新运行 Agent，先明确停止原程序，再 session run（不能对正在运行的 Shell 使用 run）。查询 process_id 可核对实际 PTY 身份；running 不是任务就绪或完成。关闭会话与停止进程不同：session close 会删除导航元数据。

多行文本中的换行本身可能在普通终端模式下执行命令；--submit 控制是否额外追加回车，不会转义 Shell 语法。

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
