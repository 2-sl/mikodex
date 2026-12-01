# Slash commands

For an overview of Codex CLI slash commands, see [this documentation](https://developers.openai.com/codex/cli/slash-commands).


## Mikodex commands

- `/task <instruction>` starts a persistent child task under the current session
  and keeps the current session open. Run `/task` from a child task to create a
  nested task. `/new` still starts a root session, and `/fork` still creates a
  history fork without a task-parent relationship.
