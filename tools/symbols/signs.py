"""Our own drawings, one for each name in ui/icons.js. See shapes.py for the field."""
import math
from shapes import W, S, arc, area, band, box, disc, fill, frame, line, on, outline, poly, stroke, union

SIGNS = {}
KEEP = set()  # signs of one family that must not move against each other: these are not centred by make.py


def add(name, shape, keep=False):
    SIGNS[name] = shape
    if keep:
        KEEP.add(name)


def slashed(s, gap=4.5):
    cut = line((13, 13), (87, 87))
    return s - cut.grow(gap) | cut


# ---------- network ----------
WIFI = [disc(50, 77, 7.6)] + [band(50, 77, r - 4.6, r + 4.6, 45, 135) for r in (22, 39, 56)]
for n in (1, 2, 3):
    add(f"wifi{n}", union(WIFI[:n + 1]), True)
add("wifi", SIGNS["wifi3"], True)
add("wifioff", slashed(SIGNS["wifi3"]), True)
add("bluetooth", line((27, 30), (72, 69), (50, 90), (50, 10), (72, 31), (27, 70), w=7))
# The sign of a cable: what goes to and fro between two ends.
add("ethernet", union([line((25, 25), (7, 50), (25, 75), w=8), line((75, 25), (93, 50), (75, 75), w=8)] + [disc(x, 50, 5.4) for x in (32, 50, 68)]))
add("network", union([box(35, 8, 65, 34, 5), box(5, 66, 35, 92, 5), box(65, 66, 95, 92, 5), line((50, 30), (50, 50), w=6.5), line((20, 70), (20, 50), (80, 50), (80, 70), w=6.5)]))
add("globe", (disc(50, 50, 38.5).ring(6.8) | stroke("M 50 12 C 25 32 25 68 50 88 C 75 68 75 32 50 12 Z", 6.2) | line((15, 37), (85, 37), w=6.2) | line((15, 63), (85, 63), w=6.2)) & disc(50, 50, 41.9))
LEFT, RIGHT = [line(a, b).grow(17 - W / 2).ring(8) for a, b in (((30, 70), (45, 55)), ((55, 45), (70, 30)))]
BELOW = S(lambda x, y: (100 - x - y) * math.sqrt(.5))
add("link", LEFT - (RIGHT.grow(4.5) & BELOW) | RIGHT - (LEFT.grow(4.5) - BELOW))


# ---------- light, night, sound ----------
def sun(r, a, b):
    return union([disc(50, 50, r)] + [line(on(50, 50, a, d), on(50, 50, b, d)) for d in range(0, 360, 45)])


add("sun", sun(19.5, 32, 41.5))
add("sunlow", sun(17, 28.5, 31.5))
add("moon", (disc(48, 52, 41) - disc(67, 32, 33)).soft(2.2))
add("focus", SIGNS["moon"])  # the Mac shows the same moon for a focus
add("darkmode", disc(50, 50, 38).ring() | disc(50, 50, 38) & box(0, 0, 50, 100))
HORN = poly((5, 35), (20, 35), (42, 15), (42, 85), (20, 65), (5, 65), r=4)
WAVES = [arc(33, 50, 23, -36, 36), arc(33, 50, 38, -41, 41), arc(33, 50, 53, -43, 43)]
for n in range(4):
    add("volume" + (str(n) if n < 3 else ""), union([HORN, *WAVES[:n]]), True)
add("mute", slashed(poly((15, 34), (33, 34), (62, 9), (62, 91), (33, 66), (15, 66), r=4.5)), True)
add("speaker", box(22, 5, 78, 95, 11) - disc(50, 25, 8) - (disc(50, 63, 20) - disc(50, 63, 10.5)))
add("headphones", stroke("M 13 66 V 50 C 13 29 29 13 50 13 C 71 13 87 29 87 50 V 66", 8) | box(9, 56, 31, 91, 8) | box(69, 56, 91, 91, 8))
add("mic", box(35, 5, 65, 60, 15) | stroke("M 20 45 V 48 C 20 65 33 77 50 77 C 67 77 80 65 80 48 V 45", 7) | line((50, 77), (50, 92), w=7) | line((34, 92), (66, 92), w=7))


