# 数据、字体与制品

简体中文 | [English](data-and-assets.en.md)

界面设置 `git_diff_layout` 可取 `side_by_side` 或 `inline`，旧配置缺失该字段时默认并排。

中英文 README 的工作区、Git 差异与 Markdown 截图由 Release 构建的 `examples/readme_capture.rs` 调用会话顶栏和工作区控件生成。文档视图的 PowerShell 标签为展示样例，仅启动不加载用户配置的样例终端。保留原生 PNG 字节，在 `assets/readme/SOURCE.json` 中逐图更新记录。应用版本标识构建基线，开发版截图可能包含该次发行后的变化。

0.26.0 采用 Qoder IDE 1.106.3 内置的 AIcoding Seti 文件主题。assets/file-icons/SOURCE.json 记录标注 MIT 的扩展清单、上游 WOFF／主题／许可、从 WOFF 解包的运行时字体，以及从同一安装包内置扩展提取的文件名关联。appearance 注册独立图标字体，egui 按主题的 150% 字形尺寸和当前显示密度绘制。ZIP 保留扩展清单与原始许可声明，旧文件图标制品可继续校验。

未发布：预览恢复记录仅保存在会话内存中。保留路径、有限分页游标、视图控件以及音视频进度和音量。隐藏预览释放正文、解码器和纹理，退出时丢弃恢复记录，无会话文件格式改动。

0.12.0-preview.5：删除新文件计数缓存、读取量／复用量记录及直接 memchr 依赖；Git 快照仅保留 Git 查询结果和过滤器遗漏数量。文件粘贴只在内存中短暂保留路径，不保存正文、附件副本或剪贴板内容；无新增用户配置或字体资产。

0.12.0 预览不新增持久化字段或用户资产。Cargo.lock 固定 image 0.25.10、pulldown-cmark 0.13.6、egui_commonmark 0.24.0，并为既有 resvg 0.45.1 开启原生文字支持；许可证随既有依赖清单流程归档。当前图片编码最多 32 MiB，栅格原图最多 32 百万像素／单边 16,384，解码分配上限 256 MiB，主图缩至单边 4,096；SVG 最多 4 MiB／10,000 个标签且外部资源解析器禁用。Markdown 至多 16 张本地插图，每张缩至 2,048，合计最多 16 百万像素。正文、分页游标和纹理仅在内存中，关闭／切换后释放，不制作文件副本。Markdown 预览每页另外支持最多 16 张 HTTPS 图片，单张最多 2 MiB，栅格化后单边最多 1,024 像素。远程纹理仅缓存在内存中。SVG 文字沿用内嵌 JetBrains Mono 和 Windows Fonts 中的系统字体，不安装字体或改变资产字节。

PDF 阅读使用 Windows 系统组件。文件上限 64 MiB、4,096 页，每页纹理最长边不超过 4,096 像素、总像素不超过 8,388,608。页面与阅读位置只保留在内存中。`tests/fixtures/preview/reading.pdf` 是项目自制的三页横竖版图文样例，使用 PDF 标准字体，无外部资源。

## 数据与恢复

可选的 session_avatars 按会话 UUID 记录所选头像。自定义头像库保存在数据目录的 avatars 子目录，每次导入生成一个以 UUID 命名的 192 × 192 圆形 PNG 副本。启动时读取这些文件名并按修改时间排序，缩略图按需加载。已有副本自动出现在库中。切换头像和关闭会话会保留图片。用户在「管理」中确认删除后，所有引用它的会话恢复为 Agent 图标。启动时也会清理已缺失的图片引用。

0.17.0 在会话数据目录的 `updates` 下存放已校验的 Windows x64 版本。按原启动程序路径分隔，启动记录仅含版本号和候选目录名，随更新原子替换。文件搜索只在内存中保留当前查询和结果。

新建的界面会话以可选的 unnamed_sessions 列表标记默认名称，键为会话 UUID。首次采用 Agent 对话标题或在界面／管理 CLI 中显式命名时移除标记。缺少该字段的旧工作区保留已存名称；关闭会话同时清理标记。

浮窗在数据目录的 `diagnostics/floating.log` 中按行记录 JSON 事件。单个文件限制 128 KiB，轮换时仅保留 `floating.previous.log` 一份备份。记录本地时间、版本、自身进程号、事件与触发原因，以及浮窗的可见、最小化、置顶、系统隐藏、工作区交集、中心命中、拖动、矩形和 DPI 状态。仅当 `trigger` 为 `activation` 时，`activation` 才记录切入（`enter`）或切出（`leave`）。`state.center_on_main` 表示浮窗中心是否命中本实例主窗口或其子窗口，`state.main_topmost` 表示主窗口是否置顶。主窗口无法确认时两项均为 `null`，中心没有命中目标时前者为 `null`。日志不含窗口句柄、标题、外部窗口身份、路径、账号、凭据、输入、截图或终端内容，不自动上传。

