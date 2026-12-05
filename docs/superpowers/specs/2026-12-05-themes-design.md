# Quasar themes

User selected Graphite (dark) and Paper (light) from the palette preview. Add a sun/moon toggle, a permissions icon and explain the agy-policy mode. Preserve CLI behavior.

Use the exact preview colors and one shared palette for custom views and GPUI components. Default to Graphite; save the explicit choice in workspace metadata. The toggle remains available with a hidden sidebar. Use an icon of the destination mode and a tooltip naming it.

Permissions use ShieldCheck for Quasar review and Settings for agy policy, with readable menu descriptions. Policy mode still defers to the CLI; it is not unconditional approval.

Typography: embedded Inter with Cyrillic, normal 14 px UI and 16 px messages/composer; medium headings. OpenAI Sans is the brand typeface, not a system font available here. Inter is an explicitly approximate replacement, bundled under OFL; do not copy private app assets.

Approaches: changing only root colors leaves menus/dialogs inconsistent; prefer central palette plus Theme::update synchronization. System theme following is unnecessary because the user requested a manual two-state toggle.
