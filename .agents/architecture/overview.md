# 架构总览

简体中文 | [English](overview.en.md)

Git 提交图用现有拓扑排序快照和父提交 ID 呈现分支与汇合。图形最多绘制四条连续轨道，复杂合并的其余提交仍可查看；连线只连接当前已加载的记录。当前分支从 HEAD 沿第一父提交使用同一条左侧竖线，配色为 #2ADB5C。侧线使用各自的颜色，汇入共同祖先时接到左侧竖线。提交详情入口沿用原来的 Git 面板。

设置、命名和确认框共用 `dialogs.rs` 的布局。圆角以浮窗分组成员卡片的 5 个逻辑点为准，标题 16 点、正文与分区标题 14 点、控件行 32 点。设置各区在同一底面用细分割线隔开。样式限制在弹窗内。

0.12.0-preview.5：Git 行数只采用 Git diff 的结果，未跟踪文件仅显示 U；无 HEAD 时使用暂存区差异。不再读取新文件正文、自行计数或维护专用缓存／超时。工作区列表仍先取得总数再裁剪至 10,000 项，仅绘制可见行；后台查询、文件通知、合并唤醒和取消保持。

0.12.0 预览：project_files 的单后台线程按页读取大文本，并调用 project_media 解码图片、准备 Markdown 与代码配色。project_preview 只呈现当前不可变结果、处理翻页和链接操作；project_ui 继续共用文件／Git 面板。切换或关闭文档时释放本地图片和排版数据。Markdown 预览通过后台任务加载 HTTPS 图片，使用有界内存缓存，无需浏览器运行时。

当前版本以 Cargo.toml 为准，初始化基线为 0.1.2。Windows x64、Rust 2024、eframe/egui 0.35、
Alacritty 0.26；默认 glow/OpenGL，可选 wgpu/DX12 用于本机对照。依赖版本由 Cargo.lock 锁定。

| 边界 | 职责 |
| --- | --- |
| build.rs | Windows 图标资源编译，链接主程序及调试示例，helper 保持独立 |
| src/main.rs、app.rs | 原生窗口、会话列表、终端控件、后台事件归约 |
| src/sidebar.rs、zoom.rs | UUID 会话导航、拖动排序、头像和全窗口缩放 |
| src/appearance.rs、chrome.rs、ui_text.rs | 正式界面与探针共用字体／主题，以及统一的头像、矢量按钮、紧凑桌面尺寸和名称的彩色 emoji |
| src/status.rs、connection_ui.rs | 生命周期状态、并行工具等待、过期回合与子会话过滤、未读及连接说明 |
| src/bridge.rs、bin/ai-terminal-hook.rs | 认证 loopback 元数据桥与独立 hook helper |
| src/discovery.rs、launch.rs、shell.rs | 公开 CLI 与 shell 入口、会话级集成、目录通知、Agent 启停元数据 |
| src/model.rs | 会话元数据原子保存与加载 |
| src/platform.rs | Windows Job Object、主进程内存观测 |
| vendor/egui_term | Alacritty/ConPTY、输入、字形与 viewport 渲染；Windows 原生文字、组合 emoji 和有界 atlas |
| vendor/egui-winit | 与 eframe 相同的 0.35.0，保留非文本粘贴请求，转发 Windows 输入法定位和组字结束 |
| assets/fonts、assets/icons、assets/branding | 固定来源的 JetBrains Mono 默认字体及 Cascadia Mono、Hack 可选字体、Agent 图标，以及原创 B 方案程序图标和来源校验 |
| examples/terminal_probe.rs、workspace_probe.rs | 开发核查：真实 TUI 或本地 ANSI 样例、受控输入、GPU 截图后退出 |
| examples/bash_probe.rs | 真实 Git Bash 与隔离 HOME，启动配置、目录通知、Agent 入口和原生截图核查；不请求模型 |
| examples/shell_switch_probe.rs | 正式 App 控件的嵌套 Shell 头像与逐层返回截图；隔离会话，仅向自身窗口输入，不启动 Agent／模型 |

数据流：ConPTY I/O 线程 → Alacritty 网格 → 活动 viewport → GPU。
另一条独立路径为会话级 CLI 启停／Agent hook → 独立 helper → 认证 TCP → 有界队列 → App::logic → 侧栏提示。
Shell 提示符通过带启动代次和序号的专用 OSC 标题通知当前目录，不扫描磁盘、进程列表或终端历史。
UI 是否绘制、会话是否选中不能决定状态能否更新。

