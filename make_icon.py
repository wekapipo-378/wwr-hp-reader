"""做显血工具的图标：WWR 的图标下面加一条满血的 Boss 血条。改了 logo 以后重新跑一次。"""

from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).parent
SIZES = (256, 128, 64, 48, 32, 24, 16)
RED, LIGHT, EDGE = (196, 24, 28), (232, 62, 58), (24, 8, 10)


def with_bar(size: int) -> Image.Image:
    source = Image.open(HERE / "logo.ico")
    source.size = (size, size)
    icon = source.convert("RGBA")
    k = 8  # 先画大再缩小，边才平滑
    big = Image.new("RGBA", (size * k, size * k))
    draw = ImageDraw.Draw(big)
    left, top, right, bottom = icon.getchannel("A").point(lambda a: 255 * (a > 200)).getbbox()
    width = right - left
    # 小图标上按比例画会细得看不见
    tall = max(round(width * 0.11), 3)
    edge = max(round(width * 0.018), 1)
    x0, x1 = left + max(round(width * 0.05), 1), right - max(round(width * 0.05), 1)
    y1 = bottom - max(round(width * 0.09), 2)
    y0 = y1 - tall

    def box(x0, y0, x1, y1, color):
        draw.rectangle((x0 * k, y0 * k, x1 * k - 1, y1 * k - 1), fill=color)

    def diamond(half, color):
        x, y = (x0 + x1) / 2, (y0 + y1) / 2
        points = [(x, y - half), (x + half, y), (x, y + half), (x - half, y)]
        draw.polygon([(a * k, b * k) for a, b in points], fill=color)

    gem = tall * 0.95 if size >= 48 else 0  # 游戏里 Boss 血条中间的菱形，太小就不画
    if gem:
        diamond(gem + edge * 1.4, EDGE)
    box(x0 - edge, y0 - edge, x1 + edge, y1 + edge, EDGE)
    box(x0, y0, x1, y1, RED)
    box(x0, y0, x1, y0 + max(tall // 3, 1), LIGHT)
    if gem:
        diamond(gem, RED)
        diamond(gem * 0.5, LIGHT)
    icon.alpha_composite(big.resize((size, size), Image.Resampling.LANCZOS))
    return icon


if __name__ == "__main__":
    icons = [with_bar(s) for s in SIZES]
    sizes = [(s, s) for s in SIZES]
    icons[0].save(HERE / "icon.ico", sizes=sizes, append_images=icons[1:])
