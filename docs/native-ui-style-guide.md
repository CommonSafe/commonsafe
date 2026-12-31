# CommonSafe native UI style guide

**Version 1.0 · 2026-12-31 · Design target, not release acceptance**

This is the shared visual and interaction contract for the macOS, Windows, iPhone and iPad clients. It consolidates the approved desktop v10, iPhone portrait v3 and adaptive iPad v1 design directions (2026-12-27). The prototype artifacts remain in the design archive. The native apps must use their platform UI technologies; a WebView is not a substitute.

The approved design is not permission to introduce unsupported functionality or change existing behavior. Implement a feature only when its own requirements and acceptance criteria are met. A native preview is evidence of appearance, not evidence that the application works. See [client integration](client-integration.md), [local candidate review](local-candidate-review.md) and [code quality](code-quality.md).

## 1. Product character

- Calm, compact, mail-inspired workspace. A clear entry list, familiar navigation, and readable detail area are more important than decoration.
- Read-first: viewing and selecting are not editing. Explicit Edit, Save, and Cancel for supported edit flows. Double-click reads; never enters editing implicitly.
- Keep search, group selection and scroll position stable across ordinary navigation. Do not surprise the user by rearranging controls when selection changes.
- Make Mac and Windows recognizably the same product. Preserve the same hierarchy, semantic colors, density, labels, action placement and selected state. Use native platform input, focus, accessibility and system conventions rather than a pixel-perfect browser clone.
- Respect system light/dark, contrast, font scaling, reduced motion and DPI. Accessibility overrides cosmetic parity.

## 2. Shared semantic color tokens

Use the same semantic roles on every platform, not OS-specific arbitrary palettes. Hex values are the approved prototype baseline. Store named tokens once per platform; map them into native styles, not into independent per-screen constants. Adapt contrast for accessibility; record any deliberate deviation.

| Semantic role | Dark | Light | Purpose |
| --- | --- | --- | --- |
| Canvas | `#17191D` | `#E9EDF3` | Background behind the workspace |
| Sidebar / header | `#1E2126` | `#F3F5F8` | Navigation and global header |
| List surface | `#22252A` | `#FFFFFF` | Entry list |
| Detail surface | `#191C21` | `#FFFFFF` | Read/edit content |
| Raised surface | `#24282F` | `#F4F6FA` | Cards, pills, secondary container |
| Input surface | `#30343B` | `#E9EDF4` | Search and ordinary input backgrounds |
| Divider / border | `#383D46` | `#DBE1EA` | Subtle structural separation |
| Primary text | `#EDF0F5` | `#172536` | Titles, values and important labels |
| Secondary text | `#A0A8B6` | `#536477` | Supporting labels and metadata |
| Quiet text | `#798393` | `#748194` | De-emphasized text, not sole signal |
| Accent | `#92BDFF` | `#205EAC` | Current selection, primary action and focus |
| Accent surface | `#314766` | `#D7E7FB` | Active navigation and accent containers |
| Selected row | `#293E5A` | `#E7F0FC` | Selected list row |
| Strong emphasis | `#A6CEE9` | `#215BA1` | Secondary strong accent |
| Positive | `#84D4B1` | `#267A57` | Supported successful state |
| Warning | `#E6B770` | `#97610F` | Caution, pending or attention |
| Error | `#F29B96` | `#B94238` | Actual error |
| Shadow | `#10111580` | `#A0AAB733` | Transient overlays only (RGBA) |

Do not use color alone for selection, error, status or focus. Use an accessible focus indicator, text and/or icon as appropriate. Verify readable contrast on each actual surface and in high contrast mode; a prototype's color swatch does not establish accessibility compliance.

## 3. Typography, spacing and components

Values below are logical design units, normalized rather than physical pixels. Map them to points on Apple platforms and density-independent units on Windows. Use platform system typefaces (SF on Apple, Segoe UI on Windows). Let large-text settings expand controls and rows. Use semibold or bold for titles rather than excessive size or all-caps.

| Role / component | Desktop baseline | Phone / tablet adaptation |
| --- | --- | --- |
| Brand | 17 logical units, bold | 19 when a separate title is needed |
| List title | 19, semibold | Phone 23; landscape iPad around 20 |
| Entry title | 14, semibold | Phone/tablet 15–16 |
| Standard body / labels | 14 | 15–16 where appropriate |
| Field value | 15, regular, line height about 1.35 | 16, wraps at narrow widths |
| Section caption | 12, semibold, restrained uppercase / tracking | Preserve hierarchy, expand with text settings |
| Main detail title | 24, semibold (compact title block) | Scale with width and Dynamic Type |
| Search field | 42 high, 9 radius, 12 horizontal padding | Mobile search pill 56 high, 28 radius |
| List row | 66 minimum, 11 vertical / 15 horizontal padding | Comfortable touch rows, grow for larger text |
| Icon action | 34 square, 7 radius | At least 44×44 touch target |
| Navigation row | 9 vertical / 10 horizontal padding, 7 radius | At least 44 high, allow label wrapping |
| Content separator | 1 logical unit | Same semantic divider, density adjusted |
| Detail field row | 12 vertical padding, label/value stacked | Same order; allow long values to wrap |
| Primary button | Consistent radius 7–9, accent fill | Touch target >=44; floating action 54 high, radius 18 |

