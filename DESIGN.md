# GM5HG0A Control — Style Reference

> Source of truth extracted from the verified Phase B prototype ([styles.css](file:///d:/ai-work/mechrevo-control/prototype/web/styles.css), [index.html](file:///d:/ai-work/mechrevo-control/prototype/web/index.html), [fan_curve.js](file:///d:/ai-work/mechrevo-control/prototype/web/fan_curve.js), [app.js](file:///d:/ai-work/mechrevo-control/prototype/web/app.js)).
> Phase C (`crates/app-ui` using `gpui 0.3.0` + `gpui-component 1.1.0`) MUST follow these exact tokens and rules.

## Tokens — Colors

Dark mode is the default; Light mode is user-toggleable.

| Role | Token | Dark Value | Light Value | Where Used |
| :--- | :--- | :--- | :--- | :--- |
| App background | `--bg` | `#09090b` | `#f8f9fa` | Window/body root canvas |
| Sidebar / Header surface | `--surface` | `#0c0c0f` | `#ffffff` | Fixed `220px` sidebar, `56px` topbar |
| Card surface | `--card` | `#111114` | `#ffffff` | KPI cards, mode cards, tables, panels |
| Hover / elevated surface | `--card-hover` | `#18181b` | `#f4f4f5` | Button/card hover, code chips, skeleton base |
| Active surface | `--active` | `#1f1f24` | `#eceef1` | Active pressed/selected subtle fills |
| Primary border | `--border` | `#27272a` | `#e4e4e7` | All `1px` card, sidebar, topbar, input borders |
| Strong border | `--border-strong` | `#3f3f46` | `#d4d4d8` | Hover/focused card borders |
| Primary text | `--fg` | `#fafafa` | `#09090b` | Headings, KPI big numbers, primary labels |
| Secondary text | `--fg-muted` | `#a1a1aa` | `#52525b` | Descriptions, table headers, secondary metadata |
| Subtle text | `--fg-subtle` | `#71717a` | `#71717a` | Eyebrows, unused `255` fan-table tail rows |
| Accent (Primary) | `--accent` | `#38bdf8` | `#0284c7` | Active nav indicator, CPU sparkline, primary focus |
| Accent subtle fill | `--accent-soft` | `rgba(56, 189, 248, 0.11)` | `rgba(2, 132, 199, 0.09)` | Active nav pill, active mode badge |
| Success | `--success` | `#10b981` | `#059669` | Online dot, `VERIFIED`, `NVML 在线`, fan sparkline |
| Warning | `--warning` | `#f59e0b` | `#d97706` | OEM conflict banner, power/memory sparkline, `INFERRED` |
| Danger | `--danger` | `#ef4444` | `#dc2626` | Offline banner, `UNVERIFIED` badge, `≥85°C` fan danger zone, Fan Boost active |
| Secondary chart | `--violet` | `#a78bfa` | `#7c3aed` | GPU VRAM bar / secondary curve trace |
| Danger zone fill | `--danger-zone-fill` | `rgba(239, 68, 68, 0.14)` | `rgba(239, 68, 68, 0.14)` | Fan curve `≥85°C && <75%` prohibited region |

## Tokens — Typography

- **UI Sans (`--font-sans`)**: `Inter, "Segoe UI Variable", "Segoe UI", "Microsoft YaHei UI", "PingFang SC", system-ui, sans-serif` — all UI labels, headings, banners, tooltips.
- **Monospace (`--font-mono`)**: `"Cascadia Code", "JetBrains Mono", "SFMono-Regular", Consolas, monospace` — register hex (`0x0740`), CLI commands, audit values, numeric inputs.
- **Numeric Discipline**: Every live metric (temperature, watts, RPM, percent, memory, table numbers) MUST use `tabular-nums` so 1.5s polling never shifts text horizontally.

| Scale | Size | Weight | Line Height | Usage |
| :--- | :--- | :--- | :--- | :--- |
| Page Title | `18px` | `600` | `1.3` | Topbar active view title |
| KPI Hero Number | `28px–32px` | `700` | `1.1` | Primary metric inside Overview KPI cards |
| Section Heading | `15px–16px` | `600` | `1.35` | Card titles, dialog headers |
| Body / Control | `14px` | `400–500` | `1.5` | Default copy, buttons, nav items |
| Compact Card Title | `13px` | `600` | `1.35` | 3-column battery cards, dense controls |
| Meta / Badge / Table Head | `11.5px–12px` | `500–600` | `1.3` | Status pills, table headers, eyebrows |

## Tokens — Spacing & Shapes

- **Spacing Scale**: `4px`, `6px`, `8px`, `10px`, `12px`, `16px`, `18px`, `20px`, `24px`.
- **Corner Radii**:
  - Small controls / chips / inputs / code: `6px–8px` (`--radius-sm: 8px`)
  - Cards / panels / nav items: `12px` (`--radius: 12px`)
  - Modals / large surfaces: `16px` (`--radius-lg: 16px`)
  - Status pills / toggle switches: `999px`
- **Borders**: Crisp `1px solid var(--border)` everywhere. Do not rely on heavy drop shadows to separate cards.
- **Shadows**: Only for floating surfaces — dialogs (`--shadow-lg`), toasts & demo drawer (`--shadow-md`).

## Components

- **Sidebar Navigation**: Fixed `220px` left rail (`--surface`), 5 items (`总览仪表盘`, `性能与功耗`, `风扇曲线`, `电池与键盘`, `状态与审计`), active item uses `--accent-soft` background + `--accent-border` + right dot indicator; footer houses hardware channel capsule (`ProjectID 0x19`, live/mock mode) and theme switch.
- **Topbar (`56px`)**: Left view title; right cluster with live pulse badge (`实时 · HH:MM:SS`), write-lock status button (`硬只读` / `只读锁定` / `已解锁`), and global `强力冷却` toggle.
- **Priority Banner**: Full-width rounded card (`12px`) above main content; severity order: `Offline (danger)` > `OEM Conflict (warning)` > `Driver/Model Error (danger)` > `Hard/Soft Read-Only Notice (accent/neutral)`.
- **KPI Card**: `1px` bordered `--card` (`12px` radius, `18–20px` padding), top row with label + `34×34` rounded icon tile, hero `tabular-nums` metric + status pill, compact key-value rows, and bottom `60`-point sparkline or progress bar.
- **Buttons**:
  - Primary / Accent, Secondary (`--card-hover` + `--border`), Ghost, Danger (`--danger`).
  - States: `hover` darkens/brightens border, `disabled` (`opacity: 0.5`, `cursor: not-allowed`), `busy` (`opacity: 0.75`, inline spinner, `pointer-events: none`).
- **Fan Curve Canvas (`640×300` logical aspect)**: Dashed grid (`10°C` / `20%`), red `≥85°C && <75%` danger rectangle (`y_top = duty_to_y(75)` to bottom `duty_to_y(0)`), dashed official reference line, live temperature vertical guide, draggable active handles, paired with right-aligned 16-row table (`255` tail rows muted).
- **Modal Dialog**: Native `<dialog>` (GPUI `Modal`) centered over dimmed blurred backdrop (`rgba(0,0,0,0.65)`), used for `UNLOCK_EC_WRITE` write-lock confirmation.
- **Toast Stack**: Fixed top-right (`top: 70px; right: 20px`), semantic left accent bar, auto-dismiss `4s`.
- **Protocol Badges**: Compact pills — `VERIFIED` (green), `UNVERIFIED` (red), `INFERRED` (amber).

## Layout

- **Desktop Window Frame**: Default `1180×760` (min `900×600`), CSS Grid `220px 1fr` columns × `56px 1fr` rows.
- **Overview Grid**: 2×2 KPI card grid (`gap: 16px`) + full-width bottom quick-control bar.
- **Performance Grid**: 4-column mode card row + full-width Custom PL1/PL2/PL4 slider panel.
- **Battery & Keyboard**: 3-column equal battery protection options (`repeat(3, minmax(0, 1fr))`, single-line headers) + locked `UNVERIFIED` keyboard preview card.
- **Responsive Breakpoint**: `< 960px` collapses sidebar into overlay drawer and stacks multi-column grids to single column.

## Do's and Don'ts

- **DO** keep numbers `tabular-nums` and right-aligned in tables so live telemetry never jitters.
- **DO** keep view transitions instant on polling updates — never attach fade-in `opacity: 0` animations to containers re-rendered by telemetry ticks.
- **DO** distinguish hard read-only (`write_capable = false`) from soft read-only (`read_only = true`) and surface actionable CLI hints.
- **DO** mark every `UNVERIFIED` hardware item visibly and keep its write controls disabled.
- **DON'T** add neon gaming gradients, decorative illustrations, or rainbow glows — data clarity is the aesthetic.
- **DON'T** overwrite dirty user drafts (PL sliders or fan curve edits) during background telemetry polling.

## Agent Prompt Guide

Read this file before writing or editing any UI in `prototype/web/` or `crates/app-ui/`. Reuse the exact Dark/Light hex tokens above, keep every live numeric metric in `tabular-nums`, preserve `1px` subtle borders over heavy shadows, keep polling updates zero-flicker, and never expose raw errors or unverified write actions as enabled controls.

## Open questions

- `prototype/web/styles.css` defines a few extended aliases (`--card-2: #131316`, `--card-elevated: #16161a`, `--border-soft: #1d1d21`) alongside core `--card: #111114` and `--border: #27272a`; in Phase C (`crates/app-ui/src/theme.rs`), consolidate to the core 13 tokens unless nested elevation explicitly requires `--card-hover`.
- `UNVERIFIED` single-zone keyboard backlight (`0x078C`) and EC temperature candidates (`0x043E`/`0x044F`) remain visibly locked/badged until verified in an explicit manual single-step hardware check.
