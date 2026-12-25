//! Phase 3 layout wrapper.
//!
//! This crate owns the first runtime-facing layout path. It maps the shared
//! widget tree model into Taffy, then returns stable widget-id keyed rectangles
//! that native widgets and drawn fallbacks can both use.

use std::collections::BTreeMap;

use krate_adapter_common::ui::{WidgetId, WidgetKind, WidgetNode, WidgetStyle, WidgetTree};
use taffy::prelude::*;
use taffy::TaffyError;
use thiserror::Error;

/// Height a content-sized widget falls back to when it has no explicit height
/// and the layout cannot measure its text. One standard control row: enough
/// that a label or a checkbox lowers to a real native view rather than a
/// zero-height one the host refuses.
const DEFAULT_CONTENT_ROW_HEIGHT: f32 = 24.0;

/// Space between a container's children when the app sets none. Zero-gap
/// stacks read as amateur -- rows touch, a title sits flat on the control
/// below it. One comfortable line of separation makes every app breathe
/// without any app asking. Overridden the moment an app sets its own padding,
/// which signals it is laying things out deliberately.
const DEFAULT_CONTAINER_GAP: f32 = 10.0;

/// Inset from the window edge for a top-level layout that is not a full-bleed
/// canvas. Content flush against the frame is the single biggest tell that a
/// UI was not designed; a margin fixes it everywhere at once.
const DEFAULT_ROOT_INSET: f32 = 14.0;

/// Whether a container's sole child is a drawing that should fill it edge to
/// edge. A canvas-only or image-only parent (a 3D game, a full-window photo)
/// must not get a border inset or an internal gap that would shrink the
/// drawing and leave a frame around it.
fn is_full_bleed_parent(
    tree: &WidgetTree,
    child_index: &BTreeMap<WidgetId, Vec<WidgetId>>,
    widget: WidgetId,
) -> bool {
    let Some(children) = child_index.get(&widget) else {
        return false;
    };
    children.len() == 1
        && tree
            .node(children[0])
            .map(|n| matches!(n.kind, WidgetKind::Canvas | WidgetKind::Image))
            .unwrap_or(false)
}

/// Widgets that are meant to fill the room given to them when the app sets no
/// size: a canvas an app paints, an image widget. Both collapse to a sliver
/// with zero grow and no size, which reads as a blank window.
fn wants_to_fill(kind: WidgetKind) -> bool {
    matches!(kind, WidgetKind::Canvas | WidgetKind::Image)
}

/// Containers whose children flow in a line and therefore benefit from a gap.
fn is_gap_container(kind: WidgetKind) -> bool {
    matches!(
        kind,
        WidgetKind::Stack
            | WidgetKind::Scroll
            | WidgetKind::ListView
            | WidgetKind::TreeView
            | WidgetKind::Grid
    )
}

/// Logical window content size used for a layout pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutViewport {
    pub width: f32,
    pub height: f32,
}

impl LayoutViewport {
    /// Create a validated logical viewport.
    pub fn new(width: f32, height: f32) -> Result<Self, LayoutError> {
        validate_dimension("viewport width", width)?;
        validate_dimension("viewport height", height)?;
        Ok(Self { width, height })
    }
}

/// Logical point used for hit testing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutPoint {
    pub x: f32,
    pub y: f32,
}

impl LayoutPoint {
    /// Create a validated logical point.
    pub fn new(x: f32, y: f32) -> Result<Self, LayoutError> {
        validate_finite("point x", x)?;
        validate_finite("point y", y)?;
        Ok(Self { x, y })
    }
}

/// Computed rectangle in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComputedRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ComputedRect {
    /// Return whether a point is inside this rectangle.
    pub fn contains(self, point: LayoutPoint) -> bool {
        point.x >= self.x
            && point.y >= self.y
            && point.x < self.x + self.width
            && point.y < self.y + self.height
    }
}

/// Stable layout result keyed by widget id.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutSnapshot {
    root: WidgetId,
    rects: BTreeMap<WidgetId, ComputedRect>,
}

impl LayoutSnapshot {
    /// Return the root widget id for this layout.
    pub fn root(&self) -> WidgetId {
        self.root
    }

    /// Return a rectangle for one widget id.
    pub fn rect(&self, id: WidgetId) -> Option<ComputedRect> {
        self.rects.get(&id).copied()
    }

    /// Return every computed rectangle.
    pub fn rects(&self) -> &BTreeMap<WidgetId, ComputedRect> {
        &self.rects
    }

    /// Move the whole layout by `dx`, `dy`. Every other rectangle sits
    /// relative to its parent, so moving the root's carries them all: how a
    /// window whose edges something covers (a phone's status bar) lays its
    /// widgets out below it (K-1060).
    pub fn offset(&mut self, dx: f32, dy: f32) {
        if let Some(root) = self.rects.get_mut(&self.root) {
            root.x += dx;
            root.y += dy;
        }
    }
}

/// Hit-test result for a computed layout snapshot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitTestResult {
    pub widget: WidgetId,
    pub rect: ComputedRect,
    pub depth: usize,
}

/// Errors from the Phase 3 layout wrapper.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LayoutError {
    #[error("invalid layout dimension for {field}: {value}")]
    InvalidDimension { field: &'static str, value: String },
    #[error("widget {id} is missing from the widget tree")]
    MissingWidget { id: u64 },
    #[error("layout engine error: {0}")]
    Engine(String),
}

/// Compute layout for one window widget tree.
pub fn compute_layout(
    tree: &WidgetTree,
    viewport: LayoutViewport,
) -> Result<LayoutSnapshot, LayoutError> {
    compute_layout_measured(tree, viewport, &no_text_measurement)
}

/// [`compute_layout`] with a real text measurer.
///
/// A host with a font stack passes one so labels get their true width; without
/// it every label is zero wide and nothing that hugs or centres text works
/// (K-412).
pub fn compute_layout_measured(
    tree: &WidgetTree,
    viewport: LayoutViewport,
    measure: TextMeasurer<'_>,
) -> Result<LayoutSnapshot, LayoutError> {
    let mut prepared = PreparedLayoutTree::new(tree)?;
    prepared.compute_measured(viewport, measure)
}

/// Prepared Taffy tree for repeated layout passes of the same widget tree.
pub struct PreparedLayoutTree {
    root_widget: WidgetId,
    root_node: NodeId,
    root_kind: WidgetKind,
    root_style: WidgetStyle,
    root_full_bleed: bool,
    taffy: TaffyTree<TextRun>,
    node_map: BTreeMap<WidgetId, NodeId>,
}

impl PreparedLayoutTree {
    /// Build a reusable layout tree from the shared widget tree model.
    pub fn new(tree: &WidgetTree) -> Result<Self, LayoutError> {
        let root_widget = tree.root();
        let root = tree.node(root_widget).ok_or(LayoutError::MissingWidget {
            id: root_widget.get(),
        })?;
        let root_kind = root.kind;
        let root_style = root.style;
        let prepared_viewport = LayoutViewport {
            width: 1.0,
            height: 1.0,
        };
        let mut taffy = TaffyTree::<TextRun>::new();
        let mut node_map = BTreeMap::new();
        let child_index = child_index(tree);
        let root_full_bleed = is_full_bleed_parent(tree, &child_index, root_widget);
        let root_node = build_taffy_node(
            tree,
            root_widget,
            prepared_viewport,
            &child_index,
            &mut taffy,
            &mut node_map,
        )?;

        Ok(Self {
            root_widget,
            root_node,
            root_kind,
            root_style,
            root_full_bleed,
            taffy,
            node_map,
        })
    }

    /// Compute layout using the prepared tree.
    pub fn compute(&mut self, viewport: LayoutViewport) -> Result<LayoutSnapshot, LayoutError> {
        self.compute_measured(viewport, &no_text_measurement)
    }

    /// [`Self::compute`] with a real text measurer.
    pub fn compute_measured(
        &mut self,
        viewport: LayoutViewport,
        measure: TextMeasurer<'_>,
    ) -> Result<LayoutSnapshot, LayoutError> {
        let root_style = taffy_style_from_parts(
            self.root_kind,
            self.root_style,
            true,
            viewport,
            self.root_full_bleed,
        );
        self.taffy
            .set_style(self.root_node, root_style)
            .map_err(map_taffy)?;
        self.taffy
            .compute_layout_with_measure(
                self.root_node,
                Size {
                    width: AvailableSpace::Definite(viewport.width),
                    height: AvailableSpace::Definite(viewport.height),
                },
                |known, available, _node, run, _style| {
                    measure_text_leaf(known, available, run, measure)
                },
            )
            .map_err(map_taffy)?;

        let mut rects = BTreeMap::new();
        for (&widget, &node) in &self.node_map {
            let layout = self.taffy.layout(node).map_err(map_taffy)?;
            rects.insert(
                widget,
                ComputedRect {
                    x: layout.location.x,
                    y: layout.location.y,
                    width: layout.size.width,
                    height: layout.size.height,
                },
            );
        }

        Ok(LayoutSnapshot {
            root: self.root_widget,
            rects,
        })
    }
}

