//! Column definitions, ordering, visibility and persisted widths for the
//! Processes and Details tables. The tables are user-customizable: dividers
//! resize columns, headers can be dragged to reorder them, columns can be
//! hidden or shown from the header menu, and all of it is saved to settings.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use gpui_kit::component::StyledExt as _;
use gpui_kit::*;

use crate::theme::Palette;

/// Left and right padding around table columns (`px_5` + `pr_7`).
pub const TABLE_PAD_LEFT: f32 = 20.0;
pub const TABLE_PAD_RIGHT: f32 = 28.0;
pub const TABLE_PAD_X: f32 = TABLE_PAD_LEFT + TABLE_PAD_RIGHT;

pub const MIN_COL_WIDTH: f32 = 44.0;
pub const MAX_COL_WIDTH: f32 = 1400.0;

pub trait Column: Copy + Eq + Hash + 'static {
    const ALL: &'static [Self];

    fn key(self) -> &'static str;
    fn label(self) -> &'static str;
    fn default_width(self) -> f32;
    /// Columns that are opt-in start hidden until the user enables them.
    fn default_visible(self) -> bool {
        true
    }
    fn min_width(self) -> f32 {
        MIN_COL_WIDTH
    }
    fn parse_key(key: &str) -> Option<Self>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProcColumn {
    Name,
    Status,
    Cpu,
    Memory,
    Disk,
    Network,
    Gpu,
    GpuMemory,
    GpuEngine,
}

impl ProcColumn {
    pub fn right_aligned(self) -> bool {
        matches!(
            self,
            Self::Cpu
                | Self::Memory
                | Self::Disk
                | Self::Network
                | Self::Gpu
                | Self::GpuMemory
        )
    }
}

impl Column for ProcColumn {
    const ALL: &'static [Self] = &[
        Self::Name,
        Self::Status,
        Self::Cpu,
        Self::Memory,
        Self::Disk,
        Self::Network,
        Self::Gpu,
        Self::GpuMemory,
        Self::GpuEngine,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Status => "status",
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::Disk => "disk",
            Self::Network => "network",
            Self::Gpu => "gpu",
            Self::GpuMemory => "gpu_memory",
            Self::GpuEngine => "gpu_engine",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Status => "Status",
            Self::Cpu => "CPU",
            Self::Memory => "Memory",
            Self::Disk => "Disk",
            Self::Network => "Network",
            Self::Gpu => "GPU",
            Self::GpuMemory => "GPU memory",
            Self::GpuEngine => "GPU engine",
        }
    }

    fn default_width(self) -> f32 {
        match self {
            Self::Name => 500.0,
            Self::Status => 68.0,
            Self::Cpu => 78.0,
            Self::Memory => 106.0,
            Self::Disk => 94.0,
            Self::Network => 94.0,
            Self::Gpu => 68.0,
            Self::GpuMemory => 106.0,
            Self::GpuEngine => 108.0,
        }
    }

    fn default_visible(self) -> bool {
        !matches!(self, Self::GpuMemory | Self::GpuEngine)
    }

    fn min_width(self) -> f32 {
        match self {
            Self::Name => 140.0,
            Self::Status => 52.0,
            Self::Cpu => 56.0,
            Self::Memory => 72.0,
            Self::Disk => 72.0,
            Self::Network => 72.0,
            Self::Gpu => 56.0,
            Self::GpuMemory => 84.0,
            Self::GpuEngine => 84.0,
        }
    }

    fn parse_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DetailColumn {
    Name,
    Pid,
    Status,
    User,
    Cpu,
    Memory,
    Description,
    Handles,
    Threads,
    Priority,
}

impl DetailColumn {
    pub fn right_aligned(self) -> bool {
        matches!(
            self,
            Self::Cpu | Self::Memory | Self::Disk | Self::Network | Self::Gpu | Self::GpuMemory
        )
    }
}

