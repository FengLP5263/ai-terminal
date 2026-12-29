# 开发与交付脚本

Claude 输入区对照（Windows）：`cargo build --offline --locked --release --bins --example terminal_probe --example agents_status_probe`。在已有可信目录运行 `terminal_probe.exe claude output/<unique-claude>`，路径指向已构建的 examples 程序；先捕获空输入区 `startup.png` 和 `startup-report.json`，再输入未提交的固定样例并捕获 `terminal.png`。普通模式沿用 CLI 当前权限方式；不发 Enter、不接受信任、不改变用户配置。`agents_status_probe.exe badges output/<unique-badges>` 另用本地样例核对黄色普通三角、灰色占位文字及 100%／146%／200% 缩放，不能代替真实模型回合；分别检查退出码、JSON 与实际 PNG。统一 Windows／POSIX 动作不变。

文件粘贴原生核查（Windows）：`cargo build --offline --locked --release --bins --example file_paste_probe` 后运行 `target/release/examples/file_paste_probe.exe output/<unique-file-paste>`。自身标准 CF_HDROP 内存经正式解析及输入编码写入真实无 profile PowerShell ReadLine 样例；覆盖多文件、空格、中文／emoji 和 UNC 路径。先截图未提交输入，再仅向该样例发回车核对 UTF-8 字节；检查 result.json、PNG、退出码及自身 PTY 回收。不改系统剪贴板、不读用户文件、不启动 Agent／模型；不将此证据冒充各 CLI 附件识别验收。统一 Windows／POSIX 动作不变。

简体中文 | [English](README.en.md)

侧栏表情悬停核查（Windows）：`cargo build --offline --locked --release --bins --example sidebar_tooltip_probe` 后运行 `target/release/examples/sidebar_tooltip_probe.exe output/<unique-sidebar-tooltips>`。正式侧栏使用固定名称、长路径、组名和状态，在 100%／114%／200% 下分别捕获展开／收起六张及顶部提示两张 PNG，另在 88% 下捕获展开与收起的分隔线悬停截图，并在 result.json 记录收起过程的原生宽度采样。核对爱心、肤色／ZWJ、旗帜、键帽、路径换行、工具栏图标尺寸和分隔线高亮。只使用自身 egui 合成悬停，不启动 PTY／Agent／模型、不读取用户配置、不注入系统输入。原生图片需目视检查，退出码需单独确认；Windows／POSIX 统一动作不变。

统一入口：Windows `scripts/windows/project.ps1 <action>`；POSIX `sh scripts/posix/project.sh <action>`。
从脚本位置定位仓库，不要求调用者当前目录。相对制品路径统一相对仓库根目录。
PowerShell 可用 Get-Help 查看完整命令头；POSIX 使用 --help。Python 要求 3.11+，可用 AI_TERMINAL_PYTHON 指定解释器。

| 动作 | Windows | POSIX 对应 | 目的 | 验证状态 |
| --- | --- | --- | --- | --- |
| governance | project.ps1 governance | project.sh governance | 文件、来源、隐私、文档和治理检查 | 2026-10-30 Windows 通过；Git Bash 相关分支通过 |
| format-check | project.ps1 format-check | project.sh format-check | cargo fmt，无源码改写 | 2026-10-30 Windows 通过；Git Bash 相关分支通过 |
| check | project.ps1 check | project.sh check | fmt + Clippy -D warnings | Windows；POSIX 原生受限 |
| test | project.ps1 test | project.sh test | Rust workspace + Python 包校验 | Windows；POSIX 原生受限 |
| coverage | project.ps1 coverage | project.sh coverage | Windows 上统计 Rust 应用源码行覆盖率 | Git Bash 委托 Windows，其他系统不支持 |
| ci | project.ps1 ci | project.sh ci | governance + check + test | 2026-10-30 Windows 通过；Git Bash 相关分支通过 |
| build | project.ps1 build | project.sh build | debug 构建 | Windows 既有实现；新入口静态检查 |
| run | project.ps1 run | project.sh run | 构建并打开交互窗口 | Windows 既有实现；本轮不重复开窗 |
| preview | project.ps1 preview | project.sh preview -GenerateOnly | 生成验收项目，并可在 Windows 构建和打开隔离窗口 | Windows 原生；数据可跨平台生成 |
| release | project.ps1 release | project.sh release | release 构建 | 2026-10-30 package 调用通过 |
| smoke | project.ps1 smoke -Release | project.sh smoke -Release | 隔离真实 PTY、合成状态、GPU 截图和回收 | 2026-10-30 Windows 通过；Git Bash 相关分支通过 |
| measure-idle | project.ps1 measure-idle -Release | project.sh measure-idle -Release | 管理器短窗口 CPU/内存测量 | 2026-10-30 Windows 通过；Git Bash 相关分支通过 |
| package | project.ps1 package | project.sh package | release + ZIP + manifest + 回读校验 | 2026-10-30 -AllowDirty 构建与回读通过 |
| verify-package | project.ps1 verify-package -Path ZIP | project.sh verify-package -Path ZIP | 跨平台只读校验，不解压／执行 | 2026-10-30 Windows 通过；Git Bash 相关分支通过 |
| verify-claude | project.ps1 verify-claude -AllowModelRequest | project.sh verify-claude -AllowModelRequest | 明确授权后一次可能计费的模型核查 | 仅帮助／拒绝未授权路径；不重跑模型 |

POSIX 静态治理和包校验原生执行 Python；format-check 可调用已配置 Rust。
Git Bash 原生动作委托同仓库的 Windows 入口。macOS/Linux 对 GUI 构建／原生测试／模型 helper 动作明确返回非零，
没有隐藏跳过或假装可用。Git Bash 检查不是 macOS/Linux 运行验收，后者仍待对应平台验证。

Windows 构建由 `build.rs` 编译程序图标资源；需 Windows SDK 的 rc.exe，自动从 PATH／SDK 定位，也可用 RC 指定编译器路径。Windows 与 Git Bash 入口均沿用 Cargo 构建，无需独立的图片工具；制品源码身份包括 build.rs 与 assets/branding。

## 参数与影响

- Action 默认 governance。-Release 为 preview、smoke 和 measure-idle 选用优化构建。后两项需事先构建。
- Label 只允许字母、数字、连字符；Profile 为真实模型 helper 的 debug/release，默认 release。
- package 默认拒绝脏工作区；-AllowDirty 仅本地验收并在 manifest 标记，不能冒充干净发行。
- package 另在 `<ZIP 同名>.release/` 生成 `ai-terminal-windows-x64-update.json`。正式发行时与干净 ZIP 同时上传到 GitHub，并将同一标签、ZIP 和更新清单镜像到 Gitee（先 ZIP 后清单），保留两个附件的文件名。verify-package 会核对同目录结构中的更新附件，历史 ZIP 仍可单独校验。
- 模型核查必须带 -AllowModelRequest；还必须有用户明确授权，不被 ci/test 调用。
- .tools/env.ps1 和 .tools/cargo-network.toml 是可选且忽略的本机配置，不含在包和提交中。
- 错误返回非零；默认检查不升级依赖、不改用户数据、不操作远端。新包在 output/packages/ 唯一目录，不覆盖运行中的预览。
- 旧 scripts/dev.ps1、smoke.ps1、measure-idle.ps1、verify-claude.py 保留为兼容实现；使用同一权限和失败边界。

