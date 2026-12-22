# A Book theme for the whole app

Date: 2026-12-21. Status: approved by the user ("Build the app theme first", choosing the design as
proposed); to ship in v1.3.0 together with the novel reader's Book look.

## Intent

The user asked for "a theme where Inkreel looks like a book / Kindle, whatever looks best". Today
the whole app has one look: near-black with a pink accent. The user wants a second look that feels
calm and bookish, matching the novel reader's Book theme (paper, ink, serif), and left the style to
me. Success: switching to Book makes Library, Browse, a manga's page, Settings and the rest look
like printed paper, instantly, and switching back gives exactly today's look.

## What the user sees

- **Settings → Appearance** (a new card, first on the page): **Theme: Dark / Book** as two
  buttons. Picking one restyles the whole app at once, no restart.
- **Book** = a Kindle's calm, flat layout in a printed book's colours:
  - Cream paper background, the same paper as the novel reader's Book theme (`#f3e9d2`), dark
    brown ink text (`#2f2418`).
  - A book typeface everywhere: **Literata** (Google's free reading font, OFL), bundled in the app
    so it looks the same on every machine. Regular, SemiBold and Bold.
  - Flat: no glows or coloured fills. Cards and panels are paper with a thin rule around them
    (the novel reader's page-edge colour), corners less rounded.
  - Accent is a deep bookmark red instead of pink: primary buttons, progress, selected chips, the
    selected tab.
  - Top bar: a slightly darker paper, like a book's cover board, with a hairline under it. The
    selected tab is marked by a ribbon-red underline instead of the pink pill.
  - Covers stay in full colour, with a thin page-edge border.
  - Manga reader: paper behind and around the pages. Its floating controls (the pills and rails
    drawn over the pages) stay as they are, since they sit on top of page images.
- **Dark** is today's look, unchanged.
- **Saved per Profile**, like the other Settings. The Profile picker (before a Profile is open)
  uses the theme last used on this computer by a visible Profile. A hidden Profile's theme never
  reaches the picker: leaving a hidden Profile puts the picker back in the last visible Profile's
  theme, so nothing on the picker shows that a hidden Profile exists or how it is set (the rule in
  ADR 0003 and PROGRESS "hidden Profiles").

## Goals, non-goals, anti-goals

- Goals: every screen follows the chosen theme; switching is instant; the choice persists.
- Non-goals: a plain Light or grayscale e-ink theme (easy to add later once themes exist);
  rearranging any screen; the novel reader's own theme (it keeps its own Theme setting; choosing
  Book in both gives a matching look); putting the theme in backups.
- Anti-goals (a failure even if it works): text that is hard to read on paper (body and dim text
  must keep at least 4.5:1 contrast on the background and on cards); covers or page images tinted
  or filtered; the Dark theme looking any different from today; needing a restart.

## Constraints

- iced 0.14. The default font is fixed when the app starts (`application().default_font`), so a
  font that changes live must be set on the text itself.
- Colours live in `app/src/ui.rs` as `pub const`s (BG, SURFACE, SURFACE_HI, BORDER, TEXT,
  TEXT_DIM, ACCENT, ACCENT_SOFT, SUCCESS, WARNING, DANGER) used ~90 times across screens, plus ~20
  hard-coded colours (most in the manga reader's overlays, which stay).
- Per-Profile settings: `ProfileStore::setting/set_setting`. App-wide: `Profiles::app_setting`.
- Fonts are third-party: Literata's OFL licence ships with the app and the AppImage notices.

## Approaches

1. **Current palette in `ui` (chosen).** `ui.rs` keeps one current theme (set when a Profile opens
   or the setting changes); every colour constant becomes a function (`ui::text_dim()`), the
   widget style functions read it, `App::theme()` builds iced's `Theme` from it, and a `ui::text()`
   helper (plus `ui::font()/semibold()/bold()`) gives text the theme's font. Live switching,
   mechanical changes, one source of truth.
2. **Colours carried in iced's `Theme`** (style functions read `&Theme`). Idiomatic, but view code
   colours text outside style functions (`.color(ui::TEXT_DIM)`), where no theme is at hand, and
   our palette has more roles than iced's; it would mean reworking every screen for no visible gain.
3. **Apply on restart** (theme read at startup, Literata as the default font). The smallest change,
   but switching or opening another Profile would need a restart; ruled out by the anti-goals.

## Palette (my call; tuned on screenshots)

| Role | Dark (today) | Book |
|---|---|---|
| background | `#0e0f13` | `#f3e9d2` paper |
| surface (cards, inputs) | `#16181e` | `#f8f1e1` lighter paper |
| surface_hi (hover, chips) | `#20222a` | `#eadcbf` |
| border | `#2a2d36` | `#d8c9a8` page edge |
| text | `#e7e8ee` | `#2f2418` ink |
| text_dim | `#9599a8` | `#6b5a46` |
| accent | `#ff5d7a` | `#9b3426` bookmark red |
| accent_soft | accent at 16 % | accent at 12 % |
| success / warning / danger | today's | `#3f6b3a` / `#8a500f` / `#a32a20` |
| top bar | background | `#e8dbbd` cover board |
| radius | 10 (cards 14) | 4 (cards 6) |
| reader background | `#0e0e12` | paper |

Shadows on Book are soft brown (`rgba(60,40,20,.18)`) instead of black. Text on accent fills
stays white on both.

## Decided how

- `ui.rs`: `ThemeKind { Dark, Book }`, a process-wide current kind (atomic), `ui::set_theme`,
  `ui::theme_kind`, colour functions per role, font functions, `ui::text()`.
- Setting key `app_theme` (`"dark"`/`"book"`, anything else = Dark) per Profile; app-wide
  `last_theme` written whenever a visible Profile opens or changes its theme (never for a hidden
  one), read at startup and re-applied when the session ends (leaving a Profile for the picker).
- Fonts: `assets/fonts/Literata-{Regular,SemiBold,Bold}.ttf` (googlefonts/literata, `fonts/ttf`,
  3.103) loaded with `application().font(...)`; `assets/fonts/OFL.txt`; listed in
  `packaging/appimage/THIRD-PARTY-NOTICES.md`.
- Autopilot: `theme dark|book` to switch from scripts, for screenshots.
- A unit test pins the contrast anti-goal (text and text_dim against background and surface, both
  themes, ≥ 4.5:1).

## Left to the builder

Exact hover and pressed shades; per-screen spots that need a small fix once seen in Book (white
text on a light fill, a hard-coded dark panel); whether a given hard-coded colour is an overlay
that stays or chrome that follows the theme.