impl Column for DetailColumn {
    const ALL: &'static [Self] = &[
        Self::Name,
        Self::Pid,
        Self::Status,
        Self::User,
        Self::Cpu,
        Self::Memory,
        Self::Description,
        Self::Handles,
        Self::Threads,
        Self::Priority,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Pid => "pid",
            Self::Status => "status",
            Self::User => "user",
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::Description => "description",
            Self::Handles => "handles",
            Self::Threads => "threads",
            Self::Priority => "priority",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Pid => "PID",
            Self::Status => "Status",
            Self::User => "User name",
            Self::Cpu => "CPU",
            Self::Memory => "Memory",
            Self::Description => "Description",
            Self::Handles => "Handles",
            Self::Threads => "Threads",
            Self::Priority => "Priority",
        }
    }

    fn default_width(self) -> f32 {
        match self {
            Self::Name => 250.0,
            Self::Pid => 62.0,
            Self::Status => 80.0,
            Self::User => 90.0,
            Self::Cpu => 58.0,
            Self::Memory => 90.0,
            Self::Description => 180.0,
            Self::Handles => 62.0,
            Self::Threads => 60.0,
            Self::Priority => 76.0,
        }
    }

    fn min_width(self) -> f32 {
        match self {
            Self::Name => 110.0,
            Self::Pid => 50.0,
            Self::Status => 60.0,
            Self::User => 60.0,
            Self::Cpu => 52.0,
            Self::Memory => 64.0,
            Self::Description => 80.0,
            Self::Handles => 54.0,
            Self::Threads => 54.0,
            Self::Priority => 64.0,
        }
    }

    fn parse_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnTable {
    Processes,
    Details,
}

/// Payload of a column-header drag; the ghost follows the pointer.
#[derive(Clone)]
pub struct ColumnDrag {
    pub table: ColumnTable,
    pub key: String,
    pub label: String,
    pub width: Pixels,
}

impl Render for ColumnDrag {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::global(cx);
        let mut ghost = div()
            .px_3()
            .py_1()
            .rounded(px(4.))
            .border_1()
            .border_color(pal.accent)
            .bg(pal.surface_alt)
            .text_size(px(12.))
            .font_medium()
            .text_color(pal.text)
            .opacity(0.92)
            .child(self.label.clone());
        ghost = ghost.w(px(self.width.as_f32().clamp(64.0, 220.0)));
        ghost
    }
}

/// Drag payload attached to a resize divider so move events can be routed to
/// the owning table.
#[derive(Clone, Copy)]
pub struct ResizeDrag(pub ColumnTable);

impl Render for ResizeDrag {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Where a divider drag started, so the new width follows the pointer offset.
#[derive(Clone, Debug)]
pub struct ResizeOrigin {
    pub key: String,
    pub origin_x: Pixels,
    pub start_width: f32,
}

fn clamp_width<T: Column>(col: T, width: f32) -> f32 {
    if !width.is_finite() {
        return col.default_width();
    }
    width.clamp(col.min_width().max(MIN_COL_WIDTH), MAX_COL_WIDTH)
}

fn round_width(width: f32) -> f32 {
    (width * 10.0).round() / 10.0
}

fn default_hidden<T: Column>() -> HashSet<T> {
    T::ALL
        .iter()
        .copied()
        .filter(|c| !c.default_visible())
        .collect()
}

/// Ordered columns, their pixel widths and visibility for one table.
#[derive(Clone, Debug)]
pub struct ColumnLayout<T: Column> {
    /// All columns in display order, including hidden ones (so a hidden column
    /// reappears in its original spot when shown again).
    order: Vec<T>,
    widths: HashMap<T, f32>,
    hidden: HashSet<T>,
}

impl<T: Column> ColumnLayout<T> {
    /// Build a layout from persisted data, dropping unknown/duplicate keys,
    /// appending any missing columns in their default position, clamping widths
    /// to each column's limits, and making sure at least one column is visible.
    pub fn from_settings(
        order_keys: &[String],
        saved_widths: &HashMap<String, f32>,
        hidden_keys: &[String],
    ) -> Self {
        let mut order = Vec::with_capacity(T::ALL.len());
        for key in order_keys {
            if let Some(col) = T::parse_key(key) {
                if !order.contains(&col) {
                    order.push(col);
                }
            }
        }
        for &col in T::ALL {
            if !order.contains(&col) {
                order.push(col);
            }
        }
        let mut widths = HashMap::new();
        for &col in T::ALL {
            let width = saved_widths
                .get(col.key())
                .copied()
                .unwrap_or_else(|| col.default_width());
            widths.insert(col, clamp_width(col, width));
        }
        let mut hidden: HashSet<T> = hidden_keys
            .iter()
            .filter_map(|key| T::parse_key(key))
            .collect();
        if T::ALL.iter().all(|col| hidden.contains(col)) {
            hidden.remove(&T::ALL[0]);
        }
        Self {
            order,
            widths,
            hidden,
        }
    }

