"""Monomons pixel-art pipeline: generate -> recover grid -> downscale -> palette -> cleanup -> upscale.

usage:
  uv run pixel.py run     <preset> <scene.txt> <out.png> [--ref img]... [-n 4]   # gen + process
  uv run pixel.py gen     <preset> <scene.txt> <rawdir>  [--ref img]... [-n 4]   # raw candidates only
  uv run pixel.py process <preset> <raw.png>   <out.png> [--native WxH|auto] [--scale N] [--dither 0..1]

Every preset maps onto the one shared palette (apollo.hex) so all assets read as one set.
Writes <out>.png (upscaled, nearest-neighbour) and <out>.native.png (1 art pixel = 1 px).
"""
import argparse, os, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
PALETTE = HERE / "apollo.hex"
KEY = (255, 0, 255)
PINKS = ("c65197", "df84a5")  # Apollo's two pinks: dropped everywhere but logos; lavender shadows and violet glass otherwise go pink
GREY_CHROMA = 0.045  # source colours below this OKLab chroma map only onto Apollo's grey ramp, never to brown

# native size, integer upscale, transparent bg, dither strength, prompt guidance
PRESETS = {
    "scene": dict(native=(576, 360), scale=5, alpha=False, dither=0.0, exclude=PINKS, brief=(
        "a wide environment illustration drawn on a 576x360 pixel canvas")),
    "card": dict(native=(300, 300), scale=4, alpha=False, dither=0.0, exclude=PINKS, brief=(
        "a square card illustration drawn on a 300x300 pixel canvas")),
    # 105x157 x4 = 420x628, padded 2px on top to the app's 420x630 slot (heroes/brannoc.png)
    "hero": dict(native=(105, 157), scale=4, canvas=(420, 630), alpha=True, dither=0.0, exclude=PINKS, brief=(
        "a single full-body character sprite, about 140 pixels tall on a 105x157 pixel canvas, front three-quarter "
        "view, standing. Slim, readable silhouette with a GENEROUS empty margin on every side: nothing (weapon, "
        "hair, cape, effects) touches or crosses the canvas edge. Clean 1-2 pixel dark outline around the whole "
        "figure, flat colour clusters rather than noisy texture, and a clear, readable face with distinct eyes")),
    "creature": dict(native=(96, 96), scale=4, alpha=True, dither=0.0, exclude=PINKS, brief=(
        "a single small creature sprite, about 76 pixels tall on a 96x96 pixel canvas, three-quarter view. "
        "Compact readable silhouette with a generous empty margin on every side, nothing touching the canvas edge; "
        "clean 1-2 pixel dark outline, flat colour clusters, a clear expressive face")),
    "logo": dict(native=(120, 40), scale=6, alpha=True, dither=0.0, brief="a game logo"),
    # 128 x2, not 64 x4: in a card slot a 256px monster then shows about the same art-pixel size as a 630px hero,
    # and the generator's own ~100-cell grid survives instead of being squeezed to 64
    "monster": dict(native=(128, 128), scale=2, alpha=True, dither=0.0, exclude=PINKS, fill=0.6, brief=(
        "a single creature sprite, about 100 pixels tall on a 128x128 pixel canvas, three-quarter view. Compact "
        "readable silhouette with a generous empty margin on every side, nothing touching the canvas edge; clean "
        "1-2 pixel dark outline, flat colour clusters, a clear face")),
}

STYLE = """TRUE HAND-PLACED PIXEL ART in the tradition of premium modern pixel-art games (Octopath Traveler, \
Blasphemous, Eastward, Sea of Stars key art). The image is {brief}, enlarged with nearest-neighbour so every \
art pixel is the same size square block: ONE uniform pixel grid over the whole image, no mixed pixel sizes, \
no anti-aliasing, no blur, no soft airbrush gradients, no photographic noise. Rich, dense, deliberate detail \
built from clean pixel clusters: carved stone, worn edges, cloth folds, metal highlights, cracks, small props. \
Hue-shifted colour ramps (shadows shift toward blue/purple, highlights toward warm yellow), selective dark \
outlines, sparing ordered dithering only for large gradients. Muted gothic palette of about 40 colours: \
midnight blue-black, deep crimson, antique gold, bone and candlelight, with small cool teal and violet accents. \
Clear value structure: one dominant light, secondary rim lights, deep readable shadows; only the focal point \
has the brightest values. Strong readable silhouettes and a clear focal hierarchy. \
STRICTLY NO text, letters, numbers, runes, glyphs, UI, frames, borders, logos or watermarks. \
Characters are original and must not resemble any existing franchise character."""

