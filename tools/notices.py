"""Collect the licence texts of everything built into Hikyaku.

python tools/notices.py          writes licenses/THIRD-PARTY.txt
python tools/notices.py --check  says whether it is up to date

Run it from the project root after changing a dependency. Nothing is downloaded.
Unknown versions of the parts whose texts were read by hand stop it.
"""
import hashlib
import json
from pathlib import Path
import subprocess
import sys

TARGET = "x86_64-pc-windows-msvc"
OUT = Path("licenses/THIRD-PARTY.txt")
SDK = "1.0.3800.47"
LOADER = "89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8"
SDK_NOTICES = {
    "WebView2-SDK-LICENSE": "0af8f1b807512aae39c2ac1aa4d0cae65cabecb6fd554b8439a5162a0d6eca55",
    "WebView2-SDK-NOTICE": "106423785c5b7eba0a8e61d1837f2132e9c828e20ad530f565d981c1df60dd90",
}
WEBVIEW = {
    "webview2-com": "edc2caf886175ccaebe86078c9cfe1ae2a187328",
    "webview2-com-sys": "edc2caf886175ccaebe86078c9cfe1ae2a187328",
    "webview2-com-macros": "dffa41a8a46d3f5565eefbff2de57d38d399f158",
}
WEBVIEW_TEXT = "0dcf41516e608bbcb6cdc5229feb7b86fe4a643b85e7df251133c93408fdac73"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def packages():
    """What cargo really links for this target, without build tools."""
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--offline", "--locked", "--format-version=1",
         "--filter-platform", TARGET], check=True, capture_output=True).stdout)
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    found, todo = set(), [meta["resolve"]["root"]]
    while todo:
        node = todo.pop()
        if node not in found:
            found.add(node)
            todo += [d["pkg"] for d in nodes[node]["deps"]
                     if any(k["kind"] is None for k in d["dep_kinds"])]
    return sorted((p for p in meta["packages"] if p["id"] in found and p["name"] != "hikyaku"),
                  key=lambda p: (p["name"], p["version"]))


def texts(package):
    folder, name = Path(package["manifest_path"]).parent, package["name"]
    if name in WEBVIEW:
        info = json.loads((folder / ".cargo_vcs_info.json").read_bytes())
        text = Path("vendor/webview2-rs-LICENSE")
        if info["git"]["sha1"] != WEBVIEW[name] or sha(text.read_bytes()) != WEBVIEW_TEXT:
            raise SystemExit(f"Read the licence of the new {name}")
        return [text]
    found = []
    for entry in sorted(folder.iterdir()):
        if entry.name.lower().startswith(("license", "licence", "copying", "copyright", "notice")):
            found += sorted(p for p in entry.rglob("*") if p.is_file()) if entry.is_dir() else [entry]
    if not found or not package["license"]:
        raise SystemExit(f"{name} has no licence text")
    return found


def build():
    # The same text is written once, under everything that uses it.
    shared, parts = {}, packages()

    def put(title, data):
        text = data.decode("utf-8-sig").replace("\r\n", "\n").strip()
        if not text:
            raise SystemExit(f"Empty licence: {title}")
        titles = shared.setdefault(text, [])
        if title not in titles:
            titles.append(title)

    for p in parts:
        for file in texts(p):
            put(f"{p['name']} {p['version']} ({p['license']})", file.read_bytes())
    put("HashLib4CPP (MIT)", Path("vendor/HashLib4CPP/LICENSE").read_bytes())
    binding, = [p for p in parts if p["name"] == "webview2-com-sys"]
    if sha((Path(binding["manifest_path"]).parent / "x64/WebView2LoaderStatic.lib").read_bytes()) != LOADER:
        raise SystemExit("Compare the new WebView2 loader with Microsoft's SDK first")
    for name, expected in SDK_NOTICES.items():
        data = (Path("vendor") / name).read_bytes()
        if sha(data) != expected:
            raise SystemExit(f"Read Microsoft's new {name}")
        put(f"Microsoft.Web.WebView2 {SDK} (x64 static loader)", data)
    line = "=" * 72
    head = (f"Hikyaku is built with {len(parts)} Rust packages, HashLib4CPP and Microsoft's "
            "WebView2 loader.\nThese are their licences.\n")
    return "\n".join([head] + [f"{line}\n" + "\n".join(t) + f"\n{line}\n\n{text}\n"
                               for text, t in shared.items()]).encode()


data = build()
if "--check" in sys.argv:
    if not OUT.is_file() or OUT.read_bytes() != data:
        raise SystemExit("licenses/THIRD-PARTY.txt is out of date: python tools/notices.py")
    print("Licences are up to date.")
else:
    OUT.parent.mkdir(exist_ok=True)
    OUT.write_bytes(data)
    print(OUT, len(data), "bytes")
