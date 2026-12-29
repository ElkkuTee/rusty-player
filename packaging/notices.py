"""Writes the licences of Rusty Player and its Rust packages. Usage: notices.py <target triple> <output file>"""
import json
import subprocess
import sys
from pathlib import Path

target, output = sys.argv[1:]
command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
root = Path(__file__).parent.parent
packages = json.loads(subprocess.run(command, cwd=root / "app", check=True, capture_output=True).stdout)["packages"]
texts = {}
for package in sorted(packages, key=lambda p: (p["name"], p["version"])):
    if package["source"] is None:
        continue
    title = f"{package['name']} {package['version']} ({package['license'] or 'see the text below'})"
    folder = Path(package["manifest_path"]).parent
    files = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE"))]
    found = {"\n".join(line.rstrip() for line in f.read_text("utf-8", "replace").strip().splitlines()) for f in files}
    for text in found or {f"No licence file in the package. Source: {package['repository']}"}:
        texts.setdefault(text, []).append(title)
if "android" in target:
    fonts = (root / "app/assets/fonts/OFL.txt").read_text("utf-8").strip()
    texts[fonts] = ["Roboto (OFL-1.1), changed to single weights"]
    texts[fonts.replace(fonts.splitlines()[0], "Copyright 2021 Google Inc. All Rights Reserved.", 1)] = ["Noto Color Emoji (OFL-1.1)"]
    apache = next(text for text in texts if "Version 2.0, January 2004" in text and "MIT" not in text)
    texts[apache].append("AndroidX core and core-splashscreen (Apache-2.0)")
rule = "\n\n" + "=" * 80 + "\n\n"
own = "Rusty Player is based on Rustify (https://github.com/fozenistaken/rustify).\n\n" + (root / "LICENSE").read_text("utf-8").strip()
body = rule.join("\n".join(titles) + "\n\n" + text for text, titles in texts.items())
Path(output).parent.mkdir(parents=True, exist_ok=True)
Path(output).write_text(own + rule + "Rusty Player contains these packages." + rule + body + "\n", "utf-8")
print(f"{sum(p['source'] is not None for p in packages)} packages, {len(texts)} licence texts")