IDENTITY = ("The first {n} attached image(s) are the IDENTITY reference: this exact character. Copy its design "
            "exactly: face, hair, body type, gender, outfit, colours, weapon, element motif and silhouette. This is "
            "a restyle, not a redesign; change nothing about who it is.")
STYLE_REF = ("The last {n} attached image(s) are STYLE references only: match their pixel density, outline weight, "
             "flat shading, palette mood and framing, but do NOT copy their character, costume or pose.")

SPRITE_BG = (" Draw the subject alone on a perfectly flat, uniform pure magenta #FF00FF background with no "
             "shadow, floor, gradient or scenery; do not use magenta anywhere on the subject.")


# ---------------------------------------------------------------- colour

def load_palette(path=PALETTE, exclude=()):
    return np.array([[int(h[i:i + 2], 16) for i in (0, 2, 4)]
                     for h in path.read_text().split() if h and h not in exclude], np.uint8)


def oklab(rgb):
    """sRGB uint8 (...,3) -> OKLab float (...,3)."""
    c = rgb.astype(np.float32) / 255
    c = np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)
    lms = c @ np.array([[0.4122214708, 0.2119034982, 0.0883024619],
                        [0.5363325363, 0.6806995451, 0.2817188376],
                        [0.0514459929, 0.1073969566, 0.6299787005]], np.float32)
    lms = np.cbrt(lms)
    return lms @ np.array([[0.2104542553, 1.9779984951, 0.0259040371],
                           [0.7936177850, -2.4285922050, 0.7827717662],
                           [-0.0040720468, 0.4505937099, -0.8086757660]], np.float32)


def nearest(lab, pal_lab, k=1):
    """Indices of the k nearest palette entries for each colour, shape (...,k)."""
    d = ((lab[..., None, :] - pal_lab) ** 2).sum(-1)
    return np.argsort(d, -1)[..., :k] if k > 1 else d.argmin(-1)


BAYER4 = np.array([[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]], np.float32) / 16 + 1 / 32


# ---------------------------------------------------------------- grid

def detect_grid(im):
    """Recover the generator's real pixel grid with proper-pixel-art; returns (xs, ys) cell edges."""
    from proper_pixel_art import pixelate
    r = pixelate(im)
    (lx, ly), f = r.mesh, r.upscale_factor
    edges = lambda ls, n: np.clip(np.round(np.asarray(ls) / f).astype(int), 0, n)
    return edges(lx, im.width), edges(ly, im.height)


