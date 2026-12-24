use std::ops::Range;

use iced::{
    Element, Length, Pixels, Point, Rectangle, Size, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree},
    },
    event::{self, Event},
};

pub struct SplitWrap<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    children: Vec<Element<'a, Message, Theme, Renderer>>,
    left_count: usize,
    width: Length,
    spacing: f32,
    vertical_spacing: f32,
    group_gap: f32,
}

type Wrapped = Vec<(Range<usize>, f32)>;

impl<'a, Message, Theme, Renderer> SplitWrap<'a, Message, Theme, Renderer> {
    pub fn new(
        left: impl IntoIterator<Item = Element<'a, Message, Theme, Renderer>>,
        right: impl IntoIterator<Item = Element<'a, Message, Theme, Renderer>>,
    ) -> Self {
        let mut children: Vec<_> = left.into_iter().collect();
        let left_count = children.len();
        children.extend(right);

        Self {
            children,
            left_count,
            width: Length::Fill,
            spacing: 4.0,
            vertical_spacing: 4.0,
            group_gap: 12.0,
        }
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub fn spacing(mut self, spacing: impl Into<Pixels>) -> Self {
        self.spacing = spacing.into().0;
        self
    }

    pub fn vertical_spacing(mut self, vertical_spacing: impl Into<Pixels>) -> Self {
        self.vertical_spacing = vertical_spacing.into().0;
        self
    }

    pub fn group_gap(mut self, group_gap: impl Into<Pixels>) -> Self {
        self.group_gap = group_gap.into().0;
        self
    }
}

fn wrap_lines(widths: &[f32], spacing: f32, max_width: f32) -> Wrapped {
    let mut lines = Vec::new();
    if widths.is_empty() {
        return lines;
    }

    let mut start = 0;
    let mut line_w = widths[0];

    for (i, &w) in widths.iter().enumerate().skip(1) {
        let candidate = line_w + spacing + w;
        if candidate <= max_width {
            line_w = candidate;
        } else {
            lines.push((start..i, line_w));
            start = i;
            line_w = w;
        }
    }
    lines.push((start..widths.len(), line_w));
    lines
}

fn move_node(nodes: &mut [layout::Node], idx: usize, pos: Point) {
    let node = std::mem::replace(&mut nodes[idx], layout::Node::new(Size::ZERO));
    nodes[idx] = node.move_to(pos);
}

impl<'a, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for SplitWrap<'a, Message, Theme, Renderer>
where
    Renderer: iced::advanced::Renderer,
{
    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: self.width,
            height: Length::Shrink,
        }
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let limits = limits.width(self.width).height(Length::Shrink);
        let max_width = limits.max().width;

        if self.children.is_empty() {
            return layout::Node::new(limits.resolve(self.width, Length::Shrink, Size::ZERO));
        }

        let child_limits =
            layout::Limits::new(Size::ZERO, Size::new(max_width, limits.max().height));

        let mut nodes: Vec<layout::Node> = self
            .children
            .iter()
            .zip(&mut tree.children)
            .map(|(child, state)| child.as_widget().layout(state, renderer, &child_limits))
            .collect();

        let left_widths: Vec<f32> = nodes[..self.left_count]
            .iter()
            .map(|n| n.size().width)
            .collect();
        let right_widths: Vec<f32> = nodes[self.left_count..]
            .iter()
            .map(|n| n.size().width)
            .collect();

        let (left_lines, right_lines, stacked) = if left_widths.is_empty() {
            (
                Vec::new(),
                wrap_lines(&right_widths, self.spacing, max_width),
                false,
            )
        } else if right_widths.is_empty() {
            (
                wrap_lines(&left_widths, self.spacing, max_width),
                Vec::new(),
                false,
            )
        } else {
            let max_left_pill = left_widths.iter().copied().fold(0.0_f32, f32::max);
            let mut best: Option<(Wrapped, Wrapped)> = None;
            let mut right_cap = f32::INFINITY;

            loop {
                let r_lines = wrap_lines(&right_widths, self.spacing, right_cap);
                let r_max_w = r_lines.iter().map(|(_, w)| *w).fold(0.0_f32, f32::max);
                let left_budget = max_width - self.group_gap - r_max_w;

                if left_budget >= max_left_pill {
                    let l_lines = wrap_lines(&left_widths, self.spacing, left_budget);
                    let rows = l_lines.len().max(r_lines.len());
                    let is_better = match &best {
                        None => true,
                        Some((bl, br)) => {
                            let best_rows = bl.len().max(br.len());
                            (rows, r_lines.len()) < (best_rows, br.len())
                        }
                    };
                    if is_better {
                        best = Some((l_lines, r_lines.clone()));
                    }
                }

                let next_multi_w = r_lines
                    .iter()
                    .filter(|(range, _)| range.len() > 1)
                    .map(|(_, w)| *w)
                    .reduce(f32::max);

                match next_multi_w {
                    Some(w) if w > 0.0 => right_cap = w - 0.01,
                    _ => break,
                }
            }

            match best {
                Some((l, r)) => (l, r, false),
                None => (
                    wrap_lines(&left_widths, self.spacing, max_width),
                    wrap_lines(&right_widths, self.spacing, max_width),
                    true,
                ),
            }
        };

