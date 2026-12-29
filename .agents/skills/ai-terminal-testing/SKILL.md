---
name: ai-terminal-testing
description: 验证 ai-terminal 的离线 Rust 回归、治理脚本、Windows 原生 smoke、DPI 和受控 Agent 联调，区分付费模型请求。
---

文件粘贴原生核查（Windows）：`cargo build --offline --locked --release --bins --example file_paste_probe` 后运行 `target/release/examples/file_paste_probe.exe output/<unique-file-paste>`。自身标准 CF_HDROP 内存经正式解析及输入编码写入真实无 profile PowerShell ReadLine 样例；覆盖多文件、空格、中文／emoji 和 UNC 路径。先截图未提交输入，再仅向该样例发回车核对 UTF-8 字节；检查 result.json、PNG、退出码及自身 PTY 回收。不改系统剪贴板、不读用户文件、不启动 Agent／模型；不将此证据冒充各 CLI 附件识别验收。统一 Windows／POSIX 动作不变。

# 测试与验收

简体中文 | [English](SKILL.en.md)

## 交互布局回归

- 用正式控件和主题在同一个 egui 上下文中预热并记录基准。依次移入每个控件、停留一帧、按下、松开、移出，再反向切换。覆盖中英文、100% 和至少一档非整数缩放，允许换行的布局加测临界宽度。
- 固定内容和可用宽度，逐帧比较点击区域、图标、文字和相邻控件的矩形。验证悬停有反馈、按下不误切换、松开只触发目标。动态计数覆盖位数变化。切换内容导致弹窗重新居中时，按容器相对坐标核对，另测同一选项内悬停时的绝对位置。
- 现有用例包括 `tab_button_keeps_hit_targets_in_place_across_states`、`channel_labels_stay_put_on_hover_press_and_selection`、`git_view_tabs_stay_put_during_hover_click_and_refresh` 和 `hovering_filters_keeps_every_label_in_place`。执行 `scripts/windows/project.ps1 ci` 并用原生连续截图复核。

## CLI 和 Skill 验收

在隔离数据上用桌面和 ai-terminal-cli 执行同一操作并对比实际结果，覆盖无效参数、过期目标、旧管理器和敏感信息脱敏。检查能力项、--help、公开 Skill 中英文示例和预览覆盖清单。只打开弹窗不能算通过。

## Rust 行覆盖率

