# Custom panel layout

Mikodex can arrange the main conversation, Agent Command Center, command list, and an open side session in a recursive tree of rectangular splits. Each split divides its available rectangle into columns (side by side) or rows (top to bottom). A panel occupies one rectangle; the tree supports mixed and nested directions, including layouts that look like grids.

The default remains the existing layout: Agent Command Center on the left, conversation in the middle, command list on the right when the terminal is at least 120 columns wide. Side sessions keep their existing split until a custom tree includes `side-session`.

## Commands

- `/layout` prints the active expression and available panel names.
- `/layout edit` opens the visual layout editor.
- `/layout set <expression>` validates, saves, and applies a layout immediately.
- `/layout reset` returns to the default layout.

When no custom expression is set, the existing dock width settings remain in effect. The saved expression is stored as a versioned `v1:` string in `tui.sidebar.layout` under `[tui.sidebar]` in the user configuration. `/layout set` accepts the expression with or without the `v1:` prefix; `/layout` displays the expression without that storage prefix. Changes made by `/layout` persist across launches. `/sidebar agent-command-center|acc on|off` and `/sidebar command-list|cl on|off` continue to control whether those panels are available; a disabled or unavailable optional panel is removed from the active tree and its space is reallocated. A side-session leaf is active only while a paired side conversation is open. `main` must occur exactly once; no other panel may be repeated.

## Expression syntax

Use `columns(...)` for a horizontal split and `rows(...)` for a vertical split. Nest either function to create any rectangular tree. Panel names are `main`, `agent-command-center` (`acc`), `command-list` (`cl`), and `side-session` (`side`). Add `:weight` after any child to set its relative size. Weights are positive integers from 1 through 1000; omitted weights are 1.

For example, put the Agent Command Center and command list on the left and right, with the main conversation above a side session in the center:

```text
/layout set columns(agent-command-center:1,rows(main:2,side-session:1):3,command-list:1)
```

Put all panels in a row, giving the main conversation three times the width of each rail:

```text
/layout set columns(agent-command-center:1,main:3,command-list:1)
```

Use a top command list, a main conversation on the left, and an Agent Command Center above the side session on the right:

```text
/layout set columns(rows(main:3,command-list:1):3,rows(agent-command-center:1,side-session:1):1)
```

A four-region grid can also be expressed as:

```text
/layout set rows(columns(agent-command-center:1,main:3):2,columns(side-session:1,command-list:3):1)
```

Weights are relative within each split. For example, `rows(main:2,side-session:1)` gives the main conversation roughly twice the height of the side session. The solver honors panel minimum sizes when the terminal has enough room, and keeps the configured tree when it does not so it can expand again after a resize.

## Rendering and interaction

One resolved tree supplies panel rectangles to the dock renderer and, for side sessions, the retained transcript renderer. Separators use Unicode box drawing and join where horizontal and vertical splits cross. Panels keep their own existing content and input handling; clicking a visible panel gives it focus. The existing drag and keyboard resize controls continue to apply to the default dock and side-session splits.

Run `/layout edit` to open the full-screen visual editor. Its preview shows the saved tree. Drag a pane toward the left, right, top, or bottom edge of another pane to split that region; drop near the center to swap two existing panes. The target pane border turns green and its title shows the resulting placement. Drag a divider to change relative sizes. Drag an optional pane from the palette into the preview to add it, or drag a pane into the palette to remove it. The main conversation cannot be removed.

Click **Save** or press `Enter` to save the preview to `tui.sidebar.layout`; **Cancel** or `Esc` discards the edits. **Reset to default** or `R` clears the custom layout. `Tab` and `Shift+Tab` select panes, and the arrow keys move the selected pane to the nearest pane in that direction. `Delete` removes the selected optional pane. These keyboard controls are available when terminal mouse input is unavailable.

The layout is a rectangular split tree. It does not support one panel spanning separated regions or floating panels.
