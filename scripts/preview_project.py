#!/usr/bin/env python3
"""Generate acceptance data or update the shared development preview."""
import argparse
import ast
from array import array
import codecs
import filecmp
from datetime import datetime, timedelta, timezone
import json
import math
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import uuid
import wave
import zipfile
import zlib

ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "tests/fixtures/preview"
WINDOWS = sys.platform == "win32"
NO_CONSOLE = subprocess.CREATE_NO_WINDOW if WINDOWS else 0


RUST_TEST = re.compile(r"^\s*#\[test\]\s*\n(?:[ \t]*#\[[^\n]*\]\s*\n)*\s*fn\s+(\w+)", re.M)


def test_names(path):
    if path.suffix not in (".rs", ".py"):
        return []
    source = path.read_text(encoding="utf-8-sig")
    if path.suffix == ".rs":
        return RUST_TEST.findall(source)
    return [node.name for node in ast.walk(ast.parse(source))
            if isinstance(node, ast.FunctionDef) and node.name.startswith("test_")]


def scenario_catalog(repo=ROOT):
    cases = json.loads((repo / "tests/fixtures/preview/scenarios.json").read_text(encoding="utf-8"))
    required = {
        path.relative_to(repo).as_posix()
        for pattern in ("tests/*.rs", "tests/test_*.py", "examples/*.rs")
        for path in repo.glob(pattern)
    }
    for directory in ("src", "vendor/egui_term/src"):
        required.update(path.relative_to(repo).as_posix()
                        for path in (repo / directory).rglob("*.rs") if test_names(path))
    listed = {check for case in cases for check in case["checks"]}
    missing = required - listed
    stale = {check for check in listed if not (repo / check).is_file()}
    if missing or stale:
        raise ValueError(f"Update preview scenarios.json. Missing: {sorted(missing)}. Stale: {sorted(stale)}.")
    return cases


def write(path, contents):
    path.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(contents, bytes):
        path.write_bytes(contents)
    else:
        path.write_text(contents, encoding="utf-8", newline="\n")


def record(path, data):
    write(path, json.dumps(data, ensure_ascii=False, indent=2) + "\n")


def run(args, cwd=None, env=None, check=True):
    result = subprocess.run(args, cwd=cwd, env=env, capture_output=True, text=True,
                            encoding="utf-8", errors="replace", timeout=45,
                            creationflags=NO_CONSOLE)
    if check and result.returncode:
        raise RuntimeError(f"{Path(args[0]).name} failed ({result.returncode})\n{result.stderr.strip()}")
    return result