%LOCALAPPDATA%/ai-terminal/sessions.json 保存会话名称、目录、Agent 类型、实际 resume ID、列表顺序和 UI 偏好。HTML 交互预览允许联网，读取旧配置时忽略 `html_network_access`，保存时不再写入该字段。
0.3.0 新增可选 last_directory；Cmd/Bash 类型与旧 Codex/Claude/Shell 并存，旧记录保持兼容。0.3.2 起将旧 Codex/Claude 类型转换为 PowerShell，保留其余字段；只自动打开选中的 Shell，其余按需打开。当前 shell 的目录由提示符元数据更新；运行中的 Agent 图标与调用 ID 只存在内存。
0.3.3 每个会话新增可选 color（7 个固定颜色的枚举值）；旧记录缺失时默认无色，恢复默认时省略字段。改色不改变 UUID、目录、Agent 身份或运行进程。
ui 对象包含 sidebar_collapsed、sidebar_width、ui_scale；旧记录通过 serde 默认值兼容加载。
terminal_font_size 作为旧版兼容字段保留；界面不再单独缩放终端字号。全界面比例 0.5–2.5，侧栏逻辑宽度 190–420；缩放／拖动宽度延迟 400ms 保存，退出时立即保存。
使用同目录临时文件、flush/sync 与原子替换；坏 JSON 不能被静默覆盖。
runtime/ 保存会话级 hook 配置；桥 token 只在进程环境和短消息内传递。
终端历史保留在进程内，最多 5000 行，不保存提示词／转录，不承诺重启恢复原始屏幕或进程。

尚无数据库和迁移框架。未来改 session schema 时使用兼容默认值与 fixture 回归；
出现不兼容变化必须先定义备份／迁移／回退，不允许清空用户记录解决问题。

## 资产与来源

六款原创伙伴各有一张 192 × 192 RGBA PNG 原始头像。渲染时根据人物的眼睛、嘴部位置调整表情，静止时使用缓存的近景头像。治理校验逐一核对六张图的尺寸、格式和 SHA-256，制品归档来源清单。[生成提示和资产摘要](../../assets/companions/SOURCE.json)

- assets/fonts/CascadiaMono-*.ttf：可选英文／数字字体，微软官方 v2407.24 的四种原始静态字形，SIL OFL 1.1；归档、固定提交、逐文件哈希与原始许可见 SOURCE.json、LICENSE-Cascadia.txt。
- assets/fonts/Hack-*.ttf：官方 v3.003，可选 0.4.8 字体；来源、大小和 SHA-256 在 SOURCE.json，原许可证 LICENSE.md。
- assets/fonts/JetBrainsMono-*.ttf：官方 v2.304 的四种原始静态字形，默认英文字体；SOURCE.json 固定提交、归档和逐文件 SHA-256，原始 SIL OFL 1.1 在 LICENSE-JetBrainsMono.txt。
- assets/branding：项目原创 B「会话叠窗」图标，SVG 与用户选定源字节相同，PNG／ICO 为固定导出；SOURCE.json 记录大小和 SHA-256，治理检查逐项核对。
- assets/icons：OpenAI／Claude／Qoder／Antigravity 来自 Lobe Icons（MIT）；Kimi Code／ZCode 使用各自官方仓库的产品图标，TRAE 使用官方 CLI 文档站的图标。远程对话的微信和飞书图标使用 Arco Design（MIT）的 SVG，随应用嵌入并按需渲染。SOURCE.json 逐文件记录来源、许可声明、原始尺寸、变换、大小与 SHA-256，不跨来源套用许可证。
- Windows 中文／UI／emoji 字体读取系统字体。Markdown 正文优先使用 Segoe UI 和 Microsoft YaHei UI（msyh.ttc），标题和强调分别使用 seguisb.ttf 和 segoeuib.ttf，中文粗体使用 msyhbd.ttc。源码、差异与代码块的中文优先使用新宋体（simsun.ttc）。这些字体集合取索引 1，缺失时沿用原有回退字体。系统字体不复制到 Git 或交付包。
- vendor/egui_term：MIT，上游固定 revision 和本地补丁记录在 UPSTREAM.md。
- 其他 Cargo 依赖：见 Cargo.lock 和 THIRD_PARTY_NOTICES.md；打包生成依赖清单并收集本机可获得的许可证。

