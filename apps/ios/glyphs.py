#!/usr/bin/env python3
"""Writes App/Glyphs.swift: the phone's icons, taken from the desktop app's own Lucide outlines so both apps draw
the same picture for the same thing. Run it from this folder after an icon is added to the list below or changed on
the desktop.

The desktop keeps its icons as `lucide!(NAME, "lb-id", r#"<svg elements>"#)` in apps/desktop/src. An icon the phone
needs that the desktop has no use for yet is kept under EXTRA, copied from Lucide (ISC, see THIRD_PARTY_NOTICES.md).
Every element becomes a path's `d`, which `svgPath` in Avatar.swift draws, so the phone needs no SVG reader of its own.
"""

import glob
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
DESKTOP = os.path.join(HERE, "..", "desktop", "src")
OUT = os.path.join(HERE, "App", "Glyphs.swift")

# The icons the phone draws, by the Lucide name. The Swift case is the name in lower camel case.
NEEDED = """
archive arrow-left-right arrow-up bell bell-off bot check chevron-down chevron-left chevron-right chevron-up chevrons-up-down
circle circle-alert circle-check circle-minus circle-question-mark circle-x clock compass external-link file flag
git-branch globe history image info key-round layout-grid list-todo log-out message-circle move-right panel-right
pause pencil pin pin-off play plug plus rotate-cw scroll-text search server settings settings-2 shield-check
sliders-horizontal sparkles square square-pen sticky-note sun table terminal trash trending-down trending-up
triangle-alert user-round users wifi-off x copy reply mic smile-plus phone phone-off
cpu brain folder link-2 audio-lines chart-column lock download volume-2 ellipsis mail-open circle-dot
keyboard eraser mouse-pointer monitor
""".split()

# Lucide icons the desktop does not draw yet, as lucide-react 0.542.0 ships them.
EXTRA = {
    "arrow-left-right": '<path d="M8 3 4 7l4 4"/><path d="M4 7h16"/><path d="m16 21 4-4-4-4"/><path d="M20 17H4"/>',
    "chevron-up": '<path d="m18 15-6-6-6 6"/>',
    "circle": '<circle cx="12" cy="12" r="10"/>',
    "circle-alert": '<circle cx="12" cy="12" r="10"/><line x1="12" x2="12" y1="8" y2="12"/>'
    '<line x1="12" x2="12.01" y1="16" y2="16"/>',
    "circle-check": '<circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/>',
    "circle-minus": '<circle cx="12" cy="12" r="10"/><path d="M8 12h8"/>',
    "circle-question-mark": '<circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/>'
    '<path d="M12 17h.01"/>',
    "circle-x": '<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>',
    "mic": '<path d="M12 19v3"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><rect x="9" y="2" width="6" height="13" rx="3"/>',
    "phone": '<path d="M13.832 16.568a1 1 0 0 0 1.213-.303l.355-.465A2 2 0 0 1 17 15h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2A18'
    ' 18 0 0 1 2 4a2 2 0 0 1 2-2h3a2 2 0 0 1 2 2v3a2 2 0 0 1-.8 1.6l-.468.351a1 1 0 0 0-.292 1.233 14 14 0 0 0 6.392'
    ' 6.384"/>',
    "phone-off": '<path d="M10.1 13.9a14 14 0 0 0 3.732 2.668 1 1 0 0 0 1.213-.303l.355-.465A2 2 0 0 1 17 15h3a2 2 0 0 1 2'
    ' 2v3a2 2 0 0 1-2 2 18 18 0 0 1-12.728-5.272"/><path d="M22 2 2 22"/><path d="M4.76 13.582A18 18 0 0 1 2 4a2 2 0 0'
    ' 1 2-2h3a2 2 0 0 1 2 2v3a2 2 0 0 1-.8 1.6l-.468.351a1 1 0 0 0-.292 1.233 14 14 0 0 0 .244.473"/>',
    "flag": '<path d="M4 22V4a1 1 0 0 1 .4-.8A6 6 0 0 1 8 2c3 0 5 2 7.333 2q2 0 3.067-.8A1 1 0 0 1 20 4v10a1 1 0 0 1-.4'
    '.8A6 6 0 0 1 16 16c-3 0-5-2-8-2a6 6 0 0 0-4 1.528"/>',
    "keyboard": '<path d="M10 8h.01"/><path d="M12 12h.01"/><path d="M14 8h.01"/><path d="M16 12h.01"/><path d="M18 8h.01"/>'
    '<path d="M6 8h.01"/><path d="M7 16h10"/><path d="M8 12h.01"/><rect width="20" height="16" x="2" y="4" rx="2"/>',
    "eraser": '<path d="M21 21H8a2 2 0 0 1-1.42-.587l-3.994-3.999a2 2 0 0 1 0-2.828l10-10a2 2 0 0 1 2.829 0l5.999 6a2 2 0'
    ' 0 1 0 2.828L12.834 21"/><path d="m5.082 11.09 8.828 8.828"/>',
    "mouse-pointer": '<path d="M12.586 12.586 19 19"/><path d="M3.688 3.037a.497.497 0 0 0-.651.651l6.5 15.999a.501.501 0'
    ' 0 0 .947-.062l1.569-6.083a2 2 0 0 1 1.448-1.479l6.124-1.579a.5.5 0 0 0 .063-.947z"/>',
    "monitor": '<rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/>'
    '<line x1="12" x2="12" y1="17" y2="21"/>',
    "log-out": '<path d="m16 17 5-5-5-5"/><path d="M21 12H9"/><path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/>',
    "table": '<path d="M12 3v18"/><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 9h18"/>'
    '<path d="M3 15h18"/>',
    "wifi-off": '<path d="M12 20h.01"/><path d="M8.5 16.429a5 5 0 0 1 7 0"/><path d="M5 12.859a10 10 0 0 1 5.17-2.69"/>'
    '<path d="M19 12.859a10 10 0 0 0-2.007-1.523"/><path d="M2 8.82a15 15 0 0 1 4.177-2.643"/>'
    '<path d="M22 8.82a15 15 0 0 0-11.288-3.764"/><path d="m2 2 20 20"/>',
}


