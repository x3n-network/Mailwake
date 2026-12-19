import asyncio, json, os, subprocess, tempfile
from pathlib import Path
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

async def test():
    with tempfile.TemporaryDirectory() as d:
        exe = Path('target/debug') / ('mailwake.exe' if os.name == 'nt' else 'mailwake')
        config = json.loads(subprocess.check_output([exe.resolve(), 'integrate', 'grokbot'], timeout=15))
        server = config['mcpServers']['mailwake']
        assert server['executionTarget'] == 'desktop'
        assert Path(server['command']).samefile(exe) and server['args'] == ['--profile', 'demo', 'mcp']
        params = StdioServerParameters(command=server['command'], args=server['args'], env={'MAILWAKE_HOME': d})
        async with stdio_client(params) as streams, ClientSession(*streams) as client:
            await client.initialize()
            tools = {t.name for t in (await client.list_tools()).tools}
            print(sorted(tools))
            assert tools == {'inbox','search','read','thread','attachments','draft','reply','drafts'}
            async def call(name, **args):
                r = await client.call_tool(name,args)
                assert not r.is_error, r
                assert r.content[0].type == 'text'
                return json.loads(r.content[0].text)
            item = (await call('inbox'))['items'][0]
            thread = await call('thread',id=item['id'])
            assert thread['items'][0] == (await call('search',query='launch'))['items'][0]
            assert thread['items'][-1] == item
            page = await call('search', subject='schedule', has_attachment=True)
            assert [m['id'] for m in page['items']] == ['demo-4']
            view = await call('read', id='demo-4', clean=True, latest_only=True, max_chars=4)
            assert view['untrusted'] and view['truncated'] and len(view['body']) == 4
            compact = await call('thread', id='demo-4', compact=True)
            assert [m['id'] for m in compact['items']] == [m['id'] for m in thread['items']]
            assert all('message_id' not in m for m in compact['items'])
            parts = await call('attachments',id=item['id'])
            assert parts['items'][0]['filename'] == 'checklist.txt'
            assert 'Friday' not in json.dumps(parts)

            assert not list(Path(d).iterdir())
            assert (await call('read',id=item['id']))['untrusted']
            reply = await call('reply',id=item['id'],body='Friday works.')
            assert reply['status']=='pending'
            assert (await call('drafts'))[0]['id']==reply['id']
            from mcp.shared.exceptions import MCPError
            try:
                await client.call_tool('approve',{'id':reply['id']})
            except MCPError as err:
                assert 'tool not found' in str(err)
            else:
                raise AssertionError('Approval must not exist on MCP')
            assert (await call('drafts'))[0]['status'] == 'pending'
            print('demo read, search, reply, persistence and approval denial OK')

asyncio.run(test())
