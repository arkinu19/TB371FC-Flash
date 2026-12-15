"""Build the four TB371FC EDL patches from the published Kernel OTA 2 files.

Requires Python 3.10+ and cryptography. No network, devices or private keys.
"""
import argparse
import base64
import hashlib
import json
import struct
from pathlib import Path
import xml.etree.ElementTree as ET
import zipfile

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import padding

HERE = Path(__file__).resolve().parent
KMI_SHA = "a4b16b6c6e980f44cdf25465cbfb7d7cf0ed4bd2e36251727a5811dd0a35bf9e"
FAMILIES = {"stock": ("Original", 1), "nonroot": ("Optimized", 18),
            "ksu": ("KSU-Original", 13), "ksunext": ("KSU-Optimized", 17)}
PROFILES = ["r5", "r43", "r7", "r93"]
# UFS LUN 4, 4096-byte sectors. Same two ranges as the validated TB371FC EDL XML.
LAYOUT = [("boot_a", 130566, 24576), ("vbmeta_a", 155450, 16)]


def check(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def targets(source):
    kmi = (source / "kernel_manifest.kmi").read_bytes()
    check(sha(kmi) == KMI_SHA and kmi == (HERE / "kernel_manifest.kmi").read_bytes(),
          "Expected the exact Kernel OTA 2 manifest")
    text, sig, tail = kmi.rsplit(b"\n", 2)
    check(not tail, "Missing final newline")
    key = serialization.load_der_public_key(base64.b64decode((HERE / "kernel-public.txt").read_bytes()))
    pub = key.public_numbers()
    e = pub.e.to_bytes((pub.e.bit_length() + 7) // 8, "big")
    n = pub.n.to_bytes((key.key_size + 7) // 8, "big")
    blob = struct.pack("<6I", 0x31415352, key.key_size, len(e), len(n), 0, 0) + e + n
    check(blob == (HERE / "kernel-public.blob").read_bytes(), "The Windows verification key differs")
    key.verify(base64.b64decode(sig, validate=True), text + b"\n", padding.PKCS1v15(), hashes.SHA256())
    head, *rows = text.decode("ascii").splitlines()
    check(head == "KOTA3|TB371FC|spinel|2", "Wrong device or revision")
    result = {}
    for row in rows:
        base, family, build, _, _, boot, vbmeta, checksum, size = row.split("|")
        if checksum == "-":
            continue
        check(base in PROFILES and int(build) == FAMILIES[family][1], row)
        check((base, family) not in result, "Duplicate target")
        result[base, family] = ((boot, vbmeta), checksum, int(size))
    check(len(result) == len(PROFILES) * len(FAMILIES), "Incomplete matrix")
    return result


def xml(names):
    doc = ET.Element("data")
    for filename, (label, start, sectors) in zip(names, LAYOUT, strict=True):
        ET.SubElement(doc, "program", SECTOR_SIZE_IN_BYTES="4096", file_sector_offset="0",
                      filename=filename, label=label, num_partition_sectors=str(sectors),
                      partofsingleimage="false", physical_partition_number="4",
                      readbackverify="false", size_in_KB=f"{sectors * 4}.0", sparse="false",
                      start_byte_hex=hex(start * 4096), start_sector=str(start))
    ET.indent(doc)
    return ET.tostring(doc, encoding="utf-8", xml_declaration=True) + b"\n"


def put(package, path, data):
    info = zipfile.ZipInfo(path)
    info.create_system = 3
    info.external_attr = 0o100644 << 16
    package.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=3)


def build(source, out):
    index = targets(source)
    out.mkdir(parents=True, exist_ok=False)
    manifest = {"schema": 1, "device": "TB371FC", "packages": [],
                "kernel_index": (source / "kernel_manifest.kmi").read_bytes().decode("ascii")}
    for family, (label, build_no) in FAMILIES.items():
        src = source / f"TB371FC-{family}.kota"
        size, digest = src.stat().st_size, sha(src.read_bytes())
        for base in PROFILES:
            check(index[base, family][1:] == (digest, size), f"Bad KOTA: {src.name}")
        stem = f"TB371FC_OneUI9-{label}_{build_no}_EDL"
        root = f"tb371fc-kernel-{family}-{build_no}"
        part = out / (stem + ".zip.001")
        prefix = root + "/image/"
        with zipfile.ZipFile(src) as z, zipfile.ZipFile(part, "x") as edl:
            seen = {}
            for base in PROFILES:
                names = []
                for digest_img, (label_a, _, sectors) in zip(index[base, family][0], LAYOUT, strict=True):
                    entry = "assets/" + digest_img + ".img"
                    check(z.getinfo(entry).file_size == sectors * 4096, entry)
                    if entry not in seen:
                        data = z.read(entry)
                        check(sha(data) == digest_img, entry)
                        seen[entry] = f"{label_a}_{base}.img"
                        put(edl, prefix + seen[entry], data)
                    names.append(seen[entry])
                put(edl, prefix + f"rawprogram_kernel_{base}.xml", xml(names))
            check(sorted(z.namelist()) == sorted(seen), "Unexpected/missing image")
        check(part.stat().st_size < 1 << 30, "Unexpected multi-part archive")
        prefix_title = "R9.3 " if family in ("stock", "ksu") else "R10 "
        labels = {"ko": "커널 패치", "en": "Kernel patch", "ja": "カーネルパッチ",
                  "zh-CN": "内核补丁", "zh-TW": "核心修補程式", "vi": "Bản vá nhân", "ru": "Патч ядра"}
        titles = {lang: f"{prefix_title}{word} · OneUI9-{label} #{build_no}" for lang, word in labels.items()}
        row = {"file": stem + ".zip", "size": part.stat().st_size, "root": root,
               "parts": [sha(part.read_bytes())], "kind": "kernel_edl", "model": "TB371FC",
               "title": titles["en"], "titles": titles, "variant": family}
        manifest["packages"].append(row)
        print(part.name, row["size"], row["parts"][0], flush=True)
    path = out / "tb371fc-flash-v1.json"
    path.write_bytes((json.dumps(manifest, indent=2, ensure_ascii=False) + "\n").encode())
    pins = HERE / path.name
    if pins.exists():
        expected = json.loads(pins.read_bytes())["packages"]
        check([(p["file"], p["parts"], p["size"]) for p in manifest["packages"]] ==
              [(p["file"], p["parts"], p["size"]) for p in expected], "EDL ZIP contents changed")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("source", type=Path, help="Folder containing the four .kota files and their .kmi")
    cli.add_argument("out", type=Path, help="New output directory")
    args = cli.parse_args()
    build(args.source, args.out)
