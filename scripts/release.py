"""Збирає файли релізу в target/dist: інсталятор, портативний архів і їхні суми SHA-256.

Запуск із кореня: uv run --no-project --python 3.12 scripts/release.py
Нічого не публікує. Обидва файли містять ту саму програму й тексти ліцензій бібліотек.
Інсталятор підписує ключем із keys/, який створює scripts/key.ps1: без підпису програма його не поставить.
"""

import hashlib
import json
import os
import shutil
import subprocess
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "target/dist"
TARGET = "x86_64-pc-windows-msvc"
WINDOW = ["react", "react-dom", "scheduler", "@tauri-apps/api"]
LICENCE = ("licen", "copying", "notice", "unlicense", "copyright")
# Папка data робить програму портативною: crates/hub-core/src/settings.rs.
NOTE = """Папка "data" робить Device Hub портативною: налаштування лежать тут.
Не видаляй її. Щоб оновити програму, заміни решту файлів, а цю папку лиши.

The "data" folder makes Device Hub portable: the settings are kept here.
Do not delete it. To update, replace the other files and keep this folder.
"""


def run(*command: str) -> str:
    # npm у Windows - це npm.cmd.
    program = shutil.which(command[0]) or command[0]
    done = subprocess.run(
        [program, *command[1:]], cwd=ROOT, check=True, stdout=subprocess.PIPE
    )
    return done.stdout.decode("utf-8", "replace")


def sign(setup: Path, version: str) -> None:
    """Кладе поруч підпис `.sig`. Пароль розшифровує Windows, на екран він не потрапляє."""
    key = ROOT / "keys/device-hub.key"
    stored = (
        "$s = Get-Content keys/password.txt | ConvertTo-SecureString;"
        "[Net.NetworkCredential]::new('', $s).Password"
    )
    password = run("powershell", "-NoProfile", "-Command", stored).strip()
    assert password, "no password: run scripts/key.ps1"
    tauri = ROOT / "node_modules/@tauri-apps/cli/tauri.js"
    command = ["node", tauri, "signer", "sign", "-f", key, "--app-version", version]
    subprocess.run(
        [*command, setup],
        cwd=ROOT,
        check=True,
        stdout=subprocess.DEVNULL,
        env={**os.environ, "TAURI_SIGNING_PRIVATE_KEY_PASSWORD": password},
    )
    # Тим самим кодом, яким звірятиме програма.
    check = ["cargo", "test", "-p", "device-hub", "the_release_is_signed"]
    run(*check, "--", "--ignored", "--exact", "update::tests::the_release_is_signed")


def texts(folder: Path) -> list[str]:
    files = [
        f
        for f in sorted(folder.iterdir())
        if f.is_file() and f.name.lower().startswith(LICENCE)
    ]
    return [f.read_text("utf-8", "replace").strip() for f in files]


def libraries(meta: dict) -> list[tuple[str, str, list[str]]]:
    """Усе, що потрапляє в програму, без залежностей для збірки й тестів."""
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    queue = [i for i, p in packages.items() if p["name"] == "device-hub"]
    seen = set()
    while queue:
        node = queue.pop()
        if node in seen:
            continue
        seen.add(node)
        for dep in nodes[node]["deps"]:
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                queue.append(dep["pkg"])
    found = []
    for package in (packages[i] for i in seen):
        # Свої крейти й запозичений код описано в THIRD_PARTY.md.
        if package["source"]:
            title = f"{package['name']} {package['version']}"
            folder = Path(package["manifest_path"]).parent
            authors = ", ".join(package["authors"])
            about = f"{package['license']}. {package['repository'] or ''} {authors}"
            found.append((title, about.strip(), texts(folder)))
    for name in WINDOW:
        folder = ROOT / "node_modules" / name
        package = json.loads((folder / "package.json").read_text("utf-8"))
        title = f"{name} {package['version']}"
        found.append((title, package["license"], texts(folder)))
    return sorted(found)


def notices(meta: dict) -> str:
    """Однакові тексти ліцензій пишемо раз."""
    parts = [(ROOT / "THIRD_PARTY.md").read_text("utf-8")]
    for folder in ("QuickBuds", "AulaToolkit", "freenapse", "open-rzr"):
        parts += borrowed(ROOT / "vendor" / folder)
    parts += borrowed(ROOT / "vendor/Aula_S75_Pro")
    parts += borrowed(ROOT / "vendor/aula-s75-pro-web-driver")
    parts += borrowed(ROOT / "app/fonts")
    used: dict[str, list[str]] = {}
    for title, about, licences in libraries(meta):
        # Деякі автори тексту не додали: тоді лишається назва ліцензії та посилання.
        text = "\n\n".join(licences) or "(no licence file in the package)"
        used.setdefault(text, []).append(f"{title}: {about}")
    for text, titles in used.items():
        parts.append("\n".join(titles) + "\n\n" + text)
    return ("\n\n" + "=" * 78 + "\n\n").join(parts) + "\n"


def borrowed(folder: Path) -> list[str]:
    found = texts(folder)
    assert found, f"no licence in {folder}"
    # Повний текст GPL-3.0 уже лежить поруч, у LICENSE.txt.
    ours = (ROOT / "LICENSE").read_text("utf-8").strip()
    return [
        f"{folder.name}\n\n{'GPL-3.0, see LICENSE.txt' if text == ours else text}"
        for text in found
    ]


def main() -> None:
    meta = json.loads(
        run("cargo", "metadata", "--format-version", "1", "--filter-platform", TARGET)
    )
    version = next(p for p in meta["packages"] if p["name"] == "device-hub")["version"]
    shutil.rmtree(DIST, ignore_errors=True)
    DIST.mkdir(parents=True)
    licence, third = DIST / "LICENSE.txt", DIST / "THIRD_PARTY.txt"
    shutil.copy(ROOT / "LICENSE", licence)
    third.write_text(notices(meta), "utf-8")

    run("npm", "run", "tauri", "build", "--", "--config", "app/tauri.release.json")
    bundle = ROOT / f"target/release/bundle/nsis/Device Hub_{version}_x64-setup.exe"
    setup = DIST / f"DeviceHub-{version}-setup.exe"
    shutil.copy(bundle, setup)

    portable = DIST / f"DeviceHub-{version}-portable.zip"
    with zipfile.ZipFile(portable, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for file in (ROOT / "target/release/device-hub.exe", licence, third):
            z.write(file, f"Device Hub/{file.name}")
        z.writestr("Device Hub/data/README.txt", NOTE.encode("utf-8-sig"))

    sums = [
        f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.name}"
        for f in (setup, portable)
    ]
    (DIST / "SHA256SUMS.txt").write_text("\n".join(sums) + "\n", "utf-8", newline="\n")
    if (ROOT / "app/update.pub").read_text("utf-8").strip():
        sign(setup, version)
    else:
        print("NOT SIGNED: app/update.pub is empty, run scripts/key.ps1")
    for file in sorted(DIST.iterdir()):
        print(f"{file.stat().st_size:>10}  {file.name}")


if __name__ == "__main__":
    main()
