"""Regenerate ADR 0042 reference rows with decimal scalar rotation matrices."""

from decimal import Decimal, getcontext
from pathlib import Path

getcontext().prec = 64
TAU = Decimal("6.2831853071795864769252867665590057683943387987502116419498891846")


def sin(angle):
    total = term = angle
    for n in range(2, 120, 2):
        term *= -angle * angle / (n * (n + 1))
        total += term
    return total


def trig(angle):
    return sin(angle), sin(TAU / 4 + angle)


def reference(t):
    sa, ca = trig(TAU * t / 400)
    sb, cb = trig(TAU / 4 + TAU * t / 600)
    sy, cy = trig(TAU * t / 80)
    sx, cx = trig(TAU * t / 120)
    a = (10**10 * ca, 0, 10**10 * sa)
    b = (2 * 10**10 * cb, 0, 2 * 10**10 * sb)

    def star(v, point):
        x, y, z = v
        return (cy*x + sy*z + point*a[0], y, -sy*x + cy*z + point*a[2])

    def body_b(v, point):
        x, y, z = star(v, point)
        x -= point*b[0]
        z -= point*b[2]
        return (x, cx*y + sx*z, -sx*y + cx*z)

    # Pad centre followed by the columns of Rz(pi/2).
    pad = [(600, 800, 0), (0, 1, 0), (-1, 0, 0), (0, 0, 1)]
    for name, transform in (("star", star), ("B", body_b)):
        values = [n for i, v in enumerate(pad) for n in transform(v, int(i == 0))]
        yield ",".join([str(t), name, *(format(float(x), ".17g") for x in values)])


rows = [row for tick in (0, 37, 100, 211) for row in reference(tick)]
Path(__file__).with_suffix(".csv").write_bytes(("\n".join(rows) + "\n").encode("ascii"))
