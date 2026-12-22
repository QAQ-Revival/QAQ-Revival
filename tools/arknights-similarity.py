"""Conservative, offline similarity proofs for pairs with the same resource target.

Requires numpy and opencv-python-headless. Accept only small changes with no
coherent local residual. This never writes images or touches the Mod library.
"""
import hashlib
import json
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import cv2 as cv
import numpy as np
from PIL import Image

cv.setNumThreads(1)


def load(file):
    with Image.open(file) as im:
        if im.format != 'PNG' or im.is_animated or im.mode not in ('RGB', 'RGBA') or im.width * im.height > 16_800_000:
            raise ValueError('unsupported')
    buf = np.fromfile(str(file), np.uint8)
    im = cv.imdecode(buf, cv.IMREAD_UNCHANGED)
    if im is None or im.dtype != np.uint8 or im.ndim != 3 or im.shape[2] not in (3, 4):
        raise ValueError('unsupported')
    return im, hashlib.sha256(buf).hexdigest()


def maximum(image):
    return np.maximum.reduce(cv.split(image))


def score(a, b, plate=False):
    ha, wa, ca = a.shape
    hb, wb, cb = b.shape
    if ca != cb or min(ha, hb, wa, wb) < 64:
        return None
    if plate and ca == 4:
        # Only a self-contained straight-alpha illustration can discard
        # fully transparent RGB. Never use this on masks or material pages.
        for image in (a, b):
            if cv.minMaxLoc(image[:, :, 3])[1] < 253:
                return None
            alpha = cv.cvtColor(image[:, :, 3], cv.COLOR_GRAY2BGR)
            image[:, :, :3] = cv.multiply(image[:, :, :3], alpha, scale=1/255)
    resized = ha != hb or wa != wb
    if resized:
        if (abs(ha * wb - hb * wa) > max(wa, wb) or not 0.94 <= ha / hb <= 1.064 or (wa - wb) * (ha - hb) < 0):
            return None
        if ha * wa < hb * wb:
            a, b = b, a
        b = cv.resize(b, (a.shape[1], a.shape[0]), interpolation=cv.INTER_LANCZOS4)
    # Every source pixel is compared, including alpha, the RGB under masks,
    # and thin lines. A thumbnail can only reject a candidate, never accept.
    small = [cv.resize(i, (96, 96), interpolation=cv.INTER_AREA) for i in (a, b)]
    if max(cv.mean(cv.absdiff(*small))) > 1.6:
        return None
    delta = maximum(cv.absdiff(a, b))
    peak = int(cv.minMaxLoc(delta)[1])
    changed = cv.countNonZero(delta)
    mean = cv.mean(delta)[0]
    if mean > 2.65 or peak > 220:
        return None
    # A concentrated edit in a mostly identical file is stronger evidence
    # than a global percentage. Preserve even a single clearly changed pixel.
    population = delta.size
    if changed < max(32, population // 500) and peak > 3:
        return None
    severe = cv.countNonZero(cv.threshold(delta, 32, 255, cv.THRESH_BINARY)[1])
    if severe > population * 0.003 or (0 < severe <= 8 and peak > 48):
        return None
    # Compression around a line creates neighbouring light and dark errors.
    # Eroding the absolute error would join those opposing signs into a
    # fictitious solid brush stroke. Test both directions independently.
    kernel = np.ones((4, 4), np.uint8)
    coherent = max(int(cv.erode(cv.subtract(x, y), kernel).max()) for x, y in ((a, b), (b, a)))
    if coherent > 24:
        return None
    stats = [round(mean, 4), peak, changed, severe]
    # Compare signed channel averages in *sliding* windows, not fixed
    # non-overlapping tiles. Noise cancels, a deliberate brush stroke stays.
    for width, limit in ((16, 7), (32, 4), (8, 15), (4, 42)):
        residual = maximum(cv.absdiff(cv.blur(a, (width, width)), cv.blur(b, (width, width))))
        local = int(cv.minMaxLoc(residual)[1])
        if local > limit or (mean < 0.05 and local > 2):
            return None
        stats.append(local)
    if mean < .3 and coherent > 4:
        # Only tolerate weak blocks amid widespread fine noise. A sparse
        # retouch or one with a persistent lower-frequency shift is distinct.
        if changed < population * .04 or coherent > 12 or stats[4] > 3 or stats[5] > 1:
            return None
    return stats + [coherent]


def compare(pair):
    try:
        a, left = load(pair[0])
        b, right = load(pair[1])
        stats = score(a, b, len(pair) > 2 and pair[2])
        if stats is not None:
            return [left, right, a.shape[:2], b.shape[:2], stats, bool(len(pair) > 2 and pair[2])]
    except (ValueError, OSError, cv.error):
        pass
    return None


if __name__ == '__main__':
    pairs = json.loads(sys.stdin.buffer.read())
    with ThreadPoolExecutor(5) as pool:
        for result in pool.map(compare, pairs):
            if result is not None:
                print(json.dumps(result), flush=True)
