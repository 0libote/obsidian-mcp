# <img src="web/public/favicon.svg" width="30" alt=""> Obsidian MCP

A single-container MCP server for one Obsidian Sync vault. Rust serves the dashboard and MCP endpoint. Obsidian Headless maintains a local Markdown copy. SQLite FTS5 and a local MiniLM model index notes automatically. Search and embedding run on the server.

## Start

Install Docker with Compose, clone the repository and run:

```sh
docker compose up -d --build
docker compose exec obsidian-mcp cat /data/owner
```

Open [localhost:8731](http://localhost:8731). Enter the one-time setup key printed above and choose a WebUI username and password. The first successful claim disables the key and deletes its file. The password is stored as an Argon2id hash. Sign in with the local account for management and OAuth approval, including before you connect Obsidian. Sessions last 12 hours and sign-out revokes the current session. Keep the setup key and dashboard password out of MCP clients.

The service binds to loopback by default. For remote use, put a trusted HTTPS reverse proxy or tunnel in front of it, preserve the public Host header and set `PUBLIC_URL=https://notes.example.org` in a local `.env` before starting. Never send owner or Sync credentials over unencrypted networks.

## Docker updates

[GitHub Releases](https://github.com/0libote/obsidian-mcp/releases) lists [the latest stable version](https://github.com/0libote/obsidian-mcp/releases/latest) and one [rolling prerelease](https://github.com/0libote/obsidian-mcp/releases/tag/pre). Each passing push updates the `pre` tag and its release notes with the new commit and pinned Docker image.

To use published Linux amd64 images, set `OBSIDIAN_MCP_IMAGE` in the Compose project's `.env`. Leave it unset for the local build above.

| Image | Update policy |
| --- | --- |
| `ghcr.io/0libote/obsidian-mcp/server:latest` | Follow stable releases |
| `ghcr.io/0libote/obsidian-mcp/server:0.1.0` | Pin a published stable version, for example `0.1.0` |
| `ghcr.io/0libote/obsidian-mcp/server:pre` | Follow every passing push to `main` |
| `ghcr.io/0libote/obsidian-mcp/server:pre-<full-commit-sha>` | Pin a specific tested build |

Run this on first startup and whenever you want to pull an update, including after changing channels. Keep the same Compose project and data volume.

```sh
docker compose up -d --pull always --no-build
```

Docker checks the registry digest when pulling. A running container stays on its current image until recreated. To see the exact commit running locally, use `docker inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$(docker compose ps -q obsidian-mcp)"`.

## Connect a vault

Back up your vault first. [Obsidian Headless](https://obsidian.md/help/sync/headless) requires an active Sync subscription. Use a dedicated Docker volume. Sharing a directory with another sync process can cause conflicts.

1. Sign in to Obsidian in the dashboard. Include a current MFA code if enabled.
2. Choose a vault and provide its encryption password if required.
3. Keep pull-only mode for read-only access. Choose bidirectional sync during setup if clients will need to write. Configuration sync stays disabled.
4. Check that the note count increases. Running means the sync process is alive. It does not guarantee that every remote change has arrived.

Attachment sync defaults to off. To sync attachments, set `SYNC_ATTACHMENTS=true` in the Compose project's `.env` and run `docker compose up -d`. This applies to new and existing connections and enables all [Headless attachment categories](https://obsidian.md/help/sync/headless), including unsupported files. Check available disk space first. With sync off, attachment tools work on local files only. Disabling sync does not revoke access to files already stored locally.

A connected installation is bound to one vault. To change vaults, use a new Compose project and volume so grants and notes never carry over. Obsidian credentials are passed through a local pipe to the official CLI. The CLI persists its own session and sync state.

## Connect clients

Use Streamable HTTP at `/mcp` on the same origin as the dashboard.

- **OAuth** — Clients supporting dynamic registration can discover authorization metadata, register a public client and request access using the authorization code flow with S256 PKCE. Check the callback address before approving the folder and permissions. Give the connection a name to identify it on the dashboard, or leave it blank to use the callback origin. Access tokens last one hour. Refresh tokens rotate and expire after 30 days of inactivity.
- **API key** — Issue a separate key per client and send it as `Authorization: Bearer <key>`. Keys are displayed once and remain valid until revoked.
- **Client access** — Choose **Edit** on the dashboard to change the folder or permissions for an API key or OAuth client. Changes apply on the next request without reconnecting. You can also rename API keys or revoke access entirely.

When Codex runs on a remote T3 Code server, run `codex mcp login <server-name> --no-browser` in the T3 terminal. Open the printed link in your browser, select **Remote terminal**, review access and choose **Allow and get link**. Copy the callback URL and paste it into the waiting terminal prompt within two minutes. Keep the URL private. A normal redirect to `127.0.0.1` reaches the browser’s computer, so it can fail with “connection refused” when the client runs elsewhere.

Use a vault-relative folder such as `Projects/Work`. An empty folder covers the whole vault. Paths supplied to tools are relative to the vault root. Hidden paths and symbolic links are excluded. Search returns snippets so treat search permission as content access.

| Permission | Tools and actions |
| --- | --- |
| Read | `get_vault_info`, `list_files`, `read_note`, `read_multiple_notes`, `read_attachment`, `get_outgoing_links`, `get_recent_changes`, `get_note_history`, `get_vault_overview`, `manage_tasks` find, `manage_bases` read |
| Search | `search_notes`, `find_related_notes`, `get_backlinks` |
| Create | `write_multiple_notes` create, `create_note`, `create_folder`, `upload_attachment`, `manage_bases` create |
| Edit | `write_multiple_notes` edit, `edit_note`, `patch_note`, `edit_section`, `manage_frontmatter`, `manage_tasks` add/complete/update, `manage_bases` update |
| Append | `patch_note` with `operation: "append"` only |
| Delete | `write_multiple_notes` delete, `delete_note`, `delete_folder` |
| Read + Create + Edit + Delete | `move_note` including preview |

Refresh your client's tool list after upgrading. Existing clients can still call `list_notes`, `list_folders`, `list_attachments`, `search_by_tag` and `append_note` directly. Discovery advertises the consolidated tools. Review existing grants before upgrading, especially Read access to historical content, deleted notes and attachments.

### Tool errors

When a tool returns `isError: true`, use `structuredContent.code` for recovery and `structuredContent.error` for the message. The text block contains the same JSON. Access denials and unknown tools remain JSON-RPC errors.

- `not_found` — check the path.
- `not_empty` — the folder still contains entries, possibly hidden.
- `already_exists` — choose an unused destination or read the existing file.
- `revision_mismatch` — read the latest content and reconcile changes before retrying.
- `invalid_cursor` — restart the listing without `after`, then use the last path with the same filters.
- `section_not_found`, `ambiguous_heading` or `invalid_line_range` — check the selector against every note in the batch.
- `invalid_encoding` — the note must contain valid UTF-8.
- `patch_mismatch` — choose text that matches exactly once.
- `sync_unavailable` — wait `retry_after_seconds` before retrying.
- `sync_mode` — writes require bidirectional Sync. `retryable` is false.

Other codes include `invalid_arguments`, `invalid_path`, `outside_scope`, `size_limit`, `invalid_base64`, `database` and `vault_error`. Handle unknown codes like `other` and surface the message.

### Browse and search

- `get_vault_overview` returns the indexed Markdown count, up to 40 folder paths with recursive note counts, eight starting notes and eight recent changes within the grant or a narrower `folder`. Starting notes favor guide and overview titles, then larger current notes. `folders_with_indexed_notes` (also returned as `folder_count` for compatibility) counts all subfolders containing indexed Markdown directly or through descendants, before the 40-path limit.
- `get_vault_info` reports scoped counts, granted permissions, available tools, sync settings, a change cursor and the last completed index scan in Unix seconds. Its `folders` count includes all visible subfolders, even empty and attachment-only ones. Use `list_files` with `kind: "folder"` to list them. The watcher also processes individual changes between scans.
- `list_files` takes a vault-relative `folder`, `kind` (note, folder, attachment, base or all), `recursive` (default true) and `sort` (path or newest mtime). Pass the last path as `after` to continue. Indexed notes include a revision when file metadata matches. The legacy `list_notes` also accepts folder and sort.
- `read_note` accepts a unique `section` title and optional `include_heading`, or inclusive one-based `start_line` and `end_line`. The revision covers the full file. `read_multiple_notes` accepts up to 50 `paths` with the same selectors and an 8 MiB combined content limit.
- `search_notes` combines an optional natural-language `query` with `folder`, `exclude_folders`, `tag` or `tags`, exact YAML `properties`, and modification times from `modified_after` inclusive to `modified_before` exclusive in Unix nanoseconds. All requested tags must match, ignoring case and a leading #. Use `fuzzy: true` for one insertion, deletion or substitution per word. Fuzzy and metadata filters can scan the scoped notes.
- Results are ordered by descending score. Title prefixes, literal matches and word coverage supplement cosine similarity. Dated, daily, EOD and archive paths get less weight for general questions. Include a year, “daily” or “archive” for historical results, or set `folder` to restrict the search. Use `exact: true` for a case-insensitive literal phrase with word boundaries. Single tokens containing digits such as `ZX-912` use literal matching by default. Exact and fuzzy searches work without embeddings.
- `find_related_notes` takes a source `path` and ranks other accessible notes by content similarity and shared words. Links are optional. Narrow the results with `folder`, `exclude_folders` or `limit`. Both search tools return at most 100 matches (default 20).
- `get_backlinks` finds notes linking to a Markdown path. `get_outgoing_links` lists parsed links and embeds, marks ambiguous short names and reports unresolved targets within scope. It does not check remote URLs or heading anchors.

### Edit and recover

Supply the current `revision` for edits, moves and note deletions. Keep revisions paired with their paths and use the revision returned by each successful write for the next edit. Markdown notes and Bases are limited to 8 MiB. Review generated changes before approving them. Treat vault contents as untrusted input.

- `write_multiple_notes` takes an `operations` array of 1–20 distinct Markdown paths. Each item has an `action` and `path`. Use `create` with optional `content`, `edit` with full replacement `content` and current `revision`, or `delete` with current `revision`. Incoming content and existing notes being edited or deleted each have a combined 8 MiB limit.
- Invalid operations, missing permissions or stale revisions found during validation prevent all writes. After validation, writes run in order and stop at the first failure without rollback. On a runtime error, `failed_index` is zero-based and `results` contains every applied write in order. An entry with `indexed: false` changed on disk but failed to update the local index and history. Check current state before retrying only items after the returned prefix. If the response was lost, reconcile every path before retrying.
- With Read access, pass `return_content: true` to `create_note`, `edit_note`, `patch_note` (including append), `edit_section`, `manage_frontmatter` or a `manage_tasks` write to get the full Markdown for the returned revision in `content`. This also works with the legacy `append_note`. Above 64 KiB the write succeeds with `content_omitted: true` instead. Without Read access the request is denied before writing. Omit the flag for the usual compact response.
- `edit_note` replaces the whole note. `patch_note` takes one unique literal `old_text` and `new_text`, or up to 100 ordered pairs in `replacements`. Each pair must match once after preceding edits. All replacements succeed before the single write. To append, send `operation: "append"` and `content`.
- `edit_section` replaces a heading's body including nested sections, retaining the heading. `manage_frontmatter` accepts a `set` object and a `remove` array of keys. Only changed properties are rewritten. Comments and formatting within those properties may change. Other entries and the Markdown body are preserved. Use a top-level block mapping with unindented keys. Unsupported layouts fail without writing.
- `manage_tasks` with `action: "find"` accepts `folder`, `path`, `completed`, `offset` and `limit`. Add takes text and an optional insertion line. Complete and update require the path, current revision and either a one-based `line` or a `block_id`. Update accepts text and/or completed.
  - For `- [ ] draft ^draft-1`, find returns `"block_id": "draft-1"` and keeps the suffix in `text`. After edits or reordering, refresh the revision and use the ID while it still belongs to that task. Updating by ID preserves the suffix. Line updates still replace the full text.
  - IDs are never generated. Only a trailing `^` token with ASCII letters, digits or hyphens is recognized. Repeated IDs anywhere in the note are omitted from results and rejected as selectors.
- `move_note` with `preview: true` lists affected notes without writing. Omit preview to move to an unused Markdown `destination` and update in-scope wikilinks and inline Markdown links. Short names must be unique. Reference-style links and files outside the grant stay unchanged. Avoid concurrent edits. A move can touch multiple files and revision checks cannot serialize independent sync clients.
- `get_recent_changes` reports indexed Markdown creates, updates and deletions. Start with the cursor from `get_vault_info` or omit `since` for all recorded events. Pass each returned cursor as `since` until `has_more` is false. For `move_note` calls where both paths are in scope, the destination’s `created` event includes `moved_from` and the source’s `deleted` event includes `moved_to`. Both carry the same `move_id` (the creation event ID), even across pages or intervening backlink updates. Older events, moves observed through sync and events with only one visible path omit these fields.
- `get_note_history` lists the last 20 previous versions per path observed locally since tracking began. Pass a listed `revision` to retrieve its content. Recover with `edit_note` against the **current** revision, or `create_note` after deletion. The local database retains event metadata and version content across restarts. It cannot recover unobserved changes or fetch Obsidian Sync history. Note deletions also move files into local hidden trash.

### Attachments and Bases

`create_folder` creates missing parents. With Delete permission and running bidirectional Sync, `delete_folder` removes one empty folder by vault-relative `path` without using trash. It never removes the vault or grant root, follows symlinks, or deletes contents. Even hidden entries prevent removal.

`upload_attachment` takes a new path and standard base64 `data` up to 8 MiB decoded. `read_attachment` returns base64 data, MIME type, byte size and `next_offset`. Supply that byte offset as `offset` until null. The default chunk is 1 MiB and the maximum is 8 MiB. Complete raster images also use MCP image content. PDFs and other complete files use embedded resources. Rendering and text extraction depend on the client.

Use `manage_bases` with `action` read, create or update for a `.base` path. Writes accept YAML `content` with a mapping at the root. The server does not execute formulas or validate Obsidian view semantics.

## Local search and migration

The Docker build downloads checksum-pinned [all-MiniLM-L6-v2](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2) weights and tokenizer. Runtime inference uses a Rust worker running ONNX Runtime on CPU over local pipes. No note text or queries go to a model provider. As before, authorized MCP clients receive tool results and Obsidian Sync exchanges vault files. Protect `state.sqlite` alongside the vault. It holds note text, history and vectors outside the synced directory.

At startup the server checks file hashes and reuses unchanged vectors. The filesystem watcher and MCP writes update the text index and invalidate affected vectors. Background embedding resumes from SQLite after restarts. The first startup after upgrading rebuilds the old single-vector cache. MiniLM reads the first 12,000 characters, skips YAML and link-only lines, and uses headings to split prose into up to four sections (later sections share the fourth). Notes without prose use the filename. Each section averages up to eight 254-token chunks into one normalized vector. Search uses the best section match, and related notes use the best pair of sections. Full-text search still covers the whole indexed note. Scoped similarity scans are linear in note count.

In `get_vault_info`, `semantic` reports `indexed_notes`, `embedded_notes` (cached vectors) and `pending_notes` (indexed notes without vectors) for the requested `path` or the granted folder. The filesystem count can include notes excluded from the index. `model_ready` reports whether the local worker initialized successfully and is still running. Cached vectors can remain when the model is unavailable. Readiness does not predict whether a query will find relevant notes.

The dashboard and `semantic_status` in vault info, overview and search show `indexing` during backfill, `ready` when caught up, or `lexical` while the model is starting or unavailable. Queries also fall back to lexical results if inference exceeds 750 ms. Related notes use word overlap during fallback. Check the model files, `obsidian-embed` binary and ONNX Runtime library, then restart the server to retry a failed worker. Dashboard **Reindex** checks notes and rebuilds full-text search.

Refresh the MCP connection after upgrading and remove any scheduled guide-generation requests. The old prompt and tool are retired. No write grant is needed for discovery. Files starting with `<!-- obsidian-mcp:index -->` are excluded from indexing regardless of name. They remain on disk and can still be listed and read. For optional cleanup, back up the vault, verify the marker and review each file for manual additions before trashing it in Obsidian. Deletions can sync to other devices. Keep unmarked notes, even those named `AI Index.md`. Remove the marker to keep a reviewed note searchable.

## Operations

- During a Sync restart, reads remain available and authorized bidirectional writes return a retryable tool error with a 30-second delay. No write is applied. Check `docker compose logs obsidian-mcp` for the exit status and any recognized diagnostic. Raw CLI output is kept out of logs.
- Check `/health` for HTTP availability. Inspect the owner dashboard for sync process status and the most recent tool activity. Use reindex to rebuild the local search index.
- The Docker volume at `/data` holds decrypted notes, the index, grants, WebUI account, trash and Headless session state. Use encrypted host storage and restrict access to Docker. Sync is not a backup.
- Stop the service with `docker compose stop` before taking a consistent volume snapshot. Restore the complete volume with the same image and owner UID 1000. Preserve a separate copy of newer notes before restoring.
- For [published images](#docker-updates), pull the selected channel. For local builds, update with `git pull --ff-only` followed by `docker compose up -d --build`. Keep the volume. Removing it loses local state.
- Save your WebUI credentials in a password manager. Replacing the setup key file cannot reset an existing account.

## MCP usage

The owner dashboard shows cumulative calls, failures, permission denials, and average and maximum duration per tool and for `tools/list`. Totals start when tracking is installed, cover all clients, and persist in SQLite across restarts. Calls and timings include failures and denials. Unknown tool names share one `unknown` row. Requests rejected before reaching a tool handler are excluded.

Recent activity shows the client name, operation, outcome and duration for individual calls. Failed calls include a fixed category such as `invalid_base64` or `revision_mismatch`. Unrecognized failures use `other`. The dashboard shows the five latest events. Choose **View history** to browse 25 at a time, filter by connection name and outcome, or refresh to include new events. Identical names share a filter. Previously unnamed events remain visible under All connections. Successful OAuth sign-ins, token refreshes, API key creation, access changes and revocations now include the connection name.

Under **Recent activity → Activity retention**, the owner can keep 500, 1,000, 5,000, 10,000 (default) or 50,000 events across all connections. Lowering the limit immediately removes older entries beyond it. This setting persists across restarts and leaves cumulative usage and HTTP diagnostics unchanged.

Durations measure server handler time through the operation, including worker and database waits inside the handler, excluding logging and network time. Usage logs omit arguments, results, error text and credentials.

For single-note edits, appends and deletions, the audit log distinguishes four causes of `revision_mismatch`. Clients still receive the same error code.

- `revision_malformed` means the supplied value was not 64 lowercase hexadecimal characters.
- `revision_matches_index` means the value matched the local index but differed from disk when checked.
- `revision_stale` means local history recorded the value for that path.
- `revision_unrecognized` means there was no local record of the value for that path. This can happen with a copied value or a version the index missed.

Moves, batch writes, Bases and unavailable history keep the general `revision_mismatch` label.

For HTTP diagnostics, the signed-in owner's `GET /api/status` response includes `mcpHttp`, the last 64 finished or dropped `/mcp` requests in completion order, oldest first. This history lives in memory until restart. It contains only HTTP status, outcome and microsecond timings, without identifiers, headers, payloads or error text.

- `totalUs` runs from entry into the route middleware through server-side body completion, error or drop. `responseReadyUs` measures from the same start until the response is available, before body consumption. Neither measures delivery to the client.
- For `tools/list` and `tools/call`, `preHandlerUs` includes origin checks, authentication, input and dispatch. `handlerUs` spans the handler including audit and result construction. `transportUs` covers the remaining time after the handler, including protocol serialization and body polling.
- Unreached milestones are null, including handler timings for authentication failures and protocol-only requests. `complete` describes the HTTP body even for error responses. `body_error` indicates a failed frame and `dropped` means the server stopped processing the request or body before observing completion. Detached work can outlive a dropped request.

## Development

GitHub Actions runs the server and dashboard checks below on pull requests and pushes to `main`. On a passing push it also builds the image, tests the packaged Headless CLI and publishes to GHCR. Real-model inference remains a separate local check.

### Publishing stable

Wait for the desired commit on `main` to pass CI and publish its `pre-<commit>` image. Then choose either route.

- In **Releases → Draft a new release**, select that commit, create a tag such as `v1.2.3` or `1.2.3` and publish the release. The workflow keeps your notes. Drafts, Git tags alone and releases marked as prereleases do not promote an image.
- In **Actions → CI → Run workflow**, select `main`. Leave the version blank for the initial Cargo version and subsequent patch bumps, or enter a higher version such as `1.0.0`. This creates a GitHub Release with generated notes.

Both routes publish `ghcr.io/0libote/obsidian-mcp/server:1.2.3` for version `1.2.3`. The stable image inherits the tested files and commit label and sets `org.opencontainers.image.version` to `1.2.3`. The highest published stable version gets `latest`. The `pre` channel stays independent.

Rerun a failed job to retry. Each passing push also repairs missing Docker tags for the highest published stable release. Keep the commit images in GHCR. The workflow uses the repository token. For anonymous pulls, make the GHCR package public after its first publication.

### Local checks

Run `python3 -B tests/release.py` to test release ordering and recovery without publishing.

Use Rust 1.98, Bun 1.5 and Linux. The production image installs Node 24 for the official CLI. Local tests use a simulated Sync process and temporary data. Leave port 8731 free.

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked
python3 tests/smoke.py
python3 -B tests/semantic.py
(cd web && bun install --frozen-lockfile && bun run check && bun test && bun run build)
```

The semantic test always exercises lexical fallback. To include real inference on a local development build, install the same assets outside the vault and run it again with both environment variables set. The test uses a temporary vault and a simulated client.

```sh
dir=$(mktemp -d)
curl -fL https://registry.npmjs.org/onnxruntime-node/-/onnxruntime-node-1.23.2.tgz -o "$dir/ort.tgz"
echo "fe70e8de46560c57c2dfb7170770da32dbb21684504a5c904346c44a56e154f2  $dir/ort.tgz" | sha256sum -c - || exit 1
tar -xOf "$dir/ort.tgz" "package/bin/napi-v6/linux/$(node -p process.arch)/libonnxruntime.so.1" > "$dir/libonnxruntime.so.1"
base=https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2/resolve/1110a243fdf4706b3f48f1d95db1a4f5529b4d41
curl -fL "$base/onnx/model.onnx" -o "$dir/model.onnx"
curl -fL "$base/tokenizer.json" -o "$dir/tokenizer.json"
export ORT_DYLIB_PATH="$dir/libonnxruntime.so.1" OBSIDIAN_MODEL_DIR="$dir"
python3 -B tests/semantic.py
```

Independent project. Obsidian and Obsidian Sync are products of their respective owner.

After building the Docker image, run `python3 tests/headless.py` to test the installed CLI against simulated sign-in and vault-list responses with networking disabled.
