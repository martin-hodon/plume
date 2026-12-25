#!/usr/bin/env python3
"""plume's app icon: a quill feather, drawn flat (outlined shapes, a lit and a shaded half, no gradients), written as
data/io.github.plume.Editor.svg -- the name the app id gives it (install.sh puts it in hicolor/scalable/apps).

    python3 data/icon.py

The feather is drawn upright in its own frame -- the shaft on x = 0 from the nib (y 104) to the tip (y -104) -- and
then turned to lie corner to corner on a rounded paper tile: the vane in two halves either side of the shaft (the
trailing one wider, as on a flight feather), each cut by a split where the barbs part, barb lines swept to the tip,
the bare quill below ending in a cut nib, a drop of ink under it."""
import os

OUT, INK = "#2a2420", "#26303a"
LIT, LIT2, SHADE, SHADE2 = "#fbf6ea", "#e6dac2", "#82b6cb", "#4d8aa6"

# the vane's edges, nib side to tip (x left negative), a split in each
LEFT = [(0, 34), (-10, 22), (-18, 4), (-23, -16), (-25, -34), (-13, -40), (-24, -50), (-22, -70), (-15, -88), (-6, -100), (0, -106)]
RIGHT = [(0, 40), (14, 26), (25, 8), (31, -10), (19, -14), (32, -26), (33, -46), (29, -66), (21, -84), (10, -98), (0, -106)]


def curve(pts, close=False):
    """a Catmull-Rom curve through the points, as cubic Beziers"""
    q = [pts[0]] + pts + [pts[-1]]
    d = f"M{pts[0][0]:.1f} {pts[0][1]:.1f}"
    for i in range(1, len(q) - 2):
        p0, p1, p2, p3 = q[i - 1], q[i], q[i + 1], q[i + 2]
        c1 = (p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6)
        c2 = (p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6)
        d += f" C{c1[0]:.1f} {c1[1]:.1f} {c2[0]:.1f} {c2[1]:.1f} {p2[0]:.1f} {p2[1]:.1f}"
    return d + (" Z" if close else "")


def edge_x(pts, y):
    """the edge's x at height y (linear between its points)"""
    for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
        if y1 <= y <= y0 and y0 != y1:
            return x0 + (x1 - x0) * (y0 - y) / (y0 - y1)
    return 0


def main():
    o = []
    add = o.append
    add('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">')
    add(f'<rect x="12" y="12" width="232" height="232" rx="52" fill="#f3ead8" stroke="{OUT}" stroke-width="5"/>')
    # the shadow on the paper, then the ink drop under the nib
    add('<g transform="translate(137 135) rotate(40) scale(1.14)"><ellipse cx="10" cy="-20" rx="30" ry="84" fill="#e2d5ba"/></g>')
    add(f'<path d="M44 200 C34 214 32 226 44 228 C56 230 58 216 44 200 Z" fill="{INK}" stroke="{OUT}" stroke-width="3.5" stroke-linejoin="round"/>')
    add('<ellipse cx="41" cy="220" rx="2.6" ry="3.6" fill="#6f8ca3"/>')
    add('<g transform="translate(128 124) rotate(40) scale(1.14)">')
    # the two halves of the vane, each with a deeper tone by the shaft
    add(f'<path d="{curve(LEFT)} L0 34 Z" fill="{LIT}"/>')
    inner = [(x * .45, y) for x, y in LEFT]
    add(f'<path d="{curve(inner)} L0 34 Z" fill="{LIT2}"/>')
    add(f'<path d="{curve(RIGHT)} L0 40 Z" fill="{SHADE}"/>')
    tip = [(x, y) for x, y in RIGHT if y <= -46]
    add(f'<path d="M0 -46 L{tip[0][0]} {tip[0][1]} {curve(tip)[1:].replace("M", "L", 1)} Z" fill="{SHADE2}"/>')
    # barbs: from the shaft up and out to near the edge
    b = []
    for y in range(26, -100, -9):
        for pts, s in ((LEFT, -1), (RIGHT, 1)):
            ye = y - 10
            xe = edge_x(pts, ye) * .86
            if abs(xe) < 4: continue
            b.append(f"M0 {y} Q{xe * .5:.1f} {y - 2:.1f} {xe:.1f} {ye:.1f}")
    add(f'<path d="{" ".join(b)}" fill="none" stroke="{OUT}" stroke-opacity=".3" stroke-width="1.5" stroke-linecap="round"/>')
    # the vane's outline
    for pts in (LEFT, RIGHT):
        add(f'<path d="{curve(pts)}" fill="none" stroke="{OUT}" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/>')
    # the shaft: thick and pale at the quill, thinning to the tip
    add(f'<path d="M0 96 L0 -104" stroke="{OUT}" stroke-width="9" stroke-linecap="round"/>')
    add('<path d="M0 92 L0 20" stroke="#f7efdd" stroke-width="4.4" stroke-linecap="round"/>')
    add('<path d="M0 20 L0 -96" stroke="#f7efdd" stroke-width="2.4" stroke-linecap="round"/>')
    # the nib: the quill cut to a point, dark with ink, its slit
    add(f'<path d="M-6.5 86 L6.5 86 L1 112 L-1 112 Z" fill="{INK}" stroke="{OUT}" stroke-width="3.5" stroke-linejoin="round"/>')
    add('<path d="M0 94 L0 106" stroke="#9fb4c4" stroke-width="1.5" stroke-linecap="round"/>')
    # a glint on the lit half
    add('<path d="M-9 -6 Q-14 -24 -12 -40" fill="none" stroke="#ffffff" stroke-width="3" stroke-linecap="round"/>')
    add('</g></svg>')
    dst = os.path.join(os.path.dirname(os.path.abspath(__file__)), "io.github.plume.Editor.svg")
    with open(dst, "w") as f: f.write("\n".join(o) + "\n")
    print(dst)


if __name__ == "__main__":
    main()
