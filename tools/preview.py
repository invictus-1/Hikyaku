"""Build a local unsigned Windows preview and exercise its portable layout.

Use Python 3.11+ from the project root. No download, publishing or cleanup.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import time
import tomllib
import zipfile

TARGET = "x86_64-pc-windows-msvc"
APP = "Hikyaku-Windows.exe"
WEBVIEW = {
    "webview2-com": "edc2caf886175ccaebe86078c9cfe1ae2a187328",
    "webview2-com-sys": "edc2caf886175ccaebe86078c9cfe1ae2a187328",
    "webview2-com-macros": "dffa41a8a46d3f5565eefbff2de57d38d399f158",
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def put_new(path, data):
    with path.open("xb") as f:
        f.write(data)


def licenses(package):
    folder = Path(package["manifest_path"]).parent
    name = package["name"]
    if name in WEBVIEW:
        info = json.loads((folder / ".cargo_vcs_info.json").read_bytes())
        license_file = Path("vendor/webview2-rs-LICENSE")
        if info["git"]["sha1"] != WEBVIEW[name] or sha(license_file.read_bytes()) != (
            "0dcf41516e608bbcb6cdc5229feb7b86fe4a643b85e7df251133c93408fdac73"
        ):
            raise ValueError(f"Review the new {name} license")
        return [license_file]
    files = []
    for entry in sorted(folder.iterdir()):
        if entry.name.lower().startswith(("license", "licence", "copying", "copyright", "notice")):
            files.extend(sorted(p for p in entry.rglob("*") if p.is_file())
                         if entry.is_dir() else [entry])
    if not files or not package["license"]:
        raise ValueError(f"Review missing license for {name}")
    return files


def notices(packages):
    lock = tomllib.loads(Path("Cargo.lock").read_text(encoding="utf8"))
    checksums = {(p["name"], p["version"], p["source"]): p["checksum"]
                 for p in lock["package"] if "checksum" in p}
    index, texts = [], []
    for p in sorted(packages, key=lambda p: (p["name"], p["version"])):
        name, version = p["name"], p["version"]
        if name == "hikyaku" and p["source"] is None:
            continue
        index.append(dict(name=name, version=version, license=p["license"],
                          registry_sha256=checksums[name, version, p["source"]]))
        texts.append(f"=== {name} {version} ({p['license']}) ===")
        for file in licenses(p):
            content = file.read_text(encoding="utf-8-sig")
            if not content.strip():
                raise ValueError(f"Empty license for {name}")
            texts.extend([file.name, content])
    index.append(dict(name="HashLib4CPP", license="MIT",
                      revision="6ee79df6683b2e9b710cb4fb397389a597e75a9d"))
    texts.extend(["=== HashLib4CPP (MIT) ===",
                  Path("vendor/HashLib4CPP/LICENSE").read_text(encoding="utf8")])
    print(len(index)-1, "Cargo dependencies plus HashLib4CPP")
    return {"DEPENDENCIES.json": (json.dumps(index, indent=2) + "\n").encode(),
            "THIRD-PARTY.txt": ("\n\n".join(texts) + "\n").encode()}


def smoke(folder):
    subprocess.run([str((folder / APP).resolve(strict=True)), "--self-check"],
                   cwd=folder, timeout=20, check=True)


def test_archive(archive, entries, previous):
    # Compare the archive to the build inputs in memory before running any code.
    root = Path("local") / f"package-test-{time.time_ns()}"
    root.mkdir(parents=True)
    current = root / "preview"
    current.mkdir()
    with zipfile.ZipFile(archive) as z:
        if z.namelist() != list(entries) or z.testzip() is not None:
            raise ValueError("Unexpected archive contents")
        for key, expected in entries.items():
            data = z.read(key)
            if data != expected or not re.fullmatch(r"[A-Za-z0-9_.-]+", key):
                raise ValueError(f"Package mismatch for {key}")
            put_new(current / key, data)
    for line in (current / "SHA256SUMS.txt").read_text(encoding="ascii").splitlines():
        digest, key = line.split("  ")
        if sha((current / key).read_bytes()) != digest:
            raise ValueError(f"Extraction mismatch for {key}")
    smoke(current)
    if previous:
        old = root / "previous"
        old.mkdir()
        old_bytes = previous.read_bytes()
        put_new(old / APP, old_bytes)
        upgrade = root / "upgrade"
        upgrade.mkdir()
        for key, data in entries.items():
            put_new(upgrade / key, data)
        smoke(upgrade)
        if previous.read_bytes() != old_bytes or (old / APP).read_bytes() != old_bytes:
            raise ValueError("Previous executable changed")
        print("Prior version retained byte for byte. No prior code executed.")
    print("Portable checks passed in", root)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--previous", type=Path, help="Prior executable for side-by-side checks")
    parser.add_argument("--check-notices", action="store_true", help="Inspect licenses only")
    args = parser.parse_args()
    meta = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
        "--filter-platform", TARGET]))
    entries = notices(meta["packages"])
    if args.check_notices:
        return
    if subprocess.check_output(["git", "status", "--porcelain"]).strip():
        parser.error("Commit reviewed changes before packaging")
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"]).decode().strip()
    version = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf8"))["package"]["version"]
    dist = Path("dist")
    dist.mkdir(exist_ok=True)
    archive = dist / f"Hikyaku-{version}-preview-{revision[:12]}-windows-x64.zip"
    sidecar = archive.with_suffix(".zip.sha256")
    if archive.exists() or sidecar.exists():
        parser.error("Package already exists. Keep prior artifacts intact.")
    subprocess.run(["cargo", "build", "--offline", "--locked", "--release", "--bin",
                    "Hikyaku-Windows", "--target", TARGET], check=True)
    exe = Path(meta["target_directory"]) / TARGET / "release" / APP
    entries[APP] = exe.read_bytes()
    entries["PREVIEW.md"] = Path("docs/preview.md").read_bytes()
    entries["safety.md"] = Path("docs/safety.md").read_bytes()
    entries["REVISION.txt"] = f"{revision}\n".encode()
    entries["SHA256SUMS.txt"] = "".join(f"{sha(data)}  {key}\n"
                                      for key, data in entries.items()).encode()
    with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as z:
        for name, data in entries.items():
            z.writestr(name, data)
    test_archive(archive, entries, args.previous)
    checksum = f"{sha(archive.read_bytes())}  {archive.name}\n"
    put_new(sidecar, checksum.encode())
    print(checksum)


if __name__ == "__main__":
    main()