Windows 按[脚本说明](../../../scripts/README.md#rust-行覆盖率)安装 LLVM 工具和 cargo-llvm-cov，执行 `.\scripts\windows\project.ps1 coverage`。核对 `output/coverage/summary.md` 的覆盖行数、总行数和文件范围。测试失败或没有可测行时应返回失败，不能填入估算值。线上徽章只在当前 main 推送通过两项检查后更新。

## 其他验收项目

侧栏悬停表情：`cargo test --offline --locked --test ui_text --test sidebar_interaction` 核对原始多行内容、完整字素簇、原生彩色纹理及窄宽度换行。构建／运行 sidebar_tooltip_probe 的命令见 scripts/README.md；目视检查展开／收起侧栏在 100%／114%／200% 的六张侧栏及两张顶部提示原生 PNG 及正常退出。名称、长路径、组名和状态均为固定样例；不创建 PTY、不启动 Agent／模型、不读用户配置或注入系统输入。合成悬停不能代替真实 Agent 任务验收。

终端链接回归 `cargo test --offline --locked -p egui_term --lib opening_link_releases_grid` 使用有十秒截止时间的独立测试进程、无 profile PowerShell 和固定 example.invalid 文本；检查无悬停时不启动、已识别目标准确、启动器回调期间两把 FairMutex 锁均已释放、后续滚动／同步可用。注入启动器，不打开浏览器、不发送模型请求；旧重复加锁路径必须超时失败，原生 smoke 与截图另行核对。

```powershell
.\scripts\windows\project.ps1 ci
.\scripts\windows\project.ps1 release
.\scripts\windows\project.ps1 smoke -Release
.\scripts\windows\project.ps1 measure-idle -Release
```

使用 `.\scripts\windows\project.ps1 preview` 打开可交互验收项目。指南与覆盖清单联系实际样例、离线回归、原生探针和实机步骤。检查新增套件是否已登记，并在功能改动时更新 `tests/fixtures/preview/`。Windows 下重复运行 `project.ps1 preview` 默认复用 `output/preview-current/`。构建未变时聚焦原窗口，构建变化时在原窗口提示「重启更新」。取消保留原进程。确认会结束预览终端，保留工作区和机器人配置，并通过一次性进程管道交接微信登录。新版尝试重连已在线的渠道，请重新选择转发会话。微信登录过期或手动退出后需要重新扫码。

POSIX 配对入口见 scripts/README.md，macOS/Linux 只验证支持的静态治理／ZIP 校验。
测试保留现有模块内和 tests/ 布局。

`test` 和 `ci` 先构建普通 Windows 二进制，确保干净目录中的真实 PTY 回归能找到 `ai-terminal-hook.exe`。常规 test 包括 Rust workspace 与 Python 包校验测试，不调用模型 API。
Codex 配置测试在 CLI 未安装时可能跳过；Windows 的实际安装／真回合必须另行记录。
smoke 使用六个真实 PowerShell PTY 和合成生命周期（覆盖六个 Agent 头像），隔离 output/ 唯一目录，验证 JSON、PNG、退出和自身 PTY 回收。
Git Bash 原生回归使用临时 HOME 和合成启动文件，禁止执行开发者真实启动配置；覆盖登录文件优先级、PS1、别名、补全、标量／数组 PROMPT_COMMAND、目录跟踪和 Agent 入口。发现与回退测试覆盖便携路径、其他 Bash 的拒绝、缺少 Git／PowerShell 以及点击回退后的真实类型和数据保留。Git 未安装时原生 Bash 核查明确记录未运行，不宣称跨设备完全验证。
嵌套 Shell 核查使用真实 CMD→PowerShell→CMD 和本地 Agent 样例，验证父调用、根控制台归属、逐层退出与原 PTY 保留；PowerShell 测试带 -NoProfile，Git Bash 使用临时 HOME。头像归约测试另覆盖脱离控制台、过期父调用和 Agent 优先级；不得将合成事件当作真实模型回合。
异常时只停止本次创建的进程。性能记录应区分 manager 与 Agent 子进程、debug/release、GPU、测量窗口和当前版本。

未提交文字的 TUI 探针仅在已信任目录运行，不自动通过信任／授权；CLI 仍可能执行自有启动行为。
真实模型回合会沿用用户接入并计费，必须明确用户授权并传 `verify-claude -AllowModelRequest`；
预算上限 0.15 美元，禁用工具，不作为默认 CI。当前治理验收不自动运行它。
维护 tests/、scripts/、脚本目录、相关架构与验收记录；失败或未验证项如实保留，不把不同类型证据混称完整兼容。

原生截图／空闲测量应在优化构建结束后执行，避免重型编译干扰启动与 PTY 时间限制。
terminal_probe 与 workspace_probe 必须等待 CLI／样例内容就绪；没有实际内容的空白截图不能通过。

文字改动覆盖彩色 emoji、修饰／连接序列、光标绘制与多档缩放后的终端边界。原生探针必须检查进程退出码，截图完成不等于退出正常；TextRendererSession 在 on_exit 显式释放。

scroll_probe 使用独立 raw-console 本地消息样例验收应用内部滚轮，等待实际翻页内容后截图。覆盖正常／SGR 鼠标、MOUSE_MOTION、Shift 本地历史和 Ctrl 缩放；仍不发送历史方向键。真实 Claude 启动记录 SessionStart 与终端模式，不把启动核查当作模型任务完成验证。

鼠标拖选改动用 terminal_interaction 的真实 ConPTY 测试覆盖普通／SGR、1002／1003、普通单击、Shift 选择、选区复制和无选区中断。scroll_probe 另截图验证左键拖选的实际高亮，不改写系统剪贴板；不要用测试中启用的选择偏好代替正式 App 对已识别 Codex／Claude 的接入核查。


图片／窗口粘贴改动另跑 `cargo test --offline --locked -p egui-winit --lib paste_tests`。该补丁不作为独立 workspace 成员，常规 test 动作必须显式包含此测试。terminal_probe 的 codex-image／claude-image 模式仅在明确的图片粘贴核查中读取现有剪贴板，不改写剪贴板、不发送 Enter；应等待 CLI 完整就绪后检查附件标记及截图。lifecycle_probe 的 offline 模式仅向本机临时 Responses 假服务提交固定样例，明确记录假模型回合与真实 hook 事件，不调用真实推理服务，不接受 hook 信任。


0.4.0 设置／浮窗核查另跑 examples/island_probe.rs 的原生多窗口探针（参数为独立 output 目录）。覆盖中英文截图、主窗口最小化、浮窗可见／置顶、点击恢复及关闭／重开，数据为合成任务状态，不启动 Agent 或模型。tests/settings_floating.rs 覆盖旧设置兼容、偏好保存、实际控件选择、横向滚动后的点击；App 测试保留实际 PTY PID 核查。探针只读取自身窗口属性，不向系统注入输入，不触碰用户窗口。

Windows 10／11 分别运行 composer_probe、titlebar_probe 和 discovery_probe，命令见 scripts/README.md。composer_probe 检查恢复到 151.13608% 后的输入区及 125%／150%／151.13608% 切换、末行与视口边界；titlebar_probe 只捕获自身窗口，检查初始及主题通知后的标题栏背景和按钮；discovery_probe 仅查询 --version，不把它当作模型回合。可用 AI_TERMINAL_MOUSE_TRACE 为独立 mouse_console 样例记录模式和最多 256 字节的合成输入，不用于用户 CLI 或真实会话。升级控制台组件后同时核查实际关闭和自身 PTY 回收。
浮窗跨屏核查：构建并运行 examples/island_move_probe.rs（命令见 scripts/README.md），至少两块真实显示器；只移动探针自己的原生窗口，检查 71%、142%、200% 等缩放下的客户区尺寸与头像截图，不注入用户输入、不启动 Agent。缺少第二屏明确失败。
收起侧栏修复必须覆盖刚好溢出的边界：运行 sidebar_interaction 的多帧／空闲重绘回归，以及 workspace_probe 的 threshold 模式（scripts/README.md）。many 模式的长列表截图无法证明临界点不发生滚动条与行高的反馈循环。

浮窗的程序化移动与真实鼠标拖动必须分别记录。island_move_probe 单独测试原生进入／退出移动通知、程序化跨屏、移动后多帧位置保持及异常客户区尺寸恢复；不得将其标成已模拟 Windows 鼠标模态拖动。工具通道不可用时明确保留真实拖动的验收边界，不因探针通过就声明用户现象全部解决。

preview.4 的 island_move_probe 会保持原生移动状态跨越实际 DPI 边界，同时检查主窗口与浮窗，记录建议／实际矩形的差值、DPI 递归深度、拖动期间不额外修正尺寸、松手后恢复及重复跨屏尺寸稳定。该测试仍不注入系统鼠标，不等同于真实鼠标模态拖动；旧 preview.3 仅在跨屏前分别发送进入／退出通知的证据不能代替它。

远程会话回归验证同私聊连续输入、跨渠道和不同发送者忙碌拒绝且不重放、提交后逐条回执及失败回退、仅原私聊回传、电脑接管、改绑和附件范围。隔离终端在收到补充前不能结束首轮。另用隔离 Codex 配合本地模拟模型核对 turn/steer 和回合归属。先验证无 CLI 调用时普通文件名、Markdown、生成事件均不上传。另验 im current 查询本轮、im send-file 原件投递、im delivery 只读确认、过期拒绝、零字节不打包、飞书无引用和 im attachment 仅兼容生成链接。模拟传输和真实账号验收分开记录。

公开 README 截图用 Release 的 readme_capture 与 island_probe 分开生成；命令见 scripts/README.md。readme_capture 的参数为 `<output> [zh|en] [history|diff|files|markdown|image|remote|tabs]`。remote 核对微信和飞书共用会话的图标及手机、电脑两轮示例，tabs 核对主会话、文件和 PowerShell 测试标签；历史模式仅用自身 egui 合成点击展开固定样例提交；复用正式侧栏／顶部摘要／Git 面板／终端／浮窗组件，只用固定合成文本、示例目录及模拟 Git／任务状态，不查询用户仓库、不读取用户 profile、不启动 Agent 或模型。核对正常退出、自身 PTY 回收、原生 PNG 和隐私后原样复制，更新 assets/readme/SOURCE.json；不能用公开展示样例代替真实 Git 或 Agent 验收。

原生 Codex 状态／agents 验收使用 agents_status_probe，命令见 scripts/README.md。codex 模式只发送左箭头和 Esc，核对真实入口、总览、返回及原生 idle 通知；不发送提示词、不接受 hook／项目信任、不停止共享后台。badges 模式只用合成文本截图核对 100%／146%／200% 下相邻模式图标。队列、旧代次、隐藏 ConPTY、未读及旧 hook 覆盖另由离线回归验证；启动／导航截图不能冒充真实模型回合。

会话拖动与失败未读核查使用 `sidebar_drag_probe`（命令见 scripts/README.md）。只用合成元数据和自身 egui 输入，截图展开／收起的未读、已读、拖动及松手状态，不启动 PTY、Agent 或模型，不注入系统输入。`sidebar_interaction` 覆盖非中心抓取点、固定行槽让位、多档缩放、向上／向下排序、Esc／列表外取消、边缘滚动及取消后空闲；`settings_floating` 同时验证失败红点与完成绿点在查看后清除。App 的启动／退出失败回归与真实模型任务分别记录。

Qoder CN：运行 tests/qoder_cn.rs 的发现、配置、恢复和真实 helper 的合成元数据回归；shell_sessions 使用伪 CLI 验证 PowerShell／CMD／Git Bash 的两个入口和显式设置保留。qoder_cn_probe 的 fixture 模式只画合成状态；默认模式只启动已安装 CLI，不发送提示、不确认信任或授权。截图完成与 hook_connected 分开记录，不把登录／信任页面当成已连接，也不冒称真实模型任务通过。

Codex 直接启动回归使用 App 的真实 Shell／ConPTY 和绝对路径伪 codex.cmd，保留 --remote／-C／resume 参数，核对未识别阶段、原生状态、隐藏后台归约、clear 临时交接、返回提示符与重复调用。`shell_switch_probe` 可追加 `codex-direct` 做实际绝对路径／--remote unix:// 启动截图，仅在已信任目录使用，不发送模型提示、不确认信任、不关闭共享后台；截图需人工核对，不等于真实模型回合。

真实启动用 shell_switch_probe 的 kimi／zcode／traecli／agy 模式，命令见 scripts/README.md；仅向自建窗口输入启动命令，聚焦终端空白区后发送 Esc／Ctrl+C，核查身份和返回 Shell，不输入提示、不接受信任。记录 ZCode 官方或社区发行来源；本机 zcode-app-cli 不等于官方独立 CLI。README 七枚深色底衬头像用 agent_icons_capture 复用正式组件原生生成，不启动 PTY 或 Agent；人工核对后原样复制并记录来源。

0.4.8 预览：Kimi 的真实目录信任页应收到原生 permission 状态，探针只取消，不接受信任。ZCode 的会话级设置快照与 TRAE 的会话参数通过合成 helper／ConPTY 测试核查；启动 TUI 不代表 hook 已获信任或模型回合已通过。ZCode 自定义配置保留、子事件过滤及 camelCase turnId 别名另有回归；缺失的授权／失败／中断事件不得补猜测。readme_capture 的可选 `en` 参数切换控件、名称和终端文本，并等待固定样例末行；公开使用中英文两套主图，逐张人工检查，不采用不完整截图。

原生浮窗提示核查（Windows）：`cargo build --offline --locked --release --example island_hint_probe` 后运行 `target/release/examples/island_hint_probe.exe output/<unique-hint-probe>`。探针只向自己的 egui 窗口输入合成悬停，在 100%／142%／200% 缩放检查完整中英文提示超出胶囊、长名称换行、归属窗口、无激活、鼠标穿透和离开隐藏；生成原生提示 PNG、hook 进行中状态截图与 JSON，不启动 Agent／模型、不操作用户窗口。位置纯函数另覆盖负坐标显示器与工作区边缘。截图需人工检查，合成 hook 状态不等于真实模型请求。

0.4.9：qoder_cn_probe fixture 扩展为 11 张状态图，覆盖自动审批、真实问题、手动等待、工具失败后恢复与迟到通知。island_hint_probe 使用实际 egui 提示视口截图，检查爱心／ZWJ 彩色 emoji、窗口归属、无激活、穿透及离开隐藏。`cargo build --offline --locked --release --example typography_probe` 后运行 `target/release/examples/typography_probe.exe output/<unique-typography-probe>`，用真实 PowerShell ConPTY 固定样例检查 100%／103%／110%／150%／200% 下的中英文、彩色 emoji 与灰色输入区黑色宽字符光标；不启动 Agent／模型或读取用户 profile。terminal_interaction 分别验证普通与私有光标查询，以及中文宽字符的背景／光标／反色字形顺序。原生图片逐张验收，不能仅以回归计数证明观感。

Qoder 未提交输入验收：在已确认信任的目录运行 `target/release/examples/qoder_cn_probe.exe output/<unique-qoder-input> input`，仅输入固定标记、切换 100%／103%／110% 并按一次 Ctrl+C 后重新输入，不发送 Enter 或接受信任；记录四张原生截图、可见标记和真实事件名称。

字体对比：`typography_probe output/<unique-font-check> compare` 打开交互窗口，分别切换三种英文／中文字体及缩放；不保存选择、不改用户工作区。自动截图用第二参数 `hack`／`consolas`／`cascadia`，第三参数可选 `yahei`／`dengxian`（默认微软雅黑 UI），自动捕获六档比例。候选系统字体须已安装；缺少时不能把回退字形冒充该字体。正式 App 仍使用 appearance.rs 默认字体和 0.4.8 原生参数。

preview.3 的 typography_probe 默认使用正式内嵌 Cascadia Mono，而非本机同名字体；hack 模式明确使用原 Hack 字节，Consolas 仍为系统对比。验证常规／粗体／斜体／粗斜体、中文、emoji、100%／103%／110%／150%／200% 和真实 Qoder 未提交输入；不把用户对系统字体样例的选择冒充当前嵌入版本已经目视验收。

Qoder input 探针必须等待已知空输入框占位文本和稳定的未提交标记；仅收到 SessionStart 不足以输入，鉴权／信任页不得继续。此正文匹配仅用于测试就绪，不参与生产状态归约。未完成四帧或被鉴权阻挡时 result.ok=false，不自动登录或授权。

尺寸回归覆盖 terminal_interaction 的测量／未知视口，以及 App 的副窗口隔离（真实 ConPTY）。`qoder_cn_probe ... trace <isolated-directory>` 仅启动一次 CLI、103% 下四次程序化尺寸与最多 128 项布局记录；不发送提示或确认信任。鉴权／信任页截图不能证明真实模型回合通过，防御性布局回归也不能冒充用户重复页面现象已完整复现。

Windows 闪烁核查：构建并运行 render_update_probe（完整命令见 scripts/README.md），用两个无 profile 的本地 PowerShell 固定样例比较表格像素与可见网格哈希；另一块区域变换字号，浮窗和悬停提示由 island_hint_probe 单独核查。覆盖 100%／103%／110%／200% 和较长的 103% 运行，记录探针进程内存、退出码与自身 PTY 回收。result.ok 或进程退出失败均不得通过；受控像素复现与用户真实 Agent 验收分别记录，不调用模型。


0.4.10 默认 JetBrains Mono；新工作区、缺少／未知字体 ID 的设置使用默认，已有选择保持不变。typography_probe 未指定字体时使用正式默认。字体回归通过正式设置下拉选择 Hack，验证原 ConPTY PID、会话身份、保存和重载；typography_probe 新增 courier_new／jetbrains_mono，并用第四参数 settings-zh／settings-en 截图正式设置控件（第三参数 default）。五款字体分别检查 100%／103%／110%／150%／200%，缺失字体不能当作通过。安装验收只运行 -Acceptance 包，以相同 -AcceptanceId 配对旧／新版本；`project.ps1 installer-smoke -Path <new.json> -Previous <old.json>` 使用唯一 output 路径、HKCU 测试键和快捷方式，验证安装、占用拒绝、升级、包内就绪后六 PTY 截图、卸载及用户文件保留。不得对普通安装执行自动卸载。

启动器递归回归位于 tests/shell_sessions.rs：有界假 qodercn 分发到公开 qoderclicn，核对参数、真实退出码和单次开始／退出通知；旧逻辑最多重入一次后失败，不能用无界递归制造进程风暴。PATH 纯函数另覆盖大小写、斜杠、中文／空格和相似前缀目录。真实版本核查仅调用 --version，在隔离进程树中限时退出，不发送 Ctrl+C 或模型提示，不操作用户会话。

会话配色原生核查：`cargo build --offline --locked --release --example session_color_probe`，随后运行 `target/release/examples/session_color_probe.exe output/<unique-session-colors>`。使用正式侧栏和色盘，在 100%／103%／200% 截取选中、悬停、无颜色和收起状态，不启动 PTY／Agent、不注入系统输入。sidebar_interaction 验证全部色块与清除不切换会话、单排菜单以及悬停／选中底色一致且无独立描边；旧颜色 ID 往返另由 model 回归覆盖。

Git 面板核查：`cargo build --offline --locked --release --example git_probe` 后运行 `target/release/examples/git_probe.exe output/<unique-git-probe>`。探针创建自身独立样例仓库并使用正式 Git 后台、摘要、面板和真实 PowerShell ConPTY，截取 100%／103%／114%／200% 中英文更改、历史和收起状态，核对单行标题栏、Codicons 图标及 JetBrains Mono／Hack 字体继承，检查同一 PTY PID；不操作用户仓库、不调用 Agent／模型。git_repository 覆盖真实本地 Git 的净变化、二进制／大文件、新仓库／游离 HEAD、分支历史、分页、目录通知、忽略文件及输出限额；git_panel 核查正式控件，App 回归检查面板开合后终端身份和偏好保存。

Git 历史详情：git_probe 扩展为 12 张图，向自身 egui 注入合成点击以展开真实隔离提交的文件，并捕获中英文悬停卡片；不注入系统输入、不改剪贴板。git_panel 检查完整 ID 的 CopyText 输出、指针移入提示卡片、复制不触发展开、长摘要单行缩略及展开／收起。git_repository 覆盖根／空／合并提交、二进制、中文与重命名、正文、外部程序禁用、重复读取复用及旧目录结果取消；原生截图与自身 PTY 回收另行核对。

preview.2：git_panel 比较更改与展开文件的分类字形，并在 100%／114%／200% 核对图标左缘与提交说明一致、读取状态不移动列表。git_repository 检查重复提示符／焦点式请求复用快照、手动刷新仍有效、监控失效补查限频，以及 Git 日志／锁文件不触发完整重读但真实文件和分支变化仍更新。git_probe 的真实提交样例包含多种文件类型，仍生成 12 张原生 PNG。

0.7.0 预览：history_probe 命令见 scripts/README.md，真实无 profile PowerShell 固定输出、自身 egui 拖动生成 100%／103%／200% 顶部／中间／底部九张图。terminal_interaction 验证 SGR all-motion 下轨道／拖动／区域外松手不发送输入，以及 5000 行上限、viewport-only 快照及历史出现前后列数稳定。git_probe 增至 16 图，点击隔离提交文件并查看差异；git_repository 检查提交字节、字面路径、行号、根／合并、二进制、驱动禁用、限额、复用与取消；git_panel 验证只读、虚拟化、标准红绿背景／标记及代码文字保持正常颜色。file_view 回归核对中间改动前后的首／末行、连续行号及仅权限变化的完整正文。单独核对实际 PNG、正常退出及自身 PTY 回收，不冒充真实 Agent 验收。

preview.3：syntax 单测验证 JSON 键／值／数字／布尔、Markdown 标题、内联／围栏代码、未知类型回退、Tab 停靠及删除注释不污染新版本。git_panel 核对缩进线、语法色与红绿背景独立、正文无 @@／file mode；git_probe 增至 20 图，追加中英文 JSON／Markdown 在 100%／200% 的原生截图。检查实际图像及同一 PTY 正常回收；语法截图不作为 Agent 模型回合验收。

preview.4：file_view 编码回归使用真实隔离 Git 检查 UTF-8 BOM、中文／重音／emoji、已有乱码原样保留及无效字节明确失败；opened_file 回归核对持续指示、悬停不迁移、切换／关闭和相同路径不同提交隔离。git_probe 的 JSON 样例带 UTF-8 BOM 与正常中文，继续生成 20 张图，人工核对中文与持续选中标记；实际用户历史只读核查仅记录字节摘要，不复制正文或修改关联仓库。

preview.5：ui_text 回归检查语法段切开 ZWJ／肤色／变体时的完整槽位、源字节不变、文字配色和显式文本变体；git_panel 检查增删行都产生原生彩色覆盖层。git_probe 增至 22 张图，Markdown 表格包含火焰、禁止标志、组合 emoji 与文本变体，覆盖 100%／103%／114%／200% 和 JetBrains Mono／Hack；必须目视检查原生颜色与基线，并回收自身 PTY。

preview.6：git_repository 以真实隔离 Git 验证暂存＋未暂存的净差异、索引／文件字节不变、未跟踪／无 HEAD／删除后重建、字面中文路径、二进制、无效编码、限额、过滤器禁用、复用与刷新／取消。git_panel 覆盖“未跟踪”标签、点击 WorkingTree 来源、持续选中和只读。git_probe 增至 26 图，追加中英文工作区新增／修改／二进制及 100%／103%／114%／200% 截图；仅操作自己的仓库和 PTY，不运行模型。

0.7.0 README 原生捕获新增 readme_capture 的第三参数 diff：使用固定 TSX 旧／新增行和正式只读文件组件，正文由现有语法准备生成，不查询用户仓库；英文模式所有展示文字使用英文。普通终端样例先写入固定历史，核对右侧滚动条。检查中英文主图、历史、文件差异和浮窗八张 PNG 后原样复制并更新 SOURCE.json；展示内容不能替代真实 Git、滚动交互或模型验收。

0.8.0 独立缩放：settings_floating 验证旧比例一次迁移、保存重载、不同主窗口／浮窗比例下的原生尺寸请求和实际控件命中；App 回归检查浮窗输入不改变主窗口比例、ConPTY PID 或网格。floating_scale_probe 用正式浮窗和提示，在六组主窗口／浮窗比例下生成 18 张原生图，并核对独立尺寸、提示大小及缩放后头像点击。island_hint_probe 和 island_move_probe 的旧缩放场景须显式同时设置浮窗比例，不以全局缩放耦合冒充独立设置。git_panel 检查 U 的实际悬停说明、简化面板首行及非仓库顶部隐藏。

0.8.0-preview.2：git::syntax 检查常见语言／特殊文件名、真正 TS/TSX、PowerShell 参数／环境变量／命令／引号／Here-String／多行注释、旧新状态、未知类型及取消。shell_icons 检查三种标准字形与缩放。git_syntax_probe 用正式只读差异组件在 100%／150% 下生成 16 类固定样例的 32 张原生图；不读用户仓库、不执行脚本或模型。许可回归拒绝版本漂移、篡改和 ZIP 缺失许可。目视检查截图，计数不能代替验收。

0.8.0-preview.3：settings_floating 验证头像纹理及标准字形使用最终物理像素，覆盖不同主／浮窗比例与实际点击；检查语言／字体／浮窗滑块即时生效、无完成按钮、宽窄中英列对齐及全局样式不变。floating_scale_probe 的 18 图改含三种 Shell 与三种 Agent，并在根窗口独立绘制同尺寸 Shell 参考图；核对像素差异、尺寸、定位与点击。settings_probe 生成 10 图，覆盖中英、宽窄、150%、浮窗禁用、重命名与两种确认框，不管理真实进程或调用模型。

构建文件探针后，运行 `target/release/examples/project_files_probe.exe output/<unique-html> html`。检查第 31 至 34 张截图，依次核对停止后的静态页面、133% 英文文件菜单、源码、外部打开提示。换用新目录和 `interactive` 参数检查第 35 张的源码提示。两项提示均应显示在按钮上方。父窗口截图不含原生子窗口，探针单独断言 WebView2 同时可见。用 `cargo test --locked --offline --lib webview -- --ignored --test-threads=1` 验证导航、本地资源与默认跨源加载的回环服务。

Windows PDF 与密集 JSON 核查。构建下方文件探针后，运行 `target/release/examples/project_files_probe.exe output/<unique-pdf> pdf`。检查第 28 至 30 张截图中的 PDF 首页、133% 缩放下的横版第二页，以及密集字符串和闭合括号的配色。

在 Windows 上运行 `target/release/examples/project_files_probe.exe output/<unique-json> json`。检查第 36 张截图的格式化预览与折叠箭头、第 37 张截图在 125% 缩放时的源码换行与单一行号。可在末尾追加本地单行 JSON 样例路径，探针会将副本放进隔离项目。

0.9.0 项目文件核查：`cargo build --offline --locked --release --bins --example project_files_probe`，再运行 `target/release/examples/project_files_probe.exe output/<unique-project-files>`。12 张原生图覆盖文件树、中文／emoji、JSON、Rust、脚本、UTF-16、空／大／二进制／无效编码和返回终端；仅使用自建样例和无 profile PowerShell，Job Object 只回收自身 PTY，不执行查看的代码或请求模型。project_files 回归验证惰性、限额、刷新、取消、过期结果与 junction；project_ui 验证实际文件夹／文件／切换按钮及字体图标；App 回归验证文档下输入隔离、后台排空及原 PID／输入恢复。截图与真实用户验收分别记录。

0.9.0 公开截图新增 `readme_capture <output> [zh|en] files`，在自己的输出目录建立固定示例，复用正式文件／Git 共用面板和只读正文；顶部使用固定示例路径，不读取用户项目。逐张核查中英文项目文件、主界面、Git 历史、差异和浮窗十张 PNG、当前文件标记、文件夹图标、语法与 emoji，原样复制并更新摘要。

0.9.1-preview.3：运行 file_icons_probe（命令见 scripts/README.md）核对三字体／三比例的 Seti 原生矩阵，另用 readme_capture files／history 核查文件树、Git 行和标题。离线回归覆盖语言区分、文件名优先、大小写、未知／二进制回退、全部声明字形存在及许可证随包。合成名字不代表真实项目／模型验收。

0.9.1-preview.4 复用 file_icons_probe 的三字体／三比例矩阵和 readme_capture 的正式视图截图。补 SVG 可渲染／非空、尺寸缓存上限／颜色隔离、文件标题相邻左对齐、顶部状态顺序及许可／来源防篡改回归。原生截图与模型调用分开，探针不启动模型。

0.10.0 预览：settings_floating 检查透明度旧字段默认、边界／非有限值、保存恢复、设置未关闭时生效、复用既有 deferred 回调更新底板 alpha、头像不透明和点击区域不变。floating_opacity_probe 命令见 scripts/README.md：固定 100%／50%／20% 不透明度及中英文设置，生成 8 张真实 PNG；检查透明通道、同一原生 HWND／几何和透明时的合成头像点击，不注入系统输入或调用模型。project_ui／git_panel 验证右边缘操作布局，缩放后先等待布局稳定再读取上一帧响应。

0.10.0-preview.2：floating_opacity_probe 在自身置顶白色底板内读取桌面合成像素，补充 4 张 desktop PNG，共 12 张；必须验证白色参照、0%／50%／80% 透明度的桌面 RGB 变化、头像桌面颜色保持、合成状态重建恢复和原有 HWND／几何／点击。只验证 framebuffer alpha 不足以通过。readme_capture 文件样例含灰色 .gitignore。启动可供用户试用的预览时，必须显式传 `--data-dir`，核对保存目录及版本，不能仅凭进程存活或未实现的环境变量声称隔离成功。

0.10.0-preview.3：project_files 使用真实隔离 Git 覆盖嵌套／例外／全局／info-exclude 和已跟踪文件，project_ui 验证灰色条目仍可展开、只读查看。floating_opacity_probe 在 136% 下捕获浅色及灰色底板和窗外 16 像素，检查客户区与 framebuffer 合成差异、窗外无描边／阴影、同一 HWND／几何和透明点击；继续产生 12 张 PNG。readme_capture files 的自建仓库加入忽略文件及文件夹。必须目视检查原生 PNG，不把合成输入当作真实鼠标拖动。

0.10.0-preview.5：settings_probe 增至 14 张原生图，补齐中英文关闭／退出和 133%／150% 退出确认；检查紧凑文字层级、按钮与宽窄布局。继续运行 dialogs、settings_floating 的真实控件交互回归，确认取消／退出选择、中文 emoji、即时保存与全局样式隔离。

会话分组核查：构建并运行 session_groups_probe（命令见 scripts/README.md），检查十二张原生图及 result.json，覆盖 100%／142%／200%、中英文、首成员折叠、数量徽标、跨窗口悬停、成员点击和移出关闭。session_groups 测试覆盖旧数据、原子保存、无效引用和唯一归属；floating 单测覆盖排序／首成员移除及一次关闭计时。App 实际 ConPTY 回归核对组员切换只清除自身未读，分组／解散不重启终端。合成输入不代表真实 Agent 模型回合验收。

分组子菜单回归：sidebar_interaction 在中英文及 75%／100%／133%／200% 下验证主菜单和分组子菜单的所有命令单行且不溢出，长组名保持一行省略。session_group_menu_probe 从正式侧栏右键打开分组菜单，在 100%／133%／200% 输出中英文六张 PNG（命令见 scripts/README.md）；必须目视检查。仅自身样例及合成输入，不操作用户终端。

工牌／边框核查：session_groups_probe 输出十二张 PNG，补充两组工牌、首位中性分隔、190 点窄侧栏、收起侧栏和边框开／关；result.json 检查同一 HWND／尺寸／位置，开关只改变边缘像素。sidebar_interaction 核查组名及黑白样式一致、无角色标记、改名和收起行为；settings_floating 核查旧设置默认开启、真实复选框和持久化；App 真实 ConPTY 测试确认开关不重启终端。floating_opacity_probe 明确关闭边框以隔离既有透明度／圆角像素测试，默认开启与开关另由上述探针核查。

0.11.0-preview.4：sidebar_interaction 检查工牌白底黑字、组名一致且无“主”／L 标记；中性首位分隔线由原生图核对。floating_opacity_probe 增至十五张图，覆盖不透明度 0.0（100% 背景透明）及头像点击，核对 alpha 为 0、桌面背景透出、头像仍不透明、同一 HWND 和无外沿阴影。范围／持久化与实时 0.0 更新由 settings_floating 验证。

0.11.0-preview.5：sidebar_interaction 核对完整工牌文字左右各 6 点留白；floating 的实际绘制回归覆盖三档比例的白底黑字组名首字角标。floating_group 的正式内容组件回归覆盖中英文、三档比例、组名 × N、普通／悬停／选中背景及成员点击。session_groups_probe 的未选中普通成员带粉色底色，PNG 内像素核对该背景确实存在；继续目视核对十二张图及无激活／点击／边框结果。

0.11.0 README 更新：readme_capture 使用固定三成员分组和正式侧栏工牌；session_groups_probe 追加 `en` 可用全英文成员与组名进行同样的十二图核查。公开组图选 case-0-members.png，与中英文主界面／历史／差异／文件／浮窗／设置共十四张 PNG 原样复制并更新 SOURCE.json。所有图片均为隔离样例，不读取用户分组或调用模型。

0.11.0 浮窗系统外框回归：floating_scale_probe 在六组比例下验证真实 HWND 的标题栏／菜单／边缘位均为空；向自有浮窗模拟后端恢复装饰样式及 WM_NCPAINT，确认过滤后仍无系统外框、主窗口样式不变。继续核对十八张原生截图、尺寸、头像像素与点击；floating_opacity_probe 验证原 alpha、合成恢复和边缘。只操作探针自己的窗口，不向用户窗口注入输入。

Git 规模原生核查（Windows）：`cargo build --offline --locked --release --bins --example git_count_probe` 后运行 `target/release/examples/git_count_probe.exe output/<unique-git-counts>`。四张正式组件图覆盖累计 15 MB 未跟踪文本、10,001 个新文件及独占锁前后；行数均不包含未跟踪正文，锁不触发遗漏。自身单个 PowerShell PTY 保持身份，不发模型请求或改用户项目。离线测试另覆盖已跟踪净差异、无 HEAD 的暂存区和列表虚拟化；原生示例仅支持 Windows。

0.12.0 README 图：readme_capture 的第四参数支持 files／history／diff／markdown／image，第二参数为独立 output 目录，第三参数为 zh／en。新增 Markdown 与图片模式只在自身目录创建固定双语文档及透明 PNG，使用正式只读组件，主界面仍显示固定示例路径；不读用户项目或调用模型。公开图保持原始 PNG 字节，并在 assets/readme/SOURCE.json 逐文件记录版本、语言、尺寸与摘要。

Qoder 国际版启动：构建 `cargo build --offline --locked --release --bins --example qoder_cn_probe`，运行 `target/release/examples/qoder_cn_probe.exe output/<unique-qoder> qoder <isolated-directory>`。只启动已安装的 qodercli，不发送提示、不登录或确认信任；核对共享头像，真实 hook 连接另行记录。tests/qoder.rs、App 状态归约及 PowerShell／CMD／Git Bash 伪 CLI 覆盖独立身份、恢复、只报告状态的 hook 及显式设置保留。

原生媒体核查：构建 `cargo build --offline --locked --release --example media_probe`；在唯一 output 目录用本地样例生成器（如已安装 ffmpeg）生成六秒 WAV 和四秒 H.264 MP4，分别命名 `音频 😀.wav` 和 `视频 #1.mp4`；运行 `target/release/examples/media_probe.exe output/<unique-media>`。复用正式播放器，静音核对初始暂停、播放推进、暂停、跳转、播放结束、释放及不支持内容；核对 result.json 和三张原生 PNG。仅生成样例，不读用户媒体、不联网、不启动 Agent 或请求模型。tests/media_playback.rs 另覆盖不读正文的大文件分派及本地路径转义。


管理 CLI：cargo test --offline --locked --test control 与 --bin ai-terminal app::control::tests 覆盖认证、本机限定、整批校验、保存失败、回执去重和实际 PTY 身份保留。先 build --bins，再运行 App 原生测试。cli_probe 的完整命令见 scripts/README.md，使用真实外部 CLI、正式 App、隔离数据及本地 Agent 替身，核对最小化后台管理、调用者身份、两张截图和自身进程回收；不能称为真实模型回合。skill-package／verify-skills 同时在 Windows/POSIX 入口可用，独立 ZIP 回读验证。

CLI 原生操作回归由 cli_probe 扩展覆盖：通过真实外部 CLI 核对最小化设置、浮窗 50% 透明度、原 PTY PID、文件分页／Markdown／图片、合成本地静音 WAV 播放／暂停／跳转、Git 查询与按块暂存、取消暂存、还原和过期版本拒绝、显式样例输入和停止／重启。新增原生命令必须走 App::logic，读取内容不写回执，不能在 ctx.input 内再次获取 Context 锁。

显式恢复回归另覆盖：管理器／Agent ID 区分、参数注入拒绝、运行会话保持原 PTY；cli_probe 的替身检查实际收到 resume 和准确对话 ID，不把替身认定为真实历史恢复。会话面板回归覆盖三会话分别为文件／Git／收起、元数据修改、保存重载、旧全局偏好迁移；原生探针截图验证切换后的实际布局。技能包测试覆盖内外版本不一致、内容篡改和旧包兼容。

cli_probe 的本地替身显式发送 working → blocked/question，核对正式 App 返回 waiting，并从 agent-fixture.png 检查黄色等待标记。它验证接收链路，不能证明真实 Codex 在异步问题尚不阻塞时也会发出该通知。

异步提问补充：cli_probe 先在后台替身发送 Working + OSC9 Question，验证 activity 仍为 working、question_unread 为 true 并截图 async-question-unread.png，再切换查看，验证标记清除且工作未停止，最后发送阻塞通知检查 Waiting。分组优先级回归覆盖需要处理 → 未读完成 → 运行，以及查看后的优先级恢复；普通铃声不参与识别。

多媒体布局回归：media_player::controls 的 UI 用例覆盖 180／320／560 点按钮命中、未就绪禁用与拖动进度松开提交；project_ui 用实际图片纹理检查不同视口／缩放下的水平、垂直居中。media_probe 对自身窗口注入原生 egui 输入，实际点击播放、暂停、静音、取消静音及结束后重播；暂停时检查音量恢复，播放测试保持静音。宽／窄音视频各生成截图，加上不支持文件共五张；仍不读取用户媒体、不发送系统输入或模型请求。

Markdown 原生核查：`cargo build --offline --locked --release --bins --example markdown_probe` 后运行 `target/release/examples/markdown_probe.exe output/<unique-markdown>`。只复制仓库内公开的双语 README 与 PNG 资产到隔离目录；前九张图覆盖页首居中、96 点标识、32 点表格图标、中英文、两列／五列表格、窄窗口与 133% 缩放，以及 CLI 文档中短／长代码块的统一宽度、块间距、右侧复制按钮和彩色 emoji。检查 result.json、正常退出及实际 PNG。project_media／project_ui 回归覆盖内嵌 HTML、路径边界、源码保持、标题锚点、图标尺寸及表格换行；不启动 PTY、Agent 或模型，不读取用户配置。 第 10 至 12 张使用同一份合成 Markdown 对照预览、源码和 133% 窄窗口，检查正文、引用、标题、链接、表格及行内／独立公式的显示。 第 13、14 张在 133% 窄窗下对照中英文 README 页首，检查逐行居中、左右留白一致和三枚带链接的徽章是否与 HTTPS 实际响应相符。第 15 张核对 GitHub Actions、另两枚 Shields 徽章及可点击的替代文字。离线时检查替代文字并注明未验证在线加载。

补充 settings-context.md 截图先准备完整 README 的所有资源，再聚焦“设置与浮窗”段落；断言 settings.png 成功加载。回归覆盖重复 HTML 图片的共享 URI、后续图片预算，以及中英文 README 的七个图标引用与末尾设置截图。

终端缩放背景核查（Windows）：terminal_resize_probe 使用正式字体、真实 ConPTY 和自己的无 profile PowerShell 样例；先输出一次整行背景和行内高亮，再仅调整窗口宽度与 97%／114%／125% 缩放，生成五张原生 PNG。逐图检查旧背景延伸到新网格最后一列、局部高亮保持局部；检查 result.json、正常退出和自身 PTY 回收。不读取用户会话，不启动 Agent／模型，缩放期间不发送刷新按键。terminal_interaction 回归另覆盖变宽／变窄、中文与组合 emoji、文本与光标／PID 保留、显式擦除后重画、备用屏幕，以及长行软重排与代码硬换行。

```powershell
cargo build --offline --locked --release --bins --example terminal_resize_probe
target/release/examples/terminal_resize_probe.exe output/<unique-terminal-resize>
```

Qoder 滚动／取消原生核查：qoder_cn_probe 的 scroll（CN）和 qoder-scroll（国际版）模式先生成 180 行固定长文本历史，再启动已安装的公开 CLI，填入未提交标记，核对 146% 缩放、滚轮上翻和滚回底部、Ctrl+C 后继续输入及光标应答泄漏，分别生成四张 PNG 与 result.json。必须使用已信任目录；不确认信任、不发送 Enter／模型提示，不修改用户配置或操作已有 CLI。CLI 自有启动行为与合成历史分别记录。protocol_reply_tests::cursor_replies_do_not_wait_for_the_state_event_forwarder 验证普通／私有查询不受普通事件线程阻塞。terminal_interaction 的大输出回归在可见和隐藏终端读到最终标记，保留 PID 并验证缩放后底部内容；旧就绪路径必须失败。

```powershell
cargo build --offline --locked --release --bins --example qoder_cn_probe
target/release/examples/qoder_cn_probe.exe output/<unique-cn-scroll> scroll <trusted-directory>
target/release/examples/qoder_cn_probe.exe output/<unique-qoder-scroll> qoder-scroll <trusted-directory>
```

大输出与底部原生核查：terminal_output_probe 使用自有无 profile PowerShell，一次输出 2048 条长行，超过单批解析预算并覆盖历史上限；仅一次触发输入，之后不发送按键。五张 PNG 验证 100%／146%／97%、真实滚轮上翻和返回底部、最终输入区文字像素、光标与裁剪边界及原 PTY。只创建本地样例，不调用 Agent／模型或读取用户数据。

```powershell
cargo build --offline --locked --release --bins --example terminal_output_probe
target/release/examples/terminal_output_probe.exe output/<unique-terminal-output>
```

可选图片粘贴预览：cargo test --offline --locked --lib pasted_images 检查自身 DIB／PNG、限额、Qoder 稳定编号及中间删除与重排、Codex 重编号歧义、真实 ConPTY 合成输入区与历史隔离；cargo test --offline --locked -p egui_term --lib preview_observer 核对关闭回调不查询及原生字节不变。examples/pasted_images_probe.rs 只使用合成图片、自身 PowerShell PTY、自身 egui 点击，截图关闭、纯缩略图、放大与设置状态。追加参数 many 生成 96 个复制图片文件的原生预览；回归检查 128 张原生标记、40 张位图加 80 个图片文件、跨会话保留、字节预算降级及从末张滚回首张，不能用固定张数淘汰。实机在已信任 CLI 输入框依次粘贴三张固定样例，删除中间图并确认其对应预览消失、剩余顺序一致，清空输入确认预览消失；不自动改写剪贴板、发送提示或接受信任。

Qoder 虚拟光标实机补查：仅在用户已信任的隔离样例目录设置 AI_TERMINAL_QODER_PROBE_DIR，再运行 cargo test --offline --locked --lib live_qoder_cn_composer_is_recognized_without_physical_caret -- --ignored --nocapture。仅新开自身 Qoder CN 进程，不发送任何输入、图片或模型请求，不自动通过信任；输出仅解析是否成功、光标形状、行号和标记数量。另用真实 ConPTY 的三分隔线／隐藏物理光标合成场景检验图片删除、非附件文本与重排序。

真实图片链路验收（额外授权）：必须由用户先复制非敏感测试图并明确允许读取，且指定已信任的隔离样例目录。设置 AI_TERMINAL_QODER_PROBE_DIR 和 AI_TERMINAL_CLIPBOARD_TEST_CONSENT=1 后运行 cargo test --offline --locked --lib live_qoder_cn_native_image_paste_chain -- --ignored --nocapture。只在自身 Qoder CN ConPTY 与自身 egui 事件队列中真实粘贴三次、按原生编辑键删除中间图片并清空。检测剪贴板序列发生变化立即中止；不改写剪贴板、不发送 Enter／提示词、不确认信任、不保存图像或输入正文。记录编号、匹配纹理数量、延时和退出结果；此额外实机测试不纳入常规 CI。

多 CLI 布局和快速粘贴探针（Windows）：设置 AI_TERMINAL_AGENT_PROBE 为 codex、claude、qoder、qodercn、kimi、zcode 或 trae；AI_TERMINAL_QODER_PROBE_DIR 指已信任隔离样例目录。cargo test --offline --locked --lib live_agent_image_layout -- --ignored --nocapture。默认仅检查真实编辑区结构；另有用户明确图片读取授权时设置 AI_TERMINAL_CLIPBOARD_TEST_CONSENT=1 验证短间隔连续四次原生粘贴，缩略图身份与输出编号一致。新 Codex 会话刚出现提示符时即粘贴第一张，核验完整输入框确认后显示、栏位首次出现只触发一次稳定重排，迟到启动通知及未提交的 Working 状态不丢图；冷启动未知布局跨 15 秒软超时且 45 秒硬限内出现原生标记应正确关联，确认未接受则释放旧槽；滚动历史立即隐藏，正常删除仍及时同步。剪贴板无图、登录、信任界面或不识别明确记录阻挡；不发送模型请求、不改剪贴板、不确认信任。仅输出结构和计数，不输出路径、正文或像素。对于 Qoder CN YOLO，指定 qodercn-yolo，并设置 AI_TERMINAL_FILE_FIXTURE_PASTE=1 和 AI_TERMINAL_FILE_FIXTURE_REPEAT=1，在已信任的隔离进程核对四次合成 PNG 文件粘贴，并验证删除末张时保留其余缩略图。无需系统剪贴板。指定 claude 并设置 AI_TERMINAL_CLAUDE_FIXTURE_PASTE=1 时，探针在自身进程中粘贴三张合成 PNG 的路径，依次核对原生删除后的 #1、#3 和单独 #3 的原始缩略图，无需剪贴板。

退出、导航和长期运行：先运行 shutdown、verified_download_waits 和 session_search 离线回归，再依照 scripts/README.md 构建并运行 Release 的 reliability_probe（新输出目录；90 秒/12 会话用于短测，28800 秒用于八小时持续测试）。真实无 profile CMD ConPTY 与合成状态分开，检查搜索/诊断截图、5 秒采样、切换至绘制 P95、原 PID 与资源回收；只管理自己的探针窗口和进程，不发送模型请求。长测、实际中文 IME、真实 Agent 兼容性不能由短测或合成事件替代。

egui_term 的回归核对带圈序号等比绘制、空格扩展边界与光标保护。使用隔离 typography_probe 检查正式 JetBrains Mono 的 114% 截图及其余五档缩放，核对紧邻字符和带空格的圈号、中英文、终端光标与彩色 emoji。
