# CapInk Brand & Application Icons

Minimalist geometric brand artwork engineered for high clarity across DPI scales (`16px` Win32 system tray through `1024px` store badges).

## Color Tokens

| Role | Hex | Usage |
|---|---|---|
| Obsidian Surface | `#0B1120` → `#14203A` | App squircle & Stealth Toolbar glass backdrop |
| Cobalt Primary | `#4F7CFF` | Stylus barrel, active tool pill, primary CTAs |
| Cyan Highlight | `#22D3EE` / `#38BDF8` | Precision nib sheen & active accent glow |
| Emerald Ink | `#10B981` | Live stroke sweep, stealth active indicator |
| Specular Tip | `#E2E8F0` / `#F8FAFC` | Precision nib collar and high-contrast glyphs |

## Generated Deliverables

- `capink-icon.svg` — master scalable vector source
- `capink-{16,24,32,48,64,128,256,512,1024}.png` — anti-aliased RGBA PNG exports (`capink-32.png` is embedded via `include_bytes!` into Windows tray & overlay icons)
- `capink.ico` — 6-frame Windows ICO container (`16, 24, 32, 48, 64, 256`)
- `capink.icns` — Apple ICNS bundle (`ic07` 128px, `ic08` 256px, `ic09` 512px, `ic10` 1024px)

## Regenerate

```bash
node scripts/generate-icons.mjs
```