def oval(x, y, rx, ry, lean=0):
    c, s = math.cos(math.radians(lean)), math.sin(math.radians(lean))
    pts = [(rx * math.cos(t), ry * math.sin(t)) for t in (math.radians(4 * i) for i in range(90))]
    return area([[(x + a * c + b * s, y - a * s + b * c) for a, b in pts]])


add("music", union([oval(22, 79, 14, 11, 18), oval(70, 69, 14, 11, 18), line((32.5, 77), (32.5, 26), w=7), line((80.5, 67), (80.5, 16), w=7), poly((29, 20), (84, 7), (84, 27), (29, 40), r=3.4)]))

# ---------- playing ----------
add("play", poly((18, 9), (18, 91), (90, 50), r=6), True)
add("pause", box(19, 13, 41, 87, 6) | box(59, 13, 81, 87, 6))
add("next", poly((3, 20), (3, 80), (52, 50), r=5) | poly((49, 20), (49, 80), (98, 50), r=5))
add("prev", SIGNS["next"].flip())

# ---------- arrows and marks ----------
THIN = 8.5
add("right", line((34, 15), (67, 50), (34, 85), w=THIN))
add("back", SIGNS["right"].flip())
add("left", SIGNS["back"])
add("chevron", line((15, 34), (50, 67), (85, 34), w=THIN))
add("up", line((15, 67), (50, 34), (85, 67), w=THIN))
add("down", line((50, 10), (50, 90)) | line((20, 60), (50, 90), (80, 60)))
add("download", disc(50, 50, 38.5).ring(7) | line((50, 28), (50, 70), w=7) | line((33, 54), (50, 71), (67, 54), w=7))
add("open", stroke("M 47 17 H 24 Q 13 17 13 28 V 76 Q 13 87 24 87 H 72 Q 83 87 83 76 V 53") | line((44, 56), (87, 13)) | line((62, 12), (88, 12), (88, 38)))
add("share", stroke("M 33 37 H 28 Q 18 37 18 47 V 81 Q 18 91 28 91 H 72 Q 82 91 82 81 V 47 Q 82 37 72 37 H 67") | line((50, 62), (50, 9)) | line((32, 26), (50, 8), (68, 26)))
add("convert", line((9, 30), (91, 30)) | line((74, 13), (91, 30), (74, 47)) | line((9, 71), (91, 71)) | line((26, 54), (9, 71), (26, 88)))
add("signout", stroke("M 62 27 V 22 Q 62 11 51 11 H 21 Q 10 11 10 22 V 78 Q 10 89 21 89 H 51 Q 62 89 62 78 V 73") | line((36, 50), (93, 50)) | line((76, 33), (93, 50), (76, 67)))
add("restart", arc(50, 54, 35, 38, 325) | line((79, 9), (79, 32), (56, 32)))
add("power", arc(50, 53, 36, 125, 415) | line((50, 8), (50, 46)))
add("close", line((22, 22), (78, 78), w=11.5) | line((22, 78), (78, 22), w=11.5))
add("plus", line((50, 13), (50, 87), w=9) | line((13, 50), (87, 50), w=9))
add("minus", line((14, 50), (86, 50), w=10))
add("minimize", SIGNS["minus"])
add("zoom", poly((16, 16), (67, 16), (16, 67), r=5) | poly((84, 84), (33, 84), (84, 33), r=5))
add("check", line((14, 54), (39, 82), (85, 19), w=10))
add("more", disc(17, 50, 8.4) | disc(50, 50, 8.4) | disc(83, 50, 8.4))
add("clear", disc(50, 50, 43) - line((36, 36), (64, 64), w=8) - line((36, 64), (64, 36), w=8))
add("info", disc(50, 50, 38.5).ring(7) | disc(50, 30, 5.6) | line((50, 47), (50, 71), w=8))
add("warn", poly((50, 5), (98, 90), (2, 90), r=8) - line((50, 36), (50, 58), w=8.5) - disc(50, 73, 5.4))
add("star", poly(*[on(50, 53, 19.5 if i % 2 else 41, 90 + 36 * i) for i in range(10)]).ring())


