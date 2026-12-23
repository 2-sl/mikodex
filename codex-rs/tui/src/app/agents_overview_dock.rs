//! Split the persistent command-center rail from the active conversation.

use super::App;
use super::agents_overview::{AGENTS_OVERVIEW_VIEW_ID, DetailsDividerDrag};
use super::agents_overview_view::AgentsOverviewView;
use super::panel_layout::{self, PanelDirection, PanelId, ResolvedLayout, Separator};
use super::panel_separators::{self, VerticalJunction};
use crate::key_hint::KeyBindingListExt;
use crate::legacy_core::config::edit::ConfigEdit;
use crate::legacy_core::config::edit::ConfigEditsBuilder;
use crate::tui::Tui;
use crate::tui::TuiEvent;
use color_eyre::eyre::Result;
use crossterm::event::KeyCode;
use crossterm::event::KeyEventKind;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEventKind;
use ratatui::buffer::Buffer;
use ratatui::layout::Constraint;
use ratatui::layout::Layout;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::style::Modifier;
use ratatui::style::Style;
use ratatui::widgets::{Block, Widget};

const MIN_LEFT_WIDTH: u16 = 12;
const MIN_RIGHT_WIDTH: u16 = 24;
const MAX_DOCK_WIDTH: u16 = 60;
const MIN_CONVERSATION_WIDTH: u16 = 32;
pub(super) const RESIZE_HINT: &str =
    "Dock width · ←/→ · Shift+←/→ 10 cols · Enter apply · Esc cancel";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DockDivider {
    AgentsOverview,
    CommandReference,
}

#[derive(Clone, Copy)]
pub(super) struct DockResizeMode {
    pub(super) divider: DockDivider,
    pub(super) preview_width: u16,
}

#[derive(Clone, Copy)]
pub(super) struct DockDividerDrag {
    pub(super) divider: DockDivider,
    press: u16,
    initial_width: u16,
    pub(super) width: u16,
    screen: Rect,
}

#[derive(Clone)]
pub(super) struct CustomPanelLayoutDrag {
    separator: Separator,
    press: u16,
    screen: Rect,
    base_expression: String,
    preview_expression: String,
}

#[derive(Clone)]
pub(super) struct PanelArrangementDrag {
    source: PanelId,
    screen: Rect,
    base_expression: String,
    preview_expression: String,
}

#[derive(Clone)]
pub(super) struct AgentsOverviewDockLayout {
    panels: ResolvedLayout,
    pub(super) divider: Rect,
    pub(super) command_divider: Rect,
    active_conversation: PanelId,
    pub(super) custom: bool,
}

impl AgentsOverviewDockLayout {
    pub(super) fn area(&self, id: PanelId) -> Rect {
        self.panels.area(id)
    }

    pub(super) fn has_panel(&self, id: PanelId) -> bool {
        self.panels.has_panel(id)
    }

    pub(super) fn directional_neighbor(
        &self,
        from: PanelId,
        direction: PanelDirection,
    ) -> Option<PanelId> {
        self.panels.directional_neighbor(from, direction)
    }

    pub(super) fn panels(&self) -> &[super::panel_layout::PanelPlacement] {
        &self.panels.panels
    }

    pub(super) fn conversation_area(&self) -> Rect {
        self.panels
            .panels
            .iter()
            .find(|placement| {
                placement.panel.id == self.active_conversation && placement.panel.is_conversation()
            })
            .map_or_else(Rect::default, |placement| placement.area)
    }

    pub(super) fn conversation_content_area(&self) -> Rect {
        Block::bordered().inner(self.conversation_area())
    }

