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

from jsonschema import Draft202012Validator
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client


async def test(encrypted):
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
        async def session(name=None, token=None, access="assistant"):
            extra = ['--agent', name] if name else []
            config = cli('integrate', 'generic', *extra)['mcpServers']['mailwake']
            args = ['--profile', 'demo', 'mcp', *extra]
            assert config == {'command': str(exe), 'args': args}
            params = StdioServerParameters(command=str(exe), args=args,
                env={**env, **({'MAILWAKE_AGENT_TOKEN': token} if token else {})})
            async with stdio_client(params) as streams, ClientSession(*streams) as client:
                await client.initialize()
                tools = {t.name: t for t in (await client.list_tools()).tools}
                reads = {'inbox','search','read','thread','attachments'}
                expected = {'assistant': reads | {'draft','reply','drafts'}, 'readonly': reads, 'denied': set()}
                assert set(tools) == expected[access]
                async def call(tool, ok=True, **args):
                    result = await client.call_tool(tool, args)
                    assert result.is_error == (not ok), tool
                    if not ok:
                        diagnostic = 'permission_denied' if access == 'readonly' else 'agent authorization denied'
                        assert diagnostic in str(result.content)
                        if access != 'readonly':
                            assert not (await client.list_tools()).tools
                    if ok and tool == 'drafts':
                        page = result.structured_content
                        assert page is not None
                        schema = tools['drafts'].output_schema
                        assert schema is not None
                        Draft202012Validator(schema).validate(page)
                        assert result.content[0].type == 'text'
                        assert json.loads(result.content[0].text) == page['items']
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
        async with session('first', second, 'denied') as wrong:
            await wrong('read', False, id='demo-2')
        async with session('reader', reader, 'readonly') as read:
            await read('inbox')
            await read('drafts', False)
            await read('drafts', False, limit=1, before=100)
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
        if encrypted:
            env['MAILWAKE_VAULT_KEY'] = base64.b64encode(secrets.token_bytes(32)).decode()
            cli('vault','enable')
        async with session('second', second) as two:
            assert [i['id'] for i in (await two('drafts'))['items']] == [other['id']]
            second_receipt = await two('reply', id='demo-2', body='second reply')
        assert len(cli('drafts')) == 4
        for i in range(26):
            cli('reply','demo-2','--body',str(i))
        async with session('second', second) as two:
            items = (await two('drafts'))['items']
            assert len(items) == 2 and items[-1]['id'] == other['id']
        pager = add('pager')
        async with session('second', second) as two, session('pager', pager) as pages:
            # Seed interleaved owners, with enough drafts to exceed the legacy cap.
            expected = [[other['id'], second_receipt['id']], []]
            for i in range(28):
                expected[0].append((await two('reply', id='demo-2', body='owner one'))['id'])
                expected[1].append((await pages('reply', id='demo-2', body='owner two'))['id'])
                if i % 7 == 0:
                    cli('reply', 'demo-2', '--body', 'operator draft')
            for call, ids in zip((two, pages), expected):
                ids = list(reversed(ids))
                first_page = await call('drafts')
                assert [x['id'] for x in first_page['items']] == ids[:25]
                assert first_page['has_more'] and first_page['next_before'] == ids[24]
                assert [x['id'] for x in (await call('drafts', before=ids[24]))['items']] == ids[25:]
                assert [x['id'] for x in (await call('drafts', limit=50))['items']] == ids
                seen = []
                before = None
                for start in range(0, len(ids), 7):
                    page = await call('drafts', limit=7, before=before)
                    batch = [r['id'] for r in page['items']]
                    assert batch == ids[start:start+7]
                    assert all('body' not in r and 'parent' not in r for r in page['items'])
                    seen.extend(batch)
                    more = len(seen) < len(ids)
                    assert page['has_more'] is more
                    assert page['next_before'] == (seen[-1] if more else None)
                    before = page['next_before']
                assert seen == ids
                assert await call('drafts', before=ids[-1]) == {
                    'items': [], 'has_more': False, 'next_before': None}
            cursor = (await pages('drafts', limit=1))['next_before']
            cli('agent','revoke','pager')
            await pages('drafts', False, before=cursor)
        cli('agent','revoke','second')
        cli('agent','revoke','reader')
        async with session(access='denied') as unnamed:
            await unnamed('inbox', False)
        latest = cli('agent','audit')
        assert len(latest['events']) == 50 and latest['has_more']
        assert all(len(row['at'].split('.')[-1]) == 3 for row in latest['events'])
        def history(*filters):
            rows, cursor = [], []
            for _ in range(40):
                page = cli('agent','audit','--limit','9',*filters,*cursor)
                rows.extend(page['events'])
                if not page['has_more']:
                    assert page['next_before'] is None
                    ids = [r['id'] for r in rows]
                    assert ids == sorted(set(ids), reverse=True)
                    return rows
                assert len(page['events']) == 9 and page['next_before'] == rows[-1]['id']
                cursor = ['--before', str(page['next_before'])]
            raise AssertionError('audit did not terminate')
        rows = history()
        assert rows[:50] == latest['events']
        assert history('--agent','pager') == [r for r in rows if r['name']=='pager']
        assert history('--agent','reader','--status','denied') == [r for r in rows if r['name']=='reader' and r['status']=='denied']
        for args in [('--before','0'),('--limit','51'),('--status','bad'),('--agent','bad.name')]:
            cli('agent','audit',*args,ok=False)
        print(f'Named MCP isolation, live revocation, audit and pagination OK (encrypted={encrypted})')


if __name__ == '__main__':
    asyncio.run(test(encrypted=False))
    asyncio.run(test(encrypted=True))
