"""Draw the icon of the macOS menu bar, for a light and for a dark bar. Needs rsvg-convert. Run from crates/app."""
import subprocess

mark = open("assets/mark.svg").read()
for name, ink in (("dark", "#1a1816"), ("light", "#ffffff")):
    subprocess.run(["rsvg-convert", "-w", "54", "-h", "54", "-o", f"assets/menubar-{name}.png"], input=mark.replace('fill="#000"', f'fill="{ink}"').encode(), check=True)