字体升级必须同步四种字形、来源、哈希、许可证、DPI/基线测试及实际截图。
包内程序、helper、项目／vendor／字体许可证必须完整；包校验失败不能作为可交付包。

## 生成与排除

target/、output/、.runtime/、runtime/、.tools/、参考交接文件、数据库／dump、真实 .env、凭据和压缩制品不提交。
测试在 tempfile 或 output/ 的唯一目录运行，不复用用户真实数据目录。字体属于源码资产，不被二进制忽略规则隐藏。

发布包通过 scripts/package.py 构建、记录实际版本／Git／编译器／源文件与程序 SHA-256、归档并回读校验。
默认要求干净 Git；治理验收可显式 AllowDirty，manifest 必须如实记录。没有部署服务、云盘或远端上传副作用。

界面名称与重命名框使用完整 Unicode grapheme 布局，emoji 以原生透明图块覆盖；文字编辑、选择与剪贴板仍由标准 egui TextEdit 管理。与终端共用有界图集和资源生命周期，不安装／打包系统字体。

`design/icon-concepts/` 保存 4 份原创 SVG 与离线 HTML 选择页；0.3.4 起已选定 B；正式资产位于 assets/branding，构建时嵌入，不在运行时读取候选页。

制品源码身份包含 build.rs 和 assets/branding；两个 EXE 已含所需图标，不需要另放 ICO／PNG 文件。


0.3.7 的 egui-winit 本地补丁固定于 0.35.0，保留原始归档 SHA-256、上游 commit 及 MIT/Apache-2.0 许可证。制品源码身份纳入该补丁的 manifest 和 Rust 源码；许可证由 Cargo metadata 归集。图片粘贴仅转发原生快捷键，图片数据仍归 CLI 管理，不写入 sessions.json。


打包从 Cargo metadata 的 target_directory 读取本次 release 二进制，遵循标准 CARGO_TARGET_DIR／build.target-dir。默认构建目录的 EXE 被正在运行的预览占用时，可在当前命令环境设置 CARGO_TARGET_DIR 为另一个忽略的构建目录再执行相同 package 入口；不会覆盖已打开的程序，也不会从旧默认目录误取 EXE。


0.4.0 在 ui 中新增 language（system／zh_cn／en，默认 system）、floating_enabled（默认 false）、floating_position（旧版可选逻辑坐标）以及 floating_position_pixels（按显示器物理像素保存，首次从旧坐标迁移）。旧文件通过 serde 默认值继续加载；切换语言与浮窗选项沿用 400ms 延迟原子保存，退出时立即保存。浮窗快照仅包含 ID、名称、Agent、颜色、状态和未读，不持久化任务正文。背景透明胶囊与齿轮都是代码绘制，没有新增图片、系统字体副本或浏览器依赖。

0.4.2 的 egui_glow 本地补丁记录上游来源和许可证；制品源码摘要包含其 Cargo 清单、Rust 源码及 GLSL 着色器。

## 原生控制台资产与制品格式

`assets/windows/conpty/SOURCE.json` 固定微软 NuGet 包版本、下载 URL、包哈希、x64 文件哈希、最低 Windows build、签名核查和许可证来源。治理仅对该目录中固定的 OpenConsole.exe 给予第三方资产例外，其他 EXE 仍被拒绝；许可证保持原文。

新包 manifest 使用 format_version 2，包含 native_console 身份、两个原生组件、Microsoft-ConPTY-LICENSE.txt 和 Microsoft-ConPTY-SOURCE.json；缺失时校验失败。验证器仍接受旧格式发行包。源码摘要包括整个原生资产目录；打包复制前再次核对固定哈希，不从另一版本的输出目录取组件。

0.4.3 起根中英文 CHANGELOG 纳入源码摘要并随 ZIP 分发；构建先核对当前版本、同一日期和非空的分类变更。GitHub Release 沿用相同版本条目。旧 ZIP 的只读完整性校验不因缺少新日志文件而失效。

Agent 头像保留上游 PNG 原始尺寸，TRAE 仅离线裁去外围留白并缩至 640×640；按实际物理尺寸做面积过滤，每种头像最多共享缓存 12 个尺寸，整数像素对齐，不在每帧缩图。原生表情图块完整适配单元格，VS15 保留文字呈现，不改变终端网格坐标。

