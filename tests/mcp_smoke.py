import asyncio, json, os, subprocess, tempfile
from pathlib import Path
from jsonschema import Draft202012Validator
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

async def test(target='grokbot', machine='desktop'):
    with tempfile.TemporaryDirectory() as d:
        exe = Path('target/debug') / ('mailwake.exe' if os.name == 'nt' else 'mailwake')
        config = json.loads(subprocess.check_output([exe.resolve(), 'integrate', target], timeout=15))
        server = config['mcpServers']['mailwake']
        assert server['executionTarget'] == machine
        assert Path(server['command']).samefile(exe) and server['args'] == ['--profile', 'demo', 'mcp']
        params = StdioServerParameters(command=server['command'], args=server['args'], env={'MAILWAKE_HOME': d})
        async with stdio_client(params) as streams, ClientSession(*streams) as client:
            info = (await client.initialize()).server_info
            assert info.name == 'mailwake' and info.version == subprocess.check_output([exe, '--version'],text=True).split()[1]
            validators = {}
            for t in (await client.list_tools()).tools:
                assert t.output_schema and t.output_schema['type'] == 'object', t.name
                Draft202012Validator.check_schema(t.output_schema)
                validators[t.name] = Draft202012Validator(t.output_schema)
                assert not validators[t.name].is_valid({})
                assert t.input_schema.get('additionalProperties') is False, t.name
                assert t.annotations is not None and t.annotations.read_only_hint == (t.name not in ('draft','reply'))
                if t.name in ('inbox','search'):
                    assert '"minimum": 1' in json.dumps(t.input_schema['properties']['limit'])
            tools = {t.name for t in (await client.list_tools()).tools}
            print(sorted(tools))
            assert tools == {'inbox','search','read','thread','attachments','draft','reply','drafts'}
            async def call(name, **args):
                r = await client.call_tool(name,args)
                assert not r.is_error, r
                assert r.content[0].type == 'text'
                text = json.loads(r.content[0].text)
                assert r.structured_content == (dict(items=text) if name=='drafts' else text)
                validators[name].validate(r.structured_content)
                return text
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
            from mcp.shared.exceptions import MCPError
            for name, args in [('reply',dict(id='demo-2',body='Hi',approve=True)),
                               ('draft',dict(to='a@example.org',subject='Hi',body='Hello',send=True)),
                               ('read',dict(id='demo-2',extra=True)),('thread',dict(id='demo-2',extra=True)),
                               ('drafts',dict(extra=True)), ('inbox',dict(folder='Archive')),
                               ('attachments',dict(id='demo-2',index=1)),('search',dict(extra=True)),
                               ('reply',dict(id='demo-2',body='@file.txt'))]:
                try:
                    assert (await client.call_tool(name,args)).is_error, name
                except MCPError as err:
                    assert err.error.code == -32602
            bad = await client.call_tool('reply', dict(id='demo-2', body='-'))
            assert bad.is_error and bad.content[0].type == 'text' and '--body-file' not in bad.content[0].text
            assert await call('drafts') == []
            assert thread['untrusted']
            for name in ('send','archive','mark_read','move','delete','extract','reject','review','edit','history','approvals'):
                try:
                    await client.call_tool(name, {})
                except MCPError as err:
                    assert 'tool not found' in str(err)
                else:
                    raise AssertionError(name)
            context = await call('thread',id='demo-4',max_chars=7)
            assert context['items'][0]['body'] == 'Here is'
            assert context['header_window'] == 50 and context['omitted_ids'] == ['demo-3', 'demo-2']
            for field, invalid in [('header_window', '50'), ('omitted_ids', [2])]:
                assert not validators['thread'].is_valid({k:v for k,v in context.items() if k != field}), field
                assert not validators['thread'].is_valid({**context, field: invalid}), field
            complete = await call('thread', id='demo-4', max_chars=65536)
            assert complete['omitted_ids'] == [] and complete['omitted'] == 0
            assert (context['returned'],context['omitted'],context['truncation_reason']) == (1,2,'character_budget')
            assert (await call('draft',to='sam@example.org',subject='Hello',body='@sam'))['body']=='@sam'
            reply = await call('reply',id=item['id'],body='Friday works.')
            assert reply['body']=='Friday works.' and reply['parent']=='4@example.org'
            assert reply['status']=='pending'
            assert reply['revision'] == 1 and reply['expires_at'].endswith('Z')
            for field in ('revision','expires_at'):
                assert not validators['reply'].is_valid({k:v for k,v in reply.items() if k != field})
            assert all('body' not in row and 'parent' not in row for row in await call('drafts'))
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
asyncio.run(test('grokbot-box','box'))