Use a small spacing scale (4, 8, 12, 16, 20, 24); 10/14/18 are accepted where the reference explicitly uses them. Keep panel chrome restrained, align labels and dividers, and maintain consistent left/right insets. Prefer one strong accent action rather than multiple equally prominent buttons.

### Common components

- Global search has a leading search icon, a clear label or placeholder, and a stable location. Show only supported filters; keyboard shortcut display must reflect a real shortcut.
- Entry row: primary title, optional supported subtitle, small leading identity marker, and consistent trailing action/metadata slot. Use a full-width selected row and a thin accent marker. Repeated rows must not shift when one optional action is absent.
- Navigation: section labels and simple outline icons, with current view clearly marked. Show accurate counts only where available.
- Detail: stable header/action area, prominent compact title, then ordinary stacked label/value fields with reserved action positions. Preserve the existing behavior and presentation constraints for protected fields. Do not add new disclosure, copying, access or other security behavior to match a mock.
- Toolbars: selection-dependent actions reserve stable slots. An unavailable action is hidden and unfocusable if inapplicable, or disabled with an accessible explanation if temporarily unavailable. Do not simulate a functioning unsupported action. Keep common actions at the same edge; optional ones fill the outside slot.
- Status and feedback: brief plain-English text. Distinguish empty, loading, no matching results, unavailable and actual error. No fabricated state, capability or success indicator.
- Use semantic icons rather than platform-specific ornamental details. SF Symbols and Windows native icons may differ in shape, but must convey the same action; provide accessible names. No WebView.

## 4. Layout by device

### macOS and Windows: desktop v10

Three persistent areas at usable widths: left navigation, middle list, right read-first detail. Global header aligns the product mark with the left rail, prominent search over the workspace, and supported fixed actions on the right. Use edge-to-edge surfaces and discreet dividers; each content pane can scroll independently.

- Desktop reference at 1080 × 490 logical units: 64-high header, 215-wide sidebar, remaining space divided approximately equally between list and detail (about 20/40/40). At wider windows the sidebar target is 250 and the list/detail ratio is approximately 1.12:1. Keep sensible minimums and avoid clipping.
- List header shows view name and truthful result count; stable action strip above the list, not a moving overlay. Use 64–66 high rows in the fully styled target.
- Detail header shows Entry details and supported actions. Title is the visual anchor, not a disproportionately large toolbar. Read-only presentation is the default.
- At narrow widths adapt to a smaller sidebar or list/detail navigation rather than overlap or truncate required controls. Maintain keyboard focus, search and selection according to current supported behavior.
- Native controls and system focus matter. Mac uses SwiftUI/AppKit where needed; Windows uses supported native UI with native keyboard, accessibility and DPI semantics. Custom style only when those semantics can be maintained.

#### Responsive desktop window contract

Desktop windows must be resizable, not merely a fixed-size three-pane dialog. Layout responds to **available content width**, not device name, monitor resolution, or assumed DPI. The following widths are review samples from the v10 design, not hard physical-pixel breakpoints.

| Available width | Layout target | Required behavior |
| --- | --- | --- |
| 1440+ logical units | Full workspace | Comfortable 250-unit navigation rail and spacious list/detail; low-density whitespace is intentional. |
| About 1080 | Compact three-pane | Approximately 215-unit rail, remaining width shared by list/detail; shrink spacing before clipping text or actions. |
| About 760 | Compact two-area | Compact navigation plus one list-or-detail area; retain selection and make Back/navigation obvious. |
| About 520 or a constrained window | One main content pane | Reach views/groups through an accessible native navigation menu/drawer, with search and detail navigation available. The browser reference hides the rail; the native app must not strand navigation. |

Allow normal drag-resizing, maximize/restore, and window movement across different-DPI monitors. Choose transitions based on minimum usable content and accessibility text sizes, not literal CSS breakpoints. When a preferred pane will no longer fit, adapt the presentation (collapse or switch panes) rather than imposing the full desktop width. Set a platform minimum only where even the compact view becomes unusable. No horizontal clipping, overlapping controls, cropped labels, off-screen essential actions, or forced tiny text. Ordinary lists and detail content scroll independently where appropriate; persistent actions remain reachable.

Resize in both directions, including while a supported search, selection, scroll position or edit exists; preserve allowed state without silently discarding changes. Existing security/lifecycle rules always take precedence. Ensure focus remains on an appropriate visible native control, avoid focus traps, and keep keyboard navigation and accessibility labels available in every layout. Verify light/dark, high contrast, and large text; Windows DPI changes must not create a different semantic layout.

