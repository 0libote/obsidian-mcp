"""Run the actual CLI against a simulated service in a network-isolated container."""
import json
from pathlib import Path
import subprocess
import sys

image = sys.argv[1] if len(sys.argv) > 1 else "obsidian-mcp:local"
boot = Path("src/headless.rs").read_text().split('const BOOT: &str = r#"')[1].split('"#;')[0]
mock = """
global.fetch = async (url, options) => {
  if (options.method === 'OPTIONS') return new Response();
  const payload = JSON.parse(options.body);
  if (url.endsWith('/user/signin') && payload.password === 'sample' && !payload.mfa)
    return Response.json({token:'dummy', name:'test', email:'test@example.org'});
  if (url.endsWith('/vault/list') && payload.token === 'dummy')
    return Response.json({vaults:[{name:'Test', id:'1', region:'test'}],shared:[]});
  throw Error('Unexpected request');
};
"""
command = r'''node -e "$1" <<'LOGIN'
["login","--email","test@example.org","--password","sample"]
LOGIN
node -e "$1" <<'LIST'
["sync-list-remote","--json"]
LIST'''
output = subprocess.check_output(
    ["docker", "run", "--rm", "--network", "none", "--read-only", "--tmpfs", "/tmp",
     "-e", "HOME=/tmp", "--entrypoint", "sh", image, "-ec", command, "test", mock + boot],
    text=True,
)
assert json.loads(output.split("\n", 1)[1])["vaults"][0]["name"] == "Test"
print("Headless sign-in without MFA and vault listing passed")
