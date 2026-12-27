#!/usr/bin/env python3
"""Cuts an app's icon: a tile without a picture, with seams of light.

    python3 cut.py

From ~/dev/islands/icon, with the cut of this program. A cut is a point (0 to 1 across and
down) and the places on the edge its seams go to, clockwise; between two seams
lies a facet with a colour of its own. Two files come out: `name.svg` is the
finished tile, for Linux, a README, the web; `name-full.svg` is the whole
square without corners and shadow, the one layer of an icon in Icon Composer.
"""
from pathlib import Path

# A bright edge, the colour itself, a deep shadow: the light comes from the top left.
C = {
    "amber": ("FFE7A0", "FFA51F", "A34700"), "orange": ("FFC58A", "FF6A2B", "8C2408"), "coral": ("FFAE9E", "F5414F", "7A0F2C"),
    "pink": ("FFA6D8", "E22C94", "650A50"), "violet": ("D3A8FF", "8A3BE8", "33116F"), "indigo": ("9A8CFF", "5B4FE8", "241C6E"),
    "teal": ("6FF0DC", "14A8C8", "0B3F66"),
}
ICONS = {
    # A view that opens upwards, and the V of the name: the left seam goes right through.
    "view": ((.52, .74), [(.6605, 1), (.12, 0), (.92, 0)], ["pink", "amber", "violet"]),
}
CORNERS = [(1, 0), (1, 1), (0, 1), (0, 0)]


def along(p):
    """How far round the edge a point is, clockwise from the top left."""
    x, y = p
    return x if y == 0 else 1 + y if x == 1 else 3 - x if y == 1 else 4 - y

def facets(centre, ends):
    for a, b in zip(ends, ends[1:] + ends[:1]):
        s, e = along(a), along(b)
        if e <= s: e += 4
        inside = sorted((along(c) + (4 if along(c) <= s else 0), c) for c in CORNERS)
        yield [centre, a, *(c for t, c in inside if s < t < e), b]

def cut(centre, ends, colours, full):
    x0, side = (0, 1024) if full else (100, 824)
    def at(p): return x0 + p[0] * side, x0 + p[1] * side
    def stop(o, c, a=None): return f'<stop offset="{o}" stop-color="#{c}"' + (f' stop-opacity="{a}"' if a is not None else "") + "/>"
    d, g = [], []
    for n, (shape, colour) in enumerate(zip(facets(centre, ends), colours)):
        d.append(f'<linearGradient id="c{n}" x1=".1" y1="0" x2=".7" y2="1">' + "".join(stop(o, c) for o, c in zip((0, .5, 1), C[colour])) + "</linearGradient>")
        g.append('<path fill="url(#c%d)" d="M%sZ"/>' % (n, " L".join("%.1f %.1f" % at(p) for p in shape)))
    d.append(f'<radialGradient id="shine" cx=".25" cy=".05" r=".8">{stop(0, "FFF", .3)}{stop(.6, "FFF", 0)}</radialGradient>')
    g.append(f'<rect x="{x0}" y="{x0}" width="{side}" height="{side}" fill="url(#shine)"/>')
    cx, cy = at(centre)
    for n, e in enumerate(ends):
        ex, ey = at(e)
        d.append(f'<linearGradient id="s{n}" gradientUnits="userSpaceOnUse" x1="{ex:.1f}" y1="{ey:.1f}" x2="{cx:.2f}" y2="{cy:.2f}">{stop(0, "FFF", .55)}{stop(1, "FFF", .3)}</linearGradient>')
        g.append(f'<path stroke="url(#s{n})" stroke-width="{7.5 * side / 1024:.1f}" d="M{ex:.1f} {ey:.1f} L{cx:.1f} {cy:.1f}"/>')
    body = "\n    ".join(g)
    if not full:
        d += [f'<linearGradient id="rim" x1="0" y1="0" x2="0" y2="1">{stop(0, "FFF", .5)}{stop(.5, "FFF", .06)}{stop(1, "FFF", .2)}</linearGradient>',
              '<clipPath id="tile"><rect x="100" y="100" width="824" height="824" rx="186"/></clipPath>',
              '<filter id="shadow" x="-30%" y="-30%" width="160%" height="170%"><feGaussianBlur stdDeviation="22"/><feOffset dy="22"/><feComponentTransfer><feFuncA type="linear" slope=".4"/></feComponentTransfer></filter>']
        body = f'<rect x="100" y="100" width="824" height="824" rx="186" fill="#{C[colours[-1]][2]}" filter="url(#shadow)"/>\n    <g clip-path="url(#tile)">\n    {body}\n    </g>\n    <rect x="102" y="102" width="820" height="820" rx="184" fill="none" stroke="url(#rim)" stroke-width="4"/>'
    defs = "\n    ".join(d)
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">\n  <defs>\n    {defs}\n  </defs>\n  <g>\n    {body}\n  </g>\n</svg>\n'


for name, (centre, ends, colours) in ICONS.items():
    for full in (False, True):
        (Path(__file__).parent / f"{name}{'-full' if full else ''}.svg").write_text(cut(centre, ends, colours, full))
    print(name)
