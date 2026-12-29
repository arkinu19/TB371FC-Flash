"""Build kernel recovery releases from a signed family index and approved AVB chains."""
import argparse
import io
import json
import re
import zipfile
from pathlib import Path

from build import LABELS, LAYOUT, check, positive_uint, put, sha, sha_text, verified_rows, xml

WORDS = {"ko": "커널 패치", "en": "Kernel patch", "ja": "カーネルパッチ",
         "zh-CN": "内核补丁", "zh-TW": "核心修補程式", "vi": "Bản vá nhân", "ru": "Патч ядра"}


def select(rows, spec):
    family, build = spec["variant"], spec["build"]
    check(family in LABELS and type(build) is int and 0 < build <= 999999, "Invalid kernel")
    chains = spec["chains"]
    check(isinstance(chains, dict) and 1 <= len(chains) <= 32, "Missing recovery chains")
    targets = {}
    for base, digest in chains.items():
        check(re.fullmatch(r"r[1-9][0-9]{0,7}", base) and sha_text(digest), "Invalid chain")
        matches = [r for r in rows if r[:3] == [base, family, str(build)]]
        target, = [r for r in matches if r[7] != "-"]
        alias, = [r for r in matches if r[4] == digest]
        check(target[9] in ("normal", "recommended") and positive_uint(target[10], 32)
              and all(sha_text(target[i]) for i in (5, 6, 7, 12)), "Invalid recovery policy")
        check(alias[7:9] == ["-", "0"] and alias[3] == target[3] and alias[5:7] == target[5:7]
              and alias[9:] == target[9:], "Chain does not describe these signed images")
        targets[base] = target
    binding, = {(t[7], int(t[8]), int(t[10])) for t in targets.values()}
    return targets, binding


def package(source, out, rows, spec, rom, version):
    family, build = spec["variant"], spec["build"]
    targets, (digest, size, minimum) = select(rows, spec)
    payload = (source / f"TB371FC-{family}.kota").read_bytes()
    check(len(payload) == size and sha(payload) == digest, "Unexpected KOTA archive")
    label = LABELS[family]
    suffix = f"-{digest[:12]}"
    stem = f"TB371FC_OneUI9-{rom}-V{version}-{label}_{build}{suffix}_EDL"
    root = f"tb371fc-kernel-{family}-{build}{suffix}"
    part = out / f"{stem}.zip.001"
    prefix = root + "/image/"
    images, programs = {}, {}
    with zipfile.ZipFile(io.BytesIO(payload)) as z:
        check(len(z.namelist()) == len(set(z.namelist())), "Duplicate KOTA entries")
        for base, row in targets.items():
            names = []
            for checksum, (name, _, count) in zip(row[5:7], LAYOUT, strict=True):
                entry = f"assets/{checksum}.img"
                check(z.getinfo(entry).file_size == count * 4096, "Image size mismatch")
                if checksum not in images:
                    data = z.read(entry)
                    check(sha(data) == checksum, "Image hash mismatch")
                    images[checksum] = (f"{name}_{base}.img", data)
                names.append(images[checksum][0])
            programs[base] = xml(names)
    with zipfile.ZipFile(part, "x") as edl:
        for name, data in images.values():
            put(edl, prefix + name, data)
        for base, data in programs.items():
            put(edl, prefix + f"rawprogram_kernel_{base}.xml", data)
    titles = {lang: f"V{version} {word} · OneUI9-{label} #{build} ({rom})"
              for lang, word in WORDS.items()}
    check(max(map(len, titles.values())) <= 80 and part.stat().st_size < 1 << 30, "Release limits")
    return {"file": f"{stem}.zip", "size": part.stat().st_size, "root": root,
            "parts": [sha(part.read_bytes())], "kind": "kernel_edl", "model": "TB371FC",
            "title": titles["en"], "titles": titles, "variant": family, "build": build,
            "kota_sha256": digest, "display_version": version,
            "edl_recovery": {"min_rom": minimum, "rom": rom, "chains": spec["chains"]}}


def build(source, index, plan, out):
    kmi = index.read_bytes()
    rows = [line.split("|") for line in verified_rows(kmi, 131072)]
    check(rows and all(len(row) == 13 for row in rows), "Expected a signed family index")
    check(len(rows) == len({r[4] for r in rows}), "Duplicate KMI digest")
    version, rom = plan["display_version"], plan["rom"]
    check(type(version) is int and 1 <= version <= 9999, "Invalid display version")
    check(len(rom) <= 20 and re.fullmatch(r"R[0-9]+(?:\.[0-9]+)*", rom), "Invalid ROM")
    check(1 <= len(plan["targets"]) <= 16, "Invalid target count")
    out.mkdir(parents=True, exist_ok=False)
    packages = [package(source, out, rows, spec, rom, version) for spec in plan["targets"]]
    manifest = {"schema": 1, "device": "TB371FC", "packages": packages, "kernel_index": kmi.decode("ascii")}
    data = (json.dumps(manifest, indent=2, ensure_ascii=False) + "\n").encode()
    check(len(data) <= 131072, "Release manifest too large")
    (out / "tb371fc-flash-v1.json").write_bytes(data)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    for arg in ("source", "index", "plan", "out"):
        cli.add_argument(arg, type=Path)
    args = cli.parse_args()
    build(args.source, args.index, json.loads(args.plan.read_bytes()), args.out)