Windows 的 `test` 和 `ci` 在运行 Rust 回归前先构建普通程序与辅助程序，确保干净构建目录的原生终端测试也能找到辅助程序。Git Bash 入口沿用同一流程。

## 本地验收项目

```powershell
.\scripts\windows\project.ps1 preview
.\scripts\windows\project.ps1 preview -Release
.\scripts\windows\project.ps1 preview -GenerateOnly
```

`sh scripts/posix/project.sh preview -GenerateOnly` 同样可生成数据。需要 Python、Git 和含 libx264 编码器的 FFmpeg，用于本地生成视频及图片样例。首次打开定位到样例 README。仅生成数据时仍创建独立目录，路径见 `preview.json`。

Windows 下重复运行 `project.ps1 preview` 默认复用 `output/preview-current/`。构建未变时聚焦原窗口，构建变化时在原窗口提示「重启更新」。取消保留原进程。确认会结束预览终端，保留工作区和机器人配置，并通过一次性进程管道交接微信登录。新版尝试重连已在线的渠道，请重新选择转发会话。微信登录过期或手动退出后需要重新扫码。

预览窗口标题以 `[预览 HH:MM:SS]` 开头，随后显示应用名、版本和本地日期。时间取自窗口启动时，重复打开同一运行实例会保留原时间。生成器在隔离数据目录写入 `.ai-terminal-preview`，使用 `-GenerateOnly` 后再启动也能识别。

从 README 进入《验收指南》，再打开《覆盖清单》。样例和映射以 `tests/fixtures/preview/` 为入口，资源由 `scripts/preview_project.py` 生成。可见行为有变化时同时更新用例和指南；纯协议、真实输入、Agent 和安装更新在清单中指向对应探针或实机流程。治理检查会拒绝漏列的新测试套件、原生探针和失效引用。

## Rust 行覆盖率

