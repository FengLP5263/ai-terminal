#!/usr/bin/env python3
"""构建和验证本地 Windows ZIP；不会上传、发布、打标签或改用户数据。

常用命令：
    python scripts/package.py build                              # 构建干净源码的本地 ZIP
    python scripts/package.py verify output/packages/demo.zip    # 回读校验已有 ZIP

本地验收：
    python scripts/package.py build --allow-dirty    # 明确记录未提交状态

Python 3.11+。build 要求 Windows/Rust/C++ SDK；从仓库定位路径，verify 不执行包内程序。"""
import argparse
import importlib.util
from datetime import datetime, timezone
import hashlib
import json
import os
import re
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import sys
import tomllib
import uuid
import zipfile

ROOT=Path(__file__).resolve().parent.parent
_skill_spec=importlib.util.spec_from_file_location('ai_terminal_skill_bundle',ROOT/'scripts/skill_bundle.py')
skill_bundle=importlib.util.module_from_spec(_skill_spec)
_skill_spec.loader.exec_module(skill_bundle)
NATIVE_REQUIRED={'conpty.dll','OpenConsole.exe','Microsoft-ConPTY-LICENSE.txt','Microsoft-ConPTY-SOURCE.json'}
CHANGELOGS=('CHANGELOG.md','CHANGELOG.en.md')
SETI_NOTICES = {
    'LICENSE.txt': 'Seti-VSCode-LICENSE.txt',
    'ThirdPartyNotices.txt': 'Qoder-Seti-ThirdPartyNotices.txt',
}
SETI_EXTENSION_MANIFEST = 'aicoding-file-icons.package.json'
SETI_PACKAGED_EXTENSION_MANIFEST = 'Qoder-Seti-extension.json'
FILE_ICON_LICENSES = {
    'Qoder AIcoding Seti': set(SETI_NOTICES.values()) | {SETI_PACKAGED_EXTENSION_MANIFEST},
    'VS Code Seti': {'Seti-VSCode-LICENSE.txt', 'Seti-ThirdPartyNotices.txt'},
    'Tabler Icons': {'Tabler-Icons-LICENSE.txt'},
}
EDITOR_THEME_FILES = {'Qoder-dark.json', 'Qoder-theme.package.json'}
EDITOR_THEME_NOTICES = {'Qoder-Editor-MIT-LICENSE.txt', 'Qoder-Editor-Theme-Extension.json'}
UPDATE_ATTACHMENT = 'ai-terminal-windows-x64-update.json'

def release_notes(version,root=ROOT):
    """Require dated, nonempty current-version entries in both languages."""
    entries={};dates=set()
    for name in CHANGELOGS:
        text=(root/name).read_text(encoding='utf-8-sig')
        heads=list(re.finditer(r'^## \['+re.escape(version)+r'\] - (\d{4}-\d{2}-\d{2})\s*$',text,re.M))
        if len(heads)!=1:raise ValueError(f'{name}: expected exactly one release entry for {version}')
        head=heads[0];date=head.group(1)
        datetime.strptime(date,'%Y-%m-%d');dates.add(date)
        following=re.search(r'^## ',text[head.end():],re.M)
        end=head.end()+following.start() if following else len(text)
        section=text[head.start():end].strip()
        active=False;has_change=False
        categories={'新增','改进','修复','安全','弃用','移除','Added','Changed','Fixed','Security','Deprecated','Removed'}
        for line in section.splitlines():
            if line.startswith('### '):active=line[4:].strip() in categories
            elif active and line.startswith('- ') and line[2:].strip():has_change=True
        if not has_change:raise ValueError(f'{name}: current release has no categorized changes')
        entries[name]=section
    if len(dates)!=1:raise ValueError('bilingual release dates differ')
    return entries

