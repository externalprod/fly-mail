"""Build and install the npm tarball locally, without contacting the npm registry."""
import json
import os
from pathlib import Path
import shutil
import subprocess
from test_support import Mailbox, setup

exe, tmp, root = setup()
npm = shutil.which("npm.cmd" if os.name == "nt" else "npm")
assert npm, "npm is required"
version = json.loads(Path("package.json").read_text())["version"]
try:
    packed, = json.loads(subprocess.check_output(
        [npm, "pack", "--ignore-scripts", "--json", "--pack-destination", root]))
    assert packed["id"] == f"@defopac/fly-mail@{version}"
    paths = {entry["path"] for entry in packed["files"]}
    assert {"src/main.rs", "Cargo.lock", "src/app.js", "npm/client.js", "npm/cli.js",
            "test_delivery.py", "rss-1.2.1.svg", "rss-1.2.1.ru.svg",
            "rss-1.2.1.mobile.svg", "rss-1.2.1.ru.mobile.svg", "test_browser.py", "test_package.py"} <= paths
    assert not any(p.endswith((".pem", ".eml", ".conf", ".key", ".env")) for p in paths)
    subprocess.run([npm, "install", "--offline", "--ignore-scripts", "--no-audit",
                    "--no-fund", "./" + packed["filename"]], check=True, cwd=root)
    cli = ["node", "node_modules/@defopac/fly-mail/npm/cli.js"]
    assert subprocess.check_output([*cli, "--version"], cwd=root, text=True).strip() == version
    assert subprocess.run([*cli, "init", "--invalid"], cwd=root, capture_output=True).returncode != 0
    assert not (root / "postbox.conf").exists()
    subprocess.run([*cli, "init", "--unprivileged"], cwd=root, check=True)
    config = root / "postbox.conf"
    before = config.read_bytes()
    assert b"SUBMIT=127.0.0.1:1465" in before.splitlines()
    assert b"POP=127.0.0.1:1995" in before.splitlines()
    assert subprocess.run([*cli, "init"], cwd=root, capture_output=True).returncode != 0
    assert config.read_bytes() == before
    if os.name != "nt":
        assert config.stat().st_mode & 0o077 == 0
    box = Mailbox(exe, root)
    # Compile from the source inside the archive, then test that very executable.
    subprocess.run([*cli, "check"], cwd=root, check=True)
    box.exe = root / ".fly-mail" / "target" / "release" / exe.name
    assert subprocess.check_output([box.exe, "--version"], text=True).strip() == "FlyMail " + version
    with box:
        env = {**os.environ, "FLY_MAIL_TOKEN": box.token, "FLY_MAIL_PORT": box.url.split(":")[-1]}
        assert json.loads(subprocess.check_output([*cli, "status"], cwd=root, env=env))["messages"] == 0
        subprocess.run(["node", "--input-type=module", "-e", """
import {FlyMail} from '@defopac/fly-mail';
import assert from 'node:assert/strict';
const m = new FlyMail();
assert((await m.send({to:'me+local@example.test',subject:'Request',body:'Hello'})).ok);
const {items} = await m.list({q:'request'});
assert.equal(items.length, 1);
const {id} = items[0];
assert.match((await m.read(id)).body, /Hello/);
assert((await m.download(id)).includes('Hello'));
assert.equal((await m.flag(id, 'read', true)).flags, 1);
await assert.rejects(m.send({to:'external@example.test', body:'Hello'}),
  {status:422, code:'relay_disabled', retryable:false});
"""], cwd=root, env=env, check=True)
    print("npm tarball, CLI and installed client checks passed")
finally:
    tmp.cleanup()