def spark(x, y, r):
    k = r * .13
    return fill(f"M {x} {y - r} Q {x + k} {y - k} {x + r} {y} Q {x + k} {y + k} {x} {y + r} Q {x - k} {y + k} {x - r} {y} Q {x - k} {y - k} {x} {y - r} Z").grow(1.8)


add("sparkle", spark(40, 58, 36) | spark(80, 21, 17))
add("bolt", poly((60, 3), (16, 56), (47, 56), (38, 97), (84, 42), (53, 42), r=3))

# ---------- machine ----------
TEETH = poly(*[on(50, 50, r, 45 * i + d) for i in range(8) for d, r in ((-14, 34), (-8.5, 47), (8.5, 47), (14, 34))])
add("settings", (disc(50, 50, 36) | TEETH).soft(2.6) - disc(50, 50, 15))
add("search", disc(41, 41, 30.5).ring(8) | line((64, 64), (89, 89), w=9.5))
add("toggles", frame(4, 8, 96, 46, 19, 7) | disc(77, 27, 19) | frame(4, 54, 96, 92, 19, 7) | disc(23, 73, 19))
add("lock", box(17, 43, 83, 94, 11) | stroke("M 31 50 V 29 C 31 17 39 9.5 50 9.5 C 61 9.5 69 17 69 29 V 50", 8.4))
add("bin", union([line((13, 23), (87, 23)), stroke("M 35 22 V 17 Q 35 9 43 9 H 57 Q 65 9 65 17 V 22", 7), stroke("M 21 24 L 26 82 Q 27 92 37 92 H 63 Q 73 92 74 82 L 79 24"), line((41, 40), (42, 75), w=6.4), line((59, 40), (58, 75), w=6.4)]))
SCREEN, FOOT = frame(4, 11, 96, 73, 11, 7), line((32, 88), (68, 88), w=7)
add("display", SCREEN | box(43, 70, 57, 87) | FOOT)
add("desktop", SCREEN | box(4, 11, 96, 73, 11) & box(0, 55, 100, 80) | poly((41, 72), (59, 72), (62, 87), (38, 87)) | FOOT)
add("keyboard", union([frame(3, 20, 97, 80, 13, 7), line((34, 64), (66, 64), w=7)] + [box(x - 4, y - 4, x + 4, y + 4, 2) for y in (37, 50) for x in (20, 35, 50, 65, 80)]))
PINS = union([line((t, a), (t, a + 10), w=6.4) for t in (34, 50, 66) for a in (8, 82)])
add("chip", union([frame(18, 18, 82, 82, 12), box(36, 36, 64, 64, 5), PINS, PINS.turn(90)]))
add("memory", union([frame(4, 25, 96, 71, 9, 7)] + [box(x, 37, x + 15, 59, 3) for x in (18, 42.5, 67)] + [line((x, 72), (x, 80), w=6.4) for x in (18, 34, 50, 66, 82)]))
add("gpu", union([frame(15, 21, 97, 71, 9, 7), disc(65, 46, 11.5).ring(6.6), line((30, 38), (42, 38), w=6), line((30, 54), (42, 54), w=6), line((5, 13), (11, 17), (11, 88))] + [line((x, 72), (x, 82), w=6.4) for x in (32, 46, 60)]))
add("island", frame(2, 30, 98, 70, 20))
add("tasks", line((5, 54), (25, 54), (38, 18), (56, 84), (69, 40), (75, 54), (95, 54)))
add("gamepad", fill("M 29 22 H 71 C 86 22 93 44 96 66 C 98 82 84 87 75 76 L 67 66 H 33 L 25 76 C 16 87 2 82 4 66 C 7 44 14 22 29 22 Z").soft(3)
    - line((31, 34), (31, 54), w=6.4) - line((21, 44), (41, 44), w=6.4) - disc(64, 50, 5) - disc(75, 38, 5))

