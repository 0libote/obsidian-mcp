"""Exercise a disposable local server after cargo build."""
import base64
import hashlib
from http.cookiejar import CookieJar
import json
import os
from pathlib import Path
import subprocess
import signal
import tempfile
import time
from urllib import request, parse, error

origin = "http://localhost:8731"
jar = CookieJar()
web = request.build_opener(request.HTTPCookieProcessor(jar))


def call(path, data=None, key=None, status=200, form=False, opener=None, cookie=None):
    headers = {"Accept": "application/json, text/event-stream"}
    if key:
        headers["Authorization"] = "Bearer " + key
    if cookie:
        headers["Cookie"] = cookie
    if data is not None:
        if form:
            data = parse.urlencode(data).encode()
        else:
            headers["Content-Type"] = "application/json"
            data = json.dumps(data).encode()
    try:
        req = request.Request(origin + path, data, headers)
        response = opener.open(req, timeout=5) if opener else request.urlopen(req, timeout=5)
    except error.HTTPError as exc:
        response = exc
    body = response.read()
    assert response.code == status, (path, response.code, body[:300])
    return json.loads(body) if body.startswith(b"{") else body


def rpc(key, method, params, status=200):
    return call("/mcp", {"jsonrpc": "2.0", "id": 1, "method": method,
                        "params": params}, key, status)


def exercise_task_ids(tool, fails):
    path = "Work/Files/Tasks.md"
    first = "- [ ] draft ^draft-1"
    second = "- [ ] draft ^draft-2"
    tagged = tool("create_note", path=path, content=first + "\n" + second)
    target, _ = tool("manage_tasks", action="find", path=path)["tasks"]
    assert target["block_id"] == "draft-1" and target["text"] == "draft ^draft-1"
    reordered = "# Today\n" + second + "\n- [ ] inserted\n- [ ] edited ^draft-1"
    moved = tool("edit_note", path=path, revision=tagged["revision"], content=reordered)
    selector = dict(path=path, block_id=target["block_id"])
    fails("manage_tasks", "revision_mismatch", action="complete", revision=target["revision"], **selector)
    fails("manage_tasks", "invalid_arguments", action="complete", revision=moved["revision"], line=2, **selector)
    renamed = tool("manage_tasks", action="update", revision=moved["revision"], text="ready", **selector)
    checked = tool("manage_tasks", action="complete", revision=renamed["revision"], **selector)
    assert tool("read_note", path=path)["content"] == reordered.replace("[ ] edited", "[x] ready")
    duplicate = tool("edit_note", path=path, revision=checked["revision"], content=reordered + "\n" + first)
    fails("manage_tasks", "invalid_arguments", action="complete", revision=duplicate["revision"], **selector)
    assert tool("read_note", path=path)["revision"] == duplicate["revision"]


