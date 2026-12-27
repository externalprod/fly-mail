"""Run the local release checks on Windows or Linux."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--audit", action="store_true", help="also run cargo audit with a fresh advisory database")
parser.add_argument("--browser", action="store_true", help="test desktop and mobile webmail with Chromium")
parser.add_argument("--package", action="store_true", help="build and test an isolated npm installation")
args = parser.parse_args()
os.chdir(Path(__file__).resolve().parent)


def run(*cmd):
    print("+", *cmd, flush=True)
    subprocess.run(cmd, check=True)


run(sys.executable, "test_docs.py")
run("cargo", "fmt", "--all", "--", "--check")
run("cargo", "clippy", "--locked", "--release", "--all-targets", "--", "-D", "warnings")
run("cargo", "test", "--locked", "--release")
run("cargo", "build", "--locked", "--release")
run("node", "--check", "src/app.js")
run("node", "--test", "npm/client.test.js")
metadata = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--no-deps", "--format-version=1"]))
binary = Path(metadata["target_directory"]) / "release" / ("postbox.exe" if os.name == "nt" else "postbox")
for suite in ("test.py", "test_web.py", "test_api.py", "test_delivery.py"):
    run(sys.executable, suite, binary)
if args.browser:
    run(sys.executable, "test_browser.py", binary)
if args.package:
    run(sys.executable, "test_package.py", binary)
if args.audit:
    run("cargo", "audit")
print("All requested checks passed.")
