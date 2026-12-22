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
        if changed < population * .04 or coherent > 12 or stats[4] > 3 or stats[5] > (2 if plate and stats[7] <= 20 else 1):
            return None
    return stats + [coherent]


def coverage_proof(a, b):
    """Separate colour changes from coverage drift at the silhouette.
    Both channels have to pass. Never ignore the edge or discard an interior
    repair simply because transparent padding dominates the whole frame.
    """
    if a.shape != b.shape or a.shape[2] != 4 or min(a.shape[:2]) < 256:
        return None
    x, y = a[:, :, 3], b[:, :, 3]
    common = cv.min(x, y)
    size = common.size
    core = cv.compare(common, 224, cv.CMP_GE)
    if cv.countNonZero(core) < .08 * size or cv.countNonZero(common) > .995 * size:
        return None
    da = cv.absdiff(x, y)
    if cv.mean(da)[0] > 2.2 or np.count_nonzero(da > 120) > .0001 * size:
        return None
    # A sparse opacity change can itself be a deliberate edit.
    if int(da.max()) > 8 and np.count_nonzero(da > 4) < .001 * size:
        return None
    weight = cv.cvtColor(common, cv.COLOR_GRAY2BGR)
    ca, cb = [cv.multiply(i[:, :, :3], weight, scale=1/255) for i in (a, b)]
    dc = maximum(cv.absdiff(ca, cb))
    diff = cv.max(dc, da)
    mean, peak, changed = cv.mean(diff)[0], int(diff.max()), cv.countNonZero(diff)
    if mean > 3.7 or int(dc.max()) > 110 or cv.mean(dc, mask=core)[0] > 5:
        return None
    if changed < .025 * size or (0 < np.count_nonzero(dc > 32) <= 8 and int(dc.max()) > 48):
        return None
    kernel = np.ones((4, 4), np.uint8)
    coherent = max(int(cv.erode(cv.subtract(i, j), kernel).max()) for i, j in ((ca, cb), (cb, ca)))
    if coherent > 23 or (mean < .3 and coherent > 4):
        return None
    stats = [round(mean, 4), peak, changed, int(np.count_nonzero(diff > 32))]
    alpha_stats = []
    for width, limit, edge_limit in ((16, 7, 38), (32, 4, 27), (8, 15, 48), (4, 34, 72)):
        shape = (width, width)
        colour = int(cv.absdiff(cv.blur(ca, shape), cv.blur(cb, shape)).max())
        coverage = cv.absdiff(cv.blur(x, shape), cv.blur(y, shape))
        edge = int(coverage.max())
        inside = cv.erode(core, np.ones(shape, np.uint8))
        if colour > limit or edge > edge_limit or cv.minMaxLoc(coverage, mask=inside)[1] > limit:
            return None
        stats.append(colour)
        alpha_stats.append(edge)
    return stats + [coherent, 'coverage', *alpha_stats]


def apply_mask(image, path):
    # Match the preview and loader: preserve complete embedded alpha and use
    # the red channel from an inferred companion only for an opaque carrier.
    if image.shape[2] == 4:
        alpha = image[:, :, 3]
        if int(alpha.min()) < 253 and int(alpha.max()) > 0:
            return image
    else:
        image = cv.cvtColor(image, cv.COLOR_BGR2BGRA)
    with Image.open(path) as mask:
        if mask.is_animated or mask.width * mask.height > 16_800_000:
            raise ValueError('unsupported mask')
        image[:, :, 3] = np.asarray(mask.convert('RGB').getchannel('R').resize(
            (image.shape[1], image.shape[0]), Image.Resampling.BILINEAR))
    return image


def atlas_proof(a, b):
    """A repacked or reanimated sprite is never eligible. For identical
    layouts check BOTH stored RGBA and visible colour, since a page may be
    premultiplied. Strong errors must be distributed and cancel locally."""
    if a.shape != b.shape or a.shape[2] != 4 or min(a.shape[:2]) < 64:
        return None
    stats = []
    for visible in (False, True):
        if visible:
            def weight(im):
                alpha = im[:, :, 3]
                rgb = cv.multiply(im[:, :, :3], cv.cvtColor(alpha, cv.COLOR_GRAY2BGR), scale=1/255)
                return np.dstack((rgb, alpha))
            a, b = weight(a), weight(b)
        delta = maximum(cv.absdiff(a, b))
        n, peak, mean = delta.size, int(delta.max()), cv.mean(delta)[0]
        changed, severe = cv.countNonZero(delta), int(np.count_nonzero(delta > 32))
        if mean > (2.5 if visible else 2.8) or peak > 230 or changed < .05*n or severe > .015*n:
            return None
        if peak > 48 and severe < max(16, .001*n):
            return None
        # A single intense changed texel in a quiet patch must not pass
        # just because there are also compression errors elsewhere.
        if peak > 96:
            nearby = cv.boxFilter((delta > 8).astype(np.uint8), -1, (9, 9), normalize=False)
            if np.any((delta > 96) & (nearby < 3)):
                return None
        kernel = np.ones((4, 4), np.uint8)
        solid = max(int(cv.erode(cv.subtract(x, y), kernel).max()) for x, y in ((a, b), (b, a)))
        if solid > 18:
            return None
        stats.extend([round(mean, 4), peak, changed, severe, solid])
        for size, limit in ((4, 36), (8, 12), (16, 4), (32, 2)):
            local = int(cv.absdiff(cv.blur(a, (size, size)), cv.blur(b, (size, size))).max())
            if local > limit:
                return None
            stats.append(local)
    return stats + ['atlas']


def compare(pair):
    try:
        a, left = load(pair[0])
        b, right = load(pair[1])
        if len(pair) > 2 and pair[2] == 'atlas':
            stats = atlas_proof(a, b)
            return [left, right, a.shape[:2], b.shape[:2], stats, 'atlas', ''] if stats else None
        plate = bool(len(pair) > 2 and pair[2])
        mask = ''
        if plate and len(pair) > 3:
            mask = hashlib.sha256(Path(pair[3]).read_bytes()).hexdigest()
            a, b = apply_mask(a, pair[3]), apply_mask(b, pair[3])
        stats = coverage_proof(a, b) if plate else None
        if stats is None:
            stats = score(a, b, plate)
        if stats is not None:
            return [left, right, a.shape[:2], b.shape[:2], stats, plate, mask]
    except (ValueError, OSError, cv.error):
        pass
    return None


if __name__ == '__main__':
    pairs = json.loads(sys.stdin.buffer.read())
    with ThreadPoolExecutor(5) as pool:
        for result in pool.map(compare, pairs):
            if result is not None:
                print(json.dumps(result), flush=True)
