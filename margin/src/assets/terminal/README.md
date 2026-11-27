# Terminal icon fallback

`SymbolsNerdFontMono-Regular.woff2` is the complete **Symbols Nerd Font Mono**
symbols-only font from Nerd Fonts **v3.4.0**, converted losslessly from TrueType
to WOFF2. It is bundled locally; terminal rendering requires no remote font
request or host font installation. Ordinary text uses the terminal's existing
`"IBM Plex Mono", monospace` stack, with this font providing icon fallback.

- Upstream project: https://github.com/ryanoasis/nerd-fonts
- Original font: https://raw.githubusercontent.com/ryanoasis/nerd-fonts/v3.4.0/patched-fonts/NerdFontsSymbolsOnly/SymbolsNerdFontMono-Regular.ttf
- License: MIT, copyright Ryan L McIntyre; the unmodified upstream license is
  included as `LICENSE` alongside the asset.
- License source: https://raw.githubusercontent.com/ryanoasis/nerd-fonts/v3.4.0/patched-fonts/NerdFontsSymbolsOnly/LICENSE
- Original size: 2,507,556 bytes; WOFF2 size: 1,177,380 bytes.

Conversion uses FontTools 4.69.1 with Brotli 1.2.1 (`fonttools[woff]`):

```python
from fontTools.ttLib import TTFont
font = TTFont("SymbolsNerdFontMono-Regular.ttf")
font.flavor = "woff2"
font.save("SymbolsNerdFontMono-Regular.woff2")
```

The converted font retains all 10,410 Unicode mappings, including supplementary
private-use icons. Representative verified mappings: U+E0A0 (Powerline branch),
U+E0B0/U+E0B2 (Powerline dividers), U+E5FA (npm folder), U+E615 (Seti config),
U+E700 (Devicons aarch64), U+F013 (gear), U+F120 (terminal), U+F17C (Linux),
and U+F0001 (Material Design vector square). These icons all have the same
2,048-unit advance width. No icon subset was taken, so other supported Nerd
Font glyphs remain available.
