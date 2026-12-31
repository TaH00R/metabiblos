# Studio and reader design

Design direction: original editorial publishing environment, not a generic analytics dashboard or imitation of a proprietary editor. Warm neutral canvas, ink typography, restrained accent, dark theme option. Document is the visual focus. Responsive and keyboard-first.

## Studio routes
- Library/projects: recent covers, title, status, import action, empty state, search; no fake stats.
- Import: drop file, format/options, progress with cancel and error diagnostics.
- Reconstruction review: left chapter tree, center structured content, right source/provenance and warnings. Toggle source panel, show unresolved issues, accept or correct suggested blocks.
- Customize: preview canvas, theme controls (palette, font, line height, content width, navigation, code style); desktop/tablet/mobile previews; reset token/theme.
- Export: select HTML/ZIP, revision, optional search, offline assets, validate, artifact download; explicit publish confirmation if hosted.
- Reader: TOC, search, previous/next, settings, later highlights and progress; accessible mobile drawer.

## Layout behavior
Desktop: collapsible sidebar 240–280px, main document flex, inspector 280–320px; content max width configurable (default ~70ch). On narrow viewports, panels become drawers; preview never squeezed into unreadable column. All controls labeled, actionable and functional. Use real source-derived content, honest empty/error states, and no decorative badges. Theme changes preview immediately but persistence explicit/autosaved with feedback.

## Theme format direction
Theme = metadata + schemaVersion + tokens + allowed template variants + optional sanitized CSS. Tokens include background, surface, text, muted, accent, border, fontBody, fontHeading, fontCode, lineHeight, contentWidth, spacing, codePalette. Validate colors and widths, enforce minimum accessible contrast or warn/block depending on critical issue. Fonts bundled only with compatible licenses; system font fallback offline.

## Reader accessibility
Landmarks, one coherent heading hierarchy, skip link, keyboard interactions, visible focus, no color-only meaning, accessible labels, accessible math alternatives, meaningful alt text prompts; screen reader test. Zoom to 200%, check reflow at 320 CSS px. Reduced-motion disables animation. No automatic audio. Keyboard shortcuts documented and never override essential browser/assistive controls.

## Design validation
Use screenshot comparisons on original fixtures at 360/768/1440; test keyboard-only import, edit, theme and export; inspect Studio and actual exported offline pages. Use generated or owned/public-domain covers only; no source book excerpts used for marketing by default.
