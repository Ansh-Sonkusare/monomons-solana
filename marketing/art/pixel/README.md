# Pixel pipeline

One command turns a scene brief plus reference art into true pixel art: one pixel grid, one palette.

```
generate (Codex, xhigh) -> recover grid -> downscale to native -> map to palette -> clean up -> nearest-neighbour upscale
```

## Setup

```sh
cd marketing/art/pixel && uv sync      # Pillow, NumPy, proper-pixel-art (OpenCV)
```

Generation needs the `codex` CLI logged in. LibreSprite 1.3 (`/Applications/libresprite.app`) is installed for hand
touch-ups of the `*.native.png` files: open, edit at 1:1, save, then re-upscale with `--native` set to the file's size.

## Use

```sh
# generate N candidates and process each one -> out/hero-NN.png + out/hero-NN.native.png
uv run pixel.py run hero scenes/my-hero.txt out/hero.png --ref ../../../app/public/heroes/kael.png -n 4

# or split the two halves
uv run pixel.py gen     scene scenes/sneak-v3-a.txt raw --ref a.png --ref b.png -n 4
uv run pixel.py process scene raw/sneak-v3-a-01.png out/a.png [--native 576x360|auto] [--dither 0.5] [--outline]

# brand a scene as the 2880x1800 sneak-peek banner (out/sneak-v3-*.native.png are the v3 sources)
uv run banner.py out/sneak-v3-a.native.png ../../sneak/sneak-peek-v3-a.png

uv run test_pixel.py                     # invariant check
```

| Preset   | Native  | Upscale | Output    | Background                                 |
|----------|---------|---------|-----------|--------------------------------------------|
| scene    | 576x360 | x5      | 2880x1800 | opaque                                     |
| card     | 300x300 | x4      | 1200x1200 | opaque                                     |
| hero     | 105x157 | x4      | 420x630   | magenta keyed out; 2px top pad to 630      |
| creature | 96x96   | x4      | 384x384   | generated on flat magenta, keyed out       |
| monster  | 128x128 | x2      | 256x256   | generated on flat magenta, keyed out       |
| logo     | 120x40  | x6      | 720x240   | keeps the source alpha (banner: 168x56 x5) |

Override any preset with `--native WxH --scale N`. `--native auto` keeps the grid that proper-pixel-art detects
in the image (use it when the generator already drew clean pixels).

Sprite presets (hero, creature, monster) fit the subject instead of centre-cropping: the generator's own grid is
kept when it already puts the subject at 85-100% of the free height, otherwise the subject is resampled to fill it,
with a 3px margin on the sides and top and 2px at the bottom. Near-neutral colours map only onto Apollo's grey ramp,
so steel, fur and white hair never go brown, and a dark colour covering 30% of a cell wins it, which keeps eyes and
outlines.

`--ref` is the IDENTITY reference (copy this character exactly); `--style-ref` is style and framing only.

## Roster redo

```sh
uv run redo.py status                    # queue: candidates per sprite, which are shipped
uv run redo.py gen [name...] --cap 12    # resumable; skips sprites that have candidates, stops on a usage limit
uv run redo.py ship seravine 03          # app file -> old/, out/redo/seravine-03.png -> app
uv run roster.py out/roster-x.png a.png b.png --h 315   # contact sheet on the app's dark background
```

Identity is the sprite's pre-redo art, style is `app/public/heroes/brannoc.png`. Briefs: `scenes/redo/<name>.txt`.

## Palette

`apollo.hex`: [Apollo](https://lospec.com/palette-list/apollo) by AdamCYounis, 46 colours. It was picked for its
hue-shifted ramps: a deep blue-black, a crimson-to-amber ramp, an antique gold ramp, skin, moss green, teal and violet.
Every preset maps onto it, so heroes, monsters, cards and banners read as one set. Do not swap it per asset.

## How the processing works

- **Grid.** The image is centre-cropped to the native aspect ratio and cut into native cells. With `--native auto`,
  the cells come from the proper-pixel-art mesh, so the generator's own pixel grid is recovered. That works for
  clean sprites. Generated scenes mix pixel sizes (the environment draws at ~5.5px, faces at ~2.7px), so scenes use a
  fixed native size instead.
- **Colour.** Each source pixel is mapped to the nearest palette colour in OKLab. Each cell takes the dominant colour
  of its centre-weighted pixels, which keeps outlines and glints crisp where averaging would blur them.
- **Grain.** A 3x3 median runs on the raw first, which strips generator grain before mapping.
- **Cleanup.** A pixel with at most one same-coloured neighbour, sitting among 5+ pixels of a close colour, joins
  that cluster. Lone off-hue pixels are folded in too, but bright glints are kept. This turns speckle into clusters.
- **Dither (`--dither`, off by default).** Flat cells take their mean colour, Bayer-dithered between two same-hue ramp
  neighbours, and only mid-transition. Off by default because on generated art it read as a screen door.
- **Scenes drop Apollo's two pinks** (`PINKS`). Generated stained glass and violet steel otherwise go magenta.
- **Upscale.** Nearest-neighbour by an integer factor. `*.native.png` is the 1:1 asset to edit or ship.

## Timing

Measured on the sneak-peek banner: one Codex xhigh generation takes 3.5 to 5.5 minutes, and `-n 4` runs in parallel,
so a batch of 4 candidates takes about 5 minutes. Processing and banner composition take about 2 seconds per image.
The v3 banners took 3 rounds (8 + 8 + 4 candidates, each round fed the best previous draft back as a composition
reference), so about 20 minutes of generation plus review time.