For review, capture wide, regular, compact, and smallest supported desktop sizes in both native platforms, plus iPad split-window and rotation sizes. Document intentional differences in the issue.

### iPhone: portrait v3

One pane at a time, a compact mail-style list rather than compressed desktop columns.

- Across the top, a 56-high search pill with a 44-square left hamburger and a 44-diameter active-vault circle on the right. The middle remains search text. Show a truthful name/state for the selected vault through the supported control.
- Hamburger opens the left navigation drawer; active-vault selector opens the quick vault/manager surface. No redundant bottom tab bar. Retain safe-area insets.
- Entry tap opens read-only detail; Back returns to the same list state. Use explicit edit/save/cancel when supported.
- Supported New entry action floats at lower right, around 54 high; hide it where inapplicable, including detail/selection views. Never show an unsupported action simply to mirror the prototype.
- Respect Dynamic Type, VoiceOver, touch targets, keyboard, safe areas and device rotation.

### iPad: adaptive v1

- Landscape uses a persistent list and detail pair, with the same mobile search pill and drawer. List width is approximately 31% (target min 305, max 405 logical units), rest detail; search/header area on the list side around 82 high.
- Portrait uses full-width list-to-detail navigation as on iPhone. Both orientations use the same labels, selection and interaction model.
- Navigation drawer covers the list with backdrop; vault switcher/manager centered and sized for available content. Rotate without losing ordinary search, selection, scroll or supported draft state. Do not introduce automatic discard.
- Use physical keyboard, touch and pointer conventions appropriate to iPad. Preserve tablet-specific comparison layout in the approved Checkup design when implementing it.

## 5. Interaction and feature boundaries

The style guide does not redefine vault access, protected data, locking/unlocking, clipboard, close protection, encryption, import, or sync safeguards. Preserve the existing behavior and the separately reviewed feature requirements; do not simply duplicate prototype interactions if a feature is not yet supported. No real vault data in previews, tests or logs, no new fixed credential literals in tests, and no change to required verification.

Named vault management, favorites, batch actions, editing, custom fields, migration and Vault Checkup have separately tracked requirements. They must not be invented as inactive mock controls or shown as available until qualified. When supported:

- A named vault selector and explicit Add Existing/Create New/Manage vaults should reflect actual capabilities and statuses.
- Edit/Save/Cancel are explicit. Existing unsaved-change protection remains authoritative; navigation does not silently discard.
- Custom-field ordering, attachments, history and metadata follow the approved component patterns and the actual supported actions. Metadata and history use consistent disclosure headers.
- Use truthful counts and review state for Vault Checkup/duplicate comparisons; the supported comparison/merge rules are not modified by a style guide.
- Retain the application's existing protected-field, copied-data and lifecycle behavior; do not use a visual similarity request to change those protections.

## 6. Cross-platform implementation and review checklist

For every native UI issue, review this guide and the versioned approved prototype before writing code. Record affected platforms, applicable components/tokens, existing supported behavior, and any deviations in the issue or PR. Use shared design roles across separate native implementations, not a shared WebView. An example visual or native inert rendering does not constitute an app acceptance test.

| Check | Required evidence |
| --- | --- |
| Visual fidelity | Side-by-side reference and native ordinary fictional renders at matched logical size; compare panel proportions, surface colors, text hierarchy, selection, stable action positions |
| Theme | Light/dark and high-contrast environment; verify actual native focus and readable contrast |
| Resize / density | Desktop wide, regular, compact and smallest supported window; live drag resize both directions; Windows 100% and high DPI; iPhone compact; iPad split-window, portrait and landscape |
| Interaction | Native keyboard and pointer on desktop, touch on mobile, ordinary search/selection/scroll preservation and supported actions |
| Access | Accessible names, roles, visible focus, supported keyboard navigation, VoiceOver/Narrator, text scaling; no accessibility regression |
| Regression | Existing platform build, lint and relevant native tests; maintain existing assertions, protections and no new suppressions |
| Evidence honesty | Separate native app runs from inert visual studies, build-for-testing from executed tests, and passing tests from environmental blockers |
| Quality | Check changed files using local linters and Sonar CLI where supported before push; required hosted checks remain authoritative |

Use 1440×900, 1080×490, a compact 760×650 sample and a constrained 520×650 sample (or the actual smallest supported native size) for desktop review. On mobile, compare the approved phone portrait and adaptive tablet layouts at matching logical dimensions. Use only fictional ordinary data; if capture is prevented by app protection, retain it and document that limit. An isolated inert visual renderer may demonstrate styling feasibility, but never substitute it for actual app acceptance.

**Definition of done:** each target matches the agreed visual hierarchy and supported interaction design, appropriate native acceptance is recorded, and all existing checks remain intact. A build or screenshot alone is not done.
