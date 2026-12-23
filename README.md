# <img src="web/public/favicon.svg" width="30" alt=""> Obsidian MCP

A single-container MCP server for one Obsidian Sync vault. Rust serves the dashboard and MCP endpoint. Obsidian Headless maintains a local Markdown copy. SQLite FTS5 indexes changes so ordinary tool calls work against local storage.

## Start

Install Docker with Compose, clone the repository and run:

```sh
docker compose up -d --build
docker compose exec obsidian-mcp cat /data/owner
```

Open [localhost:8731](http://localhost:8731). Enter the one-time setup key printed above and choose a WebUI username and password. The first successful claim disables the key and deletes its file. The password is stored as an Argon2id hash. Sign in with the local account for management and OAuth approval, including before you connect Obsidian. Sessions last 12 hours and sign-out revokes the current session. Keep the setup key and dashboard password out of MCP clients.

The service binds to loopback by default. For remote use, put a trusted HTTPS reverse proxy or tunnel in front of it, preserve the public Host header and set `PUBLIC_URL=https://notes.example.org` in a local `.env` before starting. Never send owner or Sync credentials over unencrypted networks.

## Connect a vault

Back up your vault first. [Obsidian Headless](https://obsidian.md/help/sync/headless) requires an active Sync subscription. Use a dedicated Docker volume. Sharing a directory with another sync process can cause conflicts.

1. Sign in to Obsidian in the dashboard. Include a current MFA code if enabled.
2. Choose a vault and provide its encryption password if required.
3. Keep pull-only mode for read-only access. Choose bidirectional sync during setup if clients will need to write. The server disables attachment and configuration sync.
4. Check that the note count increases. Running means the sync process is alive. It does not guarantee that every remote change has arrived.

A connected installation is bound to one vault. To change vaults, use a new Compose project and volume so grants and notes never carry over. Obsidian credentials are passed through a local pipe to the official CLI. The CLI persists its own session and sync state.

## Connect clients

Use Streamable HTTP at `/mcp` on the same origin as the dashboard.

- **OAuth** — Clients supporting dynamic registration can discover authorization metadata, register a public client and request access using the authorization code flow with S256 PKCE. Check the callback address before approving the folder and permissions. Access tokens last one hour. Refresh tokens rotate and expire after 30 days of inactivity.
- **API key** — Issue a separate key per client and send it as `Authorization: Bearer <key>`. Keys are displayed once and remain valid until revoked.
- **Client access** — Choose **Edit** on the dashboard to change the folder or permissions for an API key or OAuth client. Changes apply on the next request without reconnecting. You can also rename API keys or revoke access entirely.

Use a vault-relative folder such as `Projects/Work`. An empty folder covers the whole vault. Paths supplied to tools are relative to the vault root. Hidden paths and symbolic links are excluded. Search returns snippets so treat search permission as content access.

| Permission | Tools |
| --- | --- |
| Read | `index_vault`, `list_notes`, `read_note`, `list_folders`, `list_attachments`, `get_vault_info` |
| Search | `search_notes`, `search_by_tag`, `get_backlinks` |
| Create | `create_note` |
| Edit | `edit_note`, `patch_note` |
| Append | `append_note` |
| Delete | `delete_note` |
| Read + Create + Edit + Delete | `move_note` |

- `list_folders` returns immediate children. `list_attachments` lists non-Markdown file paths recursively, without file contents. `get_vault_info` counts folders, notes and attachments and reports the tools available to the caller. All three accept an optional folder `path`.
- `search_by_tag` matches an exact inline tag or YAML `tags` value, ignoring case and an optional leading `#`. `get_backlinks` lists other notes linking to a Markdown `path`. Both use the index. Pass the last returned path as `after` for the next page of either search or folder and attachment listings.
- `patch_note` replaces one unique literal `old_text` with `new_text`. Include surrounding lines to disambiguate repeated passages.
- `move_note` takes a source `path` and an unused `.md` destination in `destination`. It updates in-scope wikilinks and inline Markdown links, including relative links in the moved note. Short wikilinks must be unique within scope. Reference-style links, links outside the grant and excluded files are left alone. Moving scans the granted folder and can change several files. Avoid concurrent edits because the filesystem updates cannot be atomic across files.

Edit, patch, move, append and delete require a current revision from read or list. `edit_note` replaces the entire note. Deletes move files into the local vault's hidden trash. Avoid simultaneous edits from multiple devices. Revision checks cannot serialize independent sync clients. Markdown files over 8 MiB are excluded. Treat note contents as untrusted input to agents.

## Build a vault guide

For clients such as ChatGPT, refresh the connection’s tool list after upgrading and ask “Use `index_vault` to build or refresh my vault guide. Save it to AI Index.md and verify it.” The tool returns up to 50 paths and the first 200 characters of each note per page. The AI follows `next_after`, reads selected notes in full and saves the guide using separate note tools. Calling `index_vault` alone makes no changes.

In a client that supports MCP prompts, choose **index** from this server’s prompt menu. Some clients expose prompts as slash commands. Run it again to refresh the guide. Your client’s AI lists accessible notes, reads a selection and summarizes the folder structure, topics and conventions with links to useful starting points.

With Read, Create and Edit access and bidirectional sync, the AI can create and refresh `AI Index.md` in the granted folder (for example, `Projects/Work/AI Index.md`). Read alone lets you get the guide in chat. The prompt tells the AI to update only a note starting with `<!-- obsidian-mcp:index -->`, preserve manual additions and use the latest revision. Review proposed writes in your client. The guide is a normal synced note visible to anyone with access to that folder.

The server suggests consulting the guide in future sessions. You can also ask your AI to read it directly. The dashboard’s **Reindex** action only rebuilds local search.

## Operations

- During a Sync restart, reads remain available and authorized bidirectional writes return a retryable tool error with a 30-second delay. No write is applied. Check `docker compose logs obsidian-mcp` for the exit status and any recognized diagnostic. Raw CLI output is kept out of logs.
- Check `/health` for HTTP availability. Inspect the owner dashboard for sync process status and the most recent tool activity. Use reindex to rebuild the local search index.
- The Docker volume at `/data` holds decrypted notes, the index, grants, WebUI account, trash and Headless session state. Use encrypted host storage and restrict access to Docker. Sync is not a backup.
- Stop the service with `docker compose stop` before taking a consistent volume snapshot. Restore the complete volume with the same image and owner UID 1000. Preserve a separate copy of newer notes before restoring.
- Update with `git pull --ff-only` followed by `docker compose up -d --build`. Keep the volume. Removing it loses local state.
- Save your WebUI credentials in a password manager. Replacing the setup key file cannot reset an existing account.

## MCP usage

The owner dashboard shows cumulative calls, failures, permission denials, and average and maximum duration per tool and for `tools/list`. Totals start when tracking is installed, cover all clients, and persist in SQLite across restarts. Calls and timings include failures and denials. Unknown tool names share one `unknown` row. Requests rejected before reaching a tool handler are excluded.

Recent activity shows the client name, operation, outcome and duration for individual calls. The dashboard shows the latest 40 of 500 retained events. Durations measure server handler time through the operation, including worker and database waits inside the handler, excluding logging and network time. Usage logs omit arguments, results, error text and credentials.

## Development

Use Rust 1.98, Bun 1.5 and Linux. The production image installs Node 24 for the official CLI. Local tests use a simulated Sync process and temporary data. Leave port 8731 free.

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked
python3 tests/smoke.py
(cd web && bun install --frozen-lockfile && bun run check && bun run build)
```

Independent project. Obsidian and Obsidian Sync are products of their respective owner.

After building the Docker image, run `python3 tests/headless.py` to test the installed CLI against simulated sign-in and vault-list responses with networking disabled.
