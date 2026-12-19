"""Read-only proof for thumbnails made by the 20261025 importer.

The result is an exact match of every RGBA byte after the importer's
900-pixel thumbnail operation. No perceptual threshold and no image output.
"""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import sys

from PIL import Image

Image.MAX_IMAGE_PIXELS = 32 * 1024 * 1024


def prove(request):
    root = Path(request["dir"])
    preview = root / "preview.png"
    if hashlib.sha256(preview.read_bytes()).hexdigest() != request["sha256"]:
        raise ValueError("preview changed")
    with Image.open(preview) as opened:
        if max(opened.size) != 900 or opened.format != "PNG" or opened.is_animated:
            return None
        expected = opened.convert("RGBA")
    pixels = expected.tobytes()
    if not expected.getbbox():
        return None
    for name in request["sources"]:
        file = root / name
        with Image.open(file) as source:
            if source.format != "PNG" or source.is_animated or max(source.size) <= 900:
                continue
            if abs(900 * min(source.size) / max(source.size) - min(expected.size)) > 1:
                continue
            candidate = source.convert("RGBA")
            candidate.thumbnail((900, 900), Image.Resampling.BICUBIC)
            if candidate.size == expected.size and candidate.tobytes() == pixels:
                return {"name": name, "sha256": hashlib.sha256(file.read_bytes()).hexdigest()}
    return None


if __name__ == "__main__":
    requests = json.load(sys.stdin)
    with ThreadPoolExecutor(max_workers=2) as pool:
        print(json.dumps(list(pool.map(prove, requests))))
