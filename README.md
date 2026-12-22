# Mikodex

Mikodex is an unofficial, independently maintained project derived from the
OpenAI Codex CLI. It is not affiliated with, endorsed by, or sponsored by OpenAI.
Its command is `mikodex`, and its configuration, login tokens, session history,
and background-server state use a separate home directory so they do not share
state with an installed Codex.

## Features

- **Mikodex user-facing name.** The CLI is presented as Mikodex and runs with
  the `mikodex` command. OpenAI-facing APIs, protocols, authentication, and
  service identifiers retain Codex naming where compatibility requires it.
- **Agent Command Center sidebar.** In the default layout, the Agent Command Center stays pinned in a
  left sidebar while the selected agent session appears in the main chat area.
- **Hierarchical tasks.** Use `/task <instruction>` to start a persistent child task
  under the current task. Agent-created `create_thread` tasks are also shown as
  descendants, with tree connectors and creator labels in the Agent Command Center.
- **New task shortcut.** Press n or Hangul ㅜ to create a task from the selected Agent Command Center row. Hangul input starts immediately from the physical n key even while the IME is composing ㅜ.
- **Unread task marker.** The blue unread dot clears when you open and view a task. A delayed task-list refresh or read-state notification will not restore it while that conversation is focused.
- **Command reference sidebar.** In the default layout, a right sidebar lists available slash commands
  with short descriptions when the terminal is wide enough (120 columns or
  more). Mikodex commands (`/background`, `/layout`, `/render`, `/sidebar`,
  and `/task`) appear at the top in a Mikodex commands group. Original
  Codex commands, including `/model`, appear below in a Codex commands group.
- **Direct Agent Command Center selection.** Clicking a task row selects it and
  updates its details without opening the session. Clicking elsewhere in the
  Agent Command Center focuses that panel; Enter opens the selected session.
- **Side conversations beside the main chat.** In the default full-screen terminal
  layout, `/side` keeps the main thread visible on the left and opens the side
  thread on the right. Click either pane or use `Ctrl+/` to switch which
  conversation receives input. A custom panel tree can place the side session
  in any row or column.
- **Consistent panel separators.** Agent Command Center, command reference,
  and side-conversation boundaries use Unicode box drawing, with connected
  junctions where a horizontal divider meets a vertical panel edge.
- **Latest activity slot.** Agent Command Center task details always reserve a
  Latest activity heading and one content line. They show the active reasoning
  summary when available, otherwise `No activity details available.`.
- **Scrollable task panels.** Use the mouse wheel over the task list or Task
  details panel to browse content that does not fit in the current panel size.
- **Keyboard focus across panes.** In the default layout, with an empty chat draft, use
  the left and right arrows to move through the Agent Command Center, main chat, optional
  side chat, and command reference. The right reference scrolls with Up and
  Down when focused. Enter in the Agent Command Center still opens the selected
  session; arrows keep editing a nonempty draft while chat has focus.
  In any panel layout, `Ctrl+Alt+Shift+Arrow` focuses the nearest visible panel in that
  direction, even when the chat draft contains text.
- **Resizable sidebars.** Drag either default dock divider with the mouse, or use
  the keyboard controls below. Mikodex saves each width in your user config.
- **Custom panel layouts.** Arrange the main chat, Agent Command Center, command
  list, side session, additional session panels, empty panels, and interactive PTY
  shells in nested horizontal or vertical splits. Use `/layout add empty`,
  `/layout add terminal`, or `/layout add session <thread-id>` to add panels, then
  `/layout edit` to position and resize them. Layouts persist in your user config.
  On the normal screen, drag anywhere across a panel's title row (including its `⠿` handle)
  to move it: drop near another panel's center to swap, or near an edge to split that region.
  The Agent Command Center leaves one blank cell between its grip and title.
  `/layout edit` remains available for adding/removing panels and keyboard edits.
  Unfocused conversations keep their formatted transcript and saved draft visible
  above a dim inactive composer; only the focused conversation receives input.
  Press `Ctrl+Shift+Tab` in a shell panel to return focus to chat. Conversation
  panels keep an outer border, and the focused border uses the same cyan highlight
  as a focused terminal panel.
  See [docs/panel-layout.md](docs/panel-layout.md).
- **Korean keyboard input for slash commands.** Slash commands work when typed
  with a Korean 2-set keyboard layout active. For example, `/벼ㅑㅅ` and `/ㄷ턋`
  are accepted as `/quit` and `/exit`; the same conversion works for other
  built-in commands.
- **Inline activity timestamps.** Assistant messages use their recorded completion
  time, and tools use their recorded start time, so replay and message correction do
  not replace the displayed time with the time of a later redraw. Collapsed tool
  output and grouped summaries, including command-only groups, retain the last tool's
  timestamp. Narrow panels may wrap a timestamp onto the same logical footer.