本地验收项目从 `tests/fixtures/preview/` 生成。场景清单关联可操作样例、离线测试与原生探针；生成器将隔离项目、媒体样例和会话数据放在独立 `output/preview-*/`。治理检查会发现未登记的测试套件或探针，项目不将样例数据打入运行程序。

保留 src/、vendor/、tests/、examples/ 的现有布局。模块内测试留原处；跨组件 Rust 测试在 tests/。
管理层 Python 检查与包校验测试也放 tests/，不混进生产二进制。

已知边界：系统物理输入法的所有组合、所有图片剪贴板来源、长期高并发会话与升级后的 CLI 协议仍需验收。
Claude fullscreen 已验证启动及其 MOUSE_MOTION／SGR 滚轮协议；完整长期交互兼容性仍需验收。
源码托管于 [GitHub](https://github.com/FengLP5263/ai-terminal)，使用 MIT 许可证；贡献入口见 [CONTRIBUTING.md](../../CONTRIBUTING.md)。
Windows 预览包通过 GitHub Releases 分发；尚无自动发布服务、云 CI 或产品服务器。
详细选型历史保留在 docs/architecture.md，历史测量不能当作当前构建的性能证明。


0.4.0：src/i18n.rs 管理系统／中文／英文偏好；settings.rs 提供设置窗口；floating.rs 使用同进程的 deferred viewport 构建透明、置顶、圆角胶囊。跨窗口仅共享会话元数据快照，通过有界 32 项消息通知根窗口，不共享或复制终端内容。根窗口在最小化时只执行 logic；所有 PTY 和桥通知明确唤醒 ROOT，避免子窗口活跃时任务事件无人归约。

## Windows 兼容性修复（未发布）

`src/window_frame.rs` 为应用自己的窗口请求深色 DWM 标题栏，并在原生主题／设置通知处理后恢复该策略；`src/native_console.rs` 在创建会话前检查随包组件。`assets/windows/conpty/` 保存固定版本的微软原生控制台、许可证与来源。Alacritty 使用程序目录的组件，build.rs 为正式程序、测试和示例准备相同版本。

`examples/composer_probe.rs` 覆盖恢复至 151.13608% 与随后 125%、150%、151.13608% 缩放的全屏输入区；`titlebar_probe.rs` 截取自身原生窗口及标题栏；`discovery_probe.rs` 仅调用已安装 CLI 的公开 --version。合成样例、公开版本查询和真实模型回合分别记录。

`vendor/winit` 固定 0.30.13 的 Apache-2.0 本地快照。Windows 原生移动期间采用系统的 DPI 建议矩形，避免上游旧屏幕推回逻辑导致重复 DPI 变化；主窗口与浮窗共用该路径。非拖动路径保持上游实现。来源、归档哈希与范围见该目录 UPSTREAM.zh.md。

0.4.8 预览新增 src/integration.rs：只准备本次 CLI 的生命周期环境和无凭据基础设置快照。原生通知保留 Codex／Kimi app 身份，TRAE／社区 ZCode 继续使用独立轻量 helper 与认证桥，不引入代理服务或终端正文扫描。

0.4.8-preview.2：浮窗的完整悬停提示由 src/floating_hint.rs 的独立原生 tooltips_class32 窗口显示，归属浮窗而不受其客户区裁切；不引入浏览器或额外 GPU 视口。0.4.8 恢复 ZCode 与其他 hook Agent 共用明确事件归约；不再对工作事件进行降级。

0.4.9 预览：悬停提示改为归属胶囊的无激活 egui 原生视口，复用正式文字与彩色 emoji 绘制；主窗口在悬停变化时同步快照，离开后移除提示视口。vendor/alacritty_terminal 与 vendor/vte 仅补私有光标位置查询，来源和许可见各自 UPSTREAM.zh.md。

0.4.9-preview.4：App 的主 UI 与后台 logic 仅消费 ROOT viewport；浮窗和悬停提示的布局／最小化状态不改变主终端。TerminalView 只从真实可见、未标记废弃且有有效屏幕矩形的布局提交 ConPTY 尺寸，测量帧不影响运行网格。

0.4.9-preview.5：Windows 的 egui_glow 按本次绘制的可见网格批量上传顶点／重定位索引，再保持原顺序提交纹理、裁剪和回调。CPU／GPU 容量复用至最大可见帧，不复制终端历史，不增加生产重绘。独立 render_update_probe 用固定表格与变化字形区域检查瞬时错绘。


0.4.10 预览：`font_choice.rs` 定义稳定字体 ID，设置将选择保存至 `UiSettings.terminal_font`。appearance 为正式界面、终端与探针统一应用字体；UI emoji 使用当前终端的原生字体实例，避免反复重建图集。NSIS 仅负责当前用户的安装／卸载，独立于运行时与 Agent 集成；ZIP 保留。

0.4.12 预览：`src/git/` 负责当前活动目录的本地 Git 只读快照、有界后台命令及 Windows 目录通知；`src/git_ui.rs` 提供顶部摘要与右侧可收起面板。分支、文件行数与历史不进入 Agent 状态归约，终端进程不因面板变化重建。

Git 历史详情：`src/git/commit.rs` 用独立的有界请求／结果槽与取消代次读取不可变提交；`git_ui/history.rs` 绘制时间线、交互悬停及展开文件，复用正式字体和 Codicons。详情只由 App::logic 消费，不阻塞 UI 或重建终端。

0.7.0 预览：egui_term 的 view/scrollbar.rs 用 O(1) 历史范围和偏移控制本地滚动，ScrollTo 不传入 PTY。src/git/patch.rs 使用独立有界请求／结果槽读取提交文件差异，git_ui/diff.rs 仅布局可见行；展示差异时停止终端绘制唤醒，保留后台排空和原进程。

0.7.0-preview.3：git/syntax.rs 在文件查询线程使用固定 Syntect 5.3.0 默认语法集和项目自有颜色规则，生成仅含源行索引、字节范围／RGB 及缩进的有界展示快照；旧／新解析状态独立，不在 UI 线程扫描全文件。git_ui/diff.rs 虚拟化绘制多色 LayoutJob 和缩进线，正文过滤 Git 元信息。

preview.6：git/worktree.rs 按需读取 HEAD 与当前文件的净差异，与历史文件共用 patch.rs 的解析／限额／后台槽；PatchSource 显式区分 Commit 与 WorkingTree。文件读取不写索引或磁盘缓存，不调用外部驱动；Git 快照事件触发打开的本地文件刷新，UI 帧不触发读取。

0.8.0-preview.2：git/syntax.rs 用锁定 two-face 的 bat 扩展语法与 Oniguruma，替代默认语法及 JS 对 TS 的近似映射；仍只在文件查询后台生成有界快照，不运行脚本、LSP、插件或用户语法设置。chrome::paint_shell 使用既有 Codicons 的标准字形，所有 Shell 入口及头像共用。

0.8.0-preview.3：浮窗按独立比例直接布局，不缩放已经栅格化的图层；Icons 按实际头像物理尺寸请求纹理／Codicons，角标和命中区域使用相同坐标。dialogs.rs 集中表单字号、44 点控件、间距和表面，settings.rs 使用固定字段列与窄屏堆叠；样式只在弹窗内生效，不改变终端文字。

0.9.0 预览：project_files.rs 提供单个后台文件浏览线程、最多 64 项目录缓存及最新文件请求／结果；project_ui.rs 共用右侧“文件 / Git”面板，惰性文件树只绘制可见行。普通文件与 Git 差异共用 git_ui::diff::body、语法准备、缩进线和 emoji，file_icons.rs 统一标准 Codicons 类型图标。

0.9.1-preview.3：file_icons.rs 用文件名／扩展名映射到内嵌 Seti 字形与上游配色，所有文件行和只读标题共用，目录／操作继续使用 Codicons。不引入依赖、文件扫描、配置读取或 SVG 运行时。

0.9.1-preview.4：file_icons.rs 共用 Tabler SVG、按类型／颜色隔离的有界解析／纹理缓存和最终像素栅格化。只使用内嵌图标，不处理用户 SVG，不引入浏览器。普通文件／差异标题的图标与名称左对齐；顶部排列为 Git、项目、状态、缩放。

0.10.0 预览：浮窗底板透明度通过 FloatingBar 的共享标量状态立即更新；复用现有透明原生视口、设置自动保存和条件唤醒，不新增窗口或定时器。

0.10.0-preview.2 将浮窗透明合成策略收在 floating_native 自有窗口生命周期中；只在创建和合成通知时应用，不增加轮询。文件忽略图标沿用 Tabler file-off，运行时改为中性灰。

0.10.0-preview.3：project_files 的后台目录读取复用 Git Runner，以 NUL 分隔的名称批量执行 check-ignore；Entry.ignored 仅保存当前缓存中的肯定结果，project_ui 共用灰色名称／图标与说明。floating_native 只为自有胶囊关闭系统非客户区绘制与边距，应用继续绘制圆角。

0.10.0-preview.4：顶部顺序调整为项目、Git、状态、缩放，预留两项入口宽度后从右向左分配空间。

0.10.0-preview.5：dialogs.rs 集中桌面弹窗的 18／16／14／12 字号层级和 36 点控件高度，settings.rs 共用标题及辅助文字常量；样式仍局限于弹窗。

0.11.0 会话分组由 model 管理 UUID 导航元数据，sidebar 提供右键管理及组名。floating 将同组投影为会话顺序中的第一位，简化工牌和优先级最高的真实成员状态避免隐藏待处理信息；不产生“整组完成”事件。floating_group 是归属浮窗的可交互、非激活原生 viewport，仅共享成员元数据和有界激活消息；不共享终端正文或新增终端实例。

0.13.0：Qoder 国际版作为独立 Agent::Qoder，复用 Qoder CN 的头像及显式 hook 状态归约。src/media_player.rs 使用 Windows Media Foundation Media Engine 播放项目内音视频，视频通过有界 WIC 帧拷贝绘制为现有 egui 纹理。只在打开媒体时动态载入系统媒体库；缺少组件不影响终端启动。播放器由当前只读文档独占，切换或关闭即销毁；没有浏览器运行时、额外视频窗口、后台媒体会话或模型代理。


## 原生管理 CLI（0.14.0 预览）

src/bin/ai-terminal-cli.rs 是独立控制台入口，不初始化 GUI／字体／GPU。src/control 定义版本化协议、计划归约、实例发现及独立认证通道；src/app/control.rs 在 App::logic 执行管理请求。元数据计划先在副本完整校验、原子保存，再按 UUID 移动原 Session，保留 ConPTY／Job 和历史。session run 复用 shell::build_agent 的现有 Agent shim，只操作无运行终端的会话；不输入终端命令或保存自动启动配置。公开技能位于 skills/ai-terminal，与源码开发技能分开；CLI／技能目录见 docs/cli.md、docs/skills.md。

0.14.0-preview.2：src/control/actions.rs 与 cli/native.rs 定义原生控制命令，src/app/control/native.rs 在 App::logic 执行设置、窗口／浮窗、面板、文件／Git 只读查看、媒体及显式终端 I/O。设置完整校验并原子保存后应用，不重启 PTY。文件／Git 复用有界后台读取，返回 loading、error 与分页；媒体复用当前文档拥有的原生引擎。终端读取仅当前 viewport；输入最多 64 KiB，只有显式请求才传递，不作为状态推断来源。回执保存 SHA-256 请求指纹与无正文确认，读取响应不缓存。截图只捕获本实例主窗口，PNG 编码在后台执行，不覆盖已有文件；输出是显式请求的制品而非自动日志。能力由 instance capabilities 发现；旧管理器通过 Info 预检明确拒绝新命令。

## 可选远程对话

AI Terminal 使用应用级消息网关和可撤销的会话路由。`src/app/gateway.rs` 的 Gateway 按需管理四个独立渠道。在 `src/app/gateway/` 下，`channels/wechat/` 负责个人微信 iLink，`channels/enterprise/` 负责飞书、钉钉和企业微信，`agents/` 负责对接 Codex 和受管终端。各渠道共用会话路由、附件处理和 CLI 控制。多个渠道可以共用会话。每轮只接受发起私聊的补充，网关只向该私聊发送提交回执、已核对的答复和附件。Agent 无需识别渠道。微信、飞书、钉钉和企业微信适配器负责连接、私聊识别、去重和媒体传输。routing.rs 为当前任务取得会话绑定并调用 Codex App Server 或经有界队列使用已有的受管终端。状态队列只传元数据。src/bridge/reply.rs 只在远程提交时登记一次性回复请求。Kimi 使用原生完成通知与有界终端文本。普通 Shell 不能作为目标。
