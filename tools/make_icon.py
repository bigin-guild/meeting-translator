"""Writes assets/app.ico from the tray icon drawing (used by the .exe build and the window icon).
Each size is drawn on its own (not shrunk from 256 px), so the small ones stay sharp."""
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
from mt.tray import icon_image  # noqa: E402

SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
out = ROOT / "assets" / "app.ico"
out.parent.mkdir(exist_ok=True)
imgs = [icon_image("on", s) for s in SIZES]
imgs[-1].save(out, format="ICO", sizes=[(s, s) for s in SIZES], append_images=imgs[:-1])
print(out)
