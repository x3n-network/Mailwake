"""Direct stdio regression: uv run --offline --with mcp==2.3.0 python tests/mcp_params.py"""
import asyncio
import json
import os
import subprocess
import tempfile
from pathlib import Path

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
from mcp.shared.exceptions import MCPError


def check_wire(exe):
    # The SDK rejects non-object arguments before they reach the server.
    with tempfile.TemporaryDirectory() as root:
        env = {k:v for k,v in os.environ.items() if not k.startswith('MAILWAKE_')}
        env['MAILWAKE_HOME'] = str(Path(root) / 'private')
        with subprocess.Popen([exe, '--profile', 'demo', 'mcp'], env=env,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as proc:
            assert proc.stdin and proc.stdout
            reader = proc.stdout
            def rpc(i, method, params):
                msg = dict(jsonrpc='2.0', method=method, params=params)
                if i:
                    msg['id'] = i
                print(json.dumps(msg), file=proc.stdin, flush=True)
                if i:
                    response = json.loads(reader.readline())
                    assert response['id'] == i
                    return response
                return {}
            assert 'result' in rpc(1, 'initialize', dict(protocolVersion='2025-06-18',
                capabilities={}, clientInfo=dict(name='demo', version='1')))
            rpc(None, 'notifications/initialized', {})
            for i, value in enumerate(['PRIVATE_CANARY', [1,2], True, 42], 2):
                err = rpc(i, 'tools/call', dict(name='inbox', arguments=value))['error']
                assert err['code'] == -32602 and 'PRIVATE_CANARY' not in str(err), err['code']
            assert rpc(6, 'unknown/method', {})['error']['code'] == -32601
            assert len(rpc(7, 'tools/list', {})['result']['tools']) == 8
            proc.stdin.close()
            assert proc.wait(timeout=5) == 0 and not proc.stdout.read()


async def test():
    exe = Path('target/debug') / ('mailwake.exe' if os.name == 'nt' else 'mailwake')
    check_wire(exe.resolve())
    with tempfile.TemporaryDirectory() as root:
        params = StdioServerParameters(
            command=str(exe.resolve()), args=['--profile', 'demo', 'mcp'],
            env={'MAILWAKE_HOME': str(Path(root) / 'private')},
        )
        async with stdio_client(params) as streams, ClientSession(*streams) as client:
            await client.initialize()
            for filters in [dict(has_attachment=True), dict(unread=True), dict(subject='schedule'),
                            {'from': 'sam'}, dict(since='7d')]:
                expected = await client.call_tool('search', filters)
                actual = await client.call_tool('search', dict(query='', **filters))
                assert not actual.is_error and actual.structured_content == expected.structured_content
            for invalid in [dict(query=''), dict(query='', unread=False), dict(query=' ', has_attachment=True)]:
                assert (await client.call_tool('search', invalid)).is_error
            marker = 'PRIVATE_CANARY'
            cases = [
                ('inbox', {'limit': marker}, 'limit', 'integer'),
                ('search', {'has_attachment': marker}, 'has_attachment', 'boolean'),
                ('read', {'id': 'demo-4', 'max_chars': 0}, 'max_chars', 'positive'),
                ('thread', {'id': 'demo-4', 'compact': marker}, 'compact', 'boolean'),
                ('attachments', {}, 'id', 'required'),
                ('draft', {'to': 'a@example.org', 'subject': marker}, 'body', 'required'),
                ('reply', {'id': 'demo-4', 'body': 987654321}, 'body', 'string'),
                ('drafts', {marker: True}, 'unknown', 'argument'),
            ]
            for name, args, field, hint in cases:
                result = await client.call_tool(name, args)
                assert result.is_error and result.content[0].type == 'text', name
                message = result.content[0].text.lower()
                assert marker not in str(result) and '987654321' not in str(result), message
                assert field in message and hint in message, message
                assert not any(raw in message for raw in ('missing field', 'invalid type', 'unknown field'))
            try:
                await client.call_tool('unavailable_tool', {marker: True})
            except MCPError as exc:
                assert 'tool not found' in str(exc) and marker not in str(exc.error)
            else:
                raise AssertionError('absent tool was routed')
            drafts = await client.call_tool('drafts', {})
            assert drafts.structured_content == {'items': [], 'has_more': False, 'next_before': None}
            for args in [{'limit': n} for n in (0, -1, 51, 1.5, marker)] + [
                {'before': n} for n in (0, -1, 2**63, marker)
            ]:
                bad = await client.call_tool('drafts', args)
                assert bad.is_error and marker not in str(bad)
            print('Sanitized MCP argument errors OK')


if __name__ == '__main__':
    asyncio.run(test())
