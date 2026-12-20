#!/usr/bin/env python3
"""Generates, from the project logo (docs/logo.png, original art), the Windows icon
(windows/icone.ico with 16 to 256 px and windows/icone.png) and the installer screens' sidebar
(windows/lateral.bmp, 164x314). No game texture is used.

Usage: python3 scripts/gen_icone.py   (needs Pillow)
"""
from pathlib import Path
from PIL import Image

RAIZ = Path(__file__).resolve().parent.parent
WIN = RAIZ / "windows"

logo = Image.open(RAIZ / "docs" / "logo.png").convert("RGBA")

logo.resize((256, 256), Image.LANCZOS).save(WIN / "icone.png")
logo.save(WIN / "icone.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])

# Installer sidebar (MUI_WELCOMEFINISHPAGE_BITMAP): dark background and the logo centered.
lateral = Image.new("RGB", (164, 314), (24, 26, 32))
m = logo.resize((140, 140), Image.LANCZOS)
lateral.paste(m, (12, 87), m)
lateral.save(WIN / "lateral.bmp")
print("windows/icone.ico, windows/icone.png, windows/lateral.bmp")
