//! The Processes page: summary cards, heat-mapped table, virtualized rows and
//! context menus.

use gpui_kit::assets::IconName as I;
use gpui_kit::component::{
    Disableable as _, Sizable as _, StyledExt as _,
    button::Button,
    h_flex,
    menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem},
    scroll::Scrollbar,
    v_flex, v_virtual_list,
};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::*;
use crate::columns::{
    Column as _, ColumnDrag, ColumnTable, ProcColumn, ResizeDrag, ResizeOrigin, TABLE_PAD_LEFT,
    TABLE_PAD_RIGHT,
};
use crate::sys::{ProcGroup, actions};
use crate::theme::Palette;
use crate::ui::*;
use crate::util::*;

pub const PROC_HEADER_H: Pixels = px(32.);

fn proc_sort_key(col: ProcColumn) -> Option<SortKey> {
    Some(match col {
        ProcColumn::Name => SortKey::Name,
        ProcColumn::Status => SortKey::Status,
        ProcColumn::Cpu => SortKey::Cpu,
        ProcColumn::Memory => SortKey::Memory,
        ProcColumn::Disk => SortKey::Disk,
        ProcColumn::Network => SortKey::Network,
        ProcColumn::Gpu => SortKey::Gpu,
        ProcColumn::GpuMemory => SortKey::GpuMemory,
        ProcColumn::GpuEngine => SortKey::GpuEngine,
    })
}

fn gpu_engine_cell(engine: &str, width: Pixels, pal: &Palette) -> AnyElement {
    let empty = engine.is_empty();
    h_flex()
        .w(width)
        .min_w_0()
        .h_full()
        .flex_shrink_0()
        .items_center()
        .gap_2()
        .pl_2()
        .overflow_hidden()
        .when(empty, |this| {
            this.child(
                div()
                    .text_size(px(12.5))
                    .text_color(pal.text_tertiary)
                    .child("—"),
            )
        })
        .when(!empty, |this| {
            this.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.5))
                    .text_color(pal.text_secondary)
                    .child(engine.to_string()),
            )
        })
        .into_any_element()
}

pub fn last_n(data: &[f32], n: usize) -> Vec<f32> {
    let start = data.len().saturating_sub(n);
    data[start..].to_vec()
}