/// Compute layout by rebuilding the engine tree for one pass.
///
/// This is useful for smoke paths and cold benchmarks. Repeated layout should
/// use [`PreparedLayoutTree`] instead.
pub fn compute_layout_cold(
    tree: &WidgetTree,
    viewport: LayoutViewport,
) -> Result<LayoutSnapshot, LayoutError> {
    compute_layout_cold_measured(tree, viewport, &no_text_measurement)
}

/// [`compute_layout_cold`] with a real text measurer.
pub fn compute_layout_cold_measured(
    tree: &WidgetTree,
    viewport: LayoutViewport,
    measure: TextMeasurer<'_>,
) -> Result<LayoutSnapshot, LayoutError> {
    let mut taffy = TaffyTree::<TextRun>::new();
    let root = tree.root();
    let mut node_map = BTreeMap::new();
    let child_index = child_index(tree);
    let root_node = build_taffy_node(
        tree,
        root,
        viewport,
        &child_index,
        &mut taffy,
        &mut node_map,
    )?;

    taffy
        .compute_layout_with_measure(
            root_node,
            Size {
                width: AvailableSpace::Definite(viewport.width),
                height: AvailableSpace::Definite(viewport.height),
            },
            |known, available, _node, run, _style| {
                measure_text_leaf(known, available, run, measure)
            },
        )
        .map_err(map_taffy)?;

    let mut rects = BTreeMap::new();
    for (widget, node) in node_map {
        let layout = taffy.layout(node).map_err(map_taffy)?;
        rects.insert(
            widget,
            ComputedRect {
                x: layout.location.x,
                y: layout.location.y,
                width: layout.size.width,
                height: layout.size.height,
            },
        );
    }

    Ok(LayoutSnapshot { root, rects })
}

/// Return a widget rectangle in root-window coordinates.
pub fn absolute_rect(
    tree: &WidgetTree,
    snapshot: &LayoutSnapshot,
    widget: WidgetId,
) -> Option<ComputedRect> {
    let mut rect = snapshot.rect(widget)?;
    let mut cursor = tree.node(widget)?.parent;
    while let Some(parent) = cursor {
        let parent_rect = snapshot.rect(parent)?;
        rect.x += parent_rect.x;
        rect.y += parent_rect.y;
        cursor = tree.node(parent)?.parent;
    }
    Some(rect)
}

/// Find the deepest widget that contains the point.
pub fn hit_test(
    tree: &WidgetTree,
    snapshot: &LayoutSnapshot,
    point: LayoutPoint,
) -> Option<HitTestResult> {
    let mut best = None;
    for &widget in snapshot.rects().keys() {
        let rect = absolute_rect(tree, snapshot, widget)?;
        if !rect.contains(point) {
            continue;
        }
        let depth = widget_depth(tree, widget)?;
        let candidate = HitTestResult {
            widget,
            rect,
            depth,
        };
        if best.is_none_or(|current: HitTestResult| {
            candidate.depth > current.depth
                || (candidate.depth == current.depth && candidate.widget > current.widget)
        }) {
            best = Some(candidate);
        }
    }
    best
}

/// Every widget's children, in the tree's order, built in one pass.
///
/// `WidgetTree` is flat with parent pointers, so asking one node for its
/// children walks the whole tree. Anything that asks per node builds this
/// once instead: asking per node per frame is what made placing a 2,000-row
/// list cost 14 s before its first frame (K-1135).
pub fn child_index(tree: &WidgetTree) -> BTreeMap<WidgetId, Vec<WidgetId>> {
    let mut children: BTreeMap<WidgetId, Vec<WidgetId>> = BTreeMap::new();
    for node in tree.nodes().values() {
        if let Some(parent) = node.parent {
            children.entry(parent).or_default().push(node.id);
        }
    }
    children
}

/// What a leaf needs to measure itself: its text and the size it is drawn at.
///
/// Carried as taffy node context so the measure function can see it. `None`
/// for every node that is not a text leaf.
type TextRun = Option<(String, f32)>;

/// The font size assumed for a label whose style does not name one.
///
/// Matches the default the painters use, so an unstyled label measures as it
/// draws.
pub const DEFAULT_TEXT_SIZE: f32 = 14.0;

/// Measures a run of text the way the host will actually draw it.
///
/// Layout owns geometry and knows nothing about fonts; the painter owns fonts
/// and knows nothing about layout. This is the seam between them. A host that
/// can measure text passes one in; anything else gets [`no_text_measurement`]
/// and the old zero-width behaviour, which is wrong but is what it had before.
pub type TextMeasurer<'a> = &'a dyn Fn(&str, f32) -> Option<(f32, f32)>;

/// A measurer for callers with no font stack: every run measures as nothing.
///
/// This is the pre-K-412 behaviour and it is preserved deliberately for tests
/// and for hosts with no text engine. It is not a good default for a real
/// window: a centred label measured at zero width is placed with its left edge
/// on the centre line and draws off to the right of it.
pub fn no_text_measurement(_text: &str, _size: f32) -> Option<(f32, f32)> {
    None
}

/// Measure a text leaf with whatever the caller supplied.
///
/// Without this every Text node measured zero wide, so a centred line was
/// placed with its left edge exactly on the centre line and the glyphs ran off
/// to the right of it -- centring that was arithmetically perfect and visibly
/// wrong (K-412). Anything that hugs a label had the same zero width.
fn measure_text_leaf(
    known: Size<Option<f32>>,
    available: Size<AvailableSpace>,
    run: Option<&mut TextRun>,
    measure: TextMeasurer<'_>,
) -> Size<f32> {
    // An explicit width and height always win; nothing needs measuring.
    if let (Some(width), Some(height)) = (known.width, known.height) {
        return Size { width, height };
    }
    let Some(Some((text, font_size))) = run else {
        return Size {
            width: known.width.unwrap_or(0.0),
            height: known.height.unwrap_or(0.0),
        };
    };
    let Some((mut width, height)) = measure(text, *font_size) else {
        return Size {
            width: known.width.unwrap_or(0.0),
            height: known.height.unwrap_or(0.0),
        };
    };
    // Never claim more width than the caller has room for: a long label in a
    // narrow column should wrap or clip, not push its parent wider.
    if known.width.is_none() {
        if let AvailableSpace::Definite(space) = available.width {
            width = width.min(space.max(0.0));
        }
    }
    Size {
        width: known.width.unwrap_or(width),
        height: known.height.unwrap_or(height),
    }
}

fn build_taffy_node(
    tree: &WidgetTree,
    widget: WidgetId,
    viewport: LayoutViewport,
    child_index: &BTreeMap<WidgetId, Vec<WidgetId>>,
    taffy: &mut TaffyTree<TextRun>,
    node_map: &mut BTreeMap<WidgetId, NodeId>,
) -> Result<NodeId, LayoutError> {
    let node = tree
        .node(widget)
        .ok_or(LayoutError::MissingWidget { id: widget.get() })?;
    let children = child_index
        .get(&widget)
        .into_iter()
        .flatten()
        .map(|&child| build_taffy_node(tree, child, viewport, child_index, taffy, node_map))
        .collect::<Result<Vec<_>, _>>()?;
    // A tab strip shows one panel at a time. Everything else in the tree is
    // always laid out, so this is the only place visibility is decided.
    let hidden = parent_hides_this_child(tree, child_index, node);
    let full_bleed = is_full_bleed_parent(tree, child_index, widget);
    let mut style = taffy_style_for(node, widget == tree.root(), viewport, full_bleed);
    if hidden {
        style.display = Display::None;
    }
    // A child of an Overlay is pinned to the single cell.
    //
    // Declaring one row and one column is not enough on its own: taffy
    // auto-places the second child into an IMPLICIT row after the first, so
    // the scene got the window and the HUD got a zero-height strip below it.
    // Naming line 1 for both axes puts every child in the same cell, which is
    // what makes them overlap.
    if is_overlay_child(tree, node) {
        style.grid_row = taffy::geometry::Line {
            start: taffy::style::GridPlacement::Line(1.into()),
            end: taffy::style::GridPlacement::Auto,
        };
        style.grid_column = taffy::geometry::Line {
            start: taffy::style::GridPlacement::Line(1.into()),
            end: taffy::style::GridPlacement::Auto,
        };
    }

    // Where the widget sits inside the space its parent gave it.
    //
    // Without it every overlay child starts at the top-left and padding is the
    // only lever -- and padding changes the PARENT'S size, which in an overlay
    // resizes everything sharing the cell: 790 pixels of it stretched a scene
    // canvas past the window (K-410).
    //
    // Which taffy property carries a direction depends on the PARENT'S layout
    // model, and the two disagree:
    //
    //   grid  -- `align_self` is the row (vertical), `justify_self` the
    //            column (horizontal). An Overlay is a grid, so its children
    //            take this path.
    //   flex  -- `justify_self` means nothing at all. A column's cross axis is
    //            horizontal and `align_self` is the only lever; its main axis
    //            is controlled by the PARENT's `justify_content`, not by the
    //            child.
    //
    // Mapping every parent as a grid is what made `TopCentre` on a Stack's
    // children do exactly nothing: `justify_self` was set and ignored, so the
    // menu rows stayed left-aligned and the block hung off to one side, with
    // only the widest line near the middle (measured at +66, +91 and +371
    // pixels off centre in a 3200-wide frame).
    if let Some((row, col)) = node.style.place.axes() {
        if parent_is_grid(tree, node) {
            style.align_self = Some(align_of(row));
            style.justify_self = Some(align_of(col));
        } else {
            // A flex COLUMN, which every non-Grid container in the widget set
            // is: the cross axis is horizontal, so the column direction is the
            // one `align_self` can express.
            style.align_self = Some(align_of(col));
        }
    }
    let taffy_node = if children.is_empty() {
        // A text leaf carries its run so the measure function can size it.
        let run: TextRun = match (node.kind, node.label.as_deref()) {
            (WidgetKind::Text, Some(label)) if !label.is_empty() => {
                // At the person's text size (IC-925), as the painters draw it.
                let size = node
                    .style
                    .text
                    .and_then(|t| t.sanitized().size)
                    .unwrap_or(DEFAULT_TEXT_SIZE)
                    * krate_adapter_common::ui::widget_look().text_scale;
                Some((String::from(label), size))
            }
            _ => None,
        };
        taffy.new_leaf_with_context(style, run).map_err(map_taffy)?
    } else {
        taffy
            .new_with_children(style, &children)
            .map_err(map_taffy)?
    };

    node_map.insert(widget, taffy_node);
    Ok(taffy_node)
}

