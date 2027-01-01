#!/usr/bin/env python3
"""Procedural high-detail 9-slice metallic frame generator for KulzzEngine.

Pipeline:
  1. Continuous periodic rail heightfield (x/y tile span 192 px, rib period 24 px)
  2. Stepped chamfered corner caps, collar cuffs, enamel lozenges, hex bolts, gusset rivets
  3. Periodic brushed grain + micro-scratches + forged bevels
  4. Sobel 3x3 world-space normals + multi-radius cavity AO (pure NumPy box blur)
  5. Top-left warm key light + cool bottom-right fill + metallic Blinn-Phong + patina in crevices
  6. Exports 384x384 RGBA PNG + visual verification sheet (raw / 2x corner / tiled 9-slice mockup)
"""

from __future__ import annotations

import argparse
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw

SIZE = 384
CORNER = 96       # 1/4 of texture (matches viewBox 0..96 / slice=24 ratio 4x)
MID = SIZE - 2 * CORNER  # 192 px tileable middle span (8 * 24 px ribs)
RIB_PERIOD = 24.0


def smoothstep(e0: float, e1: float, x: np.ndarray) -> np.ndarray:
    t = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def sd_hexagon(dx: np.ndarray, dy: np.ndarray, r: float) -> np.ndarray:
    k0, k1, k2 = -0.866025404, 0.5, 0.577350269
    px = np.abs(dx)
    py = np.abs(dy)
    dot = np.minimum(k0 * px + k1 * py, 0.0)
    px = px - 2.0 * dot * k0
    py = py - 2.0 * dot * k1
    px = px - np.clip(px, -k2 * r, k2 * r)
    py = py - r
    return np.hypot(px, py) * np.sign(py)


def box_blur(img: np.ndarray, r: int) -> np.ndarray:
    if r <= 0:
        return img
    k = 2 * r + 1
    p = np.pad(img, ((0, 0), (r, r)), mode="edge")
    cs = np.pad(np.cumsum(p, axis=1, dtype=np.float64), ((0, 0), (1, 0)))
    tmp = (cs[:, k:] - cs[:, :-k]) / k
    p = np.pad(tmp, ((r, r), (0, 0)), mode="edge")
    cs = np.pad(np.cumsum(p, axis=0, dtype=np.float64), ((1, 0), (0, 0)))
    return ((cs[k:, :] - cs[:-k, :]) / k).astype(np.float32)


def periodic_value_noise(
    xs: np.ndarray,
    ys: np.ndarray,
    period_x: float,
    period_y: float,
    gx: int,
    gy: int,
    rng: np.random.Generator,
) -> np.ndarray:
    grid = rng.random((gy, gx), dtype=np.float32)
    fx = (xs / period_x) * gx
    fy = (ys / period_y) * gy
    ix0 = np.floor(fx).astype(np.int32) % gx
    iy0 = np.floor(fy).astype(np.int32) % gy
    ix1 = (ix0 + 1) % gx
    iy1 = (iy0 + 1) % gy
    tx = fx - np.floor(fx)
    ty = fy - np.floor(fy)
    tx = tx * tx * (3.0 - 2.0 * tx)
    ty = ty * ty * (3.0 - 2.0 * ty)
    v00 = grid[iy0, ix0]
    v10 = grid[iy0, ix1]
    v01 = grid[iy1, ix0]
    v11 = grid[iy1, ix1]
    a = v00 + (v10 - v00) * tx
    b = v01 + (v11 - v01) * tx
    return a + (b - a) * ty


def periodic_fbm(
    xs: np.ndarray,
    ys: np.ndarray,
    period_x: float,
    period_y: float,
    base_gx: int,
    base_gy: int,
    octaves: int,
    seed: int,
) -> np.ndarray:
    rng = np.random.default_rng(seed)
    acc = np.zeros_like(xs, dtype=np.float32)
    amp = 1.0
    norm = 0.0
    for i in range(octaves):
        mul = 1 << i
        acc += amp * periodic_value_noise(
            xs, ys, period_x, period_y, base_gx * mul, base_gy * mul, rng
        )
        norm += amp
        amp *= 0.5
    return acc / max(norm, 1e-6)


def make_periodic_scratches(size_u: int, size_d: int, count: int, seed: int) -> np.ndarray:
    rng = np.random.default_rng(seed)
    img = Image.new("L", (size_u, size_d), 0)
    draw = ImageDraw.Draw(img)
    for _ in range(count):
        u0 = float(rng.uniform(0, size_u))
        d0 = float(rng.uniform(2, size_d - 3))
        length = float(rng.uniform(6, 26))
        angle = float(rng.uniform(-0.45, 0.45))
        u1 = u0 + np.cos(angle) * length
        d1 = d0 + np.sin(angle) * length
        bright = int(rng.integers(90, 235))
        for shift in (-size_u, 0, size_u):
            draw.line((u0 + shift, d0, u1 + shift, d1), fill=bright, width=1)
    return np.asarray(img, dtype=np.float32) / 255.0