新增本地 winit 0.30.13（Apache-2.0）补丁的来源及归档哈希见 vendor/winit/UPSTREAM.zh.md，原始 LICENSE 保留。制品源码身份包含它的 Cargo.toml、build.rs 及 src 下的源码／嵌入资产；依赖清单自动记录本地补丁并收集该 LICENSE。

Qoder CN 使用 Lobe Icons 的 640 像素 Qoder 图标，来源、MIT 许可和 SHA-256 记录在 assets/icons；与其他 Agent 共用按物理尺寸面积过滤的有界缓存。Agent::QoderCn 仅增加身份类型，会话持久化字段、认证边界与终端历史上限不变。

Kimi Code 使用官方仓库文档所用的 316×316 PNG，ZCode 使用官方仓库 README 所用的 1024×1024 PNG，均固定提交并保留原始字节；各仓库 MIT／Apache-2.0 原文分别保存在 LICENSE-kimi-code／LICENSE-zcode，仓库许可不授予商标权。TRAE 来自官方 CLI 文档站的 2400×2400 PNG，仅裁去外围留白并离线缩至 640×640，原始哈希和变换登记在 SOURCE.json；官方来源没有单独标明该品牌资产的开源许可，不能标为 Lobe/MIT。所有品牌图标仅用于识别集成，不新增运行时网络请求。ZIP 的 agent-icons/ 保存来源清单和已有原始许可，另附双语第三方说明。

0.4.7 的 README 支持表使用 assets/readme/agent-*.png：由 examples/agent_icons_capture.rs 原生调用正式头像绘制器，在深色底衬上生成六枚图标，保证浅色／深色文档页面的可读性。PNG 原样复制，逐文件版本、尺寸、SHA-256 与来源保存在 assets/readme/SOURCE.json；不含用户数据或真实模型会话。

0.4.8 预览的 README 主图分别保存中文 workspace.png／floating.png 和英文 workspace.en.png／floating.en.png。四张图均由 Release 原生组件生成，使用合成内容与示例目录，原样复制并逐文件记录版本、语言、尺寸与 SHA-256；英文名称及终端样例也使用英文。ZCode 基础设置快照仅在受管调用的忽略 runtime 目录生成，不含 provider／凭据、自定义命令或会话正文，不改会话持久化格式。

0.4.9 预览：新增本地 alacritty_terminal 0.26.0（Apache-2.0）与 vte 0.15.0（Apache-2.0 OR MIT）发布归档的最小协议补丁。保留原许可与双语来源，Cargo 清单和 src 下的 Rust 文件纳入制品摘要及依赖许可清单。字体文件和来源不变；preview.1 的 GDI classic 笔画拟合在用户目视验收后撤回；preview.2 恢复 0.4.8 默认渲染参数，emoji 同样保留原参数。背景先于块光标和反色字形绘制，宽字符占两格。

0.4.9-preview.3 按用户目视选择采用 Cascadia Mono＋系统微软雅黑 UI，保持原生默认参数和字号。Hack 保留为对比样例；ZIP 附带 Cascadia-LICENSE.txt 与 FONT-SOURCE.json。新包声明字体但缺少来源／许可时拒绝验证，旧包继续可校验。不复制或安装系统中文／UI／emoji 字体。

0.4.9-preview.5：egui_glow 的 CPU 暂存仅保留当前可见绘制的顶点、索引和范围；容量按最大帧复用，不持久化终端正文。新 mesh_batch.rs 与其 vendor 来源记录继续计入制品源码身份。

发布源码中的上游终端录制保留为二进制差异，两个新增 vendor 快照禁止 Git 换行转换；Cascadia 原始许可保留全部字节及原始空白。项目自有源码继续执行正常格式与空白检查。


0.4.10 预览：`ui.terminal_font` 使用 `jetbrains_mono`（默认）、`cascadia_mono`、`hack`、`consolas`、`courier_new` 稳定 ID。三个内置家族复用已固定的四种字形；新增系统字体不分发字节，SOURCE.json 记录选择目录与来源边界。NSIS 编译工具及原始许可固定在 scripts/installer 的来源记录；程序安装文件带独立身份标记，卸载只删除生成清单中的文件和空目录，不递归删除程序目录，不接触数据目录。EXE／摘要／JSON 输出与隔离安装证据均在忽略的 output/。

0.4.12 预览：颜色菜单为六色加无颜色，沿用 `blue`、`green`、`amber`、`pink`、`purple` 并新增 `red`。旧 `teal`、`orange` 原 ID 可往返保存，显示及菜单选择分别映射到蓝／红，不改写会话 UUID、目录或顺序。颜色和无颜色图标均为代码绘制，无新增图片或字体资产。