- **Animated chat backgrounds.** The built-in Codex logo animation runs when no
  personal background image is configured. During chat sessions, the animation
  or selected image remains visible as a subtle watermark in unused transcript
  cells. The logo and custom images use the closest supported terminal colors
  independently of OSC default-color queries, which may be unavailable over SSH.
  Unknown color support safely falls back to the terminal default.
  Custom images retain 8-dot Braille glyphs, turn dots on by alpha rather than
  brightness, and use one alpha-weighted color average per cell without a
  luminance-based split that could overemphasize dark outlines.
- **Rolling release updates.** On Windows x64 package installs,
  `mikodex update` checks the Mikodex rolling release and its SHA-256 digest.
  It detects rebuilt files even when the package version stays the same, verifies
  the complete ZIP before installing, and replaces the package after the update
  command exits.
- **Startup update prompt.** Windows x64 package installs check the rolling
  release during startup and offer Update now, Skip, or Skip until next version.
  The check detects a rebuilt package when its version number is unchanged.

## Showcase

These recordings use isolated demo workspaces and sample conversations. The first GIF shows the animated background continuing behind several chat exchanges.

### 1. Animated background during chat

![Mikodex background animation continuing behind a conversation with sample prompts](docs/assets/showcase/default-workspace.gif)

Toggle the built-in animation with `/background on|off` (`/bga` for short), or set a custom image with `/background "<image path>"`.

For example, register a local image with:

```text
/background "C:\Users\you\Pictures\background.png"
```

Mikodex stores a copy at `$MIKODEX_HOME/background/custom.png` and animates it while you chat.

![Mikodex animating a user-provided background image](docs/assets/showcase/custom-background.gif)

### 2. Parent and child tasks

![Agent Command Center showing a task tree](docs/assets/showcase/agent-task-tree.gif)

Mikodex-specific: child tasks appear below their parent in Agent Command Center, connected with box-drawing lines. The parent and its children stay together in the Pinned and Tasks lists.

### 3. Flexible panel layout editor

![Changing the default three-column layout to stack Agent Command Center above the main conversation, then adjusting it in the visual editor](docs/assets/showcase/flexible-panel-layout.gif)

In a session, drag panel dividers to resize areas and drag a panel from anywhere on its title row to move it. `/layout edit` supports more varied arrangements with nested horizontal or vertical splits, plus panel placement and resizing. Add an empty panel, an additional session, or an interactive shell with `/layout add empty|session <thread-id>|terminal` before arranging it. Unfocused session panels retain their formatted transcript while another panel has focus.

### 4. Display preferences

![Toggling table rendering and sidebars](docs/assets/showcase/display-preferences.gif)

Toggle the Agent Command Center and command list independently with `/sidebar acc on|off`
and `/sidebar cl on|off`. When its sidebar is off, `/agents` and the left arrow open
the full-screen view; the hidden rail does not take focus.

### 5. Side session

![Main and side conversations shown at the same time](docs/assets/showcase/side-session.gif)

An open side session is an independent panel: place it in a custom layout and resize its split.

### 6. Inline timestamps

![Assistant messages and turn durations with inline timestamps](docs/assets/showcase/inline-timestamps.gif)

Assistant messages, collapsed tool-output controls, and grouped tool summaries show inline timestamps. The assistant uses its recorded completion time; tools use their recorded start time. Group summaries use the last tool's time, including command-only summaries, and corrections or replay preserve that value.

## Build and run

For quick source development on macOS, Linux, or Windows through WSL2, run:

```sh
cargo run --manifest-path codex-rs/Cargo.toml -p codex-cli --bin mikodex
```

That command builds a development executable, not a complete local package. To
build the complete package with its runtime helpers, use the canonical package
builder:

```sh
just assemble-codex-package --variant codex --cargo-profile release --package-dir codex-rs/target/mikodex-package --force
```

Run `codex-rs/target/mikodex-package/bin/mikodex.exe` on Windows or
`codex-rs/target/mikodex-package/bin/mikodex` on macOS and Linux. The package
includes the metadata and helper binaries required by daemon installation and
sandbox setup.

