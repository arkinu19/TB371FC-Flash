"""Find local kernel image pairs and read their package metadata."""

import gzip
import io
import json
import re
import struct
import zlib
from pathlib import Path

from prepare_test import SOURCES, normalize_receipt
from build import infer_display_version


FAMILIES = {"stock", "ksu", "nonroot", "ksunext"}
BASES = {digest: base for base, digest in SOURCES.items()}
DIGEST = re.compile(r"[0-9a-f]{64}")
BANNER = re.compile(
    rb"Linux version [ -~]*?(#[1-9][0-9]* SMP PREEMPT [ -~]+)(?:\n|\x00)"
)
MAX_KERNEL_SIZE = 128 * 1024 * 1024


def _boot_version(path: Path) -> tuple[int, str]:
    with path.open("rb") as image:
        header = image.read(44)
        if len(header) != 44 or header[:8] != b"ANDROID!":
            raise ValueError("Invalid Android boot header")
        (kernel_size,) = struct.unpack_from("<I", header, 8)
        (header_version,) = struct.unpack_from("<I", header, 40)
        if header_version not in (0, 1, 2, 3, 4):
            raise ValueError(f"Unsupported boot header version {header_version}")
        page_size = 4096
        if header_version <= 2:
            (page_size,) = struct.unpack_from("<I", header, 36)
        if page_size not in (2048, 4096, 8192, 16384, 32768, 65536):
            raise ValueError(f"Invalid boot page size {page_size}")
        if not 0 < kernel_size <= MAX_KERNEL_SIZE:
            raise ValueError("Invalid boot kernel size")
        image.seek(page_size)
        kernel = image.read(kernel_size)
        if len(kernel) != kernel_size:
            raise ValueError("Truncated boot kernel")

    if kernel.startswith(b"\x1f\x8b"):
        with gzip.GzipFile(fileobj=io.BytesIO(kernel)) as stream:
            kernel = stream.read(MAX_KERNEL_SIZE + 1)
        if len(kernel) > MAX_KERNEL_SIZE:
            raise ValueError("Expanded boot kernel is too large")

    versions = {match.group(1) for match in BANNER.finditer(kernel)}
    if len(versions) != 1:
        raise ValueError("Boot kernel must contain one distinct Linux version banner")
    version = versions.pop().decode("ascii")
    build = int(version.split(maxsplit=1)[0][1:])
    if build >= 1 << 32 or "|" in version:
        raise ValueError("Invalid kernel version in boot image")
    return build, version


def _candidate(folder: Path, tree: Path) -> dict:
    parts = folder.relative_to(tree).parts
    family_parts = FAMILIES.intersection(parts)
    base_parts = SOURCES.keys() & set(parts)
    family = next(iter(family_parts)) if len(family_parts) == 1 else ""
    base = next(iter(base_parts)) if len(base_parts) == 1 else ""
    label = (
        parts[0]
        if parts and parts[0] not in FAMILIES and parts[0] not in SOURCES
        else ""
    )
    record = dict(
        base=base,
        family=family,
        build=0,
        version="",
        label=label,
        display_version=infer_display_version(folder),
        path=str(folder),
        target="",
        source="",
        error="",
    )
    errors = []
    record["receipt_sha"] = ""
    try:
        import hashlib

        raw = (folder / "receipt.json").read_bytes()
        record["receipt_sha"] = hashlib.sha256(raw).hexdigest()
        receipt = json.loads(raw)
        if not isinstance(receipt, dict):
            raise ValueError("Receipt must be a JSON object")
        record["display_version"] = infer_display_version(folder, receipt)
        receipt = normalize_receipt(receipt, family)
        for key in ("source", "target"):
            value = receipt.get(key)
            if isinstance(value, str) and DIGEST.fullmatch(value):
                record[key] = value
            else:
                errors.append(f"Invalid receipt {key} digest")
        source_base = BASES.get(record["source"])
        if source_base is None or (base_parts and base_parts != {source_base}):
            errors.append("Unknown or inconsistent base for receipt source")
        else:
            record["base"] = source_base
        if not family:
            errors.append("Unknown or ambiguous kernel family in candidate path")
    except (OSError, ValueError) as error:
        errors.append(f"Cannot read receipt: {error}")

    try:
        record["build"], record["version"] = _boot_version(folder / "boot.img")
    except (OSError, ValueError, EOFError, zlib.error) as error:
        errors.append(f"Cannot read kernel version: {error}")

    record["error"] = "; ".join(errors)
    return record


def discover(root: Path) -> list[dict]:
    """Scan all kernel-vN trees under a project, or a selected directory."""
    root = root.resolve()
    work = root / "work" if (root / "work").is_dir() else root
    trees = [p for p in work.glob("kernel-v*") if p.is_dir() and re.fullmatch(r"kernel-v[1-9]\d*(?:\.\d+)*",p.name,re.I)]
    candidates = {}
    for tree in sorted(trees) or [root]:
        _collect(tree, candidates)
    return sorted(
        (item[1] for item in candidates.values()),
        key=lambda record: (bool(record["error"]), -record["build"], record["path"]),
    )


def _collect(tree, candidates):
    anchor = next(
        (p for p in (tree, *tree.parents) if p.name.startswith("kernel-v")), tree
    )
    if anchor == tree and tree.name in FAMILIES:
        anchor = tree.parent.parent
    elif anchor == tree and tree.name in SOURCES:
        anchor = tree.parent.parent.parent
    elif anchor == tree and re.fullmatch(r"v[0-9.]+", tree.name):
        anchor = tree.parent
    for receipt in sorted(tree.rglob("receipt.json")):
        folder = receipt.parent
        if not all((folder / name).is_file() for name in ("boot.img", "vbmeta.img")):
            continue
        record = _candidate(folder, anchor)
        key = (record["source"], record["target"])
        if not all(key):
            key = (record["path"],)
        current = candidates.get(key)
        priority = (
            bool(record["error"]),
            not bool(re.fullmatch(r"v[0-9.]+", record["label"])),
        )
        if current is None or priority < current[0]:
            candidates[key] = (priority, record)
