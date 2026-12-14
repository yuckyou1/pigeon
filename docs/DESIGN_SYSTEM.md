# Design system

Status: Phase 0 design specification. The original mark below is a draft vector for the Phase 1 shell. It is embedded as source for review and has no runtime dependency.

## Identity

The Pigeon wordmark pairs a compact, forward-facing profile with a clear text label. The silhouette uses a short beak, upright neck and angled folded wing. Use the silhouette at 16–24 px without a container. Use a single accent fill or the current text color in monochrome. Keep open space of one quarter of the mark width around the symbol. Put the tagline in About and documentation. Brand artwork is ornamental beside the named app and hidden from assistive technology there. Provide an accessible label when the mark is the sole identity.

```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" fill="none">
  <path fill="currentColor" d="M3 23.7 8.4 18l-1.2-4.2 5.6 2.4 2.1-6.1a6 6 0 0 1 11.5.4l3.6 1.8-4.1 2.2-.8 3.8a9.4 9.4 0 0 1-9.2 7.5H6.2L3 23.7Z"/>
  <path stroke="white" stroke-opacity=".85" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round" d="m10.2 18.8 5 2.2 4-3.1"/>
  <circle fill="white" cx="22" cy="10.7" r="1.15"/>
</svg>
```

In the dark theme, fill the wing and eye with the dark surface token so they remain distinct from a light silhouette. Verify the rendered mark at 16 px, 24 px, and 32 px before choosing a packaged app icon. Defer formal Windows icon assets and high-contrast review to the native shell work.

## Layout and navigation

- A persistent workspace rail about 208 px wide holds WORKSPACE (Overview, Contacts, Campaigns, Sequences, Inbox, Templates, Leads) and SYSTEM (Email accounts, Activity, Settings). Use 16 px familiar Lucide icons and visible labels. Current selection uses an accent wash and a semantic selected state. Preserve a labeled drawer or compact rail when resizing. At 800×600 the rail and main pane remain usable, with scrolling confined to intentional regions.
- Main canvas starts with a compact title row and direct actions, then filters or a search control when needed. Use a 34–38 px row target for dense tables and a resizable or bounded inspector for a selected record. Prefer inline detail for quick review, a dedicated work area for editing, and modal dialogs for decisions that require deliberate confirmation.
- Show real data once loaded. Phase 1 includes navigation, truthful foundation status, and theme settings. Planned routes explain their status with one concise sentence, without decorative charts or controls that suggest a working mail feature. Future empty states offer the next available action. Differentiate empty, loading, locked, filtered-to-zero, and failed states.

## Tokens

Use system UI first: Segoe UI Variable or Segoe UI on Windows and the platform `system-ui` fallback. Use native monospace only for exact technical IDs and codes. Typography sizes in CSS px: 12 metadata, 13 body and table, 14 control labels, 18 view title, 22 focused form heading. Line heights 16, 19, 20, 24, and 28 respectively. Use 4, 8, 12, 16, 24, and 32 px space tokens, 1 px dividers, 6 px controls and 8 px panels. Reserve elevation for transient overlays.

| Token | Light | Dark |
| --- | --- | --- |
| Canvas | `#F6F7F9` | `#13161C` |
| Surface | `#FFFFFF` | `#1B1F27` |
| Text | `#232833` | `#E6EAF2` |
| Secondary text | `#505A6B` | `#B1BBCC` |
| Divider | `#D8DEE8` | `#353D4B` |
| Control border | `#7A879D` | `#778398` |
| Accent and focus | `#334D9E` | `#AAB9FF` |
| Primary button text | `#FFFFFF` | `#13161C` |
| Success text | `#17644B` | `#88D9BB` |
| Warning text | `#7C4B0B` | `#F5CD85` |
| Error text | `#992F39` | `#FFABB1` |

Use status labels with color and icon so outcomes can be understood without color. Keep `Accepted`, `Bounced`, `Failed` and `Needs reconciliation` distinct. Reserve red for errors and destructive actions. Test text contrast against each actual background and non-text affordances against adjacent surfaces. Target WCAG 2.2 AA, including 4.5:1 for normal text and 3:1 for essential control boundaries and visible focus. Verify Windows text scaling, forced colors and reduced motion. [WCAG 2.2](https://www.w3.org/TR/WCAG22/)

## Interaction contracts

- Buttons and links use native semantics, keyboard activation and a visible focus indicator. Retain logical tab order. Active sidebar route is announced. Keep normal browser or native selection shortcuts intact. `Esc` closes temporary overlays and returns focus to the trigger. Use Radix dialogs and menus selectively, with explicit title and description.
- Phase 1 uses standard keyboard navigation and theme selection. Later shortcuts can include `Ctrl+K` for command navigation and `Ctrl+F` for view search where implemented. Document them in the application, scope them to the appropriate view, and avoid capturing input inside an editor.
- Use brief opacity transitions for lightweight disclosures and follow the reduced-motion setting. Show progress for import, sync, and backup, with aria-live announcements only for material state changes. Avoid moving layout when loading rows or changing counts.
- Preview launch in a two-step flow. First inspect recipients and the actual rendered message, then confirm sender, recipient count and schedule in an explicit dialog. Keep validation next to the field. Preserve input on recoverable error and show concise repair actions. Separate cancel campaign, discard draft, and global suppression actions from routine primary controls.
- Treat theme as `System`, `Light`, or `Dark`, stored locally. Apply system preference while mode is `System`. Browser smoke covers dark/light and keyboard traversal. Native checks exercise WebView2, zoom and OS theme behavior with the same tokens.

[Product specification](PRODUCT_SPEC.md) · [Phase 1 acceptance](ACCEPTANCE_CRITERIA.md#phase-1-foundation)
