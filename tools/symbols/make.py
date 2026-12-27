"""Draws ui/fonts/Symbols.ttf, our own symbol font. Needs only Python: python tools/symbols/make.py
A new sign: a name with a code point in ui/icons.js, a drawing in signs.py, then run this."""
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE))
from font import UPM, build
from shapes import outline
from signs import KEEP, SIGNS, battery

UI = HERE.parents[1] / "ui"
EXTRA = {0xE90E: "dock"}  # used by number in settings.js


def codes():
    text = (UI / "icons.js").read_text("utf-8")
    table = text[text.index("export const I"):text.index("};")]
    return {name: int(code, 16) for name, code in re.findall(r"(\w+): 0x([0-9A-F]{4})", table)}


def battery_code(n, charging):
    """The same sums as battery() in icons.js."""
    if charging:
        return 0xEA93 if n == 10 else 0xE83E if n == 9 else 0xE85A + n
    return 0xE83F if n == 10 else 0xE850 + n


def glyph(shape, wide=100, keep=False):
    loops = outline(shape, wide)
    xs, ys = [p[0] for l in loops for p in l], [p[1] for l in loops for p in l]
    dx, dy = (0, 0) if keep else (wide / 2 - (min(xs) + max(xs)) / 2, 50 - (min(ys) + max(ys)) / 2)
    k = UPM / 100
    return round(wide * k), [[(round((x + dx) * k), round((100 - y - dy) * k)) for x, y in l] for l in loops]


def main():
    want = codes()
    missing = [n for n in want if n not in SIGNS]
    if missing:
        sys.exit("No drawing for: " + ", ".join(missing))
    made = {name: glyph(SIGNS[name], keep=name in KEEP) for name in want}
    glyphs = {code: made[name] for name, code in want.items()}
    glyphs.update({code: made[name] for code, name in EXTRA.items()})
    for n in range(11):
        for charging in (False, True):
            glyphs[battery_code(n, charging)] = glyph(battery(n * 10, charging), 170, True)
    font = build(glyphs)
    (UI / "fonts" / "Symbols.ttf").write_bytes(font)
    print(len(glyphs), "signs,", len(font), "bytes")


main()
