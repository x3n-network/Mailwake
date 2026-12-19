# MailWake development

Base: v0.1.0 (6e962bc), five native build jobs passed. Local branch `feature/local-agent-workflows` is not a release.

The integration owner handles diagnostics, briefing commands, packaging and acceptance. Isolated work covers provider timeouts, concurrent local storage, incremental arrivals and client configuration. Each change needs a synthetic regression. No real mailbox access or client configuration edits are part of these checks.

Integrated all four worktrees. Local macOS verification: 73 locked Rust tests, formatting, strict all-target Clippy, debug and release builds, and the eight-tool MCP smoke test passed. The isolated website build passed eight tests. Review and cross-platform release checks remain separate. Local tests do not verify live OAuth, website deployment or public package installation.