0.4.12 Git 面板仅新增 `ui.git_panel_open` 布尔偏好，旧记录默认收起；分支、路径、行数和提交元数据只在当前后台快照内存中存在。未跟踪文本不再额外读取计行，不保存正文、差异、历史缓存或 Git 凭据；不更改会话数据根目录或用户仓库。

0.4.12-preview.3：`assets/fonts/Codicons.ttf`、原始 CSS 字形映射及许可来自微软官方 Codicons 0.0.45 npm 包；SOURCE.json 记录原始字节、归档摘要和 U+EC6F 分支符号。该字体仅用于 UI 图标，不进入终端字体选项、不安装到系统。正式 appearance 与探针共用同一字体定义；helper 不加载。ZIP 复制 Codicons-LICENSE.txt 并计入字体许可校验。

Git 提交详情不持久化：仅保留当前查询与已展开提交的内存数据，至多展示 500 个文件；每条命令仍为 6 秒／2 MiB 上限。复制仅由用户点击写入完整提交 ID；不自动读取剪贴板。复制与文件图标复用既有 Codicons U+EBCC／U+EA7B 原始字形，无新增资产。

0.6.0-preview.2：更改与提交文件共用 git_ui/files.rs，分类图标全部来自既有 Codicons 原始字体；SOURCE.json 列出实际使用的 Markdown、代码、JSON、配置、脚本、媒体、PDF、归档与二进制字形。没有新增字体或图片资产。

0.7.0 预览：历史大小仅为 O(1) viewport 元数据，不复制完整历史。差异只保留一个有界内存结果（20,000 行／每行 4,000 字符，命令输出上限 2 MiB），不保存至工作区或磁盘；无新增字体／图像资产，颜色复用 chrome::COMPLETED／FAILED。

Syntect 5.3.0 的语法资源随锁定 crate 内嵌；不启用默认主题资源，主题颜色为项目代码定义。Cargo.lock 记录归档校验值；MIT 原始 LICENSE.txt 随 dependencies.json 和 licenses/syntect-5.3.0/ 自动归档。展示快照最多保留当前文件 100,000 token（每行至多 256 段），只含字节边界、RGB、源行索引和缩进，不写入工作区。新增 fancy-regex 等依赖的声明与原始许可由制品依赖清单记录。

preview.6 的工作区文件正文同样只存在于当前有界内存结果，不保存文件副本、索引或差异缓存。PatchSource 为展示内存类型，不改变 sessions.json；没有新增字体、图像或第三方依赖。

0.7.0 的 README 图由 readme_capture（默认／history／diff）和 island_probe 的优化构建生成，八张中英文主界面、Git 历史、只读差异和浮窗 PNG 保持原生字节；SOURCE.json 逐文件记录版本、语言、尺寸与 SHA-256。示例代码、元数据和历史均为固定合成内容，不读取真实用户配置、仓库或会话。

0.8.0 预览为 UiSettings 增加 floating_scale，兼容缺失字段且不改数据根、会话 ID／目录／顺序、字体或进程。配置保存后两种比例独立；不新增字体或图标资产。

0.8.0-preview.2 语法数据来自 Cargo.lock 固定的 two-face 0.5.2+bat-0.26.1，使用完整 Oniguruma 变体，不加载第三方主题。assets/syntaxes/LICENSES.json 从该 crate 的 acknowledgement::listing().for_syntaxes() 导出，保留 66 项完整许可文本；SOURCE.json 记录版本、Cargo 归档校验值、导出命令与 SHA-256。治理／打包核对来源，ZIP 携带 Syntax-LICENSES.json／SYNTAX-SOURCE.json，两者计入源码身份。two-face、onig/onig_sys 自身许可另随依赖清单归档。字体字节未变，来源记录新增 terminal-powershell（U+EBC7）、terminal-bash（U+EBCA）、terminal-cmd（U+EBC4）。

当前源码语法配色复用 Qoder IDE 1.106.3 内置 Qoder Dark 的 TextMate 规则，由现有语法引擎在后台匹配。原版主题和 MIT 扩展清单的路径、版本与摘要见 assets/syntaxes/SOURCE.json。主题随程序嵌入，运行时不读取项目配色文件。制品在既有语法许可证之外附带主题扩展清单和 MIT 声明。

0.8.0-preview.3 不新增字体或图标资产，不修改字体字节或笔画参数；头像缓存按最终像素尺寸命中，保持每个图标至多 12 个尺寸。新表单样式与响应式布局不改变会话配置字段、目录或数据根。

