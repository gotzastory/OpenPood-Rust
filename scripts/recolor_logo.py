from pathlib import Path
import colorsys
from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
ORANGE = (247, 76, 0)  # #F74C00

BRAND_TARGETS = [
    ROOT / "public" / "brand" / "openpood-logo.png",
    ROOT / "public" / "brand" / "openpood-symbol.png",
]


def is_blueish(r: int, g: int, b: int, a: int) -> bool:
    if a < 20:
        return False
    if b > 120 and b > r + 40 and b >= g:
        return True
    mx = max(r, g, b)
    mn = min(r, g, b)
    if mx == 0:
        return False
    sat = (mx - mn) / mx
    h, _s, v = colorsys.rgb_to_hsv(r / 255, g / 255, b / 255)
    return sat > 0.35 and v > 0.25 and 0.50 <= h <= 0.72


def recolor_rgba(im: Image.Image) -> tuple[Image.Image, int]:
    im = im.convert("RGBA")
    px = im.load()
    w, h = im.size
    changed = 0
    for y in range(h):
        for x in range(w):
            r, g, b, a = px[x, y]
            if is_blueish(r, g, b, a):
                strength = b / 255.0
                px[x, y] = (
                    int(ORANGE[0] * strength),
                    int(ORANGE[1] * strength),
                    int(ORANGE[2] * strength),
                    a,
                )
                changed += 1
    return im, changed


def recolor_path(path: Path) -> None:
    if not path.exists():
        print("skip missing", path)
        return
    bak = path.with_suffix(path.suffix + ".blue.bak")
    if not bak.exists():
        bak.write_bytes(path.read_bytes())
        print("backed", bak.relative_to(ROOT))

    source = bak
    if path.suffix.lower() == ".ico":
        src = Image.open(source)
        frames: list[Image.Image] = []
        sizes: list[tuple[int, int]] = []
        total = 0
        try:
            while True:
                frame, n = recolor_rgba(src.copy())
                frames.append(frame)
                sizes.append(frame.size)
                total += n
                src.seek(src.tell() + 1)
        except EOFError:
            pass
        # Pillow writes multi-size ico from the largest; save all sizes via append_images
        largest = max(range(len(frames)), key=lambda i: sizes[i][0] * sizes[i][1])
        ordered = [frames[largest]] + [f for i, f in enumerate(frames) if i != largest]
        ordered[0].save(
            path,
            format="ICO",
            sizes=[(f.width, f.height) for f in ordered],
            append_images=ordered[1:],
        )
        print(f"{path.relative_to(ROOT)}: {total} px across {len(frames)} frames")
        return

    im, changed = recolor_rgba(Image.open(source))
    im.save(path, "PNG")
    print(f"{path.relative_to(ROOT)}: {changed} px, {im.size[0]}x{im.size[1]}")


def write_icons_from_symbol() -> None:
    symbol = Image.open(ROOT / "public" / "brand" / "openpood-symbol.png").convert("RGBA")
    icons = ROOT / "src-tauri" / "icons"
    sizes = {
        "32x32.png": 32,
        "128x128.png": 128,
        "128x128@2x.png": 256,
        "icon.png": 512,
    }
    for name, size in sizes.items():
        symbol.resize((size, size), Image.Resampling.LANCZOS).save(icons / name, "PNG")
        print(f"icon {name} {size}x{size}")
    frames = [
        symbol.resize((s, s), Image.Resampling.LANCZOS)
        for s in (16, 32, 48, 64, 128, 256)
    ]
    for dest in (icons / "icon.ico", ROOT / "public" / "brand" / "openpood.ico"):
        frames[-1].save(
            dest,
            format="ICO",
            sizes=[(f.width, f.height) for f in frames],
            append_images=frames[:-1],
        )
        print("wrote", dest.relative_to(ROOT))


def main() -> None:
    for path in BRAND_TARGETS:
        recolor_path(path)
    write_icons_from_symbol()


if __name__ == "__main__":
    main()
