use super::App;
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph, Widget};
use std::collections::{HashMap, HashSet};

use codex_protocol::ThreadId;

const MAX_EXPRESSION_BYTES: usize = 4096;
const MAX_DEPTH: usize = 8;
const MAX_PANELS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    Columns,
    Rows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelDirection {
    Left,
    Right,
    Up,
    Down,
}

impl PanelDirection {
    pub(crate) fn from_key(key: KeyEvent) -> Option<Self> {
        if key.modifiers != (KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT) {
            return None;
        }
        match key.code {
            KeyCode::Left => Some(Self::Left),
            KeyCode::Right => Some(Self::Right),
            KeyCode::Up => Some(Self::Up),
            KeyCode::Down => Some(Self::Down),
            _ => None,
        }
    }
}

/// Stable panel identity. Built-in panels keep their readable names; user panels encode their
/// type and instance directly into the saved layout expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PanelId {
    Main,
    AgentCommandCenter,
    CommandList,
    SideSession,
    Session(ThreadId),
    Empty(u64),
    Terminal(u64),
}

impl PanelId {
    fn name(self) -> String {
        match self {
            Self::Main => "main".to_string(),
            Self::AgentCommandCenter => "agent-command-center".to_string(),
            Self::CommandList => "command-list".to_string(),
            Self::SideSession => "side-session".to_string(),
            Self::Session(thread_id) => format!("session-{thread_id}"),
            Self::Empty(id) => format!("empty-{id}"),
            Self::Terminal(id) => format!("terminal-{id}"),
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Self::Main => "Main conversation".to_string(),
            Self::AgentCommandCenter => "Agent Command Center".to_string(),
            Self::CommandList => "Command list".to_string(),
            Self::SideSession => "Side session".to_string(),
            Self::Session(thread_id) => format!(
                "Session {}",
                thread_id.to_string().chars().take(8).collect::<String>()
            ),
            Self::Empty(id) => format!("Empty panel {id}"),
            Self::Terminal(id) => format!("Terminal {id}"),
        }
    }

    fn instance(self) -> PanelInstance {
        let content = match self {
            Self::Main => PanelContent::ActiveConversation,
            Self::AgentCommandCenter => PanelContent::AgentCommandCenter,
            Self::CommandList => PanelContent::CommandList,
            Self::SideSession => PanelContent::PairedSideConversation,
            Self::Session(thread_id) => PanelContent::Session(thread_id),
            Self::Empty(_) => PanelContent::Empty,
            Self::Terminal(id) => PanelContent::Terminal(id),
        };
        PanelInstance { id: self, content }
    }

    pub(crate) fn is_dynamic(self) -> bool {
        matches!(self, Self::Session(_) | Self::Empty(_) | Self::Terminal(_))
    }

    pub(crate) fn is_conversation(self) -> bool {
        self.instance().is_conversation()
    }

