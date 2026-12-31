"""Робить TTF для блока на панелі завдань із woff2 у design/fonts.

Запуск із кореня: uv run --with fonttools --with brotli scripts/make_block_fonts.py
"""

from pathlib import Path

from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

ROOT = Path(__file__).resolve().parent.parent

for script in ("latin", "cyrillic"):
    for weight in (400, 600):
        font = TTFont(ROOT / f"design/fonts/onest-{script}-wght-normal.woff2")
        font = instantiateVariableFont(font, {"wght": weight})
        font.flavor = None
        font.save(ROOT / f"app/fonts/onest-{script}-{weight}.ttf")