def eval_rail(
    u: np.ndarray,
    d: np.ndarray,
    noise_map: np.ndarray,
    brush_map: np.ndarray,
    scratch_map: np.ndarray,
) -> dict[str, np.ndarray]:
    """Cross-section along d (0 = outer rim, 63 = inner opening), periodic in u mod 192."""
    ui = np.floor(u).astype(np.int32) % MID
    di = np.clip(np.floor(d).astype(np.int32), 0, 95)
    n_pat = noise_map[di, ui]
    n_brush = brush_map[di, ui]
    scr = scratch_map[di, ui]

    h = np.zeros_like(d, dtype=np.float32)
    m_bronze = np.zeros_like(d, dtype=np.float32)
    m_steel = np.zeros_like(d, dtype=np.float32)
    m_dark = np.zeros_like(d, dtype=np.float32)
    wear = np.zeros_like(d, dtype=np.float32)

    # Outer forged contour + chamfered bronze ridge (d: 0..15)
    alpha = smoothstep(0.4, 2.0, d) * smoothstep(64.5, 62.6, d)
    outer_rim = smoothstep(0.0, 2.8, d) * smoothstep(4.6, 3.0, d)
    m_dark = np.maximum(m_dark, outer_rim)

    outer_brz = smoothstep(2.6, 4.4, d) * smoothstep(16.0, 14.0, d)
    outer_crown = 0.88 - 0.14 * ((d - 9.2) / 6.2) ** 2
    outer_crown = np.clip(outer_crown, 0.25, 0.90)
    # Fine machined groove on top outer bronze flange
    outer_groove = smoothstep(1.3, 0.2, np.abs(d - 11.8)) * outer_brz
    h = np.where(d < 15.6, np.maximum(h, outer_crown * smoothstep(1.0, 4.0, d) - 0.10 * outer_groove), h)
    m_bronze = np.maximum(m_bronze, outer_brz)
    wear = np.maximum(wear, smoothstep(1.6, 0.2, np.abs(d - 4.4)) * 0.65)
    wear = np.maximum(wear, smoothstep(1.4, 0.2, np.abs(d - 14.0)) * 0.45)

    # Recessed gunmetal channel (d: 14.5..48)
    chan = smoothstep(14.0, 17.5, d) * smoothstep(48.0, 45.0, d)
    h_chan = 0.26 + 0.04 * (n_brush - 0.5)
    h = np.where((d >= 15.6) & (d <= 47.0), h_chan, h)
    m_steel = np.maximum(m_steel, chan)

    # Diagonal forged bronze ribs repeating every RIB_PERIOD=24 px
    phase = ((u + (d - 31.0) * 0.65) % RIB_PERIOD) / RIB_PERIOD
    dist_u = np.abs(phase - 0.5) * RIB_PERIOD
    perp = dist_u / 1.1927  # true perpendicular distance to rib center
    rib_body = smoothstep(6.2, 4.2, perp) * smoothstep(14.5, 17.0, d) * smoothstep(48.0, 45.2, d)
    rib_bevel = smoothstep(6.0, 2.2, perp)
    # Subtle ridge crest down each rib
    rib_crest = 0.26 + 0.54 * rib_bevel + 0.07 * smoothstep(2.0, 0.0, perp)
    # Recessed seam shadow grooves along both sides of each rib
    rib_groove = smoothstep(1.2, 0.1, np.abs(perp - 6.0)) * chan

    h = np.where(rib_body > 0.01, np.maximum(h, rib_crest * rib_body + h * (1.0 - rib_body)), h)
    h -= 0.07 * rib_groove
    m_bronze = np.maximum(m_bronze, rib_body)
    m_steel *= (1.0 - rib_body * 0.96)
    wear = np.maximum(wear, smoothstep(1.6, 0.2, np.abs(perp - 2.6)) * rib_body * 0.55)

    # Inner bronze molding flange (d: 46..58)
    inner_brz = smoothstep(45.2, 47.4, d) * smoothstep(59.0, 56.8, d)
    inner_crown = 0.78 - 0.12 * ((d - 52.0) / 5.5) ** 2
    inner_pinstripe = smoothstep(1.1, 0.1, np.abs(d - 53.6)) * inner_brz
    h = np.where((d > 47.0) & (d <= 58.2), np.clip(inner_crown - 0.11 * inner_pinstripe, 0.2, 0.85), h)
    m_bronze = np.maximum(m_bronze, inner_brz)
    wear = np.maximum(wear, smoothstep(1.5, 0.2, np.abs(d - 47.4)) * 0.50)
    wear = np.maximum(wear, smoothstep(1.4, 0.2, np.abs(d - 56.8)) * 0.65)

    # Inner steel chamfered lip down to frame opening (d: 58..64)
    inner_lip = smoothstep(57.2, 58.8, d) * smoothstep(64.5, 62.6, d)
    h_lip = np.clip(0.55 - 0.40 * ((d - 58.0) / 6.0), 0.10, 0.60)
    h = np.where(d > 58.2, h_lip, h)
    m_steel = np.maximum(m_steel, inner_lip * 0.65)
    m_dark = np.maximum(m_dark, smoothstep(60.5, 63.0, d) * smoothstep(65.0, 62.8, d))

    # Subtle surface wear, hammered pitting, and scratches (all periodic)
    h += (n_pat - 0.5) * 0.045 * alpha
    h += (n_brush - 0.5) * 0.025 * alpha
    h -= scr * 0.055 * alpha
    wear = np.clip(wear + scr * 0.35 + smoothstep(0.62, 0.88, n_pat) * 0.18, 0.0, 1.0)

    # Soft inner drop shadow cast inward onto the panel interior (d: 62..79)
    inner_sh = smoothstep(79.0, 62.5, d) ** 1.8 * smoothstep(61.0, 63.2, d) * 0.58

    return {
        "h": h * alpha,
        "bronze": m_bronze * alpha,
        "steel": m_steel * alpha,
        "enamel": np.zeros_like(d, dtype=np.float32),
        "dark": m_dark * alpha,
        "wear": wear * alpha,
        "alpha": alpha,
        "shadow": inner_sh,
        "patina": np.clip((n_pat - 0.35) * 1.4, 0.0, 1.0),
    }


