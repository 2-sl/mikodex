//! Status tabs, task rows, the rename editor and details share a wide/narrow layout.

use super::super::super::panel_separators;
use super::*;
use crate::bottom_pane::render_filled_tab_bar;
use crate::footer_hint::Hint;
use crate::footer_hint::shortcut;
use crate::line_truncation::truncate_line_with_ellipsis_if_overflow;
use crate::motion::LOADING_FRAME_INTERVAL;
use crate::motion::loading_glyph_with_delay;
use crate::style::accent_style;
use crate::style::secondary_text_style;
use crossterm::cursor::SetCursorStyle;
use ratatui::style::Color;
use ratatui::style::Modifier;
use ratatui::style::Style;
use ratatui::widgets::WidgetRef;
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn row(area: Rect, offset: u16, height: u16) -> Rect {
    let offset = offset.min(area.height);
    Rect::new(
        area.x,
        area.y + offset,
        area.width,
        height.min(area.height - offset),
    )
}

pub(super) fn line(text: impl Into<Line<'static>>, area: Rect, buf: &mut Buffer) {
    if !area.is_empty() {
        truncate_line_with_ellipsis_if_overflow(text.into(), usize::from(area.width))
            .render(row(area, /*offset*/ 0, /*height*/ 1), buf);
    }
}

const MIN_DOCKED_LIST_HEIGHT: u16 = 12;
const MIN_DOCKED_DETAILS_HEIGHT: u16 = 8;

fn visible_suffix(input: &str, available: usize) -> &str {
    let mut start = input.len();
    let mut visible_width = 0;
    for (offset, grapheme) in input.grapheme_indices(/*is_extended*/ true).rev() {
        let width = grapheme.width();
        if visible_width + width > available {
            break;
        }
        visible_width += width;
        start = offset;
    }
    &input[start..]
}

struct CenterLayout {
    header: Rect,
    body: Rect,
    list: Rect,
    gap: Rect,
    details: Rect,
    search: Rect,
    footer: Rect,
}