def exercise(root):
    owner = (root / "owner").read_text().strip()
    assert call("/api/setup") == {"configured": False, "claimed": False}
    call("/api/status", key=owner, status=401)
    username, password = "owner", "x"
    claim = {"key": owner, "username": username, "password": password}
    call("/api/claim", dict(claim, key="wrong"), status=401)
    call("/api/claim", dict(claim, password=""), status=400)
    call("/api/claim", claim, opener=web)
    assert not (root / "owner").exists()
    cookie = "; ".join(f"{c.name}={c.value}" for c in jar)
    assert cookie, "claim did not set a session cookie"
    assert call("/api/setup") == {"configured": False, "claimed": True}
    call("/api/claim", claim, status=409)
    call("/api/status", key=owner, status=401)
    call("/api/status", opener=web)
    call("/api/logout", {}, opener=web)
    assert not list(jar), "logout did not clear the session cookie"
    call("/api/status", opener=web, status=401)
    call("/api/status", cookie=cookie, status=401)
    call("/api/status", key=owner, status=401)
    call("/api/sign-in", {"username": username, "password": "wrong-password"}, status=401)
    call("/api/sign-in", {"username": username, "password": password}, opener=web)
    assert list(jar), "sign-in did not set a session cookie"
    call("/api/status", status=401)
    call("/mcp", {}, status=401)
    grants = {"name": "test", "folder": "Work", "permissions": ["read", "search"]}
    key = call("/api/grants", grants, opener=web)["key"]
    result = rpc(key, "initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                                     "clientInfo": {"name": "test", "version": "1"}})
    assert "result" in result, result
    tools = rpc(key, "tools/list", {})["result"]["tools"]
    names = {tool["name"] for tool in tools}
    assert "index_vault" not in names and "prompts" not in result["result"]["capabilities"]
    assert {"read_note", "find_related_notes", "get_vault_overview"} <= names
    overview = rpc(key, "tools/call", {"name":"get_vault_overview"})["result"]["structuredContent"]
    assert overview["notes"] == 2 and "Private" not in str(overview)
    timings = call("/api/status", opener=web)["mcpHttp"]
    assert [t["status"] for t in timings] == [401, 200, 200, 200], timings
    for i, sample in enumerate(timings):
        assert sample["outcome"] == "complete"
        assert 0 <= sample["responseReadyUs"] <= sample["totalUs"]
        phases = [sample[k] for k in ("preHandlerUs", "handlerUs", "transportUs")]
        if i < 2:  # Unauthenticated request and initialize.
            assert phases == [None] * 3
        else:
            assert 0 <= sample["totalUs"] - sum(phases) <= 2
    assert "error" in rpc(key,"tools/call",{"name":"index_vault"})
    assert {"list_files","read_attachment","get_backlinks","get_vault_info","get_note_history","manage_tasks"} <= names
    assert not names.intersection({"list_notes","list_folders","list_attachments","search_by_tag","append_note"})
    assert "notes" in rpc(key,"tools/call",{"name":"list_notes"})["result"]["structuredContent"]
    assert "error" in rpc(key,"tools/call",{"name":"manage_tasks","arguments":{"action":"add"}})
    assert "error" in rpc(key,"tools/call",{"name":"manage_bases","arguments":{"action":"update"}})
    assert not names.intersection({"move_note", "patch_note", "delete_note"})
    info = rpc(key, "tools/call", {"name": "get_vault_info"})["result"]["structuredContent"]
    assert info["notes"] == 2 and set(info["tools"]) == names, info
    listing = rpc(key, "tools/call", {"name": "list_files", "arguments": {"kind": "folder"}})
    folders = listing["result"]["structuredContent"]["files"]
    assert [f["path"] for f in folders] == ["Work/Assets", "Work/EmptyOverview", "Work/Team", "Work/Team/Docs"]
    assert info["folders"] == len(folders)
    assert overview["folders"] == [{"path": "Work/Team", "notes": 1}, {"path": "Work/Team/Docs", "notes": 1}]
    assert overview["folders_with_indexed_notes"] == overview["folder_count"] == 2
    for path in ["Private.md", "Work/../Private.md", "Work/link.md", "Work/Note.md"]:
        result = rpc(key, "tools/call", {"name": "read_note", "arguments": {"path": path}})
        assert "classified" not in str(result), result
        if path == "Work/Note.md":
            assert "welcome" in str(result), result
    status = call("/api/status", opener=web)
    usage = {row["operation"]: row for row in status["usage"]}
    assert usage["tools/list"]["calls"] == 1
    assert usage["delete_note"]["calls"] == 0 and usage["delete_note"]["avgMs"] is None
    reads = usage["read_note"]
    assert (reads["calls"], reads["failures"], reads["denials"]) == (4, 3, 0), reads
    durations = [float(event.split()[-2]) for event in status["events"]
                 if " · read_note · " in event and event.endswith(" ms")]
    assert len(durations) == 4 and min(durations) >= 0
    assert abs(sum(durations) / 4 - reads["avgMs"]) < 1e-6 and max(durations) == reads["maxMs"]
    (root / "vault/Work/New.md").write_text("saffron")
    for _ in range(50):
        hits = rpc(key, "tools/call", {"name": "search_notes", "arguments": {"query": "saffron"}})
        if "Work/New.md" in str(hits):
            break
        time.sleep(.1)
    assert "Work/New.md" in str(hits), hits
    hits = rpc(key, "tools/call", {"name": "search_notes", "arguments": {"query": "classified"}})
    assert "Private.md" not in str(hits), hits
    grant = call("/api/status", opener=web)["grants"][0]
    edit = {"id": grant["id"], "name": "renamed", "folder": "", "permissions": ["read", "search"]}
    call("/api/edit", edit, status=401)
    call("/api/edit", edit, opener=web)
    updated = call("/api/status", opener=web)["grants"][0]
    assert all(updated[k] == edit[k] for k in edit), updated
    result = rpc(key, "tools/call", {"name": "read_note", "arguments": {"path": "Private.md"}})
    assert "classified" in str(result), result
    edit.update(name="edited", folder="Work", permissions=["read"])
    call("/api/edit", edit, opener=web)
    tools = [tool["name"] for tool in rpc(key, "tools/list", {})["result"]["tools"]]
    assert "get_vault_overview" in tools and "find_related_notes" not in tools
    assert "read_note" in tools and "search_notes" not in tools, tools
    assert "error" in rpc(key,"tools/call",{"name":"find_related_notes","arguments":{"path":"Work/Note.md"}})
    result = rpc(key, "tools/call", {"name": "read_note", "arguments": {"path": "Work/Note.md"}})
    assert "welcome" in str(result), result
    result = rpc(key, "tools/call", {"name": "search_notes", "arguments": {"query": "saffron"}})
    assert "error" in result, result
    assert "error" in rpc(key, "tools/call", {"name": "untrusted-name"})
    status = call("/api/status", opener=web)
    usage = {row["operation"]: row for row in status["usage"]}
    assert usage["search_notes"]["denials"] == 1 and usage["unknown"]["failures"] == 2
    assert "search_notes · denied" in str(status["events"])
    assert "unknown · failed (unknown_tool) ·" in str(status["events"])
    for private in [key, "Private.md", "classified", "welcome", "saffron", "untrusted-name"]:
        assert private not in str(status["events"]) + str(usage)
    for bad in [
        dict(edit, id="missing"),
        dict(edit, name=""),
        dict(edit, name="x" * 101),
        dict(edit, folder="../Private"),
        dict(edit, folder="Work/.hidden"),
        dict(edit, permissions=[]),
        dict(edit, permissions=["admin"]),
    ]:
        call("/api/edit", bad, opener=web, status=400)
    state = call("/api/status", opener=web)["grants"][0]
    assert all(state[k] == edit[k] for k in edit), state
    result = rpc(key, "tools/call", {"name": "read_note", "arguments": {"path": "Private.md"}})
    assert "classified" not in str(result), result
    call("/api/revoke", {"id": grant["id"]}, opener=web)
    call("/api/revoke", {"id": grant["id"]}, opener=web)
    rpc(key, "tools/list", {}, 401)
    redirect = "http://127.0.0.1:9090/callback"
    client = call("/register", {"redirect_uris": [redirect]}, status=201)["client_id"]
    verifier = "x" * 64
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().strip("=")
    common = {"client_id": client, "redirect_uri": redirect, "resource": origin + "/mcp"}
    query = parse.urlencode(dict(common, response_type="code", state="state",
                                 code_challenge=challenge, code_challenge_method="S256"))
    call("/api/approve", dict(grants, query=query, name="x" * 101), opener=web, status=400)
    approval = dict(grants, query=query, name="  T3 remote  ")
    callback = call("/api/approve", approval, opener=web)["redirect"]
    code = parse.parse_qs(parse.urlsplit(callback).query)["code"][0]
    auth = dict(common, code=code, grant_type="authorization_code", code_verifier=verifier)
    call("/token", dict(auth, code_verifier="y"*64), status=400, form=True)
    tokens = call("/token", auth, form=True)
    call("/token", auth, status=400, form=True)
    rpc(tokens["access_token"], "tools/list", {})
    rotated = call("/token", dict(common, grant_type="refresh_token",
                                  refresh_token=tokens["refresh_token"]), form=True)
    rpc(tokens["access_token"], "tools/list", {}, 401)
    rpc(rotated["access_token"], "tools/list", {})
    oauth = next(g for g in call("/api/status", opener=web)["grants"] if g["kind"] == "OAuth")
    assert oauth["name"] == "T3 remote"
    call("/api/activity", {}, status=401)
    call("/api/retention", {"retention": 500}, status=401)
    call("/api/retention", {"retention": 499}, opener=web, status=400)
    history = call("/api/activity", {"name": "T3 remote", "outcome": "ok"}, opener=web)
    assert history["retention"] == call("/api/status", opener=web)["retention"] == 10000
    call("/api/retention", {"retention": 5000}, opener=web)
    assert call("/api/status", opener=web)["retention"] == 5000
    assert all(row["name"] == "T3 remote" for row in history["rows"])
    assert [r["event"] for r in history["rows"] if r["event"].startswith("OAuth")] == [
        "OAuth token refreshed", "OAuth sign-in"]
    assert all(secret not in str(history) for secret in [code, verifier, tokens["access_token"],
                                                        rotated["refresh_token"]])
    revoked = call("/api/activity", {"name": "edited"}, opener=web)
    assert revoked["rows"][0]["event"] == "Access revoked"
    assert sum(row["event"] == "Access revoked" for row in revoked["rows"]) == 1
    denied = call("/api/activity", {"name": "edited", "outcome": "denied"}, opener=web)
    assert denied["total"] and all(r["outcome"] == "denied" for r in denied["rows"])
    call("/api/edit", {"id": oauth["id"], "name": "oauth-edited", "folder": "Work",
                       "permissions": ["read"]}, opener=web)
    assert call("/api/status", opener=web)["grants"][0]["name"] == oauth["name"]
    tools = [tool["name"] for tool in rpc(rotated["access_token"], "tools/list", {})["result"]["tools"]]
    assert "read_note" in tools and "search_notes" not in tools, tools


def simulate_sync(root):
    assert call("/api/setup") == {"configured": False, "claimed": True}
    grant = {"name": "writer", "folder": "Work", "permissions": ["create"]}
    key = call("/api/grants", grant, opener=web)["key"]
    blocked = rpc(key, "tools/call", {"name": "create_note", "arguments": {
        "path": "Work/Blocked.md", "content": "blocked"}})["result"]
    assert blocked["isError"] and blocked["structuredContent"] == {
        "error": "Writes require bidirectional Obsidian Sync.", "code": "sync_mode", "retryable": False}
    assert not (root / "vault/Work/Blocked.md").exists()
    empty = root / "vault/Work/Empty"
    empty.mkdir()
    remove = {"name": "delete_folder", "arguments": {"path": "Work/Empty"}}
    deleter = call("/api/grants", {"name": "cleanup", "folder": "Work",
                                   "permissions": ["delete"]}, opener=web)["key"]
    assert "delete_folder" not in {t["name"] for t in rpc(deleter, "tools/list", {})["result"]["tools"]}
    blocked = rpc(deleter, "tools/call", remove)["result"]
    assert blocked["isError"] and "bidirectional" in blocked["structuredContent"]["error"]
    assert empty.is_dir()
    credentials = {"email": "test@example.org", "password": "dummy-pass", "mfa": "123456"}
    assert call("/api/login", credentials, opener=web)["vaults"] == ["Notes", "Team"]
    setup = {"vault": "Notes", "password": "vault-secret", "write": True}
    call("/api/connect", setup, opener=web)
    assert call("/api/setup") == {"configured": True, "claimed": True}
    call("/api/connect", setup, opener=web, status=400)
    assert (root / "sync-mode").read_text() == "bidirectional"
    for _ in range(50):
        if "Running" in call("/api/status", opener=web)["sync"]:
            break
        time.sleep(.1)
    names = {tool["name"] for tool in rpc(key, "tools/list", {})["result"]["tools"]}
    assert not names.intersection({"get_vault_overview","find_related_notes"})
    assert "error" in rpc(key,"tools/call",{"name":"get_vault_overview"})
    params = {"name": "create_note", "arguments": {"path": "Work/Draft.md", "content": "new"}}
    def schemas(token):
        return {t["name"]: t["inputSchema"]["properties"]
                for t in rpc(token, "tools/list", {})["result"]["tools"]}

    def denied_content(token, request):
        assert "return_content" not in schemas(token)[request["name"]]
        forged = dict(request, arguments=dict(request["arguments"], return_content=True))
        response = rpc(token, "tools/call", forged)
        assert "error" in response and "result" not in response, response

    denied_content(key, params)
    assert not (root / "vault/Work/Draft.md").exists()
    result = rpc(key, "tools/call", params)
    assert (root / "vault/Work/Draft.md").read_text() == "new", result
    assert "content" not in result["result"]["structuredContent"]
    params["arguments"]["path"] = "Forbidden.md"
    rpc(key, "tools/call", params)
    assert not (root / "vault/Forbidden.md").exists()
    grant["permissions"] = ["read", "create", "edit"]
    editor = call("/api/grants", grant, opener=web)["key"]
    names = schemas(editor)
    for name in ["create_note", "edit_note", "patch_note", "edit_section", "manage_tasks", "manage_frontmatter"]:
        assert names[name]["return_content"]["type"] == "boolean"
    assert "patch_note" in names and "move_note" not in names
    assert "delete_folder" not in names and "error" in rpc(editor, "tools/call", remove)
    assert empty.is_dir()
    assert set(schemas(deleter)["delete_folder"]) == {"path"}
    hidden = empty / ".hidden"
    hidden.touch()
    blocked = rpc(deleter, "tools/call", remove)["result"]
    assert blocked["isError"] and blocked["structuredContent"]["code"] == "not_empty"
    hidden.unlink()
    removed = rpc(deleter, "tools/call", remove)["result"]
    assert removed["structuredContent"] == {"path": "Work/Empty", "deleted": True}
    assert not empty.exists()
    empty.mkdir()

    def tool(name, **args):
        result = rpc(editor, "tools/call", {"name": name, "arguments": args})["result"]
        assert not result.get("isError"), result
        data = result["structuredContent"]
        if args.get("return_content"):
            written = (root / "vault" / args["path"]).read_bytes()
            assert data["content"].encode() == written
            assert data["revision"] == hashlib.sha256(written).hexdigest()
        return data

    def fails(name, code, **args):
        result = rpc(editor, "tools/call", {"name": name, "arguments": args})["result"]
        assert result["isError"], result
        error = result["structuredContent"]
        assert error.get("code") == code and error["error"], error
        assert json.loads(result["content"][0]["text"]) == error
        return error["error"]

    fails("read_multiple_notes", "invalid_arguments", paths=[])
    fails("read_note", "invalid_path", path="Work/Draft.md/Child.md")
    fails("create_note", "already_exists", path="Work/Draft.md")
    assert fails("read_note", "not_found", path="Work/Missing.md") == "path does not exist"
    info = tool("get_vault_info")
    assert info["permissions"] == grant["permissions"] and info["last_index_scan"]
    assert info["attachment_sync"]
    tool("create_folder", path="Work/Files")
    pdf = "Work/Files/Doc.pdf"
    data = base64.b64encode(b"%PDF-1.7\n").decode()
    tool("upload_attachment", path=pdf, data=data)
    assert tool("read_attachment", path=pdf)["data"] == data
    assert tool("read_attachment", path=pdf, limit=4)["next_offset"] == 4
    assert tool("read_attachment", path=pdf, offset=4)["data"] == base64.b64encode(b"-1.7\n").decode()
    fails("upload_attachment", "already_exists", path=pdf, data=data)
    fails("upload_attachment", "invalid_path", path="Work/bad.md", data=data)
    fails("upload_attachment", "invalid_base64", path="Work/Files/Bad.pdf", data="invalid-secret!")
    events = str(call("/api/status", opener=web)["events"])
    for reason in ["already_exists", "invalid_path", "invalid_base64"]:
        assert f"upload_attachment · failed ({reason}) ·" in events
    for private in [pdf, data, "invalid-secret!", "invalid base64 data", editor]:
        assert private not in events
    fails("read_attachment", "outside_scope", path="Private.pdf")
    fails("create_folder", "invalid_path", path="Work/../private")
    base = "Work/Files/Table.base"
    created = tool("manage_bases", path=base, action="create", content="views: []")
    tool("manage_bases", path=base, action="update", revision=created["revision"], content="views: []\n")
    fails("manage_bases", "revision_mismatch", path=base, action="update", revision=created["revision"], content="views: []")
    assert tool("manage_bases", path=base, action="read")["content"] == "views: []\n"
    assert len(tool("list_files", folder="Work/Files")["files"]) == 2
    path = "Work/Files/Plan.md"
    body = "# Today\n- [ ] draft\n# Later\n[[Draft]] [[Missing]] ![[Doc.pdf]]"
    note = tool("create_note", path=path, content=body, return_content=True)
    assert tool("read_note", path=path, section="Today")["content"] == "- [ ] draft\n"
    assert tool("read_note", path=path, start_line=2, end_line=2)["content"] == "- [ ] draft\n"
    assert len(tool("read_multiple_notes", paths=[path, "Work/Draft.md"])["notes"]) == 2
    fails("read_multiple_notes", "outside_scope", paths=[path, "Private.md"])
    fails("list_files", "invalid_cursor", after="Work/private-cursor")
    fails("list_files", "invalid_path", folder="Work/")
    fails("read_multiple_notes", "section_not_found", paths=[path], section="private-section")
    fails("read_multiple_notes", "invalid_line_range", paths=[path], end_line=100)
    events = str(call("/api/status", opener=web)["events"])
    for reason in ["invalid_cursor", "invalid_path", "section_not_found", "invalid_line_range"]:
        assert f"failed ({reason})" in events
    assert "private-cursor" not in events and "private-section" not in events
    links = tool("get_outgoing_links", path=path)["links"]
    assert [link["broken"] for link in links] == [False, True, False], links
    task, = tool("manage_tasks", action="find", folder="Work/Files")["tasks"]
    assert task["line"] == 2 and task["revision"] == note["revision"]
    done = tool("manage_tasks", action="complete", path=path, line=2, revision=task["revision"], return_content=True)
    section = tool("edit_section", path=path, section="Today", revision=done["revision"], content="alpha beta", return_content=True)
    replacements = [{"old_text":"alpha","new_text":"new"}, {"old_text":"missing","new_text":"more"}]
    fails("patch_note", "patch_mismatch", path=path, revision=section["revision"], replacements=replacements)
    assert tool("read_note", path=path)["revision"] == section["revision"]
    replacements[1]["old_text"] = "beta"
    changed = tool("patch_note", path=path, revision=section["revision"], replacements=replacements, return_content=True)
    for rev, reason in [(section["revision"], "revision_stale"), ("private-token", "revision_malformed"),
                        ("0" * 64, "revision_unrecognized")]:
        error = fails("patch_note", "revision_mismatch", path=path, revision=rev, old_text="new", new_text="lost")
        assert "Read the note again" in error
        events = str(call("/api/status", opener=web)["events"])
        assert f"patch_note · failed ({reason})" in events and rev not in events and path not in events
    fresh, = tool("read_multiple_notes", paths=[path])["notes"]
    assert fresh["revision"] == changed["revision"] and fresh["content"] == changed["content"]
    props = tool("manage_frontmatter", path=path, revision=changed["revision"], set={"tags":["team"],"published":True}, return_content=True)
    assert tool("read_note", path=path, section="Today")["content"] == "new more\n"
    assert tool("get_note_history", path=path, revision=note["revision"])["content"] == body
    assert tool("get_note_history", path=path)["versions"][0]["revision"] == changed["revision"]
    assert {c["path"] for c in tool("get_recent_changes", since=info["cursor"])["changes"]} == {path}
    append = call("/api/grants", dict(grant,permissions=["append"]), opener=web)["key"]
    patch = {"name":"patch_note","arguments":{"path":path,"revision":props["revision"],"operation":"append","content":"!"}}
    denied_content(append, patch)
    edit_only = call("/api/grants", dict(grant, permissions=["edit"]), opener=web)["key"]
    denied_content(edit_only, patch)
    appended = rpc(append,"tools/call",patch)["result"]
    assert not appended.get("isError") and "content" not in appended["structuredContent"]
    tool("patch_note", path=path, operation="append", revision=appended["structuredContent"]["revision"],
         content="!", return_content=True)
    patch["arguments"].update(operation="replace",old_text="new",new_text="old")
    assert "error" in rpc(append,"tools/call",patch)
    assert tool("read_note", path=path)["content"].endswith("!")
    exercise_task_ids(tool, fails)
    before_move = tool("get_vault_info")["cursor"]
    move = {"name": "move_note", "arguments": {"path": "Work/Draft.md", "destination": "Work/Final.md",
            "revision": result["result"]["structuredContent"]["revision"]}}
    assert "error" in rpc(editor, "tools/call", move)
    grant["permissions"].append("delete")
    mover = call("/api/grants", grant, opener=web)["key"]
    stale = dict(move, arguments=dict(move["arguments"], revision="private-revision"))
    failure = rpc(mover, "tools/call", stale)["result"]
    assert failure["isError"] and "private-revision" in failure["structuredContent"]["error"]
    assert failure["structuredContent"]["code"] == "revision_mismatch"
    events = str(call("/api/status", opener=web)["events"])
    assert "patch_note · failed (patch_mismatch) ·" in events
    assert "move_note · failed (revision_mismatch) ·" in events
    assert "move_note · denied ·" in events
    for private in [mover, path, "Work/Final.md", "alpha", "private-revision",
                    move["arguments"]["revision"], "revision mismatch:", "old_text"]:
        assert private not in events
    preview = rpc(mover, "tools/call", dict(move, arguments=dict(move["arguments"], preview=True)))
    assert preview["result"]["structuredContent"]["affected_notes"] == [path], preview
    assert preview["result"]["structuredContent"]["links"] == [{"path":path, "from":"Draft", "to":"Work/Final"}]
    assert not (root / "vault/Work/Final.md").exists()
    assert tool("get_recent_changes", since=before_move)["changes"] == []
    moved = rpc(mover, "tools/call", move)
    assert (root / "vault/Work/Final.md").read_text() == "new", moved
    first = tool("get_recent_changes", since=before_move, limit=1)
    created, = first["changes"]
    assert first["has_more"] and first["cursor"] == created["id"]
    updated, deleted = tool("get_recent_changes", since=first["cursor"])["changes"]
    assert created["kind"] == "created" and created["moved_from"] == "Work/Draft.md"
    assert deleted["kind"] == "deleted" and deleted["moved_to"] == "Work/Final.md"
    assert created["move_id"] == deleted["move_id"] == created["id"]
    assert updated["kind"] == "updated" and updated["path"] == path and "move_id" not in updated
    assert tool("get_note_history", path="Work/Draft.md", revision=move["arguments"]["revision"])["content"] == "new"
    batch_name = "write_multiple_notes"
    schema = next(t["inputSchema"] for t in rpc(key, "tools/list", {})["result"]["tools"]
                  if t["name"] == batch_name)
    assert schema["properties"]["operations"]["items"]["properties"]["action"]["enum"] == ["create"]
    assert batch_name not in {t["name"] for t in rpc(append, "tools/list", {})["result"]["tools"]}
    paths = ["Work/Batch" + suffix + ".md" for suffix in "ABC"]
    seed = [{"action": "create", "path": p, "content": "old"} for p in paths[1:]]
    def batch(token, operations):
        return rpc(token, "tools/call", {"name": batch_name, "arguments": {"operations": operations}})

    assert batch(key, [dict(seed[0], return_content=True)])["result"]["isError"]
    seeded = batch(key, seed)["result"]["structuredContent"]["results"]
    operations = [
        {"action": "create", "path": paths[0], "content": "new"},
        {"action": "edit", "path": paths[1], "content": "edited", "revision": seeded[0]["revision"]},
        {"action": "delete", "path": paths[2], "revision": seeded[1]["revision"]},
    ]
    assert "error" in batch(editor, operations)
    stale_batch = batch(mover, operations[:2] + [dict(operations[2], revision="stale")])["result"]
    assert stale_batch["isError"] and stale_batch["structuredContent"]["code"] == "revision_mismatch"
    assert not (root / "vault" / paths[0]).exists()
    assert (root / "vault" / paths[1]).read_text() == "old"
    applied = batch(mover, operations)["result"]["structuredContent"]["results"]
    assert [entry["path"] for entry in applied] == paths
    assert tool("read_note", path=paths[1])["revision"] == applied[1]["revision"]
    assert (root / "vault" / applied[2]["trashed"]).read_text() == "old"
    assert not (root / "vault" / paths[2]).exists()
    for op in operations[1:]:
        assert tool("get_note_history", path=op["path"], revision=op["revision"])["content"] == "old"
    os.kill(int((root / "sync.pid").read_text()), signal.SIGTERM)
    for _ in range(50):
        if "Running" not in call("/api/status", opener=web)["sync"]:
            break
        time.sleep(.05)
    assert "Running" not in call("/api/status", opener=web)["sync"]
    blocked = rpc(deleter, "tools/call", remove)["result"]
    assert blocked["isError"] and blocked["structuredContent"]["retryable"] and empty.is_dir()
    read = rpc(editor, "tools/call", {"name": "read_note", "arguments": {"path": "Work/Final.md"}})["result"]
    assert read["structuredContent"]["content"] == "new", read
    names = {tool["name"] for tool in rpc(editor, "tools/list", {})["result"]["tools"]}
    assert "edit_note" in names, names
    stopped = batch(key, [{"action": "create", "path": paths[2]}])["result"]
    assert stopped["isError"] and stopped["structuredContent"]["retryable"]
    assert not (root / "vault" / paths[2]).exists()
    failed = rpc(editor, "tools/call", {"name": "edit_note", "arguments": {
        "path": "Work/Final.md", "content": "edited",
        "revision": read["structuredContent"]["revision"]}})["result"]
    assert failed["isError"] is True, failed
    error = failed["structuredContent"]
    assert error["code"] == "sync_unavailable", error
    assert "Sync" in error["error"] and error["retryable"] is True and error["retry_after_seconds"] == 30, error
    assert (root / "vault/Work/Final.md").read_text() == "new"
    denied = rpc(key, "tools/call", {"name": "edit_note", "arguments": {
        "path": "Work/Final.md", "content": "unauthorized",
        "revision": read["structuredContent"]["revision"]}})
    assert "error" in denied and "result" not in denied, denied
    assert (root / "vault/Work/Final.md").read_text() == "new"


def main(tmp):
    root = Path(tmp)
    work = root / "vault/Work"
    for folder in ["Assets", "EmptyOverview", "Team/Docs", ".hidden"]:
        (work / folder).mkdir(parents=True)
    (work / "Assets/Image.png").write_bytes(b"image")
    (work / "Team/Docs/Guide.md").write_text("guide")
    (work / ".hidden/Hidden.md").write_text("hidden")
    (root / "vault/Private").mkdir()
    (root / "vault/Private/Secret.md").write_text("private")
    (work / "Note.md").write_text("welcome")
    (root / "vault/Private.md").write_text("classified")
    (work / "link.md").symlink_to("../Private.md")
    (root / "node").write_text("""#!/usr/bin/env python3
import json, sys
args = json.load(sys.stdin)
assert "dummy-pass" not in str(sys.argv)
if args[0] == "login":
    assert args[-1] == "123456" and "dummy-pass" in args
elif args[0] == "sync-list-remote":
    print(json.dumps({"vaults":[{"name":"Notes"}],"shared":[{"name":"Team"}]}))
elif args[0] == "sync-setup":
    assert "Notes" in args and "vault-secret" in args
elif args[0] == "sync-config":
    assert "bidirectional" in args and "image,audio,video,pdf,unsupported" in args
else:
    sys.exit(1)
""")
    (root / "ob").write_text("""#!/bin/sh
echo "Another sync instance is already running for this vault. private-host.example" >&2
echo $$ > sync.pid
exec sleep 60
""")
    for name in ["node", "ob"]:
        (root / name).chmod(0o700)
    server = subprocess.Popen([Path("target/debug/obsidian-mcp").resolve()], cwd=root,
                              start_new_session=True, stderr=subprocess.PIPE, env=dict(os.environ, HOME=tmp, SYNC_ATTACHMENTS="true", PUBLIC_URL=origin, LISTEN_ADDR="127.0.0.1:8731",
                              PATH=tmp + os.pathsep + os.environ["PATH"]))
    try:
        for _ in range(100):
            assert server.poll() is None
            try:
                if (root / "owner").exists() and call("/health") == b"ok":
                    break
            except error.URLError:
                pass
            time.sleep(.05)
        exercise(root)
        simulate_sync(root)
        status = call("/api/status", opener=web)
        assert "edit_note · failed (sync_unavailable) ·" in str(status["events"])
        usage = {r["operation"]: r for r in status["usage"]}
        assert usage["edit_note"]["failures"] == usage["edit_note"]["denials"] == 1
        print("MCP, scope isolation, revocation and OAuth checks passed")
    finally:
        os.killpg(server.pid, signal.SIGTERM)
        _, logs = server.communicate()
        assert b"private-host.example" not in logs
    assert b"SIGTERM" in logs and b"another sync instance" in logs, logs


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        main(tmp)
