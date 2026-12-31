# 文件、Git 与媒体查看

简体中文 | [English](viewing.en.md)

要求 native_controls 能力。这些命令对应界面当前选中的会话／项目；先 `workspace show` 核对 active，必要时显式 `session activate <UUID>`。`current` 的调用者含义保持不变，不会暗中决定文件命令的项目。

先查 `instance capabilities`。缺少 `web_tabs` 时提示升级管理器。`web open [URL]` 新建网页标签，不给网址时聚焦空白地址栏。HTTP(S) 网址不能包含凭据。打开用户明确指定的可信本地 HTML 时，另查 `web_local_html`。缺少该能力时提示升级。用 `web open "C:\demo\页面.html"` 或 `web navigate "file:///C:/demo/页面.html"` 打开，可使用项目外的完整路径。用 `web show` 核对编码后的 `file:///` 地址和 `ready` 状态。`web list` 返回选中会话的标签 ID、标题和选中状态。`web select ID` 切换标签，`web close [ID]` 关闭指定或当前网页。

`web navigate URL`、`web back`、`web forward` 和 `web reload` 操作当前网页。请求受理后用 `web show` 核对 `id`、`url`、`title`、`can_go_back`、`can_go_forward` 和 `state`。状态有 `blank`、`loading`、`ready`、`failed`、`unavailable`。`loading` 时等待导航完成，`unavailable` 时检查系统 WebView2。无匹配标签返回 `not_found`，无效网址返回 `invalid_url`。CLI 不读取网页正文。

网页缩放需要 `web_zoom`。用 `web zoom 125` 将当前网页设为 125%，范围为 25% 到 500%。`web zoom 100` 恢复原始比例。用 `web show` 核对 `zoom_percent`。

`web clear-address` 需要 `web_clear_address`，清空并聚焦地址栏，保留当前网页。窗口在后台时保持空白，回到前台后聚焦地址栏。用 `web show` 核对 `address_empty` 和 `url`。

每个会话的文件和 Git 差异共用一个只读预览标签。先用 `ai-terminal-cli instance capabilities` 确认 `capabilities.preview_tabs=true`。用 `file show` 或 `git diff` 核对路径和 `preview_tab`。要保留当前标签，执行 `ai-terminal-cli file pin` 或 `ai-terminal-cli git pin`，相当于双击标签。文件加载完成后用 `file show` 查看 `editing`。可编辑文件进入源码编辑。对于 Markdown、HTML 和已保留的文本 SVG，可用 `file source` 与 `file preview` 切换显示。位图、PDF 和差异保持只读。当前标签类型不匹配时返回 `not_found`。旧管理器沿用原来的打开行为，无需执行 pin。

`git more` 无更多记录时返回 `queued=false`。`git inspect` 和 `git open-diff` 必须使用已加载的提交或工作区更改。请求失败时原差异仍然打开，按块操作前须核对当前路径和版本。

当 `capabilities.word_wrap=true` 时，在当前文本视图执行 `file wrap --enabled true` 或 `file wrap --enabled false`，等效于按需切换 Alt+Z。`file show` 的 `document.word_wrap` 返回当前状态，无法换行的视图返回 `null`。可编辑 SVG 的源码也支持换行。

当 `capabilities.json_preview=true` 时，打开完整且符合预览限制的 JSON 后，`file show` 返回 `document.kind=json` 和 `document.source=false`。`file formatted` 读取全部格式化行，`file folds` 列出折叠范围的起始行 `line`、结束行 `end` 和折叠状态 `collapsed`。两条命令均可用 `--offset 0 --limit 100` 分页。按格式化行号执行 `file fold --line 2` 或 `file unfold --line 2`，行号从 1 开始且必须是可折叠的起始行。折叠只影响显示。`file source` 切回原文，`file preview` 返回预览，`file read` 始终读取源码页。旧管理器缺少对应能力时使用 `file read`。两种查询的结果都不进入操作回执缓存。

管理器支持 `capabilities.animated_images` 时，`file open --path RELATIVE` 在当前图片标签自动播放 GIF、动态 WebP 和 APNG。`file show` 的 `document.animation` 返回 `state`（`loading`、`playing`、`finished` 或 `failed`）、`frame` 和 `iteration`（帧与轮次均从 1 开始）。识别为静态图片后该字段为 `null`，旧管理器可能没有此字段。

当 `instance capabilities` 返回 `capabilities.html_interactive_default=true` 时，`file open` 打开可预览的 HTML 和 `file preview` 返回预览都会自动执行脚本并允许联网。只打开可信页面。用 `file show` 查看 `document.html_preview`，取值为 `pending`（等待显示）、`starting`（正在启动）、`interactive`（已启动）、`stopped`（已停止）、`unavailable`（不可用）或 `source`（源码）。用 `file source` 切换到源码并结束预览。旧管理器可能需要手动启动，且不返回此状态。若支持 `html_preview_stop`，可用 `file stop-preview` 停止当前 HTML 标签的交互。切换标签或会话后仍保持停止，`file preview` 可重新启动。旧管理器可用 `file source` 退出交互。

标签显示宽度会随标题和 Git 短提交号调整。自动化按完整相对路径和完整提交号定位文件。用 `file close` 或 `git close-diff` 关闭当前文件或差异。

