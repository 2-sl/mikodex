# Custom panel layouts

Mikodex arranges panel instances in a recursive tree of rectangular splits. Each split divides its area into columns (side by side) or rows (top to bottom). Nested splits can form mixed layouts and grids. The built-in panels remain the Agent Command Center, main conversation, command list, and paired side conversation. A layout can also contain additional session viewers, empty panels, and interactive shell terminals.

The default remains the existing layout: Agent Command Center on the left, conversation in the middle, and command list on the right when the terminal is at least 120 columns wide. The paired side conversation keeps its existing split until a custom tree includes `side-session`.

## Commands

- `/layout` prints the active expression and the layout commands.
- `/layout edit` opens the visual layout editor.
- `/layout add empty` adds an empty panel.
- `/layout add terminal` adds an interactive shell panel.
- `/layout add session <thread-id>` adds an interactive session panel.
- `/layout set <expression>` validates, saves, and applies a layout immediately.
- `/layout reset` returns to the default layout.

Use `/layout add` before `/layout edit` to create a dynamic panel, then place and resize it in the editor. Select an optional panel and press `Delete` to remove it. The main conversation cannot be removed.

The saved expression is a versioned `v1:` string in `tui.sidebar.layout` under `[tui.sidebar]` in the user configuration. `/layout set` accepts expressions with or without the `v1:` prefix. Changes persist across launches. `/sidebar agent-command-center|acc on|off` and `/sidebar command-list|cl on|off` continue to control those built-in panels. If a built-in rail is disabled, it is projected out and its area is reallocated. Dynamic panels remain available. A side-session leaf is active only while a paired side conversation is open.

## Panel types and expression syntax

Use `columns(...)` for a horizontal split and `rows(...)` for a vertical split. Nest either function to create a rectangular tree. Panel names are:

- `main`
- `agent-command-center` (`acc`)
- `command-list` (`cl`)
- `side-session` (`side`)
- `session-<thread-id>` for an interactive session
- `empty-<id>` for an empty panel
- `terminal-<id>` for a shell terminal

`/layout add` assigns a numeric ID to empty and terminal panels. A session panel uses its thread ID. These IDs are stored in the layout expression. Add `:weight` after a child to set its relative size; weights are positive integers from 1 through 1000 and default to 1.

A layout must include `main` exactly once and cannot repeat a panel ID. Layouts support up to 32 panels, 8 split levels, and 4096 expression bytes.

For example, put the Agent Command Center and command list on the left and right, with the main conversation above the side session in the center:

```text
/layout set columns(agent-command-center:1,rows(main:2,side-session:1):3,command-list:1)
```

Give the main conversation three times the width of each built-in rail:

```text
/layout set columns(agent-command-center:1,main:3,command-list:1)
```

Use a top command list and place the Agent Command Center above the side session on the right:

```text
/layout set columns(rows(main:3,command-list:1):3,rows(agent-command-center:1,side-session:1):1)
```

The solver honors panel minimum sizes when the terminal has room and keeps the configured tree when it does not, so the layout can expand again after a resize.

## Panel-add split placement

`/layout add <kind>` splits only the focused session panel rectangle. The existing session stays in the left child, and the requested new panel occupies the right child. Other layout branches and panel IDs remain unchanged.

ACC `Ctrl+Enter` splits only the Main conversation panel rectangle. The Main session stays on the left, and the selected task opens as a session panel on the right. If that task already has a session panel, focus the existing panel instead of adding a duplicate.

## Rendering, focus, and interaction

One resolved tree supplies panel rectangles to the renderers, mouse hit testing, and keyboard focus. Separators use Unicode box drawing and join where horizontal and vertical splits cross. Panels keep their own state while the focused panel receives input.

A session panel is an interactive conversation tied to its thread. Click it to focus the session; typing and composer actions then target that thread. Other sessions continue running and receive transcript updates while unfocused. Each session restores its own draft and scroll position when focused.

A terminal panel starts the platform's interactive shell in the current working directory. It uses a PTY, accepts regular keyboard input and paste, and resizes with its panel. Click another panel to move focus; press `Ctrl+Shift+Tab` in the terminal to return focus to the main conversation. Removing a terminal panel stops its shell process.

An empty panel is a blank placeholder that can be used while arranging a workspace. Its content can be replaced by adding another panel and editing the layout.

Run `/layout edit` to open the full-screen visual editor. Drag a pane toward the left, right, top, or bottom edge of another pane to split that region; drop near the center to swap two panes. Drag a divider to change relative sizes. Drag an optional built-in pane from the palette into the preview to add it, or drag a pane into the palette to remove it. Dynamic panels created with `/layout add` appear in the preview and can be moved or deleted there.

Click **Save** or press `Enter` to save the preview; **Cancel** or `Esc` discards the edits. **Reset to default** or `R` clears the custom layout. `Tab` and `Shift+Tab` select panels, the arrow keys move the selected panel toward the nearest panel in that direction, and `Delete` removes the selected optional panel.

On the normal screen, drag anywhere along a panel's title row, including its `⠿` grip, to move it. Dropping near another panel's center swaps the panels; dropping near an edge splits that panel on the corresponding side. The preview follows the pointer and the layout is saved when the mouse is released. Restricting the hit area to the title row keeps terminal typing and transcript selection available elsewhere in the panel. The Agent Command Center leaves one blank cell between its grip and title.

The first live move converts the synthesized default layout into the saved split tree using the visible panel rectangles and their current proportions. Existing panel IDs and focus stay attached to their content. `/layout edit` remains the full editor for adding or removing built-in and dynamic panels, keyboard moves, and Save/Cancel/Reset.

The layout is a rectangular split tree. It does not support one panel spanning separated regions or floating panels.

## Panel abstraction design and implementation

`PanelId` identifies a built-in panel or a dynamic instance. Dynamic identities encode either a thread ID, an empty-panel number, or a terminal number. `PanelContent` selects the active conversation, paired side conversation, Agent Command Center, command list, interactive session, empty placeholder, or terminal runtime. A resolved layout contains a list of `(PanelId, Rect)` placements and separators; geometry is not stored in fixed fields for each panel.

Rendering, hit testing, resizing, and focus resolve through panel IDs and then delegate to the matching content handler. The existing main and paired side conversation paths retain their original ownership and task relationships. A session viewer reads a thread snapshot and does not create or change parent-child metadata. Each PTY terminal owns a process handle, screen parser, input route, and panel-sized viewport; the process is dropped when its panel is removed or the app exits.

The `v1:` expression format, default layout, sidebar toggles, side-session pairing, editor workflow, and existing built-in panel behaviors remain compatible. Mikodex TUI regression tests cover dynamic ID round trips and layout creation alongside the existing panel tests.

Session panels are conversations, not read-only snapshots. Keyboard focus routes input to one session at a time; unfocused sessions keep running and updating. See [interactive session panels](interactive-session-panels.md) for ACC opening, state ownership, lifecycle, and regression requirements. Floating panels and panels spanning separated regions remain outside the current rectangular split-tree model.
