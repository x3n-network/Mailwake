"""Exercise named, revoked and legacy stdio sessions in a disposable demo home."""
import asyncio
import base64
import json
import os
import secrets
import subprocess
import tempfile
from contextlib import asynccontextmanager
from pathlib import Path

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client


async def test():
    exe = (Path('target/debug') / ('mailwake.exe' if os.name == 'nt' else 'mailwake')).resolve()
    with tempfile.TemporaryDirectory() as temp:
        env = {'MAILWAKE_HOME': str(Path(temp) / 'private')}
        def cli(*args, ok=True):
            clean = {k:v for k,v in os.environ.items() if not k.startswith('MAILWAKE_')}
            result = subprocess.run([exe, '--profile', 'demo', '--json', *args],
                                    capture_output=True, env={**clean, **env}, timeout=15)
            assert (result.returncode == 0) == ok, (args[0], result.returncode)
            return json.loads(result.stdout if ok else result.stderr)

        @asynccontextmanager
        async def session(name=None, token=None):
            args = ['--profile', 'demo', 'mcp']
            if name:
                args.extend(['--agent', name])
            params = StdioServerParameters(command=str(exe), args=args,
                env={**env, **({'MAILWAKE_AGENT_TOKEN': token} if token else {})})
            async with stdio_client(params) as streams, ClientSession(*streams) as client:
                await client.initialize()
                assert {t.name for t in (await client.list_tools()).tools} == {
                    'inbox','search','read','thread','attachments','drafts','draft','reply'}
                async def call(tool, ok=True, **args):
                    result = await client.call_tool(tool, args)
                    assert result.is_error == (not ok), tool
                    return result.structured_content
                yield call

        cli('reply', 'demo-2', '--body', 'operator only')
        async with session() as legacy:
            assert len((await legacy('drafts'))['items']) == 1
            def add(name, preset='assistant'):
                return cli('agent','add',name,'--preset',preset)['token']
            first = add('first')
            second = add('second')
            reader = add('reader','readonly')
            await legacy('drafts', False)
            await legacy('inbox', False)
        async with session('first', second) as wrong:
            await wrong('read', False, id='demo-2')
        async with session('reader', reader) as read:
            await read('inbox')
            await read('drafts', False)
            await read('reply', False, id='demo-2', body='not saved')
        async with session('first', first) as one, session('second', second) as two:
            assert not (await one('drafts'))['items']
            mine = await one('reply', id='demo-2', body='private reply')
            other = await two('draft', to='team@example.org', subject='separate', body='other')
            for call, receipt in [(one,mine),(two,other)]:
                items = (await call('drafts'))['items']
                assert [i['id'] for i in items] == [receipt['id']]
                assert 'body' not in items[0]
            cli('agent','revoke','first')
            await one('drafts', False)
            await one('reply', False, id='demo-2', body='not saved')
            await two('inbox')
        cli('agent','add','first','--preset','assistant',ok=False)
        assert len(cli('drafts')) == 3
        events = json.dumps(cli('agent','audit'))
        assert 'first' in events and 'second' in events and 'reply' in events
        assert all(s not in events + json.dumps(cli('agent','list')) for s in
                   [first,second,reader,'private reply','team@example.org'])
        env['MAILWAKE_VAULT_KEY'] = base64.b64encode(secrets.token_bytes(32)).decode()
        cli('vault','enable')
        async with session('second', second) as two:
            assert [i['id'] for i in (await two('drafts'))['items']] == [other['id']]
            await two('reply', id='demo-2', body='encrypted reply')
        assert len(cli('drafts')) == 4
        for i in range(26):
            cli('reply','demo-2','--body',str(i))
        async with session('second', second) as two:
            items = (await two('drafts'))['items']
            assert len(items) == 2 and items[-1]['id'] == other['id']
        cli('agent','revoke','second')
        cli('agent','revoke','reader')
        async with session() as unnamed:
            await unnamed('inbox', False)
        print('Named MCP isolation, live revocation, audit and encrypted queue OK')


if __name__ == '__main__':
    asyncio.run(test())
