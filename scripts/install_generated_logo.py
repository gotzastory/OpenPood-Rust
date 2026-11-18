"""Install Cursor-generated orange logos into public/brand + tauri icons."""
from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
ASSETS = Path(
    r"C:\Users\thana\.cursor\projects\c-Users-thana-Desktop-Project-OpenPood-Rust\assets"
)
BRAND = ROOT / "public" / "brand"
ICONS = ROOT / "src-tauri" / "icons"

ORANGE = (247, 76, 0)


def near_white(r: int, g: int, b: int) -> bool:
    return r > 240 and g > 240 and b > 240


def near_black(r: int, g: int, b: int) -> bool:
    return r < 30 and g < 30 and b < 30


def to_brand_orange(r: int, g: int, b: int) -> tuple[int, int, int]:
    """Snap warm oranges toward #F74C00 while keeping AA darkness."""
    mx = max(r, g, b)
    if mx == 0:
        return r, g, b
    # Likely orange/red-ish mark
    if r > 120 and r >= g and r > b + 20:
        strength = mx / 255.0
        return (
            int(ORANGE[0] * strength),
            int(ORANGE[1] * strength),
            int(ORANGE[2] * strength),
        )
    return r, g, b


def process_logo(src: Path, dest: Path) -> None:
    im = Image.open(src).convert("RGBA")
    px = im.load()
    w, h = im.size
    for y in range(h):
        for x in range(w):
            r, g, b, a = px[x, y]
            if near_white(r, g, b):
                px[x, y] = (255, 255, 255, 0)
                continue
            nr, ng, nb = to_brand_orange(r, g, b)
            px[x, y] = (nr, ng, nb, a)
    im.save(dest, "PNG")
    print(f"logo -> {dest.relative_to(ROOT)} {im.size}")


def process_symbol(src: Path, dest: Path) -> None:
    im = Image.open(src).convert("RGBA")
    px = im.load()
    w, h = im.size
    for y in range(h):
        for x in range(w):
            r, g, b, a = px[x, y]
            if near_black(r, g, b):
                px[x, y] = (0, 0, 0, 255)  # keep solid black plate for app icon
                continue
            nr, ng, nb = to_brand_orange(r, g, b)
            px[x, y] = (nr, ng, nb, a)
    im.save(dest, "PNG")
    print(f"symbol -> {dest.relative_to(ROOT)} {im.size}")
    return im


def write_icon_sizes(symbol: Image.Image) -> None:
    canvas = symbol.convert("RGBA")
    # Fit mark into square canvas already
    for name, size in (
        ("32x32.png", 32),
        ("128x128.png", 128),
        ("128x128@2x.png", 256),
        ("icon.png", 512),
    ):
        out = canvas.resize((size, size), Image.Resampling.LANCZOS)
        path = ICONS / name
        out.save(path, "PNG")
        print(f"icon -> {path.relative_to(ROOT)} {size}x{size}")

    ico_frames = [
        canvas.resize((s, s), Image.Resampling.LANCZOS)
        for s in (16, 32, 48, 64, 128, 256)
    ]
    ico_frames[-1].save(
        ICONS / "icon.ico",
        format="ICO",
        sizes=[(f.width, f.height) for f in ico_frames],
        append_images=ico_frames[:-1],
    )
    ico_frames[-1].save(
        BRAND / "openpood.ico",
        format="ICO",
        sizes=[(f.width, f.height) for f in ico_frames],
        append_images=ico_frames[:-1],
    )
    print("wrote icon.ico + openpood.ico")


def main() -> None:
    logo_src = ASSETS / "openpood-logo.jpg"
    symbol_src = ASSETS / "openpood-symbol.jpg"
    if not logo_src.exists() or not symbol_src.exists():
        raise SystemExit(f"missing generated assets under {ASSETS}")

    process_logo(logo_src, BRAND / "openpood-logo.png")
    symbol_im = Image.open(symbol_src).convert("RGBA")
    # process_symbol mutates via save; reload processed
    process_symbol(symbol_src, BRAND / "openpood-symbol.png")
    write_icon_sizes(Image.open(BRAND / "openpood-symbol.png"))


if __name__ == "__main__":
    main()