pub fn short_name(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// A row in the Processes table that a context menu or command can target.
#[derive(Clone)]
pub struct ProcTarget {
    pub pids: Vec<(u32, String)>,
    pub label: String,
    pub efficiency: bool,
    pub suspended: bool,
    pub first_pid: u32,
    pub first_name: String,
    pub exe: String,
    pub cmdline: String,
    pub is_app_group: bool,
}

impl TaskManagerApp {
    fn proc_target_for_row(&self, row: &ProcRow) -> Option<ProcTarget> {
        let snap = &self.snapshot;
        match row {
            ProcRow::App { key } => {
                let g = snap.groups.get(key)?;
                let pids: Vec<(u32, String)> = g
                    .pids
                    .iter()
                    .map(|pid| {
                        (
                            *pid,
                            snap.process(*pid)
                                .map(|p| p.display_name.clone())
                                .unwrap_or_else(|| g.name.clone()),
                        )
                    })
                    .collect();
                let first = g.pids.first().and_then(|p| snap.process(*p));
                Some(ProcTarget {
                    label: g.name.clone(),
                    efficiency: g.efficiency,
                    suspended: g.suspended,
                    first_pid: g.pids.first().copied().unwrap_or(0),
                    first_name: g.name.clone(),
                    exe: first.map(|p| p.exe.clone()).unwrap_or_default(),
                    cmdline: g.command.clone(),
                    is_app_group: true,
                    pids,
                })
            }
            ProcRow::Process { pid, .. } => {
                let p = snap.process(*pid)?;
                Some(ProcTarget {
                    pids: vec![(*pid, p.display_name.clone())],
                    label: p.display_name.clone(),
                    efficiency: p.efficiency,
                    suspended: p.suspended,
                    first_pid: *pid,
                    first_name: p.display_name.clone(),
                    exe: p.exe.clone(),
                    cmdline: p.cmdline.clone(),
                    is_app_group: false,
                })
            }
            _ => None,
        }
    }

    pub fn processes_page(
        &mut self,
        pal: &Palette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_selection = !self.selected_targets().is_empty();
        let eff = self.selected_is_efficiency();

        let header = h_flex()
            .px_5()
            .pt_4()
            .pb_3()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(22.))
                    .font_semibold()
                    .text_color(pal.text)
                    .child("Processes"),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("run-new-task")
                            .small()
                            .label("Run new task")
                            .icon(I::Plus)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_run_task_dialog(window, cx)
                            })),
                    )
                    .child(
                        Button::new("end-task")
                            .small()
                            .label("End task")
                            .icon(I::X)
                            .disabled(!has_selection)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.end_selected(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("efficiency-task")
                            .small()
                            .label(if eff {
                                "Efficiency mode: on"
                            } else {
                                "Efficiency mode"
                            })
                            .icon(I::Leaf)
                            .disabled(!has_selection)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_efficiency_selected(window, cx)
                            })),
                    ),
            );

        let cards = h_flex()
            .px_5()
            .gap_2()
            .w_full()
            .items_start()
            .child(self.summary_card(PerfTab::Cpu, pal, cx))
            .child(self.summary_card(PerfTab::Memory, pal, cx))
            .child(self.summary_card(PerfTab::Disk, pal, cx))
            .child(self.summary_card(PerfTab::Net, pal, cx))
            .child(self.summary_card(PerfTab::Gpu, pal, cx));

        let content_width = self.proc_cols.content_width();
        let header_el = self.proc_table_header(pal, cx);
        let table = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .mt_3()
            .child(
                div()
                    .id("proc-table-scroll")
                    .size_full()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.proc_hscroll)
                    .child(
                        v_flex()
                            .h_full()
                            .w_full()
                            .min_w(px(content_width))
                            .flex_shrink_0()
                            .child(header_el)
                            .child(
                                div().relative().flex_1().min_h_0().w_full().child(
                                    v_virtual_list(
                                        cx.entity().clone(),
                                        "process-list",
                                        self.pv.item_sizes.clone(),
                                        |this, range, _window, cx| {
                                            let pal = Palette::global(cx).clone();
                                            range
                                                .map(|ix| this.render_proc_row(ix, &pal, cx))
                                                .collect::<Vec<_>>()
                                        },
                                    )
                                    .track_scroll(&self.pv.scroll),
                                ),
                            ),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top(PROC_HEADER_H)
                    .bottom_0()
                    .right(px(2.))
                    .w(px(11.))
                    .child(
                        Scrollbar::vertical(&self.pv.scroll)
                            .id("process-scrollbar")
                            .viewport_from_layout(),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(Scrollbar::width())
                    .child(Scrollbar::horizontal(&self.proc_hscroll).id("process-hscrollbar")),
            );

        v_flex().size_full().child(header).child(cards).child(table)
    }

    fn summary_card(
        &self,
        tab: PerfTab,
        pal: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let snap = &self.snapshot;
        let hist = |data: &[f32]| last_n(data, 60);
        let (label, value, data, max, color, subtitle): (
            String,
            String,
            Vec<f32>,
            f32,
            Hsla,
            String,
        ) = match tab {
            PerfTab::Cpu => (
                "CPU".into(),
                format_pct(snap.cpu.usage),
                hist(&snap.history.cpu),
                100.0,
                pal.cpu,
                format!(
                    "{} logical · {}",
                    snap.cpu.logical,
                    format_ghz(snap.cpu.speed_mhz as f64)
                ),
            ),
            PerfTab::Memory => (
                "Memory".into(),
                format_pct(snap.mem.used_pct),
                hist(&snap.history.mem),
                100.0,
                pal.mem,
                format!(
                    "{} of {}",
                    format_memory(snap.mem.used),
                    format_memory(snap.mem.total)
                ),
            ),
            PerfTab::Disk => {
                let d = snap.disk();
                (
                    "Disk".into(),
                    format_pct(d.map(|d| d.active_pct).unwrap_or(0.0)),
                    hist(&snap.history.disk),
                    100.0,
                    pal.disk,
                    match d {
                        Some(d) => format!("{} · {}", d.kind, d.name),
                        None => "No disks".into(),
                    },
                )
            }
            PerfTab::Net => {
                let total: f64 = snap.nets.iter().map(|n| n.send_rate + n.recv_rate).sum();
                let n = snap.net();
                let max = hist(&snap.history.net)
                    .into_iter()
                    .fold(1.0f32, f32::max)
                    .max(1.0)
                    * 1.25;
                (
                    n.map(|n| n.kind.clone())
                        .unwrap_or_else(|| "Network".into()),
                    format_net_rate(total),
                    hist(&snap.history.net),
                    max,
                    pal.net,
                    match n {
                        Some(n) => format!("{} · {}", n.name, format_net_rate(total)),
                        None => "No adapter".into(),
                    },
                )
            }
            PerfTab::Gpu => {
                let g = snap.gpu();
                (
                    "GPU".into(),
                    format_pct(g.map(|g| g.usage_pct).unwrap_or(0.0)),
                    hist(&snap.history.gpu),
                    100.0,
                    pal.gpu,
                    match g {
                        Some(g) => short_name(&g.name, 24),
                        None => "No GPU".into(),
                    },
                )
            }
        };

        let target_tab = tab;
        v_flex()
            .id(("summary-card", tab.index()))
            .flex_1()
            .min_w_0()
            .h(px(106.))
            .rounded(px(8.))
            .border_1()
            .border_color(pal.border)
            .bg(pal.card)
            .px_3()
            .pt_2p5()
            .pb_2()
            .gap_1()
            .cursor_pointer()
            .hover(|s| s.bg(pal.surface_alt).border_color(pal.border_strong))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.perf_tab = target_tab;
                this.page = Page::Performance;
                cx.notify();
            }))
            .child(
                h_flex()
                    .justify_between()
                    .items_start()
                    .w_full()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_semibold()
                            .text_color(color)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(21.))
                            .font_semibold()
                            .text_color(pal.text)
                            .child(value),
                    ),
            )
            .child(div().flex_1().min_h_0().w_full().child(sparkline(
                data,
                color,
                max,
                pal.graph_grid,
                false,
            )))
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(pal.text_secondary)
                    .child(subtitle),
            )
    }

    fn proc_header_cell(
        &self,
        col: ProcColumn,
        width: Pixels,
        pal: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = col.key();
        let label = col.label();
        let sort_key = proc_sort_key(col);
        let active = sort_key == Some(self.pv.sort);
        let sort_icon = if active {
            Some(if self.pv.desc {
                I::ChevronDown
            } else {
                I::ChevronUp
            })
        } else if col == ProcColumn::Name {
            Some(I::ChevronsUpDown)
        } else {
            None
        };
        let label_color = if active { pal.text } else { pal.text_secondary };

        let mut cell = h_flex()
            .id(format!("proc-head-{key}"))
            .size_full()
            .items_center()
            .when_some(sort_key, |this, k| {
                this.cursor_pointer()
                    .hover(|s| s.text_color(pal.text))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_proc_sort(k, cx)))
            })
            .on_drag(
                ColumnDrag {
                    table: ColumnTable::Processes,
                    key: key.to_string(),
                    label: label.to_string(),
                    width,
                },
                |drag, _, _, cx| {
                    cx.stop_propagation();
                    cx.new(|_| drag.clone())
                },
            );

        match col {
            ProcColumn::Name => {
                cell = cell
                    .gap_1()
                    .child(div().w(px(20.)).flex().justify_center().child(icon(
                        sort_icon.unwrap_or(I::ChevronsUpDown),
                        12.,
                        {
                            if active {
                                pal.accent
                            } else {
                                pal.text_tertiary
                            }
                        },
                    )))
                    .child(
                        div()
                            .pl(px(4.))
                            .text_size(px(12.))
                            .font_medium()
                            .text_color(label_color)
                            .child(label),
                    );
            }
            ProcColumn::Status => {
                cell = cell.justify_center().gap_1().child(
                    div()
                        .text_size(px(12.))
                        .font_medium()
                        .text_color(label_color)
                        .child(label),
                );
                if active && let Some(icon_name) = sort_icon {
                    cell = cell.child(icon(icon_name, 12., pal.accent));
                }
            }
            ProcColumn::Network => {
                cell = cell.justify_end().pr_2().child(
                    div()
                        .text_size(px(12.))
                        .font_medium()
                        .text_color(pal.text_tertiary)
                        .child(label),
                );
            }
            ProcColumn::GpuEngine => {
                cell = cell.pl_2().gap_1().child(
                    div()
                        .text_size(px(12.))
                        .font_medium()
                        .text_color(label_color)
                        .child(label),
                );
                if active && let Some(icon_name) = sort_icon {
                    cell = cell.child(icon(icon_name, 12., pal.accent));
                }
            }
            _ => {
                cell = cell.justify_end().pr_2().gap_1().child(
                    div()
                        .text_size(px(12.))
                        .font_medium()
                        .text_color(label_color)
                        .child(label),
                );
                if active && let Some(icon_name) = sort_icon {
                    cell = cell.child(icon(icon_name, 12., pal.accent));
                }
            }
        }

        let check_cols: Vec<(String, &'static str, bool)> = self
            .proc_cols
            .order()
            .iter()
            .map(|c| {
                (
                    c.key().to_string(),
                    c.label(),
                    self.proc_cols.is_visible(*c),
                )
            })
            .collect();
        let view_cols = cx.entity().clone();
        let view_cm = cx.entity().clone();
        let view_all = cx.entity().clone();
        let key_cm = key.to_string();
        let cell = cell.context_menu(move |menu, window, _cx| {
            let mut menu = menu;
            for (col_key, col_label, visible) in &check_cols {
                let view = view_cols.clone();
                let col_key = col_key.clone();
                let visible = *visible;
                menu = menu.item(PopupMenuItem::new(*col_label).checked(visible).on_click(
                    window.listener_for(&view, move |this: &mut TaskManagerApp, _, _, cx| {
                        this.set_proc_column_visible(&col_key, !visible, cx);
                    }),
                ));
            }
            let view_cm = view_cm.clone();
            let view_all = view_all.clone();
            let key_cm = key_cm.clone();
            menu.separator()
                .item(
                    PopupMenuItem::new("Reset column width").on_click(window.listener_for(
                        &view_cm,
                        move |this: &mut TaskManagerApp, _, _, cx| {
                            this.reset_proc_column_width(&key_cm, cx)
                        },
                    )),
                )
                .item(PopupMenuItem::new("Reset all columns").on_click(
                    window.listener_for(&view_all, |this: &mut TaskManagerApp, _, _, cx| {
                        this.reset_proc_columns(cx)
                    }),
                ))
        });

        let group_id = format!("proc-resize-group-{key}");
        let key_origin = key.to_string();
        let handle = h_flex()
            .id(format!("proc-resize-{key}"))
            .group(group_id.clone())
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-3.5))
            .w(px(7.))
            .justify_center()
            .items_center()
            .occlude()
            .cursor_col_resize()
            .on_drag(ResizeDrag(ColumnTable::Processes), |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| *drag)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    if e.click_count == 2 {
                        if this.proc_cols.reset_width(col) {
                            this.persist_proc_columns();
                        }
                        this.proc_resize = None;
                        cx.notify();
                        return;
                    }
                    this.proc_resize = Some(ResizeOrigin {
                        key: key_origin.clone(),
                        origin_x: e.position.x,
                        start_width: this.proc_cols.width_f32(col),
                    });
                }),
            )
            .on_drag_move(
                cx.listener(move |this, e: &DragMoveEvent<ResizeDrag>, _, cx| {
                    if e.drag(cx).0 != ColumnTable::Processes {
                        return;
                    }
                    let Some(origin) = this.proc_resize.clone() else {
                        return;
                    };
                    let width =
                        origin.start_width + (e.event.position.x - origin.origin_x).as_f32();
                    if this.proc_cols.set_width_by_key(&origin.key, width) {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.finish_proc_resize(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.finish_proc_resize(cx)),
            )
            .child(
                div()
                    .w(px(1.))
                    .h(px(16.))
                    .rounded_full()
                    .bg(pal.border)
                    .group_hover(group_id, |s| s.bg(pal.accent)),
            );

        div()
            .relative()
            .w(width)
            .h_full()
            .flex_shrink_0()
            .child(cell)
            .child(handle)
            .into_any_element()
    }

    fn proc_table_header(&self, pal: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = h_flex()
            .id("proc-table-header")
            .relative()
            .w_full()
            .h(PROC_HEADER_H)
            .flex_shrink_0()
            .items_center()
            .border_b_1()
            .border_color(pal.divider)
            .child(div().w(px(TABLE_PAD_LEFT)).flex_shrink_0())
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<ColumnDrag>, _, cx| {
                if e.drag(cx).table != ColumnTable::Processes {
                    return;
                }
                let key = e.drag(cx).key.clone();
                let local_x = (e.event.position.x - e.bounds.left()).as_f32() - TABLE_PAD_LEFT;
                let gap = if e.bounds.contains(&e.event.position) {
                    this.proc_cols.reorder_gap(local_x, &key)
                } else {
                    None
                };
                if this.proc_col_gap != gap {
                    this.proc_col_gap = gap;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, drag: &ColumnDrag, _, cx| {
                if drag.table != ColumnTable::Processes {
                    return;
                }
                if let Some(gap) = this.proc_col_gap.take() {
                    if this.proc_cols.move_to_gap(&drag.key, gap) {
                        this.persist_proc_columns();
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.proc_col_gap.take().is_some() {
                        cx.notify();
                    }
                }),
            );

        for (col, width) in self.proc_cols.items() {
            row = row.child(self.proc_header_cell(col, width, pal, cx));
        }
        row = row.child(div().w(px(TABLE_PAD_RIGHT)).flex_shrink_0());

        if let Some(gap) = self.proc_col_gap.filter(|_| cx.has_active_drag()) {
            let x = TABLE_PAD_LEFT + self.proc_cols.gap_offset(gap);
            row = row.child(
                div()
                    .absolute()
                    .top(px(4.))
                    .bottom(px(4.))
                    .left(px(x - 1.5))
                    .w(px(3.))
                    .rounded_full()
                    .bg(pal.accent),
            );
        }
        row
    }

    fn render_proc_row(&mut self, ix: usize, pal: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.pv.rows.get(ix).cloned() else {
            return div().into_any_element();
        };
        let snap = self.snapshot.clone();
        let view = cx.entity().clone();
        let proc_cols = self.proc_cols.items();

        // Column maxima for relative heat shading.
        let max_cpu = snap
            .processes
            .iter()
            .map(|p| p.cpu_pct)
            .fold(0.0f32, f32::max)
            .max(0.01);
        let max_mem = snap
            .processes
            .iter()
            .map(|p| p.memory)
            .max()
            .unwrap_or(1)
            .max(1) as f32;
        let max_disk = snap
            .processes
            .iter()
            .map(|p| (p.disk_read_rate + p.disk_write_rate) as f32)
            .fold(0.0f32, f32::max)
            .max(1.0);
        let max_gpu = snap
            .processes
            .iter()
            .map(|p| p.gpu_pct)
            .fold(0.0f32, f32::max)
            .max(0.01);
        let max_gpu_mem = snap
            .processes
            .iter()
            .map(|p| p.gpu_mem)
            .max()
            .unwrap_or(1)
            .max(1) as f32;

        match row {
            ProcRow::Empty => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .py_8()
                .child(icon(I::SearchX, 28., pal.text_tertiary))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_medium()
                        .text_color(pal.text)
                        .child(format!("No processes match “{}”", self.search_query)),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(pal.text_secondary)
                        .child("Try a different name, PID, command line or user."),
                )
                .into_any_element(),

            ProcRow::Section { group, count } => {
                let idx = match group {
                    ProcGroup::Apps => 0,
                    ProcGroup::Background => 1,
                    ProcGroup::System => 2,
                };
                let collapsed = self.pv.collapsed[idx];
                let title = match group {
                    ProcGroup::Apps => "Apps",
                    ProcGroup::Background => "Background processes",
                    ProcGroup::System => "System processes",
                };
                h_flex()
                    .id(("proc-section", idx))
                    .w_full()
                    .h(px(36.))
                    .px_5()
                    .pr_7()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(pal.divider)
                    .bg(pal.surface_alt)
                    .cursor_pointer()
                    .hover(|s| s.bg(pal.border.opacity(0.45)))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_section(group, cx)))
                    .child(icon(
                        if collapsed {
                            I::ChevronRight
                        } else {
                            I::ChevronDown
                        },
                        15.,
                        pal.text_secondary,
                    ))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_semibold()
                            .text_color(pal.text)
                            .child(format!("{title} ({count})")),
                    )
                    .into_any_element()
            }

            ProcRow::App { key } => {
                let Some(g) = snap.groups.get(&key).cloned() else {
                    return div().into_any_element();
                };
                let expanded = self.pv.expanded.contains(&key);
                let selected = self.pv.selected == Some(ProcSel::App(key.clone()));
                let base = if selected {
                    pal.row_selected
                } else {
                    pal.surface
                };
                let t_cpu = (g.cpu_pct / max_cpu).powf(0.75).clamp(0.0, 1.0);
                let t_mem = (g.memory as f32 / max_mem).powf(0.75).clamp(0.0, 1.0);
                let t_disk = (g.disk_rate as f32 / max_disk).powf(0.75).clamp(0.0, 1.0);
                let t_gpu = (g.gpu_pct / max_gpu).powf(0.75).clamp(0.0, 1.0);
                let t_gpu_mem = (g.gpu_mem as f32 / max_gpu_mem).powf(0.75).clamp(0.0, 1.0);
                let count = g.pids.len();
                let icon_hint = g.icon_hint.clone();
                let name = g.name.clone();

                let target_pids: Vec<(u32, String)> = g
                    .pids
                    .iter()
                    .map(|pid| {
                        (
                            *pid,
                            snap.process(*pid)
                                .map(|p| p.display_name.clone())
                                .unwrap_or_else(|| name.clone()),
                        )
                    })
                    .collect();
                let first_pid = g.pids.first().copied().unwrap_or(0);
                let first_exe = g
                    .pids
                    .first()
                    .and_then(|p| snap.process(*p))
                    .map(|p| p.exe.clone())
                    .unwrap_or_default();
                let eff = g.efficiency;
                let suspended = g.suspended;

                let mut row_el = h_flex()
                    .id(format!("proc-app-{key}"))
                    .relative()
                    .w_full()
                    .h(ROW_APP)
                    .pl(px(TABLE_PAD_LEFT))
                    .pr(px(TABLE_PAD_RIGHT))
                    .items_center()
                    .bg(base)
                    .when(!selected, |this| this.hover(|s| s.bg(pal.row_hover)))
                    .cursor_pointer()
                    .on_click(cx.listener({
                        let key = key.clone();
                        move |this, _, window, cx| {
                            this.select_proc(Some(ProcSel::App(key.clone())), cx);
                            let handle = this.focus_handle.clone();
                            window.focus(&handle, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener({
                            let key = key.clone();
                            move |this, ev: &MouseDownEvent, _, cx| {
                                if ev.click_count == 2 {
                                    this.toggle_expand_app(&key, cx);
                                }
                            }
                        }),
                    );
                if selected {
                    row_el = row_el.child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(6.))
                            .bottom(px(6.))
                            .w(px(3.))
                            .rounded_full()
                            .bg(pal.row_selected_bar),
                    );
                }
                for &(col, width) in &proc_cols {
                    let cell = match col {
                        ProcColumn::Name => h_flex()
                            .w(width)
                            .min_w_0()
                            .h_full()
                            .flex_shrink_0()
                            .items_center()
                            .gap_2()
                            .overflow_hidden()
                            .child(
                                div()
                                    .id(format!("proc-expand-{key}"))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(20.))
                                    .rounded(px(4.))
                                    .flex_shrink_0()
                                    .hover(|s| s.bg(pal.border))
                                    .on_click(cx.listener({
                                        let key = key.clone();
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.toggle_expand_app(&key, cx);
                                        }
                                    }))
                                    .child(icon(
                                        if expanded {
                                            I::ChevronDown
                                        } else {
                                            I::ChevronRight
                                        },
                                        15.,
                                        pal.text_secondary,
                                    )),
                            )
                            .child(app_icon(&icon_hint, &name, 20., pal))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_medium()
                                    .text_color(pal.text)
                                    .child(name.clone()),
                            )
                            .when(count > 1, |this| {
                                this.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(12.))
                                        .text_color(pal.text_tertiary)
                                        .child(format!("({count})")),
                                )
                            })
                            .into_any_element(),
                        ProcColumn::Status => div()
                            .w(width)
                            .h_full()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(suspended, |this| {
                                this.child(icon(I::CirclePause, 15., pal.warning))
                            })
                            .when(!suspended && eff, |this| {
                                this.child(icon(I::Leaf, 15., pal.success))
                            })
                            .into_any_element(),
                        ProcColumn::Cpu => num_cell(
                            pal.heat_bg(base, t_cpu),
                            format_pct(g.cpu_pct),
                            width,
                            pal.text,
                        )
                        .into_any_element(),
                        ProcColumn::Memory => num_cell(
                            pal.heat_bg(base, t_mem),
                            format_memory(g.memory),
                            width,
                            pal.text,
                        )
                        .into_any_element(),
                        ProcColumn::Disk => num_cell(
                            pal.heat_bg(base, t_disk),
                            if g.disk_rate > 0.0 {
                                format_rate(g.disk_rate)
                            } else {
                                "0 MB/s".into()
                            },
                            width,
                            if g.disk_rate > 0.0 {
                                pal.text
                            } else {
                                pal.text_tertiary
                            },
                        )
                        .into_any_element(),
                        ProcColumn::Network => {
                            let total = g.net_send_rate + g.net_recv_rate;
                            if !snap.net_per_process {
                                num_cell(base, "—".into(), width, pal.text_tertiary)
                                    .into_any_element()
                            } else if total > 0.0 {
                                num_cell(base, format_net_rate(total), width, pal.text)
                                    .into_any_element()
                            } else {
                                num_cell(base, "0 B/s".into(), width, pal.text_tertiary)
                                    .into_any_element()
                            }
                        }
                        ProcColumn::Gpu => num_cell(
                            pal.heat_bg(base, t_gpu),
                            format_pct(g.gpu_pct),
                            width,
                            pal.text,
                        )
                        .into_any_element(),
                        ProcColumn::GpuMemory => num_cell(
                            pal.heat_bg(base, t_gpu_mem),
                            if g.gpu_mem > 0 {
                                format_memory(g.gpu_mem)
                            } else {
                                "—".into()
                            },
                            width,
                            if g.gpu_mem > 0 {
                                pal.text
                            } else {
                                pal.text_tertiary
                            },
                        )
                        .into_any_element(),
                        ProcColumn::GpuEngine => gpu_engine_cell(&g.gpu_engine, width, pal),
                    };
                    row_el = row_el.child(cell);
                }

                let target = ProcTarget {
                    pids: target_pids,
                    label: name.clone(),
                    efficiency: eff,
                    suspended,
                    first_pid,
                    first_name: name.clone(),
                    exe: first_exe,
                    cmdline: g.command.clone(),
                    is_app_group: true,
                };
                let view_cm = view.clone();
                row_el
                    .context_menu(move |menu, window, cx| {
                        proc_context_menu(menu, target.clone(), view_cm.clone(), window, cx)
                    })
                    .into_any_element()
            }

            ProcRow::Process { pid, in_app } => {
                let Some(p) = snap.process(pid).cloned() else {
                    return div().into_any_element();
                };
                let selected = self.pv.selected == Some(ProcSel::Pid(pid));
                let base = if selected {
                    pal.row_selected
                } else {
                    pal.surface
                };
                let t_cpu = (p.cpu_pct / max_cpu).powf(0.75).clamp(0.0, 1.0);
                let t_mem = (p.memory as f32 / max_mem).powf(0.75).clamp(0.0, 1.0);
                let disk_rate = p.disk_read_rate + p.disk_write_rate;
                let t_disk = (disk_rate as f32 / max_disk).powf(0.75).clamp(0.0, 1.0);
                let t_gpu = (p.gpu_pct / max_gpu).powf(0.75).clamp(0.0, 1.0);
                let t_gpu_mem = (p.gpu_mem as f32 / max_gpu_mem).powf(0.75).clamp(0.0, 1.0);

                let mut row_el = h_flex()
                    .id(("proc-pid", pid))
                    .relative()
                    .w_full()
                    .h(ROW_PROC)
                    .pl(px(TABLE_PAD_LEFT))
                    .pr(px(TABLE_PAD_RIGHT))
                    .items_center()
                    .bg(base)
                    .when(!selected, |this| this.hover(|s| s.bg(pal.row_hover)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_proc(Some(ProcSel::Pid(pid)), cx);
                        let handle = this.focus_handle.clone();
                        window.focus(&handle, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            if ev.click_count == 2 {
                                this.open_properties_dialog(pid, window, cx);
                            }
                        }),
                    );
                if selected {
                    row_el = row_el.child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(6.))
                            .bottom(px(6.))
                            .w(px(3.))
                            .rounded_full()
                            .bg(pal.row_selected_bar),
                    );
                }
                for &(col, width) in &proc_cols {
                    let cell = match col {
                        ProcColumn::Name => h_flex()
                            .w(width)
                            .min_w_0()
                            .h_full()
                            .flex_shrink_0()
                            .items_center()
                            .gap_2()
                            .overflow_hidden()
                            .when(in_app, |this| {
                                this.pl(px(24.)).child(
                                    div().w(px(20.)).flex().justify_center().child(icon(
                                        I::CornerDownRight,
                                        13.,
                                        pal.text_tertiary,
                                    )),
                                )
                            })
                            .when(!in_app, |this| {
                                this.child(generic_proc_icon(&p, p.group, pal))
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(pal.text)
                                    .child(p.display_name.clone()),
                            )
                            .when(p.threads > 1, |this| {
                                this.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(11.5))
                                        .text_color(pal.text_tertiary)
                                        .child(format!("{} threads", p.threads)),
                                )
                            })
                            .into_any_element(),
                        ProcColumn::Status => div()
                            .w(width)
                            .h_full()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(p.suspended, |this| {
                                this.child(icon(I::CirclePause, 15., pal.warning))
                            })
                            .when(!p.suspended && p.efficiency, |this| {
                                this.child(icon(I::Leaf, 15., pal.success))
                            })
                            .into_any_element(),
                        ProcColumn::Cpu => num_cell(
                            pal.heat_bg(base, t_cpu),
                            format_pct(p.cpu_pct),
                            width,
                            pal.text,
                        )
                        .into_any_element(),
                        ProcColumn::Memory => num_cell(
                            pal.heat_bg(base, t_mem),
                            format_memory(p.memory),
                            width,
                            pal.text,
                        )
                        .into_any_element(),
                        ProcColumn::Disk => num_cell(
                            pal.heat_bg(base, t_disk),
                            if disk_rate > 0.0 {
                                format_rate(disk_rate)
                            } else {
                                "0 MB/s".into()
                            },
                            width,
                            if disk_rate > 0.0 {
                                pal.text
                            } else {
                                pal.text_tertiary
                            },
                        )
                        .into_any_element(),
                        ProcColumn::Network => {
                            let total = p.net_send_rate + p.net_recv_rate;
                            if !p.net_available {
                                num_cell(base, "—".into(), width, pal.text_tertiary)
                                    .into_any_element()
                            } else if total > 0.0 {
                                num_cell(base, format_net_rate(total), width, pal.text)
                                    .into_any_element()
                            } else {
                                num_cell(base, "0 B/s".into(), width, pal.text_tertiary)
                                    .into_any_element()
                            }
                        }
                        ProcColumn::Gpu => num_cell(
                            pal.heat_bg(base, t_gpu),
                            format_pct(p.gpu_pct),
                            width,
                            pal.text,
                        )
                        .into_any_element(),
                        ProcColumn::GpuMemory => num_cell(
                            pal.heat_bg(base, t_gpu_mem),
                            if p.gpu_mem > 0 {
                                format_memory(p.gpu_mem)
                            } else {
                                "—".into()
                            },
                            width,
                            if p.gpu_mem > 0 {
                                pal.text
                            } else {
                                pal.text_tertiary
                            },
                        )
                        .into_any_element(),
                        ProcColumn::GpuEngine => gpu_engine_cell(&p.gpu_engine, width, pal),
                    };
                    row_el = row_el.child(cell);
                }

                let target = ProcTarget {
                    pids: vec![(pid, p.display_name.clone())],
                    label: p.display_name.clone(),
                    efficiency: p.efficiency,
                    suspended: p.suspended,
                    first_pid: pid,
                    first_name: p.display_name.clone(),
                    exe: p.exe.clone(),
                    cmdline: p.cmdline.clone(),
                    is_app_group: false,
                };
                let view_cm = view.clone();
                row_el
                    .context_menu(move |menu, window, cx| {
                        proc_context_menu(menu, target.clone(), view_cm.clone(), window, cx)
                    })
                    .into_any_element()
            }
        }
    }
}

