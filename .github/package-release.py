"""Package the tested FlyMail executable on each native runner."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import zipfile

package = json.loads(Path("package.json").read_text(encoding="utf-8"))
release = package["version"]
commit = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
source = f"https://github.com/externalprod/fly-mail/tree/{commit}"
windows = sys.platform == "win32"
platform = "windows" if windows else "linux"
output = Path("dist")
output.mkdir(exist_ok=True)
name = f"fly-mail-{release}-{platform}-x86_64"
folder = Path("bundle") / name
folder.mkdir(parents=True)
exe = "postbox.exe" if windows else "postbox"
shutil.copy2(Path("target/release") / exe, folder)
version = subprocess.check_output([folder.resolve() / exe, "--version"], text=True)
assert version.strip() == f"FlyMail {release}"

files = ["LICENSE", "postbox.conf.example", "LIMITS.md", "SECURITY.md", "rss-1.2.1.svg", "rss-1.2.1.ru.svg",
            "rss-1.2.1.mobile.svg", "rss-1.2.1.ru.mobile.svg", "API.md",
         "README.md", "README.ru.md", "TESTS.md", "TESTS.ru.md"]
files += (["Windows.md", "Windows.ru.md"] if windows else
          ["Ubuntu.md", "Ubuntu.ru.md", "install.sh", "fly-mail-login", "postbox.service"])
for item in files:
    shutil.copy2(item, folder)
if not windows:
    for item in [exe, "install.sh", "fly-mail-login"]:
        (folder / item).chmod(0o755)

host = next(line.split(": ", 1)[1] for line in
            subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
            if line.startswith("host: "))
assert host.startswith("x86_64-")
metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", host]))
notices = [f"FlyMail {release}", source, ""]
for pkg in metadata["packages"]:
    if not pkg["source"]:
        continue
    crate = pkg["name"] + "-" + pkg["version"]
    notices.append(f"{crate}  {pkg['license']}  https://crates.io/crates/{pkg['name']}/{pkg['version']}")
    root = Path(pkg["manifest_path"]).parent
    for path in root.iterdir():
        if path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE")) and path.is_file():
            dest = folder / "licenses" / crate
            dest.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, dest / path.name)
(folder / "THIRD-PARTY.txt").write_text("\n".join(notices) + "\n", encoding="utf-8")
guide = "Windows.ru.md" if windows else "Ubuntu.ru.md"
prefix = ".\\postbox.exe" if windows else "./postbox"
(folder / "START-HERE.txt").write_text(
    f"FlyMail {release} | x86-64\n\n"
    f"Сервер уже собран. Пропустите сборку и копирование программы в {guide}.\n"
    "Для ручного запуска скопируйте postbox.conf.example в postbox.conf, задайте ADDRESS и PASSWORD.\n"
    f"Сгенерировать пароль можно командой {prefix} password.\n"
    "Положите fullchain.pem и key.pem в этот же закрытый каталог.\n"
    f"Проверьте настройки командой {prefix} check. Запустите {prefix} из этого каталога.\n"
    "Для обновления сначала остановите службу и сделайте резервную копию почты и настроек.\n\n"
    "The server is prebuilt. Skip compilation and copying the executable in the installation guide.\n"
    "Keep the mailbox, credentials and TLS private key in a private directory.\n"
    f"Source: {source}\n", encoding="utf-8-sig")

if windows:
    with zipfile.ZipFile(output / (name + ".zip"), "w", zipfile.ZIP_DEFLATED) as archive:
        for path in sorted(folder.rglob("*")):
            if path.is_file():
                archive.write(path, path.relative_to(folder.parent))
else:
    with tarfile.open(output / (name + ".tar.gz"), "w:gz") as archive:
        archive.add(folder, arcname=name)
