"""Prepare the cartographer table textures from the project artwork."""
from pathlib import Path
import numpy as np
from PIL import Image, ImageFilter
from scipy import ndimage

root = Path(__file__).resolve().parents[1] / "game/gfx/table"
decals = {"frame_corner", "compass_rose", "cartouche_relief"}


def blend_edges(pixels, axis):
    # Crossfade each edge toward the matching opposite edge over a narrow band.
    view = np.swapaxes(pixels, axis, 0)
    width = max(2, len(view) // 20)
    start, end = view[:width].copy(), view[:-width-1:-1].copy()
    t = np.linspace(1, 0, width)[:, None, None]
    delta = (end - start) * (t * t * (3 - 2*t)) / 2
    view[:width] = start + delta
    view[:-width-1:-1] = end - delta


for source in sorted((root / "raw").iterdir()):
    name = source.name.split(".")[0].replace("-", "_")
    with Image.open(source) as raw:
        print(name, raw.format, raw.mode, raw.size)
        image = raw.convert("RGBA")
    image.thumbnail((1536, 1536), Image.Resampling.LANCZOS)
    if name in decals:
        alpha = image.getchannel("A")
        if alpha.getextrema()[0] == 255:
            rgb = np.asarray(image)[:, :, :3]
            bright = rgb.min(axis=2) > 205
            seed = np.zeros_like(bright)
            seed[[0, -1]] = bright[[0, -1]]
            seed[:, [0, -1]] = bright[:, [0, -1]]
            background = ndimage.binary_propagation(seed, mask=bright)
            alpha = Image.fromarray((~background).astype("uint8") * 255).filter(ImageFilter.GaussianBlur(.65))
            image.putalpha(alpha)
        box = alpha.getbbox()
        if box:
            image = image.crop((box[0]-2, box[1]-2, box[2]+2, box[3]+2))
    if name in {"frame_rail", "table_skirt", "table_surface"}:
        pixels = np.array(image, dtype=np.float32)
        blend_edges(pixels, 1)
        if name == "table_surface":
            blend_edges(pixels, 0)
        image = Image.fromarray(np.rint(pixels).astype("uint8"))
    image.save(root / f"{name}.png")
    if name != "parchment_chart":
        height = np.asarray(image.convert("L"), dtype=np.float32) / 255
        mode = "wrap" if name == "table_surface" else "nearest"
        dy, dx = (ndimage.sobel(height, axis=i, mode=mode) for i in (0, 1))
        normal = np.stack((-dx, -dy, np.ones_like(dx)), axis=2)
        normal /= np.linalg.norm(normal, axis=2, keepdims=True)
        Image.fromarray(np.rint((normal + 1) * 127.5).astype("uint8")).convert("RGBA").save(root / f"{name}_normal.png")
