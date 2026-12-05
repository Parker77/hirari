#!/usr/bin/env python3
"""Generate multi-resolution Windows hirari.ico (16, 32, 48, 256 px) from Hirari's logo geometry.

Zero external dependencies (Python stdlib only). Uses 4x supersampled anti-aliasing
and PNG-in-ICO encoding (supported natively since Windows Vista).
"""

from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path

# Colors matching apps/windows/assets/hirari-logo.svg (Kinari seal + Shu-iro ink)
BG_RGBA = (0xFB, 0xF9, 0xF4, 0xFF)
INK_RGBA = (0x8B, 0x20, 0x13, 0xFF)

# Exact cubic Bezier segments from hirari-logo.svg (64x64 viewBox)
HI_BEZIERS = [
    ((16.0, 23.5), (21.0, 20.5), (25.5, 19.5), (28.5, 18.5)),
    ((28.5, 18.5), (23.5, 28.5), (20.0, 38.5), (24.5, 44.5)),
    ((24.5, 44.5), (29.0, 50.2), (38.5, 47.5), (42.0, 38.5)),
    ((42.0, 38.5), (44.8, 31.2), (43.2, 22.8), (41.2, 18.2)),
    ((41.2, 18.2), (44.5, 22.2), (47.8, 25.2), (50.8, 26.8)),
]


def sample_beziers(steps_per_seg: int = 48) -> list[tuple[float, float]]:
    pts: list[tuple[float, float]] = []
    for p0, p1, p2, p3 in HI_BEZIERS:
        for i in range(steps_per_seg + 1):
            t = i / steps_per_seg
            mt = 1.0 - t
            x = mt**3 * p0[0] + 3 * mt**2 * t * p1[0] + 3 * mt * t**2 * p2[0] + t**3 * p3[0]
            y = mt**3 * p0[1] + 3 * mt**2 * t * p1[1] + 3 * mt * t**2 * p2[1] + t**3 * p3[1]
            pts.append((x, y))
    return pts


def dist_point_to_segment_sq(
    px: float, py: float, ax: float, ay: float, bx: float, by: float
) -> float:
    dx = bx - ax
    dy = by - ay
    l2 = dx * dx + dy * dy
    if l2 == 0.0:
        return (px - ax) ** 2 + (py - ay) ** 2
    t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / l2))
    proj_x = ax + t * dx
    proj_y = ay + t * dy
    return (px - proj_x) ** 2 + (py - proj_y) ** 2


def sd_rounded_box(px: float, py: float, cx: float, cy: float, hx: float, hy: float, r: float) -> float:
    qx = abs(px - cx) - hx + r
    qy = abs(py - cy) - hy + r
    return math.hypot(max(qx, 0.0), max(qy, 0.0)) + min(max(qx, qy), 0.0) - r


def render_png(size: int, polyline: list[tuple[float, float]]) -> bytes:
    # Slightly thicker stroke at tiny 16px size for crisp taskbar legibility
    stroke_r = 2.65 if size <= 24 else 2.25
    border_half = 1.85 if size <= 24 else 1.55
    stroke_r_sq = stroke_r * stroke_r

    ss = 4 if size <= 64 else 2
    inv_ss2 = 1.0 / (ss * ss)
    segs = [(polyline[i][0], polyline[i][1], polyline[i + 1][0], polyline[i + 1][1]) for i in range(len(polyline) - 1)]

    raw_rows = bytearray()
    for y in range(size):
        raw_rows.append(0)  # PNG filter type 0 (None)
        for x in range(size):
            r_acc = g_acc = b_acc = a_acc = 0.0
            for sy in range(ss):
                vy = (y + (sy + 0.5) / ss) * (64.0 / size)
                for sx in range(ss):
                    vx = (x + (sx + 0.5) / ss) * (64.0 / size)
                    sd = sd_rounded_box(vx, vy, 32.0, 32.0, 28.0, 28.0, 8.0)
                    if sd > border_half:
                        continue  # transparent outside seal
                    if abs(sd) <= border_half:
                        c = INK_RGBA
                    else:
                        # Inside seal: test distance to 'ひ' stroke
                        hit = False
                        if 12.0 <= vx <= 54.0 and 14.0 <= vy <= 52.0:
                            for ax, ay, bx, by in segs:
                                if dist_point_to_segment_sq(vx, vy, ax, ay, bx, by) <= stroke_r_sq:
                                    hit = True
                                    break
                        c = INK_RGBA if hit else BG_RGBA
                    r_acc += c[0]
                    g_acc += c[1]
                    b_acc += c[2]
                    a_acc += c[3]
            if a_acc > 0.0:
                raw_rows.append(round(r_acc / (a_acc / 255.0)))
                raw_rows.append(round(g_acc / (a_acc / 255.0)))
                raw_rows.append(round(b_acc / (a_acc / 255.0)))
                raw_rows.append(round(a_acc * inv_ss2))
            else:
                raw_rows.extend((0, 0, 0, 0))

    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw_rows), 9)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


def build_ico(out_path: Path) -> None:
    sizes = [16, 32, 48, 256]
    polyline = sample_beziers()
    pngs = [(sz, render_png(sz, polyline)) for sz in sizes]

    # ICO header: reserved=0, type=1 (icon), count=len(pngs)
    header = struct.pack("<HHH", 0, 1, len(pngs))
    dir_entries = bytearray()
    offset = 6 + 16 * len(pngs)
    for sz, data in pngs:
        dim = 0 if sz == 256 else sz
        dir_entries.extend(struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset))
        offset += len(data)

    out_path.parent.mkdir(parents=True, exist_ok=True)
    with open(out_path, "wb") as f:
        f.write(header)
        f.write(dir_entries)
        for _sz, data in pngs:
            f.write(data)
    print(f"Generated {out_path} ({out_path.stat().st_size} bytes, sizes={sizes})")


if __name__ == "__main__":
    repo_root = Path(__file__).resolve().parent.parent
    build_ico(repo_root / "apps" / "windows" / "assets" / "hirari.ico")