def sha(path):return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def source_identity(root=ROOT):
    inputs=[root/'build.rs',root/'Cargo.toml',root/'Cargo.lock',root/'vendor/egui_term/Cargo.toml',root/'vendor/egui-winit/Cargo.toml',root/'vendor/egui_glow/Cargo.toml']+list((root/'src').rglob('*.rs'))+list((root/'vendor/egui_term/src').rglob('*.rs'))+list((root/'vendor/egui-winit/src').rglob('*.rs'))+[p for p in (root/'vendor/egui_glow/src').rglob('*') if p.is_file()]+list((root/'assets/fonts').iterdir())+list((root/'assets/icons').iterdir())+list((root/'assets/branding').iterdir())+[p for p in (root/'assets/windows/conpty').rglob('*') if p.is_file()]
    inputs += [root/name for name in CHANGELOGS]
    inputs += [p for p in (root/'skills/ai-terminal').rglob('*') if p.is_file()]
    inputs += [root/name for name in ['docs/cli.md','docs/cli.en.md','docs/skills.md','docs/skills.en.md']]
    inputs += [p for p in (root/'assets/syntaxes').rglob('*') if p.is_file()]
    inputs += [p for p in (root/'assets/file-icons').rglob('*') if p.is_file()]
    inputs += [p for p in (root/'assets/companions').glob('*') if p.is_file()]
    inputs += [p for p in (root/'assets/math-fonts').glob('*') if p.is_file()]
    for crate in ['alacritty_terminal', 'vte']:
        inputs += [root/f'vendor/{crate}/Cargo.toml']
        inputs += list((root/f'vendor/{crate}/src').rglob('*.rs'))
    inputs += [root/'vendor/winit/Cargo.toml', root/'vendor/winit/build.rs']
    inputs += [p for p in (root/'vendor/winit/src').rglob('*') if p.is_file()]
    digest=hashlib.sha256()
    for item in sorted(inputs,key=lambda p:p.relative_to(root).as_posix()):
        digest.update(item.relative_to(root).as_posix().encode());digest.update(b'\0');digest.update(item.read_bytes());digest.update(b'\0')
    return digest.hexdigest()

def command(args,check=True):
    return subprocess.run(args,cwd=ROOT,capture_output=True,text=True,encoding='utf-8',errors='replace',check=check)

def update_attachment_path(archive):
    return archive.with_suffix('.release') / UPDATE_ATTACHMENT


def update_identity(archive, verified, dirty):
    return {
        'schema_version': 1, 'version': verified['version'], 'name': archive.name,
        'size': archive.stat().st_size, 'sha256': verified['sha256'], 'dirty': dirty,
    }