0.9.0 预览只新增项目文件面板布尔偏好，不保存文件正文、目录快照或最近文件。目录每级最多 1,000 项，最多 64 个展开目录；文本最多 2 MiB、20,000 行、每行 4,000 字符。支持 UTF-8／BOM 和带 BOM 的 UTF-16，错误明确；拒绝跟随符号链接／junction。Codicons 字节不变，仅扩展 SOURCE.json 中已使用字形的登记。详见 docs/files.md。

0.9.0 的公开 README 图使用 readme_capture 的默认／history／diff／files 模式和 island_probe，共十张中英文原生 PNG。文件树样例仅写入自身输出目录，顶部固定示例路径；不读取用户项目。原样复制并逐文件记录来源、版本、尺寸与摘要，不覆盖历史 Agent 头像的来源版本。

0.9.1-preview.3：文件类型图标改用 Seti UI 1.11.0 的原始 Seti.ttf（MIT），固定提交、原始 LESS 映射／配色／关联参考与 SHA-256 见 assets/fonts/SOURCE.json。file-icons 族仅供文件树、Git 文件行及只读标题使用，保留 Codicons 目录／操作符号。appearance 统一注册，随字号和最终 DPI 直接栅格化，不改终端字体或用户数据；helper 不加载。ZIP 携带 Seti-LICENSE.txt 并核验其声明。

Seti 按官方 VS Code 文件图标的 150% 尺寸规范校准图标族的显示比例；布局槽和继承字号不变，不启用新的笔画拟合或改变终端字体。

0.9.1-preview.4 以 Tabler 原始描边 SVG 替代 Seti 字体，来源、许可和 SHA-256 在 assets/file-icons/SOURCE.json。原始几何不变，只替换 currentColor；SVG 作为编译期资源，resvg 在最终物理像素尺寸栅格化，并按类型／颜色缓存解析结果与至多 8 个纹理尺寸（4–256 像素）。移除 Seti 字体注册和资产，不改变终端字体；ZIP 新增 FILE-ICONS-SOURCE.json／Tabler-Icons-LICENSE.txt，旧包仍可校验。

0.10.0 预览仅新增 ui.floating_opacity 浮窗底板偏好，配置原子保存与旧格式加载路径不变；不新增字体、图片或第三方依赖。原生透明度探针只使用合成元数据，PNG、alpha／几何证据保存在忽略的 output 中，不读取用户会话。

0.10.0-preview.3 的 ignored 标记仅随有界目录缓存存在，不保存到用户设置或读取文件正文；不新增资产或依赖。边缘探针保留 136% 浮窗比例、浅色／灰色底板及窗外 16 像素的原生桌面截图，核对逐像素合成与窗外残影。

0.10.0 正式发行：assets/file-icons 的 SVG 与 MIT 许可通过 .gitattributes 的 -text 保留上游字节，禁止 Windows core.autocrlf 改写行尾；来源摘要必须在提交与分支切换后继续一致。

0.11.0 预览在工作区根对象新增可选 groups：每组包含 UUID id、name 和会话 UUID members。旧数据缺失时为空；加载时去除无效／重复成员及空组，一位成员最多属于一组。成员显示顺序和代表头像依据 sessions 顺序，members 不持有运行进程、历史正文或凭据。关闭最后成员会删除空组；移出／解散分组仅修改导航元数据。普通保存和异步退出保存均保留 groups。

0.11.0-preview.3 新增 ui.floating_border，默认 true，旧配置缺失时同样开启。开关与浮窗背景透明度、主窗／浮窗缩放分别保存。0.11.0-preview.4 工牌只显示组名，统一白底黑字，不新增配色或角色字段；首位由 sessions 顺序自然体现，不显示角色标签。floating_opacity 支持 0.0–1.0，默认及非有限值回退仍为 1.0；旧数值保留。工牌及边框不改变生命周期或任务状态。

0.11.0 README 原生截图新增中英文 session-groups.png／session-groups.en.png，来自 session_groups_probe 的固定三成员面板；其余十二张当前工作区、历史、差异、文件、浮窗和设置图同步刷新。全部使用正式组件及隔离样例，原样复制并逐文件登记版本、语言、尺寸与 SHA-256；历史六枚 Agent 头像的来源记录保留原版本。

