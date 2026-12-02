"""System tray icon (pystray): status dot + quick toggles."""
from __future__ import annotations

from typing import Callable

COLORS = {"off": (140, 146, 156), "on": (46, 157, 74), "starting": (214, 160, 20), "error": (211, 51, 51),
          "paused": (59, 130, 246)}


def icon_image(state: str, size: int = 64):
    """Speech bubble with two caption lines, status-coloured. Drawn on a 64-unit grid scaled to
    `size` and supersampled, so every size (tray 64 px, .ico 16..256 px) gets clean, centred shapes."""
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
    d.rounded_rectangle(box(2, 5, 62, 47), radius=round(11 * k), fill=c)
    d.polygon([(round(x * k), round(y * k)) for x, y in ((13, 44), (31, 44), (10, 61))], fill=c)
    # tiny icons get fatter lines, or they blur into the bubble when shrunk
    t = 9 if size <= 24 else 7
    y1 = 26 - t - 2
    y2 = 26 + 2
    d.rounded_rectangle(box(12, y1, 52, y1 + t), radius=round(t / 2 * k), fill=w)
    d.rounded_rectangle(box(12, y2, 40, y2 + t), radius=round(t / 2 * k), fill=w)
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
