#!/usr/bin/env python3
"""Makes the two fonts that come with every game, in crates/lindworm-player/fonts.

Pixel.ttf is Ark Pixel 12px with more signs, which are drawn below. Smooth.ttf is Inter in
one weight, with signs from Noto Sans Symbols. Both are cut down to the alphabets and signs
that games need. All three fonts have the SIL Open Font License.

It needs `pip install fonttools`, and a folder with these files:

- ark-pixel-12px-proportional-latin.ttf, from https://github.com/TakWolf/ark-pixel-font
- NotoSansSymbols.ttf and NotoSansSymbols2.ttf, from https://github.com/google/fonts

    python3 tools/make-fonts.py path/to/folder
"""

import re
import sys
from pathlib import Path

from fontTools import subset
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

ROOT = Path(__file__).resolve().parent.parent
FONTS = ROOT / "crates/lindworm-player/fonts"
INTER = ROOT / "crates/lindworm-ui/fonts/Inter.ttf"

LETTERS = [
    *range(0x20, 0x7F),
    *range(0xA0, 0x250),  # Latin
    *range(0x2C6, 0x2DE),  # Accents that stand alone
    *range(0x300, 0x30D),  # Accents that go onto the letter before
    *range(0x370, 0x530),  # Greek and Cyrillic
    *range(0x1E00, 0x1F00),  # Latin, such as Vietnamese
]
SIGNS = [
    *range(0x2010, 0x2060),  # Dashes, quotes, dots
    *range(0x2070, 0x20C1),  # Small numbers, money
    *range(0x2100, 0x2300),  # Numero, fractions, arrows, math
    *range(0x2500, 0x2800),  # Lines, blocks, stars, hearts, checks
    *range(0x2B00, 0x2B60),  # Thick arrows
]
# What Inter lacks and games like to use.
FROM_NOTO = "☀☁☂☃☎☠☢☣☮☯☹☺☻☼♀♂♔♕♖♗♘♙♚♛♜♝♞♟♠♡♢♣♤♥♦♧♩♪♫♬♭♯♲♻⚀⚁⚂⚃⚄⚅⚐⚑⚒⚓⚔⚖⚗⚙⚛⚠⚡⚰✂✈✉✌✎✓✔✕✖✗✘✚✦✧★☆✪❄❤➜"

