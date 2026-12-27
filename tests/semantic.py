"""Exercise a disposable vault with a real local model and with inference disabled."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time
from urllib.error import URLError

from smoke import call, origin, rpc, web

binary = Path("target/debug/obsidian-mcp").resolve()
pricing = "FTL/Notes/CTCU GP%.md"
sales = "FTL/Daily/2025-10-02 Sales.md"
veterinary = "FTL/Notes/Record.md"
health = "FTL/Notes/Health.md"
phrase = "medical care for canines"


def wait_for(check):
    for _ in range(200):
        if check():
            return
        time.sleep(.1)
    raise AssertionError(f"Timed out waiting for {check}")


@contextmanager
def server(root, model, **options):
    env = dict(os.environ, PUBLIC_URL=origin, LISTEN_ADDR="127.0.0.1:8731",
               HOME=str(root), OBSIDIAN_MODEL_DIR=model, **options)
    process = subprocess.Popen([binary], cwd=root, env=env, stderr=subprocess.PIPE)

    def started():
        assert process.poll() is None
        try:
            return call("/health") == b"ok"
        except URLError:
            return False

    try:
        wait_for(started)
        yield
    finally:
        process.terminate()
        logs = process.communicate(timeout=10)[1]
        for secret in [b"canines", b"puppies", b"CTCU", b"classified"]:
            assert secret not in logs


def tool(name, **args):
    result = rpc(key, "tools/call", {"name": name, "arguments": args})["result"]
    assert not result.get("isError"), result
    return result["structuredContent"]


def paths(query, **args):
    data = tool("search_notes", query=query, **args)
    assert "Private" not in str(data) and "classified" not in str(data)
    return [r["path"] for r in data["results"]]


def diagnostics(status, model_ready, indexed, embedded, **args):
    info = tool("get_vault_info", **args)
    assert info["semantic_status"] == status, info
    assert info["semantic"] == dict(model_ready=model_ready, indexed_notes=indexed,
                                    embedded_notes=embedded, pending_notes=indexed - embedded), info


def ready():
    return tool("get_vault_overview")["semantic_status"] == "ready"


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    folder = root / "vault/FTL/Done"
    folder.mkdir(parents=True)
    (folder / "First.md").write_text("one")
    (folder.parent / "New.md").write_text("two")
    # Pause the second embedding and later the query during permission revocation.
    encoder = root / "encoder"
    (root / "model.onnx").touch()
    encoder.write_text("""#!/usr/bin/python3
import json, sys, time
from pathlib import Path
for line in sys.stdin:
    text = json.loads(line)
    if "two" in text:
        Path("embedding").touch()
        while not Path("finish").exists():
            time.sleep(.005)
    if text == "probe":
        Path("started").touch()
        while not Path("resume").exists():
            time.sleep(.005)
    sys.stdout.buffer.write(bytes(384 * 4))
    sys.stdout.flush()
