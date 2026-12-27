"""A small TrueType writer. Outlines are closed loops of (x, y) in font units, outer loops clockwise."""
import struct

UPM = 2048


def pack(fmt, *v):
    return struct.pack(">" + fmt, *v)


def outline(loops):
    if not loops:
        return b"", (0, 0, 0, 0), 0
    pts = [p for loop in loops for p in loop]
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    box = (min(xs), min(ys), max(xs), max(ys))
    ends, n = [], -1
    for loop in loops:
        n += len(loop)
        ends.append(n)
    flags, dx, dy, x, y = b"", b"", b"", 0, 0
    for px, py in pts:
        flag = 1  # on the curve
        a, b, x, y = px - x, py - y, px, py
        if a == 0:
            flag |= 16
        elif -256 < a < 256:
            flag |= 2 | (16 if a > 0 else 0)
            dx += pack("B", abs(a))
        else:
            dx += pack("h", a)
        if b == 0:
            flag |= 32
        elif -256 < b < 256:
            flag |= 4 | (32 if b > 0 else 0)
            dy += pack("B", abs(b))
        else:
            dy += pack("h", b)
        flags += pack("B", flag)
    data = pack("hhhhh", len(loops), *box) + b"".join(pack("H", e) for e in ends) + pack("H", 0) + flags + dx + dy
    return data + b"\0" * (-len(data) % 4), box, len(pts)


def cmap(codes):
    """Format 4: one segment for each run of neighbouring codes. The glyph of codes[i] is i + 1."""
    runs = []
    for i, c in enumerate(codes):
        if runs and runs[-1][1] == c - 1:
            runs[-1][1] = c
        else:
            runs.append([c, c, (i + 1 - c) & 0xFFFF])
    runs.append([0xFFFF, 0xFFFF, 1])
    n, log = len(runs), len(runs).bit_length() - 1
    find = 2 << log
    body = pack("HHHH", n * 2, find, log, n * 2 - find)
    body += b"".join(pack("H", r[1]) for r in runs) + pack("H", 0) + b"".join(pack("H", r[0]) for r in runs)
    body += b"".join(pack("H", r[2]) for r in runs) + pack("H", 0) * n
    table = pack("HHH", 4, len(body) + 6, 0) + body
    return pack("HH", 0, 2) + pack("HHI", 0, 3, 20) + pack("HHI", 3, 1, 20) + table


def names(family):
    entries = [(1, family), (2, "Regular"), (3, family + " 1"), (4, family), (5, "Version 1.0"), (6, family)]
    head, text = b"", b""
    for key, value in entries:
        raw = value.encode("utf-16-be")
        head += pack("HHHHHH", 3, 1, 0x409, key, len(raw), len(text))
        text += raw
    return pack("HHH", 0, len(entries), 6 + len(head)) + head + text


def build(glyphs, family="Symbols"):
    """glyphs: {code: (advance, loops)}. The metrics are those of the Windows symbol font: all of the em above the base line."""
    codes = sorted(glyphs)
    rows = [(UPM, [])] + [glyphs[c] for c in codes]
    glyf, loca, hmtx, boxes, most, loops = b"", [0], b"", [], 0, 0
    for advance, shape in rows:
        data, box, count = outline(shape)
        glyf += data
        loca.append(len(glyf))
        hmtx += pack("Hh", advance, box[0])
        most, loops = max(most, count), max(loops, len(shape))
        if shape:
            boxes.append((*box, advance))
    left, low = min(b[0] for b in boxes), min(b[1] for b in boxes)
    right, top = max(b[2] for b in boxes), max(b[3] for b in boxes)
    wide, n = max(a for a, _ in rows), len(rows)
    tables = {
        "OS/2": pack("HhHHHhhhhhhhhhhh", 4, UPM, 400, 5, 0, 1331, 1433, 0, 287, 1331, 1433, 0, 983, 102, 530, 0) + bytes(10)
                + pack("IIII", 0, 1 << 28, 0, 0) + b"OWN " + pack("HHHhhhHH", 0x40, codes[0], codes[-1], UPM, 0, 0, UPM, 0)
                + pack("II", 1, 0) + pack("hhHHH", 1024, 1434, 0, 32, 0),
        "cmap": cmap(codes),
        "gasp": pack("HHHH", 1, 1, 0xFFFF, 0x000F),  # smooth in both directions at every size
        "glyf": glyf,
        "head": pack("IIIIHHqqhhhhHHhhh", 0x10000, 0x10000, 0, 0x5F0F3CF5, 0x000B, UPM, 0, 0, left, low, right, top, 0, 8, 2, 1, 0),
        "hhea": pack("IhhhHhhhhhhhhhhhH", 0x10000, UPM, 0, 0, wide, left, min(b[4] - b[2] for b in boxes), right, 1, 0, 0, 0, 0, 0, 0, 0, n),
        "hmtx": hmtx,
        "loca": b"".join(pack("I", o) for o in loca),
        "maxp": pack("IHHHHHHHHHHHHHH", 0x10000, n, most, loops, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0),
        "name": names(family),
        "post": pack("IIhhIIIII", 0x30000, 0, -150, 100, 0, 0, 0, 0, 0),
    }
    log = len(tables).bit_length() - 1
    head = pack("IHHHH", 0x10000, len(tables), 16 << log, log, len(tables) * 16 - (16 << log))
    at, body, start = len(head) + 16 * len(tables), b"", 0

    def total(b):
        return sum(struct.unpack(">%dI" % (len(b) // 4), b)) & 0xFFFFFFFF

    for tag, data in tables.items():
        size = len(data)
        data += b"\0" * (-size % 4)
        if tag == "head":
            start = at + len(body)
        head += tag.encode() + pack("III", total(data), at + len(body), size)
        body += data
    font = bytearray(head + body)
    font[start + 8:start + 12] = pack("I", (0xB1B0AFBA - total(bytes(font))) & 0xFFFFFFFF)
    return bytes(font)