def eval_corner(lx: np.ndarray, ly: np.ndarray, seed: int) -> dict[str, np.ndarray]:
    """Corner cap plate in local coordinates (0,0 = outer corner tip, 95,95 = inward)."""
    n_c = periodic_fbm(lx, ly, 96.0, 96.0, 4, 4, 4, seed=seed)
    n_fine = periodic_fbm(lx, ly, 96.0, 96.0, 16, 16, 3, seed=seed + 17)
    scr = make_periodic_scratches(96, 96, 38, seed=seed + 31)
    si = np.clip(np.floor(lx).astype(np.int32), 0, 95)
    sj = np.clip(np.floor(ly).astype(np.int32), 0, 95)
    scr_v = scr[sj, si]

    # Outer beveled corner plate (0..66 square with inner diagonal chamfer)
    outer_cut = 11.5 - (lx + ly)
    edge_min = np.maximum(2.0 - lx, 2.0 - ly)
    d_sq = np.maximum(lx, ly) - 66.0
    d_inner_chamfer = (lx + ly) - 117.0
    d_main = np.maximum.reduce([d_sq, d_inner_chamfer, outer_cut, edge_min])

    # Raised bronze cuffs gripping the top and left rails (ending at 87 px -> 9 px clean rail before seam 96)
    d_cuff_h = np.maximum(np.abs(lx - 76.5) - 10.5, np.abs(ly - 31.5) - 29.5)
    d_cuff_v = np.maximum(np.abs(ly - 76.5) - 10.5, np.abs(lx - 31.5) - 29.5)
    # Inner gunmetal gusset plate linking both cuffs at the L-junction
    d_gusset = np.maximum.reduce([60.0 - lx, 60.0 - ly, (lx + ly) - 144.0])

    d_union = np.minimum.reduce([d_main, d_cuff_h, d_cuff_v, d_gusset])
    cap_mask = smoothstep(1.2, -0.4, d_union)

    h = np.zeros_like(lx, dtype=np.float32)
    m_bronze = np.zeros_like(lx, dtype=np.float32)
    m_steel = np.zeros_like(lx, dtype=np.float32)
    m_enamel = np.zeros_like(lx, dtype=np.float32)
    m_dark = np.zeros_like(lx, dtype=np.float32)
    wear = np.zeros_like(lx, dtype=np.float32)

    # Base cap bronze plateau + outer beveled dark rim
    main_mask = smoothstep(1.2, -0.4, d_main)
    main_bevel = smoothstep(1.0, -5.5, d_main)
    h_main = 0.42 + 0.50 * main_bevel
    m_bronze = np.maximum(m_bronze, main_mask)
    m_dark = np.maximum(m_dark, smoothstep(1.4, -0.2, d_main) * smoothstep(-2.4, -0.6, d_main))
    wear = np.maximum(wear, smoothstep(1.8, 0.2, np.abs(d_main + 5.2)) * main_mask * 0.72)

    # Inner recessed gunmetal square around the hex bolt
    d_recess = np.maximum(np.abs(lx - 31.5) - 19.5, np.abs(ly - 31.5) - 19.5)
    d_recess = np.maximum(d_recess, (np.abs(lx - 31.5) + np.abs(ly - 31.5)) - 33.0)
    recess_in = smoothstep(1.2, -0.8, d_recess)
    recess_wall = smoothstep(2.2, -1.8, d_recess)
    h_main = h_main * (1.0 - recess_wall) + 0.34 * recess_wall
    m_steel = np.maximum(m_steel, recess_in)
    m_bronze *= (1.0 - recess_in * 0.92)
    # Etched corner frame pinstripe around the bronze surround
    pin = smoothstep(1.2, 0.15, np.abs(d_recess - 4.2)) * main_mask * (1.0 - recess_in)
    h_main -= 0.08 * pin
    wear = np.maximum(wear, smoothstep(1.3, 0.2, np.abs(d_recess - 0.8)) * main_mask * 0.55)

    h = np.maximum(h, h_main * main_mask)

    # Hero circular socket + precision hex bolt at (31.5, 31.5)
    dx_b = lx - 31.5
    dy_b = ly - 31.5
    r_b = np.hypot(dx_b, dy_b)
    socket_in = smoothstep(18.0, 16.0, r_b)
    h = np.where(socket_in > 0.01, h * (1.0 - socket_in) + 0.22 * socket_in, h)
    # Raised outer brass washer ring
    washer = smoothstep(16.2, 14.5, r_b) * smoothstep(11.6, 13.0, r_b)
    h = np.where(washer > 0.01, np.maximum(h, 0.72 * washer), h)
    m_bronze = np.maximum(m_bronze, washer)
    m_steel *= (1.0 - washer * 0.95)

    # Regular hexagon bolt head (apothem = 11.2 px)
    dh = sd_hexagon(dx_b, dy_b, 11.2)
    hex_mask = smoothstep(0.9, -0.5, dh)
    hex_bevel = smoothstep(0.5, -1.7, dh)
    h_hex = 0.44 + 0.57 * hex_bevel
    dimple = smoothstep(4.2, 2.5, r_b)
    h_hex -= 0.22 * dimple
    h = np.where(hex_mask > 0.01, np.maximum(h, h_hex * hex_mask), h)
    m_bronze = np.maximum(m_bronze, hex_mask)
    m_steel *= (1.0 - hex_mask)
    m_dark = np.maximum(m_dark, smoothstep(1.1, -0.1, dh) * smoothstep(-1.4, -0.3, dh) * 0.65)
    wear = np.maximum(wear, smoothstep(1.4, 0.1, np.abs(dh + 2.3)) * hex_mask * 0.85)
    wear = np.maximum(wear, smoothstep(0.9, 0.1, np.abs(r_b - 3.9)) * hex_mask * 0.45)

    # Top and left collar cuffs with faceted turquoise enamel lozenge inlays
    for (cx, cy, sx, sy, d_cuff) in (
        (76.5, 31.5, 5.8, 11.8, d_cuff_h),
        (31.5, 76.5, 11.8, 5.8, d_cuff_v),
    ):
        cm = smoothstep(1.2, -0.4, d_cuff)
        cb = smoothstep(1.0, -3.5, d_cuff)
        h_cuff = 0.42 + 0.50 * cb
        # Subtle recessed border groove inside cuff
        h_cuff -= 0.07 * smoothstep(1.2, 0.2, np.abs(d_cuff + 5.2))
        m_dark = np.maximum(m_dark, smoothstep(1.4, -0.2, d_cuff) * smoothstep(-2.0, -0.5, d_cuff))

        # Diamond bezel & faceted enamel gem
        dd = np.abs(lx - cx) / sx + np.abs(ly - cy) / sy
        bezel_ring = smoothstep(1.48, 1.32, dd) * smoothstep(0.98, 1.12, dd)
        gem_in = smoothstep(1.06, 0.90, dd)
        bezel_groov = smoothstep(1.12, 0.98, dd) * smoothstep(0.88, 1.00, dd)
        # Pyramid facets give distinct top-left vs bottom-right specular glints
        fx_rel = (lx - cx) / sx
        fy_rel = (ly - cy) / sy
        gem_facet = 0.72 + 0.28 * (1.0 - np.maximum(np.abs(fx_rel) + np.abs(fy_rel), 0.0))
        h_cuff = np.where(bezel_ring > 0.01, np.maximum(h_cuff, 0.97), h_cuff)
        h_cuff = np.where(bezel_groov > 0.01, h_cuff - 0.14 * bezel_groov, h_cuff)
        h_cuff = np.where(gem_in > 0.01, gem_facet, h_cuff)

        h = np.where(cm > 0.01, np.maximum(h, h_cuff * cm), h)
        m_bronze = np.maximum(m_bronze, cm * (1.0 - gem_in))
        m_steel *= (1.0 - cm)
        m_enamel = np.maximum(m_enamel, gem_in * cm)
        m_dark = np.maximum(m_dark, bezel_groov * cm * 0.85)
        wear = np.maximum(wear, smoothstep(1.4, 0.2, np.abs(d_cuff + 3.2)) * cm * 0.65)
        wear = np.maximum(wear, bezel_ring * cm * 0.55)

    # Inner gunmetal gusset bracket + small dome rivet at (69.5, 69.5)
    g_mask = smoothstep(1.1, -0.4, d_gusset) * (1.0 - main_mask * 0.95)
    g_bev = smoothstep(1.0, -3.5, d_gusset)
    h_g = 0.34 + 0.34 * g_bev
    rr = np.hypot(lx - 69.5, ly - 69.5)
    riv = smoothstep(4.8, 3.3, rr)
    riv_dome = 0.36 + 0.54 * np.sqrt(np.clip(1.0 - (rr / 4.8) ** 2, 0.0, 1.0))
    h_g = np.where(riv > 0.01, np.maximum(h_g, riv_dome), h_g)
    h = np.where(g_mask > 0.01, np.maximum(h, h_g * g_mask), h)
    m_steel = np.maximum(m_steel, g_mask * (1.0 - riv))
    m_bronze = np.maximum(m_bronze, g_mask * riv)
    m_dark = np.maximum(m_dark, smoothstep(1.2, -0.2, d_gusset) * smoothstep(-1.8, -0.4, d_gusset) * g_mask * 0.8)

    # Micro surface wear & scratches
    h += (n_c - 0.5) * 0.04 * cap_mask + (n_fine - 0.5) * 0.025 * cap_mask
    h -= scr_v * 0.05 * cap_mask * (1.0 - m_enamel)
    wear = np.clip(wear + scr_v * 0.32 + smoothstep(0.62, 0.88, n_c) * 0.16, 0.0, 1.0)

    outer_notch_clear = (lx < 14.0) & (ly < 14.0) & (outer_cut > 0.0)
    corner_shadow = smoothstep(14.0, 0.0, np.maximum(d_union, 0.0)) * 0.42 * (lx > 52) * (ly > 52)

    return {
        "mask": cap_mask,
        "clear_outer": outer_notch_clear,
        "h": h * cap_mask,
        "bronze": m_bronze * cap_mask,
        "steel": m_steel * cap_mask,
        "enamel": m_enamel * cap_mask,
        "dark": m_dark * cap_mask,
        "wear": wear * cap_mask,
        "alpha": cap_mask,
        "shadow": corner_shadow,
        "patina": np.clip((n_c - 0.30) * 1.35, 0.0, 1.0),
    }


