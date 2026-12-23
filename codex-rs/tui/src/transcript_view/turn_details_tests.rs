#![cfg(test)]

//! Collapsed tool summaries retain just the final label in chronological order.

use super::*;
use crate::history_cell::PlainHistoryCell;
use pretty_assertions::assert_eq;

#[test]
fn tool_group_keeps_only_the_last_label_from_the_newest_cell() {
    let older = PlainHistoryCell::new(Vec::new()).with_tool_label("Ran # older".into());
    let cells: &[Arc<dyn HistoryCell>] = &[Arc::new(older)];
    for (latest, summary) in [
        ("Searching for a\nb", "3 tool calls · Searching for a …"),
        ("", "3 tool calls · "),
    ] {
        let mut details = TurnDetails::default();
        details.live.0 = vec!["Read file".into(), latest.into()];
        details.index_turn(cells, /*latest*/ true, /*snapshot*/ None);
        let Some(TurnRow::Tools(group)) = &details.rows[0].row else {
            panic!("expected a summary for the three calls");
        };
        assert_eq!(group.label(), summary);
        assert_eq!(group.last_call.as_deref(), Some(latest));
    }
}
#[test]
fn mikodex_grouped_commands_summary_keeps_the_last_timestamp() {
    let group = ToolGroup {
        call_count: 2,
        last_call: Some("Sent terminal input \u{2022} ssh foo@host \u{2022} 5:01 PM".into()),
        explored: 1,
        ran: 1,
        ..ToolGroup::default()
    };
    assert_eq!(
        group.label(),
        "Explored files \u{2022} ran 1 command \u{2022} 5:01 PM"
    );
}

#[test]
fn mikodex_grouped_tool_calls_keep_the_last_timestamp_at_the_end() {
    let group = ToolGroup {
        call_count: 2,
        last_call: Some("Sent terminal input \u{2022} ssh foo@host \u{2022} 5:01 PM".into()),
        ..ToolGroup::default()
    };
    assert_eq!(
        group.label(),
        "2 tool calls \u{2022} Sent terminal input \u{2022} ssh foo@host \u{2022} 5:01 PM"
    );
}
