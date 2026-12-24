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
3. Keep pull-only mode for read-only access. Choose bidirectional sync during setup if clients will need to write. Configuration sync stays disabled.
4. Check that the note count increases. Running means the sync process is alive. It does not guarantee that every remote change has arrived.

Attachment sync defaults to off. To sync attachments, set `SYNC_ATTACHMENTS=true` in the Compose project's `.env` and run `docker compose up -d --build`. This applies to new and existing connections and enables all [Headless attachment categories](https://obsidian.md/help/sync/headless), including unsupported files. Check available disk space first. With sync off, attachment tools work on local files only. Disabling sync does not revoke access to files already stored locally.

A connected installation is bound to one vault. To change vaults, use a new Compose project and volume so grants and notes never carry over. Obsidian credentials are passed through a local pipe to the official CLI. The CLI persists its own session and sync state.

## Connect clients

Use Streamable HTTP at `/mcp` on the same origin as the dashboard.

- **OAuth** — Clients supporting dynamic registration can discover authorization metadata, register a public client and request access using the authorization code flow with S256 PKCE. Check the callback address before approving the folder and permissions. Access tokens last one hour. Refresh tokens rotate and expire after 30 days of inactivity.
- **API key** — Issue a separate key per client and send it as `Authorization: Bearer <key>`. Keys are displayed once and remain valid until revoked.
- **Client access** — Choose **Edit** on the dashboard to change the folder or permissions for an API key or OAuth client. Changes apply on the next request without reconnecting. You can also rename API keys or revoke access entirely.

Use a vault-relative folder such as `Projects/Work`. An empty folder covers the whole vault. Paths supplied to tools are relative to the vault root. Hidden paths and symbolic links are excluded. Search returns snippets so treat search permission as content access.

| Permission | Tools and actions |
| --- | --- |
| Read | `get_vault_info`, `list_files`, `read_note`, `read_multiple_notes`, `read_attachment`, `get_outgoing_links`, `get_recent_changes`, `get_note_history`, `index_vault`, `manage_tasks` find, `manage_bases` read |
| Search | `search_notes`, `get_backlinks` |
| Create | `create_note`, `create_folder`, `upload_attachment`, `manage_bases` create |
| Edit | `edit_note`, `patch_note`, `edit_section`, `manage_frontmatter`, `manage_tasks` add/complete/update, `manage_bases` update |
| Append | `patch_note` with `operation: "append"` only |
| Delete | `delete_note` |
| Read + Create + Edit + Delete | `move_note` including preview |

Refresh your client's tool list after upgrading. Existing clients can still call `list_notes`, `list_folders`, `list_attachments`, `search_by_tag` and `append_note` directly. Discovery advertises the consolidated tools. Review existing grants before upgrading, especially Read access to historical content, deleted notes and attachments.

### Browse and search

- `get_vault_info` reports scoped counts, granted permissions, available tools, sync settings, a change cursor and the last completed index scan in Unix seconds. The watcher also processes individual changes between scans.
- `list_files` takes a vault-relative `folder`, `kind` (note, folder, attachment, base or all), `recursive` (default true) and `sort` (path or newest mtime). Pass the last path as `after` to continue. Indexed notes include a revision when file metadata matches. The legacy `list_notes` also accepts folder and sort.
- `read_note` accepts a unique `section` title and optional `include_heading`, or inclusive one-based `start_line` and `end_line`. The revision covers the full file. `read_multiple_notes` accepts up to 50 `paths` with the same selectors and an 8 MiB combined content limit.
- `search_notes` combines an optional full-text `query` with `folder`, `exclude_folders`, `tag` or `tags`, exact YAML `properties`, and modification times from `modified_after` inclusive to `modified_before` exclusive in Unix nanoseconds. All requested tags must match, ignoring case and a leading #. Use `fuzzy: true` for one insertion, deletion or substitution per word. Fuzzy and metadata filters can scan the scoped notes.
- `get_backlinks` finds notes linking to a Markdown path. `get_outgoing_links` lists parsed links and embeds, marks ambiguous short names and reports unresolved targets within scope. It does not check remote URLs or heading anchors.

### Edit and recover

Supply the current `revision` for edits, moves and deletes. Markdown notes and Bases are limited to 8 MiB. Review generated changes before approving them. Treat vault contents as untrusted input.

- `edit_note` replaces the whole note. `patch_note` takes one unique literal `old_text` and `new_text`, or up to 100 ordered pairs in `replacements`. Each pair must match once after preceding edits. All replacements succeed before the single write. To append, send `operation: "append"` and `content`.
- `edit_section` replaces a heading's body including nested sections, retaining the heading. `manage_frontmatter` accepts a `set` object and a `remove` array of keys. YAML formatting and comments can change. The Markdown body is preserved.
- `manage_tasks` with `action: "find"` accepts `folder`, `path`, `completed`, `offset` and `limit`. Use the returned path, one-based line and revision to complete or update a checkbox. Add takes text and an optional insertion line. Update accepts text and/or completed.
- `move_note` with `preview: true` lists affected notes without writing. Omit preview to move to an unused Markdown `destination` and update in-scope wikilinks and inline Markdown links. Short names must be unique. Reference-style links and files outside the grant stay unchanged. Avoid concurrent edits. A move can touch multiple files and revision checks cannot serialize independent sync clients.
- `get_recent_changes` reports indexed Markdown creates, updates and deletions. Start with the cursor from `get_vault_info` or omit `since` for all recorded events. Pass each returned cursor as `since` until `has_more` is false. Moves appear as creation and deletion.
- `get_note_history` lists the last 20 previous versions per path observed locally since tracking began. Pass a listed `revision` to retrieve its content. Recover with `edit_note` against the **current** revision, or `create_note` after deletion. The local database retains event metadata and version content across restarts. It cannot recover unobserved changes or fetch Obsidian Sync history. Deletes also move files into local hidden trash.

### Attachments and Bases

`create_folder` creates missing parents. `upload_attachment` takes a new path and standard base64 `data` up to 8 MiB decoded. `read_attachment` returns base64 data, MIME type, byte size and `next_offset`. Supply that byte offset as `offset` until null. The default chunk is 1 MiB and the maximum is 8 MiB. Complete raster images also use MCP image content. PDFs and other complete files use embedded resources. Rendering and text extraction depend on the client.

Use `manage_bases` with `action` read, create or update for a `.base` path. Writes accept YAML `content` with a mapping at the root. The server does not execute formulas or validate Obsidian view semantics.

## Build a vault guide

For clients such as ChatGPT, refresh the connection’s tool list after upgrading and ask “Use `index_vault` to build or refresh my vault guide. Save it to AI Index.md and verify it.” The tool returns up to 50 paths and the first 200 characters of each note per page. The AI follows `next_after`, reads selected notes in full and saves the guide using separate note tools. Calling `index_vault` alone makes no changes.

Save the first page's `cursor` after a successful refresh. On the next run, pass it as `since` on every page to skip unchanged notes. Check `get_recent_changes` from the same cursor for deleted paths. Omit `since` for a full inventory.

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

Recent activity shows the client name, operation, outcome and duration for individual calls. Failed calls include a fixed category such as `invalid_base64` or `revision_mismatch`. Unrecognized failures use `other`. The dashboard shows the latest 40 of 500 retained events. Durations measure server handler time through the operation, including worker and database waits inside the handler, excluding logging and network time. Usage logs omit arguments, results, error text and credentials.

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