    const ALL: [Self; 4] = [
        Self::Main,
        Self::AgentCommandCenter,
        Self::CommandList,
        Self::SideSession,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelContent {
    ActiveConversation,
    PairedSideConversation,
    AgentCommandCenter,
    CommandList,
    Session(ThreadId),
    Empty,
    Terminal(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PanelInstance {
    pub(crate) id: PanelId,
    pub(crate) content: PanelContent,
}

impl PanelInstance {
    pub(crate) fn is_conversation(self) -> bool {
        matches!(
            self.content,
            PanelContent::ActiveConversation
                | PanelContent::PairedSideConversation
                | PanelContent::Session(_)
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PanelFocus {
    focused: Option<PanelId>,
}

impl PanelFocus {
    fn focused_panel(self, active_conversation: PanelId) -> PanelId {
        self.focused.unwrap_or(active_conversation)
    }

    fn focus(&mut self, panel: PanelId) {
        self.focused = match panel {
            PanelId::Main | PanelId::SideSession => None,
            _ => Some(panel),
        };
    }

    fn clear(&mut self, panel: PanelId) {
        if self.focused == Some(panel) {
            self.focused = None;
        }
    }

    fn clear_all(&mut self) {
        self.focused = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PanelPlacement {
    pub(crate) panel: PanelInstance,
    pub(crate) area: Rect,
}

#[derive(Clone, Debug, Default)]
struct PanelRegistry {
    instances: Vec<PanelInstance>,
}

impl PanelRegistry {
    fn current(
        show_agent_command_center: bool,
        show_command_list: bool,
        show_side_session: bool,
        tree: &Node,
    ) -> Self {
        let mut instances = vec![PanelId::Main.instance()];
        if show_agent_command_center {
            instances.push(PanelId::AgentCommandCenter.instance());
        }
        if show_command_list {
            instances.push(PanelId::CommandList.instance());
        }
        if show_side_session {
            instances.push(PanelId::SideSession.instance());
        }
        for panel in panels_in_tree(tree)
            .into_iter()
            .filter(|panel| panel.is_dynamic())
        {
            instances.push(panel.instance());
        }
        Self { instances }
    }

    fn ids(&self) -> HashSet<PanelId> {
        self.instances.iter().map(|panel| panel.id).collect()
    }

    fn instance(&self, id: PanelId) -> Option<PanelInstance> {
        self.instances.iter().find(|panel| panel.id == id).copied()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    Pane(PanelId),
    Split {
        axis: Axis,
        children: Vec<WeightedNode>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WeightedNode {
    weight: u32,
    node: Node,
}

#[derive(Clone, Debug)]
enum ProjectedNode {
    Pane(PanelId),
    Split {
        axis: Axis,
        path: Vec<u16>,
        children: Vec<ProjectedChild>,
    },
}

#[derive(Clone, Debug)]
struct ProjectedChild {
    original_index: u16,
    weight: u32,
    node: ProjectedNode,
}

impl ProjectedNode {
    fn as_node(&self) -> Node {
        match self {
            Self::Pane(panel) => Node::Pane(*panel),
            Self::Split { axis, children, .. } => Node::Split {
                axis: *axis,
                children: children
                    .iter()
                    .map(|child| WeightedNode {
                        weight: child.weight,
                        node: child.node.as_node(),
                    })
                    .collect(),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Separator {
    pub(crate) axis: Axis,
    pub(crate) area: Rect,
    pub(crate) split_path: [u16; MAX_DEPTH],
    pub(crate) path_len: u8,
    pub(crate) first_child_index: u16,
    pub(crate) second_child_index: u16,
}

impl Default for Axis {
    fn default() -> Self {
        Self::Columns
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ResolvedLayout {
    pub(crate) panels: Vec<PanelPlacement>,
    pub(crate) separators: Vec<Separator>,
}

impl ResolvedLayout {
    pub(crate) fn area(&self, id: PanelId) -> Rect {
        self.panels
            .iter()
            .find(|placement| placement.panel.id == id)
            .map_or_else(Rect::default, |placement| placement.area)
    }

    pub(crate) fn has_panel(&self, id: PanelId) -> bool {
        self.panels.iter().any(|placement| placement.panel.id == id)
    }

    pub(crate) fn set_panel_area(&mut self, id: PanelId, area: Rect) {
        if area.is_empty() {
            return;
        }
        let placement = PanelPlacement {
            panel: id.instance(),
            area,
        };
        if let Some(existing) = self
            .panels
            .iter_mut()
            .find(|existing| existing.panel.id == id)
        {
            *existing = placement;
        } else {
            self.panels.push(placement);
        }
    }

    pub(crate) fn from_areas(areas: impl IntoIterator<Item = (PanelId, Rect)>) -> Self {
        let mut layout = Self::default();
        for (id, area) in areas {
            layout.set_panel_area(id, area);
        }
        layout
    }

    pub(crate) fn directional_neighbor(
        &self,
        from: PanelId,
        direction: PanelDirection,
    ) -> Option<PanelId> {
        let origin = self
            .panels
            .iter()
            .find(|placement| placement.panel.id == from && !placement.area.is_empty())?;
        let origin_area = origin.area;
        let origin_center_x = doubled_center(origin_area.x, origin_area.width);
        let origin_center_y = doubled_center(origin_area.y, origin_area.height);

        self.panels
            .iter()
            .enumerate()
            .filter_map(|(index, candidate)| {
                let area = candidate.area;
                if candidate.panel.id == from || area.is_empty() {
                    return None;
                }
                let center_x = doubled_center(area.x, area.width);
                let center_y = doubled_center(area.y, area.height);
                let (is_forward, primary_gap, cross_overlap, cross_gap, cross_center_delta) =
                    match direction {
                        PanelDirection::Left => {
                            let (_, gap) = interval_metrics(
                                origin_area.x,
                                origin_area.width,
                                area.x,
                                area.width,
                            );
                            let (cross_overlap, cross_gap) = interval_metrics(
                                origin_area.y,
                                origin_area.height,
                                area.y,
                                area.height,
                            );
                            (
                                center_x < origin_center_x,
                                gap,
                                cross_overlap,
                                cross_gap,
                                center_y.abs_diff(origin_center_y),
                            )
                        }
                        PanelDirection::Right => {
                            let (_, gap) = interval_metrics(
                                origin_area.x,
                                origin_area.width,
                                area.x,
                                area.width,
                            );
                            let (cross_overlap, cross_gap) = interval_metrics(
                                origin_area.y,
                                origin_area.height,
                                area.y,
                                area.height,
                            );
                            (
                                center_x > origin_center_x,
                                gap,
                                cross_overlap,
                                cross_gap,
                                center_y.abs_diff(origin_center_y),
                            )
                        }
                        PanelDirection::Up => {
                            let (_, gap) = interval_metrics(
                                origin_area.y,
                                origin_area.height,
                                area.y,
                                area.height,
                            );
                            let (cross_overlap, cross_gap) = interval_metrics(
                                origin_area.x,
                                origin_area.width,
                                area.x,
                                area.width,
                            );
                            (
                                center_y < origin_center_y,
                                gap,
                                cross_overlap,
                                cross_gap,
                                center_x.abs_diff(origin_center_x),
                            )
                        }
                        PanelDirection::Down => {
                            let (_, gap) = interval_metrics(
                                origin_area.y,
                                origin_area.height,
                                area.y,
                                area.height,
                            );
                            let (cross_overlap, cross_gap) = interval_metrics(
                                origin_area.x,
                                origin_area.width,
                                area.x,
                                area.width,
                            );
                            (
                                center_y > origin_center_y,
                                gap,
                                cross_overlap,
                                cross_gap,
                                center_x.abs_diff(origin_center_x),
                            )
                        }
                    };
                if !is_forward {
                    return None;
                }
                let score = (
                    cross_overlap == 0,
                    primary_gap,
                    std::cmp::Reverse(cross_overlap),
                    cross_gap,
                    cross_center_delta,
                    index,
                );
                Some((score, candidate.panel.id))
            })
            .min_by_key(|(score, _)| *score)
            .map(|(_, panel)| panel)
    }
}

fn doubled_center(start: u16, length: u16) -> i32 {
    i32::from(start) * 2 + i32::from(length)
}

fn interval_metrics(
    first_start: u16,
    first_length: u16,
    second_start: u16,
    second_length: u16,
) -> (u32, u32) {
    let first_start = u32::from(first_start);
    let first_end = first_start + u32::from(first_length);
    let second_start = u32::from(second_start);
    let second_end = second_start + u32::from(second_length);
    let overlap = first_end
        .min(second_end)
        .saturating_sub(first_start.max(second_start));
    let gap = if first_end <= second_start {
        second_start - first_end
    } else if second_end <= first_start {
        first_start - second_end
    } else {
        0
    };
    (overlap, gap)
}

impl App {
    pub(super) fn focused_panel_id(&self) -> PanelId {
        let active_conversation = if super::side_pane::side_session_is_active(self) {
            PanelId::SideSession
        } else {
            PanelId::Main
        };
        self.agents_overview
            .panel_focus
            .focused_panel(active_conversation)
    }

    pub(super) fn is_panel_focused(&self, panel: PanelId) -> bool {
        self.focused_panel_id() == panel
    }

    pub(super) fn conversation_panel_has_focus(&self) -> bool {
        self.focused_panel_id().instance().is_conversation()
    }

    pub(super) fn focus_panel(&mut self, panel: PanelId) {
        self.agents_overview.panel_focus.focus(panel);
    }

    pub(super) fn clear_panel_focus(&mut self, panel: PanelId) {
        self.agents_overview.panel_focus.clear(panel);
    }

    pub(super) fn clear_focused_panel(&mut self) {
        self.agents_overview.panel_focus.clear_all();
    }
}

pub(crate) fn normalize(expression: &str) -> Result<String, String> {
    let expression = expression.trim();
    let expression = expression.strip_prefix("v1:").unwrap_or(expression);
    let tree = parse(expression)?;
    Ok(format!("v1:{}", format_node(&tree)))
}

pub(crate) fn resolve(
    expression: &str,
    area: Rect,
    show_agent_command_center: bool,
    show_command_list: bool,
    show_side_session: bool,
) -> Result<ResolvedLayout, String> {
    let expression = expression.trim();
    let expression = expression.strip_prefix("v1:").unwrap_or(expression);
    let tree = parse(expression)?;
    let registry = PanelRegistry::current(
        show_agent_command_center,
        show_command_list,
        show_side_session,
        &tree,
    );
    let available = registry.ids();
    let projected =
        project(&tree, &available, &mut Vec::new()).unwrap_or(ProjectedNode::Pane(PanelId::Main));
    let mut resolved = ResolvedLayout::default();
    solve_projected(&projected, area, &mut resolved, &registry);
    Ok(resolved)
}

pub(crate) fn resize_resolved_divider(
    expression: &str,
    area: Rect,
    show_agent_command_center: bool,
    show_command_list: bool,
    show_side_session: bool,
    target: Separator,
    delta: i32,
) -> Result<Option<String>, String> {
    if delta == 0 {
        return Ok(None);
    }
    let expression = expression.trim();
    let expression = expression.strip_prefix("v1:").unwrap_or(expression);
    let mut tree = parse(expression)?;
    let available = available_panels(
        show_agent_command_center,
        show_command_list,
        show_side_session,
        &tree,
    );
    let projected =
        project(&tree, &available, &mut Vec::new()).unwrap_or(ProjectedNode::Pane(PanelId::Main));
    let path = &target.split_path[..usize::from(target.path_len).min(MAX_DEPTH)];
    let Some((axis, split_area, projected_children)) =
        projected_split_at_path(&projected, area, path)
    else {
        return Ok(None);
    };
    if axis != target.axis || projected_children.len() < 2 {
        return Ok(None);
    }
    let Some(first_index) = projected_children
        .iter()
        .position(|child| child.original_index == target.first_child_index)
    else {
        return Ok(None);
    };
    let Some(second_index) = projected_children
        .iter()
        .position(|child| child.original_index == target.second_child_index)
    else {
        return Ok(None);
    };
    if second_index != first_index + 1 {
        return Ok(None);
    }

    let extent = match axis {
        Axis::Columns => split_area.width,
        Axis::Rows => split_area.height,
    };
    let weighted = projected_weighted_children(projected_children);
    let divider_count = weighted.len().saturating_sub(1) as u16;
    let sizes = allocate(extent.saturating_sub(divider_count), &weighted, axis);
    let pair_total = usize::from(sizes[first_index]) + usize::from(sizes[second_index]);
    let min_first = minimum_extent(&projected_children[first_index].node.as_node(), axis);
    let min_second = minimum_extent(&projected_children[second_index].node.as_node(), axis);
    if min_first + min_second > pair_total {
        return Ok(None);
    }
    let first = (i32::from(sizes[first_index]) + delta).clamp(
        min_first as i32,
        pair_total.saturating_sub(min_second) as i32,
    ) as usize;
    let mut resized = sizes
        .iter()
        .map(|size| usize::from(*size))
        .collect::<Vec<_>>();
    resized[first_index] = first;
    resized[second_index] = pair_total - first;

    let Some(Node::Split { children, .. }) = node_at_path_mut(&mut tree, path) else {
        return Ok(None);
    };
    let max_weight = children
        .iter()
        .map(|child| child.weight)
        .max()
        .unwrap_or(1)
        .max(1);
    for child in children.iter_mut() {
        child.weight = ((u64::from(child.weight) * 1000 + u64::from(max_weight) / 2)
            / u64::from(max_weight))
        .clamp(1, 1000) as u32;
    }
    let max_size = resized.iter().copied().max().unwrap_or(1).max(1) as u64;
    for (child, size) in projected_children.iter().zip(resized) {
        if let Some(original) = children.get_mut(usize::from(child.original_index)) {
            original.weight =
                ((size as u64 * 1000 + max_size / 2) / max_size).clamp(1, 1000) as u32;
        }
    }
    Ok(Some(normalize(&format_node(&tree))?))
}

pub(crate) fn draw_separators(buf: &mut Buffer, separators: &[Separator], style: Style) {
    for separator in separators {
        match separator.axis {
            Axis::Columns => {
                if separator.area.width == 0 {
                    continue;
                }
                for y in separator.area.y..separator.area.bottom() {
                    buf[(separator.area.x, y)]
                        .set_symbol("\u{2502}")
                        .set_style(style);
                }
            }
            Axis::Rows => {
                if separator.area.height == 0 {
                    continue;
                }
                for x in separator.area.x..separator.area.right() {
                    buf[(x, separator.area.y)]
                        .set_symbol("\u{2500}")
                        .set_style(style);
                }
            }
        }
    }
    for horizontal in separators
        .iter()
        .filter(|separator| separator.axis == Axis::Rows)
    {
        let y = horizontal.area.y;
        for x in horizontal.area.x..horizontal.area.right() {
            let up = separators.iter().any(|vertical| {
                vertical.axis == Axis::Columns
                    && vertical.area.x == x
                    && vertical.area.y < y
                    && vertical.area.bottom() >= y
            });
            let down = separators.iter().any(|vertical| {
                vertical.axis == Axis::Columns
                    && vertical.area.x == x
                    && vertical.area.y <= y.saturating_add(1)
                    && vertical.area.bottom() > y.saturating_add(1)
            });
            let glyph = match (up, down) {
                (true, true) => "\u{253c}",
                (true, false) => "\u{2534}",
                (false, true) => "\u{252c}",
                (false, false) => continue,
            };
            if x >= buf.area.x && x < buf.area.right() && y >= buf.area.y && y < buf.area.bottom() {
                buf[(x, y)].set_symbol(glyph).set_style(style);
            }
        }
    }
    for vertical in separators
        .iter()
        .filter(|separator| separator.axis == Axis::Columns)
    {
        let x = vertical.area.x;
        for y in vertical.area.y..vertical.area.bottom() {
            let left = separators.iter().any(|horizontal| {
                horizontal.axis == Axis::Rows
                    && horizontal.area.y == y
                    && horizontal.area.x < x
                    && horizontal.area.right() >= x
            });
            let right = separators.iter().any(|horizontal| {
                horizontal.axis == Axis::Rows
                    && horizontal.area.y == y
                    && horizontal.area.x <= x.saturating_add(1)
                    && horizontal.area.right() > x.saturating_add(1)
            });
            let glyph = match (left, right) {
                (true, true) => "\u{253c}",
                (true, false) => "\u{2524}",
                (false, true) => "\u{251c}",
                (false, false) => continue,
            };
            if x >= buf.area.x && x < buf.area.right() && y >= buf.area.y && y < buf.area.bottom() {
                buf[(x, y)].set_symbol(glyph).set_style(style);
            }
        }
    }
}

fn parse(expression: &str) -> Result<Node, String> {
    let expression = expression.trim();
    if expression.is_empty() {
        return Err("Layout expression is empty.".to_string());
    }
    if expression.len() > MAX_EXPRESSION_BYTES {
        return Err(format!(
            "Layout expressions are limited to {MAX_EXPRESSION_BYTES} bytes."
        ));
    }
    let mut parser = Parser {
        bytes: expression.as_bytes(),
        cursor: 0,
    };
    let tree = parser.parse_node(0)?;
    parser.skip_space();
    if parser.cursor != parser.bytes.len() {
        return Err("Unexpected text at the end of the layout expression.".to_string());
    }
    let mut panels = HashSet::new();
    let mut main_count = 0;
    collect_panels(&tree, &mut panels, &mut main_count)?;
    if main_count != 1 {
        return Err("A layout must contain the main panel exactly once.".to_string());
    }
    if panels.len() > MAX_PANELS {
        return Err(format!("A layout can contain at most {MAX_PANELS} panels."));
    }
    Ok(tree)
}

struct Parser<'a> {
    bytes: &'a [u8],
    cursor: usize,
}

impl Parser<'_> {
    fn parse_node(&mut self, depth: usize) -> Result<Node, String> {
        if depth > MAX_DEPTH {
            return Err(format!("Layout nesting is limited to {MAX_DEPTH} levels."));
        }
        self.skip_space();
        let name = self.identifier()?.to_string();
        let normalized = name.to_ascii_lowercase();
        match normalized.as_str() {
            "columns" | "rows" => {
                self.expect(b'(')?;
                let axis = if normalized == "columns" {
                    Axis::Columns
                } else {
                    Axis::Rows
                };
                let mut children = Vec::new();
                loop {
                    children.push(self.parse_weighted_node(depth + 1)?);
                    self.skip_space();
                    match self.peek() {
                        Some(b',') => self.cursor += 1,
                        Some(b')') => {
                            self.cursor += 1;
                            break;
                        }
                        _ => return Err("Expected ',' or ')' in a split.".to_string()),
                    }
                }
                if children.len() < 2 {
                    return Err(
                        "Each columns(...) or rows(...) split needs at least two panels."
                            .to_string(),
                    );
                }
                Ok(Node::Split { axis, children })
            }
            "main" | "conversation" => Ok(Node::Pane(PanelId::Main)),
            "agent-command-center" | "agent-center" | "acc" => {
                Ok(Node::Pane(PanelId::AgentCommandCenter))
            }
            "command-list" | "commands" | "cl" => Ok(Node::Pane(PanelId::CommandList)),
            "side-session" | "side" => Ok(Node::Pane(PanelId::SideSession)),
            _ if normalized.starts_with("session-") => {
                let value = &name["session-".len()..];
                ThreadId::from_string(value)
                    .map(PanelId::Session)
                    .map(Node::Pane)
                    .map_err(|_| {
                        format!("Invalid session panel id '{name}'. Use session-<thread-id>")
                    })
            }
            _ if normalized.starts_with("empty-") => parse_dynamic_id(&name, "empty-")
                .map(PanelId::Empty)
                .map(Node::Pane),
            _ if normalized.starts_with("terminal-") => parse_dynamic_id(&name, "terminal-")
                .map(PanelId::Terminal)
                .map(Node::Pane),
            _ => Err(format!(
                "Unknown panel or split '{name}'. Use main, agent-command-center, command-list, side-session, session-<thread-id>, empty-<id>, terminal-<id>, columns(...), or rows(...)."
            )),
        }
    }

    fn parse_weighted_node(&mut self, depth: usize) -> Result<WeightedNode, String> {
        let node = self.parse_node(depth)?;
        self.skip_space();
        let weight = if self.peek() == Some(b':') {
            self.cursor += 1;
            self.skip_space();
            let start = self.cursor;
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.cursor += 1;
            }
            if start == self.cursor {
                return Err("A panel weight after ':' must be a positive integer.".to_string());
            }
            let parsed = std::str::from_utf8(&self.bytes[start..self.cursor])
                .ok()
                .and_then(|value| value.parse::<u32>().ok())
                .filter(|value| (1..=1000).contains(value))
                .ok_or_else(|| "PanelId weights must be between 1 and 1000.".to_string())?;
            parsed
        } else {
            1
        };
        Ok(WeightedNode { weight, node })
    }

    fn identifier(&mut self) -> Result<&str, String> {
        let start = self.cursor;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            self.cursor += 1;
        }
        if start == self.cursor {
            return Err("Expected a panel name or columns/rows split.".to_string());
        }
        std::str::from_utf8(&self.bytes[start..self.cursor])
            .map_err(|_| "Layout names must use ASCII characters.".to_string())
    }

    fn expect(&mut self, expected: u8) -> Result<(), String> {
        self.skip_space();
        if self.peek() == Some(expected) {
            self.cursor += 1;
            Ok(())
        } else {
            Err(format!(
                "Expected '{}' in the layout expression.",
                expected as char
            ))
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.cursor).copied()
    }

    fn skip_space(&mut self) {
        while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
            self.cursor += 1;
        }
    }
}

fn parse_dynamic_id(name: &str, prefix: &str) -> Result<u64, String> {
    name[prefix.len()..]
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| {
            format!("Invalid panel id '{name}'. The numeric id must be greater than zero.")
        })
}

fn collect_panels(
    node: &Node,
    panels: &mut HashSet<PanelId>,
    main_count: &mut usize,
) -> Result<(), String> {
    match node {
        Node::Pane(panel) => {
            if *panel == PanelId::Main {
                *main_count += 1;
            }
            if !panels.insert(*panel) {
                return Err(format!(
                    "PanelId '{}' appears more than once.",
                    panel.name()
                ));
            }
        }
        Node::Split { children, .. } => {
            for child in children {
                collect_panels(&child.node, panels, main_count)?;
            }
        }
    }
    Ok(())
}

fn format_node(node: &Node) -> String {
    match node {
        Node::Pane(panel) => panel.name(),
        Node::Split { axis, children } => {
            let name = match axis {
                Axis::Columns => "columns",
                Axis::Rows => "rows",
            };
            let children = children
                .iter()
                .map(|child| {
                    let node = format_node(&child.node);
                    if child.weight == 1 {
                        node
                    } else {
                        format!("{node}:{}", child.weight)
                    }
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("{name}({children})")
        }
    }
}

fn available_panels(
    show_agent_command_center: bool,
    show_command_list: bool,
    show_side_session: bool,
    tree: &Node,
) -> HashSet<PanelId> {
    PanelRegistry::current(
        show_agent_command_center,
        show_command_list,
        show_side_session,
        tree,
    )
    .ids()
}

fn project(
    node: &Node,
    available: &HashSet<PanelId>,
    path: &mut Vec<u16>,
) -> Option<ProjectedNode> {
    match node {
        Node::Pane(panel) => available
            .contains(panel)
            .then_some(ProjectedNode::Pane(*panel)),
        Node::Split { axis, children } => {
            let mut projected_children = Vec::new();
            for (index, child) in children.iter().enumerate() {
                path.push(index.min(u16::MAX as usize) as u16);
                let projected = project(&child.node, available, path);
                path.pop();
                if let Some(node) = projected {
                    projected_children.push(ProjectedChild {
                        original_index: index.min(u16::MAX as usize) as u16,
                        weight: child.weight,
                        node,
                    });
                }
            }
            match projected_children.len() {
                0 => None,
                1 => projected_children.pop().map(|child| child.node),
                _ => Some(ProjectedNode::Split {
                    axis: *axis,
                    path: path.clone(),
                    children: projected_children,
                }),
            }
        }
    }
}

fn projected_weighted_children(children: &[ProjectedChild]) -> Vec<WeightedNode> {
    children
        .iter()
        .map(|child| WeightedNode {
            weight: child.weight,
            node: child.node.as_node(),
        })
        .collect()
}

fn solve_projected(
    node: &ProjectedNode,
    area: Rect,
    resolved: &mut ResolvedLayout,
    registry: &PanelRegistry,
) {
    match node {
        ProjectedNode::Pane(panel) => {
            if let Some(instance) = registry.instance(*panel) {
                resolved.panels.push(PanelPlacement {
                    panel: instance,
                    area,
                });
            }
        }
        ProjectedNode::Split {
            axis,
            path,
            children,
        } => {
            let extent = match axis {
                Axis::Columns => area.width,
                Axis::Rows => area.height,
            };
            let weighted = projected_weighted_children(children);
            let divider_count = children.len().saturating_sub(1) as u16;
            let sizes = allocate(extent.saturating_sub(divider_count), &weighted, *axis);
            let mut offset = 0u16;
            for (index, (child, size)) in children.iter().zip(sizes).enumerate() {
                let child_area = match axis {
                    Axis::Columns => {
                        Rect::new(area.x.saturating_add(offset), area.y, size, area.height)
                    }
                    Axis::Rows => {
                        Rect::new(area.x, area.y.saturating_add(offset), area.width, size)
                    }
                };
                solve_projected(&child.node, child_area, resolved, registry);
                offset = offset.saturating_add(size);
                if index + 1 < children.len() {
                    let divider = match axis {
                        Axis::Columns => {
                            Rect::new(area.x.saturating_add(offset), area.y, 1, area.height)
                        }
                        Axis::Rows => {
                            Rect::new(area.x, area.y.saturating_add(offset), area.width, 1)
                        }
                    };
                    if divider.x < area.right() && divider.y < area.bottom() {
                        let mut split_path = [0; MAX_DEPTH];
                        for (destination, source) in split_path.iter_mut().zip(path.iter()) {
                            *destination = *source;
                        }
                        resolved.separators.push(Separator {
                            axis: *axis,
                            area: divider,
                            split_path,
                            path_len: path.len().min(MAX_DEPTH) as u8,
                            first_child_index: children[index].original_index,
                            second_child_index: children[index + 1].original_index,
                        });
                    }
                    offset = offset.saturating_add(1);
                }
            }
        }
    }
}

fn projected_split_at_path<'a>(
    node: &'a ProjectedNode,
    area: Rect,
    target_path: &[u16],
) -> Option<(Axis, Rect, &'a [ProjectedChild])> {
    let ProjectedNode::Split {
        axis,
        path,
        children,
    } = node
    else {
        return None;
    };
    if path.as_slice() == target_path {
        return Some((*axis, area, children));
    }
    let extent = match axis {
        Axis::Columns => area.width,
        Axis::Rows => area.height,
    };
    let weighted = projected_weighted_children(children);
    let divider_count = children.len().saturating_sub(1) as u16;
    let sizes = allocate(extent.saturating_sub(divider_count), &weighted, *axis);
    let mut offset = 0u16;
    for (index, (child, size)) in children.iter().zip(sizes).enumerate() {
        let child_area = match axis {
            Axis::Columns => Rect::new(area.x.saturating_add(offset), area.y, size, area.height),
            Axis::Rows => Rect::new(area.x, area.y.saturating_add(offset), area.width, size),
        };
        if let Some(found) = projected_split_at_path(&child.node, child_area, target_path) {
            return Some(found);
        }
        offset = offset.saturating_add(size);
        if index + 1 < children.len() {
            offset = offset.saturating_add(1);
        }
    }
    None
}

fn node_at_path_mut<'a>(node: &'a mut Node, path: &[u16]) -> Option<&'a mut Node> {
    let mut current = node;
    for index in path {
        let Node::Split { children, .. } = current else {
            return None;
        };
        current = &mut children.get_mut(usize::from(*index))?.node;
    }
    Some(current)
}

fn allocate(extent: u16, children: &[WeightedNode], axis: Axis) -> Vec<u16> {
    let mut remaining = usize::from(extent);
    let mut pending = (0..children.len()).collect::<Vec<_>>();
    let mut sizes = vec![0usize; children.len()];
    while !pending.is_empty() {
        let weights = pending
            .iter()
            .map(|&index| children[index].weight)
            .collect::<Vec<_>>();
        let shares = proportional_shares(remaining, &weights);
        let too_small = pending.iter().enumerate().find_map(|(position, &index)| {
            let minimum = minimum_extent(&children[index].node, axis);
            (shares[position] < minimum && minimum <= remaining)
                .then_some((position, index, minimum))
        });
        let Some((position, index, minimum)) = too_small else {
            for (position, &index) in pending.iter().enumerate() {
                sizes[index] = shares[position];
            }
            break;
        };
        sizes[index] = minimum;
        remaining = remaining.saturating_sub(minimum);
        pending.remove(position);
    }
    sizes
        .into_iter()
        .map(|size| size.min(usize::from(u16::MAX)) as u16)
        .collect()
}

fn proportional_shares(total: usize, weights: &[u32]) -> Vec<usize> {
    if weights.is_empty() {
        return Vec::new();
    }
    let weight_total = weights
        .iter()
        .map(|weight| u64::from(*weight))
        .sum::<u64>()
        .max(1);
    let mut shares = Vec::with_capacity(weights.len());
    let mut remainders = Vec::with_capacity(weights.len());
    let mut assigned = 0usize;
    for weight in weights {
        let product = (total as u64) * u64::from(*weight);
        let share = (product / weight_total) as usize;
        shares.push(share);
        remainders.push(product % weight_total);
        assigned += share;
    }
    let mut leftovers = total.saturating_sub(assigned);
    while leftovers > 0 {
        let next = remainders
            .iter()
            .enumerate()
            .max_by_key(|(index, remainder)| (**remainder, std::cmp::Reverse(*index)))
            .map(|(index, _)| index)
            .unwrap_or(0);
        shares[next] += 1;
        remainders[next] = 0;
        leftovers -= 1;
    }
    shares
}

fn minimum_extent(node: &Node, axis: Axis) -> usize {
    match node {
        Node::Pane(panel) => match (panel, axis) {
            (PanelId::Main, Axis::Columns) => 32,
            (PanelId::AgentCommandCenter, Axis::Columns) => 12,
            (PanelId::CommandList, Axis::Columns) | (PanelId::SideSession, Axis::Columns) => 20,
            (PanelId::Session(_) | PanelId::Empty(_) | PanelId::Terminal(_), Axis::Columns) => 16,
            (_, Axis::Rows) => 3,
        },
        Node::Split {
            axis: split_axis,
            children,
        } if *split_axis == axis => {
            children
                .iter()
                .map(|child| minimum_extent(&child.node, axis))
                .sum::<usize>()
                + children.len().saturating_sub(1)
        }
        Node::Split { children, .. } => children
            .iter()
            .map(|child| minimum_extent(&child.node, axis))
            .max()
            .unwrap_or(1),
    }
}

pub(crate) fn panel_ids(expression: &str) -> Result<Vec<PanelId>, String> {
    let expression = expression.trim();
    let expression = expression.strip_prefix("v1:").unwrap_or(expression);
    parse(expression).map(|tree| panels_in_tree(&tree))
}

pub(crate) fn arrange_panel(
    expression: &str,
    source: PanelId,
    target: PanelId,
    placement: DropPlacement,
) -> Result<Option<String>, String> {
    let expression = expression.trim();
    let expression = expression.strip_prefix("v1:").unwrap_or(expression);
    let mut tree = parse(expression)?;
    if !place_panel(&mut tree, source, target, placement) {
        return Ok(None);
    }
    normalize(&format_node(&tree)).map(Some)
}

/// Build a nested layout expression that approximates the currently painted rectangular panels.
/// This is used when the synthesized default layout first becomes a saved, user-arranged layout.
pub(crate) fn expression_from_rects(panels: &[(PanelId, Rect)]) -> Result<String, String> {
    let panels = panels
        .iter()
        .copied()
        .filter(|(_, area)| !area.is_empty())
        .collect::<Vec<_>>();
    if panels.is_empty() {
        return Err("Cannot create a panel layout from an empty screen.".to_string());
    }
    if panels.len() > MAX_PANELS {
        return Err(format!("A layout can contain at most {MAX_PANELS} panels."));
    }
    let tree = node_from_rects(&panels, 0).ok_or_else(|| {
        "The current panel geometry cannot be represented as nested rows and columns.".to_string()
    })?;
    normalize(&format_node(&tree))
}

fn node_from_rects(panels: &[(PanelId, Rect)], depth: usize) -> Option<Node> {
    if depth > MAX_DEPTH || panels.is_empty() {
        return None;
    }
    if panels.len() == 1 {
        return Some(Node::Pane(panels[0].0));
    }

    for axis in [Axis::Columns, Axis::Rows] {
        let mut boundaries = panels
            .iter()
            .flat_map(|(_, area)| match axis {
                Axis::Columns => vec![area.x, area.right()],
                Axis::Rows => vec![area.y, area.bottom()],
            })
            .collect::<Vec<_>>();
        boundaries.sort_unstable();
        boundaries.dedup();

        for boundary in boundaries {
            let mut before = Vec::new();
            let mut after = Vec::new();
            let mut crosses = false;
            for &(panel, area) in panels {
                let (start, end) = match axis {
                    Axis::Columns => (area.x, area.right()),
                    Axis::Rows => (area.y, area.bottom()),
                };
                if end <= boundary {
                    before.push((panel, area));
                } else if start >= boundary {
                    after.push((panel, area));
                } else {
                    crosses = true;
                    break;
                }
            }
            if crosses || before.is_empty() || after.is_empty() {
                continue;
            }
            let Some(before_node) = node_from_rects(&before, depth + 1) else {
                continue;
            };
            let Some(after_node) = node_from_rects(&after, depth + 1) else {
                continue;
            };
            let before_extent = group_extent(&before, axis);
            let after_extent = group_extent(&after, axis);
            let maximum = before_extent.max(after_extent).max(1);
            let weight = |extent: u16| {
                (u32::from(extent).saturating_mul(1000) / u32::from(maximum)).clamp(1, 1000)
            };
            return Some(Node::Split {
                axis,
                children: vec![
                    WeightedNode {
                        weight: weight(before_extent),
                        node: before_node,
                    },
                    WeightedNode {
                        weight: weight(after_extent),
                        node: after_node,
                    },
                ],
            });
        }
    }
    None
}

fn group_extent(panels: &[(PanelId, Rect)], axis: Axis) -> u16 {
    let (start, end) = panels
        .iter()
        .fold((u16::MAX, 0), |(start, end), (_, area)| {
            let (panel_start, panel_end) = match axis {
                Axis::Columns => (area.x, area.right()),
                Axis::Rows => (area.y, area.bottom()),
            };
            (start.min(panel_start), end.max(panel_end))
        });
    end.saturating_sub(start)
}

fn panels_in_tree(node: &Node) -> Vec<PanelId> {
    fn visit(node: &Node, panels: &mut Vec<PanelId>) {
        match node {
            Node::Pane(panel) => panels.push(*panel),
            Node::Split { children, .. } => {
                for child in children {
                    visit(&child.node, panels);
                }
            }
        }
    }
    let mut panels = Vec::new();
    visit(node, &mut panels);
    panels
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NewPanelKind {
    Empty,
    Terminal,
    Session(ThreadId),
}

pub(crate) fn append_panel(expression: Option<&str>, kind: NewPanelKind) -> Result<String, String> {
    let base = expression
        .map(str::trim)
        .map(|value| value.strip_prefix("v1:").unwrap_or(value))
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_LAYOUT_EXPRESSION);
    let mut tree = parse(base)?;
    let existing = panels_in_tree(&tree);
    if existing.len() >= MAX_PANELS {
        return Err(format!("A layout can contain at most {MAX_PANELS} panels."));
    }
    let panel = match kind {
        NewPanelKind::Empty => PanelId::Empty(
            existing
                .iter()
                .filter_map(|panel| match panel {
                    PanelId::Empty(id) => Some(*id),
                    _ => None,
                })
                .max()
                .unwrap_or(0)
                .saturating_add(1),
        ),
        NewPanelKind::Terminal => PanelId::Terminal(
            existing
                .iter()
                .filter_map(|panel| match panel {
                    PanelId::Terminal(id) => Some(*id),
                    _ => None,
                })
                .max()
                .unwrap_or(0)
                .saturating_add(1),
        ),
        NewPanelKind::Session(thread_id) => {
            if existing.contains(&PanelId::Session(thread_id)) {
                return Err(format!("Session {thread_id} already has a panel."));
            }
            PanelId::Session(thread_id)
        }
    };
    tree = Node::Split {
        axis: Axis::Columns,
        children: vec![
            WeightedNode {
                weight: 1,
                node: tree,
            },
            WeightedNode {
                weight: 1,
                node: Node::Pane(panel),
            },
        ],
    };
    normalize(&format_node(&tree))
}

const DEFAULT_LAYOUT_EXPRESSION: &str = "columns(agent-command-center,main,command-list)";
const SIDE_SESSION_LAYOUT_EXPRESSION: &str =
    "columns(agent-command-center,rows(main,side-session),command-list)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DropPlacement {
    Left,
    Right,
    Top,
    Bottom,
    Swap,
}

impl DropPlacement {
    fn label(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "above",
            Self::Bottom => "below",
            Self::Swap => "swap",
        }
    }
}

#[derive(Clone)]
struct DividerDrag {
    tree: Node,
    area: Rect,
    separator: Separator,
    origin: u16,
}

pub(crate) struct PanelLayoutEditor {
    tree: Node,
    done: bool,
    result: Option<String>,
    selected: PanelId,
    dragging: Option<PanelId>,
    divider_drag: Option<DividerDrag>,
    drop_hint: Option<(PanelId, DropPlacement)>,
    preview_area: Rect,
    palette_area: Rect,
    pane_areas: HashMap<PanelId, Rect>,
    palette_areas: HashMap<PanelId, Rect>,
    separators: Vec<Separator>,
    buttons: [Rect; 3],
}

impl PanelLayoutEditor {
    pub(crate) fn new(expression: Option<&str>, include_side_session: bool) -> Self {
        let fallback = if include_side_session {
            SIDE_SESSION_LAYOUT_EXPRESSION
        } else {
            DEFAULT_LAYOUT_EXPRESSION
        };
        let expression = expression
            .map(str::trim)
            .map(|value| value.strip_prefix("v1:").unwrap_or(value))
            .filter(|value| !value.is_empty())
            .unwrap_or(fallback);
        let tree = parse(expression)
            .or_else(|_| parse(fallback))
            .expect("built-in panel layouts are valid");
        Self {
            tree,
            done: false,
            result: None,
            selected: PanelId::Main,
            dragging: None,
            divider_drag: None,
            drop_hint: None,
            preview_area: Rect::default(),
            palette_area: Rect::default(),
            pane_areas: HashMap::new(),
            palette_areas: HashMap::new(),
            separators: Vec::new(),
            buttons: [Rect::default(); 3],
        }
    }

    pub(crate) fn is_done(&self) -> bool {
        self.done
    }

    pub(crate) fn take_result(&mut self) -> Option<String> {
        self.result.take()
    }

    fn apply_resolved_layout(&mut self, layout: ResolvedLayout) {
        self.pane_areas = layout
            .panels
            .iter()
            .map(|placement| (placement.panel.id, placement.area))
            .collect();
        self.separators = layout.separators;
    }

    pub(crate) fn handle_event(
        &mut self,
        tui: &mut crate::tui::Tui,
        event: crate::tui::TuiEvent,
    ) -> std::io::Result<()> {
        match event {
            crate::tui::TuiEvent::Key(key) => self.handle_key(key),
            crate::tui::TuiEvent::Mouse(mouse) => {
                self.handle_mouse(mouse.kind, mouse.column, mouse.row);
            }
            crate::tui::TuiEvent::Draw
            | crate::tui::TuiEvent::Resume
            | crate::tui::TuiEvent::Resize(_)
            | crate::tui::TuiEvent::FocusGained => {
                tui.draw(u16::MAX, |frame| self.render(frame.area(), frame.buffer))?;
            }
            crate::tui::TuiEvent::FocusLost => {
                self.dragging = None;
                self.divider_drag = None;
                self.drop_hint = None;
            }
            crate::tui::TuiEvent::Paste(_) => {}
        }
        tui.frame_requester().schedule_frame();
        Ok(())
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer) {
        Clear.render(area, buf);
        let outer = Block::bordered()
            .title(" Mikodex panel layout editor ")
            .border_style(Style::default().fg(Color::Cyan));
        let inner = outer.inner(area);
        outer.render(area, buf);
        if inner.width < 30 || inner.height < 8 {
            Paragraph::new("Enlarge the terminal to edit panel layouts.").render(inner, buf);
            return;
        }

        let sections = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(2),
                Constraint::Min(4),
                Constraint::Length(3),
            ])
            .split(inner);
        Paragraph::new(vec![
            Line::from("Drag pane headers toward an edge to split; center drop swaps panes."),
            Line::from("Drag dividers to resize. Tab/arrows select and move; Enter saves; Esc cancels; R resets."),
        ])
        .render(sections[0], buf);
        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(74), Constraint::Percentage(26)])
            .split(sections[1]);

        let preview_block = Block::bordered()
            .title(" Preview ")
            .border_style(Style::default().fg(Color::DarkGray));
        self.preview_area = preview_block.inner(columns[0]);
        preview_block.render(columns[0], buf);
        let palette_block = Block::bordered()
            .title(" Unplaced panes ")
            .border_style(Style::default().fg(Color::DarkGray));
        let palette_inner = palette_block.inner(columns[1]);
        palette_block.render(columns[1], buf);
        self.palette_area = columns[1];
        self.palette_areas.clear();

        let layout = resolve(
            &format_node(&self.tree),
            self.preview_area,
            true,
            true,
            true,
        )
        .unwrap_or_default();
        self.apply_resolved_layout(layout);
        for panel in panels_in_tree(&self.tree) {
            let pane = self.pane_areas.get(&panel).copied().unwrap_or_default();
            if pane.is_empty() {
                continue;
            }
            let drop_placement = self
                .drop_hint
                .filter(|(target, _)| *target == panel)
                .map(|(_, placement)| placement);
            let color = if drop_placement.is_some() {
                Color::Green
            } else if self.selected == panel {
                Color::Yellow
            } else {
                Color::White
            };
            let title = drop_placement.map_or_else(
                || format!(" {} ", panel.label()),
                |placement| format!(" {} ? drop {} ", panel.label(), placement.label()),
            );
            Paragraph::new(panel.label())
                .block(
                    Block::bordered()
                        .title(title)
                        .border_style(Style::default().fg(color)),
                )
                .style(if self.selected == panel {
                    Style::default().add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                })
                .render(pane, buf);
        }
        draw_separators(buf, &self.separators, Style::default().fg(Color::DarkGray));

        let unplaced = PanelId::ALL
            .into_iter()
            .filter(|panel| !contains_panel(&self.tree, *panel))
            .collect::<Vec<_>>();
        if unplaced.is_empty() {
            Paragraph::new("Drag a pane here or select one and press Delete to remove it.")
                .render(palette_inner, buf);
        } else {
            Paragraph::new("Drag into preview to add.").render(
                Rect::new(
                    palette_inner.x,
                    palette_inner.y,
                    palette_inner.width,
                    1.min(palette_inner.height),
                ),
                buf,
            );
            let list_area = Rect::new(
                palette_inner.x,
                palette_inner.y.saturating_add(1),
                palette_inner.width,
                palette_inner.height.saturating_sub(1),
            );
            let slots = Layout::default()
                .direction(Direction::Vertical)
                .constraints(vec![Constraint::Length(4); unplaced.len()])
                .split(list_area);
            for (panel, slot) in unplaced.into_iter().zip(slots.iter()) {
                let slot = *slot;
                self.palette_areas.insert(panel, slot);
                let color = if self.selected == panel {
                    Color::Yellow
                } else {
                    Color::DarkGray
                };
                Block::bordered()
                    .title(format!(" + {} ", panel.label()))
                    .border_style(Style::default().fg(color))
                    .render(slot, buf);
            }
        }
        self.render_buttons(sections[2], buf);
    }

    fn render_buttons(&mut self, area: Rect, buf: &mut Buffer) {
        let slots = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(14),
                Constraint::Length(14),
                Constraint::Length(18),
                Constraint::Min(0),
            ])
            .split(area);
        self.buttons = [slots[0], slots[1], slots[2]];
        for (slot, label, color) in [
            (slots[0], " Save ", Color::Green),
            (slots[1], " Cancel ", Color::White),
            (slots[2], " Reset to default ", Color::Red),
        ] {
            Paragraph::new(label)
                .block(Block::bordered().border_style(Style::default().fg(color)))
                .style(Style::default().add_modifier(Modifier::BOLD))
                .render(slot, buf);
        }
    }

    fn handle_key(&mut self, key: crossterm::event::KeyEvent) {
        if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
            return;
        }
        match key.code {
            KeyCode::Esc => self.cancel(),
            KeyCode::Enter => self.save(),
            KeyCode::Char('r') | KeyCode::Char('R') => self.reset(),
            KeyCode::Delete | KeyCode::Backspace => {
                remove_panel(&mut self.tree, self.selected);
            }
            KeyCode::Tab => self.cycle_selection(true),
            KeyCode::BackTab => self.cycle_selection(false),
            KeyCode::Left => self.move_selected(DropPlacement::Left),
            KeyCode::Right => self.move_selected(DropPlacement::Right),
            KeyCode::Up => self.move_selected(DropPlacement::Top),
            KeyCode::Down => self.move_selected(DropPlacement::Bottom),
            _ => {}
        }
    }

    fn handle_mouse(&mut self, kind: MouseEventKind, x: u16, y: u16) {
        match kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if contains_point(self.buttons[0], x, y) {
                    self.save();
                    return;
                }
                if contains_point(self.buttons[1], x, y) {
                    self.cancel();
                    return;
                }
                if contains_point(self.buttons[2], x, y) {
                    self.reset();
                    return;
                }
                if let Some(separator) = self.separator_at(x, y) {
                    self.divider_drag = Some(DividerDrag {
                        tree: self.tree.clone(),
                        area: self.preview_area,
                        separator,
                        origin: if separator.axis == Axis::Columns {
                            x
                        } else {
                            y
                        },
                    });
                    return;
                }
                if let Some(panel) = self.panel_at(x, y) {
                    self.selected = panel;
                    self.dragging = Some(panel);
                } else if let Some(panel) = self.palette_panel_at(x, y) {
                    self.selected = panel;
                    self.dragging = Some(panel);
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(drag) = self.divider_drag.clone() {
                    self.resize_from_drag(&drag, x, y);
                } else if let Some(source) = self.dragging {
                    self.drop_hint = self.panel_at(x, y).and_then(|target| {
                        (target != source).then(|| {
                            (
                                target,
                                drop_placement(
                                    self.pane_areas.get(&target).copied().unwrap_or_default(),
                                    x,
                                    y,
                                ),
                            )
                        })
                    });
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some(drag) = self.divider_drag.take() {
                    self.resize_from_drag(&drag, x, y);
                } else if let Some(source) = self.dragging.take() {
                    if let Some(target) = self.panel_at(x, y) {
                        if target != source {
                            let placement = drop_placement(
                                self.pane_areas.get(&target).copied().unwrap_or_default(),
                                x,
                                y,
                            );
                            place_panel(&mut self.tree, source, target, placement);
                        }
                    } else if contains_point(self.palette_area, x, y) {
                        remove_panel(&mut self.tree, source);
                    }
                }
                self.drop_hint = None;
            }
            _ => {}
        }
    }

    fn resize_from_drag(&mut self, drag: &DividerDrag, x: u16, y: u16) {
        let coordinate = if drag.separator.axis == Axis::Columns {
            x
        } else {
            y
        };
        let delta = i32::from(coordinate) - i32::from(drag.origin);
        let mut tree = drag.tree.clone();
        if resize_divider(&mut tree, drag.area, drag.separator, delta) {
            self.tree = tree;
        }
    }

    fn panel_at(&self, x: u16, y: u16) -> Option<PanelId> {
        panels_in_tree(&self.tree).into_iter().find(|panel| {
            self.pane_areas
                .get(panel)
                .is_some_and(|area| contains_point(*area, x, y))
        })
    }

    fn palette_panel_at(&self, x: u16, y: u16) -> Option<PanelId> {
        PanelId::ALL.into_iter().find(|panel| {
            self.palette_areas
                .get(panel)
                .is_some_and(|area| contains_point(*area, x, y))
        })
    }

    fn separator_at(&self, x: u16, y: u16) -> Option<Separator> {
        self.separators
            .iter()
            .copied()
            .find(|separator| contains_point(separator.area, x, y))
    }

    fn save(&mut self) {
        if let Ok(layout) = normalize(&format_node(&self.tree)) {
            self.result = Some(layout);
            self.done = true;
        }
    }

    fn cancel(&mut self) {
        self.result = None;
        self.done = true;
    }

    fn reset(&mut self) {
        self.result = Some(String::new());
        self.done = true;
    }

    fn cycle_selection(&mut self, forward: bool) {
        let mut panels = PanelId::ALL.to_vec();
        for panel in panels_in_tree(&self.tree) {
            if !panels.contains(&panel) {
                panels.push(panel);
            }
        }
        let index = panels
            .iter()
            .position(|panel| *panel == self.selected)
            .unwrap_or(0);
        self.selected = panels[if forward {
            (index + 1) % panels.len()
        } else {
            (index + panels.len() - 1) % panels.len()
        }];
    }

    fn move_selected(&mut self, placement: DropPlacement) {
        if !contains_panel(&self.tree, self.selected) {
            if let Some(target) = panels_in_tree(&self.tree).into_iter().next() {
                place_panel(&mut self.tree, self.selected, target, placement);
            }
            return;
        }
        let current = self
            .pane_areas
            .get(&self.selected)
            .copied()
            .unwrap_or_default();
        let center = (
            i32::from(current.x) + i32::from(current.width) / 2,
            i32::from(current.y) + i32::from(current.height) / 2,
        );
        let target = panels_in_tree(&self.tree)
            .into_iter()
            .filter(|panel| *panel != self.selected)
            .filter_map(|panel| {
                let area = self.pane_areas.get(&panel).copied().unwrap_or_default();
                if area.is_empty() {
                    return None;
                }
                let point = (
                    i32::from(area.x) + i32::from(area.width) / 2,
                    i32::from(area.y) + i32::from(area.height) / 2,
                );
                let in_direction = match placement {
                    DropPlacement::Left => point.0 < center.0,
                    DropPlacement::Right => point.0 > center.0,
                    DropPlacement::Top => point.1 < center.1,
                    DropPlacement::Bottom => point.1 > center.1,
                    DropPlacement::Swap => false,
                };
                in_direction.then_some((
                    panel,
                    (point.0 - center.0).abs() + (point.1 - center.1).abs(),
                ))
            })
            .min_by_key(|(_, distance)| *distance)
            .map(|(panel, _)| panel);
        if let Some(target) = target {
            place_panel(&mut self.tree, self.selected, target, placement);
        }
    }
}

fn contains_point(area: Rect, x: u16, y: u16) -> bool {
    !area.is_empty() && x >= area.x && x < area.right() && y >= area.y && y < area.bottom()
}

pub(crate) fn drop_placement(area: Rect, x: u16, y: u16) -> DropPlacement {
    if area.is_empty() {
        return DropPlacement::Right;
    }
    let local_x = x.saturating_sub(area.x);
    let local_y = y.saturating_sub(area.y);
    let edge_x = local_x.min(area.width.saturating_sub(1).saturating_sub(local_x));
    let edge_y = local_y.min(area.height.saturating_sub(1).saturating_sub(local_y));
    let horizontal = u32::from(edge_x) * 4 < u32::from(area.width)
        && u32::from(edge_x) * u32::from(area.height) <= u32::from(edge_y) * u32::from(area.width);
    let vertical = u32::from(edge_y) * 4 < u32::from(area.height);
    if horizontal {
        if local_x < area.width / 2 {
            DropPlacement::Left
        } else {
            DropPlacement::Right
        }
    } else if vertical {
        if local_y < area.height / 2 {
            DropPlacement::Top
        } else {
            DropPlacement::Bottom
        }
    } else {
        DropPlacement::Swap
    }
}

fn contains_panel(node: &Node, panel: PanelId) -> bool {
    match node {
        Node::Pane(found) => *found == panel,
        Node::Split { children, .. } => children
            .iter()
            .any(|child| contains_panel(&child.node, panel)),
    }
}

fn without_panel(node: Node, panel: PanelId) -> Option<Node> {
    match node {
        Node::Pane(found) => (found != panel).then_some(Node::Pane(found)),
        Node::Split { axis, children } => {
            let children = children
                .into_iter()
                .filter_map(|child| {
                    without_panel(child.node, panel).map(|node| WeightedNode {
                        weight: child.weight,
                        node,
                    })
                })
                .collect::<Vec<_>>();
            match children.len() {
                0 => None,
                1 => children.into_iter().next().map(|child| child.node),
                _ => Some(Node::Split { axis, children }),
            }
        }
    }
}

fn remove_panel(node: &mut Node, panel: PanelId) -> bool {
    if panel == PanelId::Main || !contains_panel(node, panel) {
        return false;
    }
    let Some(updated) = without_panel(node.clone(), panel) else {
        return false;
    };
    *node = updated;
    true
}

fn place_panel(
    node: &mut Node,
    source: PanelId,
    target: PanelId,
    placement: DropPlacement,
) -> bool {
    if source == target || !contains_panel(node, target) {
        return false;
    }
    let placed = contains_panel(node, source);
    if placement == DropPlacement::Swap && placed {
        swap_panel_nodes(node, source, target);
        return true;
    }
    let mut base = if placed {
        let Some(base) = without_panel(node.clone(), source) else {
            return false;
        };
        base
    } else {
        node.clone()
    };
    let placement = if placement == DropPlacement::Swap {
        DropPlacement::Right
    } else {
        placement
    };
    if !replace_target(&mut base, target, source, placement) || parse(&format_node(&base)).is_err()
    {
        return false;
    }
    *node = base;
    true
}

fn swap_panel_nodes(node: &mut Node, first: PanelId, second: PanelId) {
    match node {
        Node::Pane(panel) => {
            if *panel == first {
                *panel = second;
            } else if *panel == second {
                *panel = first;
            }
        }
        Node::Split { children, .. } => {
            for child in children {
                swap_panel_nodes(&mut child.node, first, second);
            }
        }
    }
}

fn replace_target(
    node: &mut Node,
    target: PanelId,
    source: PanelId,
    placement: DropPlacement,
) -> bool {
    match node {
        Node::Pane(panel) if *panel == target => {
            let (axis, source_first) = match placement {
                DropPlacement::Left => (Axis::Columns, true),
                DropPlacement::Right | DropPlacement::Swap => (Axis::Columns, false),
                DropPlacement::Top => (Axis::Rows, true),
                DropPlacement::Bottom => (Axis::Rows, false),
            };
            let children = if source_first {
                vec![
                    WeightedNode {
                        weight: 1,
                        node: Node::Pane(source),
                    },
                    WeightedNode {
                        weight: 1,
                        node: Node::Pane(target),
                    },
                ]
            } else {
                vec![
                    WeightedNode {
                        weight: 1,
                        node: Node::Pane(target),
                    },
                    WeightedNode {
                        weight: 1,
                        node: Node::Pane(source),
                    },
                ]
            };
            *node = Node::Split { axis, children };
            true
        }
        Node::Pane(_) => false,
        Node::Split { children, .. } => children
            .iter_mut()
            .any(|child| replace_target(&mut child.node, target, source, placement)),
    }
}

fn resize_divider(node: &mut Node, area: Rect, target: Separator, delta: i32) -> bool {
    let Node::Split { axis, children } = node else {
        return false;
    };
    let extent = if *axis == Axis::Columns {
        area.width
    } else {
        area.height
    };
    let count = children.len().saturating_sub(1) as u16;
    let sizes = allocate(extent.saturating_sub(count), children, *axis);
    let mut offset = 0u16;
    for index in 0..children.len() {
        let size = sizes[index];
        let child_area = if *axis == Axis::Columns {
            Rect::new(area.x.saturating_add(offset), area.y, size, area.height)
        } else {
            Rect::new(area.x, area.y.saturating_add(offset), area.width, size)
        };
        if index + 1 < children.len() {
            let separator_area = if *axis == Axis::Columns {
                Rect::new(
                    area.x.saturating_add(offset).saturating_add(size),
                    area.y,
                    1,
                    area.height,
                )
            } else {
                Rect::new(
                    area.x,
                    area.y.saturating_add(offset).saturating_add(size),
                    area.width,
                    1,
                )
            };
            if *axis == target.axis && separator_area == target.area {
                let pair_total = usize::from(sizes[index]) + usize::from(sizes[index + 1]);
                let min_first = minimum_extent(&children[index].node, *axis);
                let min_second = minimum_extent(&children[index + 1].node, *axis);
                if min_first + min_second > pair_total {
                    return false;
                }
                let first = (i32::from(sizes[index]) + delta).clamp(
                    min_first as i32,
                    pair_total.saturating_sub(min_second) as i32,
                ) as usize;
                let mut resized = sizes
                    .iter()
                    .map(|size| usize::from(*size))
                    .collect::<Vec<_>>();
                resized[index] = first;
                resized[index + 1] = pair_total - first;
                let max = resized.iter().copied().max().unwrap_or(1).max(1) as u64;
                for (child, size) in children.iter_mut().zip(resized) {
                    child.weight =
                        ((size.saturating_mul(1000) as u64 + max / 2) / max).clamp(1, 1000) as u32;
                }
                return true;
            }
        }
        if resize_divider(&mut children[index].node, child_area, target, delta) {
            return true;
        }
        offset = offset.saturating_add(size);
        if index + 1 < children.len() {
            offset = offset.saturating_add(1);
        }
    }
    false
}

#[cfg(test)]
mod mikodex_panel_layout_tests {
    use super::*;
    use ratatui::style::Style;

    #[test]
    fn mikodex_panel_layout_normalizes_versioned_nested_expressions() {
        let expression = "columns(acc:1, rows(main:2, side:1):3, cl:1)";
        let normalized = normalize(expression).expect("valid nested layout");
        assert_eq!(
            normalized,
            "v1:columns(agent-command-center,rows(main:2,side-session):3,command-list)"
        );
        assert_eq!(
            normalize(&normalized).expect("versioned expression is accepted"),
            normalized
        );
    }

    #[test]
    fn mikodex_panel_layout_rejects_invalid_panel_trees_and_weights() {
        for expression in [
            "columns(agent-command-center,command-list)",
            "columns(main,main)",
            "columns(main:0,command-list)",
            "columns(main:1001,command-list)",
            "columns(main,unknown-panel)",
        ] {
            assert!(normalize(expression).is_err(), "accepted {expression}");
        }
    }

    #[test]
    fn mikodex_panel_layout_resolves_nested_axes_and_relative_sizes() {
        let area = Rect::new(0, 0, 101, 41);
        let layout = resolve(
            "v1:columns(agent-command-center,rows(main:2,side-session):3,command-list)",
            area,
            true,
            true,
            true,
        )
        .expect("valid layout");

        assert_eq!(
            layout.area(PanelId::AgentCommandCenter),
            Rect::new(0, 0, 20, 41)
        );
        assert_eq!(layout.area(PanelId::Main), Rect::new(21, 0, 59, 27));
        assert_eq!(layout.area(PanelId::SideSession), Rect::new(21, 28, 59, 13));
        assert_eq!(layout.area(PanelId::CommandList), Rect::new(81, 0, 20, 41));
        assert_eq!(layout.separators.len(), 3);
    }

    #[test]
    fn mikodex_panel_layout_prunes_unavailable_panels_and_restores_them() {
        let area = Rect::new(0, 0, 80, 20);
        let expression = "columns(agent-command-center,rows(main,side-session),command-list)";
        let collapsed = resolve(expression, area, false, true, false).expect("valid layout");
        assert_eq!(collapsed.area(PanelId::AgentCommandCenter), Rect::default());
        assert_eq!(collapsed.area(PanelId::SideSession), Rect::default());
        assert_eq!(collapsed.area(PanelId::Main), Rect::new(0, 0, 40, 20));
        assert_eq!(
            collapsed.area(PanelId::CommandList),
            Rect::new(41, 0, 39, 20)
        );
        assert_eq!(collapsed.separators.len(), 1);

        let restored = resolve(expression, area, true, true, true).expect("valid layout");
        assert!(!restored.area(PanelId::AgentCommandCenter).is_empty());
        assert!(!restored.area(PanelId::SideSession).is_empty());
        assert!(!restored.area(PanelId::CommandList).is_empty());
    }

    #[test]
    fn mikodex_live_layout_materializes_current_nested_panel_geometry() {
        let panels = [
            (PanelId::AgentCommandCenter, Rect::new(0, 0, 20, 41)),
            (PanelId::Main, Rect::new(21, 0, 59, 27)),
            (PanelId::SideSession, Rect::new(21, 28, 59, 13)),
            (PanelId::CommandList, Rect::new(81, 0, 20, 41)),
        ];
        let expression = expression_from_rects(&panels).expect("representable panel geometry");
        let resolved = resolve(&expression, Rect::new(0, 0, 101, 41), true, true, true)
            .expect("materialized layout resolves");
        for (panel, area) in panels {
            assert_eq!(resolved.area(panel), area, "{panel:?}");
        }
    }

    #[test]
    fn mikodex_live_layout_drop_splits_edges_and_swaps_centers() {
        let expression = "columns(main,terminal-7)";
        assert_eq!(
            arrange_panel(
                expression,
                PanelId::Terminal(7),
                PanelId::Main,
                DropPlacement::Top,
            )
            .expect("edge drop is valid"),
            Some("v1:rows(terminal-7,main)".to_string())
        );
        assert_eq!(
            arrange_panel(
                expression,
                PanelId::Terminal(7),
                PanelId::Main,
                DropPlacement::Swap,
            )
            .expect("center drop is valid"),
            Some("v1:columns(terminal-7,main)".to_string())
        );
    }

    #[test]
    fn mikodex_layout_editor_adds_optional_panels_and_supports_nested_splits() {
        let mut tree = parse(DEFAULT_LAYOUT_EXPRESSION).expect("default layout");
        assert!(place_panel(
            &mut tree,
            PanelId::SideSession,
            PanelId::Main,
            DropPlacement::Bottom,
        ));
        assert_eq!(
            normalize(&format_node(&tree)).expect("valid editor tree"),
            "v1:columns(agent-command-center,rows(main,side-session),command-list)"
        );
    }

    #[tokio::test]
    async fn mikodex_layout_editor_handles_acc_ctrl_enter_session_panel_mouse_input()
    -> color_eyre::eyre::Result<()> {
        let session_id = ThreadId::new();
        let session_panel = PanelId::Session(session_id);
        // Ctrl+Enter from the Agent Command Center appends the selected thread this way.
        let layout = append_panel(
            Some(DEFAULT_LAYOUT_EXPRESSION),
            NewPanelKind::Session(session_id),
        )
        .expect("layout with the ACC-opened session panel");
        let (mut app, _events, _operations) =
            crate::app::tests::make_test_app_with_channels().await;
        app.local_settings.tui.sidebar.layout = Some(layout.clone());
        app.local_settings.tui.sidebar.agent_command_center = true;
        app.local_settings.tui.sidebar.command_list = true;
        app.focus_panel(session_panel);
        app.overlay = Some(crate::pager_overlay::Overlay::PanelLayoutEditor(
            PanelLayoutEditor::new(Some(&layout), false),
        ));

        let mut app_server =
            Box::pin(crate::start_embedded_app_server_for_picker(&app.config)).await?;
        let mut tui =
            crate::tui::test_support::make_test_tui_with_size(ratatui::layout::Size::new(240, 60))?;
        tui.set_owned_screen(true)?;
        app.handle_tui_event(&mut tui, &mut app_server, crate::tui::TuiEvent::Draw)
            .await?;

        let (session_area, main_area) = match app.overlay.as_ref() {
            Some(crate::pager_overlay::Overlay::PanelLayoutEditor(editor)) => (
                editor.pane_areas[&session_panel],
                editor.pane_areas[&PanelId::Main],
            ),
            _ => panic!("panel layout editor should remain open"),
        };
        assert!(!session_area.is_empty());
        assert!(!main_area.is_empty());

        // The editor preview is narrower than the live ACC dock. The session preview
        // overlaps the live command-list hit area, whose global focus handler used to
        // consume the click before the layout editor could select or drag the session.
        let live_command_list_area =
            crate::app::agents_overview_dock::layout(&app, tui.terminal.viewport_area)
                .expect("ACC dock layout")
                .area(PanelId::CommandList);
        let overlap_left = session_area.x.max(live_command_list_area.x);
        let overlap_top = session_area.y.max(live_command_list_area.y);
        let overlap_right = session_area.x.saturating_add(session_area.width).min(
            live_command_list_area
                .x
                .saturating_add(live_command_list_area.width),
        );
        let overlap_bottom = session_area.y.saturating_add(session_area.height).min(
            live_command_list_area
                .y
                .saturating_add(live_command_list_area.height),
        );
        assert!(
            overlap_right > overlap_left,
            "test layouts should overlap horizontally"
        );
        assert!(
            overlap_bottom > overlap_top,
            "test layouts should overlap vertically"
        );
        let session_click_area = Rect::new(
            overlap_left,
            overlap_top,
            overlap_right - overlap_left,
            overlap_bottom - overlap_top,
        );

        let mouse_at = |kind, area: Rect| {
            crate::tui::TuiEvent::Mouse(crossterm::event::MouseEvent {
                kind,
                column: area.x + area.width / 2,
                row: area.y + area.height / 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            })
        };
        app.handle_tui_event(
            &mut tui,
            &mut app_server,
            mouse_at(MouseEventKind::Down(MouseButton::Left), session_click_area),
        )
        .await?;
        assert!(matches!(
            app.overlay.as_ref(),
            Some(crate::pager_overlay::Overlay::PanelLayoutEditor(editor))
                if editor.selected == session_panel
        ));
        app.handle_tui_event(
            &mut tui,
            &mut app_server,
            mouse_at(MouseEventKind::Up(MouseButton::Left), session_click_area),
        )
        .await?;

        let before_drag = match app.overlay.as_ref() {
            Some(crate::pager_overlay::Overlay::PanelLayoutEditor(editor)) => {
                format_node(&editor.tree)
            }
            _ => panic!("panel layout editor should remain open"),
        };
        app.handle_tui_event(
            &mut tui,
            &mut app_server,
            mouse_at(MouseEventKind::Down(MouseButton::Left), session_click_area),
        )
        .await?;
        app.handle_tui_event(
            &mut tui,
            &mut app_server,
            mouse_at(MouseEventKind::Drag(MouseButton::Left), main_area),
        )
        .await?;
        app.handle_tui_event(
            &mut tui,
            &mut app_server,
            mouse_at(MouseEventKind::Up(MouseButton::Left), main_area),
        )
        .await?;
        let after_drag = match app.overlay.as_ref() {
            Some(crate::pager_overlay::Overlay::PanelLayoutEditor(editor)) => {
                format_node(&editor.tree)
            }
            _ => panic!("panel layout editor should remain open"),
        };
        assert_ne!(
            after_drag, before_drag,
            "drag should rearrange the ACC-opened session panel"
        );
        assert!(app.is_panel_focused(session_panel));

        app_server.shutdown().await?;
        tui.set_owned_screen(false)?;
        Ok(())
    }

    #[test]
    fn mikodex_layout_editor_selects_drags_and_removes_terminal_panels() {
        let mut editor = PanelLayoutEditor::new(Some("columns(main,terminal-17)"), false);
        let area = Rect::new(0, 0, 120, 36);
        let mut buffer = Buffer::empty(area);
        editor.render(area, &mut buffer);

        let terminal = PanelId::Terminal(17);
        let terminal_area = editor.pane_areas[&terminal];
        let main_area = editor.pane_areas[&PanelId::Main];
        editor.handle_mouse(
            MouseEventKind::Down(MouseButton::Left),
            terminal_area.x + 1,
            terminal_area.y + 1,
        );
        assert_eq!(editor.selected, terminal);
        assert_eq!(editor.dragging, Some(terminal));

        let target_x = main_area.x + 1;
        let target_y = main_area.y + main_area.height / 2;
        editor.handle_mouse(MouseEventKind::Drag(MouseButton::Left), target_x, target_y);
        assert_eq!(editor.drop_hint, Some((PanelId::Main, DropPlacement::Left)));
        editor.handle_mouse(MouseEventKind::Up(MouseButton::Left), target_x, target_y);
        assert!(contains_panel(&editor.tree, terminal));

        editor.handle_key(crossterm::event::KeyEvent::new(
            KeyCode::Delete,
            crossterm::event::KeyModifiers::NONE,
        ));
        assert!(!contains_panel(&editor.tree, terminal));
    }

    #[test]
    fn mikodex_layout_editor_mouse_drag_splits_a_pane_and_resizes_a_divider() {
        let mut editor = PanelLayoutEditor::new(None, false);
        editor.preview_area = Rect::new(0, 0, 101, 30);
        let initial = resolve(
            &format_node(&editor.tree),
            editor.preview_area,
            true,
            true,
            true,
        )
        .expect("initial preview");
        editor.apply_resolved_layout(initial);

        editor.handle_mouse(MouseEventKind::Down(MouseButton::Left), 5, 5);
        editor.handle_mouse(MouseEventKind::Drag(MouseButton::Left), 50, 29);
        assert_eq!(
            editor.drop_hint,
            Some((PanelId::Main, DropPlacement::Bottom))
        );
        editor.handle_mouse(MouseEventKind::Up(MouseButton::Left), 50, 29);
        assert_eq!(
            format_node(&editor.tree),
            "columns(rows(main,agent-command-center),command-list)"
        );

        let arranged = resolve(
            &format_node(&editor.tree),
            editor.preview_area,
            true,
            true,
            true,
        )
        .expect("arranged preview");
        editor.apply_resolved_layout(arranged);
        let divider = editor
            .separators
            .iter()
            .copied()
            .find(|separator| separator.axis == Axis::Columns)
            .expect("outer column divider");
        editor.handle_mouse(MouseEventKind::Down(MouseButton::Left), divider.area.x, 5);
        editor.handle_mouse(
            MouseEventKind::Drag(MouseButton::Left),
            divider.area.x + 10,
            5,
        );
        editor.handle_mouse(
            MouseEventKind::Up(MouseButton::Left),
            divider.area.x + 10,
            5,
        );
        let resized = resolve(
            &format_node(&editor.tree),
            editor.preview_area,
            true,
            true,
            true,
        )
        .expect("resized preview");
        assert_eq!(resized.area(PanelId::CommandList).x, 61);
        assert_eq!(resized.area(PanelId::CommandList).width, 40);
    }

    #[test]
    fn mikodex_layout_editor_center_drop_swaps_and_main_cannot_be_removed() {
        let mut tree = parse(DEFAULT_LAYOUT_EXPRESSION).expect("default layout");
        assert!(place_panel(
            &mut tree,
            PanelId::AgentCommandCenter,
            PanelId::Main,
            DropPlacement::Swap,
        ));
        assert_eq!(
            format_node(&tree),
            "columns(main,agent-command-center,command-list)"
        );
        assert!(!remove_panel(&mut tree, PanelId::Main));
        assert!(remove_panel(&mut tree, PanelId::AgentCommandCenter));
        assert_eq!(
            normalize(&format_node(&tree)).expect("main remains valid"),
            "v1:columns(main,command-list)"
        );
    }

    #[test]
    fn mikodex_layout_editor_divider_drag_updates_relative_weights() {
        let mut tree = parse("columns(main,command-list)").expect("two-pane layout");
        let area = Rect::new(0, 0, 101, 20);
        let initial = resolve(&format_node(&tree), area, true, true, true).expect("resolved");
        assert!(resize_divider(&mut tree, area, initial.separators[0], 10,));
        let resized = resolve(&format_node(&tree), area, true, true, true).expect("resized");
        assert_eq!(resized.area(PanelId::Main).width, 60);
        assert_eq!(resized.area(PanelId::CommandList).x, 61);
        assert_eq!(resized.area(PanelId::CommandList).width, 40);
    }

    #[test]
    fn mikodex_runtime_custom_divider_drag_resizes_visible_children_after_pruning() {
        let expression = "columns(agent-command-center,main,command-list)";
        let area = Rect::new(0, 0, 101, 20);
        let initial = resolve(expression, area, false, true, false).expect("resolved layout");
        assert_eq!(initial.separators.len(), 1);
        let separator = initial.separators[0];
        assert_eq!(separator.first_child_index, 1);
        assert_eq!(separator.second_child_index, 2);
        assert_eq!(separator.path_len, 0);

        let resized_expression =
            resize_resolved_divider(expression, area, false, true, false, separator, 10)
                .expect("resize succeeds")
                .expect("separator resizes");
        let resized = resolve(&resized_expression, area, false, true, false)
            .expect("resized layout resolves");
        assert_eq!(resized.area(PanelId::Main).width, 60);
        assert_eq!(resized.area(PanelId::CommandList).x, 61);
        assert_eq!(resized.area(PanelId::CommandList).width, 40);

        let original_all = resolve(expression, area, true, true, false)
            .expect("original layout resolves with all panels visible");
        let restored = resolve(&resized_expression, area, true, true, false)
            .expect("resized layout resolves with all panels visible");
        assert!(restored.area(PanelId::Main).width > original_all.area(PanelId::Main).width);
        assert!(
            restored.area(PanelId::CommandList).width
                < original_all.area(PanelId::CommandList).width
        );
    }

    #[test]
    fn mikodex_runtime_custom_divider_drag_tracks_nested_split_after_parent_collapse() {
        let expression = "columns(agent-command-center,rows(main,side-session))";
        let area = Rect::new(0, 0, 80, 41);
        let initial = resolve(expression, area, false, false, true).expect("resolved layout");
        assert_eq!(initial.separators.len(), 1);
        let separator = initial.separators[0];
        assert_eq!(separator.axis, Axis::Rows);
        assert_eq!(separator.path_len, 1);
        assert_eq!(separator.split_path[0], 1);

        let resized_expression =
            resize_resolved_divider(expression, area, false, false, true, separator, 5)
                .expect("resize succeeds")
                .expect("nested separator resizes");
        let resized = resolve(&resized_expression, area, false, false, true)
            .expect("resized layout resolves");
        assert_eq!(resized.area(PanelId::Main).height, 25);
        assert_eq!(resized.area(PanelId::SideSession).y, 26);
        assert_eq!(resized.area(PanelId::SideSession).height, 15);
    }

    #[test]
    fn mikodex_layout_editor_save_cancel_and_reset_have_distinct_results() {
        let mut saved = PanelLayoutEditor::new(None, false);
        assert!(place_panel(
            &mut saved.tree,
            PanelId::SideSession,
            PanelId::Main,
            DropPlacement::Bottom,
        ));
        saved.save();
        assert!(saved.is_done());
        assert_eq!(
            saved.take_result().as_deref(),
            Some("v1:columns(agent-command-center,rows(main,side-session),command-list)")
        );

        let mut cancelled = PanelLayoutEditor::new(None, false);
        cancelled.cancel();
        assert!(cancelled.is_done());
        assert_eq!(cancelled.take_result(), None);

        let mut reset = PanelLayoutEditor::new(Some("columns(main,command-list)"), false);
        reset.reset();
        assert!(reset.is_done());
        assert_eq!(reset.take_result().as_deref(), Some(""));
    }

    #[test]
    fn mikodex_panel_layout_connects_nested_separator_junctions() {
        let area = Rect::new(0, 0, 101, 41);
        let layout = resolve(
            "rows(columns(agent-command-center,main),columns(side-session,command-list))",
            area,
            true,
            true,
            true,
        )
        .expect("valid grid layout");
        let mut buffer = Buffer::empty(area);
        draw_separators(
            &mut buffer,
            &layout.separators[..layout.separators.len()],
            Style::default(),
        );
        assert_eq!(buffer[(50, 20)].symbol(), "\u{253c}");

        let tee_layout = resolve(
            "columns(agent-command-center:1,rows(main,side-session):3,command-list:1)",
            area,
            true,
            true,
            true,
        )
        .expect("valid tee layout");
        let mut tee_buffer = Buffer::empty(area);
        draw_separators(
            &mut tee_buffer,
            &tee_layout.separators[..tee_layout.separators.len()],
            Style::default(),
        );
        assert_eq!(tee_buffer[(20, 20)].symbol(), "\u{251c}");
        assert_eq!(tee_buffer[(80, 20)].symbol(), "\u{2524}");
    }
    #[test]
    fn mikodex_panel_focus_is_exclusive_and_tracks_active_conversation() {
        let mut focus = PanelFocus::default();
        assert_eq!(focus.focused_panel(PanelId::Main), PanelId::Main);

        focus.focus(PanelId::AgentCommandCenter);
        assert_eq!(
            focus.focused_panel(PanelId::SideSession),
            PanelId::AgentCommandCenter
        );
        focus.focus(PanelId::CommandList);
        assert_eq!(focus.focused_panel(PanelId::Main), PanelId::CommandList);

        focus.clear(PanelId::AgentCommandCenter);
        assert_eq!(focus.focused_panel(PanelId::Main), PanelId::CommandList);
        focus.clear(PanelId::CommandList);
        assert_eq!(
            focus.focused_panel(PanelId::SideSession),
            PanelId::SideSession
        );
    }

    #[test]
    fn mikodex_panel_registry_models_builtin_surfaces() {
        let tree = parse("main").expect("valid test tree");
        let registry = PanelRegistry::current(true, true, true, &tree);
        assert_eq!(
            registry.instance(PanelId::Main),
            Some(PanelInstance {
                id: PanelId::Main,
                content: PanelContent::ActiveConversation,
            })
        );
        assert_eq!(
            registry.instance(PanelId::AgentCommandCenter),
            Some(PanelInstance {
                id: PanelId::AgentCommandCenter,
                content: PanelContent::AgentCommandCenter,
            })
        );
        assert_eq!(
            registry.instance(PanelId::CommandList),
            Some(PanelInstance {
                id: PanelId::CommandList,
                content: PanelContent::CommandList,
            })
        );
        assert_eq!(
            registry.instance(PanelId::SideSession),
            Some(PanelInstance {
                id: PanelId::SideSession,
                content: PanelContent::PairedSideConversation,
            })
        );

        let main_only = PanelRegistry::current(false, false, false, &tree);
        assert!(main_only.instance(PanelId::Main).is_some());
        assert!(main_only.instance(PanelId::AgentCommandCenter).is_none());
        assert!(main_only.instance(PanelId::CommandList).is_none());
        assert!(main_only.instance(PanelId::SideSession).is_none());
    }

    #[test]
    fn mikodex_dynamic_panel_ids_round_trip_and_resolve() {
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000501").expect("valid thread id");
        let expression = format!("rows(main,session-{thread_id},empty-3,terminal-2)");
        let normalized = normalize(&expression).expect("dynamic panel names normalize");
        assert_eq!(normalized, format!("v1:{expression}"));
        let resolved = resolve(&normalized, Rect::new(0, 0, 120, 40), false, false, false)
            .expect("dynamic panels resolve");
        assert!(resolved.has_panel(PanelId::Session(thread_id)));
        assert!(resolved.has_panel(PanelId::Empty(3)));
        assert!(resolved.has_panel(PanelId::Terminal(2)));
    }

    #[test]
    fn mikodex_session_panel_is_interactive_and_focusable() {
        let thread_id = ThreadId::from_u128(0x510);
        let panel = PanelId::Session(thread_id);
        assert!(panel.instance().is_conversation());

        let mut focus = PanelFocus::default();
        focus.focus(panel);
        assert_eq!(focus.focused_panel(PanelId::Main), panel);
        focus.focus(PanelId::Main);
        assert_eq!(focus.focused_panel(PanelId::Main), PanelId::Main);
    }

    #[test]
    fn mikodex_panel_addition_appends_a_stable_dynamic_panel() {
        let expression = append_panel(Some("columns(main,command-list)"), NewPanelKind::Empty)
            .expect("append empty panel");
        assert!(expression.contains("empty-1"));
        let expression =
            append_panel(Some(&expression), NewPanelKind::Terminal).expect("append terminal panel");
        assert!(expression.contains("terminal-1"));
    }

    #[test]
    fn mikodex_resolved_layout_stores_areas_by_panel_id() {
        let main = Rect::new(0, 0, 40, 20);
        let command_list = Rect::new(41, 0, 20, 20);
        let mut layout = ResolvedLayout::from_areas([
            (PanelId::Main, main),
            (PanelId::CommandList, command_list),
        ]);

        assert_eq!(layout.area(PanelId::Main), main);
        assert_eq!(layout.area(PanelId::CommandList), command_list);
        assert!(!layout.has_panel(PanelId::AgentCommandCenter));
        assert_eq!(layout.area(PanelId::AgentCommandCenter), Rect::default());

        layout.set_panel_area(PanelId::Main, Rect::new(0, 0, 30, 20));
        assert_eq!(layout.panels.len(), 2);
        assert_eq!(layout.area(PanelId::Main), Rect::new(0, 0, 30, 20));
        layout.set_panel_area(PanelId::SideSession, Rect::default());
        assert!(!layout.has_panel(PanelId::SideSession));
    }

    #[test]
    fn mikodex_panel_direction_key_requires_ctrl_alt_shift_and_an_arrow() {
        let modifiers = KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT;
        for (code, expected) in [
            (KeyCode::Left, PanelDirection::Left),
            (KeyCode::Right, PanelDirection::Right),
            (KeyCode::Up, PanelDirection::Up),
            (KeyCode::Down, PanelDirection::Down),
        ] {
            assert_eq!(
                PanelDirection::from_key(KeyEvent::new(code, modifiers)),
                Some(expected)
            );
        }
        assert_eq!(
            PanelDirection::from_key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL)),
            None
        );
        assert_eq!(
            PanelDirection::from_key(KeyEvent::new(KeyCode::Left, KeyModifiers::ALT)),
            None
        );
        assert_eq!(
            PanelDirection::from_key(KeyEvent::new(KeyCode::Char('h'), modifiers)),
            None
        );
    }

