# Interactive conversation panels

## Goal

Every conversation placed in the panel tree is a normal, resumable Codex session. The main conversation and sessions opened from Agent Command Center (ACC) use the same interactive behavior. A session panel is not a history preview and has no permanent read-only mode.

Keyboard focus is exclusive: the focused conversation receives typing, paste, shortcuts, and composer actions. Focus controls input routing; it does not control whether a thread is running or receiving updates. Unfocused conversations continue on the app server and keep their formatted transcript, saved draft, and a dim inactive composer visible while events arrive. They do not show an active input cursor or receive keyboard input. Focusing one makes it the current input target and restores its composer state.

## User behavior

- ACC `Enter` keeps its existing behavior and switches the main conversation to the selected task.
- ACC `Ctrl+Enter` opens the selected task in a new session panel, preserving the main panel's current thread. The new session panel gets focus. The shortcut is shown in the ACC help and is handled only when search/rename editing is inactive.
- If the selected thread already has a panel, the action focuses that panel instead of creating a duplicate.
- Clicking a conversation panel focuses it. Typing then goes to that session. Other sessions continue running; their formatted transcript and saved draft stay visible above a dim inactive composer, without an active cursor.
- `/layout add session <thread-id>` creates the same interactive session panel. It does not create a separate preview-only content type.
- Removing a session panel removes that view from the workspace, not the underlying thread.
- A closed, archived, or unavailable thread may show its actual lifecycle/unavailable state, but a normal loaded session is always resumable and interactive when focused.

## Panel and session state

`main` identifies the original/main conversation slot. `session-<thread-id>` identifies an additional conversation slot tied to that thread. Each slot owns its thread identity and view state: transcript viewport/scroll, draft input, unread/activity state, and any pending interaction associated with that thread. A single panel has keyboard focus at a time; switching focus restores that panel's draft and scroll position before accepting input.

The app-server remains the source of truth for thread execution. Thread notifications are routed by thread ID. A background thread can finish, stream output, or request approval while another panel has focus; those events must update the correct session state without replacing the focused session. Requests requiring a user decision are retained for their owning thread and become actionable when that panel is focused.

The current TUI has one `ChatWidget` input/render controller. The implementation may keep one focused live controller and park the other panels' transcript/composer state, provided every inactive panel continues to render its formatted transcript and dim composer with the saved draft, each panel can be focused and resumed without losing its draft or transcript position, all threads continue receiving updates, and input is always routed to the focused thread. An inactive panel has no active cursor and cannot consume keyboard input. Parking is an implementation state, not a user-visible transcript-only mode. This keeps input ownership unambiguous while allowing multiple sessions in one layout.

## ACC open-in-panel flow

1. Resolve the selected ACC row to its thread ID and backend.
2. If a panel already represents that thread, focus it.
3. Otherwise, replace the `main` leaf with a local left/right split: keep `main` on the left and add `session-<thread-id>` on the right, using normal layout validation and size limits. Do not split the workspace root when the main panel is nested.
4. Preserve the thread currently associated with `main`; select/attach the target thread without changing that main association.
5. Focus the new session panel and route its composer, key events, mouse selection, scrolling, and thread actions to the target.
6. Keep updates from both the focused and parked threads flowing into their respective panel state. On focus return, restore that session's draft and viewport.

Existing session switching from ACC remains available through `Enter`; opening a panel is an additive action. If the task belongs to another backend, use the existing backend resume path before focusing the resulting panel. A failed attach leaves the existing main session and layout usable and reports the error in ACC.

## Layout persistence and lifecycle

The existing versioned `tui.sidebar.layout` expression stores the session panel thread ID. On restart, a saved session panel is restored by reading/resuming that thread from its owning backend. If the thread is no longer available, show an unavailable panel with a way to remove it; do not silently substitute a different thread. Closing a panel does not stop or archive the thread. Reopening the same thread focuses an existing panel or adds one if none exists.

The default layout, built-in panel toggles, layout editor, drag-resizing, terminal panels, empty panels, side-session pairing, and existing thread parent/child metadata remain compatible. A panel's visual position is independent of whether it is the main slot or an additional session slot.

## Tests

Mikodex TUI regression coverage must verify:

1. ACC `Ctrl+Enter` emits the open-in-panel action for the selected thread; search and rename inputs are not consumed by it.
2. Opening a target replaces the main leaf with a local left/right split, keeps main on the left, adds and focuses the selected session on the right, and leaves the main thread association unchanged.
3. Opening an already visible thread focuses its existing leaf without duplicating it.
4. Typing/submitting while a session leaf is focused targets that thread, then focus can return to the main thread.
5. Draft input and scroll positions survive focus switches.
6. Notifications for a non-focused session update its transcript/status without replacing or stealing the active composer.
7. `/layout add session <id>` uses the interactive session path and layout persistence restores the same session identity.
8. Removing the panel leaves the thread alive and does not remove its thread metadata.
9. A resident unfocused session keeps its formatted transcript and saved draft visible in a dim composer, with no active cursor.
10. An unavailable session shows a muted composer placeholder without implying that it currently accepts input.

Run Mikodex-specific TUI tests after each implementation change. Do not run the entire upstream test suite as part of this regression gate.
