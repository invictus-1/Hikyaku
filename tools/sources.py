"""Stage local source material for the current Windows preview. No builds or publishing."""
import io
import json
from pathlib import Path
import subprocess
import tomllib
import zipfile

from preview import TARGET, notices, put_new, sha


def source_entries(commit, packages):
    # Only committed project files. No .git, developer settings, reports or user profiles.
    raw = subprocess.check_output(["git", "archive", "--format=zip", commit])
    with zipfile.ZipFile(io.BytesIO(raw)) as tree:
        for member in tree.infolist():
            if not member.is_dir():
                yield "Hikyaku/" + member.filename, tree.read(member)
    # Carry the original registry archives. The lockfile supplies the trusted
    # digests. Never copy a developer's unpacked dependency folder or Cargo home.
    lock = tomllib.loads(Path("Cargo.lock").read_text(encoding="utf8"))
    pins = {(p["name"], p["version"], p["source"]): p["checksum"]
            for p in lock["package"] if "checksum" in p}
    for p in sorted(packages, key=lambda item: (item["name"], item["version"])):
        if p["name"] == "hikyaku" and p["source"] is None:
            continue
        if p["source"] != "registry+https://github.com/rust-lang/crates.io-index":
            raise ValueError(f"Review source for {p['name']}")
        name = f"{p['name']}-{p['version']}.crate"
        index = Path(p["manifest_path"]).parent.parent
        if index.parent.name != "src":
            raise ValueError(f"Expected Cargo registry layout for {name}")
        archive = index.parent.parent / "cache" / index.name / name
        data = archive.read_bytes()
        if sha(data) != pins[p["name"], p["version"], p["source"]]:
            raise ValueError(f"Registry archive differs from Cargo.lock for {name}")
        yield "crates/" + name, data


def main():
    if subprocess.check_output(["git", "status", "--porcelain"]).strip():
        raise ValueError("Stage source only from a clean commit")
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    version = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf8"))["package"]["version"]
    base = Path("dist") / f"Hikyaku-{version}-preview-{commit[:12]}"
    preview = Path(str(base) + "-windows-x64.zip")
    target = Path(str(base) + "-source.zip")
    sidecar = Path(str(target) + ".sha256")
    if target.exists() or sidecar.exists():
        raise ValueError("Keep prior source packages intact")
    digest = sha(preview.read_bytes())
    if Path(str(preview) + ".sha256").read_text(encoding="ascii").strip() != f"{digest}  {preview.name}":
        raise ValueError("Preview archive digest mismatch")
    packages = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
        "--filter-platform", TARGET]))["packages"]
    with zipfile.ZipFile(preview) as built:
        if built.read("REVISION.txt").decode().strip() != commit:
            raise ValueError("Preview revision mismatch")
        for key, data in notices(packages).items():
            if built.read(key) != data:
                raise ValueError(f"Dependency inventory changed in {key}")
    # Assemble in memory, so a missing crate cannot leave a partial final archive.
    buffer = io.BytesIO()
    hashes = []
    with zipfile.ZipFile(buffer, "w") as out:
        for name, data in source_entries(commit, packages):
            method = zipfile.ZIP_STORED if name.endswith(".crate") else zipfile.ZIP_DEFLATED
            out.writestr(name, data, compress_type=method)
            hashes.append(f"{sha(data)}  {name}\n")
        out.writestr("SHA256SUMS.txt", "".join(hashes))
        out.writestr("BUILD.txt", f"Hikyaku {commit}\nPreview SHA-256 {digest}\n"
                     "Read Hikyaku/docs/distribution.md for build steps and limitations.\n")
    data = buffer.getvalue()
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        if archive.testzip() is not None or len(set(archive.namelist())) != len(hashes) + 2:
            raise ValueError("Invalid source archive")
    put_new(target, data)
    put_new(sidecar, f"{sha(data)}  {target.name}\n".encode())
    print("Local source materials staged for review", target)


if __name__ == "__main__":
    main()