pub fn num_cell(bg: Hsla, text: String, width: Pixels, color: Hsla) -> impl IntoElement {
    h_flex()
        .w(width)
        .h_full()
        .flex_shrink_0()
        .items_center()
        .justify_end()
        .pr_2()
        .bg(bg)
        .child(div().text_size(px(12.5)).text_color(color).child(text))
}

/// Neutral glyph tile for processes that are not part of an app group.
pub fn generic_proc_icon(p: &crate::sys::ProcessInfo, group: ProcGroup, pal: &Palette) -> Div {
    let lower = p.display_name.to_lowercase();
    let (glyph, bg, fg) = if p.kernel_thread
        || lower.starts_with('[')
        || lower.contains("kworker")
        || lower.contains("rcu")
    {
        (I::Cpu, pal.surface_alt, pal.text_secondary)
    } else if lower.contains("gnome-shell")
        || lower.contains("mutter")
        || lower.contains("xwayland")
    {
        (I::Monitor, hx_tint(0x6A5ACD), hx_tint(0xFFFFFF))
    } else if lower.contains("systemd") || lower == "init" {
        (I::Zap, hx_tint(0x2D6CDF), hx_tint(0xFFFFFF))
    } else if lower.contains("dbus") {
        (I::Network, hx_tint(0x5B8DEF), hx_tint(0xFFFFFF))
    } else if lower.contains("pipewire") || lower.contains("pulse") || lower.contains("wireplumber")
    {
        (I::AudioLines, hx_tint(0xE0457B), hx_tint(0xFFFFFF))
    } else if lower.contains("network") || lower.contains("wpa_") || lower.contains("iwd") {
        (I::Wifi, hx_tint(0x0E8A8A), hx_tint(0xFFFFFF))
    } else if lower.contains("snapd") || lower.contains("packagekit") || lower.contains("apt") {
        (I::Package, hx_tint(0xE95420), hx_tint(0xFFFFFF))
    } else if lower.contains("cups") || lower.contains("print") {
        (I::Printer, hx_tint(0x64748B), hx_tint(0xFFFFFF))
    } else if lower.contains("gdm") || lower.contains("remote") || lower.contains("portal") {
        (I::Monitor, hx_tint(0x0EA5A4), hx_tint(0xFFFFFF))
    } else if lower.contains("upower") || lower.contains("power") || lower.contains("thermald") {
        (I::BatteryCharging, hx_tint(0x16A34A), hx_tint(0xFFFFFF))
    } else if lower.contains("bluetooth") {
        (I::Bluetooth, hx_tint(0x2563EB), hx_tint(0xFFFFFF))
    } else if lower.contains("avahi") || lower.contains("mdns") {
        (I::Radar, hx_tint(0x7C3AED), hx_tint(0xFFFFFF))
    } else if lower.contains("polkit") || lower.contains("auth") {
        (I::Shield, hx_tint(0x475569), hx_tint(0xFFFFFF))
    } else if lower.contains("rsyslog") || lower.contains("journal") || lower.contains("syslog") {
        (I::ScrollText, hx_tint(0x8B5E3C), hx_tint(0xFFFFFF))
    } else if lower.contains("bolt") || lower.contains("thunder") {
        (I::Zap, hx_tint(0xEAB308), hx_tint(0x3B2F00))
    } else if group == ProcGroup::Background {
        (I::Box, pal.accent.opacity(0.14), pal.accent)
    } else {
        (I::Cpu, pal.surface_alt, pal.text_secondary)
    };
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(20.))
        .rounded(px(5.))
        .bg(bg)
        .child(icon(glyph, 12.5, fg))
}

