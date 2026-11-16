#!/usr/bin/env python3
"""PLACEHOLDER delver sprite sheet — mechanically derived from token.png.

Scene R2 (animation first) needs a sprite sheet to prove the
cycle paths before the media lane's real sheet lands. This
script derives every frame from the Tier 1 token sprite by
purely mechanical transforms — translation (breath bob, stride
sway), horizontal mirroring (the second side facing), and a
uniform darkening (the turned-away facing). No frame is drawn
by hand and none of this is final art: the sheet is a
PLACEHOLDER, named so in the code that loads it, and the swap
to the real sheet is a file replacement, not a code change.

Layout (must match src/sprites.rs):
  cell 48x64; columns 0-1 idle, 2-5 walk; rows by facing:
  0 Down, 1 Left, 2 Right, 3 Up. Sheet 288x256.
"""
from PIL import Image

CELL_W, CELL_H = 48, 64
COLS, ROWS = 6, 4

# Walk stride: horizontal sway and vertical bob per walk frame.
WALK_OFFSETS = [(-2, 0), (0, -2), (2, 0), (0, -2)]
# Idle breath: the second frame settles one unit down.
IDLE_OFFSETS = [(0, 0), (0, 1)]


def place(sheet, base, col, row, offset):
    cell = Image.new("RGBA", (CELL_W, CELL_H), (0, 0, 0, 0))
    cell.paste(base, offset, base)
    sheet.paste(cell, (col * CELL_W, row * CELL_H))


def darken(img, factor):
    px = img.load()
    for y in range(img.height):
        for x in range(img.width):
            r, g, b, a = px[x, y]
            px[x, y] = (int(r * factor), int(g * factor), int(b * factor), a)
    return img


def main():
    token = Image.open("assets/art/token.png").convert("RGBA")
    assert token.size == (CELL_W, CELL_H), token.size
    sheet = Image.new("RGBA", (CELL_W * COLS, CELL_H * ROWS), (0, 0, 0, 0))
    facings = [
        token,  # Down: the token as it stands.
        token.transpose(Image.FLIP_LEFT_RIGHT),  # Left: mirrored.
        token,  # Right: the token's own side.
        darken(token.transpose(Image.FLIP_LEFT_RIGHT), 0.78),  # Up: turned away.
    ]
    for row, base in enumerate(facings):
        for col, off in enumerate(IDLE_OFFSETS):
            place(sheet, base, col, row, off)
        for i, off in enumerate(WALK_OFFSETS):
            place(sheet, base, 2 + i, row, off)
    sheet.save("assets/art/delver-sheet.png")
    print("wrote assets/art/delver-sheet.png", sheet.size)


if __name__ == "__main__":
    main()
