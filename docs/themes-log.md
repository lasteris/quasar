# Themes validation

Base: 5eaeb4792c7a9dd929481012bc679729301b08e6

Persistence test first failed because light_theme did not exist, then passed after adding optional Surreal metadata and serde defaults. It round-trips both modes and compares all workspace content.

51 Rust tests passed. cargo fmt --all --check, cargo clippy --locked --all-targets -- -D warnings, cargo build --locked passed.

Theme::update is used after Theme::change so component tokens and GPUI Base receive the chosen palette. Dynamic drag preview closures capture the palette by value.

Inter regular/italic are embedded from pinned Google Fonts sources with OFL. The user was told it is an approximation, not the exact OpenAI Sans.

Visual limitation: Windows Computer Use list_windows timed out; no visual verification claimed. Native process smoke and final review remain.

Review fix: custom approval menu icons masked the left-side selected check in GPUI. Place the check on Side::Right so both the mode icon and selected state remain visible. Confirmed against PopupMenu::render_icon/render_item. This is a presentation-only correction; no new mirrored unit test.
Windows PrivateFontCollection recognizes both embedded files as Inter and its weight variants.

Final review: the only important issue (hidden selected check) was fixed with check_side(Right). No other important issues. Minor coverage gap accepted: legacy JSON defaults are tested; historical Surreal metadata absence was checked against the dependency decoder rather than a separate old-database fixture. Native appearance/menu wrapping remains unverified because the window helper timed out.