    #[test]
    fn mikodex_panel_direction_focus_uses_nearest_geometry_without_wrapping() {
        let session = PanelId::Session(ThreadId::from_u128(0x514));
        let layout = ResolvedLayout::from_areas([
            (PanelId::Main, Rect::new(0, 0, 40, 20)),
            (PanelId::AgentCommandCenter, Rect::new(41, 0, 20, 9)),
            (PanelId::CommandList, Rect::new(41, 10, 20, 10)),
            (session, Rect::new(62, 0, 20, 20)),
            (PanelId::Terminal(7), Rect::new(0, 21, 40, 9)),
            (PanelId::Empty(2), Rect::new(41, 21, 41, 9)),
        ]);

        assert_eq!(
            layout.directional_neighbor(PanelId::Main, PanelDirection::Right),
            Some(PanelId::CommandList)
        );
        assert_eq!(
            layout.directional_neighbor(PanelId::Main, PanelDirection::Down),
            Some(PanelId::Terminal(7))
        );
        assert_eq!(
            layout.directional_neighbor(PanelId::CommandList, PanelDirection::Left),
            Some(PanelId::Main)
        );
        assert_eq!(
            layout.directional_neighbor(PanelId::Terminal(7), PanelDirection::Up),
            Some(PanelId::Main)
        );
        assert_eq!(
            layout.directional_neighbor(session, PanelDirection::Left),
            Some(PanelId::CommandList)
        );
        assert_eq!(
            layout.directional_neighbor(PanelId::Main, PanelDirection::Left),
            None
        );
        assert_eq!(
            layout.directional_neighbor(PanelId::Main, PanelDirection::Up),
            Some(PanelId::AgentCommandCenter)
        );
        assert_eq!(
            layout.directional_neighbor(session, PanelDirection::Right),
            None
        );
    }
}
