# Browser sign-in for MailWake

Use a local interactive terminal with an unlocked OS keyring and a default browser on the same computer. Choose a new profile name (`demo` is reserved). Existing app-password profiles still use `setup`.

## Gmail

1. Create a project in [Google Cloud](https://console.cloud.google.com/). Configure Google Auth Platform branding, audience and support contact. For External testing, add your mailbox as a test user.
2. Under Data Access add `https://mail.google.com/`. This is the restricted scope required for [IMAP and SMTP](https://developers.google.com/workspace/gmail/imap/xoauth2-protocol), **including send and delete authority even without `--smtp`**. MailWake enforces its own sending restriction. Public distribution may require verification; external testing grants may expire after seven days.
3. Under Clients create an OAuth client of type **Desktop app**, not Web. Use its client ID and desktop client secret at the prompts. The [desktop loopback redirect](https://developers.google.com/identity/protocols/oauth2/native-app) uses `http://127.0.0.1:<ephemeral-port>/`; do not configure an out-of-band code flow.
4. Run `mailwake --profile personal oauth gmail`. Sign in to the mailbox you entered. Workspace administrators may need to allow IMAP and the OAuth app.

## Microsoft Outlook / Exchange Online

1. In [Microsoft Entra](https://entra.microsoft.com/) create an App registration for accounts in any organizational directory and personal Microsoft accounts (the app uses `/common` v2). Copy the Application (client) ID.
2. Under Authentication add **Mobile and desktop applications**, redirect `http://localhost` (dynamic loopback port). Use a public desktop client, not an SPA or web client. Do not create a client secret.
3. Configure [delegated Exchange permissions](https://learn.microsoft.com/en-us/exchange/client-developer/legacy-protocols/how-to-authenticate-an-imap-pop-smtp-application-by-using-oauth) `IMAP.AccessAsUser.All` and, only for sending, `SMTP.Send`. MailWake requests `offline_access` and the `https://outlook.office.com/` protocol scopes, not Graph Mail permissions. Obtain administrator consent if required. Enable IMAP for the mailbox; sending also requires authenticated SMTP permitted by tenant and mailbox policy.
4. Run `mailwake --profile work oauth outlook` and enter the mailbox and application ID.

## Operation and recovery

- Browser sign-in uses authorization code + S256 PKCE, random state and a loopback-only callback (three minutes). Setup checks read-only IMAP over TLS on port 993 (`imap.gmail.com` or `outlook.office365.com`) before saving. Check with `mailwake --profile work doctor` and `mailwake --profile work inbox`. Doctor does not test SMTP.
- Sending is off by default even if local drafts are enabled. To opt in at registration, use e.g. `mailwake --profile outbound oauth outlook --smtp`. This enables drafts and XOAUTH2 over required STARTTLS on port 587 (`smtp.gmail.com` or `smtp.office365.com`). Only CLI `approve ID` with exact recipient confirmation submits; MCP cannot approve. Never retry an uncertain submission without checking delivery.
- The OS keyring (`network.x3n.mailwake.v1`, account = profile) holds client settings and refresh token. Access tokens stay in memory; each connection refreshes and saves any rotated token before use. Avoid concurrent processes for one profile. Do not put client secrets, codes or tokens in arguments, logs or source control. Desktop clients cannot keep a shared app secret confidential.
- If consent expires or is revoked, register a new profile. To disconnect, revoke the app grant with your provider and remove the corresponding keyring entry. Local drafts remain separate; review pending drafts before reusing a profile name. Linux native keyring availability and persistence depend on the session.

Offline checks after dependencies are cached: `cargo test --locked --offline`. Tests use synthetic exchanges and the offline demo, not live accounts.
