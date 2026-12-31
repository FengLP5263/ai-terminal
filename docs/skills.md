# Agent 技能包

简体中文 | [English](skills.en.md)

面向使用者的技能位于 [skills/ai-terminal](../skills/ai-terminal/SKILL.md)，与 .agents/skills 中维护本项目源码的开发／测试技能分开。包含标准 SKILL.md、英文版本、Agent 展示元数据，以及会话、分组、团队编排、协议与排错参考。技能包不依赖本仓库源码或额外 MCP 服务，命令能力由已安装的 ai-terminal-cli 提供。

[查看参考](../skills/ai-terminal/references/viewing.md)说明如何用现有文件命令打开 PDF 或 HTML 文件、确认预览类型。页面内容和交互留在原生窗口。

Skill 0.30.0 在网页标签打开本地 HTML 前，用 `instance capabilities` 检查 `web_local_html`。支持 `web open` 和 `web navigate`。

Skill 0.29.1 补充浮窗遮挡排查步骤，区分已保存的置顶设置和实际窗口层级。

Skill 0.29.0 增加网页标签操作。检查 `web_tabs` 后，用 `web open` 打开指定网址，使用 `web show` 查看跳转后的地址和状态。

## 安装

将整个 ai-terminal 文件夹放到所用 Agent 的技能目录中，保留 references 和 agents 子目录。支持项目级 .agents/skills 的 Agent 可放在 `<项目>/.agents/skills/ai-terminal/`；其他 Agent 使用其自身规定的技能目录。不要只复制入口文件，也不要放进 AI Terminal 的用户数据目录。无需修改用户 hook、认证或模型配置。

支持用户级技能发现的 Agent 可以共用 ~/.agents/skills/ai-terminal。其他支持技能目录的 Agent 可将自己的入口指向同一份安装，避免各自更新后版本不一致。

## 版本与升级

技能按语义化版本独立管理，软件／CLI 版本和技能版本可以不同；文档修正可单独升级技能。安装目录内的 [version.json](../skills/ai-terminal/version.json) 记录技能版本、最低 CLI 版本、协议版本和源码仓库。安装或升级后回读该文件，再用 instance info／capabilities 核对当前管理器；版本未知的旧技能应明确记为旧包，不能推断成最新版。

独立 ZIP 的 manifest 同时记录技能版本、最低 CLI 版本和构建时的软件版本，SHA-256 对应具体内容；校验器会拒绝包内版本与 manifest 不一致的制品，并继续支持已发布的旧格式包。预览号只表示未发布内容，正式发版时固定版本并生成新的制品，不能覆盖已发布的版本。

恢复已有团队时，技能区分管理器会话 ID 和 Agent 历史对话 ID，核对名称／项目后直接恢复，避免先开空白 Agent 再重来。步骤见[会话参考](../skills/ai-terminal/references/sessions.md#启动与恢复历史对话)。

源码包内直接提供 skills/ai-terminal；本地构建独立 ZIP：

```powershell
python scripts/skill_bundle.py build
python scripts/skill_bundle.py verify --path output/skills/<技能包文件名>.zip
```

独立 ZIP 含 ai-terminal/、LICENSE.txt 和可回读的 SHA-256 manifest。完整 Windows 软件 ZIP 也携带 CLI 与技能目录。历史安装包没有 CLI 时，应先使用支持此接口的版本；安装 Skill 不会给旧管理器补接口。

Skill 0.24.0 增加了文件和 Git 差异预览标签的操作说明。先检查 `preview_tabs` 能力。

Skill 0.23.0 增加 Git 差异块操作、差异布局和预览设置的说明。使用 AI Terminal 0.39.0 或更高版本，先检查 `git_blocks`、`git_diff_layout` 和 `preview_settings` 中对应的能力。

Skill 0.22.0 增加了 Antigravity CLI 的启动和历史恢复用法。请配合 AI Terminal 0.38.0 或更高版本使用 `--agent agy`。

Skill 0.21.0 提供[远程对话命令](cli.md#远程对话与附件)的用法。先核对本机 CLI 帮助与 capabilities.im_routing。按需用 im targets 列出对话，用 im bind 选择目标，再用 im status 核对结果。用户要求发送文件时，先用 im current 确认本轮可回传，再用 im send-file 投递并核对结果。

## 使用场景

> 使用 $ai-terminal，把当前会话作为协调员，创建前端和后端会话，组成“产品研发队”，按协调员、前端、后端排序，并分别启动 Codex 和 Qoder。

Agent 会先确认实例和调用者，按团队参考创建、预演和提交元数据，然后单独启动成员并回读结果。普通修改遵从用户已有授权；关闭运行会话会终止其受管进程树。新增设置／查看／终端交互参考；正文读取和任务提交须在用户已授权的范围，技能不授权自动接受信任。

完整参数见 [CLI 文档](cli.md)和[技能入口](../skills/ai-terminal/SKILL.md)。

最低 CLI 版本表示基础命令与兼容流程的要求；新增命令仍须核对客户端帮助和管理器能力。`session resume` 从 0.15.0 CLI 提供，旧客户端可按会话参考使用显式 Shell 恢复，不因更新 Skill 自动获得新命令。