```powershell
ai-terminal-cli project show
ai-terminal-cli file list --path src --offset 0 --limit 100
ai-terminal-cli file expand --path src
ai-terminal-cli file collapse --path src
ai-terminal-cli file collapse-all
ai-terminal-cli file refresh
ai-terminal-cli file open --path README.md
ai-terminal-cli file show
ai-terminal-cli file read --offset 0 --limit 100
ai-terminal-cli file source
ai-terminal-cli file preview
ai-terminal-cli file next
ai-terminal-cli file previous
ai-terminal-cli file first
ai-terminal-cli file reload
ai-terminal-cli file close
```

使用 `ai-terminal-cli file open --path docs/sample.pdf` 打开项目内 PDF，等待 `file show` 加载完成并确认 `document.kind` 为 `pdf`。翻页和缩放使用原生窗口。文本分页命令无法读取 PDF 正文。

文件路径相对 project show 返回的 root；也接受该根内的绝对路径。拒绝 `..`、项目外路径和链接／junction；不会执行查看的脚本。open／refresh／翻页只是排队，show／list 返回 loading=true 时稍后查询；不要因尚未加载完成重复创建对象。读取失败查看 error；加载完成不等于文件成功。

list 每级最多缓存 1,000 项、最多 64 个目录，响应携带 partial 和 next_offset；未展示完整时不能声称已枚举整个项目。file read 只返回当前有界文本页的 lines，--offset/--limit 为页内行下标，next_offset 用于响应分页；单次最多 200 项、序列化项约 256 KiB，按返回值继续。更大文件用 next/previous；show 给出字节偏移、首行、总字节和前后页标记。不要整文件连续读取来轮询状态。`file source` 和 `file preview` 可切换 Markdown 与 HTML 的源码和预览。切换 HTML 前先确认 `file show` 中的 `kind` 为 `html`。`file close` 遇到未保存修改或正在保存的文件时返回 `unsaved_file`，由用户在标签页内处理。

```powershell
ai-terminal-cli image fit
ai-terminal-cli image original
ai-terminal-cli image zoom --percent 200
ai-terminal-cli media status
ai-terminal-cli media volume --percent 0
ai-terminal-cli media play
ai-terminal-cli media pause
ai-terminal-cli media seek --seconds 1.5
```

先打开相应图片或音视频文件。图片缩放 5–800%；媒体默认暂停，duration_seconds 尚为 null 时等待就绪。volume 为 0–100，seek 不能越过时长。媒体来自已验证的本地文件，复用 Windows 原生播放器；不接入远程 URL、播放列表或浏览器，解码器缺失明确报错。关闭文件或切换会话会释放播放资源。支持会话预览恢复的版本在切回时从保存的进度暂停，恢复期间 `media status` 可返回 `loading=true`。

```powershell
ai-terminal-cli git status
ai-terminal-cli git files --offset 0 --limit 100
ai-terminal-cli git history --offset 0 --limit 50
ai-terminal-cli git more
ai-terminal-cli git inspect --commit <完整SHA>
ai-terminal-cli git commit
ai-terminal-cli git open-diff --path src/main.rs
ai-terminal-cli git open-diff --path src/main.rs --commit <完整SHA>
ai-terminal-cli git diff --offset 0 --limit 100
ai-terminal-cli git close-diff
ai-terminal-cli git refresh
```

查看命令共享现有 Git 后台快照，不修改文件或暂存区。SHA 必须完整 40／64 位十六进制。inspect/open-diff 异步返回 queued，查询 commit/diff 的 loading 和 error；没有待查看对象时不会虚构数据。history 的 next_offset 是当前快照分页；more_history=true 时可显式 more 请求下一批历史。partial、omitted_files 等保留现有界面限额。提交正文超过 32,768 字符时 message_truncated=true；查看原始 Git 仍用 Git 自身命令。非 Git 目录用 not_repository 区分，不当作空仓库。

历史差异加载完成后，若管理器支持 `git_diff_base`，`git diff` 返回的 `base_commit` 和 `source.Commit` 分别是比较基准和所选提交的完整 ID。合并提交以第一父提交为基准，根提交的 `base_commit` 为 `null`。本地更改不返回该字段。旧版管理器可用 `git inspect --commit <完整SHA>` 后查询 `git commit`，核对 `commit.id`，取 `commit.parents[0]` 作为基准。

### 按块操作

先查 `instance capabilities`，仅在 `capabilities.git_blocks=true` 时使用。旧版管理器可继续查看差异。仅在用户明确要求修改时执行写入，查看差异本身不授权修改。

1. 用 `git open-diff --path src/main.rs` 打开工作区文件，查 `git diff` 和 `git blocks`，等到 `loading=false` 且无错误。核对 `path`、`revision` 和 `blocks.items` 的行号。块编号从 1 开始。没有可用块时停止。
2. 根据 `index_action` 选择暂存或取消暂存。值为 null 时该块不能单独写入暂存区。还原会将工作区该块恢复到 HEAD，保留暂存区。若 `new_file=true`，还原会删除工作区文件。确认用户允许丢弃这些改动后才能用 `--force`。
3. 收到 `queued` 后查询 `git blocks`，核对 `block_result` 的路径、版本、编号和操作。等到 `pending=false` 并检查 `error`。再次操作前重新查询，版本冲突时先核对新的差异。

```text
ai-terminal-cli git blocks --offset 0 --limit 100
ai-terminal-cli git stage-block --block 1 --revision <TOKEN>
ai-terminal-cli git unstage-block --block 1 --revision <TOKEN>
ai-terminal-cli git restore-block --block 1 --revision <TOKEN> --force
```