impl AgentsOverviewView {
    pub(super) fn layout_center_help(&self, area: Rect, top: usize) -> Paragraph<'static> {
        let lines = self.center_help_lines(area.width);
        let mut state = self.state();
        state.scroll_area = area;
        state.scroll_limit = lines.len().saturating_sub(usize::from(area.height));
        let top = top.min(state.scroll_limit);
        state.help_top = Some(top);
        Paragraph::new(lines).scroll((top as u16, 0))
    }

    fn docked_details_height(&self, area_height: u16) -> u16 {
        let default_height =
            (u32::from(area_height) * 2 / 5).clamp(12, 26) as u16;
        let preferred_height = self
            .state()
            .docked_details_height
            .unwrap_or(default_height);
        Self::clamp_docked_details_height(preferred_height, area_height)
    }

    pub(in crate::app) fn clamp_docked_details_height(
        requested: u16,
        area_height: u16,
    ) -> u16 {
        let maximum = area_height
            .saturating_sub(MIN_DOCKED_LIST_HEIGHT + 1)
            .max(MIN_DOCKED_DETAILS_HEIGHT);
        requested.clamp(MIN_DOCKED_DETAILS_HEIGHT, maximum)
    }

    pub(in crate::app) fn docked_details_divider(
        &self,
        area: Rect,
    ) -> Option<(Rect, u16)> {
        if area.height < 34 || area.width < 20 {
            return None;
        }
        let details_height = self.docked_details_height(area.height);
        let list_height = area.height.saturating_sub(details_height + 1);
        Some((
            Rect::new(area.x, area.y + list_height, area.width, 1),
            details_height,
        ))
    }

    pub(in crate::app) fn set_docked_details_height(&self, height: u16) {
        self.state().docked_details_height = Some(height);
    }

    pub(in crate::app) fn set_docked_details_resizing(&self, resizing: bool) {
        self.state().docked_details_resizing = resizing;
    }

    pub(in crate::app) fn docked_separator_rows(&self, area: Rect) -> Vec<u16> {
        let mut rows = Vec::with_capacity(2);
        let header = self.center_layout(area).header;
        if header.height >= 3 {
            rows.push(header.y.saturating_add(2));
        }
        if let Some((divider, _)) = self.docked_details_divider(area) {
            rows.push(divider.y);
        }
        rows
    }

    fn extend_docked_header_rule(&self, area: Rect, buf: &mut Buffer) {
        let header = self.center_layout(area).header;
        if header.height < 3 {
            return;
        }
        let x = area.x.saturating_add(2);
        panel_separators::draw_horizontal(
            buf,
            Rect::new(
                x,
                header.y.saturating_add(2),
                area.right().saturating_sub(x),
                1,
            ),
            Style::default().dim(),
        );

    }

        pub(super) fn dock_loading_glyph(&self, started_at: Instant) -> &'static str {
        self.dock_motion.as_ref().map_or("", |(motion, frames)| {
            loading_glyph_with_delay(started_at, LOADING_FRAME_INTERVAL, *motion, frames)
        })
    }

    fn center_layout(&self, area: Rect) -> CenterLayout {
        let state = self.state();
        let footer_height = u16::from(area.height >= 2);
        let header_height = if area.height >= 6 { 3 } else { 0 };
        let footer = row(area, area.height - footer_height, footer_height);
        let header = row(area, /*offset*/ 0, header_height);
        let body = row(area, header_height, footer.y - header.bottom())
            .inner(Margin::new(/*horizontal*/ 2, /*vertical*/ 0));
        let stacked_details = area.width < 90 && area.height >= 26;
        let [list, gap, details] = if self.rendering_docked_list.get() {
            [body, Rect::default(), Rect::default()]
        } else if stacked_details {
            let default_height = (u32::from(body.height) * 2 / 5).clamp(12, 26) as u16;
            let details_height = Self::clamp_docked_details_height(
                state.docked_details_height.unwrap_or(default_height),
                body.height,
            );
            let list_height = body.height.saturating_sub(details_height + 1);
            Layout::vertical([
                Constraint::Length(list_height),
                Constraint::Length(1),
                Constraint::Fill(1),
            ])
            .areas(body)
        } else if body.width >= 90 {
            Layout::horizontal([
                Constraint::Min(46),
                Constraint::Length(3),
                Constraint::Length(38),
            ])
            .areas(body)
        } else {
            [body, Rect::default(), Rect::default()]
        };
        let search = row(list, /*offset*/ 0, u16::from(state.editing_metadata()));
        let list = row(
            list,
            search.height,
            list.height.saturating_sub(search.height),
        );
        CenterLayout {
            header,
            body,
            list,
            gap,
            details,
            search,
            footer,
        }
    }

    pub(in crate::app) fn render_docked(&self, area: Rect, buf: &mut Buffer) {
        if area.height < 34 || area.width < 20 {
            self.render(area, buf);
            self.extend_docked_header_rule(area, buf);
            return;
        }
        let details_height = self.docked_details_height(area.height);
        let list_height = area.height.saturating_sub(details_height + 1);
        let resizing = self.state().docked_details_resizing;
        let [list, divider, details] = Layout::vertical([
            Constraint::Length(list_height),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(area);
        let was_rendering_docked_list = self.rendering_docked_list.replace(true);
        self.render(list, buf);
        self.rendering_docked_list.set(was_rendering_docked_list);
        self.extend_docked_header_rule(list, buf);
        let divider_style = if resizing {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else if self.docked_focus {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().dim()
        };
        panel_separators::draw_horizontal(buf, divider, divider_style);
        Clear.render(details, buf);
        self.render_details(
            row(details, /*offset*/ 1, details.height.saturating_sub(1)),
            buf,
        );
    }
}

impl Renderable for AgentsOverviewView {
    fn desired_height(&self, _width: u16) -> u16 {
        26
    }

    fn cursor_style(&self, _area: Rect) -> SetCursorStyle {
        let state = self.state();
        if state.rename_target.is_some() && state.input.uses_vim_insert_cursor() {
            SetCursorStyle::SteadyBar
        } else {
            SetCursorStyle::DefaultUserShape
        }
    }

    fn cursor_pos(&self, area: Rect) -> Option<(u16, u16)> {
        let layout = self.center_layout(area);
        let state = self.state();
        if state.editing_metadata() && !layout.search.is_empty() {
            if state.rename_target.is_some() {
                let mut area = layout.search;
                let prefix_width = 9.min(area.width);
                area.x += prefix_width;
                area.width -= prefix_width;
                return state.input.cursor_pos(area);
            }
            let input = &state.search;
            let prefix = "Search › ";
            let available = usize::from(layout.search.width).saturating_sub(prefix.width() + 1);
            return Some((
                layout.search.x
                    + (prefix.width() + visible_suffix(input, available).width())
                        .min(usize::from(layout.search.width.saturating_sub(/*rhs*/ 1)))
                        as u16,
                layout.search.y,
            ));
        }
        None
    }

    fn render(&self, area: Rect, buf: &mut Buffer) {
        Clear.render(area, buf);
        let layout = self.center_layout(area);
        let inset =
            |area: Rect| area.inner(Margin::new(/*horizontal*/ 2, /*vertical*/ 0));
        let help_top = {
            let mut state = self.state();
            state.list_area = layout.list;
            state.help_area = layout.body;
            state.help_top.filter(|_| self.starting_task.is_none())
        };
        let help = help_top.is_some();
        if let Some(top) = help_top {
            self.layout_center_help(layout.body, top)
                .render(layout.body, buf);
        }
        let mut state = self.state();
        state.row_hits.clear();
        state.rendered_threads.clear();
state.details_scroll_area = if help || layout.details.is_empty() {
            Rect::default()
        } else {
            layout.details
        };
        let header_active = self.hint_focus.is_active() && !help;
        let stacked_details = layout.gap.height == 1 && layout.gap.width > 1;
        state.details_divider_area = stacked_details.then_some(layout.gap);
        state.docked_area_height = layout.list.height + layout.gap.height + layout.details.height;
        if stacked_details {
            state.docked_details_height = Some(layout.details.height);
        } else {
            state.docked_details_resizing = false;
        }
        let resizing_details = state.docked_details_resizing;
        let filter_keys = if !header_active || state.editing_metadata() {
            String::new()
        } else {
            self.center_filter_hint()
        };
        const DIRECTORY: &str = "Directory";
        let grouping = match state.grouping {
            AgentsOverviewGrouping::Project => "Project",
            AgentsOverviewGrouping::Directory => DIRECTORY,
            AgentsOverviewGrouping::Status => "Status",
            AgentsOverviewGrouping::Model => "Model",
        };
        let hint = self
            .agents_keymap
            .primary_hint("toggle_grouping", &self.agents_keymap.toggle_grouping);
        let key = hint
            .map(|hint| format!("  {}", hint.display_label()))
            .unwrap_or_default();
        let inset_header = inset(layout.header);
        let header_title_area = Rect::new(
            inset_header.x.saturating_add(1),
            inset_header.y,
            inset_header.width.saturating_sub(1),
            inset_header.height,
        );
        let width = usize::from(header_title_area.width);
        // Reserve the longest group and the configured hint even when parked. Cycling
        // groups or moving focus should keep the title in place.
        let label = |key_width| {
            [
                ("Agent command center", "  Group: "),
                ("Command Center", "  by "),
                ("Command Center", "  "),
                ("Group:", " "),
            ]
            .into_iter()
            .find(|(title, prefix)| {
                title.width() + prefix.width() + DIRECTORY.width() + key_width <= width
            })
        };
        let (title, mut group_label) = match label(key.width()).or_else(|| label(0)) {
            Some((title, prefix)) => (title, format!("{prefix}{grouping}")),
            None => (grouping, String::new()),
        };
        if header_active
            && !state.task_actions_blocked()
            && hint.is_some_and(|hint| self.editing_allows_hint(&state, hint))
            && title.width() + group_label.width() + key.width() <= width
        {
            group_label.push_str(&key);
        }
        line(
            vec![
                if self.docked_focus {
                    title.to_owned().cyan().bold()
                } else {
                    title.to_owned().bold()
                },
                group_label.dim(),
            ],
            header_title_area,
            buf,
        );
        let labels = TASK_FILTERS
            .iter()
            .map(|(label, group)| {
                let count = self
                    .rows
                    .iter()
                    .filter(|row| state.includes_row(row))
                    .filter(|row| group.is_none_or(|group| group == row.group))
                    .count();
                format!("{label} {count}")
            })
            .collect::<Vec<_>>();
        let mut tabs = inset(row(layout.header, /*offset*/ 1, /*height*/ 1));
        if tabs.width >= 80 && !filter_keys.is_empty() {
            let filter_hint = shortcut(&filter_keys, "filter");
            let hint_width = filter_hint.width() as u16;
            filter_hint.render(
                Rect::new(tabs.right() - hint_width, tabs.y, hint_width, tabs.height),
                buf,
            );
            tabs.width = tabs.width.saturating_sub(hint_width + 2);
        }
        state.filter_hits = render_filled_tab_bar(
            &labels.iter().map(String::as_str).collect::<Vec<_>>(),
            state.status_filter,
            tabs,
            buf,
        );
        panel_separators::draw_horizontal(
            buf,
            inset(row(layout.header, /*offset*/ 2, /*height*/ 1)),
            Style::default().dim(),
        );
        if state.editing_metadata() {
            buf.set_style(layout.search, crate::bottom_pane::active_tab_style());
            if state.rename_target.is_some() {
                line("Rename › ".cyan().bold(), layout.search, buf);
                let mut area = layout.search;
                let prefix_width = 9.min(area.width);
                area.x += prefix_width;
                area.width -= prefix_width;
                WidgetRef::render_ref(&&state.input, area, buf);
            } else {
                let label = "Search › ";
                let available = usize::from(layout.search.width).saturating_sub(label.width() + 1);
                line(
                    vec![
                        label.cyan().bold(),
                        visible_suffix(&state.search, available).to_owned().into(),
                    ],
                    layout.search,
                    buf,
                );
            }
        }
        let history = state.history.as_ref();
        let notice = state
            .connection_notice
            .map(str::to_owned)
            .or_else(|| {
                state
                    .creating_worktree
                    .then(|| "Creating worktree…".to_owned())
            })
            .or_else(|| {
                state.removal.map(|action| match action {
                    AgentsOverviewAction::Archive => {
                        "Archiving task…  You can still browse.".to_owned()
                    }
                    AgentsOverviewAction::Delete => {
                        "Deleting task…  You can still browse.".to_owned()
                    }
                })
            })
            .or_else(|| {
                let failed = state.refresh_failed || history.is_some_and(|s| s.failed);
                (failed && !state.loading).then(|| "Error loading tasks".to_owned())
            })
            .or_else(|| state.server_version_notice.clone());
        let footer = inset(layout.footer);
        let can_show_progress = !help && state.connection_notice.is_none() && !footer.is_empty();
        let opening = state.opening_task;
        let discovery = if can_show_progress
            && self.dock_motion.is_some()
            && history.is_none()
            && notice.is_none()
        {
            let full_label = "Loading additional tasks…";
            // Reserve a column each for the spinner and its trailing space.
            let label = if full_label.width() + 2 <= usize::from(footer.width) {
                full_label
            } else {
                "Loading tasks…"
            };
            state
                .initial_discovery_started_at
                .map(|started_at| (label, started_at))
        } else {
            None
        };
        // New tasks start idle. When the filter excludes them, keep the current
        // selection and let the footer show progress until the live view takes over.
        let starting_row = self
            .starting_task
            .as_ref()
            .filter(|_| state.includes_status(AgentsOverviewGroup::Ready));
        drop(state);
        let status_visible = !help
            && self.render_center_rows(
                layout.list,
                buf,
                starting_row,
                /*progress_in_footer*/ discovery.is_some(),
            );
        let progress = self
            .starting_task
            .as_ref()
            .map(|task| ("Starting task…", task.started_at))
            .or_else(|| opening.map(|task| ("Opening task…", task.started_at)))
            .filter(|_| can_show_progress && !status_visible)
            .or(discovery);
        if let Some((label, started_at)) = progress {
            let glyph = self.dock_loading_glyph(started_at);
            let glyph = if glyph.is_empty() { " " } else { glyph };
            line(
                vec![
                    Span::styled(glyph, accent_style()),
                    " ".into(),
                    Span::styled(label, secondary_text_style()),
                ],
                footer,
                buf,
            );
        } else if let Some(notice) = notice.filter(|_| !help) {
            line(notice.dim(), footer, buf);
        } else {
            let hints = self
                .center_footer_hints()
                .into_iter()
                .map(|(key, label)| Hint::key(key, label));
            let row = self.hint_focus.render_row(hints, footer.width);
            line(row.line, footer, buf);
        }
        if help {
            return;
        }
        if layout.gap.height == 1 && layout.gap.width > 1 {
            let divider_style = if resizing_details {
                ratatui::style::Style::default()
                    .fg(ratatui::style::Color::Cyan)
                    .add_modifier(ratatui::style::Modifier::BOLD)
            } else {
                ratatui::style::Style::default().dim()
            };
            panel_separators::draw_horizontal(buf, layout.gap, divider_style);
        } else if layout.gap.width > 1 {
            panel_separators::draw_vertical(
                buf,
                Rect::new(layout.gap.x + 1, layout.gap.y, 1, layout.gap.height),
                Style::default().dim(),
                &[],
            );
        }
        if !layout.details.is_empty() && starting_row.is_none() {
            self.render_details(layout.details, buf);
        }
    }
}
