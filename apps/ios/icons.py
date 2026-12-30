#!/usr/bin/env python3
"""Writes Icons/AppIcon-<colour>.icon: the app's icon in the colours the person can pick. Each is the one icon of
assets/icon recoloured, so a change to that icon reaches every colour by running this again from this folder.

The colours are the desktop's (apps/desktop/src/app_icon.rs): the bot takes another hue, or the slate ground behind it
another shade, and the eyes and the light on the body stay as drawn. Needs Pillow and NumPy.
"""

import json
import os
import shutil

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
SOURCE = os.path.join(HERE, "..", "..", "assets", "icon", "AppIcon.icon")
OUT = os.path.join(HERE, "Icons")
SLATE = np.array([61, 69, 83]) / 255

# hue, saturation kept, brightness kept
BODIES = {"ocean": (0.60, 1.0, 1.0), "forest": (0.39, 0.80, 0.80), "lavender": (0.75, 0.75, 1.0), "graphite": (0.60, 0.08, 0.62)}
GROUNDS = {"night": (0.10, 0.10, 0.11), "light": (0.94, 0.94, 0.93)}


def body(picture, hue, saturation, value):
    """The bot in another hue. Its body is told by its warmth, red well over blue, which its cream eyes lack; a weight
    rather than yes or no, so the soft edge between them keeps its blend."""
    rgba = np.asarray(picture.convert("RGBA")).astype(float) / 255
    rgb = rgba[..., :3]
    weight = np.clip((rgb[..., 0] - rgb[..., 2] - 0.10) / 0.12, 0, 1)[..., None]
    most, least = rgb.max(-1), rgb.min(-1)
    s = np.clip(np.where(most > 0, (most - least) / np.maximum(most, 1e-6), 0) * saturation, 0, 1)
    v = np.clip(most * value, 0, 1)
    channels = [v * (1 - s * np.clip(np.minimum((n + hue * 6) % 6, 4 - (n + hue * 6) % 6), 0, 1)) for n in (5, 3, 1)]
    rgba[..., :3] = rgb + (np.stack(channels, -1) - rgb) * weight
    return Image.fromarray((np.clip(rgba, 0, 1) * 255).round().astype(np.uint8), "RGBA")


def ground(picture, to):
    rgb = np.asarray(picture.convert("RGB")).astype(float) / 255
    return Image.fromarray((np.clip(rgb - SLATE + to, 0, 1) * 255).round().astype(np.uint8), "RGB")


def main():
    shutil.rmtree(OUT, ignore_errors=True)
    for name in [*BODIES, *GROUNDS]:
        icon = os.path.join(OUT, f"AppIcon-{name}.icon")
        shutil.copytree(SOURCE, icon)
        assets = os.path.join(icon, "Assets")
        if name in BODIES:
            path = os.path.join(assets, "bot.png")
            # Half the size is still sharp at the largest an alternate icon is drawn.
            body(Image.open(path), *BODIES[name]).resize((512, 512), Image.LANCZOS).resize((1024, 1024), Image.LANCZOS).save(path, optimize=True)
            continue
        to = np.array(GROUNDS[name])
        path = os.path.join(assets, "background.png")
        ground(Image.open(path), to).save(path, optimize=True)
        path = os.path.join(icon, "icon.json")
        with open(path) as f:
            made = json.load(f)
        stops = made["fill"]["linear-gradient"]
        for i, stop in enumerate(stops):
            was = np.array([float(x) for x in stop.removeprefix("srgb:").split(",")[:3]])
            stops[i] = "srgb:" + ",".join(f"{x:.5f}" for x in [*np.clip(was - SLATE + to, 0, 1), 1.0])
        with open(path, "w") as f:
            json.dump(made, f, indent=2)
            f.write("\n")


if __name__ == "__main__":
    main()
