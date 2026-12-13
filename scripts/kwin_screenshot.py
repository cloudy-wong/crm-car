#!/usr/bin/env python3
"""KWin ScreenShot2 截图（绕开 spectacle 的 ~/.config 写入限制）。

用法：python3 scripts/kwin_screenshot.py <out.png> [x y w h]
"""
import os
import sys
import threading

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib  # noqa: E402


def capture(path: str, x: int = 0, y: int = 0, w: int = 1920, h: int = 1080) -> dict:
    expected = w * h * 4
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    r, wfd = os.pipe()
    chunks: list[bytes] = []
    errors: list[BaseException] = []

    def reader() -> None:
        try:
            got = 0
            while got < expected:
                chunk = os.read(r, 1 << 20)
                if not chunk:
                    break
                chunks.append(chunk)
                got += len(chunk)
            os.close(r)
        except BaseException as exc:  # pragma: no cover
            errors.append(exc)

    thread = threading.Thread(target=reader, daemon=True)
    thread.start()
    fdlist = Gio.UnixFDList.new()
    idx = fdlist.append(wfd)
    params = GLib.Variant("(iiuua{sv}h)", (x, y, w, h, {}, idx))
    try:
        out, _ = bus.call_with_unix_fd_list_sync(
            "org.kde.KWin",
            "/org/kde/KWin/ScreenShot2",
            "org.kde.KWin.ScreenShot2",
            "CaptureArea",
            params,
            None,
            Gio.DBusCallFlags.NONE,
            10_000,
            fdlist,
            None,
        )
    finally:
        os.close(wfd)
    thread.join(10)
    if errors:
        raise errors[0]
    raw = b"".join(chunks)
    value = out.unpack()
    if isinstance(value, tuple):
        value = value[0]
    meta = {k: (v.unpack() if hasattr(v, "unpack") else v) for k, v in dict(value).items()}
    width = int(meta.get("width", w))
    height = int(meta.get("height", h))
    stride = int(meta.get("stride", width * 4))
    fmt = int(meta.get("format", 4))
    if len(raw) < stride * height:
        raise RuntimeError(f"截图数据不完整：{len(raw)} < {stride * height}")
    from PIL import Image

    rawmode = "BGRA" if fmt in (4, 5, 6, 7) else "RGBA"
    image = Image.frombytes("RGBA", (width, height), raw, "raw", rawmode, stride)
    image.putalpha(255)
    image.save(path)
    return {"width": width, "height": height, "stride": stride, "format": fmt, "bytes": len(raw)}


if __name__ == "__main__":
    args = [int(v) for v in sys.argv[2:6]] if len(sys.argv) >= 6 else []
    print(capture(sys.argv[1] if len(sys.argv) > 1 else "/tmp/shot.png", *args))
