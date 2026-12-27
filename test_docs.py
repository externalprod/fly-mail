"""Validate the public entry points from a checkout or an unpacked npm package."""
import json
from pathlib import Path
import re
import tomllib

root = Path(__file__).resolve().parent
repo = "https://github.com/externalprod/fly-mail"
cargo = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["package"]
npm = json.loads((root / "package.json").read_text(encoding="utf-8"))
version = cargo["version"]
errors = []
if cargo["repository"] != repo or npm["repository"]["url"] != f"git+{repo}.git":
    errors.append("Cargo and npm must point to the upstream repository")
if npm["version"] != version:
    errors.append("Cargo and npm versions differ")

for doc in root.glob("*.md"):
    text = doc.read_text(encoding="utf-8")
    if doc.name in ("README.md", "README.ru.md"):
        if f"git clone {repo}.git" not in text or f"**{version}**" not in text:
            errors.append(f"{doc.name}: check the clone command and source version")
    for asset in re.findall(r'<(?:img|source)\b[^>]*\bsrc(?:set)?="([^"]+)"', text):
        if not (root / asset).is_file():
            errors.append(f"{doc.name}: missing image {asset}")
    for link in re.findall(r"\]\(([^)]+)\)", text):
        path, _, anchor = link.partition("#")
        if "://" in path or path.startswith("mailto:"):
            continue
        target = doc.parent / path if path else doc
        if not target.is_file():
            errors.append(f"{doc.name}: missing {link}")
        elif anchor and target.suffix == ".md":
            headings = re.findall(r"^#+ (.+)$", target.read_text(encoding="utf-8"), re.M)
            slugs = {re.sub(r"[^\w -]", "", h.lower()).strip().replace(" ", "-") for h in headings}
            if anchor not in slugs:
                errors.append(f"{doc.name}: unknown section {link}")

if errors:
    raise SystemExit("\n".join(errors))
print(f"Documentation links and package metadata passed for FlyMail {version}")