0.12.0 README 图：readme_capture 的第四参数支持 files／history／diff／markdown／image，第二参数为独立 output 目录，第三参数为 zh／en。新增 Markdown 与图片模式只在自身目录创建固定双语文档及透明 PNG，使用正式只读组件，主界面仍显示固定示例路径；不读用户项目或调用模型。公开图保持原始 PNG 字节，并在 assets/readme/SOURCE.json 逐文件记录版本、语言、尺寸与摘要。

0.13.0：国际版 Qoder 在会话元数据中使用新增可选枚举值 Qoder；旧枚举及配置保持兼容，运行身份仍不持久化。国际版复用既有 qoder.png，不新增图片／字体或改动来源字节。音视频仅保存本次查看的已验证本地路径和短暂播放器状态，不保存进度、媒体副本或正文，不整份读取大媒体。windows 0.62.2 启用 Media Foundation／WIC 投影并直接引用既有 windows-core 0.62.2；无解码器包或浏览器依赖。


0.14.0 预览：不新增会话持久化字段。新增 runtime/control.json（实例定位、版本、PID 与 DPAPI 加密凭据）和无凭据 control.lock；正常退出移除定位文件，不保存 CLI 请求或回执。运行时回执只含有界确认信息和请求指纹，不含终端输入／读取正文。Windows ZIP 新增 ai-terminal-cli.exe、skills/ai-terminal 和双语 CLI／技能说明，清单声明 management_cli，源码身份覆盖公开技能与说明；独立技能 ZIP 有逐文件 SHA-256 清单，不含运行数据。旧 ZIP 校验保持兼容。

0.14.0-preview.2：src/control/actions.rs 与 cli/native.rs 定义原生控制命令，src/app/control/native.rs 在 App::logic 执行设置、窗口／浮窗、面板、文件／Git 只读查看、媒体及显式终端 I/O。设置完整校验并原子保存后应用，不重启 PTY。文件／Git 复用有界后台读取，返回 loading、error 与分页；媒体复用当前文档拥有的原生引擎。终端读取仅当前 viewport；输入最多 64 KiB，只有显式请求才传递，不作为状态推断来源。回执保存 SHA-256 请求指纹与无正文确认，读取响应不缓存。截图只捕获本实例主窗口，PNG 编码在后台执行，不覆盖已有文件；输出是显式请求的制品而非自动日志。能力由 instance capabilities 发现；旧管理器通过 Info 预检明确拒绝新命令。

0.15.0：Workspace 新增默认空的 session_panels 映射，以会话 UUID 保存右侧面板的 closed／files／git 枚举，不保存终端正文。旧全局偏好仅迁移到原活动会话，其他旧／新会话默认收起；加载移除孤立项，删除会话同时删除映射。正常保存、CLI 原子操作和退出快照共用同一投影。

公开技能新增 version.json，技能版本独立于软件版本，记录最低 CLI 版本、协议和源码仓库。独立技能包使用 schema 2 manifest 核对内外版本与逐文件 SHA-256，保持旧 schema 1 已发布包的校验兼容；软件包同时声明 skill_version。预览标识不代表正式发布。

question_unread 仅为当前进程内的未查看提问提醒布尔值，传入侧栏／浮窗元数据快照及 CLI 查询，不保存到 sessions.json，不存问题标题／正文。与完成未读 unread 分开；查看只清除通知，不表示已回答。

Markdown HTML 插图以源地址和声明尺寸复用内部资源 URI；不同 alt 文本和链接仍分别保留。相同引用只解码、上传一次，继续遵守 16 个图片资源和 16 百万像素上限，避免重复图标消耗后续有效图片的预算。不新增磁盘缓存或用户数据。

0.22.0：ui.pasted_image_preview 是旧配置兼容的可选布尔值，默认 false。只在已识别的原生图片粘贴入口缩放 Windows CF_BITMAP，PNG 回退读取不超过 8 MiB，源图不超过 3200 万像素，解码配额 160 MiB，当前放大预览的细节图最长边 2,560 像素，适应窗口时使用原纹理物理尺寸作为上限，Esc 释放放大纹理。不再按每会话 32 张／全局 48 张限制或淘汰已有预览；普通缩略图纹理适配至 200×116 像素内，较大图像细节保留在 CPU 内存，点击时按需上传、关闭时释放放大纹理。所有会话共享 192 MiB 预览像素预算，其中细节缓冲优先预算为 128 MiB；超出细节预算先降低新图的预览分辨率，极端内存不足时保护应用，不删除已有预览。待匹配及已绑定数据均在内存中，只记录有限的可见占位符编号及位置，不保存输入正文。原生删除、提交、会话退出或关闭开关时释放。不写磁盘、不改变剪贴板、不轮询或上传图片；原图及附件仍由 CLI 管理。 对明确粘贴的同一剪贴板序列最多三次短暂占用重试，命名身份只保留散列；待解码、待匹配、已绑定的像素缓冲均计入字节预算；解码工作区和当前放大纹理为单独临时开销。

