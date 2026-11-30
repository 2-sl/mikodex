use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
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

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Separator {
    pub(crate) axis: Axis,
    pub(crate) area: Rect,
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
    let pruned = prune(tree, &available).unwrap_or(Node::Pane(Panel::Main));
    let mut resolved = ResolvedLayout::default();
    solve(&pruned, area, &mut resolved);
    Ok(resolved)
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

fn prune(node: Node, available: &HashSet<Panel>) -> Option<Node> {
    match node {
        Node::Pane(panel) => available.contains(&panel).then_some(Node::Pane(panel)),
        Node::Split { axis, children } => {
            let children = children
                .into_iter()
                .filter_map(|child| {
                    prune(child.node, available).map(|node| WeightedNode {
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

fn solve(node: &Node, area: Rect, resolved: &mut ResolvedLayout) {
    match node {
        Node::Pane(panel) => match panel {
            Panel::Main => resolved.main = area,
            Panel::AgentCommandCenter => resolved.agent_command_center = area,
            Panel::CommandList => resolved.command_list = area,
            Panel::SideSession => resolved.side_session = area,
        },
        Node::Split { axis, children } => {
            let extent = match axis {
                Axis::Columns => area.width,
                Axis::Rows => area.height,
            };
            let divider_count = children.len().saturating_sub(1) as u16;
            let child_extent = extent.saturating_sub(divider_count);
            let sizes = allocate(child_extent, children, *axis);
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
                solve(&child.node, child_area, resolved);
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
                        resolved.separators[resolved.separator_count] = Separator {
                            axis: *axis,
                            area: divider,
                        };
                        resolved.separator_count += 1;
                    }
                    offset = offset.saturating_add(1);
                }
            }
        }
    }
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
