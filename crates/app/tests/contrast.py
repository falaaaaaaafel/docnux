#!/usr/bin/env python3
"""Measure the text and control contrast of every theme and accent in ui/theme.slint (WCAG 2.x ratios).

Run from anywhere: python3 crates/app/tests/contrast.py. Exits with 1 when a pair is below its minimum."""
import pathlib, re, sys

src = (pathlib.Path(__file__).parent.parent / "ui/theme.slint").read_text()
num = lambda h: tuple(int(h[i:i + 2], 16) for i in range(1, len(h), 2))
over = lambda fg, bg: tuple(f * fg[3] / 255 + b * (1 - fg[3] / 255) for f, b in zip(fg, bg)) if len(fg) == 4 else fg

def lum(c):
    c = [v / 255 for v in c]
    c = [v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in c]
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]

def ratio(fg, bg):
    a, b = sorted((lum(over(fg, bg)), lum(bg)), reverse=True)
    return (a + 0.05) / (b + 0.05)

tokens = {m[1]: (num(m[2]), num(m[3])) for m in re.finditer(r"<color> ([\w-]+): dark \? (#\w+) : (#\w+);", src)}
solid = num(re.search(r"bad-solid: (#\w+)", src)[1])
accents = re.findall(r'tr\("(\w+)"\),\s*dark: (#\w+), on-dark: (#\w+), light: (#\w+)', src)
hues = [dict(re.findall(r"(\w+): (#\w{6})", m)) for m in re.findall(r"\{ (a: #\w+, b: [^}]*ink: #\w+) \}", src)]
bubbles = re.findall(r"#\w{6}", re.search(r"bubbles: \[(.*?)\]", src)[1])
flat = {k: num(re.search(rf"<color> {k}: (#\w+);", src)[1]) for k in ("on-hue", "on-hue-2", "glass", "bubble-ink")}
assert len(accents) == 6 and len(hues) == 10 and len(bubbles) == 8 and {"bg", "side", "card", "raised", "control", "text-3"} <= tokens.keys(), "theme.slint changed shape"
mix = lambda a, b, f: tuple(x * f + y * (1 - f) for x, y in zip(a, b))     # Slint's a.mix(b, f)

rows = []
for i, theme in enumerate(("dark", "light")):
    t = {k: v[i] for k, v in tokens.items()}
    for base in ("bg", "side", "card", "card-hi", "raised"):
        fills = {base: t[base], base + "+control": over(t["control"], t[base])}
        for name, fill in fills.items():
            for fg in ("text", "text-2", "text-3"):
                rows.append((theme, fg, name, ratio(t[fg], fill), 4.5))
        for fg in ("good", "warn", "bad"):
            rows.append((theme, fg, base, ratio(t[fg], t[base]), 4.5))
    rows.append((theme, "line-strong", "bg", ratio(t["line-strong"], t["bg"]), 3))
    for tone in ("good", "warn", "bad"):    # tier pills and status chips
        rows.append((theme, "text", tone + " pill", ratio(t["text"], mix(t[tone], t["card"], 0.13)), 4.5))
        rows.append((theme, tone, tone + " chip", ratio(t[tone], mix(t[tone], t["card"], 0.15)), 3))
    for i, h in enumerate(hues):
        c = num(h["glow" if theme == "dark" else "ink"])
        rows.append((theme, "hue icon", f"chip {i}", ratio(c, mix(c, t["card"], 0.15)), 3))
        rows.append((theme, "hue bar", f"card {i}", ratio(c, t["card"]), 3))
    rows.append((theme, "white", "bad-solid", ratio((255, 255, 255), solid), 4.5))
    for name, dark, on, light in accents:
        a, label = (num(dark), num(on)) if theme == "dark" else (num(light), (255, 255, 255))
        rows.append((theme, "label", name, ratio(label, a), 4.5))
        for base in ("bg", "side", "card"):
            rows.append((theme, name, base, ratio(a, t[base]), 3))

# gradients and bubbles look the same in both themes
for i, h in enumerate(hues):
    for stop in "abc":
        fill = num(h[stop])
        rows.append(("both", "on-hue", f"hue {i}{stop}", ratio(flat["on-hue"], fill), 4.5))
        rows.append(("both", "on-hue-2", f"hue {i}{stop}", ratio(flat["on-hue-2"], fill), 4.5))
    rows.append(("both", "bright label", f"hue {i}b", ratio(num(h["b"]), (255, 255, 255)), 4.5))
    rows.append(("both", "white", f"glass on {i}c", ratio((255, 255, 255), over(flat["glass"], num(h["c"]))), 4.5))
for b in bubbles:
    rows.append(("both", "bubble-ink", b, ratio(flat["bubble-ink"], mix(num(b), flat["bubble-ink"], 0.85)), 4.5))

bad = [r for r in rows if r[3] < r[4]]
for theme, fg, bg, got, need in (rows if "-v" in sys.argv else bad):
    print(f"{'FAIL' if got < need else 'ok  '} {theme:5} {fg:11} on {bg:15} {got:5.2f} (min {need})")
print(f"{len(rows)} pairs, {len(bad)} below the minimum")
sys.exit(bool(bad))
