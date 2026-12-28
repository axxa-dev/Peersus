#!/usr/bin/env python3
"""Draw the pictures of the application the website (site/shots/*.webp) and the Android listing show, with the application itself.

Runs demo_shots on Xen's CPU renderer using made-up data, then encodes each PNG as WebP with cwebp; the listing
takes the PNGs. The fixture has no owner and no real files. Run from the repository root with the desktop build's environment.
"""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "site" / "shots"
LISTING = ROOT / "fastlane/metadata/android/en-US/images/phoneScreenshots"
QUALITY = "82"


def main():
    if shutil.which("cwebp") is None:
        sys.exit("cwebp is needed to encode the pictures (libwebp)")
    with tempfile.TemporaryDirectory() as folder:
        subprocess.run(
            ["cargo", "run", "--locked", "-p", "peersus-ui", "--features", "demo", "--example", "demo_shots", "--", "--site", folder],
            cwd=ROOT, check=True,
        )
        pictures = sorted(Path(folder).glob("*.png"))
        if not pictures:
            sys.exit("demo_shots wrote no pictures")
        OUT.mkdir(exist_ok=True)
        for picture in pictures:
            if picture.stem.startswith("listing-"):
                target = LISTING / picture.name.removeprefix("listing-")
                shutil.copyfile(picture, target)
            else:
                target = OUT / f"{picture.stem}.webp"
                subprocess.run(["cwebp", "-quiet", "-q", QUALITY, "-m", "6", str(picture), "-o", str(target)], check=True)
            print(f"{target.relative_to(ROOT)}: {target.stat().st_size} bytes")


if __name__ == "__main__":
    main()