/// Whether this node's parent is an Overlay, so it must be pinned to the one
/// cell rather than auto-placed into a row of its own.
/// Whether this node's parent lays out as a grid, so `justify_self` means
/// something on it.
///
/// Overlay and Grid are the grid-shaped containers; every other container in
/// the widget set is a flex column, where `justify_self` is inert.
fn parent_is_grid(tree: &WidgetTree, node: &WidgetNode) -> bool {
    node.parent
        .and_then(|parent| tree.node(parent))
        .is_some_and(|parent| matches!(parent.kind, WidgetKind::Overlay | WidgetKind::Grid))
}

fn is_overlay_child(tree: &WidgetTree, node: &WidgetNode) -> bool {
    node.parent
        .and_then(|parent| tree.node(parent))
        .is_some_and(|parent| parent.kind == WidgetKind::Overlay)
}

/// Whether this node is a `tabs` panel that is not the selected one.
///
/// `tabs` was declared in the widget set and implemented by no host, so an app
/// that asked for one was refused everywhere. The only thing it needs beyond
/// any other container is that unselected panels take no space -- the node
/// model already carries `selected`, and Taffy already has `Display::None`, so
/// the widget is a visibility rule rather than new drawing on three hosts.
///
/// A `tabs` with no `selected` shows its first panel, because a tab strip that
/// shows nothing looks broken rather than empty.
fn parent_hides_this_child(
    tree: &WidgetTree,
    child_index: &BTreeMap<WidgetId, Vec<WidgetId>>,
    node: &WidgetNode,
) -> bool {
    let Some(parent_id) = node.parent else {
        return false;
    };
    let Some(parent) = tree.node(parent_id) else {
        return false;
    };
    if parent.kind != WidgetKind::Tabs {
        return false;
    }
    let Some(siblings) = child_index.get(&parent_id) else {
        return false;
    };
    let Some(position) = siblings.iter().position(|id| *id == node.id) else {
        return false;
    };
    let selected = parent.selected.unwrap_or(0) as usize;
    position != selected
}

/// Whether a widget is inside a tab panel that is not the selected one, and so
/// should not be drawn at all.
///
/// The layout collapses an unselected panel to `Display::None`, which zeroes
/// its own box -- but a drawn host builds a placement per widget from the tree,
/// and a control nested in a hidden panel still resolves to a rectangle near
/// the origin. Without this check every tab's controls paint on top of each
/// other. Native hosts get the same answer through their real view hierarchy;
/// this gives the drawn painters the same truth. Walks every ancestor, so a
/// control several containers deep inside a hidden panel is still hidden.
pub fn is_hidden_by_tabs(tree: &WidgetTree, widget: WidgetId) -> bool {
    is_hidden_by_tabs_in(tree, &child_index(tree), widget)
}

/// [`is_hidden_by_tabs`] with a [`child_index`] the caller built once, for
/// asking about every widget of a tree (K-1135).
pub fn is_hidden_by_tabs_in(
    tree: &WidgetTree,
    index: &BTreeMap<WidgetId, Vec<WidgetId>>,
    widget: WidgetId,
) -> bool {
    let mut cursor = Some(widget);
    while let Some(id) = cursor {
        let Some(node) = tree.node(id) else {
            return false;
        };
        if parent_hides_this_child(tree, index, node) {
            return true;
        }
        cursor = node.parent;
    }
    false
}

fn taffy_style_for(
    node: &WidgetNode,
    is_root: bool,
    viewport: LayoutViewport,
    full_bleed: bool,
) -> Style {
    taffy_style_from_parts(node.kind, node.style, is_root, viewport, full_bleed)
}

fn taffy_style_from_parts(
    kind: WidgetKind,
    widget_style: WidgetStyle,
    is_root: bool,
    viewport: LayoutViewport,
    full_bleed: bool,
) -> Style {
    let mut size = Size {
        width: dimension_from_option(widget_style.width),
        height: dimension_from_option(widget_style.height),
    };
    if is_root {
        size = Size {
            width: Dimension::from_length(viewport.width),
            height: Dimension::from_length(viewport.height),
        };
    }

    // An Overlay is a one-cell GRID, not a flex container.
    //
    // Every other container divides its space between its children; this one
    // gives each of them all of it. A single-cell grid does that, with each
    // child pinned to line 1 on both axes (see `is_overlay_child`) and
    // stretched to fill -- and it does so without absolute positioning, which
    // would take the children out of the flow and stop the overlay sizing
    // itself from them.
    //
    // Painting order is child order, so the LAST child is on top. That matches
    // how every other container reads its children and how a person describes
    // an overlay: the thing on top is the thing you mention last.
    //
    // The cell is the overlay's own size, never its widest child's: a bare
    // `1fr` grows to its content, so one line of help too long for a phone
    // made the cell wider than the screen, and everything placed on the right
    // went off the edge with it (K-1574). The same holds for the height when
    // the overlay is the window. Inside another container its content still
    // gives it its least height, or a full column would press it flat.
    if matches!(kind, WidgetKind::Overlay) {
        let own_size = || {
            taffy::style_helpers::minmax(
                taffy::style_helpers::length(0.0),
                taffy::style_helpers::fr(1.0),
            )
        };
        let mut style = Style {
            display: Display::Grid,
            grid_template_rows: vec![if is_root {
                own_size()
            } else {
                taffy::style_helpers::fr(1.0)
            }],
            grid_template_columns: vec![own_size()],
            size,
            ..Default::default()
        };
        // An overlay fills its parent unless told otherwise. A HUD over a game
        // that hugged its content would be a strip at the top of the window.
        style.flex_grow = if widget_style.grow == 0.0 && widget_style.height.is_none() {
            1.0
        } else {
            widget_style.grow
        };
        style.padding = taffy::geometry::Rect::length(widget_style.padding.max(0.0));
        if is_root {
            style.size = Size {
                width: Dimension::from_length(viewport.width),
                height: Dimension::from_length(viewport.height),
            };
        }
        return style;
    }

    Style {
        display: Display::Flex,
        flex_direction: flex_direction_for(kind),
        flex_wrap: flex_wrap_for(kind),
        // Content-sized widgets do not grow, whatever the app's boilerplate
        // asked for. A Text label given flex-grow eats half its column and
        // leaves a dead band -- which is exactly what a title above a canvas
        // did, because the common `node()` helper stamps grow: 1.0 on every
        // widget. Text hugs its line; a container or a canvas fills the room.
        // An explicit height still wins for anyone who genuinely wants a tall
        // label.
        flex_grow: if hugs_content(kind) && widget_style.height.is_none() {
            0.0
        } else if wants_to_fill(kind) && widget_style.grow == 0.0 && widget_style.height.is_none() {
            // A canvas or image with no size and no grow is almost certainly
            // meant to fill its space -- a full-window game, a photo viewer.
            // Left at grow 0 it collapses to nothing on the cross axis (a
            // 480x1 strip) and renders blank, which is a trap an app author
            // hits once and cannot see without a screenshot. Default it to
            // fill; an explicit size or grow still wins.
            1.0
        } else {
            widget_style.grow
        },
        // Widgets with an explicit height keep it: Taffy's default
        // flex_shrink of 1 would compress Scroll children to fit their
        // container instead of overflowing it, which makes scrolling
        // impossible.
        flex_shrink: if widget_style.height.is_some() && !is_root {
            0.0
        } else {
            1.0
        },
        // A content-sized widget that no longer grows must not collapse to
        // nothing. The layout has no font metrics, so it cannot measure a
        // line, but a control that lowers to a native view needs a real
        // height or the lowering is refused ("placement needs a non-zero
        // size"). This floor is one standard control row; a Text with its own
        // explicit height overrides it, and a growing container ignores it.
        min_size: if hugs_content(kind) && widget_style.height.is_none() {
            Size {
                width: auto(),
                height: Dimension::from_length(DEFAULT_CONTENT_ROW_HEIGHT),
            }
        } else if kind == WidgetKind::Scroll {
            // A scroll container may be smaller than what it holds -- that is
            // what scrolling is. With an automatic minimum a flex item never
            // shrinks below its content, so a growing scroll area of 500 rows
            // was laid out 19,000 pixels tall inside a 600-pixel window and
            // there was nothing to scroll (K-1070). CSS gives a scroll box a
            // zero minimum for the same reason.
            Size {
                width: auto(),
                height: Dimension::from_length(0.0),
            }
        } else {
            Size {
                width: auto(),
                height: auto(),
            }
        },
        size,
        // Padding: the app's own value wins. When it sets none, a top-level
        // non-canvas layout gets a window inset so content does not touch the
        // frame; a full-bleed canvas root and every inner widget get nothing,
        // so a game still fills the window and a button is not silently fattened.
        padding: {
            let inset = if widget_style.padding > 0.0 {
                widget_style.padding
            } else if is_root && !full_bleed {
                DEFAULT_ROOT_INSET
            } else {
                0.0
            };
            Rect {
                left: LengthPercentage::length(inset),
                right: LengthPercentage::length(inset),
                top: LengthPercentage::length(inset),
                bottom: LengthPercentage::length(inset),
            }
        },
        // Gap: a default line of space between a flowing container's children,
        // unless this is a full-bleed canvas (no gap around a single drawing)
        // or the app set its own padding (it is spacing things itself).
        gap: {
            let gap = if !full_bleed && widget_style.padding == 0.0 && is_gap_container(kind) {
                DEFAULT_CONTAINER_GAP
            } else {
                0.0
            };
            Size {
                width: LengthPercentage::length(gap),
                height: LengthPercentage::length(gap),
            }
        },
        ..Default::default()
    }
}