    pub fn default_layout() -> Self {
        let hidden: Vec<String> = default_hidden::<T>()
            .iter()
            .map(|c| c.key().to_string())
            .collect();
        Self::from_settings(&[], &HashMap::new(), &hidden)
    }

    /// All columns in order, visible or not.
    pub fn order(&self) -> &[T] {
        &self.order
    }

    pub fn is_visible(&self, col: T) -> bool {
        !self.hidden.contains(&col)
    }

    pub fn width_f32(&self, col: T) -> f32 {
        self.widths
            .get(&col)
            .copied()
            .unwrap_or_else(|| col.default_width())
    }

    pub fn width(&self, col: T) -> Pixels {
        px(self.width_f32(col))
    }

    fn visible_cols(&self) -> Vec<T> {
        self.order
            .iter()
            .copied()
            .filter(|c| !self.hidden.contains(c))
            .collect()
    }

    /// Visible columns paired with their resolved widths, in display order.
    pub fn items(&self) -> Vec<(T, Pixels)> {
        self.visible_cols()
            .into_iter()
            .map(|c| (c, self.width(c)))
            .collect()
    }

    pub fn index_of_key(&self, key: &str) -> Option<usize> {
        self.order.iter().position(|c| c.key() == key)
    }

    /// Hide or show a column. Refuses to hide the last visible column.
    /// Returns whether visibility changed.
    pub fn set_visible(&mut self, col: T, visible: bool) -> bool {
        if visible {
            self.hidden.remove(&col)
        } else {
            if col_is_only_visible(&self.order, &self.hidden, col) {
                return false;
            }
            self.hidden.insert(col)
        }
    }

    pub fn set_visible_by_key(&mut self, key: &str, visible: bool) -> bool {
        match T::parse_key(key) {
            Some(col) => self.set_visible(col, visible),
            None => false,
        }
    }

    pub fn hidden_keys(&self) -> Vec<String> {
        T::ALL
            .iter()
            .filter(|c| self.hidden.contains(c))
            .map(|c| c.key().to_string())
            .collect()
    }

    pub fn set_width_by_key(&mut self, key: &str, width: f32) -> bool {
        let Some(col) = T::parse_key(key) else {
            return false;
        };
        let new_width = clamp_width(col, width);
        let changed = self.widths.get(&col).copied() != Some(new_width);
        self.widths.insert(col, new_width);
        changed
    }

    pub fn reset_width(&mut self, col: T) -> bool {
        let changed = self.width_f32(col) != col.default_width();
        self.widths.insert(col, col.default_width());
        changed
    }

    pub fn reset_width_by_key(&mut self, key: &str) -> bool {
        match T::parse_key(key) {
            Some(col) => self.reset_width(col),
            None => false,
        }
    }

    pub fn reset(&mut self) {
        self.order = T::ALL.to_vec();
        for &col in T::ALL {
            self.widths.insert(col, col.default_width());
        }
        self.hidden = default_hidden::<T>();
    }

    /// Combined width of the visible columns.
    pub fn total_width(&self) -> f32 {
        self.order
            .iter()
            .filter(|c| !self.hidden.contains(c))
            .map(|&c| self.width_f32(c))
            .sum()
    }

