"""Offline part audit. Only a full decoded pixel match can release a file."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import io
import json
from pathlib import Path
import sys

from PIL import Image, ImageChops

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'native/arknights-tools/python'))
import stock


def sample(path):
    file = Path(path)
    raw = file.read_bytes()
    sha = hashlib.sha256(raw).hexdigest()
    if file.suffix.lower() != '.png':
        return [str(file), sha, sha]
    with Image.open(io.BytesIO(raw)) as image:
        if image.is_animated or image.width * image.height > 32_000_000:
            return [str(file), 'ERR', 'not a single supported image']
        return [str(file), sha, stock.pixels(image)]


def verify(request):
    file, row, *sources = request
    _, sha, pixels = sample(file)
    if sha == 'ERR' or sha != row['sha256'] or pixels != row.get('pixels'):
        raise ValueError('Changed resource: ' + file)
    if sources and sources[0] and not stock.matches(sources[0], row['target'], pixels):
        raise ValueError('Not an original: ' + file)


def original(row):
    file, sha, signature = sample(row['file'])
    return [file, sha if sha != 'ERR' and stock.matches(row['bundle'], row['target'], signature) else None]


def compare(a, b):
    # Full-resolution channel maxima retain even single-pixel repairs.
    with Image.open(a) as x, Image.open(b) as y:
        if x.size != y.size or x.is_animated or y.is_animated:
            return {'equal': False, 'sizes': [x.size, y.size]}
        delta = ImageChops.difference(x.convert('RGBA'), y.convert('RGBA'))
        r, g, b, alpha = delta.split()
        peak = ImageChops.lighter(ImageChops.lighter(r, g), ImageChops.lighter(b, alpha))
        bounds = peak.getbbox()
        hist = peak.histogram()
        tiles = peak.reduce(12)
        return {'equal': not bounds, 'bounds': bounds, 'changed': sum(hist[1:]),
                'over32': sum(hist[33:]), 'max': peak.getextrema()[1], 'peakTileMean': tiles.getextrema()[1]}


def scan(root):
    for file in root.rglob('*'):
        if file.suffix.lower() in ('.png', '.atlas', '.skel', '.json') and file.is_file() and file.resolve().is_relative_to(root):
            yield file


if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8')
    with ThreadPoolExecutor(5) as pool:
        if sys.argv[1] == 'stock':
            print(json.dumps(list(pool.map(original, json.loads(sys.stdin.buffer.read())))))
        elif sys.argv[1] == 'verify':
            rows = json.loads(sys.stdin.buffer.read())
            print(sum(1 for _ in pool.map(verify, rows)))
        elif sys.argv[1] == 'compare':
            print(json.dumps(compare(*sys.argv[2:])))
        elif sys.argv[1] == 'scan':
            for row in pool.map(sample, scan(Path(sys.argv[2]).resolve())):
                print(json.dumps(row, ensure_ascii=False))
        else:
            raise ValueError('Expected scan <Mods>, compare <a> <b>, or verify')
