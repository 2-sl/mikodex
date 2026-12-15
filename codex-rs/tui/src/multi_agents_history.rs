//! Keep the source of unnamed collab rows until background thread discovery can label them.

use super::*;
use crate::history_cell::HistoryCell;

#[derive(Debug)]
pub(crate) struct CollabHistoryCell {
    rendered: LabeledToolCell<WebHyperlinkHistoryCell>,

    unresolved: Option<Box<Unresolved>>,

    timestamp: Option<chrono::DateTime<chrono::Local>>,
}

#[derive(Debug)]
struct Unresolved {
    item: ThreadItemPayload,
    spawn_request: Option<SpawnRequestSummary>,
    missing: Vec<ThreadId>,
}

pub(crate) fn tool_call_history_cell(
    item: &ThreadItemPayload,
    cached_spawn_request: Option<&SpawnRequestSummary>,
    metadata: impl Fn(ThreadId) -> AgentMetadata,
) -> Option<CollabHistoryCell> {
    let ThreadItemPayload::CollabAgentToolCall { agents_states, .. } = item else {
        return None;
    };
    let mut missing = Vec::new();
    let rendered = render_tool_call(item, cached_spawn_request, |id| {
        let agent = metadata(id);
        if agent.nickname().is_none()
            && agents_states
                .get(&id.to_string())
                .is_none_or(|s| s.status != CollabAgentStatus::NotFound)
        {
            missing.push(id);
        }
        agent
    })?;
    let unresolved = (!missing.is_empty()).then(|| {
        Box::new(Unresolved {
            item: item.clone(),
            spawn_request: cached_spawn_request.cloned(),
            missing,
        })
    });
    Some(CollabHistoryCell {
        rendered,

        unresolved,

        timestamp: None,
    })
}

impl CollabHistoryCell {
    pub(crate) fn with_timestamp(
        mut self,
        timestamp: Option<chrono::DateTime<chrono::Local>>,
    ) -> Self {
        self.timestamp = timestamp.clone();

        self.rendered = self.rendered.with_timestamp(timestamp);
        self
    }

    pub(crate) fn with_current_timestamp(self) -> Self {
        self.with_timestamp(Some(chrono::Local::now()))
    }
    pub(crate) fn needs_names(&self) -> bool {
        self.unresolved.is_some()
    }

    pub(crate) fn refreshed(&self, metadata: impl Fn(ThreadId) -> AgentMetadata) -> Option<Self> {
        let source = self.unresolved.as_ref()?;
        if !source
            .missing
            .iter()
            .any(|id| metadata(*id).nickname().is_some())
        {
            return None;
        }
        tool_call_history_cell(&source.item, source.spawn_request.as_ref(), metadata)
            .map(|cell| cell.with_timestamp(self.timestamp.clone()))
    }
}

impl HistoryCell for CollabHistoryCell {
    fn tool_call_labels(&self) -> Vec<String> {
        self.rendered.tool_call_labels()
    }

    fn display_lines(&self, width: u16) -> Vec<Line<'static>> {
        self.rendered.display_lines(width)
    }

    fn display_hyperlink_lines(&self, width: u16) -> Vec<HyperlinkLine> {
        self.rendered.display_hyperlink_lines(width)
    }

    fn transcript_hyperlink_lines(&self, width: u16) -> Vec<HyperlinkLine> {
        self.rendered.transcript_hyperlink_lines(width)
    }

    fn raw_lines(&self) -> Vec<Line<'static>> {
        self.rendered.raw_lines()
    }
}
