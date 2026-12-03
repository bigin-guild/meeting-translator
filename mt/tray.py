"""System tray icon (pystray): status dot + quick toggles."""
from __future__ import annotations

from typing import Callable

COLORS = {"off": (140, 146, 156), "on": (46, 157, 74), "starting": (214, 160, 20), "error": (211, 51, 51),
          "paused": (59, 130, 246)}


def icon_image(state: str, size: int = 64):
    """Meeting group (three people) on a status-coloured rounded tile. Drawn on a 64-unit grid scaled
    to `size` and supersampled, so every size (tray 64 px, .ico 16..256 px) gets clean, centred shapes."""
    from PIL import Image, ImageDraw
    ss = 4 if size < 128 else 2  # supersample factor
    big = size * ss
    k = big / 64

    def box(x0, y0, x1, y1):
        return tuple(round(v * k) for v in (x0, y0, x1, y1))

    img = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    c = (*COLORS.get(state, COLORS["off"]), 255)
    w = (255, 255, 255, 255)
    side = (255, 255, 255, 190)  # people at the sides sit behind, slightly faded
    d.rounded_rectangle(box(2, 2, 62, 62), radius=round(13 * k), fill=c)

    def person(cx, head_y, r, body_w, body_top, fill, gap=0):
        # head circle + shoulders (top half of an ellipse, flat at the bottom); `gap` draws a
        # tile-coloured halo first so the front person stands out from the ones behind
        bw = body_w / 2
        if gap:
            d.ellipse(box(cx - r - gap, head_y - r - gap, cx + r + gap, head_y + r + gap), fill=c)
            d.pieslice(box(cx - bw - gap, body_top - gap, cx + bw + gap, body_top + 2 * (52 - body_top) + gap),
                       180, 360, fill=c)
        d.ellipse(box(cx - r, head_y - r, cx + r, head_y + r), fill=fill)
        d.pieslice(box(cx - bw, body_top, cx + bw, body_top + 2 * (52 - body_top)), 180, 360, fill=fill)

    small = size <= 20  # tiny icons: fewer, bolder shapes or they blur
    if not small:
        person(16, 25, 6, 22, 37, side)
        person(48, 25, 6, 22, 37, side)
    person(32, 22 if not small else 20, 8 if not small else 10, 28 if not small else 36,
           35 if not small else 34, w, gap=3 if not small else 0)
    return img.resize((size, size), Image.LANCZOS)


class Tray:
    """Callbacks are invoked on the tray thread; the app must marshal them to Tk."""

    def __init__(self, title: str, actions: dict[str, Callable[[], None]], checked: dict[str, Callable[[], bool]]):
        import pystray
        from pystray import Menu, MenuItem as Item
        self.pystray = pystray
        a, c = actions, checked
        menu = Menu(
            Item("Hiện cửa sổ", lambda: a["show"](), default=True),
            Item("Thu gọn (thanh nổi)", lambda: a["compact"]()),
            Item(lambda _i: "Dừng dịch" if c["running"]() else "Bắt đầu dịch", lambda: a["run"]()),
            Item(lambda _i: "Tiếp tục dịch" if c["paused"]() else "Tạm dừng", lambda: a["pause"](),
                 enabled=lambda _i: c["running"]()),
            Menu.SEPARATOR,
            Item("Dùng giọng thật (không dịch lời tôi)", lambda: a["real_voice"](),
                 checked=lambda _i: c["real_voice"]()),
            Item("Phụ đề", lambda: a["captions"](), checked=lambda _i: c["captions"]()),
            Item("Chỉnh vị trí phụ đề", lambda: a["edit"](), checked=lambda _i: c["edit"]()),
            Item("Transcript trực tiếp", lambda: a["live_transcript"]()),
            Item("Ghi chú", lambda: a["notes"]()),
            Menu.SEPARATOR,
            Item("Mở thư mục biên bản", lambda: a["transcripts"]()),
            Item("Thoát", lambda: a["quit"]()),
        )
        self.icon = pystray.Icon("meeting-translator", icon_image("off"), title, menu)
        self.icon.run_detached()

    def set_state(self, state: str, tooltip: str):
        self.icon.icon = icon_image(state)
        self.icon.title = tooltip
        self.icon.update_menu()

    def stop(self):
        try:
            self.icon.stop()
        except Exception:
            pass