def downsample(rgb, alpha, xs, ys, pal, dither):
    """Cell -> one palette index. Detailed cells take the centre-weighted dominant palette colour
    (keeps outlines and highlights crisp); flat cells take their mean, ordered-dithered between the
    two nearest ramp neighbours (replaces mushy gradients with Bayer dithering)."""
    pal_lab = oklab(pal)
    lab = oklab(rgb)
    # Apollo has no pure yellow: saturated yellows (fire, gold) would land on the lime d0da91, so turn them to gold
    hue, ch = np.degrees(np.arctan2(lab[..., 2], lab[..., 1])), np.hypot(lab[..., 1], lab[..., 2])
    yel = (ch > 0.1) & (hue > 88) & (hue < 104) & (lab[..., 0] > 0.8)  # bright only: olive moss stays green
    lab[yel, 1], lab[yel, 2] = ch[yel] * np.cos(np.radians(84)), ch[yel] * np.sin(np.radians(84))
    idx = nearest(lab, pal_lab)  # full-res palette map
    greys = np.flatnonzero(np.hypot(pal_lab[:, 1], pal_lab[:, 2]) < GREY_CHROMA)
    neutral = (ch < GREY_CHROMA) & (hue > -10) & (hue < 110)  # warm near-neutrals only; cool ones map freely
    idx[neutral] = greys[nearest(lab[neutral], pal_lab[greys])]
    H, W = idx.shape
    cx = np.clip(np.searchsorted(xs, np.arange(W), side="right") - 1, 0, len(xs) - 2)
    cy = np.clip(np.searchsorted(ys, np.arange(H), side="right") - 1, 0, len(ys) - 2)
    nw, nh = len(xs) - 1, len(ys) - 1
    cell = (cy[:, None] * nw + cx[None, :]).ravel()
    # centre weighting: pixels in the inner half of a cell count double
    fx = (np.arange(W) - xs[cx]) / np.maximum(xs[cx + 1] - xs[cx], 1)
    fy = (np.arange(H) - ys[cy]) / np.maximum(ys[cy + 1] - ys[cy], 1)
    wgt = (1 + (np.abs(fy[:, None] - .5) < .25) * (np.abs(fx[None, :] - .5) < .25)).ravel().astype(np.float32)
    P, n = len(pal), nw * nh
    hist = np.bincount(cell * P + idx.ravel(), wgt, n * P).reshape(n, P)
    out = hist.argmax(1)
    # line-art bias: a dark colour covering 30%+ of a cell beats a lighter majority (keeps eyes, outlines)
    share = hist / np.maximum(hist.sum(1, keepdims=True), 1e-9)
    Lp = pal_lab[:, 0]
    dark = np.where(share >= 0.3, Lp[None, :], np.inf).argmin(1)
    out = np.where(Lp[dark] < Lp[out] - 0.2, dark, out)
    cnt = np.bincount(cell, None, n)[:, None]
    mean = np.stack([np.bincount(cell, lab[..., i].ravel(), n) for i in range(3)], 1) / cnt
    var = np.stack([np.bincount(cell, lab[..., i].ravel() ** 2, n) for i in range(3)], 1) / cnt - mean ** 2
    flat = var.sum(1) < 0.0012
    out = out.reshape(nh, nw)
    out = cleanup(out, pal_lab, np.ones((nh, nw), bool))
    if dither > 0:
        two = nearest(mean, pal_lab, 2)
        a, b = pal_lab[two[:, 0]], pal_lab[two[:, 1]]
        ab = b - a
        t = np.clip(((mean - a) * ab).sum(1) / np.maximum((ab ** 2).sum(1), 1e-9), 0, 1) * dither
        # only between neighbours on one ramp: close in lightness steps, same hue family
        hue = lambda c: np.arctan2(c[:, 2], c[:, 1])
        dh = np.abs((hue(a) - hue(b) + np.pi) % (2 * np.pi) - np.pi)
        chroma = np.minimum(np.hypot(a[:, 1], a[:, 2]), np.hypot(b[:, 1], b[:, 2]))
        ramp = (np.sqrt((ab ** 2).sum(1)) < 0.12) & ((dh < 0.5) | (chroma < 0.03))
        t = np.where((t > 0.2) & (t < 0.8 * dither + 1e-9), t, np.round(t))  # dither only mid-transition
        thr = np.tile(BAYER4, (nh // 4 + 1, nw // 4 + 1))[:nh, :nw].ravel()
        d = np.where(thr < t, two[:, 1], two[:, 0])
        use = (flat & ramp).reshape(nh, nw)
        out = np.where(use, d.reshape(nh, nw), out)
    a = None
    if alpha is not None:
        a = np.bincount(cell, (alpha > 127).ravel().astype(np.float32), n).reshape(nh, nw) / cnt.reshape(nh, nw) > 0.5
    return out, a


def cleanup(idx, pal_lab, mask, tol=0.16, passes=2):
    """Speckle removal toward clean clusters: a pixel that has at most one same-coloured pixel among its
    8 neighbours, while 5+ neighbours share another colour that is close to it, takes that colour.
    The distance guard keeps deliberate outlines; a lone pixel surrounded by one other colour is folded in
    unless it is a bright glint."""
    h, w = idx.shape
    for _ in range(passes):
        p = np.pad(idx, 1, mode="edge")
        stack = np.stack([p[dy:dy + h, dx:dx + w] for dy in range(3) for dx in range(3) if (dy, dx) != (1, 1)], -1)
        same = (stack == idx[..., None]).sum(-1)
        votes = (stack[..., None] == stack[..., None, :]).sum(-1)
        k = votes.argmax(-1)
        dom = np.take_along_axis(stack, k[..., None], -1)[..., 0]
        domn = np.take_along_axis(votes, k[..., None], -1)[..., 0]
        close = np.sqrt(((pal_lab[idx] - pal_lab[dom]) ** 2).sum(-1)) < tol
        dist = np.sqrt(((pal_lab[idx] - pal_lab[dom]) ** 2).sum(-1))
        speck = (same == 0) & (domn >= 6) & (dist < 0.3) & (pal_lab[idx][..., 0] < 0.8)  # lone off-hue pixel, not a glint
        idx = np.where(mask & (((same <= 1) & (domn >= 5) & close) | speck), dom, idx)
    return idx


def outline(rgba, pal):
    """1px outline in the palette's darkest colour around opaque sprite pixels."""
    a = rgba[..., 3] > 0
    p = np.pad(a, 1)
    ring = ~a & (p[:-2, 1:-1] | p[2:, 1:-1] | p[1:-1, :-2] | p[1:-1, 2:])
    dark = pal[oklab(pal)[:, 0].argmin()]
    rgba[ring] = (*dark, 255)
    return rgba


# ---------------------------------------------------------------- fit

FIT_MARGIN = (3, 3, 2)  # sides, top, bottom: native pixels kept empty around a sprite


def fit_grid(im, alpha, native, fill=0.85):
    """Cell edges for a generated sprite. The generator draws on its own pixel grid, which varies per image
    (8-12 px cells seen). When that grid puts the subject at `fill`-100% of the free canvas height it is used as is,
    so every pixel stays crisp; otherwise the subject is resampled to fill the free height."""
    W, H = native
    aw, ah = W - 2 * FIT_MARGIN[0], H - FIT_MARGIN[1] - FIT_MARGIN[2]
    ys_, xs_ = np.nonzero(alpha)
    l, r, t, b = xs_.min(), xs_.max() + 1, ys_.min(), ys_.max() + 1
    gx, gy = detect_grid(im)
    c = float(np.median(np.diff(gx)))
    if (b - t) / c <= ah and (r - l) / c <= aw and (b - t) / c >= fill * ah:
        l, t = gx[gx <= l].max(initial=0), gy[gy <= t].max(initial=0)  # snap to the generator's grid
        how = f"native grid {c:.0f}px"
    else:
        c = max((b - t) / ah, (r - l) / aw)
        how = f"resampled {c:.1f}px cells"
    nx, ny = int(np.ceil((r - l) / c)), int(np.ceil((b - t) / c))
    xs = np.minimum(np.round(np.arange(nx + 1) * c), im.width - l).astype(int)
    ys = np.minimum(np.round(np.arange(ny + 1) * c), im.height - t).astype(int)
    xs, ys = np.unique(xs), np.unique(ys)
    box = (int(l), int(t), int(l + xs[-1]), int(t + ys[-1]))
    return im.crop(box), alpha[box[1]:box[3], box[0]:box[2]], xs, ys, how


# ---------------------------------------------------------------- process

def process(preset, raw, out, native=None, scale=None, dither=None, line=False):
    cfg = PRESETS[preset]
    pal = load_palette(exclude=cfg.get("exclude", ()))
    src = Image.open(raw)
    im = src.convert("RGB")
    native_override = native is not None or scale is not None
    native = native or cfg["native"]
    alpha = None
    if cfg["alpha"]:
        if "A" in src.getbands():  # already transparent (existing sprite / logo)
            alpha = np.asarray(src.getchannel("A"))
        else:  # generated on flat magenta: key it out
            d = np.sqrt(((oklab(np.asarray(im)) - oklab(np.array(KEY, np.uint8))) ** 2).sum(-1))
            key = d < 0.18
            near = np.asarray(Image.fromarray(key).filter(ImageFilter.MaxFilter(5)))
            key |= near & (d < 0.32)  # anti-aliased magenta fringe around the subject
            alpha = np.where(key, 0, 255).astype(np.uint8)
    fit = None
    if native == "auto":
        xs, ys = detect_grid(im)
    elif cfg["alpha"] and not native_override and "A" not in src.getbands():
        im, alpha, xs, ys, fit = fit_grid(im, alpha, native, cfg.get("fill", 0.85))
    else:
        aspect = native[0] / native[1]
        w, h = im.size
        nw = round(h * aspect) if w / h > aspect else w
        nh = h if w / h > aspect else round(w / aspect)
        l, t = (w - nw) // 2, (h - nh) // 2
        im = im.crop((l, t, l + nw, t + nh))
        if alpha is not None:
            alpha = alpha[t:t + nh, l:l + nw]
        xs = np.round(np.linspace(0, nw, native[0] + 1)).astype(int)
        ys = np.round(np.linspace(0, nh, native[1] + 1)).astype(int)
    rgb = np.asarray(im.filter(ImageFilter.MedianFilter(3)))  # strip generator grain before mapping
    if alpha is not None:
        rgb = np.where(alpha[..., None] > 0, rgb, 0).astype(np.uint8)
    idx, a = downsample(rgb, alpha, xs, ys, pal, cfg["dither"] if dither is None else dither)
    px = pal[idx]
    if a is not None:
        px = np.dstack([px, np.where(a, 255, 0).astype(np.uint8)])
        if line:
            px = outline(px, pal)
    small = Image.fromarray(px)
    if fit:
        W, H = native
        box = small.getbbox() or (0, 0, 1, 1)
        small = small.crop(box)
        canvas = Image.new("RGBA", (W, H))
        canvas.paste(small, ((W - small.width) // 2, H - FIT_MARGIN[2] - small.height))
        small = canvas
        print(f"  fit: {fit}, subject {box[2] - box[0]}x{box[3] - box[1]} in {W}x{H}")
    out = Path(out)
    out.parent.mkdir(parents=True, exist_ok=True)
    small.save(out.with_suffix(".native.png"))
    s = scale or cfg["scale"]
    big = small.resize((small.width * s, small.height * s), Image.NEAREST)
    if cfg.get("canvas") and not native_override and big.size != cfg["canvas"]:  # bottom-anchored pad
        W, H = cfg["canvas"]
        padded = Image.new(big.mode, (W, H))
        padded.paste(big, ((W - big.width) // 2, H - big.height))
        big = padded
    big.save(out)
    print(f"{out}  native {small.width}x{small.height} x{s}  colours {len(np.unique(idx[a] if a is not None else idx))}/{len(pal)}")
    return out


# ---------------------------------------------------------------- generate

def gen_one(preset, scene, out, refs, effort, style_refs=()):
    cfg = PRESETS[preset]
    aspect = "square" if cfg["native"][0] == cfg["native"][1] else (
        "landscape" if cfg["native"][0] > cfg["native"][1] else "portrait")
    style = STYLE.format(brief=cfg["brief"]) + (SPRITE_BG if cfg["alpha"] else "")
    if refs:
        style += "\n\n" + IDENTITY.format(n=len(refs))
    if style_refs:
        style += "\n\n" + STYLE_REF.format(n=len(style_refs))
    prompt = (f"Use your image generation tool at its HIGHEST quality setting to create exactly ONE image, "
              f"{aspect} orientation. Before generating, think carefully about composition, lighting and pixel "
              f"consistency, and write the most precise image prompt you can from the brief below.\n\n{style}\n\n"
              f"SCENE: {scene}\n\nWhen the image is generated, copy the generated PNG file unchanged (do not "
              f"resize, crop or edit it) to {out} . Do not create or modify any other file. Reply with just the saved path.")
    args = ["codex", "exec", "-c", f"model_reasoning_effort={effort}", "--skip-git-repo-check",
            "-s", "workspace-write", "-C", str(ROOT), "--add-dir", str(Path(out).parent)]
    for r in [*refs, *style_refs]:
        args += ["-i", str(Path(r).resolve())]
    t = time.time()
    log = Path(out).with_suffix(".log")
    with open(log, "w") as f:
        subprocess.run(args, input=prompt, text=True, stdout=f, stderr=subprocess.STDOUT, timeout=1200)
    ok = Path(out).exists()
    print(f"{out} {'ok' if ok else 'FAIL (see ' + str(log) + ')'} {time.time() - t:.0f}s", flush=True)
    return out if ok else None


def gen(preset, scene_file, rawdir, refs, n, effort, style_refs=()):
    scene = Path(scene_file).read_text().strip()
    rawdir = Path(rawdir).resolve()
    rawdir.mkdir(parents=True, exist_ok=True)
    stem = Path(scene_file).stem
    start = len(list(rawdir.glob(f"{stem}-*.png")))
    outs = [rawdir / f"{stem}-{start + i + 1:02d}.png" for i in range(n)]
    with ThreadPoolExecutor(n) as ex:
        return [o for o in ex.map(lambda o: gen_one(preset, scene, o, refs, effort, style_refs), outs) if o]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("cmd", choices=["run", "gen", "process"])
    ap.add_argument("preset", choices=PRESETS)
    ap.add_argument("src")
    ap.add_argument("out")
    ap.add_argument("--ref", action="append", default=[], help="identity reference: copy this character exactly")
    ap.add_argument("--style-ref", action="append", default=[], help="style/framing reference only")
    ap.add_argument("-n", type=int, default=4)
    ap.add_argument("--effort", default=os.environ.get("EFFORT", "xhigh"))
    ap.add_argument("--native", help="WxH, or 'auto' to keep the generator's detected grid")
    ap.add_argument("--scale", type=int)
    ap.add_argument("--dither", type=float)
    ap.add_argument("--outline", action="store_true")
    a = ap.parse_args()
    native = None if not a.native else "auto" if a.native == "auto" else tuple(map(int, a.native.split("x")))
    if a.cmd == "process":
        process(a.preset, a.src, a.out, native, a.scale, a.dither, a.outline)
    elif a.cmd == "gen":
        gen(a.preset, a.src, a.out, a.ref, a.n, a.effort, a.style_ref)
    else:
        out = Path(a.out)
        for raw in gen(a.preset, a.src, out.parent / "raw", a.ref, a.n, a.effort, a.style_ref):
            process(a.preset, raw, out.parent / f"{out.stem}-{raw.stem.split('-')[-1]}.png",
                    native, a.scale, a.dither, a.outline)


if __name__ == "__main__":
    sys.exit(main())