Native Windows x64 builds are also supported. Install the Rust
`x86_64-pc-windows-msvc` toolchain and Visual Studio 2022 Build Tools with the
**Desktop development with C++** workload and a Windows SDK. Run the same Cargo
package build from an x64 Native Tools Command Prompt or Developer PowerShell so
the MSVC environment is configured. The local `.toolchain/build-mikodex.cmd`
script runs this canonical package build. See [Rust installation](https://rust-lang.org/tools/install/),
[MSVC command-line setup](https://learn.microsoft.com/en-us/cpp/build/building-on-the-command-line?view=msvc-170),
and the repository [build instructions](docs/install.md).

To sign in, run `mikodex login` and choose the ChatGPT sign-in option. Mikodex
uses the upstream Codex authentication implementation.

## Updating Mikodex

On Windows x64, run `mikodex update` to check the latest
[Mikodex rolling release](https://github.com/2-sl/mikodex/releases/tag/mikodex-rolling).
The updater compares the published package SHA-256, so it notices when a new
ZIP replaces the rolling release asset even if its version number is unchanged.
It verifies the release checksum and the complete package before installing.
Windows keeps a running executable locked, so a helper finishes the package swap
after the update command exits, without showing a completion dialog.
Start Mikodex again after the update command exits. On that next launch, Mikodex
synchronizes the managed local app-server daemon to the updated CLI package. This
can restart a running daemon and interrupt active or queued work. The result is
recorded in %LOCALAPPDATA%\Mikodex\update.log; if synchronization fails, retry
with mikodex app-server daemon update --from-cli --yes. This updater currently
supports the canonical Windows x64 package layout.

## Interactive session panels

In the Agent Command Center, select a task and press Ctrl+Enter to open its
conversation in a new panel while keeping the current main conversation.
Enter continues to switch the main conversation to that task. If the task is
already open in a panel, Ctrl+Enter focuses that panel instead.

You can also run `/layout add session <thread-id>` to open a specific session
in a panel. Click a conversation panel to focus it; typing and composer actions
go to the focused session. When focus moves away, the session's formatted transcript
and saved draft remain visible above a dim inactive composer, without an active
cursor. The panel layout saves the session identity for later
restoration.

## Resizing the sidebars

Drag a vertical divider to resize the Agent Command Center or command reference
sidebar. For keyboard resizing, press `Ctrl+X`, then `R` (the default
`resize_panes` shortcut). Use the left and right arrow keys to adjust by one
column, or `Shift+Left` and `Shift+Right` to adjust by ten columns. Press
`Enter` to save the preview or `Esc` to cancel it. The widths are stored as
`tui.agents_overview_width_percent` and `tui.command_reference_width_percent`
in your Mikodex config. The `/side` conversation split uses
`tui.sidebar_width_percent` and defaults to equal widths.

When the full-screen transcript layout is active, `/side` keeps the main
conversation visible while the side session runs in a second pane. Click either
pane or press `Ctrl+/` (the default side-conversation toggle) to switch focus.
Drag the divider or use the keyboard resize shortcut above to change the split;
the side pane starts at half the central chat area's width. A custom `/layout`
can place the side session in any nested row or column with the other panels.
Custom layout dividers remain draggable in the normal view; releasing a divider
saves its new proportions to the layout setting.

When the chat draft is empty, the left and right arrows move keyboard focus
between visible panes. With the Agent Command Center rail on, the main chat moves left to it;
with the rail off, Left opens the full-screen command center. Moving right enters an open side
conversation, then the command reference.
From a side conversation, Left returns to the main chat. Focus the command
reference to scroll its list with Up and Down, or click a dock to focus it.
Arrow keys edit a nonempty draft normally while chat has focus.

## Rendering and sidebars

Use these commands during a session; each change is saved in your user config and takes effect immediately.

- /render table on|off enables or disables rich Markdown table rendering. /render or /render table shows the current setting.
- /render cache shows the transcript layout cache limits. Set them with /render cache entries <1-1024> or /render cache memory <1-128>.
- /sidebar agent-command-center on|off (alias: acc) controls the left Agent Command Center rail.
- /sidebar command-list on|off (alias: cl) controls the command reference panel. /sidebar shows both settings.
- /layout shows the saved arrangement. `/layout edit` opens a visual editor with a live preview, drag-and-drop pane placement, and draggable dividers. Save with `Enter`, cancel with `Esc`, or reset with `R`. `/layout set <expression>` changes it directly; `/layout reset` restores the default.

The two panels can be toggled independently. In the default layout the command list requires a wide terminal; a custom layout can place it elsewhere. See [docs/panel-layout.md](docs/panel-layout.md) for the expression syntax and examples.

The default layout cache limit is 128 entries and 32 MiB per transcript view. You can override it in your Mikodex config:

    [tui.rendering]
    layout_cache_entries = 128
    layout_cache_mib = 32

The memory limit estimates retained rendered text and image pixels. Each main, parked side-session, and document-preview view has its own cache limit, so this is not a cap on total process memory. A single visible layout larger than the limit can remain cached to avoid repeatedly rebuilding it.

## Automated checks

Pushes and pull requests do not start CI checks automatically in this fork.
Run the relevant build and tests locally. Some test workflows can still be
started manually from GitHub Actions; release and issue workflows have their
own triggers.

## Local data

By default Mikodex stores its data under `%USERPROFILE%\.mikodex` on Windows
and `~/.mikodex` on macOS and Linux. Set `MIKODEX_HOME` to use another directory.

## Animated chat background

Set a personal image with `/background "<image path>"` or its `/bga` alias.
Mikodex copies it to
`$MIKODEX_HOME/background/custom.png` (normally `%USERPROFILE%\.mikodex\background\custom.png`)
and reuses that copy on later launches. PNG, JPEG, GIF, and WebP input files are
supported. Use `/background off` to disable the animation, `/background on` to
enable it again, and `/background clear` to remove the saved image while keeping
the current enabled or disabled state. The off/on setting persists across launches.

This repository is licensed under the [Apache-2.0 License](LICENSE). See
[contributing](docs/contributing.md) and [build instructions](docs/install.md)
for repository development details.
