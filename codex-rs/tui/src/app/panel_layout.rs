use crossterm::event::{KeyCode, KeyEventKind, MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph, Widget};
use std::collections::HashSet;

const MAX_EXPRESSION_BYTES: usize = 512;
const MAX_DEPTH: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    Columns,
    Rows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Panel {
    Main,
    AgentCommandCenter,
    CommandList,
    SideSession,
}

impl Panel {
    fn name(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::AgentCommandCenter => "agent-command-center",
            Self::CommandList => "command-list",
            Self::SideSession => "side-session",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Main => "Main conversation",
            Self::AgentCommandCenter => "Agent Command Center",
            Self::CommandList => "Command list",
            Self::SideSession => "Side session",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Main => 0,
            Self::AgentCommandCenter => 1,
            Self::CommandList => 2,
            Self::SideSession => 3,
        }
    }

    const ALL: [Self; 4] = [
        Self::Main,
        Self::AgentCommandCenter,
        Self::CommandList,
        Self::SideSession,
    ];
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    Pane(Panel),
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
    Pane(Panel),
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

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ResolvedLayout {
    pub(crate) main: Rect,
    pub(crate) agent_command_center: Rect,
    pub(crate) command_list: Rect,
    pub(crate) side_session: Rect,
    pub(crate) separators: [Separator; 3],
    pub(crate) separator_count: usize,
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
    let available = HashSet::from([
        Panel::Main,
        if show_agent_command_center {
            Panel::AgentCommandCenter
        } else {
            Panel::Main
        },
        if show_command_list {
            Panel::CommandList
        } else {
            Panel::Main
        },
        if show_side_session {
            Panel::SideSession
        } else {
            Panel::Main
        },
    ]);
    let projected =
        project(&tree, &available, &mut Vec::new()).unwrap_or(ProjectedNode::Pane(Panel::Main));
    let mut resolved = ResolvedLayout::default();
    solve_projected(&projected, area, &mut resolved);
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
    );
    let projected =
        project(&tree, &available, &mut Vec::new()).unwrap_or(ProjectedNode::Pane(Panel::Main));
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
            original.weight = ((size as u64 * 1000 + max_size / 2) / max_size).clamp(1, 1000)
                as u32;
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
    if panels.len() > 4 {
        return Err("A layout can contain at most four different panels.".to_string());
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
            "main" | "conversation" => Ok(Node::Pane(Panel::Main)),
            "agent-command-center" | "agent-center" | "acc" => {
                Ok(Node::Pane(Panel::AgentCommandCenter))
            }
            "command-list" | "commands" | "cl" => Ok(Node::Pane(Panel::CommandList)),
            "side-session" | "side" => Ok(Node::Pane(Panel::SideSession)),
            _ => Err(format!(
                "Unknown panel or split '{name}'. Use main, agent-command-center, command-list, side-session, columns(...), or rows(...)."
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
                .ok_or_else(|| "Panel weights must be between 1 and 1000.".to_string())?;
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

fn collect_panels(
    node: &Node,
    panels: &mut HashSet<Panel>,
    main_count: &mut usize,
) -> Result<(), String> {
    match node {
        Node::Pane(panel) => {
            if *panel == Panel::Main {
                *main_count += 1;
            }
            if !panels.insert(*panel) {
                return Err(format!("Panel '{}' appears more than once.", panel.name()));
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
        Node::Pane(panel) => panel.name().to_string(),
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
) -> HashSet<Panel> {
    let mut available = HashSet::from([Panel::Main]);
    if show_agent_command_center {
        available.insert(Panel::AgentCommandCenter);
    }
    if show_command_list {
        available.insert(Panel::CommandList);
    }
    if show_side_session {
        available.insert(Panel::SideSession);
    }
    available
}

fn project(node: &Node, available: &HashSet<Panel>, path: &mut Vec<u16>) -> Option<ProjectedNode> {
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

fn solve_projected(node: &ProjectedNode, area: Rect, resolved: &mut ResolvedLayout) {
    match node {
        ProjectedNode::Pane(panel) => match panel {
            Panel::Main => resolved.main = area,
            Panel::AgentCommandCenter => resolved.agent_command_center = area,
            Panel::CommandList => resolved.command_list = area,
            Panel::SideSession => resolved.side_session = area,
        },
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
                solve_projected(&child.node, child_area, resolved);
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
                    if resolved.separator_count < resolved.separators.len()
                        && divider.x < area.right()
                        && divider.y < area.bottom()
                    {
                        let mut split_path = [0; MAX_DEPTH];
                        for (destination, source) in split_path.iter_mut().zip(path.iter()) {
                            *destination = *source;
                        }
                        resolved.separators[resolved.separator_count] = Separator {
                            axis: *axis,
                            area: divider,
                            split_path,
                            path_len: path.len().min(MAX_DEPTH) as u8,
                            first_child_index: children[index].original_index,
                            second_child_index: children[index + 1].original_index,
                        };
                        resolved.separator_count += 1;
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
            (Panel::Main, Axis::Columns) => 32,
            (Panel::AgentCommandCenter, Axis::Columns) => 12,
            (Panel::CommandList, Axis::Columns) | (Panel::SideSession, Axis::Columns) => 20,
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

const DEFAULT_LAYOUT_EXPRESSION: &str = "columns(agent-command-center,main,command-list)";
const SIDE_SESSION_LAYOUT_EXPRESSION: &str =
    "columns(agent-command-center,rows(main,side-session),command-list)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DropPlacement {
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
    selected: Panel,
    dragging: Option<Panel>,
    divider_drag: Option<DividerDrag>,
    drop_hint: Option<(Panel, DropPlacement)>,
    preview_area: Rect,
    palette_area: Rect,
    pane_areas: [Rect; 4],
    palette_areas: [Rect; 4],
    separators: [Separator; 3],
    separator_count: usize,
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
            selected: Panel::Main,
            dragging: None,
            divider_drag: None,
            drop_hint: None,
            preview_area: Rect::default(),
            palette_area: Rect::default(),
            pane_areas: [Rect::default(); 4],
            palette_areas: [Rect::default(); 4],
            separators: [Separator::default(); 3],
            separator_count: 0,
            buttons: [Rect::default(); 3],
        }
    }

    pub(crate) fn is_done(&self) -> bool {
        self.done
    }

    pub(crate) fn take_result(&mut self) -> Option<String> {
        self.result.take()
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
        self.palette_areas = [Rect::default(); 4];

        let layout = resolve(
            &format_node(&self.tree),
            self.preview_area,
            true,
            true,
            true,
        )
        .unwrap_or_default();
        self.pane_areas = [
            layout.main,
            layout.agent_command_center,
            layout.command_list,
            layout.side_session,
        ];
        self.separators = layout.separators;
        self.separator_count = layout.separator_count;
        for panel in Panel::ALL {
            if !contains_panel(&self.tree, panel) {
                continue;
            }
            let pane = self.pane_areas[panel.index()];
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
        draw_separators(
            buf,
            &self.separators[..self.separator_count],
            Style::default().fg(Color::DarkGray),
        );

        let unplaced = Panel::ALL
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
                self.palette_areas[panel.index()] = slot;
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
                                drop_placement(self.pane_areas[target.index()], x, y),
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
                            let placement = drop_placement(self.pane_areas[target.index()], x, y);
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

    fn panel_at(&self, x: u16, y: u16) -> Option<Panel> {
        Panel::ALL
            .into_iter()
            .find(|panel| contains_point(self.pane_areas[panel.index()], x, y))
    }

    fn palette_panel_at(&self, x: u16, y: u16) -> Option<Panel> {
        Panel::ALL
            .into_iter()
            .find(|panel| contains_point(self.palette_areas[panel.index()], x, y))
    }

    fn separator_at(&self, x: u16, y: u16) -> Option<Separator> {
        self.separators[..self.separator_count]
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
        let index = self.selected.index();
        self.selected = Panel::ALL[if forward {
            (index + 1) % Panel::ALL.len()
        } else {
            (index + Panel::ALL.len() - 1) % Panel::ALL.len()
        }];
    }

    fn move_selected(&mut self, placement: DropPlacement) {
        if !contains_panel(&self.tree, self.selected) {
            if let Some(target) = Panel::ALL
                .into_iter()
                .find(|panel| contains_panel(&self.tree, *panel))
            {
                place_panel(&mut self.tree, self.selected, target, placement);
            }
            return;
        }
        let current = self.pane_areas[self.selected.index()];
        let center = (
            i32::from(current.x) + i32::from(current.width) / 2,
            i32::from(current.y) + i32::from(current.height) / 2,
        );
        let target = Panel::ALL
            .into_iter()
            .filter(|panel| *panel != self.selected && contains_panel(&self.tree, *panel))
            .filter_map(|panel| {
                let area = self.pane_areas[panel.index()];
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

fn drop_placement(area: Rect, x: u16, y: u16) -> DropPlacement {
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

fn contains_panel(node: &Node, panel: Panel) -> bool {
    match node {
        Node::Pane(found) => *found == panel,
        Node::Split { children, .. } => children
            .iter()
            .any(|child| contains_panel(&child.node, panel)),
    }
}

fn without_panel(node: Node, panel: Panel) -> Option<Node> {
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

fn remove_panel(node: &mut Node, panel: Panel) -> bool {
    if panel == Panel::Main || !contains_panel(node, panel) {
        return false;
    }
    let Some(updated) = without_panel(node.clone(), panel) else {
        return false;
    };
    *node = updated;
    true
}

fn place_panel(node: &mut Node, source: Panel, target: Panel, placement: DropPlacement) -> bool {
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

fn swap_panel_nodes(node: &mut Node, first: Panel, second: Panel) {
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

fn replace_target(node: &mut Node, target: Panel, source: Panel, placement: DropPlacement) -> bool {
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

        assert_eq!(layout.agent_command_center, Rect::new(0, 0, 20, 41));
        assert_eq!(layout.main, Rect::new(21, 0, 59, 27));
        assert_eq!(layout.side_session, Rect::new(21, 28, 59, 13));
        assert_eq!(layout.command_list, Rect::new(81, 0, 20, 41));
        assert_eq!(layout.separator_count, 3);
    }

    #[test]
    fn mikodex_panel_layout_prunes_unavailable_panels_and_restores_them() {
        let area = Rect::new(0, 0, 80, 20);
        let expression = "columns(agent-command-center,rows(main,side-session),command-list)";
        let collapsed = resolve(expression, area, false, true, false).expect("valid layout");
        assert_eq!(collapsed.agent_command_center, Rect::default());
        assert_eq!(collapsed.side_session, Rect::default());
        assert_eq!(collapsed.main, Rect::new(0, 0, 40, 20));
        assert_eq!(collapsed.command_list, Rect::new(41, 0, 39, 20));
        assert_eq!(collapsed.separator_count, 1);

        let restored = resolve(expression, area, true, true, true).expect("valid layout");
        assert!(!restored.agent_command_center.is_empty());
        assert!(!restored.side_session.is_empty());
        assert!(!restored.command_list.is_empty());
    }

    #[test]
    fn mikodex_layout_editor_adds_optional_panels_and_supports_nested_splits() {
        let mut tree = parse(DEFAULT_LAYOUT_EXPRESSION).expect("default layout");
        assert!(place_panel(
            &mut tree,
            Panel::SideSession,
            Panel::Main,
            DropPlacement::Bottom,
        ));
        assert_eq!(
            normalize(&format_node(&tree)).expect("valid editor tree"),
            "v1:columns(agent-command-center,rows(main,side-session),command-list)"
        );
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
        editor.pane_areas = [
            initial.main,
            initial.agent_command_center,
            initial.command_list,
            initial.side_session,
        ];

        editor.handle_mouse(MouseEventKind::Down(MouseButton::Left), 5, 5);
        editor.handle_mouse(MouseEventKind::Drag(MouseButton::Left), 50, 29);
        assert_eq!(editor.drop_hint, Some((Panel::Main, DropPlacement::Bottom)));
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
        editor.pane_areas = [
            arranged.main,
            arranged.agent_command_center,
            arranged.command_list,
            arranged.side_session,
        ];
        editor.separators = arranged.separators;
        editor.separator_count = arranged.separator_count;
        let divider = editor.separators[..editor.separator_count]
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
        assert_eq!(resized.command_list.x, 61);
        assert_eq!(resized.command_list.width, 40);
    }

    #[test]
    fn mikodex_layout_editor_center_drop_swaps_and_main_cannot_be_removed() {
        let mut tree = parse(DEFAULT_LAYOUT_EXPRESSION).expect("default layout");
        assert!(place_panel(
            &mut tree,
            Panel::AgentCommandCenter,
            Panel::Main,
            DropPlacement::Swap,
        ));
        assert_eq!(
            format_node(&tree),
            "columns(main,agent-command-center,command-list)"
        );
        assert!(!remove_panel(&mut tree, Panel::Main));
        assert!(remove_panel(&mut tree, Panel::AgentCommandCenter));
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
        assert_eq!(resized.main.width, 60);
        assert_eq!(resized.command_list.x, 61);
        assert_eq!(resized.command_list.width, 40);
    }

    #[test]
    fn mikodex_runtime_custom_divider_drag_resizes_visible_children_after_pruning() {
        let expression = "columns(agent-command-center,main,command-list)";
        let area = Rect::new(0, 0, 101, 20);
        let initial = resolve(expression, area, false, true, false).expect("resolved layout");
        assert_eq!(initial.separator_count, 1);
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
        assert_eq!(resized.main.width, 60);
        assert_eq!(resized.command_list.x, 61);
        assert_eq!(resized.command_list.width, 40);

        let original_all = resolve(expression, area, true, true, false)
            .expect("original layout resolves with all panels visible");
        let restored = resolve(&resized_expression, area, true, true, false)
            .expect("resized layout resolves with all panels visible");
        assert!(restored.main.width > original_all.main.width);
        assert!(restored.command_list.width < original_all.command_list.width);
    }

    #[test]
    fn mikodex_runtime_custom_divider_drag_tracks_nested_split_after_parent_collapse() {
        let expression = "columns(agent-command-center,rows(main,side-session))";
        let area = Rect::new(0, 0, 80, 41);
        let initial = resolve(expression, area, false, false, true).expect("resolved layout");
        assert_eq!(initial.separator_count, 1);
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
        assert_eq!(resized.main.height, 25);
        assert_eq!(resized.side_session.y, 26);
        assert_eq!(resized.side_session.height, 15);
    }

    #[test]
    fn mikodex_layout_editor_save_cancel_and_reset_have_distinct_results() {
        let mut saved = PanelLayoutEditor::new(None, false);
        assert!(place_panel(
            &mut saved.tree,
            Panel::SideSession,
            Panel::Main,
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
            &layout.separators[..layout.separator_count],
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
            &tee_layout.separators[..tee_layout.separator_count],
            Style::default(),
        );
        assert_eq!(tee_buffer[(20, 20)].symbol(), "\u{251c}");
        assert_eq!(tee_buffer[(80, 20)].symbol(), "\u{2524}");
    }
}