def create_text(project, cases):
    for source, destination in (
        ("markdown.md.in", "README.md"),
        ("guide.zh.md.in", "验收指南.md"),
        ("guide.en.md.in", "验收指南.en.md"),
    ):
        write(project / destination, (FIXTURES / source).read_text(encoding="utf-8"))
    guide = ["# 验收覆盖清单", "", "[返回验收指南](验收指南.md) · [查看自动生成的测试索引](回归测试索引.md)", ""]
    regressions = ["# 回归测试索引", "", "[返回覆盖清单](覆盖清单.md)", ""]
    for case in cases:
        guide.extend([f"## {case['title']}", "", case["method"], ""])
        guide.extend(f"- `{path}`" for path in case["paths"] + case["checks"])
        guide.append("")
        regressions.extend([f"## {case['title']}", ""])
        for check in case["checks"]:
            names = test_names(ROOT / check)
            if names:
                regressions.extend([f"### `{check}`", "", *[f"- `{name}`" for name in names], ""])
    write(project / "覆盖清单.md", "\n".join(guide))
    write(project / "回归测试索引.md", "\n".join(regressions))

    samples = {
        "docs/compact.json": (FIXTURES / "compact.json").read_bytes(),
        "docs/样例 #1.html": (FIXTURES / "page.html").read_bytes(),
        "docs/动态页面.html": (FIXTURES / "dynamic.html").read_bytes(),
        "docs/阅读.pdf": (FIXTURES / "reading.pdf").read_bytes(),
        "errors/损坏.pdf": b"%PDF-1.7\nbroken\n",
        "large/密集.json": '{\n  "items": ' + json.dumps(["中文}]"] * 600, ensure_ascii=False)
                          + ',\n  "active": true\n}\n',
        "docs/使用说明.md": (
            "# 本地链接已打开\n\n[返回主样例](../README.md)\n\n"
            "## 第二节\n\n跨文件锚点目标。👩🏽‍💻\n\n"
            "这段样例用于对照源码中的中英文、间距和代码块排版。\n\n"
            "```rust\n"
            "fn main() {\n"
            '    let title = "项目文件 · Project files";\n\n'
            "    // 中文注释与 English 在同一行。\n"
            '    println!("{title} 👩🏽‍💻");\n'
            "}\n"
            "```\n\n"
            "代码块下方的正文用于核对复制前后的滚动位置。\n"
        ),
        "docs/中文 空格/链接目标.md": "# 中文和空格路径\n\n[返回主样例](../../README.md)\n",
        "src/示例.rs": 'fn main() {\n    println!("颜色、中文和 emoji ❤️");\n}\n',
        "src/demo.ps1": 'param([string]$Name = "预览")\n# 演示参数和字符串\nWrite-Output "Hello $Name"\n',
        "src/config.json": json.dumps(
            {"preview": True, "options": {"languages": ["中文", "English"], "enabled": True},
             "count": 42, "name": "验收 🧪", "nullable": None},
            ensure_ascii=False,
            indent=2,
        ) + "\n",
        "src/example.py": (
            'def label(name: str) -> str:\n'
            '    """返回用于展示的名称。"""\n'
            '    return f"你好，{name}"\n\n'
            '"""这里是一段说明文字。"""\n\n'
            '# 普通行注释。\n'
        ),
        "src/example.ts": (
            '// 普通行注释。\n\n'
            '/** 返回项目的显示名称。 */\n'
            'export function label(name: string): string {\n'
            '    const text = "项目名称";\n'
            '    return text + name;\n'
            '}\n'
        ),
        "src/example.sh": '#!/bin/sh\nprintf "preview: %s\\n" "$1"\n',
        ".env.example": "MODE=preview\n",
        ".node-version": "22\n",
        "CHANGELOG.md": "# 更新记录\n\n## 验收样例\n\n项目文件、图片预览和源码编辑。\n",
        "tsconfig.json": '{\n  "compilerOptions": {\n    "target": "ES2022",\n    "strict": true\n  }\n}\n',
        "vite.config.ts": "export default { server: { port: 3000 } };\n",
        "compose.local.yml": "services:\n  preview:\n    image: example.invalid/preview\n",
        ".gitignore": "/ignored/\n",
        "ignored/说明资料/仍可预览.txt": "这是被 Git 忽略的目录里的文件。\n",
        "errors/空文件.txt": "",
        "errors/二进制.bin": b"\x00\xff\x10\x13preview",
        "errors/损坏图片.png": b"Not a PNG",
        "encoding/无效编码.txt": b"Broken UTF-8: \xff\xfe\xfb\n",
        "terminal/links.ansi": (
            b"Read (\x1b[4;94mREADME.md\x1b[0m)\r\n"
            b"View (\x1b[4;94mterminal/preview.png\x1b[0m)\r\n"
            b"Run (\x1b[4;94mterminal/Start-Preview.cmd\x1b[0m)\r\n"
        ),
        "terminal/preview.png": (FIXTURES / "custom-avatar.png").read_bytes(),
        "terminal/Start-Preview.cmd": b'@echo off\r\necho PREVIEW_OK>"%~dp0link-ok.txt"\r\n',
        "terminal/彩色输出.ansi": (
            "\x1b[1;34mASCII · 中文 · 👩🏽‍💻 🇨🇳 ❤️\x1b[0m\r\n"
            "\x1b[38;2;96;218;182mTruecolor 前景\x1b[0m "
            "\x1b[48;5;24m256 色背景\x1b[0m "
            "\x1b[7m反显\x1b[0m\r\n"
            "\x1b[4m下划线\x1b[0m · \x1b[3m斜体\x1b[0m · ┌─┬─┐ █ ▓ ░\r\n"
            + "".join(f"{line:03d} | 日志与换行检查 · {'0123456789' * 11}\r\n"
                      for line in range(1, 151))
            + "\x1b[1m### 我对项目的理解  \x1b[0;3m### 我对项目的理解  \x1b[1;3m### 我对项目的理解\x1b[0m\r\n"
            + "①1②2⑩0 │ ①②⑩ │ ①直接 ②缩放 ⑩完成\r\n"
            + "① 直接 │ ② 缩放 │ ⑩ 完成  │  1 2 0\r\n"
        ).encode("utf-8"),
        "large/分页示例.txt": "".join(f"{n:05d} · {'分页内容 ABC 0123456789 ' * 5}\n" for n in range(1, 22001)),
        "large/超长一行.txt": "长行 👩🏽‍💻 " * 2500 + "\n末尾\n",
        "large/阅读位置.json": json.dumps({f"field_{i:03}": "abcdef" * 50 for i in range(240)}),
        "large/换行边界.txt": ("A" * 3999 + "\r\n" + "B" * 4000 + "\r\nitem\tvalue\r\n").encode(),
        "large/长字符串.json": json.dumps(
            {"options": {"values": ['sample("file}]") ' * 180, "end"]}}, indent=2,
        ) + "\n",
    }
    contents = "第一行 · UTF 样例\n第二行 👩🏽‍💻 🇨🇳\n最后一行\n"
    for name, bom, encoding in (
        ("UTF-8-BOM.txt", codecs.BOM_UTF8, "utf-8"),
        ("UTF-16-LE.txt", codecs.BOM_UTF16_LE, "utf-16-le"),
        ("UTF-16-BE.txt", codecs.BOM_UTF16_BE, "utf-16-be"),
    ):
        samples[f"encoding/{name}"] = bom + contents.encode(encoding)
    for name, contents in samples.items():
        write(project / name, contents)
    (project / "docs/空目录").mkdir()
    with zipfile.ZipFile(project / "errors/压缩包.zip", "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("说明.txt", "文件预览验收样例。")
    with zipfile.ZipFile(project / "errors/暂不支持.docx", "w", zipfile.ZIP_DEFLATED) as doc:
        doc.writestr("[Content_Types].xml", '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
        doc.writestr("_rels/.rels", '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>')
        doc.writestr("word/document.xml", '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>只读文档格式示例</w:t></w:r></w:p></w:body></w:document>')


def create_media(project, ffmpeg):
    images = project / "images"
    images.mkdir()
    shutil.copyfile(FIXTURES / "custom-avatar.png", images / "风景头像.png")
    png = images / "透明图.png"
    width, height = 320, 140
    colors = [(61, 170, 241), (164, 111, 236), (244, 171, 98), (56, 205, 172)]
    scanlines = bytearray()
    for y in range(height):
        scanlines.append(0)
        for x in range(width):
            color = colors[x // 80]
            alpha = 0 if min(x % 80, 79 - x % 80) < 8 or y < 14 or y >= 126 else 255 - y // 2
            scanlines.extend((*color, alpha))

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    write(png, b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
          + chunk(b"IDAT", zlib.compress(scanlines)) + chunk(b"IEND", b""))
    write(images / "矢量尺.svg", """<svg xmlns="http://www.w3.org/2000/svg" width="240" height="100" viewBox="0 0 240 100">
  <rect x="2" y="2" width="236" height="96" rx="9" fill="#233754" stroke="#83b7ff" stroke-width="3"/>
  <path d="M25 65h190M25 52v22m38-16v14m38-14v14m38-14v14m38-14v14m38-20v22" stroke="#e0edff" stroke-width="2"/>
  <text x="120" y="38" text-anchor="middle" fill="#e0edff" font-size="19">SVG · 240 × 100</text>
</svg>
""")
    shutil.copy2(ROOT / "assets/branding/ai-terminal.ico", images / "程序图标.ico")
    command = [ffmpeg, "-hide_banner", "-loglevel", "error", "-nostdin"]
    run([*command, "-i", str(png), "-vf", "scale=390:844:flags=neighbor,setsar=1",
         "-frames:v", "1", "-threads", "1", str(images / "竖图.png")])
    for name in ("照片样式.jpg", "透明图.webp", "色彩参考.bmp", "栅格参考.tiff"):
        run([*command, "-i", str(png), "-frames:v", "1", "-threads", "1", str(images / name)])
    run([*command, "-f", "lavfi", "-i", "testsrc=size=160x90:rate=4:duration=2",
         "-loop", "0", "-threads", "1", str(images / "连续动画.gif")])
    media = project / "media"
    media.mkdir()
    run([*command, "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=24:duration=24",
         "-c:v", "libx264", "-pix_fmt", "yuv420p", "-threads", "2", "-movflags", "+faststart",
         str(media / "画面测试.mp4")])
    # Quiet alternating stereo channels.
    rate = 16000
    frames = array("h")
    for sample in range(16 * rate):
        seconds = sample / rate
        envelope = min(1, (seconds % 2) * 10, (2 - seconds % 2) * 10)
        left = int(seconds) % 4 < 2
        tone = int(2000 * envelope * math.sin(math.tau * (440 if left else 660) * seconds))
        frames.extend((tone, 0) if left else (0, tone))
    if sys.byteorder != "little":
        frames.byteswap()
    with wave.open(str(media / "声道测试.wav"), "wb") as audio:
        audio.setparams((2, 2, rate, 0, "NONE", "not compressed"))
        audio.writeframes(frames.tobytes())


def create_git_cases(stage, project, executable):
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
               GIT_AUTHOR_NAME="Preview Fixture", GIT_AUTHOR_EMAIL="fixture@example.invalid",
               GIT_COMMITTER_NAME="Preview Fixture", GIT_COMMITTER_EMAIL="fixture@example.invalid")
    date = datetime(2025, 1, 1, 12, tzinfo=timezone.utc)

    def advance_date():
        nonlocal date
        env["GIT_AUTHOR_DATE"] = env["GIT_COMMITTER_DATE"] = date.isoformat()
        date += timedelta(hours=4)

    def git(root, *args, check=True):
        return run([executable, *args], cwd=root, env=env, check=check)

    def init(root):
        root.mkdir(parents=True, exist_ok=True)
        git(root, "init", "--quiet", "--initial-branch=main", "--template=")
        git(root, "config", "core.autocrlf", "false")

    def commit(root, subject, path=None):
        advance_date()
        paths = ("--", path) if path else ()
        if not paths:
            git(root, "add", "-A")
        git(root, "commit", "--quiet", "-m", subject, *paths)

    def notes(path, subjects):
        for subject in subjects:
            with (project / path).open("a", encoding="utf-8", newline="\n") as log:
                log.write(f"- {subject}\n")
            commit(project, subject, path)

    main_notes = "git-samples/历史样例.txt"
    markdown_notes = "docs/Markdown 历史.md"
    media_notes = "docs/媒体历史.md"

    def merge_topic(branch, path, topic_subjects, main_subjects, merge_subject):
        git(project, "checkout", "-qb", branch)
        notes(path, topic_subjects)
        git(project, "checkout", "-q", "main")
        notes(main_notes, main_subjects)
        advance_date()
        git(project, "merge", "--no-ff", "--quiet", branch, "-m", merge_subject)

    init(project)
    for name in ("暂存.txt", "未暂存.txt", "将删除.txt", "改名前.txt"):
        write(project / "git-samples" / name, "初始版本\n第二行\n")
    write(project / "git-samples/差异块.txt", "检查\n测试\n持续集成\n旧入口\n构建\n冒烟测试\n预览\n")
    write(project / "git-samples/二进制.bin", b"\x00\x01BASE")
    write(project / main_notes, "主分支上的连续提交\n\n")
    write(project / markdown_notes, "# Markdown 历史\n\n")
    write(project / media_notes, "# 媒体历史\n\n")
    commit(project, "Create local preview fixtures")
    git(project, "tag", "sample-baseline")
    notes(main_notes, (f"Record workspace fixture {number:02}" for number in range(1, 18)))
    merge_topic(
        "topic/markdown",
        markdown_notes,
        (
            "Add Markdown formatting samples",
            "Cover relative links and anchors",
            "Add long rows and wide tables",
            "Document missing image behavior",
        ),
        ("Group source files by format", "Add a paged text sample", "Describe folder search"),
        "Merge Markdown topic",
    )
    notes(main_notes, (f"Record file preview fixture {number:02}" for number in range(1, 32)))
    merge_topic(
        "topic/media",
        media_notes,
        (
            "Add stereo WAV sample",
            "Add moving MP4 sample",
            "Document overlay controls",
            "Record playback recovery steps",
        ),
        ("Group the preview sessions", "Label the Git scenarios", "Add an ignored folder", "Describe Git conflict checks"),
        "Merge media preview topic",
    )
    git(project, "tag", "sample-media")
    notes(main_notes, (
        "补充本地验收指南",
        "Describe untracked and staged files",
        "Add keyboard input notes",
        "Record the first-page boundary",
        "核对宽窗口和窄窗口的文件预览",
        "Include Windows verification steps",
        "Document history pagination",
        "Review preview fixture coverage",
    ))
    write(project / "git-samples/暂存.txt", "已进入暂存区\n第二行\n")
    blocks = "git-samples/差异块.txt"
    write(project / blocks, "检查\n测试\n持续集成\n旧入口\n构建\n原生冒烟测试\n预览\n")
    git(project, "add", "git-samples/暂存.txt", blocks)
    write(project / blocks, "检查\n测试\n统计行覆盖率\n生成报告\n更新徽章\n持续集成\n构建\n原生冒烟测试\n预览\n")
    write(project / "git-samples/未暂存.txt", "工作区的改动\n第二行\n")
    git(project, "mv", "git-samples/改名前.txt", "git-samples/改名后.txt")
    (project / "git-samples/将删除.txt").unlink()
    write(project / "git-samples/未跟踪.txt", "新建但尚未跟踪\n")
    write(project / "git-samples/二进制.bin", b"\x00\x03CHANGED")

    sample = project / "src/example.ts"
    write(sample, sample.read_text(encoding="utf-8").replace(
        'const text = "项目名称";', 'const text = "编辑器样例";',
    ) + '\nexport const defaultName = "本地项目";\n')

    conflict = stage / "git-cases/conflict"
    init(conflict)
    write(conflict / "冲突.txt", "共同起点\n")
    commit(conflict, "Common ancestor")
    git(conflict, "checkout", "-qb", "topic/conflict")
    write(conflict / "冲突.txt", "主题分支的文本\n")
    commit(conflict, "Edit on topic")
    git(conflict, "checkout", "-q", "main")
    write(conflict / "冲突.txt", "主分支的文本\n")
    commit(conflict, "Edit on main")
    result = git(conflict, "merge", "--no-ff", "topic/conflict", check=False)
    if result.returncode != 1 or not git(conflict, "ls-files", "-u").stdout:
        raise RuntimeError("The conflict preview repository has no unresolved merge.")
    unborn = stage / "git-cases/unborn"
    init(unborn)
    write(unborn / "首次暂存.txt", "这个仓库尚无首次提交。\n")
    git(unborn, "add", "-A")
    write(stage / "git-cases/plain/非Git目录.txt", "这里没有 Git 元数据。\n")


def create_workspace(stage, project):
    specs = [
        ("Markdown 与文件 🧪", project, "files", "blue", "Cmd"),
        ("音频 🎧", project, "files", "green", "Cmd"),
        ("视频 🎬", project, "files", "purple", "Cmd"),
        ("Git 更改与历史", project, "git", "amber", "Cmd"),
        ("Git 合并冲突", stage / "git-cases/conflict", "git", "red", "Cmd"),
        ("Git 初始仓库", stage / "git-cases/unborn", "git", "pink", "Cmd"),
        ("非 Git 目录", stage / "git-cases/plain", "files", None, "Cmd"),
        ("终端与输入", project, "closed", None, "Cmd"),
        ("脚本检查", project / "src", "closed", None, "Shell"),
        ("文档校对", project / "docs", "files", None, "Shell"),
    ]
    sessions = [
        dict(id=str(uuid.uuid4()), name=name, directory=str(directory), agent=agent, color=color)
        for name, directory, _, color, agent in specs
    ]
    avatar_dir = stage / "data/avatars"
    avatar_dir.mkdir(parents=True, exist_ok=True)
    (stage / "data/.ai-terminal-preview").touch()
    shutil.copyfile(FIXTURES / "custom-avatar.png", avatar_dir / "215dba18-2ac3-451d-85dd-cd8c6dfd87cb.png")
    record(stage / "data/sessions.json", {
        "sessions": sessions,
        "active": sessions[0]["id"],
        "groups": [
            {"id": str(uuid.uuid4()), "name": name, "members": [s["id"] for s in sessions[begin:end]]}
            for name, begin, end in (("文件与媒体", 0, 3), ("Git 场景", 3, 6))
        ],
        "session_panels": {session["id"]: spec[2] for session, spec in zip(sessions, specs)},
        "session_avatars": {
            session["id"]: avatar
            for session, avatar in zip(sessions, ("sprout", "sunny", "bubble", "mochi", "star", "ember", "bubble"))
        },
        "last_directory": str(project),
        "ui": {"language": "zh_cn", "floating_enabled": False},
    })


def generate(stage, git, ffmpeg):
    project = stage / "project"
    cases = scenario_catalog()
    create_text(project, cases)
    create_media(project, ffmpeg)
    create_git_cases(stage, project, git)
    create_workspace(stage, project)
    missing = [path for case in cases for path in case["paths"] if not (stage / path).exists()]
    if missing:
        raise ValueError(f"Missing generated preview paths: {missing}")
    return project


BUNDLE = ("ai-terminal.exe", "ai-terminal-cli.exe", "ai-terminal-hook.exe", "conpty.dll", "OpenConsole.exe")


def stage_build(stage, binaries, pid):
    """Never overwrite the running executable or the user's preview project."""
    slot = "bin-a"
    if pid:
        host = (stage / "preview-host").read_text(encoding="ascii").split()
        if host not in ([str(pid), "bin-a"], [str(pid), "bin-b"]):
            raise RuntimeError("The active preview cannot accept this update.")
        current = stage / host[1]
        if all(filecmp.cmp(binaries / name, current / name, shallow=False) for name in BUNDLE):
            return current, False
        slot = "bin-b" if host[1] == "bin-a" else "bin-a"
    bundle = stage / slot
    if bundle.resolve() != bundle or stage.resolve() != stage:
        raise RuntimeError("Preview build slots must be local directories.")
    if bundle.exists() and any(p.name not in BUNDLE or not p.is_file() for p in bundle.iterdir()):
        raise RuntimeError("Unexpected contents in the preview build slot.")
    # A previous update may still be waiting for confirmation. Prepare and
    # verify every file before replacing that candidate as a single directory.
    with tempfile.TemporaryDirectory(dir=stage, prefix=".preview-build-") as temporary:
        incoming = Path(temporary) / "incoming"
        incoming.mkdir()
        for name in BUNDLE:
            shutil.copy2(binaries / name, incoming / name)
            if not filecmp.cmp(binaries / name, incoming / name, shallow=False):
                raise RuntimeError(f"Preview copy verification failed for {name}.")
        if pid and (stage / "preview-host").read_text(encoding="ascii").split() != host:
            raise RuntimeError("Preview restarted during staging. Retry the update.")
        previous = stage / f".previous-{uuid.uuid4().hex}"
        if bundle.exists():
            bundle.rename(previous)
        try:
            incoming.rename(bundle)
        except BaseException:
            if previous.exists():
                previous.rename(bundle)
            raise
        if previous.exists():
            for name in BUNDLE:
                (previous / name).unlink(missing_ok=True)
            previous.rmdir()
    return bundle, True


def launch(stage, binaries, fresh=False):
    cli = [str(binaries / "ai-terminal-cli.exe"), "--data-dir", str(stage / "data")]

    def request(*args):
        reply = run([*cli, *args, "--json"], check=False)
        if reply.returncode:
            return None
        data = json.loads(reply.stdout)
        return data["result"] if data["ok"] else None

    active = request("instance", "info")
    pid = active["pid"] if active else None
    bundle, updated = stage_build(stage, binaries, pid)
    exe = bundle / "ai-terminal.exe"
    if active:
        signal = stage / f"reload-{pid}"
        if updated:
            signal.touch()
        try:
            if request("window", "focus") is None or (updated and signal.exists()):
                raise RuntimeError("Preview is not ready for an update. Finish the open dialog and retry.")
        finally:
            signal.unlink(missing_ok=True)
        return {"exe": str(exe), "data": str(stage / "data"), "pid": pid,
                "version": active["version"], "update": "awaiting_confirmation" if updated else "unchanged"}

    # The plain-directory case must not inherit the source checkout's Git root.
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    env.update(GIT_CEILING_DIRECTORIES=str(stage), GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    app = subprocess.Popen([str(exe), "--preview-hot", "--data-dir", str(stage / "data")], cwd=stage,
                           stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                           creationflags=NO_CONSOLE, env=env)

    def wait_for(check):
        until = time.monotonic() + 18
        while time.monotonic() < until and app.poll() is None:
            if result := check():
                return result
            time.sleep(0.15)
        return None

    instance = wait_for(lambda: request("instance", "info"))
    if not instance or instance.get("pid") != app.pid:
        raise RuntimeError(f"Preview instance did not become ready. Its local files are in {stage}")
    if fresh:
        if request("panel", "open", "files") is None or request("file", "open", "--path", "README.md") is None:
            raise RuntimeError(f"Unable to open the Markdown sample in {stage}")

        def markdown_ready():
            state = request("file", "show") or {}
            return state.get("path") == "README.md" and state.get("document", {}).get("kind") == "markdown"

        if not wait_for(markdown_ready):
            raise RuntimeError(f"Markdown sample did not load in {stage}")
    request("window", "focus")
    focused = bool(wait_for(lambda: (request("window", "show") or {}).get("focused")))
    return {"exe": str(exe), "data": str(stage / "data"), "pid": app.pid,
            "version": instance["version"], "focused": focused}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, help="Windows binaries to copy and launch. Omit to generate data only.")
    parser.add_argument("--check", action="store_true", help="Check the case index without generating data.")
    args = parser.parse_args()
    if args.check:
        scenario_catalog()
        return
    if args.bin_dir and not WINDOWS:
        parser.error("Launching the native preview requires Windows.")
    output = ROOT / "output"
    output.mkdir(exist_ok=True)
    stage = output / "preview-current" if args.bin_dir else Path(tempfile.mkdtemp(prefix="preview-", dir=output))
    fresh = not args.bin_dir or not stage.exists()
    if fresh:
        git, ffmpeg = shutil.which("git"), shutil.which("ffmpeg")
        if not git or not ffmpeg:
            parser.error("Git and FFmpeg (with libx264) are required on PATH to generate the complete project.")
        stage.mkdir(exist_ok=True)
        project = generate(stage, git, ffmpeg)
    else:
        project = stage / "project"
        if (stage.resolve() != stage or not project.is_dir()
                or not (stage / "data/.ai-terminal-preview").is_file()
                or (stage / "data").resolve() != stage / "data"):
            parser.error("Expected the existing, isolated preview workspace. Refusing to overwrite it.")
    report = {"project": str(project), "guide": str(project / "验收指南.md")}
    if args.bin_dir:
        report.update(launch(stage, args.bin_dir.resolve(), fresh))
    record(stage / "preview.json", report)
    print(json.dumps(report, ensure_ascii=False))


if __name__ == "__main__":
    main()