def generate_frame() -> Image.Image:
    yy, xx = np.mgrid[0:SIZE, 0:SIZE].astype(np.float32)

    # Tileable noise & scratch maps shared across ALL 4 rails (period_x = MID = 192 px)
    u_ax = np.arange(MID, dtype=np.float32)
    d_ax = np.arange(96, dtype=np.float32)
    ug, dg = np.meshgrid(u_ax, d_ax)
    rail_patina = periodic_fbm(ug, dg, float(MID), 96.0, 8, 4, 4, seed=101)
    rail_brush = periodic_fbm(ug, dg, float(MID), 96.0, 6, 48, 2, seed=202)
    rail_scratch = make_periodic_scratches(MID, 96, 65, seed=303)

    keys = ("h", "bronze", "steel", "enamel", "dark", "wear", "alpha", "shadow", "patina")
    buf = {k: np.zeros((SIZE, SIZE), dtype=np.float32) for k in keys}

    def blend_over(region_slice: tuple[slice, slice], data: dict[str, np.ndarray], w: np.ndarray) -> None:
        for k in keys:
            if k == "alpha":
                buf[k][region_slice] = np.maximum(buf[k][region_slice], data[k])
            elif k == "shadow":
                buf[k][region_slice] = np.maximum(buf[k][region_slice], data[k])
            else:
                buf[k][region_slice] = buf[k][region_slice] * (1.0 - w) + data[k] * w

    # Step A: continuous horizontal rails (top & bottom) across ENTIRE width 0..384
    sl_top = (slice(0, CORNER), slice(0, SIZE))
    r_top = eval_rail(xx[sl_top] - CORNER, yy[sl_top], rail_patina, rail_brush, rail_scratch)
    blend_over(sl_top, r_top, r_top["alpha"])

    sl_bot = (slice(SIZE - CORNER, SIZE), slice(0, SIZE))
    r_bot = eval_rail(xx[sl_bot] - CORNER, (SIZE - 1.0) - yy[sl_bot], rail_patina, rail_brush, rail_scratch)
    blend_over(sl_bot, r_bot, r_bot["alpha"])

    # Step B: continuous vertical rails (left & right) across ENTIRE height 0..384
    sl_left = (slice(0, SIZE), slice(0, CORNER))
    r_left = eval_rail(yy[sl_left] - CORNER, xx[sl_left], rail_patina, rail_brush, rail_scratch)
    blend_over(sl_left, r_left, r_left["alpha"])

    sl_right = (slice(0, SIZE), slice(SIZE - CORNER, SIZE))
    r_right = eval_rail(yy[sl_right] - CORNER, (SIZE - 1.0) - xx[sl_right], rail_patina, rail_brush, rail_scratch)
    blend_over(sl_right, r_right, r_right["alpha"])

    # Step C: stamp the 4 corner caps cleanly on top of the rail ends
    g_sub_y, g_sub_x = np.mgrid[0:CORNER, 0:CORNER].astype(np.float32)
    corner_specs = (
        ((slice(0, CORNER), slice(0, CORNER)), g_sub_x, g_sub_y, 401),
        ((slice(0, CORNER), slice(SIZE - CORNER, SIZE)), (CORNER - 1.0) - g_sub_x, g_sub_y, 402),
        ((slice(SIZE - CORNER, SIZE), slice(0, CORNER)), g_sub_x, (CORNER - 1.0) - g_sub_y, 403),
        ((slice(SIZE - CORNER, SIZE), slice(SIZE - CORNER, SIZE)), (CORNER - 1.0) - g_sub_x, (CORNER - 1.0) - g_sub_y, 404),
    )
    for sl, lx, ly, sd in corner_specs:
        cdata = eval_corner(lx, ly, sd)
        cm = cdata["mask"]
        buf["alpha"][sl] = np.where(cdata["clear_outer"], 0.0, buf["alpha"][sl])
        for k in keys:
            if k == "alpha":
                buf[k][sl] = np.maximum(buf[k][sl], cm)
            elif k == "shadow":
                buf[k][sl] = np.maximum(buf[k][sl], cdata[k])
            else:
                buf[k][sl] = buf[k][sl] * (1.0 - cm) + cdata[k] * cm

    # Step D: Sobel 3x3 world-space normals (global light stays fixed top-left!)
    h_field = buf["h"]
    hp = np.pad(h_field, 1, mode="edge")
    dx = (
        (hp[:-2, 2:] + 2.0 * hp[1:-1, 2:] + hp[2:, 2:])
        - (hp[:-2, :-2] + 2.0 * hp[1:-1, :-2] + hp[2:, :-2])
    ) / 8.0
    dy = (
        (hp[2:, :-2] + 2.0 * hp[2:, 1:-1] + hp[2:, 2:])
        - (hp[:-2, :-2] + 2.0 * hp[:-2, 1:-1] + hp[:-2, 2:])
    ) / 8.0
    bump = 5.4
    nx = -dx * bump
    ny = -dy * bump
    nz = np.ones_like(nx)
    nlen = np.sqrt(nx * nx + ny * ny + nz * nz)
    nx /= nlen
    ny /= nlen
    nz /= nlen

    # Step E: Multi-radius cavity ambient occlusion (deeper crevices)
    occ2 = np.clip((box_blur(h_field, 2) - h_field) * 5.2, 0.0, 1.0)
    occ6 = np.clip((box_blur(h_field, 6) - h_field) * 3.6, 0.0, 1.0)
    occ14 = np.clip((box_blur(h_field, 14) - h_field) * 2.4, 0.0, 1.0)
    cavity = np.clip(occ2 * 0.55 + occ6 * 0.35 + occ14 * 0.25, 0.0, 1.0)
    ao = np.clip(1.0 - cavity * 0.84, 0.16, 1.0)

    # Step F: Material albedo blending in LINEAR space (KulzzEngine dark palette)
    def to_lin(rgb: list[float]) -> np.ndarray:
        return np.power(np.array(rgb, dtype=np.float32), 2.2)

    w_sum = buf["bronze"] + buf["steel"] + buf["enamel"] + buf["dark"] + 1e-5
    wb = buf["bronze"] / w_sum
    ws = buf["steel"] / w_sum
    we = buf["enamel"] / w_sum
    wd = buf["dark"] / w_sum

    c_bronze = to_lin([0.69, 0.53, 0.28])   # aged bronze #B08748
    c_brz_hi = to_lin([0.90, 0.77, 0.52])   # worn brass edge #E6C485
    c_patina = to_lin([0.16, 0.43, 0.39])   # deep verdigris in crevices
    c_steel  = to_lin([0.17, 0.21, 0.24])   # dark gunmetal #2B363D
    c_stl_hi = to_lin([0.36, 0.43, 0.48])   # brushed steel edge
    c_enamel = to_lin([0.13, 0.48, 0.45])   # rich turquoise enamel
    c_enm_hi = to_lin([0.36, 0.78, 0.74])   # enamel core highlight
    c_dark   = to_lin([0.035, 0.048, 0.058])  # forged contour #090C0F

    wear = buf["wear"][..., None]
    pat_w = np.clip(cavity * buf["patina"] * 1.45, 0.0, 0.65)[..., None] * wb[..., None]
    enm_core = np.clip((h_field - 0.74) * 3.2, 0.0, 1.0)[..., None]

    albedo = (
        wb[..., None] * (c_bronze * (1.0 - wear * 0.62) + c_brz_hi * (wear * 0.62))
        + ws[..., None] * (c_steel * (1.0 - wear * 0.42) + c_stl_hi * (wear * 0.42))
        + we[..., None] * (c_enamel * (1.0 - enm_core * 0.55) + c_enm_hi * (enm_core * 0.55))
        + wd[..., None] * c_dark
    )
    albedo = albedo * (1.0 - pat_w * 0.72) + c_patina * (pat_w * 0.72)

    # Step G: Global lighting in LINEAR space -> soft rolloff -> back to sRGB
    l1 = np.array([-0.58, -0.68, 0.72], dtype=np.float32)
    l1 /= np.linalg.norm(l1)
    l2 = np.array([0.62, 0.52, 0.58], dtype=np.float32)
    l2 /= np.linalg.norm(l2)

    ndotl1 = np.clip(nx * l1[0] + ny * l1[1] + nz * l1[2], 0.0, 1.0)
    ndotl2 = np.clip(nx * l2[0] + ny * l2[1] + nz * l2[2], 0.0, 1.0)

    h1 = l1 + np.array([0.0, 0.0, 1.0], dtype=np.float32)
    h1 /= np.linalg.norm(h1)
    ndoth1 = np.clip(nx * h1[0] + ny * h1[1] + nz * h1[2], 0.0, 1.0)

    amb = 0.14 + 0.12 * h_field
    diff = (
        amb[..., None] * np.array([0.72, 0.84, 0.94], dtype=np.float32)
        + ndotl1[..., None] * 1.15 * np.array([1.00, 0.92, 0.78], dtype=np.float32)
        + ndotl2[..., None] * 0.22 * np.array([0.46, 0.64, 0.76], dtype=np.float32)
    )
    spec_brz = (ndoth1 ** 22.0) * 0.55 * wb
    spec_stl = (ndoth1 ** 32.0) * 0.35 * ws
    spec_enm = (ndoth1 ** 64.0) * 0.85 * we
    spec = (
        spec_brz[..., None] * np.array([1.00, 0.86, 0.58], dtype=np.float32)
        + spec_stl[..., None] * np.array([0.74, 0.86, 0.94], dtype=np.float32)
        + spec_enm[..., None] * np.array([0.82, 1.00, 0.97], dtype=np.float32)
    )

    lit_lin = albedo * diff * ao[..., None] + spec * (0.25 + 0.75 * ao[..., None])
    lit_lin = lit_lin / (1.0 + lit_lin * 0.32)
    lit = np.power(np.clip(lit_lin, 0.0, 1.0), 1.0 / 2.2).astype(np.float32)

    # Composite solid frame + soft inward dark drop shadow
    frame_a = buf["alpha"]
    sh_a = buf["shadow"] * (1.0 - frame_a)
    out_a = np.clip(frame_a + sh_a, 0.0, 1.0)

    sh_col = np.array([0.015, 0.025, 0.032], dtype=np.float32)
    premult = lit * frame_a[..., None] + sh_col * sh_a[..., None]
    out_rgb = np.where(out_a[..., None] > 1e-4, premult / np.maximum(out_a[..., None], 1e-4), 0.0)

    rgba = np.empty((SIZE, SIZE, 4), dtype=np.uint8)
    rgba[..., :3] = np.clip(out_rgb * 255.0 + 0.5, 0, 255).astype(np.uint8)
    rgba[..., 3] = np.clip(out_a * 255.0 + 0.5, 0, 255).astype(np.uint8)
    return Image.fromarray(rgba, mode="RGBA")


