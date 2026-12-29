"""Build TB371FC EDL patches from the signed kernel catalogs or a signed test package.

Requires Python 3.10+ and cryptography. No network, devices or private keys.
"""
import argparse
import base64
import hashlib
import io
import json
import re
import struct
from pathlib import Path
import xml.etree.ElementTree as ET
import zipfile

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import padding

HERE = Path(__file__).resolve().parent
LABELS = {"stock":"Original", "nonroot":"Optimized", "ksu":"KSU-Original", "ksunext":"KSU-Optimized"}


def safe_id(value):
    return re.fullmatch(r"[a-z0-9](?:[a-z0-9_.-]{0,38}[a-z0-9])?",value) and ".." not in value

# UFS LUN 4, 4096-byte sectors. Same two ranges as the validated TB371FC EDL XML.
LAYOUT = [("boot_a", 130566, 24576), ("vbmeta_a", 155450, 16)]


def check(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def positive_uint(text, bits):
    check(re.fullmatch(r"\+?[0-9]+", text), f"Invalid number: {text!r}")
    number = int(text)
    check(0 < number < 1 << bits, f"Number out of range: {text!r}")
    return number


def sha_text(text):
    return re.fullmatch(r"[0-9a-f]{64}", text) is not None


def verified_rows(kmi, limit=60000):
    check(len(kmi) <= limit, "Kernel index exceeds the verification limit")
    text, sig, tail = kmi.rsplit(b"\n", 2)
    check(not tail, "Missing final newline")
    key = serialization.load_der_public_key(base64.b64decode((HERE / "kernel-public.txt").read_bytes()))
    pub = key.public_numbers()
    e = pub.e.to_bytes((pub.e.bit_length() + 7) // 8, "big")
    n = pub.n.to_bytes((key.key_size + 7) // 8, "big")
    blob = struct.pack("<6I", 0x31415352, key.key_size, len(e), len(n), 0, 0) + e + n
    check(blob == (HERE / "kernel-public.blob").read_bytes(), "The Windows verification key differs")
    check(len(sig) == 512, "Invalid KOTA signature length")
    body = text + b"\n"
    key.verify(base64.b64decode(sig, validate=True), body, padding.PKCS1v15(), hashes.SHA256())
    head, *rows = body.decode("ascii").replace("\r\n", "\n")[:-1].split("\n")
    prefix = "KOTA3|TB371FC|spinel|"
    check(head.startswith(prefix) and positive_uint(head[len(prefix):], 32) >= 2,
          "Wrong device or revision")
    return rows


def targets(kmi, official):
    rows = verified_rows(kmi)
    result = {}
    sources = set()
    for row in rows:
        base, family, build, _, source_digest, boot, vbmeta, checksum, size = row.split("|")
        build = positive_uint(build, 32)
        check(safe_id(base) and safe_id(family) and source_digest not in sources and
              all(sha_text(digest) for digest in (source_digest, boot, vbmeta)), "Invalid kernel route")
        sources.add(source_digest)
        if checksum == "-":
            check(size == "0", "Invalid source-only kernel route")
            continue
        check(sha_text(checksum), "Invalid KOTA SHA-256")
        check((base, family) not in result, "Duplicate target")
        result[base, family] = (build, checksum, positive_uint(size, 64), (boot, vbmeta))
    check(result, "No signed targets")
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


def infer_display_version(folder, receipt=None):
    value = receipt.get("display_version") if isinstance(receipt, dict) else None
    if type(value) is int and 1 <= value <= 9999:
        return value
    for part in reversed(Path(folder).resolve().parts):
        match = re.fullmatch(r"(?:kernel-)?v([1-9]\d{0,3})(?:\.\d+)*(?:[-_][a-z0-9_.-]+)?", part, re.ASCII | re.I)
        if match:
            return int(match[1])
    return None


def build(source, out, family=None, build_no=None, kota=None, index_file=None, display_version=None):
    if display_version is not None:
        check(type(display_version) is int and 1 <= display_version <= 9999, "Invalid display version")
    official = family is None
    kmi = (index_file or ((source / "kernel_manifest.kmi") if official or source.is_dir() else source)).read_bytes()
    index = targets(kmi, official)
    groups = {}
    if official:
        for f in sorted(source.glob("*.kota")):
            if f.stat().st_size in {target[2] for target in index.values()}:
                groups[sha(f.read_bytes())] = f
        jobs = sorted({(fam, target[0], groups[target[1]]) for (_,fam), target in index.items()
                       if target[1] in groups})
    else:
        jobs = [(family,build_no,kota)]
    check(jobs, "No KOTA file matches this signed catalog")
    out.mkdir(parents=True, exist_ok=False)
    manifest = {"schema": 1, "device": "TB371FC", "packages": [],
                "kernel_index": kmi.decode("ascii")}
    for family, build_no, src in jobs:
        label = LABELS.get(family, family) if official else family
        payload = src.read_bytes()
        size, digest = len(payload), sha(payload)
        bases = {}
        for base in sorted({key[0] for key in index}):
            target = index.get((base, family))
            if target is not None and target[:3] == (build_no, digest, size):
                bases[base] = target[3]
        check(bool(bases),
              f"No matching signed KOTA target set: {src.name}")
        suffix = f"-{digest[:12]}"
        stem = f"TB371FC_OneUI9-{label}_{build_no}{suffix}_EDL"
        root = f"tb371fc-kernel-{family}-{build_no}{suffix}"
        part = out / (stem + ".zip.001")
        prefix = root + "/image/"
        with zipfile.ZipFile(io.BytesIO(payload)) as z, zipfile.ZipFile(part, "x") as edl:
            seen = {}
            for base, image_digests in bases.items():
                names = []
                for digest_img, (label_a, _, sectors) in zip(image_digests, LAYOUT, strict=True):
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
        prefix_title = ""
        labels = {"ko": "커널 패치", "en": "Kernel patch", "ja": "カーネルパッチ",
                  "zh-CN": "内核补丁", "zh-TW": "核心修補程式", "vi": "Bản vá nhân", "ru": "Патч ядра"}
        titles = {lang: f"{prefix_title}{word} · OneUI9-{label} #{build_no}" for lang, word in labels.items()}
        row = {"file": stem + ".zip", "size": part.stat().st_size, "root": root,
               "parts": [sha(part.read_bytes())], "kind": "kernel_edl", "model": "TB371FC",
               "title": titles["en"], "titles": titles, "variant": family}
        row.update(build=build_no, kota_sha256=digest)
        version = display_version
        if version is None:
            receipt = src.parent / "receipt.json"
            metadata = json.loads(receipt.read_bytes()) if receipt.is_file() else None
            version = infer_display_version(src.parent, metadata)
        if version:
            row["display_version"] = version
        if official:
            scope = "/".join(bases)
            if len(scope) > 22:
                scope = f"{len(bases)} bases {digest[:6]}"
            for lang, title in titles.items():
                titles[lang] = f"{title} ({scope})" if len(title)+len(scope)<=77 else f"{family} #{build_no} {digest[:8]}"
            row["title"] = titles["en"]
        manifest["packages"].append(row)
        print(part.name, row["size"], row["parts"][0], flush=True)
    path = out / "tb371fc-flash-v1.json"
    path.write_bytes((json.dumps(manifest, indent=2, ensure_ascii=False) + "\n").encode())
if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("source", type=Path, help="Signed KOTA folder, or the signed .kmi for a local test")
    cli.add_argument("out", type=Path, help="New output directory")
    cli.add_argument("--family", help="Signed target family for a local test")
    cli.add_argument("--build", type=int, help="Signed target build number for a local test")
    cli.add_argument("--kota", type=Path, help="Signed target's .kota file for a local test")
    cli.add_argument("--index",type=Path,help="Signed .kmi override for the official folder")
    cli.add_argument("--display-version", type=int, help="Display major version, e.g. 4 for V4")
    args = cli.parse_args()
    if args.display_version is not None and not 1 <= args.display_version <= 9999:
        cli.error("--display-version must be between 1 and 9999")
    if any(value is not None for value in (args.family, args.build, args.kota)):
        if args.family is None or args.build is None or args.kota is None:
            cli.error("--family, --build and --kota are required together")
        if not re.fullmatch(r"[A-Za-z0-9](?:[A-Za-z0-9_.-]{0,38}[A-Za-z0-9])?", args.family) or ".." in args.family:
            cli.error("--family must be a safe ASCII name of at most 40 characters")
        if not 0 < args.build < 1 << 32:
            cli.error("--build must be a positive 32-bit integer")
    build(args.source, args.out, args.family, args.build, args.kota, args.index, args.display_version)