""")
    encoder.chmod(0o700)
    with server(root, str(root), OBSIDIAN_EMBED_WORKER=str(encoder)):
        call("/api/claim", {"key": (root / "owner").read_text().strip(),
                            "username": "tester", "password": "x"}, opener=web)
        key = call("/api/grants", {"name": "test", "folder": "FTL",
                                   "permissions": ["read", "search"]}, opener=web)["key"]
        try:
            wait_for((root / "embedding").exists)
            diagnostics("ready", True, 1, 1, path="FTL/Done")
            diagnostics("indexing", True, 2, 1)
        finally:
            (root / "finish").touch()
        wait_for(ready)
        grant = call("/api/status", opener=web)["grants"][0]
        with ThreadPoolExecutor() as pool:
            pending = pool.submit(rpc, key, "tools/call",
                                  {"name": "search_notes", "arguments": {"query": "probe"}})
            try:
                wait_for((root / "started").exists)
                edit = dict(id=grant["id"], name="test", folder="FTL", permissions=["read"])
                call("/api/edit", edit, opener=web)
            finally:
                (root / "resume").touch()
            assert pending.result()["error"]["message"] == "Access denied"
            usage = {row["operation"]: row for row in call("/api/status", opener=web)["usage"]}
            assert usage["search_notes"]["denials"] == 1 and usage["search_notes"]["failures"] == 0
    with server(root, str(root / "missing")):
        diagnostics("lexical", False, 2, 2)


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    vault = root / "vault"
    fixtures = {
        pricing: "Odoo pricing: add 15% duty and £10 freight to supplier price.",
        sales: "Daily sales report. CTC sold three units.",
        "FTL/Archive/EOD.md": "CTC formulas from earlier years.",
        "FTL/Parts.md": "Use ZX-912, then check stock.",
        "FTL/Similar.md": "Use ZX-9120 instead, check stock.",
        "FTL/Old.md": "<!-- obsidian-mcp:index -->\nCTC legacyonly",
        "FTL/AI Index.md": "Handwritten guide",
        veterinary: "A veterinarian treats sick puppies.",
        health: "Animal hospital for injured dogs.",
        "FTL2/Private.md": phrase + " classified",
    }
    for path, body in fixtures.items():
        file = vault / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(body)

    with server(root, str(root / "missing")):
        call("/api/claim", {"key": (root / "owner").read_text().strip(),
                            "username": "tester", "password": "x"}, opener=web)
        key = call("/api/grants", {"name": "test", "folder": "FTL",
                                   "permissions": ["read", "search"]}, opener=web)["key"]
        diagnostics("lexical", False, 8, 0)
        diagnostics("lexical", False, 3, 0, path="FTL/Notes")
        assert not paths(phrase) and not paths("legacyonly")
        assert paths("CTC")[0] == pricing
        assert paths("CTC formulas")[0] == pricing
        assert paths("handwritten") == ["FTL/AI Index.md"]
        assert paths("ZX-912") == ["FTL/Parts.md"]
        assert paths("veterinarin", fuzzy=True) == [veterinary]
        assert paths("CTC", folder="FTL/Daily") == [sales]
        assert paths("CTC daily sales")[0] == sales
        info = tool("get_vault_overview")
        assert info["notes"] == 8 and info["folder_count"] == 3, info
        assert pricing in info["important_notes"] and "Private" not in str(info)
        assert (vault / "FTL/Old.md").read_text() == fixtures["FTL/Old.md"]
        assert tool("find_related_notes", path="FTL/Parts.md")["results"][0]["path"] == "FTL/Similar.md"
        for name, args in [("find_related_notes", {"path": "FTL2/Private.md"}),
                           ("get_vault_overview", {"folder": "FTL2"})]:
            result = rpc(key, "tools/call", {"name": name, "arguments": args})["result"]
            assert result["isError"] and "classified" not in str(result)

    model = os.environ.get("OBSIDIAN_MODEL_DIR")
    if not model:
        print("Lexical fallback checks passed. Set OBSIDIAN_MODEL_DIR for real inference.")
        raise SystemExit
    queries = ["electricity outage food rescue using mobile cooling",
               "keeping groceries safe when power cuts occur"]
    cargo, produce, choir, stars = [f"FTL/Trials/2025-10-02 ID-{i}.md" for i in range(4)]
    for path, sentence in zip([cargo, produce, choir, stars], [
        "If the mains fails, move perishable cargo to a refrigerated lorry before spoilage.",
        "During a blackout, preserve fresh produce by transferring it into a cold van.",
        "The choir rehearses four part harmonies for a concert.",
        "Astronomers observe distant stars through a telescope.",
    ]):
        file = vault / path
        file.parent.mkdir(exist_ok=True)
        fixtures[path] = (f"---\ntags: [shared, sample]\nstatus: active\n---\n# {file.stem}\n"
                          f"{sentence}\n\n[[Index]] [Reference](guide.md)")
        file.write_text(fixtures[path])

    with server(root, model):
        wait_for(ready)
        for query in queries:
            hits = paths(query, folder="FTL/Trials")
            assert set(hits) == {cargo, produce}, (query, hits)
            assert not paths(query, exclude_folders=["FTL/Trials"])
        mixed = vault / cargo
        mixed.write_text("# Music\nThe choir rehearses four part harmonies for a concert.\n"
                         "# Plan\nIf the mains fails, move perishable cargo to a refrigerated lorry before spoilage.")
        wait_for(lambda: set(paths("rehearses", exact=True, folder="FTL/Trials")) == {cargo, choir})
        wait_for(ready)
        assert set(paths(queries[0], folder="FTL/Trials")) == {cargo, produce}
        mixed.write_text(fixtures[stars])
        wait_for(lambda: not paths("lorry", exact=True))
        wait_for(ready)
        assert paths(queries[0], folder="FTL/Trials") == [produce]
        for query in ["CTC", "CTC formulas", "how do we calculate import costs"]:
            results = paths(query)
            assert results and results[0] == pricing, (query, results)
        assert paths("CTC daily sales")[0] == sales
        assert paths("CTC", folder="FTL/Archive") == ["FTL/Archive/EOD.md"]
        assert paths("ZX-912", exact=True) == ["FTL/Parts.md"]
        assert set(paths(phrase)) == {veterinary, health}
        assert paths(phrase, exclude_folders=["FTL/Notes"]) == []
        assert paths(phrase, tag="missing") == []
        assert paths(phrase, modified_before=1) == []
        related = tool("find_related_notes", path=veterinary)
        assert related["results"][0]["path"] == health, related
        assert veterinary not in str(related["results"]) and "Private" not in str(related)
        assert "puppies" not in str(related)
        new = vault / "FTL/New.md"
        new.write_text("Veterinary treatment for sick dogs")
        wait_for(lambda: "FTL/New.md" in paths(phrase))
        moved = vault / "FTL/Moved.md"
        new.rename(moved)
        wait_for(lambda: "FTL/Moved.md" in paths(phrase) and "FTL/New.md" not in paths(phrase))
        moved.write_text("orange pineapple fruit")
        wait_for(lambda: paths("pineapple", exact=True) == ["FTL/Moved.md"])
        wait_for(ready)
        assert "FTL/Moved.md" not in paths(phrase)
        moved.unlink()
        wait_for(lambda: not paths("pineapple", exact=True))
        assert tool("get_vault_overview")["recent_changes"][0]["kind"] == "deleted"
        assert {str(f.relative_to(vault)) for f in vault.rglob("*") if f.is_file()} == set(fixtures)

    old = vault / veterinary
    stat = old.stat()
    old.write_text("z" * stat.st_size)
    os.utime(old, ns=(stat.st_atime_ns, stat.st_mtime_ns))
    (vault / health).unlink()
    with server(root, model):
        wait_for(ready)
        assert not paths(phrase), paths(phrase)
        with sqlite3.connect(root / "state.sqlite") as db:
            assert db.execute("SELECT count(*) FROM minilm_v2 WHERE path IN (?,?)",
                              (health, "FTL/Moved.md")).fetchone() == (0,)
            assert db.execute("SELECT length(vector) FROM minilm_v2 WHERE path=?",
                              (pricing,)).fetchone() == (1536,)
    print("Lexical fallback, MiniLM retrieval, scope, privacy and lifecycle passed")