fn hx_tint(v: u32) -> Hsla {
    rgb(v).into()
}

/// Context menu shared by app groups and individual processes.
pub fn proc_context_menu(
    menu: PopupMenu,
    target: ProcTarget,
    view: Entity<TaskManagerApp>,
    window: &mut Window,
    _cx: &mut App,
) -> PopupMenu {
    let t_end = target.clone();
    let t_eff = target.clone();
    let t_susp = target.clone();
    let t_details = target.clone();
    let t_props = target.clone();
    let t_loc = target.clone();
    let t_search = target.clone();
    let t_copy = target.clone();
    let v_end = view.clone();
    let v_eff = view.clone();
    let v_susp = view.clone();
    let v_details = view.clone();
    let v_props = view.clone();
    let v_loc = view.clone();
    let v_search = view.clone();
    let v_copy = view.clone();
    let v_copy_pid = view.clone();
    let first_pid = target.first_pid;
    let eff = target.efficiency;
    let suspended = target.suspended;

    menu.accessibility_label("Process actions")
        .item(
            PopupMenuItem::new("End task")
                .icon(I::X)
                .danger()
                .on_click(window.listener_for(
                    &v_end,
                    move |this: &mut TaskManagerApp, _, window, cx| {
                        this.end_tasks_now(&t_end.pids, window, cx);
                    },
                )),
        )
        .item(
            PopupMenuItem::new("Efficiency mode")
                .icon(I::Leaf)
                .checked(eff)
                .on_click(window.listener_for(
                    &v_eff,
                    move |_: &mut TaskManagerApp, _, window, cx| {
                        let mut errors = Vec::new();
                        for (pid, name) in &t_eff.pids {
                            if let Err(e) = actions::set_efficiency(*pid, name, !t_eff.efficiency) {
                                errors.push(format!("{}: {e}", actions::describe(*pid, name)));
                            }
                        }
                        if let Some(err) = errors.first() {
                            use gpui_kit::component::{
                                WindowExt as _, notification::NotificationType,
                            };
                            window.push_notification((NotificationType::Error, err.clone()), cx);
                        } else {
                            use gpui_kit::component::{
                                WindowExt as _, notification::NotificationType,
                            };
                            window.push_notification(
                                (
                                    NotificationType::Success,
                                    format!(
                                        "Efficiency mode {} for {}",
                                        if t_eff.efficiency {
                                            "disabled"
                                        } else {
                                            "enabled"
                                        },
                                        t_eff.label
                                    ),
                                ),
                                cx,
                            );
                        }
                        cx.notify();
                    },
                )),
        )
        .item(
            PopupMenuItem::new(if suspended {
                "Resume process"
            } else {
                "Suspend process"
            })
            .icon(if suspended {
                I::CirclePlay
            } else {
                I::CirclePause
            })
            .on_click(window.listener_for(
                &v_susp,
                move |this: &mut TaskManagerApp, _, window, cx| {
                    use gpui_kit::component::{WindowExt as _, notification::NotificationType};
                    for (pid, name) in &t_susp.pids {
                        let res = if t_susp.suspended {
                            actions::resume_task(*pid, name)
                        } else {
                            actions::suspend_task(*pid, name)
                        };
                        match res {
                            Ok(msg) => {
                                window.push_notification((NotificationType::Success, msg), cx)
                            }
                            Err(e) => window.push_notification((NotificationType::Error, e), cx),
                        }
                    }
                    this.refresh_lists(cx);
                },
            )),
        )
        .separator()
        .item(
            PopupMenuItem::new("Go to details")
                .icon(I::ListTree)
                .on_click(window.listener_for(
                    &v_details,
                    move |this: &mut TaskManagerApp, _, _, cx| {
                        this.page = Page::Details;
                        this.dv.selected = Some(t_details.first_pid);
                        if this.dv.sort != DetailsSort::Pid {
                            this.dv.sort = DetailsSort::Pid;
                            this.dv.desc = false;
                            this.rebuild_details_rows();
                        }
                        if let Some(pos) =
                            this.dv.pids.iter().position(|p| *p == t_details.first_pid)
                        {
                            this.dv.scroll.scroll_to_item(pos, ScrollStrategy::Center);
                        }
                        cx.notify();
                    },
                )),
        )
        .item(
            PopupMenuItem::new("Properties")
                .icon(I::Info)
                .on_click(window.listener_for(
                    &v_props,
                    move |this: &mut TaskManagerApp, _, window, cx| {
                        this.open_properties_dialog(t_props.first_pid, window, cx);
                    },
                )),
        )
        .item(
            PopupMenuItem::new("Open file location")
                .icon(I::FolderOpen)
                .disabled(t_loc.exe.is_empty())
                .on_click(window.listener_for(&v_loc, move |_, _, _, _| {
                    let path = std::path::Path::new(&t_loc.exe)
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if !path.is_empty() {
                        let _ = actions::open_url(&path);
                    }
                })),
        )
        .item(
            PopupMenuItem::new("Search online")
                .icon(I::Search)
                .on_click(window.listener_for(&v_search, move |_, _, _, _| {
                    let q: String = t_search
                        .label
                        .chars()
                        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
                        .collect();
                    let _ = actions::open_url(&format!(
                        "https://www.google.com/search?q={}",
                        q.trim().replace(' ', "+")
                    ));
                })),
        )
        .separator()
        .item(
            PopupMenuItem::new("Copy command line")
                .icon(I::Copy)
                .disabled(t_copy.cmdline.is_empty())
                .on_click(window.listener_for(
                    &v_copy,
                    move |this: &mut TaskManagerApp, _, window, cx| {
                        this.copy_text(t_copy.cmdline.clone(), window, cx);
                    },
                )),
        )
        .item(PopupMenuItem::new("Copy PID").on_click(window.listener_for(
            &v_copy_pid,
            move |this: &mut TaskManagerApp, _, window, cx| {
                this.copy_text(first_pid.to_string(), window, cx);
            },
        )))
}
