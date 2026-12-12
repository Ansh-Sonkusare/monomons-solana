#!/usr/bin/env bash
# usage: gen.sh <name> <attempt> <aspect> <scene-file> <ref>...
R=/Users/anshsonkusare/code/monomons-solana
S=/private/tmp/claude-501/s/888428342131/scratchpad/v2art
name=$1; att=$2; aspect=$3; scene=$(cat "$4"); shift 4
out=marketing/art/v2/base/raw/$name-a$att.png
args=(); for r in "$@"; do args+=(-i "$(cd "$(dirname "$r")" && pwd)/$(basename "$r")"); done
STYLE="Official marketing key art for Monomons, a gothic modern-retro pixel-art fantasy hero collector game. TRUE PIXEL ART: one single uniform crisp pixel grid across the entire image, every pixel the same size, as if hand-drawn on a canvas about 400 pixels wide and scaled up with nearest-neighbour. Clean hand-placed pixels and clusters, clear 1-pixel dark outlines on characters, minimal controlled dithering, no blur, no painterly mush, no photographic noise, no mixed resolutions. Limited palette of roughly 32 colours: midnight blue-black, deep crimson, antique gold and warm candlelight, plus each hero's element colour used only as a small accent. RESTRAINED LIGHTING: one key light plus one rim light, deep calm shadows; most of the frame is dark and quiet; only the focal point is bright. Nothing else glows. No particle storms, no swirling energy ribbons, no sparkles everywhere. Strong readable silhouettes separated from a simple, uncluttered background with large calm dark areas and few props. Cinematic composition with ONE clear focal point, polished like the official key art of a premium indie game (Steam capsule quality). STRICTLY NO text, letters, numbers, runes, glyphs, sigils, magic circles, floor symbols, stars, icons, UI, card frames, borders, logos or watermarks anywhere in the image. Every hero must match the attached reference art EXACTLY: same face, skin tone, hair colour and style, outfit design and colours, weapon; do not redesign, recolour or restyle them. These are original characters: do not make anyone resemble a character from any existing game, film or franchise."
PROMPT="Use your image generation tool at its HIGHEST quality setting to create exactly ONE image, $aspect orientation. Before generating, think carefully about composition, lighting and pixel consistency, and write the most precise image prompt you can from the brief below.

$STYLE

SCENE: $scene

When the image is generated, copy the generated PNG file unchanged (do not resize, crop or edit it) to $out . Do not create or modify any other file. Reply with just the saved path."
cd $R && printf '%s' "$PROMPT" | timeout 900 codex exec -c model_reasoning_effort="${EFFORT:-xhigh}" --skip-git-repo-check -s workspace-write -C $R "${args[@]}" > $S/logs/$name-a$att.log 2>&1
echo "$name-a$att $([ -f $R/$out ] && echo ok || echo FAIL)"
