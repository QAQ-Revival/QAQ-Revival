"""Offline numerical regression tests for the optional visual deduplication pass."""
from pathlib import Path
from runpy import run_path
import unittest

import cv2 as cv
import numpy as np

tools = run_path(str(Path(__file__).resolve().parents[1] / 'tools/arknights-similarity.py'))
score = tools['score']


class VisualProof(unittest.TestCase):
    def setUp(self):
        y, x = np.mgrid[:512, :512]
        self.a = np.stack([80 + x // 6, 90 + y // 6, 110 + (x + y) // 12], axis=-1).astype(np.uint8)
        noise = np.random.default_rng(31).integers(-2, 3, self.a.shape)
        self.b = (self.a + noise).astype(np.uint8)

    def test_scattered_noise_and_slight_size_drift(self):
        self.assertIsNotNone(score(self.a, self.b))
        self.assertIsNotNone(score(self.a, cv.resize(self.a, (502, 502))))
        self.assertIsNone(score(self.a, cv.resize(self.a, (502, 512))))

    def test_shadow_noise_does_not_hide_an_interior_edit(self):
        a, b = [cv.cvtColor(image, cv.COLOR_BGR2BGRA) for image in (self.a, self.b)]
        for im in (a, b):
            im[:80, :, 3] = 0
            im[80:96, :, 3] = 44
        b[80:96, :, 3] = 60
        self.assertIsNotNone(tools['coverage_proof'](a, b))
        b[161:174, 110:123, 0] += 30
        self.assertIsNone(tools['coverage_proof'](a, b))
        b[161:174, 110:123, 0] -= 30
        b[161:174, 110:123, 3] = 0
        self.assertIsNone(tools['coverage_proof'](a, b))

    def test_detect_repairs_on_noise_and_across_tile_boundaries(self):
        for size, contrast in [(4, 35), (12, 15), (24, 8)]:
            b = self.b.copy()
            b[127:127+size, 63:63+size, 2] += contrast
            self.assertIsNone(score(self.a, b), (size, contrast))

    def test_alternating_block_errors_do_not_count_as_a_solid_retouch(self):
        b = self.a.copy()
        y, x = np.indices(b.shape[:2])
        b[(x % 16 == 0), 0] += 1
        b[34:38, 204:208, 1] += 30
        b[34:38:2, 204:208, 1] -= 60
        self.assertIsNotNone(score(self.a, b))
        b[34:38, 204:208, 1] = self.a[34:38, 204:208, 1] + 19
        self.assertIsNone(score(self.a, b))

    def test_single_high_contrast_defect_and_mask_only_edit(self):
        b = self.a.copy()
        b[3, 18, 0] = 250
        self.assertIsNone(score(self.a, b))
        a = cv.cvtColor(self.a, cv.COLOR_BGR2BGRA)
        b = a.copy()
        b[121:127, 60:67, 3] = 0
        self.assertIsNone(score(a, b, True))

    def test_sprite_proof_checks_coverage_colour_and_spatial_structure(self):
        proof = tools['atlas_proof']
        a, b = [cv.cvtColor(i, cv.COLOR_BGR2BGRA) for i in (self.a, self.b)]
        self.assertIsNotNone(proof(a, b))
        self.assertIsNone(proof(a, b[1:]))
        for ch in (0, 3):
            edit = b.copy()
            edit[127:134, 62:68, ch] -= 28
            self.assertIsNone(proof(a, edit))
        a[:32, :, 3] = b[:32, :, 3] = 0
        b[10:18, 10:20, 1] = 230
        self.assertIsNone(proof(a, b))


if __name__ == '__main__':
    unittest.main()
