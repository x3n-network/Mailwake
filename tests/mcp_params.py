"""Direct stdio regression: uv run --offline --with mcp==2.3.0 python tests/mcp_params.py"""
import asyncio
import os
import tempfile
from pathlib import Path

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
from mcp.shared.exceptions import MCPError


async def test():
    exe = Path('target/debug') / ('mailwake.exe' if os.name == 'nt' else 'mailwake')
    with tempfile.TemporaryDirectory() as root:
        params = StdioServerParameters(
            command=str(exe.resolve()), args=['--profile', 'demo', 'mcp'],
            env={'MAILWAKE_HOME': str(Path(root) / 'private')},
        )
        async with stdio_client(params) as streams, ClientSession(*streams) as client:
            await client.initialize()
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
            assert drafts.structured_content == {'items': []}
            print('Sanitized MCP argument errors OK')


if __name__ == '__main__':
    asyncio.run(test())