    pub(super) fn render_conversation_border(&self, buf: &mut Buffer, app: &App) {
        let Some(placement) = self.panels.panels.iter().find(|placement| {
            placement.panel.id == self.active_conversation && placement.panel.is_conversation()
        }) else {
            return;
        };
        let style = if app.is_panel_focused(placement.panel.id) {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        Block::bordered()
            .title(format!(" ⠿ {} ", placement.panel.id.label()))
            .border_style(style)
            .render(placement.area, buf);
    }

    pub(super) fn active_conversation(&self) -> PanelId {
        self.active_conversation
    }

    pub(super) fn separators(&self) -> &[Separator] {
        &self.panels.separators
    }
    pub(super) fn render_divider(&self, buf: &mut Buffer, app: &App, left_junction_rows: &[u16]) {
        self.render_panel_drag_handles(buf, app);
        if self.custom {
            let style = if app
                .is_panel_focused(crate::app::panel_layout::PanelId::AgentCommandCenter)
                || app.is_panel_focused(crate::app::panel_layout::PanelId::CommandList)
            {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().dim()
            };
            panel_layout::draw_separators(buf, self.separators(), style);
            return;
        }
        let left_style = if app
            .is_panel_focused(crate::app::panel_layout::PanelId::AgentCommandCenter)
            || app
                .agents_overview_dock_resize
                .is_some_and(|mode| mode.divider == DockDivider::AgentsOverview)
            || app
                .agents_overview_dock_drag
                .is_some_and(|drag| drag.divider == DockDivider::AgentsOverview)
        {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().dim()
        };
        let left_junctions = left_junction_rows
            .iter()
            .copied()
            .map(|y| (y, VerticalJunction::FromLeft))
            .collect::<Vec<_>>();
        panel_separators::draw_vertical(buf, self.divider, left_style, &left_junctions);
        let right_style = if app.is_panel_focused(crate::app::panel_layout::PanelId::CommandList)
            || app
                .agents_overview_dock_resize
                .is_some_and(|mode| mode.divider == DockDivider::CommandReference)
            || app
                .agents_overview_dock_drag
                .is_some_and(|drag| drag.divider == DockDivider::CommandReference)
        {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().dim()
        };
        panel_separators::draw_vertical(buf, self.command_divider, right_style, &[]);
    }

    fn render_panel_drag_handles(&self, buf: &mut Buffer, app: &App) {
        for placement in self.panels() {
            if placement.area.is_empty() || placement.panel.id == PanelId::CommandList {
                continue;
            }
            let handle = panel_drag_handle(placement.panel.id, placement.area);
            if handle.is_empty() {
                continue;
            }
            let style = if app.is_panel_focused(placement.panel.id) {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            buf.set_string(handle.x, handle.y, "⠿", style);
        }
    }
}

fn panel_drag_handle(panel: PanelId, area: Rect) -> Rect {
    let offset = match panel {
        PanelId::AgentCommandCenter => 1,
        PanelId::CommandList => 1,
        _ => 2,
    };
    if area.width <= offset || area.height == 0 {
        return Rect::default();
    }
    Rect::new(area.x.saturating_add(offset), area.y, 1, 1)
}
fn panel_drag_region(panel: PanelId, area: Rect) -> Rect {
    let handle = panel_drag_handle(panel, area);
    if handle.is_empty() {
        return Rect::default();
    }
    let width = area.right().saturating_sub(1).saturating_sub(handle.x);
    if width == 0 {
        return Rect::default();
    }
    Rect::new(handle.x, handle.y, width, 1)
}

fn side_session_areas(app: &App, panes: &super::side_pane::SidePaneLayout) -> [(PanelId, Rect); 2] {
    let passive_full = panes.passive.union(panes.tab_strip);
    if super::side_pane::side_session_is_active(app) {
        [
            (PanelId::Main, passive_full),
            (PanelId::SideSession, panes.focused.union(panes.tab_strip)),
        ]
    } else {
        [
            (PanelId::Main, panes.focused),
            (PanelId::SideSession, passive_full),
        ]
    }
}

fn current_layout_expression(
    app: &App,
    tui: &Tui,
    dock: &AgentsOverviewDockLayout,
) -> Result<String, String> {
    if let Some(expression) = app
        .local_settings
        .tui
        .sidebar
        .layout
        .as_deref()
        .filter(|layout| !layout.trim().is_empty())
    {
        return panel_layout::normalize(expression);
    }

    let mut areas = dock
        .panels()
        .iter()
        .map(|placement| (placement.panel.id, placement.area))
        .collect::<Vec<_>>();
    if let Some(panes) = super::side_pane::layout(app, tui, dock.conversation_area()) {
        areas.retain(|(panel, _)| *panel != PanelId::Main && *panel != PanelId::SideSession);
        areas.extend(side_session_areas(app, &panes));
    }
    panel_layout::expression_from_rects(&areas)
}

fn arrangement_preview_expression(
    app: &App,
    drag: &PanelArrangementDrag,
    viewport: Rect,
    x: u16,
    y: u16,
) -> String {
    let Ok(resolved) = panel_layout::resolve(
        &drag.base_expression,
        viewport,
        app.local_settings.tui.sidebar.agent_command_center,
        app.local_settings.tui.sidebar.command_list,
        super::side_pane::side_session_available(app),
    ) else {
        return drag.base_expression.clone();
    };
    let Some(target) = resolved.panels.iter().find(|placement| {
        placement.panel.id != drag.source
            && x >= placement.area.x
            && x < placement.area.right()
            && y >= placement.area.y
            && y < placement.area.bottom()
    }) else {
        return drag.base_expression.clone();
    };
    panel_layout::arrange_panel(
        &drag.base_expression,
        drag.source,
        target.panel.id,
        panel_layout::drop_placement(target.area, x, y),
    )
    .ok()
    .flatten()
    .unwrap_or_else(|| drag.base_expression.clone())
}

pub(super) fn layout(app: &App, viewport: Rect) -> Option<AgentsOverviewDockLayout> {
    if viewport.width < 3 {
        return None;
    }
    let configured_expression = app
        .local_settings
        .tui
        .sidebar
        .layout
        .as_deref()
        .filter(|layout| !layout.trim().is_empty());
    let expression = app
        .panel_arrangement_drag
        .as_ref()
        .map(|drag| drag.preview_expression.as_str())
        .or_else(|| {
            app.custom_panel_layout_drag
                .as_ref()
                .map(|drag| drag.preview_expression.as_str())
        })
        .or(configured_expression);
    if let Some(expression) = expression
        && let Ok(resolved) = panel_layout::resolve(
            expression,
            viewport,
            app.local_settings.tui.sidebar.agent_command_center,
            app.local_settings.tui.sidebar.command_list,
            super::side_pane::side_session_available(app),
        )
    {
        let focused_conversation = resolved
            .panels
            .iter()
            .find(|placement| placement.panel.id == app.focused_panel_id())
            .filter(|placement| placement.panel.is_conversation())
            .map(|placement| placement.panel.id);
        let side_is_active = resolved.has_panel(PanelId::SideSession)
            && super::side_pane::side_session_is_active(app);
        let active_conversation = focused_conversation.unwrap_or(if side_is_active {
            PanelId::SideSession
        } else {
            PanelId::Main
        });
        let has_custom_panel = resolved.has_panel(PanelId::AgentCommandCenter)
            || resolved.has_panel(PanelId::CommandList)
            || resolved.has_panel(PanelId::SideSession)
            || resolved
                .panels
                .iter()
                .any(|placement| placement.panel.id.is_dynamic());
        if !has_custom_panel {
            return None;
        }
        return Some(AgentsOverviewDockLayout {
            panels: resolved,
            divider: Rect::default(),
            command_divider: Rect::default(),
            active_conversation,
            custom: true,
        });
    }
    let show_agent_command_center = app.local_settings.tui.sidebar.agent_command_center;
    let show_command_list = app.local_settings.tui.sidebar.command_list && viewport.width >= 120;
    if !show_agent_command_center && !show_command_list {
        return None;
    }
    let separator_count = show_agent_command_center as u16 + show_command_list as u16;
    let default_left = (viewport.width / 5).clamp(MIN_LEFT_WIDTH, 36);
    let default_right = (viewport.width / 5).clamp(MIN_RIGHT_WIDTH, 40);
    let right_minimum = if show_command_list {
        MIN_RIGHT_WIDTH
    } else {
        0
    };
    let left_maximum = viewport
        .width
        .saturating_sub(separator_count + MIN_CONVERSATION_WIDTH + right_minimum)
        .min(MAX_DOCK_WIDTH)
        .max(1);
    let mut left_width = if show_agent_command_center {
        configured_width(
            viewport.width,
            app.local_settings.tui.agents_overview_width_percent,
            default_left,
            MIN_LEFT_WIDTH,
            left_maximum,
        )
    } else {
        0
    };
    let left_preview = if show_agent_command_center {
        app.agents_overview_dock_drag
            .filter(|drag| drag.divider == DockDivider::AgentsOverview)
            .map(|drag| drag.width)
            .or_else(|| {
                app.agents_overview_dock_resize
                    .filter(|mode| mode.divider == DockDivider::AgentsOverview)
                    .map(|mode| mode.preview_width)
            })
    } else {
        None
    };
    if let Some(width) = left_preview {
        left_width = clamp_dock_width(width, MIN_LEFT_WIDTH, left_maximum);
    }

    let mut right_width = 0;
    if show_command_list {
        let right_maximum = viewport
            .width
            .saturating_sub(left_width + separator_count + MIN_CONVERSATION_WIDTH)
            .min(MAX_DOCK_WIDTH)
            .max(1);
        right_width = configured_width(
            viewport.width,
            app.local_settings.tui.command_reference_width_percent,
            default_right,
            MIN_RIGHT_WIDTH,
            right_maximum,
        );
        let right_preview = app
            .agents_overview_dock_drag
            .filter(|drag| drag.divider == DockDivider::CommandReference)
            .map(|drag| drag.width)
            .or_else(|| {
                app.agents_overview_dock_resize
                    .filter(|mode| mode.divider == DockDivider::CommandReference)
                    .map(|mode| mode.preview_width)
            });
        if let Some(width) = right_preview {
            right_width = clamp_dock_width(width, MIN_RIGHT_WIDTH, right_maximum);
        }
    }

    match (show_agent_command_center, show_command_list) {
        (true, true) => {
            let [
                sidebar,
                divider,
                conversation,
                command_divider,
                command_reference,
            ] = Layout::horizontal([
                Constraint::Length(left_width),
                Constraint::Length(1),
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Length(right_width),
            ])
            .areas(viewport);
            Some(AgentsOverviewDockLayout {
                panels: ResolvedLayout::from_areas([
                    (PanelId::AgentCommandCenter, sidebar),
                    (PanelId::Main, conversation),
                    (PanelId::CommandList, command_reference),
                ]),
                divider,
                command_divider,
                active_conversation: PanelId::Main,
                custom: false,
            })
        }
        (true, false) => {
            let [sidebar, divider, conversation] = Layout::horizontal([
                Constraint::Length(left_width),
                Constraint::Length(1),
                Constraint::Fill(1),
            ])
            .areas(viewport);
            Some(AgentsOverviewDockLayout {
                panels: ResolvedLayout::from_areas([
                    (PanelId::AgentCommandCenter, sidebar),
                    (PanelId::Main, conversation),
                ]),
                divider,
                command_divider: Rect::default(),
                active_conversation: PanelId::Main,
                custom: false,
            })
        }
        (false, true) => {
            let [conversation, command_divider, command_reference] = Layout::horizontal([
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Length(right_width),
            ])
            .areas(viewport);
            Some(AgentsOverviewDockLayout {
                panels: ResolvedLayout::from_areas([
                    (PanelId::Main, conversation),
                    (PanelId::CommandList, command_reference),
                ]),
                divider: Rect::default(),
                command_divider,
                active_conversation: PanelId::Main,
                custom: false,
            })
        }
        (false, false) => None,
    }
}

fn configured_width(total: u16, percent: Option<u8>, default: u16, min: u16, max: u16) -> u16 {
    let desired = percent.map_or(default, |percent| {
        ((u32::from(total) * u32::from(percent) + 50) / 100) as u16
    });
    clamp_dock_width(desired, min, max)
}

fn clamp_dock_width(width: u16, min: u16, max: u16) -> u16 {
    width.clamp(min.min(max.max(1)), max.max(1))
}

fn width_percent(width: u16, total: u16) -> u8 {
    ((u32::from(width) * 100 + u32::from(total) / 2) / u32::from(total).max(1)).clamp(1, 99) as u8
}

fn divider_maximum(divider: DockDivider, viewport: Rect, other_width: u16) -> u16 {
    match divider {
        DockDivider::AgentsOverview if viewport.width >= 120 => viewport
            .width
            .saturating_sub(other_width + 2 + MIN_CONVERSATION_WIDTH)
            .min(MAX_DOCK_WIDTH)
            .max(1),
        DockDivider::AgentsOverview => viewport.width.saturating_sub(2).min(MAX_DOCK_WIDTH).max(1),
        DockDivider::CommandReference => viewport
            .width
            .saturating_sub(other_width + 2 + MIN_CONVERSATION_WIDTH)
            .min(MAX_DOCK_WIDTH)
            .max(1),
    }
}

fn divider_minimum(divider: DockDivider) -> u16 {
    match divider {
        DockDivider::AgentsOverview => MIN_LEFT_WIDTH,
        DockDivider::CommandReference => MIN_RIGHT_WIDTH,
    }
}

fn conversation_area_visible(app: &App) -> bool {
    !app.conversation_frame.has_caller_inset()
        && app
            .chat_widget
            .selected_index_for_present_view(AGENTS_OVERVIEW_VIEW_ID)
            .is_none()
}

pub(super) fn conversation_viewport(app: &App, viewport: Rect) -> Rect {
    if !conversation_area_visible(app) {
        return viewport;
    }
    layout(app, viewport).map_or(viewport, |dock| dock.conversation_area())
}

impl App {
    pub(super) async fn handle_agents_overview_dock_resize(
        &mut self,
        tui: &mut Tui,
        event: &TuiEvent,
    ) -> Result<bool> {
        if let Some(mode) = self.agents_overview_dock_resize {
            match event {
                TuiEvent::Key(key) if key.kind == KeyEventKind::Release => return Ok(true),
                TuiEvent::Key(key) => {
                    let viewport = tui.prepare_draw_size()?.into();
                    let Some(dock) = layout(self, viewport) else {
                        self.agents_overview_dock_resize = None;
                        tui.frame_requester().schedule_frame();
                        return Ok(false);
                    };
                    let current_width = match mode.divider {
                        DockDivider::AgentsOverview => dock.area(PanelId::AgentCommandCenter).width,
                        DockDivider::CommandReference => dock.area(PanelId::CommandList).width,
                    };
                    let step = match (key.code, key.modifiers) {
                        (KeyCode::Left | KeyCode::Char('h'), KeyModifiers::NONE) => -1,
                        (KeyCode::Right | KeyCode::Char('l'), KeyModifiers::NONE) => 1,
                        (KeyCode::Left | KeyCode::Char('h'), KeyModifiers::SHIFT) => -10,
                        (KeyCode::Right | KeyCode::Char('l'), KeyModifiers::SHIFT) => 10,
                        (KeyCode::Enter, KeyModifiers::NONE) if key.kind == KeyEventKind::Press => {
                            self.agents_overview_dock_resize = None;
                            self.save_agents_overview_dock_width(
                                mode.divider,
                                current_width,
                                viewport.width,
                            )
                            .await;
                            tui.frame_requester().schedule_frame();
                            return Ok(true);
                        }
                        (KeyCode::Esc, KeyModifiers::NONE) if key.kind == KeyEventKind::Press => {
                            self.agents_overview_dock_resize = None;
                            tui.frame_requester().schedule_frame();
                            return Ok(true);
                        }
                        _ => return Ok(true),
                    };
                    let direction = match mode.divider {
                        DockDivider::AgentsOverview => step,
                        DockDivider::CommandReference => -step,
                    };
                    let other_width = match mode.divider {
                        DockDivider::AgentsOverview => dock.area(PanelId::CommandList).width,
                        DockDivider::CommandReference => {
                            dock.area(PanelId::AgentCommandCenter).width
                        }
                    };
                    let min = divider_minimum(mode.divider);
                    let max = divider_maximum(mode.divider, viewport, other_width);
                    let next = (i32::from(current_width) + direction)
                        .clamp(i32::from(min.min(max)), i32::from(max.max(1)))
                        as u16;
                    if next != current_width {
                        self.agents_overview_dock_resize = Some(DockResizeMode {
                            divider: mode.divider,
                            preview_width: next,
                        });
                        tui.frame_requester().schedule_frame();
                    }
                    Ok(true)
                }
                TuiEvent::Mouse(mouse) if mouse.kind == MouseEventKind::Down(MouseButton::Left) => {
                    self.agents_overview_dock_resize = None;
                    tui.frame_requester().schedule_frame();
                    self.handle_agents_overview_dock_mouse(tui, mouse).await
                }
                TuiEvent::Resize(_) | TuiEvent::FocusLost => {
                    self.agents_overview_dock_resize = None;
                    self.panel_arrangement_drag = None;
                    self.custom_panel_layout_drag = None;
                    self.agents_overview_dock_drag = None;
                    tui.frame_requester().schedule_frame();
                    Ok(false)
                }
                _ => Ok(true),
            }
        } else if let TuiEvent::Key(key) = event
            && key.kind == KeyEventKind::Press
            && key.code == KeyCode::Esc
            && self.panel_arrangement_drag.take().is_some()
        {
            tui.frame_requester().schedule_frame();
            Ok(true)
        } else if matches!(event, TuiEvent::Resize(_) | TuiEvent::FocusLost)
            && (self.panel_arrangement_drag.take().is_some()
                || self.custom_panel_layout_drag.take().is_some()
                || self.agents_overview_dock_drag.take().is_some())
        {
            tui.frame_requester().schedule_frame();
            Ok(false)
        } else if let TuiEvent::Mouse(mouse) = event {
            self.handle_agents_overview_dock_mouse(tui, mouse).await
        } else if matches!(event, TuiEvent::Resize(_) | TuiEvent::FocusLost)
            && self.agents_overview.details_divider_drag.take().is_some()
        {
            if let Some(view) = self.agents_overview.sidebar_view.as_ref() {
                view.set_docked_details_resizing(false);
            }
            tui.frame_requester().schedule_frame();
            Ok(false)
        } else if let TuiEvent::Key(key) = event
            && key.kind == KeyEventKind::Press
            && (self.is_panel_focused(crate::app::panel_layout::PanelId::AgentCommandCenter)
                || !self.can_resize_sidebar(tui))
            && self.keymap.app.resize_panes.is_pressed(*key)
            && self.overlay.is_none()
            && !self.chat_widget.has_active_modal()
            && conversation_area_visible(self)
        {
            let viewport = tui.prepare_draw_size()?.into();
            let Some(dock) = layout(self, viewport) else {
                return Ok(false);
            };
            let divider = if self
                .is_panel_focused(crate::app::panel_layout::PanelId::AgentCommandCenter)
                || dock.area(PanelId::CommandList).is_empty()
            {
                DockDivider::AgentsOverview
            } else {
                DockDivider::CommandReference
            };
            let preview_width = match divider {
                DockDivider::AgentsOverview => dock.area(PanelId::AgentCommandCenter).width,
                DockDivider::CommandReference => dock.area(PanelId::CommandList).width,
            };
            self.agents_overview_dock_resize = Some(DockResizeMode {
                divider,
                preview_width,
            });
            self.divider_drag = None;
            self.cancel_pending_key_chord();
            tui.frame_requester().schedule_frame();
            Ok(true)
        } else {
            Ok(false)
        }
    }

    async fn handle_agents_overview_dock_mouse(
        &mut self,
        tui: &mut Tui,
        mouse: &crossterm::event::MouseEvent,
    ) -> Result<bool> {
        if !conversation_area_visible(self)
            || self.overlay.is_some()
            || self.chat_widget.has_active_modal()
        {
            let dock_drag_cleared = self.agents_overview_dock_drag.take().is_some();
            let custom_drag_cleared = self.custom_panel_layout_drag.take().is_some();
            let arrangement_drag_cleared = self.panel_arrangement_drag.take().is_some();
            let details_drag_cleared = self.agents_overview.details_divider_drag.take().is_some();
            if details_drag_cleared && let Some(view) = self.agents_overview.sidebar_view.as_ref() {
                view.set_docked_details_resizing(false);
            }
            if dock_drag_cleared
                || custom_drag_cleared
                || arrangement_drag_cleared
                || details_drag_cleared
            {
                tui.frame_requester().schedule_frame();
            }
            return Ok(false);
        }
        if let Some(drag) = self.agents_overview.details_divider_drag {
            let viewport: Rect = tui.prepare_draw_size()?.into();
            if viewport != drag.screen {
                self.agents_overview.details_divider_drag = None;
                if let Some(view) = self.agents_overview.sidebar_view.as_ref() {
                    view.set_docked_details_resizing(false);
                }
                tui.frame_requester().schedule_frame();
                return Ok(false);
            }
            match mouse.kind {
                MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Up(MouseButton::Left) => {
                    let delta_y = i32::from(mouse.row) - i32::from(drag.press_y);
                    let requested_height = (i32::from(drag.initial_height) - delta_y)
                        .clamp(0, i32::from(u16::MAX))
                        as u16;
                    let details_height = AgentsOverviewView::clamp_docked_details_height(
                        requested_height,
                        viewport.height,
                    );
                    if let Some(view) = self.agents_overview.sidebar_view.as_ref() {
                        view.set_docked_details_height(details_height);
                        if mouse.kind == MouseEventKind::Up(MouseButton::Left) {
                            view.set_docked_details_resizing(false);
                        }
                    }
                    if mouse.kind == MouseEventKind::Up(MouseButton::Left) {
                        self.agents_overview.details_divider_drag = None;
                    } else {
                        self.agents_overview.details_divider_drag = Some(drag);
                    }
                    tui.frame_requester().schedule_frame();
                    return Ok(true);
                }
                _ => {
                    self.agents_overview.details_divider_drag = None;
                    if let Some(view) = self.agents_overview.sidebar_view.as_ref() {
                        view.set_docked_details_resizing(false);
                    }
                    tui.frame_requester().schedule_frame();
                    return Ok(false);
                }
            }
        }
        if let Some(mut drag) = self.panel_arrangement_drag.clone() {
            let viewport: Rect = tui.prepare_draw_size()?.into();
            if viewport != drag.screen {
                self.panel_arrangement_drag = None;
                tui.frame_requester().schedule_frame();
                return Ok(false);
            }
            match mouse.kind {
                MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Up(MouseButton::Left) => {
                    drag.preview_expression = arrangement_preview_expression(
                        self,
                        &drag,
                        viewport,
                        mouse.column,
                        mouse.row,
                    );
                    if mouse.kind == MouseEventKind::Up(MouseButton::Left) {
                        self.panel_arrangement_drag = None;
                        if drag.preview_expression != drag.base_expression
                            && let Err(error) = self
                                .persist_tui_preference(
                                    crate::app_event::TuiPreference::PanelLayout(
                                        drag.preview_expression,
                                    ),
                                )
                                .await
                        {
                            self.chat_widget.add_error_message(format!(
                                "Could not save panel arrangement: {error}"
                            ));
                        }
                    } else {
                        self.panel_arrangement_drag = Some(drag);
                    }
                    tui.frame_requester().schedule_frame();
                    return Ok(true);
                }
                _ => {
                    self.panel_arrangement_drag = None;
                    tui.frame_requester().schedule_frame();
                    return Ok(false);
                }
            }
        }
        if let Some(mut drag) = self.custom_panel_layout_drag.clone() {
            let viewport: Rect = tui.prepare_draw_size()?.into();
            if viewport != drag.screen {
                self.custom_panel_layout_drag = None;
                tui.frame_requester().schedule_frame();
                return Ok(false);
            }
            match mouse.kind {
                MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Up(MouseButton::Left) => {
                    let coordinate = match drag.separator.axis {
                        panel_layout::Axis::Columns => mouse.column,
                        panel_layout::Axis::Rows => mouse.row,
                    };
                    let delta = i32::from(coordinate) - i32::from(drag.press);
                    match panel_layout::resize_resolved_divider(
                        &drag.base_expression,
                        viewport,
                        self.local_settings.tui.sidebar.agent_command_center,
                        self.local_settings.tui.sidebar.command_list,
                        super::side_pane::side_session_available(self),
                        drag.separator,
                        delta,
                    ) {
                        Ok(Some(expression)) => drag.preview_expression = expression,
                        Ok(None) => {}
                        Err(error) => self.chat_widget.add_error_message(format!(
                            "Could not resize custom panel layout: {error}"
                        )),
                    }
                    if mouse.kind == MouseEventKind::Up(MouseButton::Left) {
                        self.custom_panel_layout_drag = None;
                        if drag.preview_expression != drag.base_expression
                            && let Err(error) = self
                                .persist_tui_preference(
                                    crate::app_event::TuiPreference::PanelLayout(
                                        drag.preview_expression,
                                    ),
                                )
                                .await
                        {
                            self.chat_widget.add_error_message(format!(
                                "Could not save custom panel layout: {error}"
                            ));
                        }
                    } else {
                        self.custom_panel_layout_drag = Some(drag);
                    }
                    tui.frame_requester().schedule_frame();
                    return Ok(true);
                }
                _ => {
                    self.custom_panel_layout_drag = None;
                    tui.frame_requester().schedule_frame();
                    return Ok(false);
                }
            }
        }
        if let Some(mut drag) = self.agents_overview_dock_drag {
            let viewport = tui.prepare_draw_size()?.into();
            if viewport != drag.screen {
                self.agents_overview_dock_drag = None;
                tui.frame_requester().schedule_frame();
                return Ok(false);
            }
            match mouse.kind {
                MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Up(MouseButton::Left) => {
                    let delta = i32::from(mouse.column) - i32::from(drag.press);
                    let signed_delta = match drag.divider {
                        DockDivider::AgentsOverview => delta,
                        DockDivider::CommandReference => -delta,
                    };
                    let other_width = layout(self, viewport).map_or(0, |dock| match drag.divider {
                        DockDivider::AgentsOverview => dock.area(PanelId::CommandList).width,
                        DockDivider::CommandReference => {
                            dock.area(PanelId::AgentCommandCenter).width
                        }
                    });
                    let min = divider_minimum(drag.divider);
                    let max = divider_maximum(drag.divider, viewport, other_width);
                    drag.width = clamp_dock_width(
                        (i32::from(drag.initial_width) + signed_delta).clamp(0, i32::from(u16::MAX))
                            as u16,
                        min,
                        max,
                    );
                    if mouse.kind == MouseEventKind::Up(MouseButton::Left) {
                        self.agents_overview_dock_drag = None;
                        self.save_agents_overview_dock_width(
                            drag.divider,
                            drag.width,
                            viewport.width,
                        )
                        .await;
                    } else {
                        self.agents_overview_dock_drag = Some(drag);
                    }
                    tui.frame_requester().schedule_frame();
                    return Ok(true);
                }
                _ => {
                    self.agents_overview_dock_drag = None;
                    tui.frame_requester().schedule_frame();
                    return Ok(false);
                }
            }
        }

        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            let viewport = tui.prepare_draw_size()?.into();
            let point = (mouse.column, mouse.row).into();
            if layout(self, viewport).is_none()
                && let Some(panes) = super::side_pane::layout(self, tui, viewport)
                && !panes.custom
                && Rect::new(panes.tab_strip.x, panes.tab_strip.y, 1, 1).contains(point)
            {
                let areas = side_session_areas(self, &panes);
                match panel_layout::expression_from_rects(&areas) {
                    Ok(expression) => {
                        self.panel_arrangement_drag = Some(PanelArrangementDrag {
                            source: PanelId::SideSession,
                            screen: viewport,
                            base_expression: expression.clone(),
                            preview_expression: expression,
                        });
                        self.agents_overview_dock_drag = None;
                        self.custom_panel_layout_drag = None;
                        self.pane_resize = None;
                        self.divider_drag = None;
                        self.cancel_pending_key_chord();
                        tui.frame_requester().schedule_frame();
                        return Ok(true);
                    }
                    Err(error) => {
                        self.chat_widget.add_error_message(format!(
                            "Could not start side-session arrangement: {error}"
                        ));
                        return Ok(true);
                    }
                }
            }
            let Some(dock) = layout(self, viewport) else {
                return Ok(false);
            };
            if let Some(view) = self.agents_overview.sidebar_view.as_ref()
                && let Some((divider, initial_height)) =
                    view.docked_details_divider(dock.area(PanelId::AgentCommandCenter))
                && divider.contains(point)
            {
                self.agents_overview.details_divider_drag = Some(DetailsDividerDrag {
                    press_y: mouse.row,
                    initial_height,
                    screen: viewport,
                });
                view.set_docked_details_resizing(true);
                self.agents_overview_dock_drag = None;
                self.pane_resize = None;
                self.divider_drag = None;
                self.cancel_pending_key_chord();
                tui.frame_requester().schedule_frame();
                return Ok(true);
            }
            let legacy_side_session_grip = if !dock.custom {
                super::side_pane::layout(self, tui, dock.conversation_area())
                    .filter(|panes| !panes.custom)
                    .map(|panes| Rect::new(panes.tab_strip.x, panes.tab_strip.y, 1, 1))
            } else {
                None
            };
            if legacy_side_session_grip.is_some_and(|handle| handle.contains(point)) {
                match current_layout_expression(self, tui, &dock) {
                    Ok(expression) => {
                        self.panel_arrangement_drag = Some(PanelArrangementDrag {
                            source: PanelId::SideSession,
                            screen: viewport,
                            base_expression: expression.clone(),
                            preview_expression: expression,
                        });
                        self.agents_overview_dock_drag = None;
                        self.custom_panel_layout_drag = None;
                        self.pane_resize = None;
                        self.divider_drag = None;
                        self.cancel_pending_key_chord();
                        tui.frame_requester().schedule_frame();
                        return Ok(true);
                    }
                    Err(error) => {
                        self.chat_widget.add_error_message(format!(
                            "Could not start side-session arrangement: {error}"
                        ));
                        return Ok(true);
                    }
                }
            }
            if let Some(source) = dock.panels().iter().find_map(|placement| {
                let drag_region = panel_drag_region(placement.panel.id, placement.area);
                (!drag_region.is_empty() && drag_region.contains(point))
                    .then_some(placement.panel.id)
            }) {
                match current_layout_expression(self, tui, &dock) {
                    Ok(expression) => {
                        self.panel_arrangement_drag = Some(PanelArrangementDrag {
                            source,
                            screen: viewport,
                            base_expression: expression.clone(),
                            preview_expression: expression,
                        });
                        self.agents_overview_dock_drag = None;
                        self.custom_panel_layout_drag = None;
                        self.pane_resize = None;
                        self.divider_drag = None;
                        self.cancel_pending_key_chord();
                        tui.frame_requester().schedule_frame();
                        return Ok(true);
                    }
                    Err(error) => {
                        self.chat_widget.add_error_message(format!(
                            "Could not start panel arrangement: {error}"
                        ));
                        return Ok(true);
                    }
                }
            }
            if dock.custom {
                let Some(separator) = dock
                    .separators()
                    .iter()
                    .copied()
                    .find(|separator| separator.area.contains(point))
                else {
                    return Ok(false);
                };
                let Some(expression) = self.local_settings.tui.sidebar.layout.clone() else {
                    return Ok(false);
                };
                self.custom_panel_layout_drag = Some(CustomPanelLayoutDrag {
                    separator,
                    press: match separator.axis {
                        panel_layout::Axis::Columns => mouse.column,
                        panel_layout::Axis::Rows => mouse.row,
                    },
                    screen: viewport,
                    base_expression: expression.clone(),
                    preview_expression: expression,
                });
                self.agents_overview_dock_drag = None;
                self.pane_resize = None;
                self.divider_drag = None;
                self.cancel_pending_key_chord();
                tui.frame_requester().schedule_frame();
                return Ok(true);
            }
            let (divider, initial_width) = if dock.divider.contains(point) {
                (
                    DockDivider::AgentsOverview,
                    dock.area(PanelId::AgentCommandCenter).width,
                )
            } else if dock.command_divider.contains(point) && !dock.command_divider.is_empty() {
                (
                    DockDivider::CommandReference,
                    dock.area(PanelId::CommandList).width,
                )
            } else {
                return Ok(false);
            };
            self.agents_overview_dock_drag = Some(DockDividerDrag {
                divider,
                press: mouse.column,
                initial_width,
                width: initial_width,
                screen: viewport,
            });
            self.pane_resize = None;
            self.divider_drag = None;
            self.cancel_pending_key_chord();
            tui.frame_requester().schedule_frame();
            return Ok(true);
        }
        Ok(false)
    }

    async fn save_agents_overview_dock_width(
        &mut self,
        divider: DockDivider,
        width: u16,
        total: u16,
    ) {
        let percent = width_percent(width, total);
        let (saved, setting_name) = match divider {
            DockDivider::AgentsOverview => (
                self.local_settings.tui.agents_overview_width_percent,
                "agents_overview_width_percent",
            ),
            DockDivider::CommandReference => (
                self.local_settings.tui.command_reference_width_percent,
                "command_reference_width_percent",
            ),
        };
        if saved != Some(percent)
            && let Err(error) =
                ConfigEditsBuilder::for_config_path(self.local_settings.user_config_path.as_path())
                    .with_edits([ConfigEdit::SetPath {
                        segments: vec!["tui".into(), setting_name.into()],
                        value: i64::from(percent).into(),
                    }])
                    .apply()
                    .await
        {
            self.chat_widget
                .add_error_message(format!("Could not save dock width: {error}"));
            return;
        }
        match divider {
            DockDivider::AgentsOverview => {
                self.local_settings.tui.agents_overview_width_percent = Some(percent)
            }
            DockDivider::CommandReference => {
                self.local_settings.tui.command_reference_width_percent = Some(percent)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::make_test_app_with_channels;

    #[tokio::test]
    async fn mikodex_live_drag_preview_uses_center_swap_and_keeps_panel_ids() {
        let (app, _events, _operations) = make_test_app_with_channels().await;
        let thread_id = codex_protocol::ThreadId::new();
        let source = PanelId::Main;
        let target = PanelId::Session(thread_id);
        let base_expression = format!("columns(main,session-{thread_id})");
        let drag = PanelArrangementDrag {
            source,
            screen: Rect::new(0, 0, 80, 24),
            base_expression: base_expression.clone(),
            preview_expression: base_expression.clone(),
        };
        let preview = arrangement_preview_expression(
            &app,
            &drag,
            drag.screen,
            /*target center*/ 60,
            /*middle row*/ 12,
        );
        assert_eq!(preview, format!("v1:columns(session-{thread_id},main)"));
        assert_eq!(
            panel_layout::panel_ids(&preview).expect("preview has valid panel IDs"),
            vec![target, source]
        );
    }

    #[tokio::test]
    async fn mikodex_focused_conversation_keeps_a_cyan_outer_border() {
        let (mut app, _events, _operations) = make_test_app_with_channels().await;
        let thread_id = codex_protocol::ThreadId::new();
        let panel_id = PanelId::Session(thread_id);
        app.local_settings.tui.sidebar.layout = Some(format!("columns(main,session-{thread_id})"));
        app.focus_panel(panel_id);

        let viewport = Rect::new(0, 0, 80, 24);
        let dock = layout(&app, viewport).expect("custom conversation layout should resolve");
        assert_eq!(dock.active_conversation(), panel_id);

        let outer = dock.conversation_area();
        let content = dock.conversation_content_area();
        assert_eq!(content.x, outer.x + 1);
        assert_eq!(content.y, outer.y + 1);
        assert_eq!(content.width, outer.width.saturating_sub(2));
        assert_eq!(content.height, outer.height.saturating_sub(2));

        let mut buffer = Buffer::empty(viewport);
        dock.render_conversation_border(&mut buffer, &app);
        assert_eq!(buffer[(outer.x, outer.y)].symbol(), "\u{250c}");
        assert_eq!(buffer[(outer.x, outer.y)].fg, Color::Cyan);
    }
}

#[cfg(test)]
mod mikodex_live_panel_arrangement_tests {
    use super::*;

    #[test]
    fn mikodex_panel_drag_handle_targets_only_the_header_grip() {
        assert_eq!(
            panel_drag_handle(PanelId::Main, Rect::new(10, 5, 40, 20)),
            Rect::new(12, 5, 1, 1)
        );
        assert_eq!(
            panel_drag_handle(PanelId::AgentCommandCenter, Rect::new(10, 5, 40, 20)),
            Rect::new(11, 5, 1, 1)
        );
        assert_eq!(
            panel_drag_handle(PanelId::Main, Rect::new(10, 5, 2, 20)),
            Rect::default()
        );
    }
    #[test]
    fn mikodex_panel_drag_region_covers_the_full_header_row() {
        let area = Rect::new(10, 5, 40, 20);
        let main = panel_drag_region(PanelId::Main, area);
        assert_eq!(main, Rect::new(12, 5, 37, 1));
        assert!(main.contains((35, 5).into()));
        assert!(!main.contains((35, 6).into()));
        assert_eq!(
            panel_drag_region(PanelId::AgentCommandCenter, area),
            Rect::new(11, 5, 38, 1)
        );
        assert_eq!(
            panel_drag_region(PanelId::CommandList, area),
            Rect::new(11, 5, 38, 1)
        );
    }
}
