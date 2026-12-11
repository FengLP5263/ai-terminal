# Local artifacts

[简体中文](SKILL.md) | English

Read root [AGENTS.en.md](../../../AGENTS.en.md) and the [data and assets record](../../architecture/data-and-assets.en.md). Windows x64, Python 3.11+, Rust, and C++/SDK are required. Run CI and the relevant native smoke first; visual/input changes also need actual screenshot acceptance.

```powershell
.\scripts\windows\project.ps1 package
.\scripts\windows\project.ps1 verify-package -Path .\output\packages\<package>.zip
```

The POSIX companion can verify a ZIP cross-platform; native build/package require Windows. Package invokes Cargo release, creates a unique versioned folder and ZIP, records actual Git/dirty state, compiler, source inputs and hashes, archives manager/helper and licenses, then reads the ZIP back. The source identity includes `build.rs` and `assets/branding`; the icon is embedded. A clean tree is required by default. Explicit `-AllowDirty` is for local acceptance only and sets the manifest accordingly.

Do not overwrite a running preview, alter user data, create tags, or publish without authorization. Missing collected dependency licenses must be recorded; automated collection is not a complete legal review. Packaging writes `<ZIP stem>.release/ai-terminal-windows-x64-update.json` with the verified Windows x64 ZIP version, size, SHA-256, and bilingual summary. Stable releases must include both the clean ZIP and its matching update attachment under their original filenames. Once dual-source updates ship, mirror the exact tag, ZIP and update attachment to Gitee (ZIP first), then verify public attachment versions, sizes and SHA-256 digests. ZIP verification also checks an adjacent attachment when present. Signing and publication require their own authorization. When packaging rules change, update Python regressions, both platform entry points, script documentation, README, and the data/asset record.

Packaging reads Cargo metadata's `target_directory`, respecting `CARGO_TARGET_DIR` / `build.target-dir`. If a running preview locks the default EXE, set a separate ignored target directory for the package command; never use an old binary by mistake.

Artifact source identity must also cover the local egui_glow Cargo manifest, Rust sources, and GLSL shaders; licenses are gathered through Cargo metadata.

After the native-console upgrade, new packages use format_version 2 and must include conpty.dll, OpenConsole.exe, Microsoft's original license and provenance, all covered by source identity. Verify pinned assets/windows/conpty hashes before copying; missing companions block delivery and cannot be filled from another preview. Preserve read-only verification of older ZIP formats.

Before building, require a unique, dated, categorized, nonempty current Cargo-version entry in both CHANGELOG.md/CHANGELOG.en.md, with matching dates. Reject missing notes, include both full changelogs in the ZIP, and cover their bytes in source identity. Existing governance, ci, and package entry points perform these checks; Windows/POSIX arguments are unchanged.

Source identity must also cover the local winit patch Cargo manifest, build.rs, Rust sources and embedded assets. Retain its upstream Apache-2.0 license and bilingual UPSTREAM provenance, and collect it in the dependency license inventory through Cargo metadata.

ZIPs include icon provenance and available original licenses in agent-icons/, plus bilingual THIRD_PARTY_NOTICES. Check license scope per SOURCE.json entry rather than assigning Lobe MIT to independent official brand assets; read back packaged provenance and license bytes. Windows/POSIX entry points and arguments are unchanged.

Include the 0.4.9 local alacritty_terminal/vte manifests and Rust sources in source identity; collect original Apache-2.0/MIT licenses through dependency inventory. Packaging regression must prove changes to either crate production source alter source_sha256.

0.4.9-preview.3 embeds four static Cascadia Mono faces by default and uses system Microsoft YaHei UI for CJK; preview.1 GDI classic fitting remains reverted. package checks all asset bytes/hashes against assets/fonts/SOURCE.json and copies the original Cascadia OFL/provenance. verify-package retains old-archive compatibility and requires provenance/license files when new fonts metadata is declared. Windows/POSIX entry points and arguments are unchanged.


0.4.10 installer entry: `project.ps1 installer`, optionally using -Path for a verified ZIP; without it, build the ZIP first. Dirty sources/payloads require explicit local -AllowDirty. EXE/.sha256/.json record ZIP, script and complete NSIS toolchain identities. Portable `verify-installer -Path <json>` checks EXE digests only, not installation/signing. -Acceptance/-AcceptanceId create isolated acceptance identities; native smoke refuses normal installers. System choices add no bundled font files; FONT-SOURCE.json carries the catalog with JetBrains Mono as the default, matching the runtime and manifest. New actions require matching Windows/POSIX entries, bilingual script guidance and installation docs; no automatic commits/publication.

0.8.0-preview.2 syntax notices come from pinned two-face acknowledgement data. After dependency updates, regenerate assets/syntaxes/LICENSES.json with git_syntax_probe --export-notices, then update SOURCE.json. Governance/package check the locked version, Cargo archive and file hashes. ZIP must include Syntax-LICENSES.json and SYNTAX-SOURCE.json. Windows/POSIX actions and parameters are unchanged.

0.9.1-preview.3 preserves original Seti.ttf, glyph/palette/association references and a pinned upstream commit, verifying each file via SOURCE.json. package adds Seti-LICENSE.txt to fonts.licenses; read-back verification must require it. Windows/POSIX actions and arguments are unchanged.

0.9.1-preview.4 uses Tabler SVGs. package/governance verifies every file in assets/file-icons/SOURCE.json, and source identity covers the directory. New packages declare file_icons and require FILE-ICONS-SOURCE.json/Tabler-Icons-LICENSE.txt; old-package compatibility remains. Locked resvg/usvg/tiny-skia licenses are archived with dependencies.

Launch user-review ZIPs from their actual extracted package with session metadata copied into a unique output directory, using `ai-terminal.exe --data-dir <directory> --settings`. Do not rely on AI_TERMINAL_DATA_DIR. Verify normalized settings were saved in that directory, record the source-copy hash and new process, and retain running user applications.

Keep Tabler originals under .gitattributes -text rules: SVGs and LICENSE.txt must still match SOURCE.json byte-for-byte after Windows branch checkouts. Restore original bytes from hash-verified Git blobs after automatic line-ending conversion; do not change hashes to accept transformed assets.


0.14.0 preview adds ai-terminal-cli.exe, skills/ai-terminal and bilingual CLI/Skill guides under docs; manifest.management_cli requires these members. Source identity includes public skills/guides; do not copy only the new executable. skill-package creates a standalone Skill ZIP and verify-skills checks member safety and per-file identity. Older software archives remain verifiable.

Unreleased: standalone Skill ZIPs read Skill versions from skills/ai-terminal/version.json; software version only records the build context. Schema 2 manifests must match the installed Skill/minimum CLI metadata. Software ZIP management_cli declares and verifies these versions too. Preserve verification of published legacy formats without overwriting old artifacts.

Native Markdown math fonts: assets/math-fonts records provenance hashes for all 20 TTFs in locked ratex-katex-fonts and original OFL/MIT notices. Package locates the actual crate with Cargo metadata, checks version, font bytes and original notices before bundling KaTeX font and RaTeX license records. New manifest.math_fonts declares the verified attachments. Old release ZIPs remain verifiable; entry arguments are unchanged.
