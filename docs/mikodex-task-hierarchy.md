# Mikodex task hierarchy

## Goal

Let persistent Mikodex tasks form a parent-child tree in Agent Command Center. Preserve OpenAI Codex thread and subagent semantics by keeping Mikodex task lineage in a Mikodex-owned metadata field and store.

## Task creation

- /task <instruction> creates a persistent background child of the thread where the command was entered.
- The current thread ID is inferred as the parent. The command never accepts an arbitrary parent ID.
- The command leaves the user in the current thread and reports the new task ID.
- Nested tasks are allowed: invoking /task from a child creates a grandchild.
- /new continues to create a root conversation. /fork continues to represent copied history and is not a task-parent link.
- The existing create_thread dynamic tool creates a child of its calling thread.

## Mikodex metadata and persistence

- Store each Mikodex task relation independently of Codex's parentThreadId and forkedFromId.
- The stored metadata records parentThreadId and createdBy; tool responses expose these as mikodexParentThreadId and mikodexCreatedBy, with creation origin user-command or agent-tool.
- Persist records under the active Mikodex home, keyed by child thread ID; old sessions without a record remain roots.
- Include the Mikodex fields in Mikodex task create, list, and read tool responses.
- Ephemeral side conversations cannot create persistent child tasks. Failed creation must not create a visible orphan.

## Agent Command Center

- Render persistent child tasks below their parent with box-drawing tree connectors.
- Keep existing pinned/project root ordering. A descendant travels with its root.
- Show creation origin on task rows so user-created tasks can be distinguished from agent-created tasks.
- Child rows remain selectable and preserve existing task actions.
- Left/right list actions collapse/expand a selected parent with children; selection follows visible flattened tree order.
- Preserve native Codex subagent handling and its existing parent aggregation. Mikodex task rows do not duplicate child activity into the parent's activity details.
- If a parent is absent from the current result set, show the child as a root until the parent is available. Reject or ignore malformed cycles.

## Tests

Add focused Mikodex tests for command parsing and parent inference, durable lineage round-trip and old records, nested tree ordering and collapse/expand, origin labels, create/list/read metadata, missing parents, and unchanged native parent/fork behavior. Run only the Mikodex-specific tests for this feature; do not run the full upstream TUI suite.
