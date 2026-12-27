"""Shapes as distance functions: below 0 is ink. So signs can be added, cut out of each other and grown, and the outline that
comes out never overlaps itself. The field is 100 x 100 for one em, y goes down, the middle is 50, 50."""
import math

W = 7.5       # the stroke of all signs
STEP = 0.25   # how fine an outline is followed


class S:
    def __init__(self, f):
        self.f = f

    def __or__(self, o):
        a, b = self.f, o.f
        return S(lambda x, y: min(a(x, y), b(x, y)))

    def __and__(self, o):
        a, b = self.f, o.f
        return S(lambda x, y: max(a(x, y), b(x, y)))

    def __sub__(self, o):
        a, b = self.f, o.f
        return S(lambda x, y: max(a(x, y), -b(x, y)))

    def grow(self, r):
        a = self.f
        return S(lambda x, y: a(x, y) - r)

    def flip(self):
        a = self.f
        return S(lambda x, y: a(100 - x, y))

    def scale(self, k):
        a = self.f
        return S(lambda x, y: k * a(50 + (x - 50) / k, 50 + (y - 50) / k))

    def ring(self, w=W):
        a = self.f
        return S(lambda x, y: abs(a(x, y)) - w / 2)

    def turn(self, degrees):
        """Clockwise."""
        a, c, s = self.f, math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
        return S(lambda x, y: a(50 + c * (x - 50) + s * (y - 50), 50 - s * (x - 50) + c * (y - 50)))

    def soft(self, r):
        """Corners that point out get the radius r; the rest stays."""
        a = self.f
        return area(outline(S(lambda x, y: a(x, y) + r), 170)).grow(r)


def union(parts):
    out = parts[0]
    for p in parts[1:]:
        out = out | p
    return out


def disc(x, y, r):
    return S(lambda a, b: math.hypot(a - x, b - y) - r)


def box(x0, y0, x1, y1, r=0):
    cx, cy, w, h = (x0 + x1) / 2, (y0 + y1) / 2, (x1 - x0) / 2 - r, (y1 - y0) / 2 - r

    def f(x, y):
        a, b = abs(x - cx) - w, abs(y - cy) - h
        return (math.hypot(a, b) if a > 0 and b > 0 else max(a, b)) - r
    return S(f)


def frame(x0, y0, x1, y1, r, w=W):
    return box(x0 + w / 2, y0 + w / 2, x1 - w / 2, y1 - w / 2, r - w / 2).ring(w)


def segments(loop, closed):
    ends = loop[1:] + loop[:1] if closed else loop[1:]
    return [(*p, q[0] - p[0], q[1] - p[1]) for p, q in zip(loop, ends) if p != q]


def nearest(segs, x, y):
    best = 1e9
    for px, py, vx, vy in segs:
        a, b = x - px, y - py
        t = (a * vx + b * vy) / (vx * vx + vy * vy)
        t = 0 if t < 0 else 1 if t > 1 else t
        a -= t * vx
        b -= t * vy
        d = a * a + b * b
        if d < best:
            best = d
    return math.sqrt(best)


def line(*pts, w=W):
    segs = segments(list(pts), False)
    return S(lambda x, y: nearest(segs, x, y) - w / 2)


def area(loops):
    segs = [s for loop in loops for s in segments(loop, True)]

    def f(x, y):
        inside = False
        for px, py, vx, vy in segs:
            if (py > y) != (py + vy > y) and x < px + (y - py) * vx / vy:
                inside = not inside
        d = nearest(segs, x, y)
        return -d if inside else d
    return S(f)


def poly(*pts, r=0):
    s = area([list(pts)])
    return s.soft(r) if r else s


def path(text):
    """M L H V Q C Z with absolute numbers, as [[points, closed]]."""
    out, nums, cmd = [], [], None

    def run():
        if cmd is None:
            return
        if cmd == "M":
            out.append([[tuple(nums)], False])
            return
        if cmd == "Z":
            out[-1][1] = True
            return
        pts = out[-1][0]
        x, y = pts[-1]
        if cmd == "L":
            pts.extend(zip(nums[::2], nums[1::2]))
        elif cmd == "H":
            pts.append((nums[0], y))
        elif cmd == "V":
            pts.append((x, nums[0]))
        else:
            size, steps = (4 if cmd == "Q" else 6), 20
            for i in range(0, len(nums), size):
                p = [pts[-1]] + list(zip(nums[i:i + size:2], nums[i + 1:i + size:2]))
                for k in range(1, steps + 1):
                    t, q = k / steps, p
                    while len(q) > 1:
                        q = [(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t) for a, b in zip(q, q[1:])]
                    pts.append(q[0])

    for word in text.split():
        if word.isalpha():
            run()
            cmd, nums = word, []
        else:
            nums.append(float(word))
    run()
    return out


