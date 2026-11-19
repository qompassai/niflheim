#!/usr/bin/env python3
"""Generate the F1C1 chamber-battle monster sheets deterministically.

Chamber Battle Programme v2.1 (PROGRAMME.md §13.3): the two
Floor 1 Chamber 1 monsters as drawn creatures, on the game's
established art route — flat PIL shapes in the token palette
(tools/gen_assets.py), one sheet per monster, consumed through
the contracts in src/sprites.rs. The swap to final art later is
a file replacement, not a code change.

Layout (must match src/sprites.rs MONSTER_* constants):
  cell 96x128; 2 columns (idle frames), 1 row. Sheet 192x128.
  Frame 1 settles one pixel down, on the Oathwarden contract.

The Second Holder: broad and hunched, both hands gripping the
long saw that was given to another — bulk low in the frame.
The Tallier's Echo: gaunt and upright, tally stick raised, and
its own translucent double standing offset behind it — a copy
that counts itself twice. The silhouettes are unlike on
purpose: hunch and weight against height and doubling.
"""
import os
import sys

from PIL import Image, ImageDraw

CELL_W, CELL_H = 96, 128
COLS, ROWS = 2, 1

# The token palette (tools/gen_assets.py).
SLATE = (38, 52, 74, 255)
SLATE_LIGHT = (52, 70, 98, 255)
HOOD = (30, 40, 58, 255)
FACE = (216, 188, 160, 255)
TALLY_RED = (184, 41, 33, 255)
IRON = (24, 24, 28, 255)
STEEL = (196, 204, 214, 255)
STEEL_DARK = (120, 128, 140, 255)
PAPER = (232, 226, 208, 255)
ROBE = (104, 98, 88, 255)
ROBE_LIGHT = (128, 120, 106, 255)
WOOD = (122, 90, 58, 255)
ECHO_PALE = (216, 210, 192, 120)
ECHO_EYE = (60, 58, 50, 150)
ECHO_FACE = (226, 214, 196, 255)


def draw_holder(d: ImageDraw.ImageDraw, dy: int, saw_dip: int) -> None:
    """The Second Holder, in one 96x128 cell at vertical offset dy."""
    # Cloak: broad hunched mass, widest at the base.
    d.polygon(
        [(48, 26 + dy), (18, 58 + dy), (12, 118 + dy), (84, 118 + dy), (78, 58 + dy)],
        fill=SLATE,
    )
    d.polygon(
        [(48, 26 + dy), (30, 60 + dy), (26, 118 + dy), (70, 118 + dy), (66, 60 + dy)],
        fill=SLATE_LIGHT,
    )
    # Hood sunk between the shoulders; the face in its shadow.
    d.ellipse([32, 16 + dy, 64, 46 + dy], fill=HOOD)
    d.ellipse([39, 26 + dy, 57, 43 + dy], fill=FACE)
    d.point(
        [(44, 34 + dy), (45, 34 + dy), (51, 34 + dy), (52, 34 + dy)],
        fill=(20, 20, 26, 255),
    )
    # Tally-red sash across the torso.
    d.line([(24, 66 + dy), (66, 88 + dy)], fill=TALLY_RED, width=4)
    # Both arms forward and down to the one grip.
    d.line([(26, 56 + dy), (44, 82 + dy)], fill=SLATE, width=9)
    d.line([(70, 56 + dy), (52, 82 + dy)], fill=SLATE, width=9)
    d.ellipse([42, 78 + dy, 54, 88 + dy], fill=FACE)
    # The saw: a long blade out of the grip, teeth down, tip low.
    tip = (90, 108 + saw_dip + dy)
    d.polygon([(50, 84 + dy), tip, (86, 96 + saw_dip + dy), (50, 92 + dy)], fill=STEEL)
    d.line([(50, 84 + dy), tip], fill=STEEL_DARK, width=2)
    for i in range(7):
        tx = 56 + i * 5
        ty = 92 + dy + int((saw_dip + 12) * (i / 7.0))
        d.line([(tx, ty), (tx + 2, ty + 4)], fill=STEEL_DARK, width=1)
    # The grip itself: dark iron over the hands.
    d.rectangle([44, 80 + dy, 54, 90 + dy], fill=IRON)
    # Boots under the hem.
    d.rectangle([26, 117 + dy, 40, 124 + dy], fill=IRON)
    d.rectangle([56, 117 + dy, 70, 124 + dy], fill=IRON)