# The size of one pixel of Ark Pixel.
PIXEL = 100
# From top to bottom. The last row stands on the line, or all rows from the first with a
# `_` on hang below it.
DRAWN = {
    "€": "..###/.#..#/#..../###../#..../###../#..../.#..#/..###",
    "₤": "..##./.#..#/.#.../###../.#.../###../.#.../#..../#####",
    "₩": "#...#/#...#/#...#/#####/#.#.#/#####/#.#.#/##.##/#...#",
    "₪": "###..#/#..#.#/#..#.#/#.##.#/#.##.#/#.##.#/#.#..#/#.#..#/#..###",
    "₫": "...#./..###/...#./.####/#..#./#..#./.###./...../#####",
    "₱": "###../#..#./#####/#..#./#####/###../#..../#..../#....",
    "₴": ".###./#...#/....#/#####/..#../#####/#..../#...#/.###.",
    "₹": "#####/..#../...#./#####/...#./..#../##.../..#../...#.",
    "₺": ".#.../.#.#./.##../##.#./.##../##..#/.#..#/.#.#./.##..",
    "₽": ".###./.#..#/.#..#/.#..#/.###./####./.#.../####./.#...",
    "₿": ".#.#./####./.#..#/.#..#/.###./.#..#/.#..#/####./.#.#.",
    "‹": "..#/.#./#../.#./..#/.../...",
    "›": "#../.#./..#/.#./#../.../...",
    "‼": "#.#/#.#/#.#/#.#/#.#/#.#/#.#/.../#.#",
    "‽": ".###./#...#/#.#.#/..##./..#../..#../..#../...../..#..",
    "⁄": "....#/....#/...#./...#./..#../.#.../.#.../#..../#....",
    "∀": "#...#/#...#/#...#/#####/#...#/.#.#./.#.#./..#../..#..",
    "∂": ".##../...#./....#/.####/#...#/#...#/#...#/#...#/.###.",
    "∅": "....#/.###./#..##/#.#.#/#.#.#/#.#.#/##..#/.###./#....",
    "∆": "...#.../...#.../..#.#../..#.#../.#...#./.#...#./#.....#/#.....#/#######",
    "∈": ".####/#..../#..../#####/#..../#..../.####/...../.....",
    "∏": "#######/.#...#./.#...#./.#...#./.#...#./.#...#./.#...#./.#...#./.#...#.",
    "∑": "#####/#...#/.#.../..#../...#./..#../.#.../#...#/#####",
    "−": "#####/...../...../...../.....",
    "√": "....###/....#../....#../....#../#..#.../.#.#.../.#.#.../..#..../..#....",
    "∞": ".##.##./#..#..#/#..#..#/#..#..#/.##.##./......./.......",
    "∫": "..##/.#../.#../.#../.#../.#../.#../.#../##..",
    "≈": ".#..#/#.##./...../.#..#/#.##./...../.....",
    "≠": "....#/#####/..#../#####/#..../...../.....",
    "≤": "...##/.##../#..../.##../...##/...../#####",
    "≥": "##.../..##./....#/..##./##.../...../#####",
    "⚠": "....#..../....#..../...#.#.../...###.../..#.#.#../..#.#.#../.#.....#./.#..#..#./#########",
    "⚡": "...##/..##./..##./.##../#####/..##./..#../.##../.#...",
    "✓": "......#/.....##/....##./#..##../####.../.##..../......./.......",
    "✕": "#.....#/.#...#./..#.#../...#.../..#.#../.#...#./#.....#/.......",
    "✗": "##...##/.##.##./..###../..###../.##.##./##...##/......./.......",
    "✦": "...#.../...#.../..###../#######/..###../...#.../...#.../.......",
    "Ђ": "#####../.#...../.#...../.####../.#...#./.#...#./.#...#./.#...#./....##.",
    "Ћ": "#####../.#...../.#...../.####../.#...#./.#...#./.#...#./.#...#./.#...#.",
    "Љ": ".####.../.#..#.../.#..#.../.#..###./.#..#..#/.#..#..#/.#..#..#/.#..#..#/#...###.",
    "Њ": "#...#.../#...#.../#...#.../#...###./#####..#/#...#..#/#...#..#/#...#..#/#...###.",
    "ђ": ".#.../####./.#.../.###./.#..#/.#..#/.#..#/.#..#/.#..#/_...#/..##.",
    "љ": ".###.../.#.#.../.#.###./.#.#..#/.#.#..#/#..###.",
    "њ": "#..#.../#..#.../#..###./####..#/#..#..#/#..###.",
}
SAME = {"✔": "✓", "✘": "✗", "❤": "♥", "✖": "✕"}


def parts_of(font, codes):
    """Keeps these letters, and of all rules only the distances between them."""
    options = subset.Options()
    options.layout_features = ["kern", "mark", "mkmk", "ccmp"]
    options.hinting = False
    options.notdef_outline = True
    options.name_IDs = [0, 1, 2, 13, 14]
    options.drop_tables += ["vhea", "vmtx"]
    tool = subset.Subsetter(options)
    tool.populate(unicodes=codes)
    tool.subset(font)


def renamed(font, name):
    for record in font["name"].names:
        if record.nameID == 1:
            record.string = name
    return font


def add_letter(font, letter, glyph, width):
    name = f"uni{ord(letter):04X}"
    if name not in font.getGlyphOrder():
        font.setGlyphOrder([*font.getGlyphOrder(), name])
    font["glyf"].glyphs[name] = glyph
    font["hmtx"].metrics[name] = (width, getattr(glyph, "xMin", 0))
    for table in font["cmap"].tables:
        if table.isUnicode():
            table.cmap[ord(letter)] = name


