//! Retain dynamic tool state in either renderer; the app emits only finished rows to terminal history.

use super::*;

impl ChatWidget {
    pub(super) fn on_dynamic_tool_item(&mut self, item: ThreadItemPayload) {
        self.on_dynamic_tool_item_at(item, None);
    }

    pub(super) fn on_dynamic_tool_item_at(
        &mut self,
        item: ThreadItemPayload,
        timestamp_ms: Option<i64>,
    ) {
        let started = matches!(
            &item,
            ThreadItemPayload::DynamicToolCall {
                status: codex_app_server_protocol::DynamicToolCallStatus::InProgress,
                ..
            }
        );
        if started {
            self.defer_or_handle_item_started_at(item, timestamp_ms, |this, item, timestamp_ms| {
                this.handle_dynamic_tool_item_now(item, timestamp_ms);
            });
        } else {
            self.defer_or_handle_item_completed_at(
                item,
                timestamp_ms,
                |this, item, timestamp_ms| {
                    this.handle_dynamic_tool_item_now(item, timestamp_ms);
                },
            );
        }
    }

    pub(crate) fn handle_dynamic_tool_item_now(
        &mut self,
        item: ThreadItemPayload,
        timestamp_ms: Option<i64>,
    ) {
        let ThreadItemPayload::DynamicToolCall { id, .. } = &item else {
            return;
        };
        let id = id.clone();
        if let Some(cell) = self.transcript.dynamic_calls.get(&id) {
            cell.update_from_item(item);
            if !cell.is_active() {
                self.transcript.dynamic_calls.remove(&id);
            }
        } else if let Some(cell) = history_cell::DynamicToolCallCell::from_item(item).map(|cell| {
            cell.with_timestamp(crate::clock_format::local_timestamp_from_unix_ms(
                timestamp_ms,
            ))
        }) {
            self.flush_answer_stream_with_separator();
            if cell.is_active() {
                self.transcript
                    .dynamic_calls
                    .insert(cell.call_id().to_owned(), cell.clone());
            }
            self.add_to_history(cell);
        }
        self.request_redraw();
    }

    pub(super) fn finish_pending_tools(&mut self) {
        for (_, cell) in self.transcript.dynamic_calls.drain() {
            cell.mark_interrupted();
        }
        self.finish_mcp_calls();
    }

    pub(super) fn finish_mcp_calls(&mut self) {
        let turn = self.turn_lifecycle.completing_turn_id.as_deref();
        self.transcript.mcp_calls.retain(|id, call| {
            if turn.is_some_and(|turn| turn != call.turn_id) {
                return true;
            }
            if let Some(group) = &call.group {
                group.mark_failed(id);
            }
            false
        });
    }
}
