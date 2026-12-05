# OpenPood Design

Visual system for the Tauri dashboard, onboarding, and floating widget. Agents apply this when changing UI color, typography, or surface treatment. Product scope stays in `AGENTS.md`.

**Direction:** layout = the original OpenPood (Electron) app, colors = ferrous orange.

- **Layout and components:** copied from OpenPood `main` (9ed1ba5). Do not change page structure, spacing or components here; layout changes go through the Electron app's design first.
- **Colors:** ferrous orange, the Rust-lang brand orange as primary, with warm paper/ink neutrals and no blue brand mark. Got chose this on 18 Nov and reconfirmed it on 5 Dec.

## Surfaces

| Surface | Job | Notes |
|---------|-----|--------|
| `main` dashboard | Settings, History, Dictionary, Home (Apps hidden until Phase 2) | DaisyUI themes `light` / `dark` in `src/styles/theme.css` |
| Onboarding | First-run setup | Same theme tokens as the dashboard (`theme.css`); accent = brand orange |
| Widget overlay | Always-on-top dictate HUD | Transparent chrome; orange only for active/recording state |

One composition per viewport. Cards only when they wrap a control the user acts on.

## Brand tokens

Map these into `@theme` (`src/styles/style.css`) and DaisyUI theme plugins (`src/styles/theme.css`, shared by dashboard and onboarding). Names keep the existing `brand-*` / Daisy slots; only values change.

### Core

| Token | Hex | Use |
|-------|-----|-----|
| `--color-brand-orange` / `--color-primary` | `#F74C00` | CTA, focus ring, active nav, recording pulse |
| `--color-brand-ember` | `#C13A00` | Pressed / hover-darker primary |
| `--color-brand-peach` | `#FFF1E8` | Light tinted wash (replaces `#eef4ff`) |
| `--color-brand-ink` / `--color-base-content` (light) | `#1A120E` | Body text — warm near-black |
| `--color-brand-paper` / `--color-base-100` (light) | `#FFFFFF` | Page ground |
| `--color-brand-slate` / `--color-secondary` | `#6B5E54` | Muted labels (warm gray, not cool slate) |
| `--color-brand-border` / `--color-base-300` | `#E8DDD4` | Dividers, input borders |

### Light DaisyUI

| Daisy slot | Hex |
|------------|-----|
| `base-100` | `#FFFFFF` |
| `base-200` | `#FFF1E8` |
| `base-300` | `#E8DDD4` |
| `base-content` | `#1A120E` |
| `primary` | `#F74C00` |
| `primary-content` | `#1A120E` (ink: white on `#F74C00` is 3.5:1 and fails WCAG AA; ink is 5.3:1) |
| `secondary` | `#6B5E54` |
| `secondary-content` | `#FFFFFF` |
| `accent` | `#FFF1E8` |
| `accent-content` | `#C13A00` |
| `neutral` | `#1A120E` |
| `neutral-content` | `#FFFFFF` |
| `info` | `#C13A00` (`info-content` white, 5.4:1) |
| `success` | `#15803D` |
| `warning` | `#A16207` |
| `error` | `#B91C1C` |

### Dark DaisyUI

| Daisy slot | Hex |
|------------|-----|
| `base-100` | `#1A1410` |
| `base-200` | `#120E0B` |
| `base-300` | `#2E241C` |
| `base-content` | `#F5EDE6` |
| `primary` | `#FF6A2A` |
| `primary-content` | `#1A120E` |
| `secondary` | `#A8988C` |
| `secondary-content` | `#120E0B` |
| `accent` | `#2A1C14` |
| `accent-content` | `#FF9A6A` |
| `neutral` | `#2A1C14` |
| `neutral-content` | `#F5EDE6` |
| `info` | `#FF6A2A` |
| `success` | `#4ADE80` |
| `warning` | `#FACC15` |
| `error` | `#F87171` |

Keep Daisy radii / depth / noise as today (`radius-field: 0.5rem`, `radius-box: 0.75rem`, `depth: 0`, `noise: 0`).

### Onboarding aliases

Replace `--color-blue: #0055ff` with `--color-orange: #F74C00` (or alias `--color-blue` → orange only if a rename churns too many class names — prefer rename to `orange` when touching those files). Selected provider card border/fill uses orange at ~15% mix on ink.

## Typography

- UI body / UI chrome: **Kanit** (already loaded) — Thai + Latin in one face.
- Do not introduce a second display font for the dashboard.
- Weights in use: 400–700 for copy; 800–900 only for rare hero marks (onboarding title).
- Type scale: stick to Tailwind/Daisy defaults; no custom fluid type scale unless a screen already defines one.

## Motion

- Prefer 200–280ms ease-out for panel enter (match `ob-in`).
- Recording / hotkey-active: single orange pulse on the widget — opacity or scale, not glow stacks.
- Honor `prefers-reduced-motion` (already in `style.css`).

## Do / don't

**Do**

- Primary orange for the single strongest action on a screen.
- Warm peach wash behind tinted panels instead of cool blue-gray.
- Dark ink text (`#1A120E`) on solid primary buttons in both themes. White fails contrast on `#F74C00`.

**Don't**

- Purple / indigo gradients, cool neon blue brand marks, or cream+terracotta “AI default” palettes.
- Orange as full-page background; keep it as accent on paper/ink.
- Glow, multi-layer shadows, or `rounded-full` pill clusters for decoration.
- Cards in hero/onboarding splash unless they are selectable controls.

## DaisyUI (desktop)

Prefer components that map to keyboard-first desktop chrome. Enabled in `dashboard.css` `include`:

| Component | Why here |
|-----------|----------|
| `kbd` | Hotkey chips (Home / modal) |
| `tooltip` | Hover hints on sidebar controls |
| `status` | Compact ready/recording-adjacent dots |
| `stat` | Usage metrics on Home |
| `fieldset` / `label` | Dense settings forms |

Skip for this app: `dock` / FAB (mobile), `megamenu` (web IA), `aura` / Hover 3D (decoration vs DESIGN do/don't).

## Apply checklist

When restyling:

1. Update `@theme` brand vars in `src/styles/style.css`.
2. Update DaisyUI `light` + `dark` plugins in `src/styles/theme.css`.
3. Update onboarding accent tokens + selected-card mix in `src/styles/onboarding.css`.
4. Grep `#0055ff`, `#2563eb`, `#eef4ff`, `brand-blue`, `text-blue` and retarget.
5. Spot-check light + dark: Home, Settings, History, Dictionary, Onboarding, focus rings.
6. Brand PNGs / ICO use ferrous orange `#F74C00` (`scripts/recolor_logo.py` from `*.blue.bak`; keep logo aspect ~3:1 for `.brand-logo`).

## Out of scope here

Layout IA, IPC, providers, copy strings, auto-updater stubs — see `AGENTS.md` / `architechture/`.

## Contrast check (WCAG 2.x AA, 5 Dec 2026)

| Pair | Light | Dark |
|---|---|---|
| Button text on primary | ink on `#F74C00` 5.27:1 | ink on `#FF6A2A` 6.46:1 |
| Body text on base-100 / base-200 | 18.47 / 16.71 | 15.75 / 16.59 |
| Muted `secondary` on base-100 / base-200 | 6.26 / 5.66 | 6.54 / 6.89 |
| 65% muted text on base-100 / base-200 | 6.73 / 6.09 | 6.48 / 6.82 |
| Text on active nav (17% primary) | 15.25 | 12.64 |
| accent-content on accent | 4.91 | 7.91 |
| Primary icons (non-text, 3:1) on base-100 / base-200 | 3.51 / 3.17 | 6.38 / 6.72 |
