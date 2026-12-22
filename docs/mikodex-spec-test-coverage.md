# Mikodex specification coverage

Run the focused suites from codex-rs with RUST_MIN_STACK set to 8388608 on Windows:

- cargo test -p codex-tui --lib mikodex_ -- --test-threads=1
- cargo test -p codex-cli --bin mikodex mikodex_ -- --test-threads=1
- cargo test -p codex-utils-home-dir --lib mikodex_ -- --test-threads=1

| Spec area | Automated checks | Remaining integration coverage |
| --- | --- | --- |
| Identity and data | Default home, override canonicalization, invalid overrides | Packaged CLI name and isolation of real login and daemon state |
| Agent Command Center | Korean-layout new-task shortcut, physical base-layout shortcut during Hangul composition, viewed-task unread clearing against stale refresh and queued read-state replay, pointer selection of a task row without opening it, narrow task rows, single details slot, divider, tree collapse, parent metadata, persistence, existing indexed task refresh after a fresh thread starts, full-screen fallback | Full launch through the CLI and interactive task switching |
| Command reference | Five Mikodex commands appear first in their own group; Codex commands, including /model, follow in a separate group | Visual check in a narrow terminal and with dynamically available commands |
| Panel layout | Nested splits, unavailable panes, full title-row hitbox and Agent Command Center grip spacing and center-drop preview, edge split and center swap, default geometry materialization with stable panel IDs, editor drag and swap, normal-view resize, junctions, four-way geometric focus and exact Ctrl+Alt+Shift+Arrow mapping, conversation activation routing, settings, saved side-chat ID and history after restart | Verify modifier delivery through Windows Terminal → SSH → Windows and restart with an edited layout in a real terminal |
| Transcript and input | Server lifecycle timestamp selection, correction fallback preservation, streamed assistant timestamp in native scrollback without resize, assistant and collapsed-tool placement, normal and command-only grouped summaries, raw table rendering, preference dispatch and persistence, cache budgets, Korean keyboard | Windows Terminal replay with a real restored session and narrow-panel wrapping |
| Background | Custom image persistence and toggle, Braille 8-dot alpha threshold at 112, one alpha-weighted color per cell, no luminance two-tone split, RGB without OSC, compositing, default and custom color without OSC | Clear through the normal command and live SSH terminal behavior |
| Windows updates | Digest receipt, changed same-version file tree, path safety, download digest rejection, prompt choices, same-version asset and dismissal decision, real swap in temporary directories, daemon sync eligibility and once-per-digest marker | Full startup prompt with a packaged binary and mock release service, actual daemon replacement and log in an isolated installed package |

The swap test requires Windows PowerShell and uses temporary directories only. Do not use a developer's active installation or daemon for integration checks.
