"""uv run test_pixel.py — pipeline invariants: one palette, one grid, exact sizes, alpha keyed."""
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image

from pixel import KEY, load_palette, process

pal = {tuple(c) for c in load_palette()}
d = Path(tempfile.mkdtemp())
rng = np.random.default_rng(0)

# noisy gradient scene, 3:2 like the generator's output
g = np.linspace(0, 255, 1536)[None, :, None] * np.ones((1024, 1, 3))
Image.fromarray(np.clip(g + rng.normal(0, 20, g.shape), 0, 255).astype(np.uint8)).save(d / "scene.png")
process("scene", d / "scene.png", d / "s.png")
n, up = Image.open(d / "s.native.png"), Image.open(d / "s.png")
assert n.size == (576, 360) and up.size == (2880, 1800)
assert {tuple(c) for c in np.asarray(n).reshape(-1, 3)} <= pal
assert (np.asarray(up)[::5, ::5] == np.asarray(n)).all()  # every 5x5 block is one art pixel

# sprite on magenta: background must come out transparent, subject opaque
s = np.full((630, 420, 3), KEY, np.uint8); s[150:500, 120:300] = (180, 60, 50)
Image.fromarray(s).save(d / "hero.png")
process("hero", d / "hero.png", d / "h.png")
h = np.asarray(Image.open(d / "h.native.png"))
assert h.shape == (157, 105, 4) and h[0, 0, 3] == 0 and h[78, 52, 3] == 255
assert Image.open(d / "h.png").size == (420, 630)
assert {tuple(c) for c in h[h[..., 3] > 0][:, :3]} <= pal
print("ok")

# a near-neutral warm grey must land on Apollo's grey ramp, not a brown
from pixel import GREY_CHROMA, oklab
s = np.full((630, 420, 3), KEY, np.uint8); s[150:500, 120:300] = (128, 122, 118)
Image.fromarray(s).save(d / "grey.png")
process("hero", d / "grey.png", d / "g.png")
g = np.asarray(Image.open(d / "g.native.png"))
c = oklab(g[g[..., 3] > 0][:, :3])
assert (np.hypot(c[:, 1], c[:, 2]) < GREY_CHROMA).all(), "neutral went brown"
print("ok")

# saturated fire yellow must go gold, not lime
s = np.full((630, 420, 3), KEY, np.uint8); s[150:500, 120:300] = (252, 230, 71)
Image.fromarray(s).save(d / "y.png")
process("hero", d / "y.png", d / "y.png")
y = np.asarray(Image.open(d / "y.native.png"))
assert not (y[y[..., 3] > 0][:, :3] == (0xd0, 0xda, 0x91)).all(1).any(), "yellow went lime"
print("ok")