def build_preview(frame: Image.Image, out_path: Path) -> None:
    """Create verification sheet: raw frame on checker | 2x corner zoom | tiled 9-slice mockup."""
    pw, ph = 840, 864
    canvas = Image.new("RGBA", (pw, ph), (11, 15, 18, 255))

    # 1. Raw 384x384 on dark slate checkerboard (alpha check)
    chk = np.zeros((SIZE, SIZE, 4), dtype=np.uint8)
    cy, cx = np.mgrid[0:SIZE, 0:SIZE]
    tile = ((cx // 16) + (cy // 16)) % 2
    chk[..., 0] = np.where(tile == 0, 26, 38)
    chk[..., 1] = np.where(tile == 0, 34, 48)
    chk[..., 2] = np.where(tile == 0, 39, 55)
    chk[..., 3] = 255
    raw_bg = Image.fromarray(chk, mode="RGBA")
    raw_bg.alpha_composite(frame)
    canvas.alpha_composite(raw_bg, (24, 24))

    # 2. 2x zoom crop of TL corner + bolt + enamel cuffs + rail joint
    tl_zoom = frame.crop((0, 0, 192, 192)).resize((384, 384), Image.Resampling.NEAREST)
    tl_bg = Image.new("RGBA", (384, 384), (18, 25, 28, 255))
    tl_bg.alpha_composite(tl_zoom)
    canvas.alpha_composite(tl_bg, (432, 24))

    # 3. Tiled 9-slice panel mockup (768x384 = exact 3x1 tile repeat inside!)
    mw, mh = 768, 384
    gy, gx = np.mgrid[0:mh, 0:mw].astype(np.float32)
    rx = (gx / mw - 0.5) * 2.0
    ry = (gy / mh - 0.5) * 2.0
    vig = np.clip(1.0 - 0.42 * (rx * rx + ry * ry), 0.5, 1.0)
    rng = np.random.default_rng(777)
    grain = (rng.random((mh, mw), dtype=np.float32) - 0.5) * 0.035
    panel_bg = np.zeros((mh, mw, 4), dtype=np.uint8)
    base_c = np.array([22.0, 31.0, 36.0], dtype=np.float32)
    for ch in range(3):
        panel_bg[..., ch] = np.clip((base_c[ch] * vig + grain * 255.0), 0, 255).astype(np.uint8)
    panel_bg[..., 3] = 255
    panel = Image.fromarray(panel_bg, mode="RGBA")

    # Stitch 9-slice with tiled rails (axis_stretch: tile)
    src = np.asarray(frame, dtype=np.uint8)
    ov = np.zeros((mh, mw, 4), dtype=np.uint8)
    mid_w = mw - 2 * CORNER
    mid_h = mh - 2 * CORNER
    tx = (np.arange(mid_w) % MID) + CORNER
    ty = (np.arange(mid_h) % MID) + CORNER
    ov[0:CORNER, 0:CORNER] = src[0:CORNER, 0:CORNER]
    ov[0:CORNER, mw - CORNER:mw] = src[0:CORNER, SIZE - CORNER:SIZE]
    ov[mh - CORNER:mh, 0:CORNER] = src[SIZE - CORNER:SIZE, 0:CORNER]
    ov[mh - CORNER:mh, mw - CORNER:mw] = src[SIZE - CORNER:SIZE, SIZE - CORNER:SIZE]
    ov[0:CORNER, CORNER:mw - CORNER] = src[0:CORNER, tx]
    ov[mh - CORNER:mh, CORNER:mw - CORNER] = src[SIZE - CORNER:SIZE, tx]
    ov[CORNER:mh - CORNER, 0:CORNER] = src[ty, 0:CORNER]
    ov[CORNER:mh - CORNER, mw - CORNER:mw] = src[ty, SIZE - CORNER:SIZE]
    panel.alpha_composite(Image.fromarray(ov, mode="RGBA"))
    canvas.alpha_composite(panel, (36, 444))

    draw = ImageDraw.Draw(canvas)
    draw.text((28, 6), "RAW 384x384 (RGBA alpha check)", fill=(215, 198, 152, 255))
    draw.text((436, 6), "TL CORNER 2x ZOOM (bolt / enamel / joint)", fill=(215, 198, 152, 255))
    draw.text((40, 424), "TILED 9-SLICE MOCKUP 768x384 (axis_stretch: tile + vignette + grain)", fill=(215, 198, 152, 255))

    out_path.parent.mkdir(parents=True, exist_ok=True)
    canvas.convert("RGB").save(out_path)


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate procedural 9-slice metallic frame.")
    parser.add_argument(
        "--out",
        type=Path,
        default=Path("game/gfx/ui/frame_ribbed_proc.png"),
        help="Output 9-slice RGBA PNG path",
    )
    parser.add_argument(
        "--preview",
        type=Path,
        default=Path("tools/preview_frame_ribbed.png"),
        help="Output visual inspection sheet path",
    )
    args = parser.parse_args()

    frame = generate_frame()
    args.out.parent.mkdir(parents=True, exist_ok=True)
    frame.save(args.out)
    build_preview(frame, args.preview)
    print(f"Saved frame:   {args.out} ({frame.width}x{frame.height}, {args.out.stat().st_size // 1024} KB)")
    print(f"Saved preview: {args.preview}")


if __name__ == "__main__":
    main()