        let content_width = if stacked {
            left_lines
                .iter()
                .chain(right_lines.iter())
                .map(|(_, w)| *w)
                .fold(0.0_f32, f32::max)
        } else {
            let total_rows = left_lines.len().max(right_lines.len());
            (0..total_rows)
                .map(|r| {
                    let lw = left_lines.get(r).map_or(0.0, |(_, w)| *w);
                    let rw = right_lines.get(r).map_or(0.0, |(_, w)| *w);
                    let gap = if left_lines.get(r).is_some() && right_lines.get(r).is_some() {
                        self.group_gap
                    } else {
                        0.0
                    };
                    lw + gap + rw
                })
                .fold(0.0_f32, f32::max)
        };

        let container_width = limits
            .resolve(self.width, Length::Shrink, Size::new(content_width, 0.0))
            .width;

        let mut y = 0.0_f32;

        if stacked {
            for (r, (range, _)) in left_lines.iter().enumerate() {
                if r > 0 {
                    y += self.vertical_spacing;
                }
                let row_h = range
                    .clone()
                    .map(|i| nodes[i].size().height)
                    .fold(0.0_f32, f32::max);
                let mut x = 0.0_f32;
                for i in range.clone() {
                    let size = nodes[i].size();
                    move_node(
                        &mut nodes,
                        i,
                        Point::new(x, y + (row_h - size.height) * 0.5),
                    );
                    x += size.width + self.spacing;
                }
                y += row_h;
            }

            if !left_lines.is_empty() && !right_lines.is_empty() {
                y += self.vertical_spacing;
            }

            for (r, (range, line_w)) in right_lines.iter().enumerate() {
                if r > 0 {
                    y += self.vertical_spacing;
                }
                let row_h = range
                    .clone()
                    .map(|i| nodes[self.left_count + i].size().height)
                    .fold(0.0_f32, f32::max);
                let mut x = (container_width - *line_w).max(0.0);
                for i in range.clone() {
                    let idx = self.left_count + i;
                    let size = nodes[idx].size();
                    move_node(
                        &mut nodes,
                        idx,
                        Point::new(x, y + (row_h - size.height) * 0.5),
                    );
                    x += size.width + self.spacing;
                }
                y += row_h;
            }
        } else {
            let total_rows = left_lines.len().max(right_lines.len());
            for r in 0..total_rows {
                if r > 0 {
                    y += self.vertical_spacing;
                }

                let left_line = left_lines.get(r);
                let right_line = right_lines.get(r);

                let left_h = left_line.map_or(0.0_f32, |(range, _)| {
                    range
                        .clone()
                        .map(|i| nodes[i].size().height)
                        .fold(0.0_f32, f32::max)
                });
                let right_h = right_line.map_or(0.0_f32, |(range, _)| {
                    range
                        .clone()
                        .map(|i| nodes[self.left_count + i].size().height)
                        .fold(0.0_f32, f32::max)
                });
                let row_h = left_h.max(right_h);

                if let Some((range, _)) = left_line {
                    let mut x = 0.0_f32;
                    for i in range.clone() {
                        let size = nodes[i].size();
                        move_node(
                            &mut nodes,
                            i,
                            Point::new(x, y + (row_h - size.height) * 0.5),
                        );
                        x += size.width + self.spacing;
                    }
                }

                if let Some((range, line_w)) = right_line {
                    let mut x = (container_width - *line_w).max(0.0);
                    for i in range.clone() {
                        let idx = self.left_count + i;
                        let size = nodes[idx].size();
                        move_node(
                            &mut nodes,
                            idx,
                            Point::new(x, y + (row_h - size.height) * 0.5),
                        );
                        x += size.width + self.spacing;
                    }
                }

                y += row_h;
            }
        }

        let size = limits.resolve(self.width, Length::Shrink, Size::new(content_width, y));
        layout::Node::with_children(size, nodes)
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation<()>,
    ) {
        operation.container(None, layout.bounds(), &mut |operation| {
            self.children
                .iter()
                .zip(&mut tree.children)
                .zip(layout.children())
                .for_each(|((child, state), layout)| {
                    child
                        .as_widget()
                        .operate(state, layout, renderer, operation);
                });
        });
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> event::Status {
        let mut status = event::Status::Ignored;
        for ((child, state), layout) in self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            if child.as_widget_mut().on_event(
                state,
                event.clone(),
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            ) == event::Status::Captured
            {
                status = event::Status::Captured;
            }
        }
        status
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((child, state), layout)| {
                child
                    .as_widget()
                    .mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .find(|&interaction| interaction != mouse::Interaction::None)
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((child, state), layout) in self
            .children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
        {
            child
                .as_widget()
                .draw(state, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(&mut self.children, tree, layout, renderer, translation)
    }
}

impl<'a, Message, Theme, Renderer> From<SplitWrap<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(widget: SplitWrap<'a, Message, Theme, Renderer>) -> Self {
        Self::new(widget)
    }
}