def desktop_icons():
    found = {}
    for path in glob.glob(os.path.join(DESKTOP, "**", "*.rs"), recursive=True):
        text = open(path, encoding="utf-8").read()
        for m in re.finditer(r'lucide(?:_icon)?!\(\s*[A-Z_0-9]+,\s*"lb-([a-z0-9-]+)",\s*r#"(.*?)"#', text, re.S):
            found[m.group(1)] = m.group(2)
    return found


def num(attrs, key, default="0"):
    return float(attrs.get(key, default))


def fmt(n):
    return ("%g" % n)


def to_paths(body):
    """Each SVG element of an icon as a path's `d`."""
    out = []
    for tag, raw in re.findall(r"<(\w+)\s([^>]*?)/?>", body):
        a = dict(re.findall(r'([\w-]+)="([^"]*)"', raw))
        if tag == "path":
            out.append(a["d"])
        elif tag == "circle" or tag == "ellipse":
            cx, cy = num(a, "cx"), num(a, "cy")
            rx = num(a, "r") if tag == "circle" else num(a, "rx")
            ry = num(a, "r") if tag == "circle" else num(a, "ry")
            out.append(f"M{fmt(cx - rx)} {fmt(cy)}A{fmt(rx)} {fmt(ry)} 0 1 0 {fmt(cx + rx)} {fmt(cy)}"
                       f"A{fmt(rx)} {fmt(ry)} 0 1 0 {fmt(cx - rx)} {fmt(cy)}Z")
        elif tag == "line":
            out.append(f"M{fmt(num(a, 'x1'))} {fmt(num(a, 'y1'))}L{fmt(num(a, 'x2'))} {fmt(num(a, 'y2'))}")
        elif tag in ("polyline", "polygon"):
            pts = re.findall(r"-?[\d.]+", a["points"])
            pairs = [f"{pts[i]} {pts[i + 1]}" for i in range(0, len(pts), 2)]
            out.append("M" + "L".join(pairs) + ("Z" if tag == "polygon" else ""))
        elif tag == "rect":
            x, y, w, h = num(a, "x"), num(a, "y"), num(a, "width"), num(a, "height")
            rx = num(a, "rx", a.get("ry", "0"))
            ry = num(a, "ry", a.get("rx", "0"))
            if rx == 0:
                out.append(f"M{fmt(x)} {fmt(y)}H{fmt(x + w)}V{fmt(y + h)}H{fmt(x)}Z")
            else:
                arc = f"A{fmt(rx)} {fmt(ry)} 0 0 1"
                out.append(f"M{fmt(x + rx)} {fmt(y)}H{fmt(x + w - rx)}{arc} {fmt(x + w)} {fmt(y + ry)}"
                           f"V{fmt(y + h - ry)}{arc} {fmt(x + w - rx)} {fmt(y + h)}H{fmt(x + rx)}"
                           f"{arc} {fmt(x)} {fmt(y + h - ry)}V{fmt(y + ry)}{arc} {fmt(x + rx)} {fmt(y)}Z")
        elif tag in ("g", "svg"):
            continue
        else:
            raise SystemExit(f"glyphs.py: no way to draw <{tag}>")
    return out


def camel(name):
    head, *rest = name.split("-")
    word = head + "".join(p[:1].upper() + p[1:] for p in rest)
    return word if not word[:1].isdigit() else "_" + word


def main():
    desktop = desktop_icons()
    lines = [
        "// Written by glyphs.py from the desktop app's Lucide outlines; change the script, not this file.",
        "// Lucide, ISC License, Copyright (c) 2026 Lucide Icons and Contributors: see THIRD_PARTY_NOTICES.md.",
        "",
        "import Foundation",
        "",
        "/// An icon of the app, drawn as the desktop draws it: Lucide's outline in a 24 by 24 box.",
        "enum Glyph: String, CaseIterable, Sendable {",
    ]
    bodies = {}
    for name in sorted(NEEDED):
        body = desktop.get(name) or EXTRA.get(name)
        if body is None:
            raise SystemExit(f"glyphs.py: {name} is neither on the desktop nor under EXTRA")
        bodies[name] = to_paths(body)
        lines.append(f'    case {camel(name)} = "{name}"')
    lines += ["", "    /// The outline's paths, each an SVG path's `d`.", "    var outline: [String] {", "        switch self {"]
    for name in sorted(NEEDED):
        parts = ", ".join('"' + d + '"' for d in bodies[name])
        lines.append(f"        case .{camel(name)}: [{parts}]")
    lines += ["        }", "    }", "}", ""]
    with open(OUT, "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    print(f"wrote {len(NEEDED)} icons to {os.path.relpath(OUT, HERE)}")


main()