/// One placement axis, as taffy's own alignment.
fn align_of(a: krate_adapter_common::ui::Align) -> taffy::style::AlignItems {
    use krate_adapter_common::ui::Align;
    match a {
        Align::Start => taffy::style::AlignItems::Start,
        Align::Centre => taffy::style::AlignItems::Center,
        Align::End => taffy::style::AlignItems::End,
    }
}

fn flex_direction_for(kind: WidgetKind) -> FlexDirection {
    if is_region_container(kind) {
        // A region the guest paints into stacks its children like any other
        // column container; the host simply never draws over them.
        return FlexDirection::Column;
    }
    match kind {
        // Tabs stacks like any column: only the selected panel takes space, and
        // it fills the width. Laid out as a row (the old default), the panels
        // sat side by side and the visible one collapsed to zero width, so a
        // whole tab's contents vanished. This is why the settings probe came up
        // blank.
        WidgetKind::Stack
        | WidgetKind::Scroll
        | WidgetKind::ListView
        | WidgetKind::TreeView
        | WidgetKind::Tabs => FlexDirection::Column,
        _ => FlexDirection::Row,
    }
}

/// Whether a container lets its children flow onto another line.
///
/// Only `grid` does. It was declared in the widget set and implemented by no
/// host, so an app that asked for one was refused on every system -- a promise
/// sitting in the codebase with nothing behind it. A grid is a row that wraps,
/// which the same layout engine and the same host container code already
/// handle, so it needs no new drawing anywhere.
fn flex_wrap_for(kind: WidgetKind) -> FlexWrap {
    match kind {
        WidgetKind::Grid => FlexWrap::Wrap,
        _ => FlexWrap::NoWrap,
    }
}

/// Containers that hold a region rather than painting one.
///
/// `canvas` is here because the guest draws its contents itself: the host gives
/// it a rectangle and stays out of it. It was accepted on macOS and refused on
/// Windows and Linux, which is worse than refusing it everywhere -- an app
/// built on the machine that allowed it would fail when it was shared, which is
/// the exact failure Krate exists to remove. Laying it out like any other
/// container is all three hosts need, because none of them paint it.
fn is_region_container(kind: WidgetKind) -> bool {
    matches!(kind, WidgetKind::Canvas)
}

/// Widgets sized by their content, which therefore should not flex-grow.
///
/// Text and its editable cousins have an intrinsic size; a checkbox, a radio,
/// a switch and a progress bar are fixed controls. None of them should stretch
/// to fill a column just because a boilerplate helper set grow on every node.
/// Containers, canvases, lists and images are not here: they are meant to fill
/// the space they are given.
fn hugs_content(kind: WidgetKind) -> bool {
    matches!(
        kind,
        WidgetKind::Text
            | WidgetKind::TextField
            | WidgetKind::Checkbox
            | WidgetKind::Radio
            | WidgetKind::Switch
            | WidgetKind::Progress
            | WidgetKind::Slider
            // A button is as tall as its label, like every other control.
            //
            // Left out, it laid out ZERO pixels high whenever the app did not
            // name a height -- and nobody noticed, because the painter drew
            // the host's blue into an empty rect while the LABEL still
            // appeared: a glyph run draws from its baseline and does not care
            // about the rect it was given. The button looked like a button and
            // had no box. Giving one a background made the gap visible, and
            // this is the gap, not the styling (K-415).
            | WidgetKind::Button
    )
}

fn dimension_from_option(value: Option<f32>) -> Dimension {
    value.map_or(Dimension::AUTO, Dimension::from_length)
}

fn validate_dimension(field: &'static str, value: f32) -> Result<(), LayoutError> {
    validate_finite(field, value)?;
    if value <= 0.0 {
        return Err(LayoutError::InvalidDimension {
            field,
            value: value.to_string(),
        });
    }

    Ok(())
}

fn validate_finite(field: &'static str, value: f32) -> Result<(), LayoutError> {
    if !value.is_finite() {
        return Err(LayoutError::InvalidDimension {
            field,
            value: value.to_string(),
        });
    }

    Ok(())
}

fn widget_depth(tree: &WidgetTree, widget: WidgetId) -> Option<usize> {
    let mut depth = 0;
    let mut cursor = tree.node(widget)?.parent;
    while let Some(parent) = cursor {
        depth += 1;
        cursor = tree.node(parent)?.parent;
    }
    Some(depth)
}

fn map_taffy(err: TaffyError) -> LayoutError {
    LayoutError::Engine(err.to_string())
}

#[cfg(test)]
mod tests {
    use krate_adapter_common::ui::WidgetStyle;

    /// A growing scroll area holding far more than the window stays the
    /// window's size, so there is something to scroll (K-1070:
    /// apps/krate-bigscroll's 500 rows were laid out 19,000 pixels tall).
    #[test]
    fn a_growing_scroll_area_is_no_taller_than_its_window() {
        let id = |raw: u64| WidgetId::new(raw).expect("id");
        let mut tree = WidgetTree::new(WidgetNode::new(id(1), WidgetKind::Stack)).expect("tree");
        let scroll = WidgetNode::new(id(2), WidgetKind::Scroll)
            .with_parent(id(1))
            .with_style(WidgetStyle {
                grow: 1.0,
                ..WidgetStyle::default()
            })
            .expect("style");
        tree.upsert(scroll).expect("scroll");
        for row in 0..500u64 {
            let text = WidgetNode::new(id(10 + row), WidgetKind::Text)
                .with_parent(id(2))
                .with_style(WidgetStyle {
                    height: Some(28.0),
                    ..WidgetStyle::default()
                })
                .expect("style");
            tree.upsert(text).expect("row");
        }
        let layout = compute_layout(&tree, LayoutViewport::new(360.0, 520.0).expect("viewport"))
            .expect("layout");
        let area = layout.rect(id(2)).expect("scroll rect");
        assert!(area.height <= 520.0 && area.height > 400.0, "{area:?}");
        let last = absolute_rect(&tree, &layout, id(509)).expect("last row");
        assert!(
            last.y > 10_000.0,
            "the rows keep their own heights: {last:?}"
        );
    }

    use super::*;

