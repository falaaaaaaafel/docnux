"""Draw the tray icon as raw ARGB (network byte order) in the sizes panels ask for. Needs rsvg-convert and Pillow. Run from crates/app."""
import io, subprocess
from PIL import Image

out = b""
for n in (16, 22, 24, 32, 48, 64):
    im = Image.open(io.BytesIO(subprocess.run(["rsvg-convert", "-w", str(n), "-h", str(n), "assets/tray.svg"], capture_output=True, check=True).stdout)).convert("RGBA")
    px = im.tobytes()
    out += bytes(v for i in range(0, len(px), 4) for v in (px[i + 3], *px[i:i + 3]))
open("assets/tray.argb", "wb").write(out)
print(len(out), "bytes")
