# Contributing

Use stable Rust (1.98+) and start with the offline demo. On Debian or Ubuntu, install `build-essential pkg-config cmake libssl-dev` before building. Run the verification commands in the README and include a focused regression test in each pull request. The MCP test needs Python and the pinned SDK; it does not require a mailbox.

Keep changes to permissions, wire responses and CLI help consistent. Include a denial test for every new privileged operation. Prefer local synthetic fixtures using example.org. Never attach actual mail, profiles, database files, session logs, screenshots of a mailbox or access tokens. See [SECURITY.md](SECURITY.md) for the trust boundary.