# ---------- windows ----------
PANE, INSIDE = frame(4, 14, 96, 86, 13, 7), box(4, 14, 96, 86, 13)
add("sidebar", union([PANE, line((37, 19), (37, 81), w=6.6)] + [line((17, y), (25, y), w=5.6) for y in (32, 45, 58)]))
add("menubar", PANE | INSIDE & box(0, 0, 100, 36))
add("dock", PANE | box(19, 60, 81, 75, 5))
FRONT = box(24, 31, 97, 90, 11)
add("windows", frame(3, 10, 73, 66, 11, 7) - FRONT.grow(5) | frame(24, 31, 97, 90, 11, 7) | FRONT & box(0, 0, 100, 47))
add("apps", union([box(x, y, x + 23, y + 23, 6.5) for x in (9, 38.5, 68) for y in (9, 38.5, 68)]))
add("grid", union([frame(x, y, x + 37, y + 37, 9, 7) for x in (10, 53) for y in (10, 53)]))
add("list", union([p for y in (22, 50, 78) for p in (disc(12, y, 5.6), line((32, y), (92, y)))]))
add("crop", line((26, 5), (26, 74), (95, 74)) | line((5, 26), (74, 26), (74, 95)))

# ---------- things ----------
add("folder", stroke("M 7.5 26 Q 7.5 16 17.5 16 H 34 Q 39 16 42.5 19.5 L 48 25 H 82.5 Q 92.5 25 92.5 35 V 74 Q 92.5 84 82.5 84 H 17.5 Q 7.5 84 7.5 74 Z") | line((9, 42), (91, 42), w=6.6))
add("file", stroke("M 53 8 H 29 Q 18 8 18 19 V 81 Q 18 92 29 92 H 71 Q 82 92 82 81 V 37 Z") | stroke("M 53 9 V 28 Q 53 37 62 37 H 81", 7))
HILLS = poly((-6, 106), (-6, 80), (32, 45), (54, 67), (68, 54), (106, 88), (106, 106))
add("image", frame(3, 13, 97, 87, 14) | HILLS.grow(1) & box(3, 13, 97, 87, 14).grow(-1) | disc(67, 35, 7.6))
add("video", box(2, 22, 68, 78, 14) | poly((71, 44), (97, 25), (97, 75), (71, 56), r=4))
add("camera", (box(3, 25, 97, 85, 13) | poly((27, 30), (36, 12), (64, 12), (73, 30), r=5)) - (disc(50, 54, 20) - disc(50, 54, 12.5)))
add("calc", union([frame(16, 5, 84, 95, 13, 7), box(29, 19, 71, 36, 4)] + [disc(x, y, 5) for x in (33.5, 50, 66.5) for y in (49, 63.5, 78)]))
add("eye", stroke("M 5 50 C 16 31 32 21 50 21 C 68 21 84 31 95 50 C 84 69 68 79 50 79 C 32 79 16 69 5 50 Z") | disc(50, 50, 14.5))
add("copy", frame(10, 5, 65, 72, 12) - box(33, 27, 90, 95, 12).grow(5) | frame(33, 27, 90, 95, 12))
PIN = union([box(28, 6, 72, 18, 5.5), poly((37, 12), (63, 12), (66, 44), (34, 44)), fill("M 36 38 C 26 43 18 51 18 60 Q 18 65 23 65 H 77 Q 82 65 82 60 C 82 51 74 43 64 38 Z"), line((50, 62), (50, 93), w=7)])
add("pin", PIN)
add("unpin", slashed(PIN))
add("bell", fill("M 50 7 C 32 7 22 20 22 36 C 22 53 17 60 11 67 Q 5 76 15 76 H 85 Q 95 76 89 67 C 83 60 78 53 78 36 C 78 20 68 7 50 7 Z") | fill("M 36 82 H 64 Q 61 95 50 95 Q 39 95 36 82 Z"))
add("calendar", union([frame(8, 11, 92, 90, 14, 7), box(8, 11, 92, 90, 14) & box(0, 0, 100, 34)] + [disc(x, y, 5.2) for x in (30, 50, 70) for y in (49, 67)]))
add("place", fill("M 50 95 C 45 95 17 63 17 37 C 17 18 31 5 50 5 C 69 5 83 18 83 37 C 83 63 55 95 50 95 Z") - disc(50, 37, 12.5))
add("clock", disc(50, 50, 38.5).ring(7) | line((50, 25), (50, 52), (68, 62), w=7))
add("person", disc(50, 28, 21) | fill("M 11 88 C 11 66 29 55 50 55 C 71 55 89 66 89 88 Q 89 93 83 93 H 17 Q 11 93 11 88 Z"))
add("cloud", union([disc(24, 62, 20), disc(47, 43, 27), disc(75, 60, 22), box(24, 50, 75, 82)]))
ROOF = line((6, 48), (50, 11), (94, 48), w=8)
add("home", ROOF | poly((50, 22), (82, 49), (82, 91), (18, 91), (18, 49), r=5) - ROOF.grow(4.5) - box(40, 60, 60, 100, 3))
add("palette", union([fill("M 50 7 C 75 7 95 23 95 46 C 95 60 85 68 72 68 H 63 C 54 68 51 75 55 81 C 60 88 56 93 48 93 C 24 93 5 74 5 50 C 5 26 25 7 50 7 Z")]) - disc(24, 50, 7) - disc(36, 29, 7) - disc(59, 24, 7) - disc(77, 40, 7))
add("message", oval(50, 45, 46, 38) | fill("M 18 62 C 22 76 18 86 11 92 C 25 93 36 88 44 80 Z"))
add("mail", box(3, 17, 97, 83, 13) - line((6, 25), (43, 56), (57, 56), (94, 25), w=6))
HANDSET = fill("M 3 56 C 3 34 28 27 50 27 C 72 27 97 34 97 56 V 63 Q 97 71 89 70 L 74 67 Q 68 66 68 59 V 51 C 58 48 42 48 32 51 V 59 Q 32 66 26 67 L 11 70 Q 3 71 3 63 Z")
add("phone", HANDSET.scale(1.12).turn(-135))
FINGERS = [line((x, 56), (x, y), w=11.6) for x, y in ((32.5, 21), (48, 12), (63.5, 17), (79, 31))]
add("hand", union(FINGERS + [fill("M 26.7 50 H 84.8 V 64 C 84.8 84 73 96 57 96 C 44 96 36 90 29 79 L 24 70 Z"), line((13, 53), (31, 78), w=11.6)]))
CASE = box(3, 27, 97, 87, 13) - line((3, 56), (39, 60), w=5.4) - line((61, 60), (97, 56), w=5.4) - box(37, 49, 63, 69, 4)
add("briefcase", CASE | box(43, 54, 57, 65, 3) | stroke("M 33 29 V 20 Q 33 12 41 12 H 59 Q 67 12 67 20 V 29"))
add("code", line((27, 26), (5, 50), (27, 74)) | line((73, 26), (95, 50), (73, 74)) | line((59, 15), (41, 85)))
PAGE = fill("M 46.5 25 C 36 14 18 12 6 17 Q 3 18 3 22 V 75 Q 3 80 8 79 C 20 76 36 78 46.5 88 Z")
add("book", PAGE | PAGE.flip())
SPANNER = (disc(50, 22, 24) - box(41, -10, 59, 28, 5) | line((50, 40), (50, 92), w=19)).soft(2.5)
add("wrench", (SPANNER - disc(50, 92, 4.6)).turn(45))
add("dollar", stroke("M 73 33 C 71 22 62 17 50 17 C 37 17 28 23 28 33.5 C 28 45 38 47 50 50 C 63 53 74 56 74 67 C 74 77.5 64 83 50 83 C 37 83 28 78 26 67") | line((50, 6), (50, 94)))
add("text", union([line((5, 78), (27, 22), (49, 78)), line((12, 60), (42, 60), w=6.8), disc(74, 61, 14.5).ring(7), line((90.5, 45), (90.5, 78), w=7)]))
add("cup", union([fill("M 10 26 H 74 V 56 C 74 71 65 80 52 80 H 32 C 19 80 10 71 10 56 Z").soft(4), stroke("M 72 34 H 78 C 87 34 92 39 92 46 C 92 55 85 60 72 60", 7), line((8, 91), (76, 91), w=6.4)]))