复制图片文件的预览仅在开启设置且发生明确粘贴时读取 CF_HDROP 中的图片路径；不扫描目录或输入文本寻找文件，不保存原图、副本或路径到会话数据。单个后台解码线程的工作队列按 CF_HDROP 单次文件列表容量最多 1024 个请求，排满时延后排队，已完成的后台预览像素也计入共享字节预算；解码沿用项目图片文件的 32 MiB 输入、像素与分配限制，细节图最长边 2,560 像素。完整路径仅随未确认、已显示的预览短暂驻留内存。

0.24.0 的 Markdown 数学预览：Cargo.lock 固定 RaTeX 0.1.15 与 ratex-katex-fonts 0.1.16；assets/math-fonts/SOURCE.json 记录 20 个原始 TTF 的字节数、SHA-256、crate 修订及 OFL/MIT 原许可，不另行复制字体文件。栅格化仅在文件后台线程进行，复用 resvg，数学图片使用同一 PreparedImages URI 及释放路径，最多 64 个不同公式、单式 2,048 字节、总原文 24 KiB 和 4 百万栅格像素。非支持／超限／错误公式保留原文。代码块、文件源码及会话保存格式不变。字体库只按需读取固定中文系统字体，不扫描目录、不安装字体；SVG 外部资源解析仍禁用。打包从 Cargo metadata 核对 crate 版本和每个字体字节，归档 KaTeX-FONT-SOURCE.json、KaTeX-FONT-LICENSE.txt、KaTeX-FONT-NOTICE.txt、RaTeX-LICENSE.txt，并使新源记录计入源码身份；旧 ZIP 的回读兼容。

## 远程对话临时数据

二维码在本地绘制。扫码凭据、验证码、上下文、游标、最近 256 条去重标识与处理中的正文只用于内存连接，不写入日志、工作区或设置。iLink 输入上限 16 KiB，终端输入框另限 2 KiB。微信提问不附加编号或格式指令。状态队列不含回复。单次匹配的 hook 答复上限 64 KiB。Kimi 提交前和完成后分别最多读取末尾 512 行和 131,072 个单元格，只返回通过本轮核对的最终答复，最多 16 KiB。回复按 UTF-8 边界分为最多 8 段，每段最多 3,500 字节，超长时最后一段包含截断提示。微信和各 Agent 的历史记录策略独立生效。

各渠道的附件在匹配路由后才下载。接收时将数据流写入临时文件，按需分块解密。接收大文件需要可用临时磁盘空间。发送时从同一只读文件句柄分块读取，不在内存中复制整份文件。图片转换为临时 PNG，其他文件使用随机名称和允许的扩展名，未知后缀改为 .bin。回合结束或撤销后清理，异常退出可能残留。路由只在内存中保存，CLI 的 im status 不暴露聊天身份或凭据。限制见[集成边界](integrations.md)。

飞书、钉钉和企业微信各保存一套由桌面或 im configure --stdin 输入的机器人 ID 和 Secret。CLI 仅接收有大小限制的管道 JSON，经用户级 DPAPI 加密渠道与凭据后传输。回执只缓存请求指纹及脱敏结果。认证成功后，使用当前 Windows 用户的 DPAPI 加密渠道和凭据，在数据目录的 private/ 下原子替换 feishu.dpapi、dingtalk.dpapi 或 wecom.dpapi。可分别清除。令牌、私聊身份和会话路由不持久化。旧预览版的私聊身份字段读取时忽略，连接成功后覆盖。控制响应、日志、常规配置和会话数据不包含凭据。下载仅限 HTTPS 的指定域名，不跟随重定向。文件先检查路由，后按既有上限暂存。两枚图标来源与摘要见 assets/icons/SOURCE.json。钉钉使用 Ant Design Icons，归档随附 MIT 许可。企业微信使用官网 48×48 彩色 PNG 原件，保留品牌归属。

examples/readme_capture.rs 的 remote 和 tabs 模式使用固定示例目录、中英文合成终端文本、正式侧栏和标签组件。Release 原生截图分别展示微信与飞书共用会话和 PowerShell 测试标签，不连接 IM 账号、Agent 或模型。原样复制 PNG 并在 assets/readme/SOURCE.json 登记。