    #[test]
    fn lays_out_stack_children_in_stable_order() {
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut tree = WidgetTree::new(root).expect("tree");
        tree.upsert(fixed_child(2, tree.root(), 100.0, 40.0))
            .expect("first child");
        tree.upsert(fixed_child(3, tree.root(), 100.0, 60.0))
            .expect("second child");

        let layout = compute_layout(&tree, LayoutViewport::new(300.0, 200.0).expect("viewport"))
            .expect("layout");

        assert_eq!(
            layout.rect(WidgetId::new(1).expect("root")),
            Some(ComputedRect {
                x: 0.0,
                y: 0.0,
                width: 300.0,
                height: 200.0,
            })
        );
        let first = layout
            .rect(WidgetId::new(2).expect("first"))
            .expect("first");
        let second = layout
            .rect(WidgetId::new(3).expect("second"))
            .expect("second");
        // Children are inset from the window frame and keep their sizes; order
        // is preserved. The exact numbers come from the default inset and gap,
        // asserted through the constants so the intent stays legible.
        assert_eq!((first.x, first.y), (DEFAULT_ROOT_INSET, DEFAULT_ROOT_INSET));
        assert_eq!((first.width, first.height), (100.0, 40.0));
        assert_eq!(second.x, DEFAULT_ROOT_INSET);
        assert_eq!(second.y, DEFAULT_ROOT_INSET + 40.0 + DEFAULT_CONTAINER_GAP);
        assert_eq!((second.width, second.height), (100.0, 60.0));
    }

    #[test]
    fn a_button_has_height_without_being_told_one() {
        // K-415. Button was missing from `hugs_content`, so with the ordinary
        // `grow: 0` and no explicit height it laid out ZERO pixels tall. The
        // label still drew -- a glyph run paints from its baseline and ignores
        // the rect it was given -- so a button looked right and had no box to
        // paint a background or a border into.
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut tree = WidgetTree::new(root).expect("tree");
        tree.upsert(
            WidgetNode::new(WidgetId::new(2).expect("id"), WidgetKind::Button)
                .with_parent(WidgetId::new(1).expect("root"))
                .with_label(String::from("Open"))
                .expect("label"),
        )
        .expect("button");

        let layout = compute_layout(&tree, LayoutViewport::new(400.0, 300.0).expect("viewport"))
            .expect("layout");
        let r = layout.rect(WidgetId::new(2).expect("id")).expect("rect");
        assert!(
            r.height > 0.0,
            "a button with no explicit height must still have one: {r:?}"
        );
        // And it must be tall enough to be a target, not a hairline.
        assert!(
            r.height >= DEFAULT_CONTENT_ROW_HEIGHT,
            "a button should be at least a content row tall: {r:?}"
        );
    }

    #[test]
    fn a_measured_label_straddles_the_centre_instead_of_starting_at_it() {
        // K-412. Layout has no fonts, so a Text node used to measure zero
        // wide. A zero-width box centred in the window lands EXACTLY on the
        // centre line and the painter then draws the glyphs rightward from
        // there -- so every "centred" line began at the middle rather than
        // straddling it, and the placement looked broken while being right.
        use krate_adapter_common::ui::Placement;

        let build = || {
            let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Overlay);
            let mut tree = WidgetTree::new(root).expect("tree");
            tree.upsert(
                WidgetNode::new(WidgetId::new(2).expect("id"), WidgetKind::Text)
                    .with_parent(WidgetId::new(1).expect("root"))
                    .with_label(String::from("RIVALS"))
                    .expect("label")
                    .with_style(WidgetStyle {
                        place: Placement::Centre,
                        ..WidgetStyle::default()
                    })
                    .expect("style"),
            )
            .expect("line");
            tree
        };
        let tree = build();
        let viewport = LayoutViewport::new(1000.0, 600.0).expect("viewport");

        // Ten pixels per character, so "RIVALS" is 60 wide and the answer is
        // arithmetic rather than a font's opinion.
        let measure = |text: &str, size: f32| Some((text.chars().count() as f32 * 10.0, size));
        let measured = compute_layout_measured(&tree, viewport, &measure).expect("layout");
        let r = measured.rect(WidgetId::new(2).expect("id")).expect("rect");
        assert!(
            (r.width - 60.0).abs() < 0.5,
            "the label must take its measured width, got {r:?}"
        );
        assert!(
            (r.x - 470.0).abs() < 0.5,
            "a 60-wide label centred in 1000 starts at 470, not on the centre \
             line: {r:?}"
        );