# ---------- menus ----------
add("forward", SIGNS["right"])
add("reload", SIGNS["restart"])
add("arrowup", line((50, 90), (50, 10)) | line((20, 40), (50, 10), (80, 40)))
add("expand", union([line((58, 42), (89, 11)), line((62, 11), (89, 11), (89, 38)), line((42, 58), (11, 89)), line((38, 89), (11, 89), (11, 62))]))
add("zoomin", SIGNS["search"] | line((41, 28), (41, 54), w=7) | line((28, 41), (54, 41), w=7))
add("zoomout", SIGNS["search"] | line((28, 41), (54, 41), w=7))
add("store", frame(12, 29, 88, 95, 14) | stroke("M 32 48 V 25 C 32 14 40 8 50 8 C 60 8 68 14 68 25 V 48"))
add("print", (frame(4, 31, 96, 76, 12) | stroke("M 25 34 V 19 Q 25 10 34 10 H 66 Q 75 10 75 19 V 34")) - box(23, 54, 77, 100) | frame(23, 54, 77, 93, 8))
add("save", stroke("M 33 34 H 28 Q 18 34 18 44 V 81 Q 18 91 28 91 H 72 Q 82 91 82 81 V 44 Q 82 34 72 34 H 67") | line((50, 8), (50, 65)) | line((32, 48), (50, 66), (68, 48)))
add("saveas", union([stroke("M 26 32 H 19 Q 9 32 9 42 V 68 Q 9 78 19 78 H 61 Q 71 78 71 68 V 42 Q 71 32 61 32 H 54"), line((40, 8), (40, 58)), line((25, 44), (40, 59), (55, 44)), stroke("M 89 46 V 80 Q 89 94 75 94 H 30")]))
add("smile", union([disc(50, 50, 38.5).ring(7), disc(36, 41, 5.6), disc(64, 41, 5.6), arc(50, 49, 21, 205, 335, w=7)]))
add("paste", frame(14, 12, 86, 95, 12) - box(31, 4, 69, 24, 7).grow(4) | box(31, 4, 69, 24, 7) | line((34, 46), (66, 46), w=7) | line((34, 65), (58, 65), w=7))
add("newwindow", SIGNS["menubar"] | line((50, 47), (50, 71), w=7) | line((38, 59), (62, 59), w=7))
add("undo", line((31, 11), (9, 33), (31, 55)) | stroke("M 10 33 H 62 C 80 33 91 45 91 60 C 91 76 80 88 62 88 H 36"))
add("redo", SIGNS["undo"].flip())
add("enter", line((31, 37), (9, 59), (31, 81)) | stroke("M 10 59 H 80 Q 91 59 91 48 V 20"))
add("help", disc(50, 50, 38.5).ring(7) | stroke("M 37.5 40 C 37.5 31 43 26 50 26 C 57 26 62.5 31 62.5 38.5 C 62.5 48 50 48 50 58", 7) | disc(50, 72, 5))
add("columns", PANE | line((35.5, 19), (35.5, 81), w=6.6) | line((64.5, 19), (64.5, 81), w=6.6))
GAPS = union([box(a, 0, a + 9, 100) for a in (30, 61)] + [box(0, a, 100, a + 9) for a in (30, 61)])
add("selectall", frame(7, 7, 93, 93, 15) - GAPS | box(29, 29, 71, 71, 7))
add("cut", union([disc(26, 77, 13.5).ring(), disc(74, 77, 13.5).ring(), line((33, 66), (69, 8)), line((67, 66), (31, 8))]).turn(90))
add("newfolder", SIGNS["folder"] - disc(80, 77, 23) | line((80, 62), (80, 92), w=8) | line((65, 77), (95, 77), w=8))
add("leftside", PANE | INSIDE & box(0, 0, 50, 100))
add("rightside", SIGNS["leftside"].flip())
add("maximize", frame(8, 8, 92, 92, 16) | poly((27, 27), (60, 27), (27, 60), r=3.5) | poly((73, 73), (40, 73), (73, 40), r=3.5))


# ---------- battery: 170 wide ----------
def battery(percent, charging):
    x0, x1, y0, y1, gap = 9.5, 149.5, 17, 83, 12.6
    s = frame(x0, y0, x1, y1, 21, 6.2) | disc(149, 50, 13) & box(153.6, 0, 170, 100)
    if percent:
        a, b = x0 + gap, x1 - gap
        s = s | box(a, y0 + gap, b, y1 - gap, 9.5) & box(a, 0, a + (b - a) * percent / 100, 100)
    if charging:
        bolt = poly((90, 5), (50, 55), (75, 55), (69, 95), (109, 45), (84, 45), r=2.5)
        s = s - bolt.grow(6.6) | bolt
    return s
