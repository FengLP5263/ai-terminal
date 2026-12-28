# 外部集成与关联仓库

Git 查看操作只读。用户明确操作本地差异块时，`src/git/blocks.rs` 使用 Git for Windows 的 `git apply --cached` 暂存或反向取消暂存，用 `git apply --reverse` 还原已确认的工作区内容。仅使用本机 Git 输出构造补丁。历史差异、冲突、截断、二进制和需要内容过滤器的文件不提供写入。所有操作禁止仓库 hook 和远程传输。

0.12.0-preview.5：终端粘贴在按键触发时识别 Windows CF_HDROP 文件列表，用 DragQueryFileW 读取路径并逐个加引号、空格分隔后写入 PTY；无文字时读取文件列表，优先于图片格式。仅查询路径，不读文件正文、不复制临时附件、不改剪贴板、不发送回车。位图截图继续交给 CLI 原生图片粘贴；附件识别由 CLI 负责。最多 1,024 项、合计 65,536 个 UTF-16 单元，格式异常整体回退既有粘贴路径。

简体中文 | [English](integrations.en.md)

| 对象 | 定位 | 合约与所有权 | 协调 |
| --- | --- | --- | --- |
| Codex CLI | 当前／持久 PATH 与用户安装目录 | CLI 自有认证、信任和 hook schema；管理器只注入本次参数 | 升级后重新验证配置解析、/hooks 审查及实际生命周期 |
| Claude Code | 当前／持久 PATH 与用户安装目录 | CLI 自有认证、模型、插件和权限；--settings 仅会话级 | 模型请求必须显式授权；CLI 可自行保存它自己的运行状态 |
| Qoder CN CLI | 公开 qodercn／qoderclicn 入口，支持原生与 npm 安装 | CLI 自有登录、模型、目录信任；--settings 仅会话级，显式设置优先 | 合成状态与真实启动分开验证；不自动确认信任或发起模型请求 |
| Kimi Code CLI | 公开 `kimi` 入口 | CLI 自有模型、登录与配置；0.4.8 预览接入通知 | 0.4.7 仅身份识别；0.4.8 预览边界见下文 |
| ZCode CLI | 公开 `zcode` 入口；本次实测社区 zcode-app-cli | 配置与认证归对应发行版及 CLI 管理 | 同上，区分官方与社区版验收结果 |
| TRAE CLI | 公开 `traecli` 入口 | CLI 自有模型、登录与配置；0.4.8 预览接入通知 | 0.4.7 仅身份识别；0.4.8 预览边界见下文 |
| Antigravity CLI | 公开 `agy` 入口 | [会话级 --settings](https://antigravity.google/docs/cli/reference/) 启用 [statusLine](https://antigravity.google/docs/cli/statusline/) | 已有自定义状态栏或显式指定 --settings 时保留原配置 |
| PowerShell | Windows 系统组件 | 普通交互 shell，无 AI 工作状态推断 | 管理器负责本会话进程树，不修改用户 profile |
| Git Bash | 可选的 Git for Windows 安装 | 加载系统／用户启动配置后追加本会话目录通知与入口，不修改用户文件 | 无 Git Bash 时明确提示，允许改用可用的 PowerShell／CMD；WSL 和其他 Bash 不代替 Git Bash |
| 用户工作目录 | 用户主目录、最近目录或终端 cd 后的目录 | 被打开的项目仍归用户和其项目规范管理 | 选择目录不授权管理器／开发者修改其中代码 |
| Warp | 仅手动参考／REA 静态对比 | 不属于运行依赖，无代码／数据接口 | 不修改或注入其运行进程，不复制其私有实现 |

没有已知的其他源码仓库依赖；桌宠等相邻目录不是本项目的自动修改、提交或发布范围。
统一仓库位置通过相对路径或 REPO_ROOT 表示，个人工作区和会话 ID 留在忽略的本机台账。

hook 协议由 src/status.rs、bridge.rs、launch.rs 维护：事件带本地会话、代次、Agent session、turn 等元数据。
可选 parent_invocation 和 console_processes 关联嵌套 Shell 的父调用与所属控制台；旧发送端缺失时兼容 None。ShellStarted／ShellEnded 仅更新临时头像，不推断任务状态，进程 ID 列表不持久化。
状态事件只传 reducer 所需字段。微信配对后的独立回复交换见下文；helper 返回空结果，不作权限决定。
旧代次／旧回合／子会话过滤与重试去重须保持。CLI 版本变动可能使 hook 失效，不能仅依赖静态配置解析判定联调通过。

验证顺序：安装并配置用户 CLI → 构建 manager/helper → 离线测试 → 隔离原生 smoke → 用户审查 hook → 按授权做真实回合。
原生 smoke 的合成事件、实际 TUI 的未提交文本、真实模型回合是三类不同证据。
不存在跨仓库部署顺序；未来若建立服务／仓库关系再补相应契约及独立发布授权。

0.3.0 终端会话只通过本会话的 codex/claude 入口转发真实 CLI，启动／退出与任务状态协议分开。CLI 始终沿用已有认证、模型和信任；未支持的入口不猜测图标或工作状态。

Codex 的会话级 hook 以固定命令读取 AI_TERMINAL_HELPER，不将安装目录写进可信定义。用户／项目 hook 与信任记录不由管理器修改。状态恢复允许前台调用内显式 resume／clear／fork 切换，不以输出文本猜测会话身份。

0.3.6：agent_id 标识的子 Agent hook 不参与根会话状态，agent_type 本身不代表子会话。Claude 全屏的滚动通过其请求的终端鼠标协议传输，不解析绘制文字作为任务状态，不修改用户 renderer 偏好。

0.3.7：Codex 默认 TUI 与独立引擎均保留 CLI 自有逻辑。其 SessionStart 可能延迟到首轮任务；使用真实 CLI＋loopback 模拟 Responses 验证 hook 时，必须明确标识为离线假模型回合，不称为真实模型验收。Codex 与 Claude 的 Windows 图片粘贴交由原生 Alt+V；管理器只查图片格式并传递快捷键，不代理附件或模型请求。


0.4.0 HookEvent 新增可选 exit_code；旧发送端缺失时兼容 None，受管 ShellAgentEnded 传递真实退出码。StopFailure（现有 Claude 配置）和非中断的非零进程退出标记 Failed；工具失败但 Agent 继续恢复时仍保持 Working。用户中断退出码不当作失败。当前 Codex hook 接口没有 StopFailure，未被官方事件导出的 CLI 内部错误不会通过解析屏幕或静默超时猜为失败；具体状态仍应在原 CLI 中核实。

原生浮窗只导航当前管理器的会话，不接管其他进程中的旧版会话，也不修改用户级 CLI 配置或信任。

## 原生控制台与公开启动器

Microsoft.Windows.Console.ConPTY 是固定版本的本地运行依赖，来源和 MIT 许可保存在 assets/windows/conpty，不是模型代理或关联源码仓库。它以程序旁的文件运行，遵循现有 ConPTY／Job 生命周期。

标准 npm 启动器的字面目标核查不执行脚本、不读取 CLI 认证／模型设置、不修改全局 PATH，也不根据任意退出码重试模型命令。未知包装器保持原来的调用方式。

2026-11-03 用户取舍：Codex 优先保留准确的状态提示，暂不启用共享 agents 入口。保持独立模式和会话级 hook；不要仅为恢复 for agents 删除注入参数、改用户配置或退回输出猜测。0.166.0 启动源码仍对不兼容的会话级配置排除共享后台。后续恢复入口必须同时验证跨终端状态归属、切换对话与关闭回收；记录见 [界面核查](../../docs/ui-rendering.md)。

后续开发采用 Codex 的 OSC 7501 明确生命周期，解除默认会话级配置与共享后台冲突。2026-11-03 的暂缓决定作为历史保留；原生模式及显式 --no-daemon 兼容模式的当前边界见运行记录。原生状态只属于当前受管 PTY，不订阅或控制用户的其他 daemon 会话，不收集对话正文或凭据。

0.4.6：Codex 的带 app 身份的原生通知可直接建立当前 PTY 的身份，覆盖绝对路径、别名和远程 resume 入口；不需要修改这些命令，也不订阅共享后台。clear 不建立身份或表示退出，返回当前代次 Shell 提示符才清理未经 helper 的身份。其他 Agent 仍通过已接入入口识别。

## Qoder CN CLI（0.4.6）

只识别官方公开的 `qodercn`／`qoderclicn`，不把 Qoder IDE 的 `qoder` 或国际版当作 CN CLI。沿用 PATH、注册表持久 PATH 和已有 npm／用户安装目录发现；同目录优先原生 exe，再处理 cmd／bat；只跳过已确认目标缺失的标准 npm 包装器。

`--settings` 只引用本次 runtime 的 hook 文件，使用原生 helper 的 exec 形式及 `args`，不引入 PowerShell 启动开销、不返回权限决定或上下文。只注册 Qoder 支持的事件，不注入 Claude 专用 PostToolBatch。显式用户 `--settings` 不覆盖、不合并私有内容。恢复参数为 `--resume <id>`。CLI 自行处理登录、模型、权限和目录信任；未信任目录中的 hook 可能被 CLI 阻止。

状态基于官方 SessionStart、UserPromptSubmit、工具／交互通知、Stop、StopFailure 与实际退出；不以输出或进程存在猜状态。桥继续丢弃子 Agent、正文及认证信息，调用／启动代次隔离。Qoder 的 source=new 可切换前台会话。鼠标拖选与 Alt+V 图片粘贴复用正式终端能力。

接口来源：[参数](https://docs.qoder.cn/en/cli/cli-reference)、[配置合并](https://docs.qoder.cn/en/cli/settings)、[Hooks](https://docs.qoder.cn/en/cli/hooks-reference)、[快捷键](https://docs.qoder.cn/en/cli/interface)。实际版本核查、未提交启动截图、合成 hook 与真实模型回合分别记录。

## Kimi Code／ZCode／TRAE CLI（0.4.7）

识别已安装的公开入口 `kimi`、`zcode`、`traecli`。会话 shim 保留原参数，并按调用 ID 报告 ShellAgentStarted／ShellAgentEnded，仅用于头像与启动／退出识别；不解析输出或推断任务进度。本版尚未接入这三个 CLI 的会话级任务通知，也不复制或修改用户／项目 hook、provider 或认证配置。上游 hook 能力可能随版本变化，管理器未接入不代表 CLI 没有 hook。

本次核查的安装版本为 Kimi Code 2.5.0、TRAE CLI 0.213.1 public，以及社区 zcode-app-cli 3.17.2-44（运行时 0.17.1）。后者是独立社区终端前端，不是 Z.ai 官方独立 CLI 发行包，不能以它的启动结果代表其他 ZCode 版本兼容。产品图标来源与已安装 CLI 的发行来源分别记录；图标逐文件身份见 assets/icons/SOURCE.json。

shell_switch_probe 的 `kimi`、`zcode`、`traecli`、`agy` 模式在全新管理器工作区中启动实际入口、截取启动画面，再聚焦终端空白区，只向自建 CLI 发送 Esc／Ctrl+C 并检查返回 Shell 的截图。不提交模型提示，不接受目录／hook 信任。真实启动、合成生命周期与付费模型回合保持为三类证据。

Antigravity CLI 使用 PATH 或 `%LOCALAPPDATA%/agy/bin` 下的 `agy`，不启动桌面编辑器。仅交互式会话注入临时 statusLine 命令。辅助程序只提取对话 ID、标题、状态和待确认标记，不输出文字。空闲也可能源于取消，不表示任务完成。缺少能对应当前回合的最终回复时不启用 IM 转发。

## 0.4.8 预览接入

Kimi Code 2.5.0 使用自身 pi-tui 的 OSC 7501 `app=kimi-code`；仅受管入口开启本次进程的 `PI_PROGRAM_STATUS`，显式关闭优先。TRAE CLI 0.213.1 使用自身 `-c` TOML hook 覆盖与 CLI 信任审查，实际事件和原生启动分别验证。ZCode 社区版使用其公开的 [Host integration v1](https://github.com/kingsword09/zcode-cli/blob/main/docs/HOST_INTEGRATION.md) 设置路径，不调用 vendor 私有入口；整份设置替换带来的配置保护与事件缺口见运行记录。没有将社区前端冒充官方 ZCode CLI。

三者都不解析屏幕正文、不自动登录或确认信任。真实模型任务仍需用户验收。

0.4.8-preview.2：社区 ZCode 缺少公开、可归属当前 TUI 回合的模型失败／中断结束事件。0.4.8 按用户验收意见直接显示已收到的 hook 状态，开始后显示进行中，未收到后续通知时保留该状态；内部 turn.failed、通知正文与调试日志均不作为稳定集成协议。明确完成 hook 才显示完成，非正常进程退出仍可显示失败。TRAE 当前企业 CLI 的认证前提是企业旗舰版账号及 PAT，个人订阅和第三方 API Key 不替代该登录。

0.4.9 预览的 Qoder 元数据仅新增白名单 permission_mode，并从 Notification.details 提取有长度上限的 toolName／toolUseId；input、message 与未知模式当场丢弃。已核对 CN 1.1.83 的公开安装代码和官方 hook／权限文档；合成 helper 事件、真实 CLI 启动与用户模型任务验收分别记录。

0.4.11 预览：调用真实 Agent 前，仅从其子进程 PATH 排除本会话 shim 目录，避免公共分发器查询其他别名时再次进入管理器包装器。外层交互 Shell 保留入口；用户 PATH、CLI 文件和配置不变，hook 继续使用绝对 helper 路径。

0.4.12：Git for Windows 另作为可选只读工具，提供当前目录的分支、状态与历史；不捆绑、自动安装或访问远端。不把查看仓库视为修改代码、提交或同步的授权；不持久化文件正文、提交历史或凭据。界面和限制见 [Git 面板](../../docs/git.md)。

0.13.0：Qoder 国际版通过公开 qodercli（受管 Shell 同时提供 qoder／qodercli）接入，独立于 Qoder CN；不将 IDE 的 qoder 命令视为 CLI。复用会话级 --settings、--resume 及 Qoder hook 事件，不覆盖显式设置、不写用户配置或确认信任。本机 1.1.90 的真实启动、合成 hook 和真实模型回合分别记录。官方接口见 https://docs.qoder.com/cli/cli-reference 与 https://docs.qoder.com/cli/hooks 。Windows 音视频解码使用系统 Media Foundation，不引入其他源码仓库。

0.16.0。Qoder 和 Qoder CN 的自动命名使用公开 CLI 入口的 `--acp` 模式，仅发送 `initialize` 和按目录筛选的 `session/list`，按生命周期事件中的对话 ID 取 `title`。当前台会话的标题无法通过该接口取得时，保留终端原名称。查询由独立子进程执行，设有时限、页数和输出大小上限。官方接口见 [Qoder CLI](https://docs.qoder.com/cli/cli-reference) 和 [Qoder CN ACP](https://docs.qoder.cn/cli/acp)。

TRAE CLI 通过公开 `app-server --stdio` 的 `thread/read` 读取指定 ID 的 `name`，参数 `includeTurns` 为 false。社区 ZCode 通过公开 `zcode app-server` 的 `session/list` 传入单个 `sessionIds` 条目，只采用 ID 匹配的 `title`。接口分别核对 TRAE CLI 0.214.1 与 zcode-app-cli 3.17.2-44／运行时 0.17.1。CLI 版本或配置缺少所需入口时，查询结束后保留原名称。

Claude Code 使用 [官方 hook](https://code.claude.com/docs/en/hooks#sessionstart-input) 的 `session_title`，字段由 CLI 提供自定义标题。Kimi Code 使用自身终端标题并匹配根进程身份。标题接入沿用已配置的会话级 hook 和终端生命周期通道。


0.14.0 预览：其他 Agent 可通过 ai-terminal-cli 管理导航、会话所属进程生命周期和团队编排，能力范围与用户授权一致。session run 仅在没有运行终端的会话中调用现有公开 CLI／shim，不向已有终端注入输入、不发送提示词、不接受信任或权限。preview.1 查询仅导航和状态元数据；preview.2 的显式内容接口见下文，不暴露 hook token 或账号。CLI 接口和消费技能分别见 docs/cli.md 与 skills/ai-terminal/SKILL.md。

0.14.0-preview.2：src/control/actions.rs 与 cli/native.rs 定义原生控制命令，src/app/control/native.rs 在 App::logic 执行设置、窗口／浮窗、面板、文件／Git 只读查看、媒体及显式终端 I/O。设置完整校验并原子保存后应用，不重启 PTY。文件／Git 复用有界后台读取，返回 loading、error 与分页；媒体复用当前文档拥有的原生引擎。终端读取仅当前 viewport；输入最多 64 KiB，只有显式请求才传递，不作为状态推断来源。回执保存 SHA-256 请求指纹与无正文确认，读取响应不缓存。截图只捕获本实例主窗口，PNG 编码在后台执行，不覆盖已有文件；输出是显式请求的制品而非自动日志。能力由 instance capabilities 发现；旧管理器通过 Info 预检明确拒绝新命令。

0.15.0：session resume 只使用已有的 Codex／TRAE resume ID、Claude／Qoder／Qoder CN --resume ID 入口。管理器 UUID 与 Agent 对话 ID 分开校验；Codex 要求 UUID，其他已接入恢复入口只接受有界 ASCII 标识。Kimi／ZCode 明确不支持，不转为任意启动参数。CLI 不读取外部 Agent 的私有历史数据库、提示词或凭据，也不宣称 process_started 已验证对话恢复。

0.22.0：图片预览为各 Agent 使用当前原生编辑区适配器，只有确认原生占位符后才绑定。Qoder／Qoder CN 三道分隔线及稳定编号（含 #0）；Codex 阴影或默认背景输入区及删除重编号；Claude／TRAE 有边框输入区；Kimi 另识别 [image:…] 的不透明身份；ZCode 原生 Ctrl+V 及独立 Images 附件行，其他 CLI 保留既有图片快捷键。真实隔离 ConPTY 已核验 Qoder 两版及 ZCode 的四次快速图片粘贴，以及 ZCode 的原生中间删除与正确重编号；Codex 0.173 用户实机原生附件已接受，补齐灰色输入区上下留白识别并通过首张匹配／删除隔离回归，用户已通过预览验收，Claude Code 用户实机原生附件已接受，修复不可断行提示符空白及隐藏物理光标后真实四次快速粘贴通过。独立 Claude Code 进程接受三张合成 PNG 后，删除中间图保留 #1 和 #3，再删除 #1 仍保留 #3；已核对剩余纹理身份；Kimi、TRAE 缺少验收账号，尚未实机验收。不把合成布局冒充真实验收。无法识别或有歧义时不显示错误图片；不合成删除键、不代理附件或模型。

文件列表仍按原有带引号的路径写入 PTY；开启图片预览时，宿主收到与实际粘贴一致的未加引号路径列表，通过单个有界后台解码线程读取明确复制的图片文件。只有可识别的当前输入区确认原生图片占位符或对应的完整文件路径后才显示缩略图，按输入顺序排列。原生删除或移除路径时同步移除预览。非图片、无法读取、超限或无法确认的文件不显示；不开启时不解码文件，不改写剪贴板，不复制附件，也不改变 CLI 输入。

本次复制文件专项实机验证：独立 Codex、ZCode 进程保留完整带空格的文件路径；Claude Code、Qoder CN 转换为原生图片占位符，四者均确认生成对应预览。Qoder 国际版在登录页面阻挡，Kimi、TRAE 未作本次真实粘贴验收。真实 Codex 再次验证连续四次粘贴带空格的长图片文件路径，全部生成缩略图（1 个文字路径、3 个原生附件）。合成 ConPTY 与文件解码回归另外核查混合 PNG/JPEG、普通文件过滤、原生占位符／路径删除以及 14 张缩略图和原生截图；新增 15 张截图、4 次重复长路径、11 张截图的 30 张混合软换行场景及慢解码隔离。

## 个人微信与运行中 Agent

个人微信使用[腾讯 iLink](https://github.com/Tencent/openclaw-weixin/blob/main/docs/protocol.md) 自绑定和 WinHTTP HTTPS 长轮询。只接受确认后扫码人的新私聊，按消息 ID 去重，用原消息上下文回复。渠道接收与任务处理分开。16 项有界队列在收件时固定路由，撤销后不重放。每轮原私聊最多补充 128 条，最多保留 8 个补充附件的临时文件。手机确认后建立账号连接，桌面选择会话后转发。没有目标时仍使用原游标长轮询 getupdates，空闲超时正常续拉。渠道上线且目标验证通过后才开始转发。任务沿用目标会话权限，操作审批留在电脑。

同一会话可接入多个渠道。路由独立撤销。每个会话通过 RemoteTurn 在消息入队和附件下载前确定本轮的路由与发送者。仅同一路由和私聊可以补充输入。其他输入固定为忙碌，稍后出队也不执行。最后一条相关消息处理完毕即释放占用。答复和附件只通过发起消息的回调发送，失效路由禁止回传。校验中和已生效的绑定必须保持同一终端与同一 Codex 对话的对应关系。只为有效目标绘制各渠道角标。Codex 原生标题只能排除冲突，不能据此选定或恢复对话。收到原生空闲事件、标题变化、窗口重新获得焦点或打开渠道管理时，在后台按原 ID 复核共享对话，不扫描历史。标题变化期间阻止新消息，失效时仅撤销该路由。远程消息是原会话的另一种输入。Agent 在同一终端显示对话，用户可直接继续输入。管理器不另存或绘制问答。

[Codex App Server](https://developers.openai.com/codex/app-server/) 使用 CODEX_HOME（默认用户目录下的 .codex）里的 app-server-control/app-server-control.sock。仅连已有的本地共享服务。受管 Codex 的普通交互启动检测到本地共享服务时，用本次进程参数配置 tui.terminal_title，保留活动图标、会话名和项目，增加 thread-id。显式自定义配置、独立模式、其他远端和非交互命令保留原参数。原生状态事件仅用于识别 CLI 和生命周期。接收原生标题中的完整 UUID 或 29 字符前缀，后台一次 thread/loaded/list 查询枚举最多 64 项，在完整集合内唯一匹配后再用 thread/read（includeTurns=false）核对。忽略正文预览，拒绝不完整的枚举。仅允许活动或空闲且能直接接收输入的 Codex 终端主对话。同一终端实例内 /resume 切换时先撤销旧路由，已转发渠道共享查询结果并分别复核后恢复。没有标识时提供手选，其他本地目录只列标题匹配或未命名的对话。标题可能滞留，不能依据名称或最近活动自动改绑。保留终端启动目录校验实例，以所选对话的实际目录解析相对路径。thread/read 验证指定 ID 与工作目录，空闲时才 turn/start。只在等待该请求时查询回合状态。电脑紧接着追问时，最多向前核对一轮，不扫描历史。发起私聊的补充消息使用 turn/steer，指定 expectedTurnId 和新的 clientUserMessageId。等待审批时不追加。摘要可能省略补充输入，按回合用 thread/items/list 最多核对 32 页、每页 32 项。仅核对已完成回合的详情时，允许最多 48 MiB 的含内联图片数据的响应，其余请求仍限 2 MiB。全部用户输入标识按序吻合才返回 final_answer 和已完成图片。独立模式不可用。不会恢复线程、向 Shell 写入、修改授权或订阅其他会话。

Claude Code、Qoder CN、Qoder、Kimi Code、ZCode 与 TRAE 使用 src/app/gateway/agents/live.rs。首条要求已连接且空闲，原私聊可向工作中的远程任务补充消息，Kimi 提交补充用 Ctrl+S，其他 CLI 用回车。终端滚动到底部并启用括号粘贴，原生输入框为空。终端接收简短文字及临时附件路径，换行归为空格，拒绝命令前缀与控制序列。Claude Code 的灰色建议只在原生输入框单行、光标位于开头、首字弱化或反显且后续可见文字均为弱化样式时按空框处理，保留同文手写草稿。直接粘贴问题，核对完整草稿后单独提交。输入框重绘期间短暂等待，检测到本地输入即取消提交。草稿、启动和完成分别最多等待 3 秒、30 秒和 15 分钟。超时或归属不明时提示在电脑上查看，不重试任务。

除 Kimi 外，远程回合在提交前建立一次性内存请求。src/bridge/reply.rs 只对匹配本地会话、启动代次、调用和 Agent 会话的事件开启附加交换。管理器在已认证的本地连接上出示独立的 AI_TERMINAL_REPLY_KEY。UserPromptSubmit 时助手只比较完整 prompt 的 SHA-256 指纹并回复是否一致。匹配后仅从同一回合的 Stop 读取 last_assistant_message 或 response_text。两事件的 turn_id 必须一致，包括双方均缺省的情况。没有回合 ID 时核对完整问题、提交前后的输入序号和连续的事件顺序。同一私聊的补充按提交顺序登记指纹，核对成功后跟踪对应的提交事件和回合。未知提问、失败或中断取消待收回复。接收 Stop 正文期间保留已验证的提交事件 ID，传输失败则取消本次回复。界面仅使用已通过状态校验的提交和结束事件对应的结果。无待处理请求时不索取正文，不读取私有历史库。

Kimi 使用原生 Working 和 Done。src/app/gateway/agents/kimi.rs 在提交前记录上次已结束回合的内存指纹，完成后核对问题回显、最终答复和结束行。遇到旧画面、其他输入、斜体思考预览或不完整布局时不转发。

## 飞书和私聊附件

飞书自建应用可通过 /callback/ws/endpoint 获取长连接地址，使用二进制 WebSocket 帧和 Protobuf 处理心跳、分片、事件与应答。校验应用 ID、私聊类型和发送者。使用应用凭据获取临时令牌，通过飞书开放接口传输附件。以经过校验的发送者 open_id 调用 [发送消息](https://open.feishu.cn/document/server-docs/im-v1/message/create)，文字、图片和文件都不引用原消息。原消息 ID 用于去重、下载附件和添加 OK 表情。群聊事件即使包含 @ 也不进入终端。

飞书接收 im.message.receive_v1 事件。飞书、钉钉和企业微信均由平台管理机器人可用范围。通过机器人认证后即可接收平台送达的新私聊。按消息 ID 去重，按原消息和资源键下载附件。会话上下文在各发送者间共享。Codex 确认回合或受管终端确认提交后，渠道通过有界发送队列按顺序发送回执和最终答复。补充成功提交后也发送回执。飞书和钉钉优先在原消息添加 OK，明确拒绝后回退为单独的 👌。微信和企业微信单独发送一条 👌。[微信 iLink 发送接口](https://github.com/Tencent/openclaw-weixin/blob/main/docs/protocol_zh_CN.md) 用 context_token 关联会话，公开协议未列出在原消息上添加表情的操作。网络结果不明时不重试，回执失败不影响最终答复。

微信 iLink 通过 HTTPS CDN 传输，禁止重定向，下载不附带机器人凭据。Windows CNG 负责协议要求的加解密与上传校验。每条一件，微信可带文字。优先采用微信语音转写。入站图片解码最多 2400 万像素，长边缩至 2048。Codex 用 localImage，其余用临时路径。其他文件、录音和视频经随机临时路径提交。首条与补充消息均原样提交。仅正文进入自动回复，Markdown、旧附件标记和 Codex 生成事件都不授权读取文件。路由在确认提交后公开本轮 FileTurn。ai-terminal-cli im send-file 显式指定一件文件，本轮回传复用原请求的私聊回调。delivery.rs 在有界输出队列上读取文件，读取前和传输前复核路由与本轮标识。相对路径按当前对话目录解析，其他本机盘符路径从卷根逐级检查。拒绝网络路径、父级跳转及重解析点。保留原文件名和字节，飞书零字节文件报告 empty_file。网关不设单件字节、单轮总量和件数配额。飞书和钉钉使用流式 multipart，微信分块计算校验值并流式加密上传，企业微信按协议分片。渠道拒收时回报错误，不自动拆成多份文件。

飞书连接由网关维护心跳，遇到临时网络故障会自动重连。凭据或权限错误需人工处理。

## 钉钉与企业微信

[钉钉 Stream](https://github.com/open-dingtalk/dingtalk-stream-sdk-python) 订阅 /v1.0/im/bot/messages/get，私聊使用员工 ID 与会话 ID，OpenAPI 回传给原员工。[企业微信智能机器人](https://github.com/WecomTeam/aibot-node-sdk) 使用 API 长连接，校验机器人 ID 与用户，按请求 ID 匹配回执，用主动消息回传到该私聊。Windows MessageWebSocket 线程独立回应钉钉 SYSTEM ping，每 25 秒向企业微信发送 ping 并核对回执。连接异常时钉钉重新申请票据，企业微信重新订阅。企业微信 disconnected_event 表示其他客户端已接管，不自动争抢。认证拒绝不重试。每次重连在新线程中获取套接字、URI 和写入器所需的 WinRT 对象，避免复用上次线程退出后失效的工厂。附件由 Worker.exchange 在有效路由下取回。企业微信文件按协议使用系统 CNG 解密，发送时以 512 KiB 分片上传。两者均不启动本地回调服务器，不开放群聊。
