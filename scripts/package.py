"""Package only the native executable and named public documents. Run from repo root."""
from pathlib import Path
import hashlib
import json
import platform
import subprocess
import tempfile
import tomllib
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

version = tomllib.loads(Path('Cargo.toml').read_text())['package']['version']
os_name = platform.system().lower()
arch = {'amd64': 'x86_64', 'arm64': 'aarch64'}.get(platform.machine().lower(), platform.machine().lower())
exe = 'mailwake.exe' if os_name == 'windows' else 'mailwake'
binary = Path('target/release') / exe
if subprocess.check_output([binary, '--version'], text=True).strip() != f'mailwake {version}':
    raise SystemExit('Rebuild the release binary first')
def smoke(path):
    def run(*args):
        return json.loads(subprocess.check_output([path.resolve(), *args, '--json'], timeout=15))
    if run('check')['mode'] != 'demo' or not run('capabilities')['simulation']:
        raise SystemExit('Unexpected default profile')
    if 'INBOX' not in [item['name'] for item in run('folders')['items']]:
        raise SystemExit('Missing demo folders')
    if run('policy', '--preset', 'readonly')['desired']['send'] is not False:
        raise SystemExit('Invalid read-only preset')
    hits = run('search', '--subject', 'schedule', '--has-attachment')
    if [m['id'] for m in hits['items']] != ['demo-4']:
        raise SystemExit('Invalid attachment search')
    view = run('read', 'demo-4', '--clean', '--latest-only', '--max-chars', '4')
    if len(view['body']) != 4 or not view['truncated']:
        raise SystemExit('Invalid bounded read')
    context = run('context', 'demo-4', '--max-chars', '7')
    digest = run('digest', '--limit', '1')
    baseline = run('changes')
    server = run('integrate', 'generic')['mcpServers']['mailwake']
    for client, target in [('grokbot', 'desktop'), ('grokbot-box', 'box')]:
        if run('integrate', client) != {'mcpServers': {'mailwake': {**server, 'executionTarget': target}}}:
            raise SystemExit(f'Incorrect {client} configuration')
    commands = {node['name'] for node in run('schema')['commands']}
    if (context['items'][0]['body'] != 'Here is' or not context['truncated']
            or digest['items'][0]['id'] != 'demo-4' or not baseline['baseline']
            or baseline['items'] or run('doctor', '--offline')['checks']['imap'] != 'not_tested'
            or Path(server['command']).resolve() != path.resolve()
            or server['args'] != ['--profile', 'demo', 'mcp'] or 'watch' not in commands):
        raise SystemExit('Missing or incorrect agent workflow behavior')
    return run('inbox', '--limit', '1'), run('attachments', 'demo-4'), view, hits, context, digest, baseline

expected = smoke(binary)
if expected != smoke(Path('target/debug') / exe):
    raise SystemExit('Debug and release disagree')
files = {exe: binary}
for name in ('LICENSE', 'README.md', 'CHANGELOG.md', 'SECURITY.md', 'OAUTH.md', 'MESSAGES.md', 'ACCOUNTS.md', 'MAILBOX.md', 'OUTGOING.md', 'INTEGRATIONS.md', 'MONITOR.md', 'assets/mailwake.svg', 'fixtures/checklist.eml', 'skills/mailwake/SKILL.md'):
    files[name] = Path(name)
archive = Path('dist') / f'mailwake-{version}-{os_name}-{arch}.zip'
if archive.parent.is_symlink():
    raise SystemExit('Refusing symlink output')
archive.parent.mkdir(exist_ok=True)
with ZipFile(archive, 'x') as z:
    for name, path in files.items():
        if not path.is_file() or path.is_symlink() or not path.resolve().is_relative_to(Path.cwd()):
            raise ValueError(name)
        info = ZipInfo(name)
        info.create_system = 3
        info.external_attr = (0o100755 if name == exe else 0o100644) << 16
        z.writestr(info, path.read_bytes(), compress_type=ZIP_DEFLATED)
with ZipFile(archive) as z:
    if 'CHANGELOG.md' not in z.namelist():
        raise SystemExit('Missing release history')
    if z.namelist() != list(files) or any(z.read(n) != p.read_bytes() for n, p in files.items()):
        raise SystemExit('Archive check failed')
    with tempfile.TemporaryDirectory() as d:
        unpacked = Path(z.extract(exe, d))
        unpacked.chmod(0o700)
        if smoke(unpacked) != expected:
            raise SystemExit('Packaged binary failed verification')
with Path(str(archive)+'.sha256').open('x', encoding='ascii', newline='\n') as out:
    out.write(f'{hashlib.sha256(archive.read_bytes()).hexdigest()}  {archive.name}\n')
print(archive)