def draw_echo_figure(d: ImageDraw.ImageDraw, ox: int, dy: int, ghost: bool) -> None:
    """One Tallier figure at horizontal offset ox. The ghost pass
    draws the translucent double: robe and head only, dimmer."""
    robe = ECHO_PALE if ghost else ROBE
    robe_light = ECHO_PALE if ghost else ROBE_LIGHT
    face = ECHO_PALE if ghost else ECHO_FACE
    # Robe: tall, narrow, straight to the hem.
    d.polygon(
        [(48 + ox, 30 + dy), (34 + ox, 52 + dy), (32 + ox, 120 + dy),
         (64 + ox, 120 + dy), (62 + ox, 52 + dy)],
        fill=robe,
    )
    d.polygon(
        [(48 + ox, 30 + dy), (41 + ox, 54 + dy), (40 + ox, 120 + dy),
         (56 + ox, 120 + dy), (55 + ox, 54 + dy)],
        fill=robe_light,
    )
    # Head: high, gaunt, deep-set eyes.
    d.ellipse([38 + ox, 6 + dy, 58 + ox, 30 + dy], fill=face)
    if ghost:
        d.point(
            [(43 + ox, 18 + dy), (44 + ox, 18 + dy), (51 + ox, 18 + dy), (52 + ox, 18 + dy)],
            fill=ECHO_EYE,
        )
    if not ghost:
        d.point(
            [(43 + ox, 18 + dy), (44 + ox, 18 + dy), (51 + ox, 18 + dy), (52 + ox, 18 + dy)],
            fill=(20, 20, 26, 255),
        )
        # The tally band: three red strokes counted across the chest.
        for i in range(3):
            x = 41 + ox + i * 6
            d.line([(x, 58 + dy), (x, 68 + dy)], fill=TALLY_RED, width=2)
        # Raised arm with the tally stick, upright.
        d.line([(60 + ox, 54 + dy), (70 + ox, 30 + dy)], fill=ROBE_LIGHT, width=6)
        d.ellipse([67 + ox, 26 + dy, 75 + ox, 34 + dy], fill=ECHO_FACE)
        d.line([(71 + ox, 12 + dy), (71 + ox, 66 + dy)], fill=WOOD, width=4)
        for i in range(4):
            y = 22 + dy + i * 10
            d.line([(71 + ox, y), (76 + ox, y)], fill=TALLY_RED, width=2)
        # The long hanging arm and its ledger tablet.
        d.line([(36 + ox, 54 + dy), (28 + ox, 88 + dy)], fill=ROBE, width=6)
        d.rectangle([20 + ox, 86 + dy, 34 + ox, 102 + dy], fill=PAPER)
        d.rectangle([20 + ox, 86 + dy, 34 + ox, 102 + dy], outline=IRON, width=1)
        # Thin feet.
        d.rectangle([38 + ox, 119 + dy, 46 + ox, 125 + dy], fill=IRON)
        d.rectangle([51 + ox, 119 + dy, 59 + ox, 125 + dy], fill=IRON)


def make_sheet(draw_frame) -> Image.Image:
    sheet = Image.new("RGBA", (CELL_W * COLS, CELL_H * ROWS), (0, 0, 0, 0))
    for frame in range(COLS):
        cell = Image.new("RGBA", (CELL_W, CELL_H), (0, 0, 0, 0))
        d = ImageDraw.Draw(cell)
        draw_frame(d, frame)
        sheet.paste(cell, (frame * CELL_W, 0))
    return sheet


def holder_frame(d: ImageDraw.ImageDraw, frame: int) -> None:
    if frame == 0:
        draw_holder(d, 0, 0)
    else:
        # Settled a pixel down; the saw's tip dips under the strain.
        draw_holder(d, 1, 2)


def echo_frame(d: ImageDraw.ImageDraw, frame: int) -> None:
    if frame == 0:
        draw_echo_figure(d, 15, -2, ghost=True)
        draw_echo_figure(d, -5, 0, ghost=False)
    else:
        # Settled a pixel down; the double drifts two further —
        # counting itself again.
        draw_echo_figure(d, 17, -1, ghost=True)
        draw_echo_figure(d, -5, 1, ghost=False)


def main() -> None:
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    make_sheet(holder_frame).save(os.path.join(out, "holder-sheet.png"))
    make_sheet(echo_frame).save(os.path.join(out, "echo-sheet.png"))
    print("monster sheets generated under", out)


if __name__ == "__main__":
    main()
