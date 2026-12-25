# Browser client style: ink on paper

The browser client looks like the things on a D&D table: printed forms, handwriting, notebook pages. This document is the reference for every new panel. The tokens live at the top of [`web/style.css`](../web/style.css).

## Who made this mark?

The typeface tells the reader where a value came from. Pick the class by origin, not by looks.

| Mark | Class | Face | Use for |
|---|---|---|---|
| Printed | none | Alegreya (headings), Alegreya Sans (labels, controls) | labels, boxes, buttons, anything the app itself says |
| Written | `.written` | Patrick Hand, pen blue | what a person entered: names, ability scores, items, spells, notes, overrides |
| Pencilled | `.pencil` | Alegreya Sans, grey | what the rules engine computed |

An override is written beside its struck-through pencilled value. Never show an override without the computed value next to it.

## Colour

- Use the tokens (`--paper`, `--ink`, `--pen`, ...); no literal colours outside the two theme blocks and `web/art/`.
- **Red means damage, danger or the current turn.** Links, hover and focus are never red.
- Amber is for warnings that do not block.
- Both themes, `daylight` and `candlelight`, define every token. Text tokens keep at least 4.5:1 contrast on `--paper`, `--paper-2` and `--field`.
- Colour is never the only signal; pair it with text, weight or a border.

## Objects

- **Character:** a printed sheet. Ability boxes on the left, combat in the middle, statuses and features on the right, spells below.
- **Note:** `.paper-note`, a ruled page with a red margin line. The line height equals the rule spacing.
- **Handout:** `.paper-letter`, a loose letter.
- **Trackers** (slots, death saves, hit dice): square boxes that fill with ink.
- Sections are separated by a printed rule under the heading, not by nested cards. Controls keep square corners.
- **Boxes are scrolls.** Panels use the `--scroll` frame and stat or ability boxes the smaller `--slip` frame, both as `border-image`, so the rolled ends keep their size and stay put while a panel scrolls. Do not nest a scroll in a scroll; a slip inside a scroll is fine. Rows and forms inside a panel stay plain.
- The frames in `web/art/` cannot read CSS tokens. When `--paper` or `--field` changes, change the matching fill there.

## Limits

- Combat numbers (HP, AC, initiative) are printed, large and in tabular lining figures. Never handwriting.
- Handwriting is never smaller than 1.1rem and never used on a control.
- No textures or images behind text; the notebook rule is the only pattern.
- Fonts are bundled in `web/fonts/` with their OFL licences, because the CSP allows `font-src 'self'` only. It also blocks inline `style` attributes, so set dynamic sizes through Leptos `style:` bindings.

## Behaviour

- A command must not rebuild a form. Read state through a `Memo` of the slice a panel shows, and key lists by id with a `Memo` per row.
- A form keeps its input while a command runs and after a refusal; it resets in `execute_command_then` once the server accepts.
- Feedback must not move the layout: the status line sits in the top bar.