    /// Total width including the table's left/right padding.
    pub fn content_width(&self) -> f32 {
        self.total_width() + TABLE_PAD_X
    }

    /// The insertion gap for a header drag at `x` (measured from the first
    /// visible column's left edge), or `None` if dropping there would not move
    /// the dragged column.
    pub fn reorder_gap(&self, x: f32, dragged_key: &str) -> Option<usize> {
        let visible = self.visible_cols();
        let from = visible.iter().position(|c| c.key() == dragged_key)?;
        let mut acc = 0.0;
        let mut gap = visible.len();
        for (i, &col) in visible.iter().enumerate() {
            let w = self.width_f32(col);
            if x < acc + w * 0.5 {
                gap = i;
                break;
            }
            acc += w;
        }
        let to = if from < gap { gap - 1 } else { gap };
        let to = to.min(visible.len().saturating_sub(1));
        if to == from { None } else { Some(gap) }
    }

    /// X offset of insertion gap `gap` from the first visible column's left edge.
    pub fn gap_offset(&self, gap: usize) -> f32 {
        self.visible_cols()
            .iter()
            .take(gap)
            .map(|&c| self.width_f32(c))
            .sum()
    }

    /// Move the visible column named `key` to the insertion `gap` (indices in
    /// the visible list before the removal). Returns whether the order changed.
    /// Hidden columns keep their relative positions.
    pub fn move_to_gap(&mut self, key: &str, gap: usize) -> bool {
        let visible = self.visible_cols();
        let Some(from) = visible.iter().position(|c| c.key() == key) else {
            return false;
        };
        let Some(last) = visible.len().checked_sub(1) else {
            return false;
        };
        let to = if from < gap {
            gap.saturating_sub(1)
        } else {
            gap
        };
        let to = to.min(last);
        if to == from {
            return false;
        }
        let moving = visible[from];
        self.order.retain(|&c| c != moving);
        let remaining: Vec<T> = visible.into_iter().filter(|&c| c != moving).collect();
        let insert_at = if remaining.is_empty() {
            0
        } else if to >= remaining.len() {
            let anchor = remaining[remaining.len() - 1];
            self.order.iter().position(|&c| c == anchor).unwrap_or(0) + 1
        } else {
            let anchor = remaining[to];
            self.order.iter().position(|&c| c == anchor).unwrap_or(0)
        };
        self.order.insert(insert_at.min(self.order.len()), moving);
        true
    }

    pub fn order_keys(&self) -> Vec<String> {
        self.order.iter().map(|c| c.key().to_string()).collect()
    }

    pub fn width_map(&self) -> HashMap<String, f32> {
        self.widths
            .iter()
            .map(|(c, &w)| (c.key().to_string(), round_width(w)))
            .collect()
    }
}

fn col_is_only_visible<T: Column>(order: &[T], hidden: &HashSet<T>, col: T) -> bool {
    if !order.contains(&col) {
        return false;
    }
    order.iter().all(|c| *c == col || hidden.contains(c))
}

pub fn default_proc_order() -> Vec<String> {
    ProcColumn::ALL
        .iter()
        .map(|c| c.key().to_string())
        .collect()
}

pub fn default_proc_widths() -> HashMap<String, f32> {
    ProcColumn::ALL
        .iter()
        .map(|c| (c.key().to_string(), c.default_width()))
        .collect()
}

pub fn default_proc_hidden() -> Vec<String> {
    default_hidden::<ProcColumn>()
        .iter()
        .map(|c| c.key().to_string())
        .collect()
}

pub fn default_detail_order() -> Vec<String> {
    DetailColumn::ALL
        .iter()
        .map(|c| c.key().to_string())
        .collect()
}

pub fn default_detail_widths() -> HashMap<String, f32> {
    DetailColumn::ALL
        .iter()
        .map(|c| (c.key().to_string(), c.default_width()))
        .collect()
}

pub fn default_detail_hidden() -> Vec<String> {
    default_hidden::<DetailColumn>()
        .iter()
        .map(|c| c.key().to_string())
        .collect()
}
