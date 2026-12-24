# LANDrop Design Direction

Reading this as: Native cross-platform LAN file transfer utility (Windows desktop and Android mobile) for users moving large files, folders, and clipboard snippets on local Wi-Fi, in a Swiss Utility high-contrast style, dial ENERGY 1 / RHYTHM 2 / MOTION 1.

Dial: ENERGY 1 / RHYTHM 2 / MOTION 1

## Visual Philosophy
- **Swiss Utility & High Contrast**: Solid surfaces, crisp 1px structural borders, high-contrast ink and paper tones, zero heavy glassmorphism, zero neon gradients, and zero spinning radar decorations.
- **One focal point per screen**: On the main screen, the active peer list and immediate drop/send surface own focus; the transfer progress panel sits non-blocking at the bottom dock.
- **Identity motif**: Monospace tabular telemetry (`tabular-nums`) paired with sharp 1px structural framing and explicit state badges (online green, transfer navy/blue, resumable amber, error crimson).

## Color Tokens

| Role | Light Mode (Classic Paper) | Dark Mode (Deep Obsidian) | Purpose |
| :--- | :--- | :--- | :--- |
| Background | `#F7F7F5` | `#0A0A0B` | Main canvas |
| Surface | `#FFFFFF` | `#141417` | Device cards, modals, history rows |
| Border | `#E4E4E7` | `#27272A` | Structural 1px dividers |
| Interactive Border | `#71717A` | `#52525B` | Control outlines (>= 3:1 non-text contrast) |
| Primary Text | `#18181B` | `#F4F4F5` | Device names, filenames, titles |
| Secondary Text | `#52525B` | `#A1A1AA` | Local IP, file sizes, ETA, labels |
| Primary Accent | `#1E40AF` (fg `#FFFFFF`) | `#3B82F6` (fg `#0A0A0B`) | Primary actions, active tab, progress fill |
| Success | `#15803D` | `#22C55E` | Online status, verified SHA-256, completed |
| Warning / Pause | `#B45309` | `#F59E0B` | Disconnected resumable state, timeout, storage warning |
| Danger / Reject | `#B91C1C` (fg `#FFFFFF`) | `#EF4444` (fg `#0A0A0B`) | Decline, cancel, fatal error |

## Typography
- **UI Sans**: System Font Stack (`"Segoe UI", Roboto, -apple-system, BlinkMacSystemFont, sans-serif`) for native legibility on Windows and Android with zero font bundle overhead.
- **Technical Monospace**: `"Cascadia Mono", "JetBrains Mono", ui-monospace, SFMono-Regular, Consolas, monospace` with `font-variant-numeric: tabular-nums` exclusively for speeds (`MB/s`), ETA, IP segments, 6-digit verification PINs, room codes, and SHA-256 digests so live telemetry never jitters.

## One-Line Design Reasons (R-31)
- **Palette**: Warm paper (`#F7F7F5`) and OLED obsidian (`#0A0A0B`) reduce glare during long transfers while keeping primary text above 16:1 contrast and secondary text above 7:1.
- **Dark accent foreground (`#0A0A0B` on `#3B82F6`)**: Guarantees 5.38:1 WCAG AA contrast on crisp blue buttons where white text would drop to 3.68:1.
- **Layout**: Top identity bar + adaptive peer grid + bottom non-blocking transfer tray keeps peer selection and transfer progress visible simultaneously on desktop, while collapsing navigation to a fixed bottom tab bar on narrow mobile widths.
- **Spacing**: Asymmetric section density (compact 48px identity header, generous 20px-24px workspace gutters, tight 12px card internals) separates status, action targets, and telemetry cleanly.
- **Cards**: Active peer cards are sized to fit OS icon, alias, last two IP octets, and quick send buttons in one scannable unit; history uses dense grouped rows rather than repeated cards.
- **Icons**: Custom minimal 1.5px geometric SVG marks tuned to Swiss utility framing (OS indicators, folder, file, clipboard, shield, QR, direction arrows) avoid generic rounded icon-library homogeneity.
- **Motion (MOTION 1)**: Hover/press states plus a brief finite arrival highlight (1.6s, non-looping) when a new peer joins, fully disabled under `prefers-reduced-motion: reduce`.
