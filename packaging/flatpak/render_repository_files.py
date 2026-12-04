#!/usr/bin/env python3
"""Render the install page and remote descriptors for the published Flatpak repo."""

from __future__ import annotations

import argparse
import base64
import re
import subprocess
import xml.etree.ElementTree as ET
from pathlib import Path


APP_ID = "io.github.kolbyml.Manatan"


def packaged_version(repo: Path) -> str:
    versions = {}
    for arch in ("x86_64", "aarch64"):
        ref = f"app/{APP_ID}/{arch}/master"
        metainfo = subprocess.check_output([
            "ostree", f"--repo={repo}", "cat", ref,
            f"/files/share/metainfo/{APP_ID}.metainfo.xml",
        ])
        release = ET.fromstring(metainfo).find("./releases/release")
        version = release.get("version", "") if release is not None else ""
        if not re.fullmatch(r"[0-9]+(?:\.[0-9]+)+", version):
            raise ValueError(f"{ref} has no valid AppStream release version")
        versions[arch] = version
    if versions["x86_64"] != versions["aarch64"]:
        raise ValueError(f"Flatpak architectures have different versions: {versions}")
    return versions["x86_64"]


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base-url", required=True)
    parser.add_argument("--public-key", required=True, type=Path)
    parser.add_argument("--repo", required=True, type=Path)
    parser.add_argument("--output-dir", required=True, type=Path)
    args = parser.parse_args()

    base_url = args.base_url.rstrip("/") + "/"
    key = base64.b64encode(args.public_key.read_bytes()).decode("ascii")
    version = packaged_version(args.repo)
    template = Path(__file__).with_name("site-index.html").read_text(encoding="utf-8")
    args.output_dir.mkdir(parents=True, exist_ok=True)

    flatpakref = f"""[Flatpak Ref]
Name={APP_ID}
Branch=master
Title=Manatan
Url={base_url}repo/
SuggestRemoteName=manatan
Homepage=https://manatan.com/
Icon={base_url}{APP_ID}.png
RuntimeRepo=https://flathub.org/repo/flathub.flatpakrepo
IsRuntime=false
GPGKey={key}
"""
    flatpakrepo = f"""[Flatpak Repo]
Title=Manatan
Url={base_url}repo/
Homepage=https://manatan.com/
Comment=Official Manatan Flatpak repository
Description=Signed stable releases of Manatan for Linux
Icon={base_url}{APP_ID}.png
GPGKey={key}
"""

    (args.output_dir / f"{APP_ID}.flatpakref").write_text(flatpakref)
    (args.output_dir / "manatan.flatpakrepo").write_text(flatpakrepo)
    (args.output_dir / "index.html").write_text(
        template.replace("@FLATPAK_VERSION@", version), encoding="utf-8"
    )


if __name__ == "__main__":
    main()
