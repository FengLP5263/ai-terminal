# 文档目录

简体中文 | [English](README.en.md)

从这里查找当前规范；带版本号的文档是历史记录，只代表记录时的行为和测试结果。

## CLI 与技能

- [原生管理 CLI](cli.md) · [Agent 技能包与安装](skills.md)
- [技能入口](../skills/ai-terminal/SKILL.md) · [团队编排](../skills/ai-terminal/references/teams.md)

## 开始与协作

- [项目介绍与使用](../README.md) · [贡献指南](../CONTRIBUTING.md) · [项目协作规则](../AGENTS.md)
- [更新日志与历史版本](../CHANGELOG.md)
- [微信与飞书配对及排查](remote-chat.md)
- [Git 分支、PR 与发布流程](../.agents/skills/ai-terminal-git-workflow/SKILL.md)
- [开发与交付脚本](../scripts/README.md) · [本地开发](../.agents/skills/ai-terminal-development/SKILL.md) · [测试](../.agents/skills/ai-terminal-testing/SKILL.md) · [打包](../.agents/skills/ai-terminal-packaging/SKILL.md)

## 当前架构

- [架构总览](../.agents/architecture/overview.md) · [运行与配置](../.agents/architecture/runtime.md)
- [数据与资产](../.agents/architecture/data-and-assets.md) · [外部集成](../.agents/architecture/integrations.md)
- [程序图标](../assets/branding/README.md) · [图标设计候选](../design/icon-concepts/README.md) · [第三方声明](../THIRD_PARTY_NOTICES.md)

- [0.4.9 渲染复现与验收](rendering-0.4.9.md)

## 历史记录

- [Windows 10 兼容性修复与待验证项](windows10-compatibility.md)

旧的 `docs/` 版本记录和早期架构、治理、验证文档保留在原路径，供追溯使用。请以当前架构记录及源码为准；历史测试不等于当前验证。


- [架构决策](architecture.md) · [治理记录](governance.md) · [0.1.0 验证](verification.md)
- [0.1.1 输入显示](input-display-0.1.1.md) · [0.1.2 字体颜色](visual-quality-0.1.2.md) · [0.2.0 显示面板](visual-quality-0.2.0.md) · [0.2.1 全窗口缩放](visual-quality-0.2.1.md)
- [0.2.2 CLI 发现](windows-cli-discovery-0.2.2.md) · [0.3.0 终端会话](shell-sessions-0.3.0.md) · [0.3.1 界面细节](ui-polish-0.3.1.md) · [0.3.2 直接进入与表情](shell-entry-emoji-0.3.2.md)
- [0.3.3 配色滚动](sidebar-scroll-0.3.3.md) · [0.3.4 发行说明](releases/0.3.4.md) · [0.3.5 状态](status-reporting-0.3.5.md) · [0.3.6 状态与滚轮](status-scroll-0.3.6.md) · [0.3.7 原生 TUI 与图片](native-tui-images-0.3.7.md)

## 文档维护

项目自有文档应提供简体中文和英文版本，并在页面顶部相互链接；修改事实或行为时同步两种语言。第三方许可证与原始来源文件保持原文。翻译覆盖和校验规则见[双语规范](i18n.md)。
