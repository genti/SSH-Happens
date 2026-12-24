#!/usr/bin/env python3
"""Draws the application's mouse cursors, so they do not depend on the system theme.

Needs pycairo. Run from anywhere: python3 scripts/cursors.py
"""

from pathlib import Path

import cairo

OUT = Path(__file__).resolve().parent.parent / "crates/gui/ui/public/cursors"
SIZE = 32
INK = (0.06, 0.09, 0.16)
PAPER = (1, 1, 1)


def bar(c, x, y, w, h, r):
    """A rounded rectangle."""
    r = min(r, w / 2, h / 2)
    c.new_sub_path()
    c.arc(x + w - r, y + r, r, -1.5708, 0)
    c.arc(x + w - r, y + h - r, r, 0, 1.5708)
    c.arc(x + r, y + h - r, r, 1.5708, 3.1416)
    c.arc(x + r, y + r, r, 3.1416, 4.7124)
    c.close_path()


def polygon(c, points):
    c.move_to(*points[0])
    for point in points[1:]:
        c.line_to(*point)
    c.close_path()


def save(name, shapes, fill, edge):
    """The outline goes under every shape first, so overlapping shapes merge into one."""
    image = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    c = cairo.Context(image)
    c.set_line_join(cairo.LINE_JOIN_ROUND)
    c.set_source_rgb(*edge)
    c.set_line_width(3)
    for shape in shapes:
        shape(c)
        c.stroke()
    c.set_source_rgb(*fill)
    for shape in shapes:
        shape(c)
        c.fill()
    image.write_to_png(str(OUT / f"{name}.png"))


def hand(tops):
    """An open hand or, with only the first finger raised, a pointing one."""
    fingers = [lambda c, i=i, y=y: bar(c, 10 + 3.6 * i, y, 3.8, 22 - y, 1.9) for i, y in enumerate(tops)]
    palm = lambda c: bar(c, 10, 15, 14.6, 12, 4.5)
    thumb = lambda c: polygon(c, [(12, 24), (5.5, 18), (6, 15.5), (8.5, 15.5), (13, 18)])
    return [*fingers, palm, thumb]


def arrows(turn):
    """Two arrows leaving a divider; `turn` swaps the axes."""
    def shape(points):
        return lambda c: polygon(c, [(y, x) if turn else (x, y) for x, y in points])

    return [
        shape([(3, 16), (10, 9.5), (10, 14), (13, 14), (13, 18), (10, 18), (10, 22.5)]),
        shape([(29, 16), (22, 9.5), (22, 14), (19, 14), (19, 18), (22, 18), (22, 22.5)]),
        shape([(15, 7), (17, 7), (17, 25), (15, 25)]),
    ]


OUT.mkdir(parents=True, exist_ok=True)
save("pointer", hand([4, 13, 13.5, 15]), PAPER, INK)
save("grab", hand([8, 6.5, 7.5, 10]), PAPER, INK)
save("col-resize", arrows(False), INK, PAPER)
save("row-resize", arrows(True), INK, PAPER)
save(
    "text",
    [
        lambda c: bar(c, 15.2, 7, 1.6, 18, 0),
        lambda c: bar(c, 12, 6, 8, 1.6, 0.8),
        lambda c: bar(c, 12, 24.4, 8, 1.6, 0.8),
    ],
    INK,
    PAPER,
)