        // And the old behaviour is still exactly what it was, so a host with
        // no font stack is not silently changed.
        let unmeasured = compute_layout(&tree, viewport).expect("layout");
        let u = unmeasured
            .rect(WidgetId::new(2).expect("id"))
            .expect("rect");
        assert_eq!(u.width, 0.0, "no measurer means no width: {u:?}");
    }

    #[test]
    fn a_line_inside_a_placed_stack_is_centred_too() {
        // K-410, the second half. Placing the REGION centres the block; a
        // Stack still left-aligns its children, so lines of different widths
        // all start at the same x and only the widest looks centred. Drift's
        // menu showed this as rows hanging off to one side.
        use krate_adapter_common::ui::Placement;

        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Overlay);
        let mut tree = WidgetTree::new(root).expect("tree");
        // The region: a Stack, centred in the overlay, hugging its content.
        tree.upsert(
            WidgetNode::new(WidgetId::new(2).expect("id"), WidgetKind::Stack)
                .with_parent(WidgetId::new(1).expect("root"))
                .with_style(WidgetStyle {
                    place: Placement::Centre,
                    ..WidgetStyle::default()
                })
                .expect("style"),
        )
        .expect("region");
        // Two lines of DIFFERENT widths, both asking to be centred.
        for (id, width) in [(3u64, 400.0_f32), (4, 100.0)] {
            tree.upsert(
                WidgetNode::new(WidgetId::new(id).expect("id"), WidgetKind::Text)
                    .with_parent(WidgetId::new(2).expect("region"))
                    .with_label(String::from("x"))
                    .expect("label")
                    .with_style(WidgetStyle {
                        width: Some(width),
                        height: Some(40.0),
                        place: Placement::TopCentre,
                        ..WidgetStyle::default()
                    })
                    .expect("style"),
            )
            .expect("line");
        }

        let (w, h) = (1000.0_f32, 600.0_f32);
        let layout =
            compute_layout(&tree, LayoutViewport::new(w, h).expect("viewport")).expect("layout");
        // ABSOLUTE rects. `rect()` is relative to the parent, so a line that
        // fills its centred region reads as x = 0 there and looks wrong while
        // being right -- which is exactly how this test first read.
        let at =
            |id: u64| absolute_rect(&tree, &layout, WidgetId::new(id).expect("id")).expect("rect");

        // Both lines must share a centre, and it must be the window's.
        for id in [3u64, 4] {
            let r = at(id);
            let centre = r.x + r.width / 2.0;
            assert!(
                (centre - w / 2.0).abs() < 1.0,
                "line {id} must be centred: centre of {r:?} is {centre}, want {}",
                w / 2.0
            );
        }
    }

    #[test]
    fn placement_puts_an_overlay_child_where_it_asks() {
        // K-410. Every child of an Overlay shares one cell, so without
        // placement each starts at the cell's top-left and the only lever is
        // padding -- which changes the PARENT'S size and so moves everything
        // else in the cell with it.
        //
        // The two that matter for a HUD are the middle and the foot: a
        // countdown digit belongs in the centre of the screen and a prompt at
        // the bottom of it.
        use krate_adapter_common::ui::Placement;

        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Overlay);
        let mut tree = WidgetTree::new(root).expect("tree");
        let put = |tree: &mut WidgetTree, id: u64, place: Placement| {
            tree.upsert(
                WidgetNode::new(WidgetId::new(id).expect("id"), WidgetKind::Text)
                    .with_parent(WidgetId::new(1).expect("root"))
                    .with_label(String::from("x"))
                    .expect("label")
                    .with_style(WidgetStyle {
                        width: Some(200.0),
                        height: Some(40.0),
                        place,
                        ..WidgetStyle::default()
                    })
                    .expect("style"),
            )
            .expect("child");
        };
        put(&mut tree, 2, Placement::Default);
        put(&mut tree, 3, Placement::Centre);
        put(&mut tree, 4, Placement::BottomCentre);

        let (w, h) = (1000.0_f32, 600.0_f32);
        let layout =
            compute_layout(&tree, LayoutViewport::new(w, h).expect("viewport")).expect("layout");
        let at = |id: u64| layout.rect(WidgetId::new(id).expect("id")).expect("rect");

        let corner = at(2);
        let middle = at(3);
        let foot = at(4);

        // The default still starts at the corner, which is what every app
        // written before this relies on.
        assert!(
            corner.x < 1.0 && corner.y < 1.0,
            "an unplaced child must stay where it has always been: {corner:?}"
        );

        // Centre: both axes near the middle, within a pixel of exact.
        let cx = middle.x + middle.width / 2.0;
        let cy = middle.y + middle.height / 2.0;
        assert!(
            (cx - w / 2.0).abs() < 1.0 && (cy - h / 2.0).abs() < 1.0,
            "Centre must land in the middle of the container: centre of \
             {middle:?} is ({cx}, {cy}), want ({}, {})",
            w / 2.0,
            h / 2.0
        );

        // Bottom-centre: centred across, and its BOTTOM edge at the bottom.
        let fx = foot.x + foot.width / 2.0;
        assert!(
            (fx - w / 2.0).abs() < 1.0,
            "BottomCentre must be centred across: {foot:?}"
        );
        assert!(
            ((foot.y + foot.height) - h).abs() < 1.0,
            "BottomCentre must sit ON the bottom edge, not merely below the \
             middle: {foot:?} ends at {}, want {h}",
            foot.y + foot.height
        );
    }

    /// K-1574: a 3D app's help line, too long for a phone, widened the cell
    /// every other child shares, so the buttons placed on the right were cut
    /// off by the window's edge and the scene was wider than the screen.
    #[test]
    fn a_line_too_long_for_the_window_does_not_widen_an_overlay() {
        use krate_adapter_common::ui::Placement;

        let id = |n: u64| WidgetId::new(n).expect("id");
        let mut tree = WidgetTree::new(WidgetNode::new(id(1), WidgetKind::Overlay)).expect("tree");
        tree.upsert(WidgetNode::new(id(2), WidgetKind::Canvas).with_parent(id(1)))
            .expect("scene");
        // A stack of text at the foot, a stack of buttons on the right.
        for (stack, place) in [(3, Placement::BottomLeft), (4, Placement::CentreRight)] {
            tree.upsert(
                WidgetNode::new(id(stack), WidgetKind::Stack)
                    .with_parent(id(1))
                    .with_style(WidgetStyle {
                        padding: 18.0,
                        place,
                        ..WidgetStyle::default()
                    })
                    .expect("style"),
            )
            .expect("stack");
        }
        tree.upsert(
            WidgetNode::new(id(5), WidgetKind::Text)
                .with_parent(id(3))
                .with_label("x".repeat(80))
                .expect("label"),
        )
        .expect("help");
        for button in 6..=10 {
            tree.upsert(
                WidgetNode::new(id(button), WidgetKind::Button)
                    .with_parent(id(4))
                    .with_style(WidgetStyle {
                        width: Some(132.0),
                        height: Some(90.0),
                        ..WidgetStyle::default()
                    })
                    .expect("style"),
            )
            .expect("button");
        }

        // Upright, and turned, where the buttons are taller than the window.
        for (w, h) in [(390.0, 844.0), (844.0, 390.0)] {
            let layout = compute_layout_measured(
                &tree,
                LayoutViewport::new(w, h).expect("viewport"),
                &|text, size| Some((text.len() as f32 * size, size * 1.2)),
            )
            .expect("layout");
            let scene = layout.rect(id(2)).expect("scene");
            assert_eq!(
                (scene.x, scene.y, scene.width, scene.height),
                (0.0, 0.0, w, h),
                "the scene is the window at {w}x{h}"
            );
            let buttons = absolute_rect(&tree, &layout, id(6)).expect("button");
            assert!(
                (buttons.x + buttons.width - (w - 18.0)).abs() < 1.0,
                "the buttons end 18 px inside the window's right edge: {buttons:?} in {w}x{h}"
            );
            let help = absolute_rect(&tree, &layout, id(5)).expect("help");
            assert!(
                help.x + help.width <= w && help.y + help.height <= h,
                "the help line keeps to the window: {help:?} in {w}x{h}"
            );
        }
    }

    #[test]
    fn two_canvases_in_an_overlay_each_get_the_whole_container() {
        // The reason Overlay exists. A 3D app wants a scene on one canvas and
        // a HUD on another, on top. In a Stack the two canvases are laid out
        // one above the other and each gets HALF the window, so the game is
        // squashed into the top half and the HUD floats in the bottom half.
        //
        // In an Overlay both get all of it, at the same origin, and the second
        // one paints over the first.
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Overlay);
        let mut tree = WidgetTree::new(root).expect("tree");
        for id in [2u64, 3] {
            tree.upsert(
                WidgetNode::new(WidgetId::new(id).expect("child"), WidgetKind::Canvas)
                    .with_parent(tree.root()),
            )
            .expect("child");
        }

        let layout = compute_layout(&tree, LayoutViewport::new(400.0, 300.0).expect("viewport"))
            .expect("layout");
        let scene = layout
            .rect(WidgetId::new(2).expect("scene"))
            .expect("scene");
        let hud = layout.rect(WidgetId::new(3).expect("hud")).expect("hud");

        // Same rect, both of them, and it is the whole container.
        assert_eq!(scene, hud, "an overlay gives every child the same rect");
        assert_eq!(
            (scene.width, scene.height),
            (400.0, 300.0),
            "an overlay child fills the container, it does not share it"
        );
        assert_eq!((scene.x, scene.y), (0.0, 0.0));

        // And the contrast that makes the point: the same two canvases in a
        // Stack split the height. If this ever stops being true the assertion
        // above has stopped meaning anything.
        let stack_root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut stack = WidgetTree::new(stack_root).expect("tree");
        for id in [2u64, 3] {
            stack
                .upsert(
                    WidgetNode::new(WidgetId::new(id).expect("child"), WidgetKind::Canvas)
                        .with_parent(stack.root()),
                )
                .expect("child");
        }
        let stacked = compute_layout(&stack, LayoutViewport::new(400.0, 300.0).expect("viewport"))
            .expect("layout");
        let a = stacked.rect(WidgetId::new(2).expect("a")).expect("a");
        let b = stacked.rect(WidgetId::new(3).expect("b")).expect("b");
        assert!(
            a.height < 300.0 && b.y > a.y,
            "a Stack shares the height between the two canvases: {a:?} then {b:?}"
        );
    }

    #[test]
    fn a_text_title_above_a_canvas_hugs_its_line_and_gives_the_rest_to_the_canvas() {
        // The chart bug, pinned. A title and a canvas, both stamped grow: 1.0
        // by the common node() helper. Before the fix they split the window
        // in half and the canvas drew into a dead band; now the text hugs its
        // line and the canvas fills what is left.
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut tree = WidgetTree::new(root).expect("tree");
        tree.upsert(
            WidgetNode::new(WidgetId::new(2).expect("title"), WidgetKind::Text)
                .with_parent(tree.root())
                .with_style(WidgetStyle {
                    grow: 1.0,
                    ..WidgetStyle::default()
                })
                .expect("title style"),
        )
        .expect("title");
        tree.upsert(
            WidgetNode::new(WidgetId::new(3).expect("canvas"), WidgetKind::Canvas)
                .with_parent(tree.root())
                .with_style(WidgetStyle {
                    grow: 1.0,
                    ..WidgetStyle::default()
                })
                .expect("canvas style"),
        )
        .expect("canvas");

        let layout = compute_layout(&tree, LayoutViewport::new(240.0, 200.0).expect("viewport"))
            .expect("layout");
        let title = layout
            .rect(WidgetId::new(2).expect("title"))
            .expect("title rect");
        let canvas = layout
            .rect(WidgetId::new(3).expect("canvas"))
            .expect("canvas rect");

        assert!(
            title.height < 40.0,
            "the title should hug its line, got {}",
            title.height
        );
        // The canvas fills what the title leaves inside the window inset. Even
        // after the default margin and gap it takes the great majority of the
        // height -- the point of the fix is that it is not a half-window band.
        assert!(
            canvas.height > 120.0,
            "the canvas should fill what the title left, got {}",
            canvas.height
        );
        assert!(
            canvas.height > title.height * 3.0,
            "the canvas should dwarf the title, got canvas {} vs title {}",
            canvas.height,
            title.height
        );
    }

    #[test]
    fn grows_children_to_fill_remaining_stack_space() {
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut tree = WidgetTree::new(root).expect("tree");
        tree.upsert(growing_child(2, tree.root()))
            .expect("first child");
        tree.upsert(growing_child(3, tree.root()))
            .expect("second child");

        let layout = compute_layout(&tree, LayoutViewport::new(100.0, 120.0).expect("viewport"))
            .expect("layout");

        let first = layout
            .rect(WidgetId::new(2).expect("first"))
            .expect("first");
        let second = layout
            .rect(WidgetId::new(3).expect("second"))
            .expect("second");
        // Two equal growing children split the height that is left inside the
        // window inset, once the gap between them is taken out. They stay the
        // same size as each other, sit inside the inset, and the second starts
        // one gap below the first.
        let inner_width = 100.0 - 2.0 * DEFAULT_ROOT_INSET;
        let available = 120.0 - 2.0 * DEFAULT_ROOT_INSET - DEFAULT_CONTAINER_GAP;
        assert_eq!((first.x, first.y), (DEFAULT_ROOT_INSET, DEFAULT_ROOT_INSET));
        assert_eq!(first.width, inner_width);
        assert_eq!(first.height, available / 2.0);
        assert_eq!(second.height, first.height);
        assert_eq!(second.x, DEFAULT_ROOT_INSET);
        assert_eq!(second.y, first.y + first.height + DEFAULT_CONTAINER_GAP);
    }

    #[test]
    fn a_grid_wraps_its_children_onto_the_next_row() {
        // `grid` was declared in the widget set and implemented by no host, so
        // an app that asked for one was refused everywhere. It is a row that
        // wraps, which the layout engine already does -- this proves the
        // children actually move to a second row rather than the kind merely
        // being accepted.
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Grid);
        let mut tree = WidgetTree::new(root).expect("tree");
        // Three 40-wide children with a gap between them: in a 140-wide viewport
        // two fit inside the inset (40 + gap + 40), the third wraps to a new row.
        for id in 2..=4 {
            tree.upsert(fixed_child(id, tree.root(), 40.0, 20.0))
                .expect("child");
        }

        let layout = compute_layout(&tree, LayoutViewport::new(140.0, 200.0).expect("viewport"))
            .expect("layout");

        let first = layout.rect(WidgetId::new(2).expect("id")).expect("first");
        let second = layout.rect(WidgetId::new(3).expect("id")).expect("second");
        let third = layout.rect(WidgetId::new(4).expect("id")).expect("third");

        assert_eq!(first.y, second.y, "the first two share a row");
        assert!(
            third.y > first.y,
            "the third child should wrap to a second row, got y={} against {}",
            third.y,
            first.y
        );
        assert_eq!(third.x, first.x, "a wrapped child starts a new row");
    }

    #[test]
    fn a_tab_strip_lays_out_only_the_selected_panel() {
        // `tabs` was declared and implemented by no host. The only thing it
        // needs beyond any other container is that unselected panels take no
        // space -- the node model already carries `selected`, so this is a
        // visibility rule rather than new drawing on three hosts.
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Tabs)
            .with_selected(1)
            .expect("selected");
        let mut tree = WidgetTree::new(root).expect("tree");
        for id in 2..=4 {
            tree.upsert(fixed_child(id, tree.root(), 40.0, 20.0))
                .expect("panel");
        }

        let layout = compute_layout(&tree, LayoutViewport::new(200.0, 200.0).expect("viewport"))
            .expect("layout");

        let first = layout.rect(WidgetId::new(2).expect("id")).expect("first");
        let second = layout.rect(WidgetId::new(3).expect("id")).expect("second");
        let third = layout.rect(WidgetId::new(4).expect("id")).expect("third");

        // Panel index 1 is selected, so it is the one with size.
        assert!(
            second.width > 0.0 && second.height > 0.0,
            "the selected panel is laid out"
        );
        assert_eq!(first.width, 0.0, "an unselected panel takes no width");
        assert_eq!(third.width, 0.0, "an unselected panel takes no width");
    }

    #[test]
    fn a_selected_tab_panel_fills_the_width_and_hides_the_others() {
        // The settings-probe bug: a tab strip laid out as a row put its panels
        // side by side, so the selected panel -- a content-sized container --
        // collapsed to zero width and its controls vanished. Tabs is a column
        // now, so the selected panel fills the width like a stack child does,
        // and is_hidden_by_tabs reports the other panels' contents as hidden.
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Tabs)
            .with_selected(1)
            .expect("selected");
        let mut tree = WidgetTree::new(root).expect("tree");
        // Three content-sized panels (no explicit width), each with a child.
        for panel in 0..3u64 {
            tree.upsert(
                WidgetNode::new(WidgetId::new(10 + panel).expect("panel"), WidgetKind::Stack)
                    .with_parent(tree.root())
                    .with_style(WidgetStyle::default())
                    .expect("panel style"),
            )
            .expect("panel");
            tree.upsert(fixed_child(
                100 + panel,
                WidgetId::new(10 + panel).unwrap(),
                200.0,
                24.0,
            ))
            .expect("control");
        }

        let layout = compute_layout(&tree, LayoutViewport::new(460.0, 400.0).expect("viewport"))
            .expect("layout");
        let selected = layout
            .rect(WidgetId::new(11).expect("panel 1"))
            .expect("rect");
        assert!(
            selected.width > 400.0,
            "the selected panel fills the width, got {}",
            selected.width
        );

        // The control in panel 0 (unselected) is hidden; the one in panel 1 is
        // not. This is what the drawn painter keys on to avoid painting every
        // tab on top of each other.
        assert!(
            is_hidden_by_tabs(&tree, WidgetId::new(100).expect("panel 0 control")),
            "a control in an unselected tab is hidden"
        );
        assert!(
            !is_hidden_by_tabs(&tree, WidgetId::new(101).expect("panel 1 control")),
            "a control in the selected tab is not hidden"
        );
    }

    #[test]
    fn a_tab_strip_with_no_selection_shows_its_first_panel() {
        // A tab strip that shows nothing looks broken rather than empty, so
        // the absence of a selection means the first panel.
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Tabs);
        let mut tree = WidgetTree::new(root).expect("tree");
        for id in 2..=3 {
            tree.upsert(fixed_child(id, tree.root(), 40.0, 20.0))
                .expect("panel");
        }

        let layout = compute_layout(&tree, LayoutViewport::new(200.0, 200.0).expect("viewport"))
            .expect("layout");

        let first = layout.rect(WidgetId::new(2).expect("id")).expect("first");
        let second = layout.rect(WidgetId::new(3).expect("id")).expect("second");
        assert!(first.width > 0.0, "the first panel shows by default");
        assert_eq!(second.width, 0.0, "the rest do not");
    }

    #[test]
    fn a_canvas_with_no_size_or_grow_still_fills_rather_than_collapsing() {
        // The trap a paint app hit: a canvas with grow 0 and no height collapsed
        // to a one-pixel strip and rendered blank. A drawing with no size is
        // meant to fill; default it to grow so an author who forgets grow: 1.0
        // still gets a canvas they can see.
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut tree = WidgetTree::new(root).expect("tree");
        tree.upsert(
            WidgetNode::new(WidgetId::new(2).expect("canvas"), WidgetKind::Canvas)
                .with_parent(tree.root())
                // grow defaults to 0, no width or height set: the trap shape.
                .with_style(WidgetStyle::default())
                .expect("canvas style"),
        )
        .expect("canvas");

        let layout = compute_layout(&tree, LayoutViewport::new(480.0, 360.0).expect("viewport"))
            .expect("layout");
        let canvas = layout
            .rect(WidgetId::new(2).expect("canvas"))
            .expect("canvas rect");
        assert_eq!(
            (canvas.x, canvas.y, canvas.width, canvas.height),
            (0.0, 0.0, 480.0, 360.0),
            "a bare canvas must fill the window, not collapse to a strip"
        );
    }

    #[test]
    fn a_full_bleed_canvas_fills_the_window_but_a_normal_layout_is_inset() {
        // A game or 3D scene fills a window whose only child is a canvas: no
        // border inset, no gap, the drawing reaches every edge. The moment the
        // window holds ordinary widgets instead, they sit inside a margin so
        // nothing touches the frame. Both in one test so the two halves of the
        // rule cannot drift apart.
        let canvas_root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut canvas_tree = WidgetTree::new(canvas_root).expect("tree");
        canvas_tree
            .upsert(
                WidgetNode::new(WidgetId::new(2).expect("canvas"), WidgetKind::Canvas)
                    .with_parent(canvas_tree.root())
                    .with_style(WidgetStyle {
                        grow: 1.0,
                        ..WidgetStyle::default()
                    })
                    .expect("canvas style"),
            )
            .expect("canvas");
        let canvas_layout = compute_layout(
            &canvas_tree,
            LayoutViewport::new(320.0, 240.0).expect("viewport"),
        )
        .expect("layout");
        let canvas = canvas_layout
            .rect(WidgetId::new(2).expect("canvas"))
            .expect("canvas rect");
        assert_eq!(
            (canvas.x, canvas.y, canvas.width, canvas.height),
            (0.0, 0.0, 320.0, 240.0),
            "a canvas-only window must be filled edge to edge"
        );

        let widget_root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut widget_tree = WidgetTree::new(widget_root).expect("tree");
        widget_tree
            .upsert(fixed_child(2, widget_tree.root(), 100.0, 30.0))
            .expect("child");
        let widget_layout = compute_layout(
            &widget_tree,
            LayoutViewport::new(320.0, 240.0).expect("viewport"),
        )
        .expect("layout");
        let child = widget_layout
            .rect(WidgetId::new(2).expect("child"))
            .expect("child rect");
        assert_eq!(
            (child.x, child.y),
            (DEFAULT_ROOT_INSET, DEFAULT_ROOT_INSET),
            "an ordinary widget must sit inside the window inset"
        );
    }

    #[test]
    fn a_stack_does_not_wrap() {
        // The other half of the same claim: wrapping is specific to grid, not
        // something the change turned on for every container.
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut tree = WidgetTree::new(root).expect("tree");
        for id in 2..=4 {
            tree.upsert(fixed_child(id, tree.root(), 40.0, 20.0))
                .expect("child");
        }

        let layout = compute_layout(&tree, LayoutViewport::new(100.0, 200.0).expect("viewport"))
            .expect("layout");

        // A stack is a column, so every child is on its own row already and
        // they share a left edge.
        let first = layout.rect(WidgetId::new(2).expect("id")).expect("first");
        let second = layout.rect(WidgetId::new(3).expect("id")).expect("second");
        assert_eq!(first.x, second.x);
        assert!(second.y > first.y);
    }

    #[test]
    fn rejects_invalid_viewports() {
        assert_eq!(
            LayoutViewport::new(0.0, 100.0),
            Err(LayoutError::InvalidDimension {
                field: "viewport width",
                value: "0".to_string(),
            })
        );
    }

    #[test]
    fn lays_out_nested_children_with_parent_offsets() {
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut tree = WidgetTree::new(root).expect("tree");
        let container = WidgetNode::new(WidgetId::new(2).expect("container"), WidgetKind::Stack)
            .with_parent(tree.root())
            .with_style(WidgetStyle {
                width: Some(160.0),
                height: Some(80.0),
                padding: 8.0,
                ..WidgetStyle::default()
            })
            .expect("style");
        tree.upsert(container).expect("container");
        tree.upsert(fixed_child(
            3,
            WidgetId::new(2).expect("container"),
            100.0,
            24.0,
        ))
        .expect("child");

        let layout = compute_layout(&tree, LayoutViewport::new(300.0, 200.0).expect("viewport"))
            .expect("layout");

        // The container sits inside the root's default window inset; its own
        // fixed size is unchanged. The child sits at the container's own 8px
        // padding, measured from the container's inset origin.
        assert_eq!(
            layout.rect(WidgetId::new(2).expect("container")),
            Some(ComputedRect {
                x: DEFAULT_ROOT_INSET,
                y: DEFAULT_ROOT_INSET,
                width: 160.0,
                height: 80.0,
            })
        );
        // This rect is relative to the container, so it reflects the
        // container's own 8px padding only -- the root inset shifts the
        // container, not the child within it.
        assert_eq!(
            layout.rect(WidgetId::new(3).expect("child")),
            Some(ComputedRect {
                x: 8.0,
                y: 8.0,
                width: 100.0,
                height: 24.0,
            })
        );
    }

    #[test]
    fn returns_absolute_rects_for_nested_children() {
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut tree = WidgetTree::new(root).expect("tree");
        let container = WidgetNode::new(WidgetId::new(2).expect("container"), WidgetKind::Stack)
            .with_parent(tree.root())
            .with_style(WidgetStyle {
                width: Some(160.0),
                height: Some(80.0),
                padding: 8.0,
                ..WidgetStyle::default()
            })
            .expect("style");
        tree.upsert(container).expect("container");
        tree.upsert(fixed_child(
            3,
            WidgetId::new(2).expect("container"),
            100.0,
            24.0,
        ))
        .expect("child");

        let layout = compute_layout(&tree, LayoutViewport::new(300.0, 200.0).expect("viewport"))
            .expect("layout");

        // Absolute position folds in the root inset and the container's own
        // padding: the child lands at inset + 8 on both axes.
        assert_eq!(
            absolute_rect(&tree, &layout, WidgetId::new(3).expect("child")),
            Some(ComputedRect {
                x: DEFAULT_ROOT_INSET + 8.0,
                y: DEFAULT_ROOT_INSET + 8.0,
                width: 100.0,
                height: 24.0,
            })
        );
    }

    #[test]
    fn hit_test_returns_deepest_widget_containing_point() {
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut tree = WidgetTree::new(root).expect("tree");
        let container = WidgetNode::new(WidgetId::new(2).expect("container"), WidgetKind::Stack)
            .with_parent(tree.root())
            .with_style(WidgetStyle {
                width: Some(160.0),
                height: Some(80.0),
                padding: 8.0,
                ..WidgetStyle::default()
            })
            .expect("style");
        tree.upsert(container).expect("container");
        tree.upsert(fixed_child(
            3,
            WidgetId::new(2).expect("container"),
            100.0,
            24.0,
        ))
        .expect("child");

        let layout = compute_layout(&tree, LayoutViewport::new(300.0, 200.0).expect("viewport"))
            .expect("layout");
        // The child now sits at inset + container padding, so aim a few pixels
        // inside that combined offset to land on it rather than in the frame or
        // the container's own padding band.
        let inside = DEFAULT_ROOT_INSET + 8.0 + 4.0;
        let hit = hit_test(
            &tree,
            &layout,
            LayoutPoint::new(inside, inside).expect("point"),
        )
        .expect("hit");

        assert_eq!(hit.widget, WidgetId::new(3).expect("child"));
        assert_eq!(hit.depth, 2);
    }

    #[test]
    fn hit_test_returns_none_outside_root() {
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let tree = WidgetTree::new(root).expect("tree");
        let layout = compute_layout(&tree, LayoutViewport::new(100.0, 100.0).expect("viewport"))
            .expect("layout");

        assert_eq!(
            hit_test(
                &tree,
                &layout,
                LayoutPoint::new(120.0, 40.0).expect("point")
            ),
            None
        );
    }

    #[test]
    fn computes_100_generated_layout_shapes() {
        for shape in 0..100 {
            let tree = generated_tree(shape);
            let viewport = LayoutViewport::new(
                240.0 + f32::from(shape % 9) * 13.0,
                180.0 + f32::from(shape % 7) * 17.0,
            )
            .expect("viewport");
            let layout = compute_layout(&tree, viewport).expect("layout");
            let root_rect = layout.rect(tree.root()).expect("root rect");

            assert_eq!(layout.rects().len(), tree.nodes().len(), "shape {shape}");
            assert_eq!(root_rect.width, viewport.width, "shape {shape}");
            assert_eq!(root_rect.height, viewport.height, "shape {shape}");
        }
    }

    #[test]
    fn prepared_tree_recomputes_with_new_viewport() {
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut tree = WidgetTree::new(root).expect("tree");
        tree.upsert(growing_child(2, tree.root())).expect("child");
        let mut prepared = PreparedLayoutTree::new(&tree).expect("prepared");

        let first = prepared
            .compute(LayoutViewport::new(100.0, 120.0).expect("viewport"))
            .expect("first layout");
        let second = prepared
            .compute(LayoutViewport::new(240.0, 300.0).expect("viewport"))
            .expect("second layout");

        assert_eq!(
            first.rect(tree.root()).expect("first root"),
            ComputedRect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 120.0,
            }
        );
        assert_eq!(
            second.rect(tree.root()).expect("second root"),
            ComputedRect {
                x: 0.0,
                y: 0.0,
                width: 240.0,
                height: 300.0,
            }
        );
    }

    fn fixed_child(id: u64, parent: WidgetId, width: f32, height: f32) -> WidgetNode {
        WidgetNode::new(WidgetId::new(id).expect("id"), WidgetKind::Text)
            .with_parent(parent)
            .with_style(WidgetStyle {
                width: Some(width),
                height: Some(height),
                ..WidgetStyle::default()
            })
            .expect("style")
    }

    fn growing_child(id: u64, parent: WidgetId) -> WidgetNode {
        // A Stack, not Text: content-sized widgets no longer grow, so a helper
        // that must fill space uses a container that is meant to.
        WidgetNode::new(WidgetId::new(id).expect("id"), WidgetKind::Stack)
            .with_parent(parent)
            .with_style(WidgetStyle {
                grow: 1.0,
                ..WidgetStyle::default()
            })
            .expect("style")
    }

    fn generated_tree(shape: u8) -> WidgetTree {
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let mut tree = WidgetTree::new(root).expect("tree");
        let node_count = 8 + usize::from(shape % 17);
        let branch = 2 + u64::from(shape % 4);

        for id in 2..=node_count as u64 {
            let parent = WidgetId::new(((id - 2) / branch) + 1).expect("parent");
            let kind = match (id + u64::from(shape)) % 9 {
                0 => WidgetKind::Stack,
                1 => WidgetKind::Scroll,
                2 => WidgetKind::ListView,
                3 => WidgetKind::Button,
                4 => WidgetKind::TextField,
                5 => WidgetKind::TextArea,
                6 => WidgetKind::Checkbox,
                7 => WidgetKind::Canvas,
                _ => WidgetKind::Text,
            };
            let style = WidgetStyle {
                width: ((id + u64::from(shape)) % 3 == 0)
                    .then_some(40.0 + f32::from((id % 7) as u8) * 11.0),
                height: ((id + u64::from(shape)) % 4 == 0)
                    .then_some(20.0 + f32::from((id % 5) as u8) * 7.0),
                grow: if id % 5 == 0 { 1.0 } else { 0.0 },
                padding: f32::from(((id + u64::from(shape)) % 3) as u8),
                // Layout does not read the text style; a label's ink and size
                // are the painters' business.
                ..WidgetStyle::default()
            };
            let node = WidgetNode::new(WidgetId::new(id).expect("id"), kind)
                .with_parent(parent)
                .with_style(style)
                .expect("style");
            tree.upsert(node).expect("node");
        }

        tree
    }
}