Windows 上用 `rustup component add llvm-tools-preview` 安装与当前工具链匹配的 LLVM 工具，再用 `cargo install cargo-llvm-cov --version 0.9.4 --locked` 安装[覆盖率工具](https://github.com/taiki-e/cargo-llvm-cov)。首次运行前执行 `cargo fetch --locked`。运行 `.\scripts\windows\project.ps1 coverage` 离线测试，查看 `output/coverage/summary.md` 中的总计和逐文件明细。该命令不上传报告。

统计 `ai-terminal` 包在 Windows 上运行单元和集成测试时，`src/` 下 LLVM 记录的已执行 Rust 行数除以可测 Rust 总行数。沿用工具默认的测试文件排除规则。同一源码文件中的内联测试可能计入。统计范围不含独立测试目录、示例、第三方依赖、vendor 补丁和 Python 脚本。

[Windows validation](https://github.com/FengLP5263/ai-terminal/actions/workflows/windows-ci.yml) 在每次运行的摘要中展示明细。仅当前 `main` 推送的验证和覆盖率任务都成功后，独立任务才会在数值变化时更新 `coverage-badge` 分支的 `coverage.json`。该分支只存放 [Shields.io 徽章数据](https://shields.io/badges/endpoint-badge)。PR、手动运行和失败的检查不会覆盖公开值。首次发布数据前徽章不可用，之后可能有缓存延迟。

## 当前 CI 边界

governance、ci 和 package 会检查根中英文更新日志是否含 Cargo 当前版本的唯一日期条目、分类与实际变更，且双语日期相同；package 将两份完整日志装入 ZIP 并计入源码摘要。Windows／POSIX 统一入口及参数不变；新增回归包含缺失翻译、错误／重复版本、日期分歧及空当前条目。

`project.ps1 ci` 可在本机独立运行。GitHub 的 Windows validation 工作流另行执行覆盖率检查。
常规 CI 不需要 GPU、模型账号或代理权限；真实 GPU smoke 和视觉验收在 Windows 交互环境单独执行。

2026-10-30 实跑：Windows ci（36 Rust + 3 Python）、原生 smoke、空闲测量、release package；
Git Bash governance/format-check。verify-package 与失败路径以最终验收记录为准；macOS/Linux runtime 未验证。


0.3.7 起 test／ci 显式执行本地 egui-winit 补丁的 paste_tests，覆盖无文本的粘贴请求；该补丁保持在 workspace 外。真实图片核查由 terminal_probe 的 codex-image／claude-image 模式完成，只插入未发送的附件。lifecycle_probe offline 使用本机动态端口的假 Responses 服务验证真实 CLI 生命周期，不消耗真实模型。


打包从 Cargo metadata 的 target_directory 读取本次 release 二进制，遵循标准 CARGO_TARGET_DIR／build.target-dir。默认构建目录的 EXE 被正在运行的预览占用时，可在当前命令环境设置 CARGO_TARGET_DIR 为另一个忽略的构建目录再执行相同 package 入口；不会覆盖已打开的程序，也不会从旧默认目录误取 EXE。


0.4.0 多窗口开发验收：先用现有工具链运行 `cargo build --offline --locked --example island_probe`，再运行 `target/debug/examples/island_probe.exe output/<unique-island-probe>`。探针只使用合成状态和自身窗口，生成中英文 PNG／JSON 后退出；与真实 Agent 回合分开记录。浮窗默认关闭，性能核查需要明确记录是否开启以及任务状态。

缩放回归另运行 `cargo build --offline --locked --example island_zoom_probe` 和 `target/debug/examples/island_zoom_probe.exe output/<unique-zoom-probe>`，核验真实原生视口在 50%、71%、100% 和 150% 下的物理尺寸、屏幕居中、垂直位置与截图；探针只读取自身窗口并使用合成会话；可附加目标显示器的物理 X 坐标来验证不同 DPI 的屏幕。

制品源码身份还包含本地 egui_glow 的 Cargo 清单、Rust 源码和 GLSL 着色器，避免遗漏图形补丁。

Git Bash 原生启动与截图核查（仅 Windows，PowerShell 或 Git Bash 均可执行）：`cargo build --offline --locked --bins --example bash_probe`，再运行 `target/debug/examples/bash_probe.exe output/<unique-bash-probe>`。探针使用真实 Git Bash、临时 HOME 与合成用户启动文件，核验目录元数据、配置／Agent 入口及 PNG 后退出；不读取真实用户配置、不启动模型。Git 缺失或验证失败会明确返回非零。缺失回退的合成测试与已安装 Git 的原生验收分开记录。

Shell 头像的原生截图核查（仅 Windows，PowerShell／Git Bash）：`cargo build --offline --locked --release --bins --example shell_switch_probe`，再运行 `target/release/examples/shell_switch_probe.exe output/<unique-shell-switch-probe>`。使用正式 App 控件和 B 图标、隔离会话与系统目录，不读取用户 profile、不启动 Agent／模型；只向自身窗口注入 CMD→PowerShell→CMD→逐层 exit 的输入，生成五张截图并正常退出。capture.json 仅说明截图已生成，必须人工确认内容、头像和正常退出，不能当作自动视觉验收。

同一探针追加 `codex-direct`：`target/release/examples/shell_switch_probe.exe output/<unique-codex-direct> codex-direct`，在当前已信任目录以绝对路径启动真实 `codex --remote unix:// -C <cwd>`，生成 Shell／Codex 两张正式界面截图。不发送模型提示、不确认信任或 hook、不停止共享后台；结束只回收自己的终端。POSIX 原生限制不变，没有新增 project 动作。

侧栏溢出与滚动条截图（仅 Windows，PowerShell／Git Bash）：`cargo build --offline --locked --release --bins --example workspace_probe`，再运行 `target/release/examples/workspace_probe.exe output/<unique-sidebar-probe> 1160 many`。many 模式生成 30 个合成会话，在展开、缩放和收起后滚动并悬停滚动条，写出 PNG／JSON；仅使用自身的 ANSI 样例 PTY，不启动 Agent 或模型。检查滚动条保持细窄、不遮挡头像，并核对正常退出。

全屏滚轮／拖选截图（仅 Windows）：`cargo build --offline --locked --release --example scroll_probe`，再用 `rustc --edition=2024 --crate-name mouse_console tests/fixtures/mouse_console.rs -o output/mouse-console.exe` 构建本地样例，运行 `target/release/examples/scroll_probe.exe output/mouse-console.exe output/<unique-selection-probe>`。检查上下翻页、普通左键拖选的高亮及连接说明截图和正常退出；复制行为由 `tests/terminal_interaction.rs` 的真实 ConPTY 回归覆盖。原生探针只向自身窗口输入，不写系统剪贴板、不启动 Agent 或模型。

Windows 兼容性探针：先运行 `cargo build --offline --locked --release --bins --example composer_probe --example titlebar_probe --example discovery_probe`，并用前述 rustc 命令准备 output/mouse-console.exe。分别执行 `target/release/examples/composer_probe.exe output/mouse-console.exe output/<unique-composer-probe>`、`target/release/examples/titlebar_probe.exe output/<unique-titlebar-probe>` 和 `target/release/examples/discovery_probe.exe output/<unique-discovery-probe>`。前两项只使用自身窗口／本地样例，后一项只执行已安装 CLI 的 --version；核对 JSON、PNG 和退出码，Windows 10／11 的结果分开记录。构建会准备固定的原生控制台组件；不能只复制探针 EXE 到另一设备。

浮窗跨屏／DPI 核查（至少两块真实显示器）：cargo build --offline --locked --release --example island_move_probe，然后运行 target/release/examples/island_move_probe.exe output/unique-island-move。探针只移动自身浮窗，在 71%、142%、200% 等缩放下检查原生客户区尺寸并生成逐阶段 PNG／JSON；没有第二屏时明确失败，不操作用户窗口、不启动 Agent 或模型。截图仍需人工查看；原因与 Codex 代理入口边界见 [界面渲染](../docs/ui-rendering.md)。
真实 Claude 手动模式：在已有可信目录运行 terminal_probe.exe claude-manual output/unique-manual-probe，路径指向已构建的 examples 程序。只为本次 CLI 添加 --permission-mode default，不改变用户偏好、不提交模型请求。探针缺少截图或结果时非零退出；信任提示不能当作成功。

收起侧栏临界布局：cargo build --offline --locked --example workspace_probe，再运行 target/debug/examples/workspace_probe.exe output/unique-sidebar-threshold 900 threshold。使用七个合成会话与独立样例 PTY，在正常大小、缩放和重设窗口尺寸后连续比较多帧会话区域，生成三张 PNG 与 stability_checks 计数；布局抽动会使探针失败。普通 many 模式仍用于长列表滚动条截图，不代替临界布局检查。

preview.3 的 island_move_probe 另检查原生移动开始／结束通知、移动后多帧位置保持与异常客户区尺寸恢复。通知和程序化跨屏分别执行，不模拟系统鼠标模态循环；结果 JSON 的 physical_mouse_drag 为 false，实际鼠标跨屏仍需独立验收。

preview.4 跨屏探针沿用上述命令，同时移动自己的主窗口与浮窗，原生移动状态覆盖 DPI 切换，保存 main-*.png／move-*.png 和 dpi_trace。检查建议／实际矩形误差、递归深度、移动期间尺寸修正延迟和重复跨屏尺寸稳定。physical_mouse_drag 仍为 false；真实鼠标模态拖动另行验收。本地 winit 的构建源码／嵌入资产已计入制品源码身份及依赖许可证清单。

README 公开截图（仅 Windows；PowerShell／Git Bash）：

```powershell
cargo build --offline --locked --release --example readme_capture --example island_probe
target/release/examples/readme_capture.exe output/<unique-workspace-zh> zh
target/release/examples/readme_capture.exe output/<unique-workspace-en> en
target/release/examples/readme_capture.exe output/<unique-remote-zh> zh remote
target/release/examples/readme_capture.exe output/<unique-remote-en> en remote
target/release/examples/readme_capture.exe output/<unique-tabs-zh> zh tabs
target/release/examples/readme_capture.exe output/<unique-tabs-en> en tabs
target/release/examples/readme_capture.exe output/<unique-history-zh> zh history
target/release/examples/readme_capture.exe output/<unique-history-en> en history
target/release/examples/readme_capture.exe output/<unique-diff-zh> zh diff
target/release/examples/readme_capture.exe output/<unique-diff-en> en diff
target/release/examples/readme_capture.exe output/<unique-files-zh> zh files
target/release/examples/readme_capture.exe output/<unique-files-en> en files
target/release/examples/island_probe.exe output/<unique-floating>
```

每次使用全新目录；`readme_capture <output> [zh|en] [history|diff|files]` 默认显示“更改”，第三参数切换“提交历史”、只读文件差异或项目文件树，只向自己的 egui 输入合成点击以展开样例提交；四种模式都输出 workspace.png。复用正式侧栏、字体、顶部摘要、文件／Git 共用面板和终端组件，仅用固定文本、示例目录及合成 Git／任务状态，不查询用户仓库。`island_probe` 生成中英文浮窗与设置截图。两者不启动 Agent／模型或读取用户 profile，只管理自身窗口和 PTY。核对退出码、result.json、自身 PTY 回收、实际 PNG 和隐私后，将两套 workspace.png、历史模式 workspace.png 及 island-zh.png／island-en.png 原样复制到 assets/readme 对应的 workspace、git-history、git-diff、project-files 与 floating 中英文文件，更新 SOURCE.json 的版本、来源、尺寸与 SHA-256。展示样例不能代替真实 Git 或 Agent 验收。

Codex 原生状态／总览与模式图标（仅 Windows）：构建 `cargo build --offline --locked --release --bins --example agents_status_probe`。在已有可信目录运行 `target/release/examples/agents_status_probe.exe codex output/<unique-agents-probe>`，只发送左箭头进入 agents 总览和 Esc 返回，生成三张 PNG 与有限状态 JSON；不发送提示词、不接受项目／hook 信任、不停止用户共享后台。`target/release/examples/agents_status_probe.exe badges output/<unique-badge-probe>` 使用固定 PowerShell 文本，生成 100%／146%／200% 的相邻三角／暂停／emoji 截图。检查 JSON、退出码及实际图像；启动导航不是模型回合。POSIX 原生限制与既有入口一致，没有新增 project 动作。

侧栏拖动及失败未读截图（仅 Windows，PowerShell／Git Bash）：`cargo build --offline --locked --release --example sidebar_drag_probe`，再运行 `target/release/examples/sidebar_drag_probe.exe output/<unique-sidebar-drag-probe>`。正式侧栏和浮窗组件、标准 B 图标、固定示例目录；生成展开／收起的未读、已读、拖动卡片和松手排序共八张原生 PNG 及 result.json。只向探针自身 egui 发送合成输入，不启动 PTY、Agent 或模型，不读用户配置、不注入系统鼠标。核对进程退出码、抓取点、卡片让位与红点清除，截图完成不替代视觉检查。

Qoder CN 启动／合成状态截图（仅 Windows，PowerShell／Git Bash）：`cargo build --offline --locked --release --bins --example qoder_cn_probe`；`target/release/examples/qoder_cn_probe.exe output/<unique-qoder-fixture> fixture` 生成十一种状态图；省略 fixture 时仅启动已安装的 Qoder CN 并截图，不输入提示或确认信任。默认模式使用当前目录；请在已有可信目录执行。result.json 分别记录 synthetic、hook_connected、事件名称及未发送模型请求，必须核对退出码和实际画面。

package 另将图标来源清单和可获得的原始许可复制到 ZIP 的 agent-icons/，并附带双语 THIRD_PARTY_NOTICES；品牌资产按来源分别声明，不统一套用 Lobe MIT。Windows／POSIX 的统一入口和参数不变。

0.4.7 新增已安装 CLI 的原生启动核查：先构建 `cargo build --offline --locked --release --bins --example shell_switch_probe`，再分别执行 `target/release/examples/shell_switch_probe.exe output/<unique-cli-probe> kimi`（末项也可为 `zcode`、`traecli`、`agy`）。仅输入启动命令，聚焦终端空白区后发送 Esc／Ctrl+C，不提交提示或接受信任；人工检查三张截图中的头像、等待任务通知及返回 Shell，记录实际发行版。README 头像由 `cargo build --offline --locked --release --example agent_icons_capture` 和 `target/release/examples/agent_icons_capture.exe output/<unique-agent-icons>` 生成；无 PTY、Agent 或模型，复用正式头像组件及 B 程序图标。核查七枚 PNG 后原样复制到 assets/readme 并更新 SOURCE.json。均仅支持 Windows 原生运行，没有新增 project 动作或参数。

0.4.8 预览 README 截图：Release 构建 `readme_capture` 后分别运行 `target/release/examples/readme_capture.exe output/readme-zh` 和 `target/release/examples/readme_capture.exe output/readme-en en`，每次使用全新目录；英文模式同时切换控件、名称及终端合成文本。`island_probe` 一次生成六种 Agent 的中英文浮窗；检查退出码、result.json 和四张实际 PNG 后原样复制到 assets/readme 并更新 SOURCE.json。不是模型验收。

原生浮窗提示核查（Windows）：`cargo build --offline --locked --release --example island_hint_probe` 后运行 `target/release/examples/island_hint_probe.exe output/<unique-hint-probe>`。探针只向自己的 egui 窗口输入合成悬停，在 100%／142%／200% 缩放检查完整中英文提示超出胶囊、长名称换行、归属窗口、无激活、鼠标穿透和离开隐藏；生成原生提示 PNG、hook 进行中状态截图与 JSON，不启动 Agent／模型、不操作用户窗口。探针会在独立伙伴、带动效的分组和默认 CMD、PowerShell 头像之间切换，并在桌面上比对独立提示的底色和文字像素。它从指针移入开始计时，读取原生窗口中第二个成员的实际颜色和窗口位置，将首次展开、切组和切回的耗时写入 JSON，再截图核对文字。位置纯函数另覆盖负坐标显示器与工作区边缘。截图需人工检查，合成 hook 状态不等于真实模型请求。

0.4.9：qoder_cn_probe fixture 扩展为 11 张状态图，覆盖自动审批、真实问题、手动等待、工具失败后恢复与迟到通知。island_hint_probe 使用实际 egui 提示视口截图，检查爱心／ZWJ 彩色 emoji、窗口归属、无激活、穿透及离开隐藏。`cargo build --offline --locked --release --example typography_probe` 后运行 `target/release/examples/typography_probe.exe output/<unique-typography-probe>`，用真实 PowerShell ConPTY 固定样例检查 100%／103%／110%／150%／200% 下的中英文、彩色 emoji 与灰色输入区黑色宽字符光标；不启动 Agent／模型或读取用户 profile。terminal_interaction 分别验证普通与私有光标查询，以及中文宽字符的背景／光标／反色字形顺序。原生图片逐张验收，不能仅以回归计数证明观感。

Qoder 已信任目录输入核查：`target/release/examples/qoder_cn_probe.exe output/<unique-qoder-input> input`。仅输入固定未提交标记、100%／103%／110% 缩放及一次 Ctrl+C 后重新输入，生成四张原生图与可见性记录；绝不发送 Enter 或确认信任，不能冒充真实任务完成验收。

字体对比：`typography_probe output/<unique-font-check> compare` 打开交互窗口，分别切换三种英文／中文字体及缩放；不保存选择、不改用户工作区。自动截图用第二参数 `hack`／`consolas`／`cascadia`，第三参数可选 `yahei`／`dengxian`（默认微软雅黑 UI），自动捕获六档比例。候选系统字体须已安装；缺少时不能把回退字形冒充该字体。正式 App 仍使用 appearance.rs 默认字体和 0.4.8 原生参数。

0.4.9-preview.3 默认内嵌 Cascadia Mono 四种静态字形，中文用系统 Microsoft YaHei UI；不重新启用 preview.1 的 GDI classic 拟合。package 核对 assets/fonts/SOURCE.json 的全部字节与哈希，并复制原始 Cascadia OFL 和字体来源；verify-package 保留旧包兼容，新包声明 fonts 元数据时要求完整来源与许可。Windows／POSIX 入口和参数不变。

Qoder 尺寸诊断：构建 qoder_cn_probe 后运行 `target/release/examples/qoder_cn_probe.exe output/<unique-qoder-trace> trace <isolated-directory>`。只启动一次 CLI，在 103% 下程序化调整四次窗口并记录最多 128 项行列／布局元数据和四张截图；不输入提示、不接受信任。目录信任页或鉴权页与真实模型任务分开记录。

Windows 瞬时错绘核查：`cargo build --offline --locked --release --example render_update_probe`，随后运行 `target/release/examples/render_update_probe.exe output/<unique-render-update> 1.03 48`。可选参数为缩放（0.5–2.5）与 8–512 次截图比较；该探针检查单窗口固定表格；多窗口和悬停提示由 island_hint_probe 单独核查。两个本地 PowerShell 固定样例分别提供文件表格与变换字号的字形区域，不启动 Agent／模型、不读取用户 profile。比较固定表格的逐帧像素和可见网格哈希，保存基线、阶段图、首个异常和 JSON；超时或任何像素／网格差异均失败。根窗口大小按所选缩放创建，大比例可能超过屏幕，截图来自自身 GPU 帧缓冲区。正式 App 不增加轮询或空闲重绘。

## Windows 安装版（0.4.10 预览）

```powershell
.\scripts\windows\project.ps1 installer -AllowDirty
.\scripts\windows\project.ps1 installer -Path output/packages/<package>.zip -Acceptance -AcceptanceId <unique-id> -AllowDirty
.\scripts\windows\project.ps1 verify-installer -Path output/installers/<build>/<setup>.json
.\scripts\windows\project.ps1 installer-smoke -Path output/installers/<new>/<setup>.json -Previous output/installers/<old>/<setup>.json
```

POSIX 对应动作与参数相同；`verify-installer` 可跨平台只读运行，其他安装动作仅支持 Windows／Git Bash。`installer` 不带 `-Path` 时先调用既有 ZIP 构建。正式包拒绝脏源码／脏 ZIP；本地预览显式 `-AllowDirty`。`-Acceptance` 使用独立的验收身份，两个版本配合同一个 `-AcceptanceId`（6–64 个小写字母／数字／连字符）。原生验收拒绝普通安装包，首次安装、升级、占用阻止与卸载只处理该测试自己的文件和注册表；额外文件与会话数据保留。

构建依赖固定 NSIS 3.13 官方 ZIP：从 [NSIS 官方下载](https://nsis.sourceforge.io/Download) 获取 `nsis-3.13.zip`，完整解压到忽略的 `.tools/nsis/`（编译器位于 `.tools/nsis/nsis-3.13/makensis.exe`），或以 `AI_TERMINAL_NSIS` 指定同一解压树的编译器。构建前核对 `scripts/installer/TOOLCHAIN.json` 的归档和完整文件树 SHA-256；不自动下载或安装工具，不执行用户 NSIS 配置。原始许可见 `scripts/installer/NSIS-LICENSE.txt`，源代码地址记录在 TOOLCHAIN.json。编译工具留在开发设备，用户无需安装它。

安装版生成 EXE、`.sha256` 和 `.json`；EXE 校验不等于签名或实际安装验收。源清单记录 ZIP／安装脚本／编译器身份及预览状态，不包含个人路径。程序与测试边界见 [安装与字体说明](../docs/installation.md)。

字体原生截图：未指定字体时使用正式默认 JetBrains Mono。构建 `typography_probe` 后，以 `cascadia`、`hack`、`consolas`、`courier_new`、`jetbrains_mono` 作为第二参数，分别捕获 100%／103%／110%／114%／150%／200%，样例对照紧邻字符和带空格的圈号。第四参数可用 `settings-zh`／`settings-en`（第三参数使用 `default`）捕获正式设置控件。缺失字体明确失败，不冒充回退字体。截图需目视验收，样例仅含本地固定文本。

会话配色截图：`cargo build --offline --locked --release --example session_color_probe`，然后运行 `target/release/examples/session_color_probe.exe output/<unique-session-colors>`；捕获正式色盘与侧栏的选中／悬停／无颜色／收起状态，覆盖 100%／103%／200%。只使用固定会话和合成指针，不操作用户窗口或启动 Agent；结果 JSON、PNG 及退出码都需核查。

## Git 面板原生核查

```powershell
cargo build --offline --locked --release --example git_probe
target/release/examples/git_probe.exe output/<unique-git-probe>
```

在 Git for Windows 已安装的 Windows 设备运行；Git Bash 可执行相同命令，macOS/Linux 原生构建不支持。使用新建隔离样例仓库、正式 Git 组件和自身真实 PowerShell PTY，生成 12 张中英文、100%／103%／114%／200% 更改／历史／收起截图，含实际点击展开文件与中英文悬停详情，含 JetBrains Mono 与 Hack 字体继承及 result.json，核对统计与 PTY PID。仅向自身 egui 输入合成指针，不注入系统鼠标或改写剪贴板；复制完整 ID 由 git_panel 的输出命令回归验证。正常退出和实际截图均须检查，不调用模型、不操作用户终端或仓库。

Git preview.2 沿用上述 git_probe 命令，提交样例含 Markdown、JSON、配置、PowerShell 与媒体文件；检查文件图标分类、展开列表与注释左对齐及读取按钮不新增行。静态布局／限频由 git_panel、git_repository 与 watch 模块回归覆盖。

终端历史条原生截图（仅 Windows；PowerShell／Git Bash）：`cargo build --offline --locked --release --example history_probe` 后运行 `target/release/examples/history_probe.exe output/<unique-history-probe>`。真实无 profile PowerShell 固定输出、自身 egui 拖动输入，生成 100%／103%／200% 顶部／中间／底部九张 PNG，核对位置与同一 PTY。不操作用户窗口，不启动 Agent／模型。git_probe 增至 16 图，增加点击提交文件后的中英文和多档缩放差异截图。核对正常退出、自身 PTY 回收并人工检查图片。Windows/POSIX 统一入口和参数不变，macOS/Linux 原生动作仍明确不支持。

git_probe 的 20 图沿用既有运行命令，追加 settings.json 与 history.md 的中英文、多档缩放文件阅读截图，核对原始 @@／模式不占正文、关键词区分与缩进线。语法资源来自锁定 Syntect crate，构建时需要依赖缓存；运行时不访问网络或读取项目语法脚本。Windows/POSIX 统一入口与参数不变。

git_probe 的 JSON 样例现带 UTF-8 BOM 与正常中文；沿用现有命令与 20 图数量，核对 UTF-8 文字正确、当前文件灰底／细标记在指针离开后保持。编码错误与历史原数据已损坏分别记录，不把自动猜测替换当作源码还原。

0.7.0-preview.5 的 git_probe 继续使用上述命令，生成 22 张图；Markdown 表格的彩色 emoji 与文本变体在 100%／103%／114%／200% 及 JetBrains Mono／Hack 下复用正式文件视图。仅使用自建仓库和自身 PTY，截图完成后检查正常退出及进程回收。

0.7.0-preview.6 的 git_probe 沿用同一命令生成 26 张图，追加“更改”文件点击及只读新增／修改／二进制视图，核对未跟踪标签、当前文件标记、字体与多档缩放；命令及入口参数不变。

独立浮窗缩放原生核查：`cargo build --offline --locked --release --bins --example floating_scale_probe --example island_probe --example island_hint_probe`，随后运行 `target/release/examples/floating_scale_probe.exe output/<unique-independent-scale>`。生成六组主窗口／浮窗／提示的 18 张图，检查原生尺寸、提示大小、缩放后头像点击与非仓库标题栏；只使用合成元数据和自身 egui 输入，无 PTY、模型或系统输入注入。island_probe 测量动效中松开鼠标到可见主窗口首次绘制目标会话的时间，并检查最小化恢复和关闭／重开。island_probe 另向自身浮窗施加原生隐藏、最小化、取消置顶、完全移出屏幕、仅剩一像素可见、拖动被取消和模拟唤醒通知（仅发给探针，不切换系统电源状态），核对在同一 HWND 上恢复位置与可见性，输出 island-recovered.png、各场景耗时、diagnostics/floating.log 与报告中的 floating_window 快照。island_hint_probe 验证长提示。命令入口和参数不变，原生动作仅支持 Windows。

语法原生核查（仅 Windows）：`cargo build --offline --locked --release --example git_syntax_probe` 后运行 `target/release/examples/git_syntax_probe.exe output/<unique-syntax-probe>`，用正式只读组件生成 16 类样例、两档比例的 32 张图；不执行脚本或模型。维护语法依赖时，`cargo run --offline --locked --example git_syntax_probe -- --export-notices assets/syntaxes/LICENSES.json` 仅导出锁定语法和 Catppuccin 主题的上游许可、不启动 GUI，随后更新 SOURCE.json 的版本、Cargo 校验值和文件摘要。包还记录 Qoder Dark 主题和原始扩展清单的 SHA-256，并包含相应 MIT 许可。Windows／POSIX package／verify-package 自动携带和核验这些声明。

设置原生核查（Windows）：`cargo build --offline --locked --release --example settings_probe --example floating_scale_probe`，分别运行 `target/release/examples/settings_probe.exe output/<unique-forms>` 与 `target/release/examples/floating_scale_probe.exe output/<unique-pixels>`。前者生成 14 张中英文截图，覆盖宽窄窗口、黑白胶囊开关、Git 差异视图设置和确认框；后者生成 18 张独立缩放图并记录根窗口同尺寸参考头像，用于像素对照。不执行用户任务、修改真实工作区或调用模型；现有 Windows／POSIX 动作参数不变。

Windows 原生设置入口：`ai-terminal.exe --settings`；可组合 `--data-dir <目录>` 用于隔离预览。现有 Windows／POSIX project 动作及参数不变；POSIX 非 Windows 平台仍明确拒绝原生 GUI 动作。

构建文件探针后，运行 `target/release/examples/project_files_probe.exe output/<unique-html> html`。检查第 31 至 34 张截图，依次核对停止后的静态页面、133% 英文文件菜单、源码、外部打开提示。换用新目录和 `interactive` 参数检查第 35 张的源码提示。两项提示均应显示在按钮上方。父窗口截图不含原生子窗口，探针单独断言 WebView2 同时可见。用 `cargo test --locked --offline --lib webview -- --ignored --test-threads=1` 验证导航、本地资源与默认跨源加载的回环服务。

Windows PDF 与密集 JSON 核查。构建下方文件探针后，运行 `target/release/examples/project_files_probe.exe output/<unique-pdf> pdf`。检查第 28 至 30 张截图中的 PDF 首页、133% 缩放下的横版第二页，以及密集字符串和闭合括号的配色。

在 Windows 上运行 `target/release/examples/project_files_probe.exe output/<unique-json> json`。检查第 36 张截图的格式化预览与折叠箭头、第 37 张截图在 125% 缩放时的源码换行与单一行号。可在末尾追加本地单行 JSON 样例路径，探针会将副本放进隔离项目。

项目文件原生核查（Windows）：`cargo build --offline --locked --release --bins --example project_files_probe` 后运行 `target/release/examples/project_files_probe.exe output/<unique-project-files>`。使用正式文件树／共享面板／文件正文和自建样例，生成中英、多档缩放、异常文件、透明 PNG、JPEG、SVG、Markdown 表格／代码／插图、大文本下一页及文件搜索的截图；一个真实无 profile PowerShell PTY 在查看期间保持身份，探针 Job 仅回收自身进程。不读用户配置、不执行样例代码或模型。既有 Windows／POSIX 动作与参数不变，非 Windows 原生动作仍明确失败。 末尾加 `copy` 可单独采集 Markdown 代码块复制后的画面，并在探针内核对复制内容，保留系统剪贴板。末尾加 `search` 可单独核查文件搜索，用键盘触发工具栏按钮展开并聚焦输入框，再搜索并截图。加 `comments` 可采集 133% 缩放下 Python、TypeScript 的注释和文档配色，以及滚动后 Markdown 源码的长行折行、带原行号的固定标题和折叠栏。加 `edit` 可在 133% 缩放下核对隔离 JSON 样例的语法配色、光标行底纹与打开的标签，折叠嵌套代码块的实际显示，以及修改后关闭标签时的保存确认。加 `exit` 可采集含未保存文件时退出应用的确认弹窗。 项目文件标签页核查沿用 project_files_probe，可在输出路径后加 tabs 单独采集居中的压缩包提示、多个文件标签和搜索结果，其中 114% 的标签页画面会悬停「全部收起」。运行 cargo test --offline --locked --test project_files measures_file_search_latency -- --ignored --nocapture 可在隔离的 6,400 文件样例上测量首次查询和连续查询耗时。

0.9.0 README 的 `files` 模式仅在自己的输出目录建立固定示例文件，复用正式文件树和只读正文组件；对外顶部路径固定为示例，不读取用户项目。核对两套 project-files 原生 PNG、当前文件标记、文件夹图标、语法颜色、缩进与 emoji 后原样复制并记录摘要。

0.9.1-preview.3 包内新增原始 Seti 文件图标字体的 MIT 许可 `Seti-LICENSE.txt`；font_notices 校验来源中所有文件的摘要，并把该许可纳入 manifest 的 fonts.licenses，ZIP 回读要求完整。Windows／POSIX 动作与参数不变。

文件图标原生核查（Windows）：构建 `cargo build --offline --locked --release --example file_icons_probe`，运行 `target/release/examples/file_icons_probe.exe output/<unique-file-icons>`。使用正式 Seti 映射和字体，按 JetBrains Mono／Hack／Cascadia Mono 与 100%／133%／200% 捕获三张 36 类型图标矩阵，核对 Python／HTML 等形状、配色、对齐和缩放清晰度。固定文件名，不启动 PTY／Agent／模型、不读用户配置；正常退出、result.json 与原生 PNG 都需核查。readme_capture 的 files／history 模式另验证正式文件树与 Git 行的共享映射。

当前版本使用相同的图标探针命令检视 Qoder IDE 内置的 AIcoding Seti 字形与原主题配色。制品打包核对源字体、运行时字体、主题及语言映射的数据摘要，并在 ZIP 内保留 `FILE-ICONS-SOURCE.json`、`Seti-VSCode-LICENSE.txt`、`Qoder-Seti-ThirdPartyNotices.txt` 和标注 MIT 的扩展原始清单 `Qoder-Seti-extension.json`。

0.9.1-preview.4 的 file_icons_probe 使用相同命令生成 Tabler 描边图标矩阵；readme_capture files／history／diff 核对标题左对齐、各文件视图一致性及 Git→项目→状态→缩放的顺序。SVG／MIT 原文与来源按 assets/file-icons/SOURCE.json 核验，ZIP 包含 FILE-ICONS-SOURCE.json 和 Tabler-Icons-LICENSE.txt。Windows／POSIX 动作与参数不变。

浮窗背景透明度核查：`cargo build --offline --locked --release --example floating_opacity_probe`，随后 `target/release/examples/floating_opacity_probe.exe output/<unique-opacity-check>`。输出中英文设置、100%／50%／20% 不透明度及桌面合成的 12 张原生 PNG；result.json 同时核对底板 alpha、白色参照上的真实桌面 RGB、头像颜色、合成重建恢复、HWND／位置／尺寸不变，以及最透明状态下合成点击生效。仅创建自身窗口，不启动 PTY／Agent、不注入系统输入。

0.10.0-preview.3 沿用 floating_opacity_probe 命令和 12 张截图，在 136% 比例下补查灰色底板、圆角逐像素合成及窗外 16 像素无系统描边／阴影。readme_capture files 使用自建 Git 仓库展示淡化的忽略文件及文件夹，不能代替真实用户仓库验收。

0.10.0-preview.5 沿用 settings_probe 的命令，现生成 14 张原生 PNG，包含中英文确认框及 133%／150% 退出确认；只绘制样例，不结束真实会话。

会话分组原生核查：`cargo build --offline --locked --release --example session_groups_probe`，然后运行 `target/release/examples/session_groups_probe.exe output/<unique-session-groups>`。探针只使用自身样例元数据和 egui 合成输入，在 100%／142%／200% 核对宽／窄及收起侧栏工牌、首位中性分隔线、浮窗代表头像与数量、跨窗口悬停、成员点击、非激活／可点击窗口属性及移出关闭，输出十二张原生 PNG 和 result.json；不注入系统输入、不启动 Agent／模型。真实 ConPTY 身份和逐成员未读另由 App 回归覆盖。此探针仅支持 Windows，POSIX 原生动作明确失败。

README 的会话分组菜单使用同一探针的 `readme-groups` 模式，输出 100% 比例的中英文截图。头像菜单核查沿用同一探针。在输出目录后追加 `avatars`，生成六张不同缩放和语言的头像菜单截图，并检查选中头像是否发出会话操作。改为 `avatar-reactions` 可按 24 帧每秒记录六款伙伴的表情和头部动作。

分组菜单原生核查：`cargo build --offline --locked --release --example session_group_menu_probe` 后运行 `target/release/examples/session_group_menu_probe.exe output/<unique-group-menus>`，以正式侧栏右键菜单生成 100%／133%／200% 中英文六张侧栏及两张顶部提示原生 PNG。检查主菜单及子菜单命令单行、统一宽度和长组名省略；仅自身样例和 egui 合成输入，不启动 PTY／Agent，不注入系统输入；仅支持 Windows。

工牌／边框沿用 session_groups_probe 命令，输出十二张图，包含两组工牌、首位中性分隔、190 点与收起侧栏及边框开／关。边框原生像素比较只允许边缘改变，同时核对同一 HWND、位置及尺寸。floating_opacity_probe 关闭边框以独立检查透明度、圆角及桌面合成。

0.11.0-preview.4 沿用分组与菜单探针命令，工牌为白底黑字、无主协调标记。floating_opacity_probe 增至十五张图，新增 100% 背景透明与该状态下的头像点击；仍检查自身原生窗口、桌面合成、圆角和不透明头像，不调用模型或注入系统输入。

0.11.0 分组截图：`target/release/examples/session_groups_probe.exe output/<unique-groups-zh>` 使用中文样例；追加 `en` 生成全英文样例。每次仍执行全部十二张图与交互核查；README 只选用首组的 case-0-members.png，保留原始 PNG。readme_capture 的各模式使用同一固定研发队伍展示侧栏工牌，不读取用户分组。

Git 规模原生核查（Windows）：`cargo build --offline --locked --release --bins --example git_count_probe` 后运行 `target/release/examples/git_count_probe.exe output/<unique-git-counts>`。四张正式组件图覆盖累计 15 MB 未跟踪文本、10,001 个新文件及独占锁前后；行数均不包含未跟踪正文，锁不触发遗漏。自身单个 PowerShell PTY 保持身份，不发模型请求或改用户项目。离线测试另覆盖已跟踪净差异、无 HEAD 的暂存区和列表虚拟化；原生示例仅支持 Windows。

0.12.0 README 图：readme_capture 的第四参数支持 files／history／diff／markdown／image，第二参数为独立 output 目录，第三参数为 zh／en。新增 Markdown 与图片模式只在自身目录创建固定双语文档及透明 PNG，使用正式只读组件，主界面仍显示固定示例路径；不读用户项目或调用模型。公开图保持原始 PNG 字节，并在 assets/readme/SOURCE.json 逐文件记录版本、语言、尺寸与摘要。

Qoder 国际版启动：构建 `cargo build --offline --locked --release --bins --example qoder_cn_probe`，运行 `target/release/examples/qoder_cn_probe.exe output/<unique-qoder> qoder <isolated-directory>`。只启动已安装的 qodercli，不发送提示、不登录或确认信任；核对共享头像，真实 hook 连接另行记录。tests/qoder.rs、App 状态归约及 PowerShell／CMD／Git Bash 伪 CLI 覆盖独立身份、恢复、只报告状态的 hook 及显式设置保留。

原生媒体核查：构建 `cargo build --offline --locked --release --example media_probe`；在唯一 output 目录用本地样例生成器（如已安装 ffmpeg）生成六秒 WAV 和四秒 H.264 MP4，分别命名 `音频 😀.wav` 和 `视频 #1.mp4`；运行 `target/release/examples/media_probe.exe output/<unique-media>`。复用正式播放器，静音核对初始暂停、播放推进、暂停、跳转、播放结束、释放及不支持内容；核对 result.json 和三张原生 PNG。仅生成样例，不读用户媒体、不联网、不启动 Agent 或请求模型。tests/media_playback.rs 另覆盖不读正文的大文件分派及本地路径转义。


## 管理 CLI 与技能

受管会话内运行 `ai-terminal-cli im current --json`。用户要求回传且 `can_send_file=true` 时，把返回的 `turn_id` 代入 `ai-terminal-cli im send-file "reports/示例.txt" --turn TURN_ID --json`。核对 `sent`，或用 `im delivery DELIVERY_ID` 查询。兼容命令 `im attachment` 仅生成链接。

build/release 同时构建 ai-terminal.exe、ai-terminal-hook.exe 和控制台 ai-terminal-cli.exe。产品 CLI 见[命令文档](../docs/cli.md)，不向用户／系统 PATH 写入配置。

```powershell
.\scripts\windows\project.ps1 skill-package
.\scripts\windows\project.ps1 verify-skills -Path output/skills/<包名>.zip
cargo build --offline --locked --release --bins --example cli_probe
target/release/examples/cli_probe.exe output/<全新目录>
```

POSIX 同名 skill-package／verify-skills 动作可跨平台执行，原生 CLI／GUI 仍只支持 Windows。cli_probe 在独立目录中暂存本次二进制，以真实 CLI 子进程调用正式 App：覆盖远程目标列表、离线绑定拒绝、附件标记、团队预演／提交、重复回执、版本冲突、最小化后台修改、Agent shim 启动与调用者身份、强关确认和自身进程回收，追加原生设置、浮窗透明度、文件分页／Markdown／图片、合成静音 WAV 播放和Git 查询与按块暂存、取消暂存、还原和过期版本拒绝、显式测试输入与停止／重启，生成三张原生 PNG 与 result.json。Agent 为本地替身，不执行模型、用户 profile 或系统输入。完整 Windows ZIP 携带 CLI、公开技能与双语使用文档；旧格式 ZIP 校验兼容保留。

0.15.0 的 cli_probe 还校验恢复参数和准确对话 ID、文件／Git 面板跨会话独立及原 PTY 保留，增加 session-back-git.png 和 session-leader-files.png。 同一数据目录的原生二次启动覆盖最小化窗口恢复、原实例和 PTY PID 不变。独立 Skill 使用自己的 version.json 和 schema 2 manifest，最低 CLI 版本与构建时软件版本分开记录；旧已发布技能包继续可校验。

cli_probe 的 Agent 替身还发送明确的 working → blocked/question，校验 waiting 与黄色截图；不将它写成真实 Codex 模型提问已验收。

异步提问阶段增加 async-question-unread.png：后台替身以明确 OSC9 Question 通知设置独立未读标记，保持 working；查看后清除标记但不停止工作，再验证阻塞等待。与 Codex 是否选择 OSC9 后端的用户设置分开验证。

多媒体预览的 media_probe 还验证标准控件的实际点击、静音恢复和结束后重播，生成宽／窄音频及视频共四张布局图，以及不支持文件截图；只向自身 egui 窗口注入合成输入，播放保持静音。图片布局回归在 project_ui 中检查实际纹理的居中与缩放。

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

图片粘贴预览的原生核查（Windows）：在项目工具链下运行 cargo build --offline --locked --release --bins --example pasted_images_probe，随后运行 target/release/examples/pasted_images_probe.exe output/<unique-pasted-images>。追加参数 many 可将 14 个样例扩展至 96 个，qodercn-yolo 使用三个样例核对星号提示符与 YOLO 输入区，detail 使用 1920×1080 的细节样例。探针按 Esc 退出放大预览。只用合成 PNG 文件、正式后台图片文件解码、自身 PowerShell ConPTY 模拟原生占位符与自身 egui 点击，捕获关闭、开启、放大和设置四图并核对 result.json、退出码、PTY 回收；不读取或改写剪贴板、不启动 Agent 或模型。

### 会话安全与长时间运行核查（Windows）

先构建 `cargo build --offline --locked --release --bins --example reliability_probe`，再运行 `target/release/examples/reliability_probe.exe output/reliability-short 90 12`。完整 8 小时核查使用新目录和参数 `28800 12`（允许 20–86400 秒、4–20 个会话）。每轮交替批量输出、切换、静置、最小化和恢复；固定本地 CMD 样例，不加载用户 profile，不启动 Agent、不读取剪贴板或调用模型。检查 search.png、diagnostics.png、samples.jsonl、result.json 及退出码，并核对原 PID 在整个运行中不变、退出后均回收。切换 P95 是探针发起切换至本次 UI 绘制完成的时间，不代表真实物理点击和 CLI 响应的整条链路。采样每 5 秒，仅测管理器自身，首分钟为预热；长跑不能用短测试替代。探针不启动浮窗，真实多屏和 Agent 登录仍另行验收。

GitHub 的 Windows validation 固定使用发行验证所用的 Rust 1.99.1，避免 Cargo 1.100 的内部构建目录变更影响原生回归。该工作流执行治理、fmt、Clippy、离线回归和覆盖率统计；手动 workflow_dispatch 可选本地 ZIP 核验，不上传发行附件、不使用模型凭据、不自动合并或发布。交互视觉、实际 CLI 和安装验收仍在隔离 Windows 桌面执行。

Markdown 数学公式核查沿用 Release 的 `markdown_probe`，分别检查 emoji-and-math.md 的渲染、源码与窄窗口缩放 PNG；`project_media` 和 `project_ui` 回归核对后台准备、代码不识别为公式、原文回退及行内图片位置。数学字体校验由 package 校验锁定 crate 内 20 个原始 TTF 的 SHA-256，并把 assets/math-fonts 的源记录、OFL、字体声明与 RaTeX MIT 随 ZIP 归档；治理静态校验源记录和许可哈希。旧 ZIP 仍可只读验证。
