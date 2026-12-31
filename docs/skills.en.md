# Agent Skill package

[简体中文](skills.md) | English

The user-facing [skills/ai-terminal](../skills/ai-terminal/SKILL.en.md) is separate from the source-development/testing skills under .agents/skills. It contains a standard SKILL.md, English counterpart, Agent display metadata, and references for sessions, groups, team plans, protocol and troubleshooting. It needs neither this repository's source nor an extra MCP service; commands are provided by the installed ai-terminal-cli.

The [viewing reference](../skills/ai-terminal/references/viewing.en.md) covers opening a PDF or HTML file and checking the preview type with existing file commands. Page content and interaction stay in the native window.

Skill 0.30.0 Check `web_local_html` with `instance capabilities` before opening local HTML in a web tab with `web open` or `web navigate`.

Skill 0.29.1 explains how to distinguish the saved floating bar setting from the actual window order when troubleshooting obstructions.

Skill 0.29.0 adds web tabs. Check `web_tabs`, open the requested URL with `web open` and verify the resulting address and state with `web show`.

## Install

Copy the entire ai-terminal folder into your Agent's skill directory, retaining references and agents. Agents supporting project-local .agents/skills can use `<project>/.agents/skills/ai-terminal/`; other Agents use their documented directory. Do not copy only the entry file or put it in AI Terminal's data directory. No user hooks, authentication or model configuration changes are needed.

Use one shared installation under ~/.agents/skills/ai-terminal for Agents that support user-level discovery. Point other compatible skill directories to that same installation to prevent version drift.

## Versions and upgrades

Skills use independent semantic versions; software/CLI and Skill versions may differ, allowing guidance fixes without a software release. The installed [version.json](../skills/ai-terminal/version.json) records Skill version, minimum CLI version, protocol and source repository. Read it back after installation or upgrade, then check the running manager through instance info/capabilities. Treat older Skills with no version metadata as unknown legacy packages, never as the latest.

The standalone manifest records Skill version, minimum CLI version and build-time software version, with SHA-256 identities for its contents. Verification rejects inconsistent internal/manifest versions and continues to accept previously released archive formats. Preview versions identify unreleased content; finalize a new version and artifact for publication without overwriting published versions.

For existing teams, the Skill distinguishes manager session IDs from Agent conversation IDs and restores the verified name/project directly, avoiding an initial blank Agent. See the [session reference](../skills/ai-terminal/references/sessions.en.md#starting-versus-resuming-a-conversation).

The source distribution includes skills/ai-terminal. Build a standalone ZIP locally:

```powershell
python scripts/skill_bundle.py build
python scripts/skill_bundle.py verify --path output/skills/<skill-archive>.zip
```

It includes ai-terminal/, LICENSE.txt and a verifiable SHA-256 manifest. Full Windows software ZIPs also include the CLI and skill directory. Install a CLI-enabled version first if your old package lacks it; installing a Skill does not add an API to an older manager.

Skill 0.24.0 covers preview tabs for files and Git diffs. Check the `preview_tabs` capability first.

Skill 0.23.0 documents Git block operations, diff layout and preview settings. Use AI Terminal 0.39.0 or later and check the relevant capability first (`git_blocks`, `git_diff_layout` or `preview_settings`).

Skill 0.22.0 adds instructions for starting Antigravity CLI and resuming conversations. Use `--agent agy` with AI Terminal 0.38.0 or later.

Skill 0.21.0 covers the [remote chat commands](cli.en.md#remote-chat-and-attachments). Check the local CLI help and capabilities.im_routing. On request, list conversations with im targets and use im bind to select one. Verify through im status. For a requested attachment, check the active turn with im current, call im send-file and verify the result.

## Example request

> Use $ai-terminal to keep this session as coordinator, create frontend/backend sessions, form a Product Engineering group, order coordinator/frontend/backend, and launch Codex and Qoder respectively.

The Agent checks instance/caller identity, previews and commits metadata through the team reference, launches members separately, and reads back results. Ordinary changes use existing user authorization; closing a running session terminates its owned process tree. References also cover settings, viewing and terminal interaction. Content reads/task submission must fit user authorization; automatic trust approval is never authorized by this Skill.

See [CLI documentation](cli.en.md) and the [Skill entry](../skills/ai-terminal/SKILL.en.md).

The minimum CLI version covers base commands and compatibility flows; new commands still require client Help and manager capability checks. `session resume` is available in CLI 0.15.0; older clients use explicit Shell restoration from the session reference. Updating a Skill does not add commands to an older client.
