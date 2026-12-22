"""Prepare a KOTA and unsigned index.txt from an AVB-verified image pair."""

import argparse
import hashlib
import json
import re
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo


# Stock AVB digests for the installation profiles in kernel-ota-qa/stock/prepare.py.
SOURCES = {
    "r5": "fd6351b30b7aec2df015df43b3119bb2d490dbee192bdb11c0e6c1c5dbc907b4",
    "r43": "1a3a89371b8e5fd8222acbcc5d44cd78270b4f386de36e8c2249d141aff438bd",
    "r7": "d20ee366d3dbddf6153fe0b2bb252be38f6f9893e7170da4327cd727f15a0bcd",
    "r93": "7cf8df0beeee35a750a39a6544603c8c9ea5c55a81ef401b5c78d4fb47fe17d6",
}
IMAGE_SIZES = {"boot.img": 100663296, "vbmeta.img": 65536}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def normalize_receipt(receipt, family, build=None):
    if not isinstance(receipt, dict):
        raise ValueError("Invalid receipt")
    if "source" in receipt or "target" in receipt:
        return receipt
    # Only a standalone, verified parent / child build declares a reusable base.
    # Integrated system/vendor builds cannot be packaged as a kernel alone.
    profile = receipt.get("profile")
    match = re.fullmatch(r"([a-z0-9_-]+) parent / R[0-9]+(?:\.[0-9]+)* v[0-9]+ child",profile or "") if isinstance(profile,str) else None
    if not match or match[1] not in SOURCES or any(k in receipt for k in ("vendor","vendor_base","system")):
        raise ValueError("Standalone installation base missing or combined firmware")
    if not family or family != receipt.get("kind") or (build is not None and receipt.get("build") != build):
        raise ValueError("Kernel family or build mismatch")
    for key in ("baseline","child","digest","boot.img","vbmeta.img"):
        value=receipt.get(key)
        if not isinstance(value,str) or not re.fullmatch(r"[0-9a-f]{64}",value):
            raise ValueError(f"Invalid receipt field {key}")
    return dict(receipt,source=SOURCES[match[1]],target=receipt["digest"])


def prepare(source, out, base, family, build, version, revision):
    receipt = normalize_receipt(json.loads((source / "receipt.json").read_bytes()),family,build)
    if receipt.get("source") != SOURCES[base]:
        raise ValueError(f"Receipt source AVB digest does not match {base}")
    target = receipt.get("target")
    if not isinstance(target, str) or not re.fullmatch(r"[0-9a-f]{64}", target):
        raise ValueError("Invalid target AVB digest in receipt")
    if not re.fullmatch(rf"#{build} SMP PREEMPT [ -~]+", version) or "|" in version:
        raise ValueError("--version must be the full ASCII kernel version for --build")

    name = f"TB371FC-{family}.kota"
    with TemporaryDirectory(prefix="prepare-kota-", dir=out.parent) as temp:
        staging = Path(temp)
        package = staging / name
        hashes = {}
        assets = {}
        for filename, expected_size in IMAGE_SIZES.items():
            image = source / filename
            if image.stat().st_size != expected_size:
                raise ValueError(f"Wrong image size: {filename}")
            data = image.read_bytes()
            image_hash = digest(data)
            if len(data) != expected_size or image_hash != receipt.get(filename):
                raise ValueError(f"Image does not match receipt: {filename}")
            hashes[filename] = image_hash
            assets[image_hash] = data
        with ZipFile(package, "x") as archive:
            for image_hash, data in sorted(assets.items()):
                archive.writestr(ZipInfo(f"assets/{image_hash}.img"), data,
                                 compress_type=ZIP_DEFLATED, compresslevel=3)

        data = package.read_bytes()
        row = (base, family, build, version, target, hashes["boot.img"],
               hashes["vbmeta.img"], digest(data), len(data))
        body = f"KOTA3|TB371FC|spinel|{revision}\n" + "|".join(map(str, row)) + "\n"
        if len(body) >= 59480:
            raise ValueError("Unsigned index exceeds the signing format limit")
        (staging / "index.txt").write_bytes(body.encode("ascii"))
        out.mkdir(exist_ok=False)
        package.rename(out / name)
        (staging / "index.txt").rename(out / "index.txt")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="Folder with receipt.json, boot.img and vbmeta.img")
    parser.add_argument("out", type=Path, help="New output folder with an existing parent")
    parser.add_argument("--base", required=True, choices=SOURCES)
    parser.add_argument("--family", required=True, choices=("stock", "ksu", "nonroot", "ksunext"))
    parser.add_argument("--build", required=True, type=int)
    parser.add_argument("--version", required=True, help="Full kernel version beginning with #BUILD SMP PREEMPT")
    parser.add_argument("--revision", type=int, default=3, help="Index revision (default: 3)")
    args = parser.parse_args()
    if not 0 < args.build < 1 << 32:
        parser.error("--build must be a positive 32-bit integer")
    if not 2 <= args.revision < 1000000000:
        parser.error("--revision must be between 2 and 999999999")
    try:
        prepare(args.source, args.out, args.base, args.family, args.build, args.version, args.revision)
    except (OSError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
