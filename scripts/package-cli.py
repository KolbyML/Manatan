"""Smoke-test a native release build and package it with its MIT license."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT / "crates/manatan-audio-sdk"
FIXTURES = SDK / "tests/fixtures"
CLI = ROOT / "target/release" / ("mnaudio.exe" if sys.platform == "win32" else "mnaudio")


def main():
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"], cwd=ROOT
    )
    version = next(p["version"] for p in json.loads(metadata)["packages"]
                   if p["name"] == "manatan-audio-sdk")
    target = next(line.split()[1] for line in subprocess.check_output(
        ["rustc", "-vV"], text=True).splitlines() if line.startswith("host:"))
    with tempfile.TemporaryDirectory() as tmp:
        upgraded = Path(tmp) / "upgraded.manatanaudio"
        clip = Path(tmp) / "clip.webm"
        subprocess.run([CLI, "upgrade", FIXTURES / "legacy.manatanaudio", upgraded], check=True)
        subprocess.run([CLI, "validate", upgraded], check=True)
        subprocess.run([CLI, "validate", FIXTURES / "indexed.manatanaudio"], check=True)
        subprocess.run([CLI, "extract", upgraded, "1", clip], check=True)
        if clip.read_bytes() != (FIXTURES / "b.webm").read_bytes():
            raise SystemExit("Audio changed during upgrade or extraction")

    folder = ROOT / "target/cli"
    folder.mkdir(exist_ok=True)
    name = f"mnaudio-{version}-{target}"
    files = [CLI, SDK / "LICENSE", SDK / "README.md"]
    if sys.platform == "win32":
        output = folder / f"{name}.zip"
        with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED) as archive:
            for path in files:
                archive.write(path, f"{name}/{path.name}")
    else:
        output = folder / f"{name}.tar.gz"
        with tarfile.open(output, "w:gz") as archive:
            for path in files:
                info = archive.gettarinfo(str(path), f"{name}/{path.name}")
                info.uid = info.gid = 0
                info.uname = info.gname = ""
                with path.open("rb") as stream:
                    archive.addfile(info, stream)
    digest = hashlib.sha256(output.read_bytes()).hexdigest()
    output.with_name(output.name + ".sha256").write_bytes(f"{digest}  {output.name}\n".encode("ascii"))
    print(output)


if __name__ == "__main__":
    main()
