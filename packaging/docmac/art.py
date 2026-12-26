"""Draw DocMac.icns and the picture behind the icons of the DMG. Needs rsvg-convert, Pillow and the Inter font. Run from packaging/docmac."""
import io, re, subprocess
from PIL import Image


def png(svg, w, h):
    return Image.open(io.BytesIO(subprocess.run(["rsvg-convert", "-w", str(w), "-h", str(h)], input=svg.encode(), capture_output=True, check=True).stdout)).convert("RGBA")


# ---- icon: the penguin of assets/icon.svg on the tile that macOS uses, 824 of 1024 with continuous corners ----
W, R = 824, 185.4
corner = [(1.528665, 0), (1.088493, 0), (.868407, 0), (.631494, .074911), (.372824, .169060), (.169060, .372824), (.074911, .631494), (0, .868407), (0, 1.088493), (0, 1.528665)]
path = ""
for turn in range(4):
    pts = []
    for a, b in corner:
        x, y = W - a * R, b * R
        for _ in range(turn): x, y = W - y, x
        pts.append(f"{x + 100:.2f} {y + 100:.2f}")
    path += ("L" if path else "M") + pts[0] + "".join(f"C{pts[i]} {pts[i + 1]} {pts[i + 2]}" for i in (1, 4, 7))
src = open("../../crates/app/assets/icon.svg").read()
defs = re.search(r"<defs>(.*?)<clipPath", src, re.S)[1]
body = re.search(r'<g clip-path="url\(#tile\)">(.*?)</g>(.*)</svg>', src, re.S)
# 240 units of the drawing, from 8 to 248, become the 824 of the tile
icon = f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><defs>{defs}<clipPath id="tile"><path d="{path}Z"/></clipPath>
<filter id="s" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="12"/></filter></defs>
<path d="{path}Z" transform="translate(0 12)" fill="#000" fill-opacity=".3" filter="url(#s)"/>
<g clip-path="url(#tile)"><g transform="translate(100 100) scale({W / 240}) translate(-8 -8)">{body[1]}{body[2]}</g></g></svg>'''
sizes = {n: png(icon, n, n) for n in (16, 32, 64, 128, 256, 512, 1024)}
sizes[1024].save("DocMac.icns", append_images=[sizes[n] for n in (16, 32, 64, 128, 256, 512)])


# ---- DMG window: 660 by 420, drag in the upper half, first launch below ----
INK, SOFT, LINE, TEAL = "#1a1816", "#5f5a52", "#d8d2c5", "#0c6f60"
t = lambda x, y, s, size=13, fill=INK, w=400, a="start": f'<text x="{x}" y="{y}" font-family="Inter" font-size="{size}" font-weight="{w}" fill="{fill}" text-anchor="{a}">{s}</text>'
steps = [("Open DocMac once.", "macOS says it cannot check it."), ("Open Privacy & Security", "in System Settings, scroll down."), ("Choose Open Anyway.", "Only needed the first time.")]


def art(i, x):
    """A small drawing of each step."""
    o = f'<g transform="translate({x} 290)">'
    o += f'<rect width="180" height="64" rx="10" fill="#fff" stroke="{LINE}"/>'
    if i == 0:
        o += f'<rect x="14" y="14" width="36" height="36" rx="9" fill="{TEAL}"/>' + t(32, 38, "!", 20, "#fff", 600, "middle")
        o += t(62, 29, "“DocMac” Not Opened", 9.5, INK, 600) + f'<rect x="62" y="37" width="104" height="16" rx="5" fill="#e9e5db"/>' + t(114, 48.500, "Done", 9, INK, 500, "middle")
    elif i == 1:
        for k, (name, on) in enumerate((("General", 0), ("Privacy &amp; Security", 1), ("Desktop &amp; Dock", 0))):
            if on: o += f'<rect x="8" y="{6 + k * 18}" width="164" height="16" rx="5" fill="{TEAL}"/>'
            o += t(18, 17.500 + k * 18, name, 9.5, "#fff" if on else SOFT, 500 if on else 400)
    else:
        o += t(14, 23, "“DocMac” was blocked…", 9.5, INK, 600)
        o += f'<rect x="102" y="35" width="70" height="18" rx="5" fill="{TEAL}"/>' + t(137, 47.500, "Open Anyway", 9, "#fff", 600, "middle")
    return o + "</g>"


dmg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 660 420"><rect width="660" height="420" fill="#f4f1ea"/>'
# Finder writes the names below the icons in black, or in white when the Mac is in dark mode. Both read well on this green.
dmg += f'<rect width="660" height="236" fill="#378273"/>' + t(330, 40, "Drag DocMac to Applications", 17, "#fff", 600, "middle")
dmg += f'<path d="M290 128H370M356 114L370 128L356 142" fill="none" stroke="#fff" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>'
dmg += t(30, 266, "The first time you open it", 13, INK, 600)
for i, (a, b) in enumerate(steps):
    x = 30 + i * 210
    dmg += art(i, x) + t(x, 376, f"{i + 1}. {a.replace('&', '&amp;')}", 12, INK, 600) + t(x, 393, b, 12, SOFT)
dmg += "</svg>"
for k, name in ((1, "background.png"), (2, "background@2x.png")): png(dmg, 660 * k, 420 * k).convert("RGB").save(name, optimize=True)