def drawn(rows, pixel):
    """A bar for each `#`, or for several next to each other."""
    rows = rows.split("/")
    hanging = next((len(rows) - index for index, row in enumerate(rows) if "_" in row), 0)
    pen = TTGlyphPen(None)
    for index, row in enumerate(rows):
        bottom = (len(rows) - 1 - index - hanging) * pixel
        top = bottom + pixel
        for bar in re.finditer("#+", row):
            left, right = bar.start() * pixel, bar.end() * pixel
            pen.moveTo((left, bottom))
            for corner in [(left, top), (right, top), (right, bottom)]:
                pen.lineTo(corner)
            pen.closePath()
    return pen.glyph(), (max(map(len, rows)) + 1) * pixel


def make_pixel(source):
    font = TTFont(source / "ark-pixel-12px-proportional-latin.ttf")
    parts_of(font, LETTERS + SIGNS)
    glyphs = font["glyf"]
    for letter, rows in DRAWN.items():
        glyph, width = drawn(rows, PIXEL)
        glyph.recalcBounds(glyphs)
        add_letter(font, letter, glyph, width)
    for letter, other in SAME.items():
        for table in font["cmap"].tables:
            if table.isUnicode():
                table.cmap[ord(letter)] = table.cmap[ord(other)]
    # The space is as wide as a letter, which tears lines apart.
    font["hmtx"].metrics[font.getBestCmap()[0x20]] = (4 * PIXEL, 0)
    font["hmtx"].metrics[font.getBestCmap()[0xA0]] = (4 * PIXEL, 0)
    return renamed(font, "Lindworm Pixel")


def make_smooth(source):
    font = instantiateVariableFont(TTFont(INTER), {"wght": 500, "opsz": 18})
    # Numbers of one width, so that a clock does not tremble.
    names, order = dict(font.getBestCmap()), set(font.getGlyphOrder())
    for table in font["cmap"].tables:
        for digit in range(0x30, 0x3A) if table.isUnicode() else []:
            wide = f"{names[digit]}.tf"
            assert wide in order, wide
            table.cmap[digit] = wide
    parts_of(font, LETTERS + SIGNS)
    height = font["OS/2"].sCapHeight
    for letter in FROM_NOTO:
        if ord(letter) in font.getBestCmap():
            continue
        for name in ["NotoSansSymbols2.ttf", "NotoSansSymbols.ttf"]:
            other = TTFont(source / name)
            found = other.getBestCmap().get(ord(letter))
            if found:
                break
        else:
            sys.exit(f"no font has {letter}")
        if "fvar" in other:
            other = instantiateVariableFont(other, {"wght": 500})
        shape = DecomposingRecordingPen(other.getGlyphSet())
        other.getGlyphSet()[found].draw(shape)
        # As high as a capital and a little more, standing a little below the line.
        glyph = other["glyf"][found]
        scale = min(height * 1.15 / (glyph.yMax - glyph.yMin), height * 1.4 / (glyph.xMax - glyph.xMin))
        size = [(glyph.xMax - glyph.xMin) * scale, (glyph.yMax - glyph.yMin) * scale]
        gap = height * 0.08
        move = (gap - glyph.xMin * scale, (height - size[1]) / 2 - glyph.yMin * scale)
        pen = TTGlyphPen(None)
        shape.replay(TransformPen(pen, (scale, 0, 0, scale, *move)))
        new = pen.glyph()
        new.coordinates.toInt()
        new.recalcBounds(font["glyf"])
        add_letter(font, letter, new, round(size[0] + 2 * gap))
    return renamed(font, "Lindworm Smooth")


def main():
    source = Path(sys.argv[1])
    for name, make in [("Pixel", make_pixel), ("Smooth", make_smooth)]:
        font = make(source)
        font["post"].formatType = 3
        path = FONTS / f"{name}.ttf"
        font.save(path)
        print(path.name, path.stat().st_size, "bytes,", len(TTFont(path).getBestCmap()), "letters")


main()
