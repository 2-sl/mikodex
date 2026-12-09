use super::App;
use super::AppRunControl;
use super::panel_layout::{self, NewPanelKind, PanelId};
use crate::app_event::TuiPreference;
use crate::app_server_session::AppServerSession;
use crate::tui;
use codex_protocol::ThreadId;
use color_eyre::eyre::Result;

impl App {
    pub(super) fn has_session_panel(&self, thread_id: ThreadId) -> bool {
        let expression = self.local_settings.tui.sidebar.layout.as_deref();
        expression.is_some_and(|expression| {
            panel_layout::panel_ids(expression)
                .is_ok_and(|panels| panels.contains(&PanelId::Session(thread_id)))
        })
    }

    pub(super) fn conversation_panel_thread_ids(&self) -> std::collections::HashSet<ThreadId> {
        let mut thread_ids = std::collections::HashSet::new();
        if let Some(thread_id) = self.agents_overview.main_panel_thread_id {
            thread_ids.insert(thread_id);
        }
        if let Some(expression) = self.local_settings.tui.sidebar.layout.as_deref()
            && let Ok(panels) = panel_layout::panel_ids(expression)
        {
            thread_ids.extend(panels.into_iter().filter_map(|panel| match panel {
                PanelId::Session(thread_id) => Some(thread_id),
                _ => None,
            }));
        }
        thread_ids
    }

    pub(super) fn conversation_panel_contains_thread(&self, thread_id: ThreadId) -> bool {
        self.conversation_panel_thread_ids().contains(&thread_id)
    }

    pub(super) fn preserve_current_session_transcript(&mut self, thread_id: ThreadId) {
        if !self.conversation_panel_contains_thread(thread_id) {
            return;
        }
        let cells = self.transcript_cells.clone();
        let detailed = self.transcript_view.is_detailed();
        let mode = self.chat_widget.history_render_mode();
        let transcript = self
            .dynamic_panels
            .panel_session_views
            .entry(thread_id)
            .or_default();
        if transcript.cells.is_empty() {
            transcript.view.set_presentation(detailed, mode);
        }
        transcript.cells = cells;
        self.dynamic_panels.panel_session_errors.remove(&thread_id);
    }

    pub(super) async fn open_thread_in_panel(
        &mut self,
        tui: &mut tui::Tui,
        app_server: &mut AppServerSession,
        thread_id: ThreadId,
    ) -> Result<AppRunControl> {
        if self.current_displayed_thread_id() == Some(thread_id) {
            if self.has_session_panel(thread_id) {
                self.focus_panel(PanelId::Session(thread_id));
            } else {
                self.agents_overview.main_panel_thread_id = Some(thread_id);
                self.focus_panel(PanelId::Main);
            }
            tui.frame_requester().schedule_frame();
            return Ok(AppRunControl::Continue);
        }

        if !self.has_session_panel(thread_id) {
            let layout = match panel_layout::append_panel(
                self.local_settings.tui.sidebar.layout.as_deref(),
                NewPanelKind::Session(thread_id),
            ) {
                Ok(layout) => layout,
                Err(error) => {
                    self.chat_widget
                        .add_error_message(format!("Could not open session panel: {error}"));
                    return Ok(AppRunControl::Continue);
                }
            };
            if let Err(error) = self
                .persist_tui_preference(TuiPreference::PanelLayout(layout))
                .await
            {
                self.chat_widget
                    .add_error_message(format!("Could not save session panel layout: {error}"));
                return Ok(AppRunControl::Continue);
            }
        }

        if self.agents_overview.main_panel_thread_id.is_none() {
            self.agents_overview.main_panel_thread_id = self.current_displayed_thread_id();
        }
        self.focus_panel(PanelId::Session(thread_id));
        let result = self
            .select_agents_overview_thread(tui, app_server, thread_id)
            .await?;
        if matches!(result, AppRunControl::Continue) {
            self.focus_panel(PanelId::Session(thread_id));
        }
        tui.frame_requester().schedule_frame();
        Ok(result)
    }

    pub(super) async fn focus_conversation_panel(
        &mut self,
        tui: &mut tui::Tui,
        app_server: &mut AppServerSession,
        panel_id: PanelId,
    ) -> Result<AppRunControl> {
        let thread_id = match panel_id {
            PanelId::Main => self.agents_overview.main_panel_thread_id,
            PanelId::Session(thread_id) if self.has_session_panel(thread_id) => Some(thread_id),
            PanelId::SideSession => super::side_pane::side_session_child(self),
            _ => None,
        };
        self.focus_panel(panel_id);
        let result = if let Some(thread_id) = thread_id
            && self.current_displayed_thread_id() != Some(thread_id)
        {
            self.select_agents_overview_thread(tui, app_server, thread_id)
                .await?
        } else {
            AppRunControl::Continue
        };
        if matches!(result, AppRunControl::Continue) {
            self.focus_panel(panel_id);
        }
        tui.frame_requester().schedule_frame();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mikodex_open_conversation_panel_ids_include_main_and_saved_session_slots() {
        let mut app = crate::app::test_support::make_test_app().await;
        let main = ThreadId::new();
        let extra = ThreadId::new();
        app.agents_overview.main_panel_thread_id = Some(main);
        app.local_settings.tui.sidebar.layout = Some(format!("columns(main,session-{extra})"));

        assert!(app.has_session_panel(extra));
        assert!(app.conversation_panel_contains_thread(main));
        assert!(app.conversation_panel_contains_thread(extra));
        assert!(!app.conversation_panel_contains_thread(ThreadId::new()));
    }
}