def write_update_attachment(archive, verified, dirty, entries):
    notes = {}
    for locale, filename in zip(('zh_cn', 'en'), CHANGELOGS):
        bullets = [line for line in entries[filename].splitlines() if line.startswith('- ')]
        notes[locale] = '\n'.join(bullets[:2])[:480]
    attachment = update_attachment_path(archive)
    attachment.parent.mkdir()
    data = dict(update_identity(archive, verified, dirty), notes=notes)
    attachment.write_text(json.dumps(data, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')
    return attachment


def verify_archive(path):
    path=Path(path)
    with zipfile.ZipFile(path) as archive:
        infos=archive.infolist();names=[i.filename for i in infos]
        if len(names)!=len(set(names)) or len(names)>10000:raise ValueError('duplicate entries or too many files')
        for info in infos:
            name=info.filename
            if '\\' in name or ':' in name or PurePosixPath(name).is_absolute() or '..' in PurePosixPath(name).parts or info.is_dir():
                raise ValueError('unsafe archive member: '+name)
            if info.flag_bits&1:raise ValueError('encrypted members are unsupported')
            if (info.external_attr>>16)&0o170000==0o120000:raise ValueError('symbolic links are unsupported')
        if sum(i.file_size for i in infos)>512*1024*1024:raise ValueError('archive exceeds verification budget')
        if 'manifest.json' not in names:raise ValueError('manifest missing')
        manifest=json.loads(archive.read('manifest.json'))
        expected=set(manifest['files'])|{'manifest.json'}
        if expected!=set(names):raise ValueError('archive and manifest member sets differ')
        if not {'ai-terminal.exe','ai-terminal-hook.exe','LICENSE.txt','Hack-LICENSE.txt','egui-term-LICENSE.txt'}.issubset(expected):
            raise ValueError('program/helper/license incomplete')
        if manifest.get('format_version',1)>=2 and not NATIVE_REQUIRED.issubset(expected):raise ValueError('native console runtime/license incomplete')
        if 'management_cli' in manifest and not {'ai-terminal-cli.exe','skills/ai-terminal/SKILL.md','docs/cli.md','docs/skills.md'}.issubset(expected):raise ValueError('management CLI/skill incomplete')
        if 'skill_version' in manifest.get('management_cli',{}):
            skill = skill_bundle.metadata(archive.read('skills/ai-terminal/version.json'))
            if skill['version'] != manifest['management_cli']['skill_version'] or skill['minimum_cli_version'] != manifest['management_cli'].get('minimum_cli_version'):raise ValueError('management skill version mismatch')
        if 'fonts' in manifest and not {'Cascadia-LICENSE.txt','FONT-SOURCE.json'}.issubset(expected):raise ValueError('font license/provenance incomplete')
        if any(name not in expected for name in manifest.get('fonts',{}).get('licenses',[])):raise ValueError('declared font license missing')
        if 'math_fonts' in manifest and not {'KaTeX-FONT-SOURCE.json','KaTeX-FONT-LICENSE.txt','KaTeX-FONT-NOTICE.txt','RaTeX-LICENSE.txt'}.issubset(expected):raise ValueError('math font license/provenance incomplete')
        if 'syntaxes' in manifest and not {'Syntax-LICENSES.json','SYNTAX-SOURCE.json'}.issubset(expected):raise ValueError('syntax license/provenance incomplete')
        if manifest.get('syntaxes', {}).get('editor_theme') and not EDITOR_THEME_NOTICES.issubset(expected):
            raise ValueError('editor theme license/provenance incomplete')
        if 'file_icons' in manifest:
            icons = manifest['file_icons']
            required = FILE_ICON_LICENSES.get(icons.get('bundle')) if isinstance(icons, dict) else None
            if required is None or not (required | {'FILE-ICONS-SOURCE.json'}).issubset(expected):
                raise ValueError('file icon license/provenance incomplete')
        for name,record in manifest['files'].items():
            data=archive.read(name)
            if len(data)!=record['bytes'] or hashlib.sha256(data).hexdigest()!=record['sha256']:raise ValueError('checksum mismatch: '+name)
    result = {'ok': True, 'archive': path.name, 'sha256': sha(path),
              'files': len(names), 'version': manifest['version']}
    attachment = update_attachment_path(path)
    if attachment.exists():
        data = json.loads(attachment.read_text(encoding='utf-8'))
        identity = update_identity(path, result, manifest.get('dirty', False))
        if not isinstance(data, dict) or any(data.get(key) != value for key, value in identity.items()):
            raise ValueError('update attachment does not match the verified ZIP')
        notes = data.get('notes')
        if not isinstance(notes, dict) or any(
            not isinstance(notes.get(locale), str) or len(notes[locale]) > 480
            for locale in ('zh_cn', 'en')
        ):
            raise ValueError('invalid localized notes in update attachment')
        result['update_attachment'] = str(attachment)
    return result

def native_console_assets(folder,root=ROOT):
    source=root/'assets/windows/conpty'
    record=json.loads((source/'SOURCE.json').read_text(encoding='utf-8'))
    if set(record['files'])!={'x64/conpty.dll','x64/OpenConsole.exe','LICENSE.txt'}:raise ValueError('unexpected native console asset set')
    for name,expected in record['files'].items():
        path=source/name
        if path.stat().st_size!=expected['bytes'] or sha(path)!=expected['sha256']:raise ValueError('native console identity mismatch: '+name)
    for name in ('conpty.dll','OpenConsole.exe'):shutil.copy2(source/'x64'/name,folder/name)
    shutil.copy2(source/'LICENSE.txt',folder/'Microsoft-ConPTY-LICENSE.txt')
    shutil.copy2(source/'SOURCE.json',folder/'Microsoft-ConPTY-SOURCE.json')
    return {'package':record['package'],'version':record['version'],'architecture':record['architecture']}

def write_archive(folder,path):
    # Cargo registry license files may retain a reproducible Unix epoch mtime.
    # Clamp ZIP's legacy date range without changing file bytes or their hashes.
    with zipfile.ZipFile(path,'x',compression=zipfile.ZIP_DEFLATED,compresslevel=6,strict_timestamps=False) as archive:
        for item in sorted(Path(folder).rglob('*')):
            if item.is_file():archive.write(item,item.relative_to(folder).as_posix())

def math_font_notices(folder, font_root, root=ROOT):
    source=root/'assets/math-fonts'
    record=json.loads((source/'SOURCE.json').read_text(encoding='utf-8'))
    if set(record['files'])!={p.name for p in font_root.glob('*.ttf')}:
        raise ValueError('math font source set mismatch')
    for name,identity in record['files'].items():
        file=font_root/name
        if Path(name).name!=name or file.stat().st_size!=identity['bytes'] or sha(file)!=identity['sha256']:
            raise ValueError('math font identity mismatch: '+name)
    destinations={'OFL.txt':'KaTeX-FONT-LICENSE.txt','FONT_NOTICE.txt':'KaTeX-FONT-NOTICE.txt','RaTeX-LICENSE.txt':'RaTeX-LICENSE.txt'}
    if set(record['notices'])!=set(destinations):raise ValueError('math font notices incomplete')
    for name,destination in destinations.items():
        identity=record['notices'][name]
        file=source/name
        if file.stat().st_size!=identity['bytes'] or sha(file)!=identity['sha256']:
            raise ValueError('math font notice identity mismatch: '+name)
        if name!='RaTeX-LICENSE.txt' and (font_root/name).read_bytes()!=file.read_bytes():
            raise ValueError('math font original notice mismatch: '+name)
        shutil.copy2(file,folder/destination)
    shutil.copy2(source/'SOURCE.json',folder/'KaTeX-FONT-SOURCE.json')
    return {'crate_version':record['crate_version'],'source_record':'KaTeX-FONT-SOURCE.json','licenses':list(destinations.values())}

def dependencies(cargo,folder):
    metadata=json.loads(command(cargo+['metadata','--locked','--offline','--format-version','1','--filter-platform','x86_64-pc-windows-msvc']).stdout)
    inventory=[]
    math_fonts=None
    for package in sorted(metadata['packages'],key=lambda p:(p['name'],p['version'])):
        base=Path(package['manifest_path']).parent
        found=set()
        if package.get('license_file'):
            item=base/package['license_file']
            if item.is_file() and item.resolve().is_relative_to(base.resolve()):found.add(item)
        for item in base.iterdir():
            if item.is_file() and item.name.upper().startswith(('LICENSE','COPYING','NOTICE')):found.add(item)
        if package['name'].startswith('ratex-'):
            found.add(ROOT/'assets/math-fonts/RaTeX-LICENSE.txt')
        if package['name']=='ratex-katex-fonts':
            math_fonts=math_font_notices(folder,base/'fonts')
            if package['version']!=math_fonts['crate_version']:raise ValueError('math font crate version mismatch')
            found.update([base/'fonts/OFL.txt',base/'fonts/FONT_NOTICE.txt'])
        if package['name']=='onig_sys':
            native_license=base/'oniguruma/COPYING'
            if not native_license.is_file():raise ValueError('Oniguruma native license missing')
            found.add(native_license)
        copied=[]
        # The local workspace root has its own bundled LICENSE and separate font/vendor notices.
        if base!=ROOT:
            for item in sorted(found):
                if item.stat().st_size>1024*1024:continue
                target=folder/'licenses'/f"{package['name']}-{package['version']}"/item.name
                target.parent.mkdir(parents=True,exist_ok=True);shutil.copy2(item,target)
                copied.append(target.relative_to(folder).as_posix())
        inventory.append({'name':package['name'],'version':package['version'],'license_expression':package.get('license'),'repository':package.get('repository'),'license_files':copied,'license_text_available':bool(found)})
    (folder/'dependencies.json').write_text(json.dumps({'scope':'Cargo locked Windows-target metadata, not a binary-completeness claim','packages':inventory,'license_text_missing':[p['name']+'@'+p['version'] for p in inventory if not p['license_text_available']]},ensure_ascii=False,indent=2),encoding='utf-8')
    return math_fonts

def syntax_sources(root=ROOT):
    base=root/'assets/syntaxes'
    record=json.loads((base/'SOURCE.json').read_text(encoding='utf-8'))
    locked=next(p for p in tomllib.loads((root/'Cargo.lock').read_text(encoding='utf-8'))['package'] if p['name']=='two-face')
    if record['version']!=locked['version'] or record['cargo_archive_sha256']!=locked['checksum']:raise ValueError('syntax bundle identity mismatch')
    expected = {'LICENSES.json'}
    if 'editor_theme' in record:
        expected |= EDITOR_THEME_FILES
    names = [item['name'] for item in record['files']]
    if len(names) != len(expected) or set(names) != expected:
        raise ValueError('unexpected syntax license assets')
    for item in record['files']:
        path=base/item['name']
        if path.stat().st_size!=item['bytes'] or sha(path)!=item['sha256']:raise ValueError('syntax license identity mismatch')
    if 'editor_theme' in record:
        extension = json.loads((base/'Qoder-theme.package.json').read_bytes())
        if extension.get('license') != 'MIT':
            raise ValueError('editor theme original license missing')
    return record

def syntax_notices(folder,root=ROOT):
    record=syntax_sources(root)
    shutil.copy2(root/'assets/syntaxes/LICENSES.json',folder/'Syntax-LICENSES.json')
    shutil.copy2(root/'assets/syntaxes/SOURCE.json',folder/'SYNTAX-SOURCE.json')
    result = {'bundle':record['bundle'],'version':record['version'],
              'source_record':'SYNTAX-SOURCE.json','licenses':['Syntax-LICENSES.json']}
    if 'editor_theme' in record:
        shutil.copy2(root/'assets/file-icons/LICENSE.txt', folder/'Qoder-Editor-MIT-LICENSE.txt')
        shutil.copy2(root/'assets/syntaxes/Qoder-theme.package.json', folder/'Qoder-Editor-Theme-Extension.json')
        result['editor_theme'] = record['editor_theme']['name']
        result['licenses'].append('Qoder-Editor-MIT-LICENSE.txt')
    return result

def icon_notices(folder,root=ROOT):
    source=root/'assets/icons'
    destination=folder/'agent-icons'
    destination.mkdir()
    shutil.copy2(source/'SOURCE.json',destination/'SOURCE.json')
    for license_file in sorted(source.glob('LICENSE-*')):
        shutil.copy2(license_file,destination/license_file.name)

def file_icon_sources(root=ROOT):
    source=root/'assets/file-icons'
    record=json.loads((source/'SOURCE.json').read_text(encoding='utf-8'))
    for name,expected in record['files'].items():
        if Path(name).name!=name:raise ValueError('invalid file icon name')
        data=(source/name).read_bytes()
        if len(data)!=expected['bytes'] or hashlib.sha256(data).hexdigest()!=expected['sha256']:raise ValueError('file icon identity mismatch: '+name)
    if (record['bundle'] != 'Qoder AIcoding Seti'
            or set(record['licenses']) != set(SETI_NOTICES)
            or record['extension_manifest'] != SETI_EXTENSION_MANIFEST
            or not (SETI_NOTICES.keys() | {SETI_EXTENSION_MANIFEST}) <= record['files'].keys()
            or json.loads((source/SETI_EXTENSION_MANIFEST).read_bytes()).get('license') != 'MIT'):
        raise ValueError('file icon original license missing')
    return record

def file_icon_notices(folder,root=ROOT):
    source=root/'assets/file-icons';record=file_icon_sources(root)
    shutil.copy2(source/'SOURCE.json',folder/'FILE-ICONS-SOURCE.json')
    for original, name in SETI_NOTICES.items():
        shutil.copy2(source/original, folder/name)
    shutil.copy2(source/SETI_EXTENSION_MANIFEST, folder/SETI_PACKAGED_EXTENSION_MANIFEST)
    return {'bundle':record['bundle'],'revision':record['revision'],'source_record':'FILE-ICONS-SOURCE.json',
            'licenses':list(SETI_NOTICES.values()),'extension_manifest':SETI_PACKAGED_EXTENSION_MANIFEST}

def font_notices(folder,root=ROOT):
    source=root/'assets/fonts'
    record=json.loads((source/'SOURCE.json').read_text(encoding='utf-8'))
    for name,expected in record['files'].items():
        if Path(name).name!=name:raise ValueError('invalid font asset name')
        data=(source/name).read_bytes()
        if len(data)!=expected['bytes'] or hashlib.sha256(data).hexdigest()!=expected['sha256']:raise ValueError('font asset identity mismatch: '+name)
    shutil.copy2(source/'SOURCE.json',folder/'FONT-SOURCE.json')
    shutil.copy2(source/'LICENSE-Cascadia.txt',folder/'Cascadia-LICENSE.txt')
    result={'default_latin':record['default_family'],'cjk':'Microsoft YaHei UI (system)','source_record':'FONT-SOURCE.json','licenses':['Hack-LICENSE.txt','Cascadia-LICENSE.txt']}
    if 'LICENSE-JetBrainsMono.txt' in record['files']:
        shutil.copy2(source/'LICENSE-JetBrainsMono.txt',folder/'JetBrainsMono-LICENSE.txt')
        result['licenses'].append('JetBrainsMono-LICENSE.txt')
    if 'LICENSE-Codicons.txt' in record['files']:
        shutil.copy2(source/'LICENSE-Codicons.txt',folder/'Codicons-LICENSE.txt')
        result['licenses'].append('Codicons-LICENSE.txt')
    if 'terminal_choices' in record:result['terminal_choices']=record['terminal_choices']
    return result

def build(allow_dirty=False):
    if os.name!='nt':raise ValueError('native Windows packaging is unsupported on this OS; use Windows project.ps1, or verify an existing ZIP here')
    host=command(['rustc','-Vv']).stdout
    if 'host: x86_64-pc-windows-msvc' not in host:raise ValueError('packaging currently requires the x86_64-pc-windows-msvc host toolchain')
    git=command(['git','status','--porcelain=v1','--untracked-files=normal']).stdout
    dirty=bool(git.strip())
    if dirty and not allow_dirty:raise ValueError('worktree is dirty; commit first or explicitly use --allow-dirty for local acceptance')
    version=tomllib.loads((ROOT/'Cargo.toml').read_text(encoding='utf-8'))['package']['version']
    entries=release_notes(version)
    cargo=['cargo']
    local_network=ROOT/'.tools/cargo-network.toml'
    if local_network.exists():cargo+=['--config',str(local_network)]
    # Cargo is the build authority; never copy a potentially stale previous preview.
    result=subprocess.run(cargo+['build','--locked','--release','-j','4'],cwd=ROOT)
    if result.returncode:raise RuntimeError('release build failed')
    label=f"ai-terminal-v{version}-windows-x64-{datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%SZ')}-{uuid.uuid4().hex[:6]}"
    folder=ROOT/'output/packages'/label;folder.mkdir(parents=True,exist_ok=False)
    # Cargo metadata is authoritative, including CARGO_TARGET_DIR / build.target-dir.
    target=Path(json.loads(command(cargo+['metadata','--no-deps','--locked','--offline','--format-version','1']).stdout)['target_directory'])/'release'
    for name in ['ai-terminal.exe','ai-terminal-hook.exe','ai-terminal-cli.exe']:shutil.copy2(target/name,folder/name)
    shutil.copytree(ROOT/'skills/ai-terminal',folder/'skills/ai-terminal')
    (folder/'docs').mkdir()
    for name in ['cli.md','cli.en.md','skills.md','skills.en.md']:shutil.copy2(ROOT/'docs'/name,folder/'docs'/name)
    for name in CHANGELOGS:shutil.copy2(ROOT/name,folder/name)
    native=native_console_assets(folder)
    icon_notices(folder)
    shutil.copy2(ROOT/'assets/companions/SOURCE.json', folder/'COMPANION-AVATARS-SOURCE.json')
    fonts=font_notices(folder)
    syntaxes=syntax_notices(folder)
    for source,destination in [('LICENSE','LICENSE.txt'),('vendor/egui_term/LICENSE','egui-term-LICENSE.txt'),('assets/fonts/LICENSE.md','Hack-LICENSE.txt'),('assets/icons/LICENSE-lobe-icons','Lobe-Icons-LICENSE.txt'),('THIRD_PARTY_NOTICES.md','THIRD_PARTY_NOTICES.md')]:shutil.copy2(ROOT/source,folder/destination)
    shutil.copy2(ROOT/'THIRD_PARTY_NOTICES.en.md',folder/'THIRD_PARTY_NOTICES.en.md')
    (folder/'README.txt').write_text('ai-terminal '+version+'\n\n请完整解压。ai-terminal.exe、ai-terminal-hook.exe、ai-terminal-cli.exe、conpty.dll 和 OpenConsole.exe 必须放在同一目录。双击 ai-terminal.exe 默认进入 PowerShell；左上角＋可新建 PowerShell、CMD 或 Git Bash，在终端中输入 codex、claude、qoder、qodercn、kimi、zcode、traecli 或 agy。\n会话数据在 %LOCALAPPDATA%/ai-terminal；退出只回收本程序拥有的会话进程。\nCodex 默认使用原生状态与共享 agents 总览；旧版没有原生通知时，可显式运行 codex --no-daemon 并在 /hooks 审查兼容 hook。共享后台任务由 Codex 自身管理。Kimi 使用原生任务状态；TRAE 在 /hooks 审查本次任务 hook；社区 ZCode 使用无凭据基础设置快照接入开始／工具／完成，自定义配置时跳过接入。真实模型回合待用户验收，限制见双语更新日志。版本、源码与原生组件身份见 manifest.json；许可证随包携带。\n\nExtract the complete archive. Keep ai-terminal.exe, ai-terminal-hook.exe, ai-terminal-cli.exe, conpty.dll and OpenConsole.exe together. Double-click ai-terminal.exe for PowerShell; use + for PowerShell, CMD or Git Bash, then run codex, claude, qoder, qodercn, kimi, zcode, traecli or agy.\nSession data: %LOCALAPPDATA%/ai-terminal. Exit closes only owned sessions. Codex uses native lifecycle and the shared agents overview by default. Older CLIs without native events can run codex --no-daemon and review compatibility hooks in /hooks. Codex owns shared background tasks. Kimi uses native task events. Review TRAE session hooks in /hooks. Community ZCode uses a credential-free basic settings snapshot for start/tools/completion and skips injection for custom configuration. Real model-turn acceptance remains with the user; see the bilingual changelog for limitations. See manifest.json and the included licenses for source/runtime identity.\n',encoding='utf-8')
    with (folder/'README.txt').open('a',encoding='utf-8',newline='\n') as guide:
        guide.write('\n原生管理 CLI / Native management CLI: ai-terminal-cli.exe --help\nAgent Skill: skills/ai-terminal/SKILL.md; CLI: docs/cli.md / docs/cli.en.md; docs/skills.md / docs/skills.en.md.\n')
    math_fonts=dependencies(cargo,folder)
    if math_fonts is None:raise ValueError('locked math font dependency missing')
    head=command(['git','rev-parse','--verify','HEAD'],check=False)
    manifest={'format_version':2,'version':version,'platform':'windows-x64','git_commit':head.stdout.strip() if head.returncode==0 else None,'dirty':dirty,'rustc':command(['rustc','-V']).stdout.strip(),'source_sha256':source_identity(),'source_scope':'Cargo manifests/lock, build.rs, production Rust, local egui_glow sources/shaders, winit build sources/assets, alacritty_terminal/vte manifests/sources, font/icon/branding/companion/native-console assets','native_console':native,'build':'cargo build --locked --release','published':False,'files':{}}
    manifest['source_scope']+=', bilingual changelog, public management skill and CLI documentation'
    skill = skill_bundle.metadata((ROOT/'skills/ai-terminal/version.json').read_bytes())
    manifest['management_cli']={'schema_version':1,'executable':'ai-terminal-cli.exe','skill':'skills/ai-terminal/SKILL.md',
                                'skill_version':skill['version'],'minimum_cli_version':skill['minimum_cli_version']}
    manifest['source_scope']+=', syntax license/provenance assets'
    manifest['syntaxes']=syntaxes
    manifest['fonts']=fonts
    manifest['math_fonts']=math_fonts
    manifest['source_scope']+=', KaTeX math font identities and RaTeX licenses'
    manifest['file_icons']=file_icon_notices(folder)
    manifest['source_scope']+=', file icon theme/font/license/provenance assets'
    for item in sorted(folder.rglob('*')):
        if item.is_file():manifest['files'][item.relative_to(folder).as_posix()]={'bytes':item.stat().st_size,'sha256':sha(item)}
    (folder/'manifest.json').write_text(json.dumps(manifest,ensure_ascii=False,indent=2),encoding='utf-8')
    archive=folder.parent/(folder.name+'.zip')
    partial=archive.with_name(archive.name+'.partial')
    write_archive(folder,partial)
    verify_archive(partial)
    os.replace(partial,archive)
    result=verify_archive(archive)
    archive.with_suffix('.sha256').write_text(result['sha256']+'  '+archive.name+'\n',encoding='ascii')
    attachment = write_update_attachment(archive, result, dirty, entries)
    result = verify_archive(archive)
    print(json.dumps(result,ensure_ascii=False,indent=2));print('Artifact:',archive)
    print('Update attachment:', attachment)
    return archive

def main():
    parser=argparse.ArgumentParser(description=__doc__,formatter_class=argparse.RawDescriptionHelpFormatter)
    sub=parser.add_subparsers(dest='action',required=True)
    builder=sub.add_parser('build');builder.add_argument('--allow-dirty',action='store_true')
    verifier=sub.add_parser('verify');verifier.add_argument('path',type=Path)
    args=parser.parse_args()
    try:
        if args.action=='build':build(args.allow_dirty)
        else:print(json.dumps(verify_archive(args.path if args.path.is_absolute() else ROOT/args.path),ensure_ascii=False,indent=2))
        return 0
    except (ValueError,RuntimeError,OSError,KeyError,zipfile.BadZipFile,subprocess.CalledProcessError) as error:
        print('Packaging failed: '+str(error),file=sys.stderr)
        if isinstance(error,subprocess.CalledProcessError) and error.stderr:print(error.stderr[:1500],file=sys.stderr)
        return 1

if __name__=='__main__':sys.exit(main())