def fill(text):
    return area([p for p, _ in path(text)])


def stroke(text, w=W):
    segs = [s for p, closed in path(text) for s in segments(p, closed)]
    return S(lambda x, y: nearest(segs, x, y) - w / 2)


def on(x, y, r, degrees):
    """A point on a circle; 0 is right, 90 is up."""
    return x + r * math.cos(math.radians(degrees)), y - r * math.sin(math.radians(degrees))


def arc(x, y, r, a, b, w=W):
    n = max(4, int(abs(b - a) / 4))
    return line(*[on(x, y, r, a + (b - a) * i / n) for i in range(n + 1)], w=w)


def band(x, y, r0, r1, a, b, soft=1.6):
    """A piece of a ring with straight ends."""
    n = 24
    far = [on(x, y, r1, a + (b - a) * i / n) for i in range(n + 1)]
    near = [on(x, y, r0, b + (a - b) * i / n) for i in range(n + 1)]
    return poly(*far, *near, r=soft)


def outline(s, wide=100):
    """Follow the edge (marching squares). Only cells near the edge are looked at. Outer loops run clockwise on the screen."""
    f, seen, link, at = s.f, {}, {}, {}

    def v(i, j):
        k = (i, j)
        if k not in seen:
            seen[k] = f(i * STEP, j * STEP) or 1e-9
        return seen[k]

    def cut(i, j, down):
        k = (i, j, down)
        if k not in at:
            a, b = v(i, j), v(i, j + 1) if down else v(i + 1, j)
            t = a / (a - b)
            at[k] = (i * STEP, (j + t) * STEP) if down else ((i + t) * STEP, j * STEP)
        return k

    def look(i, j, n):
        middle = f((i + n / 2) * STEP, (j + n / 2) * STEP)
        if abs(middle) > n * STEP * 0.7072:
            return
        if n > 1:
            h = n // 2
            for a, b in ((i, j), (i + h, j), (i, j + h), (i + h, j + h)):
                look(a, b, h)
            return
        c = (v(i, j) < 0, v(i + 1, j) < 0, v(i + 1, j + 1) < 0, v(i, j + 1) < 0)
        edges = ((i, j, 0), (i + 1, j, 1), (i, j + 1, 0), (i, j, 1))
        hits = [(cut(*edges[k]), c[(k + 1) % 4]) for k in range(4) if c[k] != c[(k + 1) % 4]]
        if not hits:
            return
        if not hits[0][1]:
            hits = hits[1:] + hits[:1]  # the first one goes in
        h = [k for k, _ in hits]
        if len(h) == 2:
            link[h[1]] = h[0]
        elif middle < 0:
            link[h[1]], link[h[3]] = h[2], h[0]
        else:
            link[h[1]], link[h[3]] = h[0], h[2]

    for i in range(-32, int(wide / STEP) + 32, 32):
        for j in range(-32, int(100 / STEP) + 32, 32):
            look(i, j, 32)
    loops = []
    while link:
        first, k = link.popitem()
        loop = [at[first]]
        while k != first:
            loop.append(at[k])
            k = link.pop(k)
        size = abs(sum(a[0] * b[1] - a[1] * b[0] for a, b in zip(loop, loop[1:] + loop[:1]))) / 2
        if size > 0.5:
            loops.append(thin(loop))
    return loops


def thin(loop, most=0.03):
    """Leave out points that lie on the line between others."""
    far = max(range(len(loop)), key=lambda i: math.dist(loop[0], loop[i]))
    ring = loop + loop[:1]
    keep, todo = {0, far}, [(0, far), (far, len(loop))]
    while todo:
        a, b = todo.pop()
        if b - a < 2:
            continue
        seg = [(*ring[a], ring[b][0] - ring[a][0], ring[b][1] - ring[a][1])]
        if not (seg[0][2] or seg[0][3]):
            continue
        d, i = max((nearest(seg, *ring[i]), i) for i in range(a + 1, b))
        if d > most:
            keep.add(i)
            todo += [(a, i), (i, b)]
    return [loop[i] for i in sorted(keep)]
