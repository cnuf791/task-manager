//! Performance page: live resource tiles and detail graphs rendered with
//! GPUI Kit's `AreaChart` plus canvas sparklines.

use gpui_kit::component::{StyledExt as _, chart::AreaChart, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::*;
use crate::pages_processes::{last_n, short_name};
use crate::sys::HISTORY_LEN;
use crate::theme::Palette;
use crate::ui::*;
use crate::util::*;

/// One datum shown by an `AreaChart`: up to two series (`a`, `b`) in display
/// units plus their raw values for tooltips.
#[derive(Clone)]
pub struct GraphDatum {
    pub x: SharedString,
    pub a: f64,
    pub b: f64,
    pub a_raw: f64,
    pub b_raw: f64,
}

fn series(
    len: usize,
    a: impl Fn(usize) -> (f64, f64),
    b: Option<impl Fn(usize) -> (f64, f64)>,
) -> Vec<GraphDatum> {
    (0..len)
        .map(|i| {
            let (av, araw) = a(i);
            let (bv, braw) = b.as_ref().map(|f| f(i)).unwrap_or((0.0, 0.0));
            GraphDatum {
                x: format!("{i}").into(),
                a: av,
                b: bv,
                a_raw: araw,
                b_raw: braw,
            }
        })
        .collect()
}

fn fill_for(color: Hsla) -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(color.opacity(0.46), 0.0),
        linear_color_stop(color.opacity(0.05), 1.0),
    )
}

impl TaskManagerApp {
    pub fn performance_page(
        &mut self,
        pal: &Palette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let list = v_flex()
            .id("perf-list")
            .w(px(286.))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(pal.divider)
            .py_3()
            .px_2()
            .gap_1()
            .overflow_y_scroll()
            .child(
                div()
                    .px_2()
                    .pb_2()
                    .text_size(px(12.))
                    .font_semibold()
                    .text_color(pal.text_secondary)
                    .child("Performance"),
            )
            .children(
                PerfTab::ALL
                    .iter()
                    .map(|tab| self.perf_tile(*tab, pal, cx).into_any_element())
                    .collect::<Vec<_>>(),
            );

        let detail = self.perf_detail(pal, cx);

        h_flex().size_full().child(list).child(detail)
    }

    fn perf_tile(&self, tab: PerfTab, pal: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = &self.snapshot;
        let selected = self.perf_tab == tab;
        let hist = |d: &[f32], n: usize| last_n(d, n);
        let (title, value, subtitle, data, max, color): (
            String,
            String,
            String,
            Vec<f32>,
            f32,
            Hsla,
        ) = match tab {
            PerfTab::Cpu => (
                "CPU".into(),
                format_pct(snap.cpu.usage),
                format!(
                    "{} logical · {}",
                    snap.cpu.logical,
                    format_ghz(snap.cpu.speed_mhz as f64)
                ),
                hist(&snap.history.cpu, 60),
                100.0,
                pal.cpu,
            ),
            PerfTab::Memory => (
                "Memory".into(),
                format_pct(snap.mem.used_pct),
                format!(
                    "{} / {}",
                    format_memory(snap.mem.used),
                    format_memory(snap.mem.total)
                ),
                hist(&snap.history.mem, 60),
                100.0,
                pal.mem,
            ),
            PerfTab::Disk => {
                let d = snap.disk();
                (
                    "Disk".into(),
                    format_pct(d.map(|d| d.active_pct).unwrap_or(0.0)),
                    match d {
                        Some(d) => format!("{} ({})", d.kind, d.name),
                        None => "No disks".into(),
                    },
                    hist(&snap.history.disk, 60),
                    100.0,
                    pal.disk,
                )
            }
            PerfTab::Net => {
                let n = snap.net();
                let total: f64 = snap.nets.iter().map(|x| x.send_rate + x.recv_rate).sum();
                let max = hist(&snap.history.net, 60)
                    .into_iter()
                    .fold(1.0f32, f32::max)
                    * 1.25;
                (
                    n.map(|n| n.kind.clone())
                        .unwrap_or_else(|| "Network".into()),
                    format_net_rate(total),
                    match n {
                        Some(n) => format!(
                            "Send {} · Receive {}",
                            format_net_rate(n.send_rate),
                            format_net_rate(n.recv_rate)
                        ),
                        None => "No adapter".into(),
                    },
                    hist(&snap.history.net, 60),
                    max.max(1.0),
                    pal.net,
                )
            }
            PerfTab::Gpu => {
                let g = snap.gpu();
                (
                    "GPU 0".into(),
                    format_pct(g.map(|g| g.usage_pct).unwrap_or(0.0)),
                    match g {
                        Some(g) => short_name(&g.name, 26),
                        None => "No GPU".into(),
                    },
                    hist(&snap.history.gpu, 60),
                    100.0,
                    pal.gpu,
                )
            }
        };

        h_flex()
            .id(("perf-tile", tab.index()))
            .relative()
            .w_full()
            .h(px(84.))
            .px_2()
            .gap_3()
            .items_center()
            .rounded(px(6.))
            .cursor_pointer()
            .when(selected, |this| this.bg(pal.nav_selected))
            .when(!selected, |this| this.hover(|s| s.bg(pal.row_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.perf_tab = tab;
                cx.notify();
            }))
            .when(selected, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(px(16.))
                        .bottom(px(16.))
                        .w(px(3.))
                        .rounded_full()
                        .bg(pal.accent),
                )
            })
            .child(
                div()
                    .w(px(86.))
                    .h(px(52.))
                    .flex_shrink_0()
                    .rounded(px(4.))
                    .bg(pal.graph_bg)
                    .border_1()
                    .border_color(pal.graph_border)
                    .overflow_hidden()
                    .child(sparkline(data, color, max, pal.graph_grid, true)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_semibold()
                            .text_color(color)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_semibold()
                            .text_color(pal.text)
                            .truncate()
                            .child(value),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(pal.text_secondary)
                            .truncate()
                            .child(subtitle),
                    ),
            )
    }

    fn chart_frame(
        &self,
        id: (&'static str, usize),
        data: Vec<GraphDatum>,
        y_max: f64,
        series: Vec<(Hsla, &'static str)>,
        tip: impl Fn(&GraphDatum, usize) -> String + 'static,
        pal: &Palette,
        height: Pixels,
        title: &'static str,
    ) -> impl IntoElement {
        let c1 = series.first().map(|s| s.0).unwrap_or(pal.cpu);
        let c2 = series.get(1).map(|s| s.0);
        let mut chart = AreaChart::new(data)
            .id(id)
            .accessibility_label(title)
            .x(|d| d.x.clone())
            .y(|d| d.a)
            .stroke(c1)
            .fill(fill_for(c1))
            .linear()
            .y_domain(0.0, y_max.max(1.0))
            .point_count(HISTORY_LEN)
            .appear(false)
            .x_axis(false)
            .y_axis(false)
            .grid(true)
            .grid_columns(4)
            .grid_dashed(false)
            .y_tick_count(5)
            .tooltip_title(move |_| SharedString::from(title))
            .tooltip_value(move |d, series_ix, _| SharedString::from(tip(d, series_ix)));
        if let Some(color) = c2 {
            chart = chart
                .y(|d| d.b)
                .stroke(color)
                .fill(fill_for(color))
                .linear();
        }

        v_flex()
            .gap_1p5()
            .w_full()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .w_full()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_semibold()
                            .text_color(pal.text_secondary)
                            .child(title),
                    )
                    .child(
                        h_flex().gap_3().children(
                            series
                                .iter()
                                .map(|(color, name)| legend_dot(*color, (*name).to_string(), pal))
                                .collect::<Vec<_>>(),
                        ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(height)
                    .rounded(px(6.))
                    .bg(pal.graph_bg)
                    .border_1()
                    .border_color(pal.graph_border)
                    .overflow_hidden()
                    .p_1()
                    .child(chart),
            )
    }

    fn perf_detail(&self, pal: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = &self.snapshot;
        let body = match self.perf_tab {
            PerfTab::Cpu => self.perf_detail_cpu(pal),
            PerfTab::Memory => self.perf_detail_memory(pal),
            PerfTab::Disk => self.perf_detail_disk(pal),
            PerfTab::Net => self.perf_detail_net(pal),
            PerfTab::Gpu => self.perf_detail_gpu(pal),
        };
        let _ = (snap, cx);
        v_flex()
            .id("perf-detail")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.perf_scroll)
            .p_5()
            .child(body)
    }

    fn detail_heading(&self, title: String, subtitle: String, pal: &Palette) -> impl IntoElement {
        v_flex()
            .gap_0p5()
            .child(
                div()
                    .text_size(px(24.))
                    .font_semibold()
                    .text_color(pal.text)
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(pal.text_secondary)
                    .child(subtitle),
            )
    }

    fn perf_detail_cpu(&self, pal: &Palette) -> AnyElement {
        let snap = &self.snapshot;
        let data: Vec<GraphDatum> = snap
            .history
            .cpu
            .iter()
            .enumerate()
            .map(|(i, v)| GraphDatum {
                x: format!("{i}").into(),
                a: *v as f64,
                b: 0.0,
                a_raw: *v as f64,
                b_raw: 0.0,
            })
            .collect();
        let graph = self.chart_frame(
            ("cpu-graph", 0),
            data,
            100.0,
            vec![(pal.cpu, "Utilization")],
            |d, _| format_pct(d.a_raw as f32),
            pal,
            px(220.),
            "CPU utilization",
        );

        let stats = stat_grid(
            vec![
                ("Utilization", format_pct(snap.cpu.usage)),
                ("Speed", format_ghz(snap.cpu.speed_mhz as f64)),
                (
                    "Temperature",
                    snap.cpu.temperature_c
                        .map(|t| format!("{t:.0} °C"))
                        .unwrap_or_else(|| "—".into()),
                ),
                ("Processes", format_count(snap.cpu.processes as u64)),
                ("Threads", format_count(snap.cpu.threads as u64)),
                ("Handles", format_count(snap.cpu.handles as u64)),
                ("Up time", format_uptime(snap.cpu.uptime_secs)),
                (
                    "Base speed",
                    if snap.cpu.base_mhz > 0.0 {
                        format_ghz(snap.cpu.base_mhz as f64)
                    } else {
                        "—".into()
                    },
                ),
                (
                    "Virtualization",
                    if snap.cpu.virtualization {
                        "Enabled"
                    } else {
                        "Disabled"
                    }
                    .into(),
                ),
            ],
            pal,
            2,
        );
        // Cache hierarchy cards.
        let cache_cards = h_flex()
            .gap_2()
            .flex_wrap()
            .children(snap.cpu.caches.iter().map(|c| {
                let label = match (c.level, c.kind.as_str()) {
                    (1, "Data") => "L1 Data".to_string(),
                    (1, "Instruction") => "L1 Instruction".to_string(),
                    (1, "Unified") => "L1".to_string(),
                    (n, "Data") => format!("L{n} Data"),
                    (n, "Instruction") => format!("L{n} Instruction"),
                    (n, "Unified") => format!("L{n}"),
                    (n, other) => format!("L{n} {other}"),
                };
                v_flex()
                    .gap_1()
                    .w(px(132.))
                    .px_2p5()
                    .py_2()
                    .rounded(px(6.))
                    .bg(pal.surface_alt)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(pal.text_secondary)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_semibold()
                            .text_color(pal.text)
                            .child(format_bytes(c.size)),
                    )
            }));

        let cache_section = v_flex()
            .gap_2()
            .child(
                div()
                    .text_size(px(12.))
                    .font_semibold()
                    .text_color(pal.text_secondary)
                    .child("Cache"),
            )
            .child(cache_cards);
        let left = v_flex()
            .flex_1()
            .min_w_0()
            .gap_4()
            .child(self.detail_heading(
                "CPU".into(),
                format!(
                    "{} · {} physical cores, {} logical processors, {} socket",
                    snap.cpu.model, snap.cpu.physical, snap.cpu.logical, snap.cpu.sockets
                ),
                pal,
            ))
            .child(graph)
            .child(cache_section)
            .child(stats);

        // Logical processor grid.
        let mut grid = v_flex().gap_1p5().w_full();
        let n = snap.history.cpu_cores.len();
        let cores_per_row = 2usize;
        let mut i = 0usize;
        while i < n {
            let mut row = h_flex().gap_2().w_full().items_start();
            for c in 0..cores_per_row {
                let idx = i + c;
                if idx < n {
                    let hist = last_n(&snap.history.cpu_cores[idx], 60);
                    let cur = snap.cpu.per_core.get(idx).copied().unwrap_or(0.0);
                    row = row.child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .w_full()
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(pal.text_secondary)
                                            .child(format!("CPU {idx}")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .font_medium()
                                            .text_color(pal.text)
                                            .child(format_pct(cur)),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(34.))
                                    .rounded(px(4.))
                                    .bg(pal.graph_bg)
                                    .border_1()
                                    .border_color(pal.graph_border)
                                    .overflow_hidden()
                                    .child(sparkline(hist, pal.cpu, 100.0, pal.graph_grid, true)),
                            ),
                    );
                } else {
                    row = row.child(div().flex_1());
                }
            }
            grid = grid.child(row);
            i += cores_per_row;
        }

        let right = v_flex()
            .w(px(330.))
            .flex_shrink_0()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .w_full()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_semibold()
                            .text_color(pal.text_secondary)
                            .child("Logical processors"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(pal.text_tertiary)
                            .child(format!("{} logical", n)),
                    ),
            )
            .child(
                div().relative().flex_1().min_h_0().child(
                    div()
                        .id("cores-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.cores_scroll)
                        .child(grid),
                ),
            );

        h_flex()
            .gap_5()
            .w_full()
            .items_start()
            .child(left)
            .child(right)
            .into_any_element()
    }

    fn perf_detail_memory(&self, pal: &Palette) -> AnyElement {
        let snap = &self.snapshot;
        let m = &snap.mem;
        let data: Vec<GraphDatum> = snap
            .history
            .mem
            .iter()
            .enumerate()
            .map(|(i, v)| GraphDatum {
                x: format!("{i}").into(),
                a: *v as f64,
                b: 0.0,
                a_raw: (*v as f64 / 100.0) * m.total as f64,
                b_raw: 0.0,
            })
            .collect();
        let graph = self.chart_frame(
            ("mem-graph", 1),
            data,
            100.0,
            vec![(pal.mem, "In use")],
            |d, _| {
                format!(
                    "{} ({})",
                    format_memory(d.a_raw as u64),
                    format_pct(d.a as f32)
                )
            },
            pal,
            px(220.),
            "Memory usage",
        );
        let total = m.total.max(1) as f32;
        let frac = |v: u64| (v as f32 / total).clamp(0.0, 1.0);
        let comp_bar = h_flex()
            .w_full()
            .h(px(14.))
            .rounded(px(4.))
            .overflow_hidden()
            .bg(pal.track)
            .child(div().h_full().w(relative(frac(m.used))).bg(pal.mem))
            .child(
                div()
                    .h_full()
                    .w(relative(frac(m.cached)))
                    .bg(pal.mem.opacity(0.42)),
            )
            .child(div().h_full().w(relative(frac(m.free))).bg(pal.track));
        let comp = v_flex()
            .gap_2()
            .w_full()
            .child(
                div()
                    .text_size(px(12.))
                    .font_semibold()
                    .text_color(pal.text_secondary)
                    .child("Memory composition"),
            )
            .child(comp_bar)
            .child(
                h_flex()
                    .gap_4()
                    .flex_wrap()
                    .child(legend_dot(
                        pal.mem,
                        format!("In use {}", format_memory(m.used)),
                        pal,
                    ))
                    .child(legend_dot(
                        pal.mem.opacity(0.42),
                        format!("Cached {}", format_memory(m.cached)),
                        pal,
                    ))
                    .child(legend_dot(
                        pal.track,
                        format!("Free {}", format_memory(m.free)),
                        pal,
                    )),
            );
        let stats = stat_grid(
            vec![
                (
                    "In use",
                    format!("{} ({})", format_memory(m.used), format_pct(m.used_pct)),
                ),
                ("Available", format_memory(m.available)),
                (
                    "Committed",
                    format!(
                        "{} / {}",
                        format_memory(m.committed),
                        format_memory(m.commit_limit)
                    ),
                ),
                ("Cached", format_memory(m.cached)),
                ("Paged pool", format_memory(m.paged_pool)),
                ("Non-paged pool", format_memory(m.nonpaged_pool)),
                ("Speed", format_ghz(m.speed_mhz as f64)),
                (
                    "Swap",
                    format!(
                        "{} / {}",
                        format_memory(m.swap_used),
                        format_memory(m.swap_total)
                    ),
                ),
            ],
            pal,
            2,
        );
        v_flex()
            .gap_4()
            .w_full()
            .child(self.detail_heading(
                "Memory".into(),
                format!(
                    "{} in use of {} ({}) · {} available",
                    format_memory(m.used),
                    format_memory(m.total),
                    format_pct(m.used_pct),
                    format_memory(m.available)
                ),
                pal,
            ))
            .child(graph)
            .child(comp)
            .child(stats)
            .into_any_element()
    }

    fn perf_detail_disk(&self, pal: &Palette) -> AnyElement {
        let snap = &self.snapshot;
        let Some(d) = snap.disk() else {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child("No disks detected")
                .into_any_element();
        };
        let active: Vec<GraphDatum> = snap
            .history
            .disk
            .iter()
            .enumerate()
            .map(|(i, v)| GraphDatum {
                x: format!("{i}").into(),
                a: *v as f64,
                b: 0.0,
                a_raw: *v as f64,
                b_raw: 0.0,
            })
            .collect();
        let g1 = self.chart_frame(
            ("disk-active", 2),
            active,
            100.0,
            vec![(pal.disk, "Active time")],
            |d, _| format_pct(d.a_raw as f32),
            pal,
            px(200.),
            "Active time",
        );
        let max_rate = snap
            .history
            .disk_read
            .iter()
            .chain(snap.history.disk_write.iter())
            .fold(0.0f32, |a, b| a.max(*b))
            .max(1.0);
        let y_max = (max_rate as f64 * 1.25).max(1024.0 * 1024.0);
        let len = snap.history.disk_read.len();
        let transfer = series(
            len,
            |i| {
                let v = snap.history.disk_read.get(i).copied().unwrap_or(0.0) as f64;
                (v, v)
            },
            Some(|i| {
                let v = snap.history.disk_write.get(i).copied().unwrap_or(0.0) as f64;
                (v, v)
            }),
        );
        let g2 = self.chart_frame(
            ("disk-transfer", 2),
            transfer,
            y_max,
            vec![(pal.cpu, "Read"), (pal.disk, "Write")],
            |d, ix| format_rate(if ix == 0 { d.a_raw } else { d.b_raw }),
            pal,
            px(180.),
            "Disk transfer rate",
        );
        let stats = stat_grid(
            vec![
                ("Capacity", format_bytes(d.capacity)),
                ("Type", d.kind.clone()),
                ("Model", d.model.clone()),
                (
                    "System disk",
                    if d.is_system {
                        "Yes".into()
                    } else {
                        "No".into()
                    },
                ),
                ("Active time", format_pct(d.active_pct)),
                (
                    "Average response time",
                    if d.read_iops + d.write_iops > 0.0 {
                        format!(
                            "{:.2} ms",
                            (d.active_pct as f64 / 100.0)
                                / ((d.read_iops + d.write_iops).max(1.0) as f64)
                                * 1000.0
                        )
                    } else {
                        "0.00 ms".into()
                    },
                ),
                ("Read speed", format_rate(d.read_rate)),
                ("Write speed", format_rate(d.write_rate)),
                ("Read IOPS", format!("{:.0}", d.read_iops)),
                ("Write IOPS", format!("{:.0}", d.write_iops)),
                (
                    "Temperature",
                    d.temperature_c
                        .map(|t| format!("{t:.0} °C"))
                        .unwrap_or_else(|| "—".into()),
                ),
                ("Device node", format!("/dev/{}", d.name)),
            ],
            pal,
            2,
        );
        v_flex()
            .gap_4()
            .w_full()
            .child(self.detail_heading(
                format!("Disk · {}", d.name),
                format!("{} · {} · {}", d.kind, d.model, format_bytes(d.capacity)),
                pal,
            ))
            .child(g1)
            .child(g2)
            .child(stats)
            .into_any_element()
    }

    fn perf_detail_net(&self, pal: &Palette) -> AnyElement {
        let snap = &self.snapshot;
        let Some(n) = snap.net() else {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child("No network adapters detected")
                .into_any_element();
        };
        let total_send: f64 = snap.nets.iter().map(|x| x.send_rate).sum();
        let total_recv: f64 = snap.nets.iter().map(|x| x.recv_rate).sum();
        let max_rate = snap
            .history
            .net_send
            .iter()
            .chain(snap.history.net_recv.iter())
            .fold(0.0f32, |a, b| a.max(*b));
        let y_max = ((max_rate as f64 * 8.0 / 1e6) * 1.3).max(1.0);
        let len = snap.history.net_recv.len();
        let data = series(
            len,
            |i| {
                let v = snap.history.net_recv.get(i).copied().unwrap_or(0.0) as f64;
                (v * 8.0 / 1e6, v)
            },
            Some(|i| {
                let v = snap.history.net_send.get(i).copied().unwrap_or(0.0) as f64;
                (v * 8.0 / 1e6, v)
            }),
        );
        let graph = self.chart_frame(
            ("net-graph", 3),
            data,
            y_max,
            vec![(pal.net, "Receive"), (pal.cpu, "Send")],
            |d, ix| format_net_rate(if ix == 0 { d.a_raw } else { d.b_raw }),
            pal,
            px(220.),
            "Throughput",
        );
        let stats = stat_grid(
            vec![
                ("Adapter", n.name.clone()),
                ("Connection type", n.kind.clone()),
                ("Send", format_net_rate(total_send)),
                ("Receive", format_net_rate(total_recv)),
                (
                    "Link speed",
                    if n.link_speed_bps > 0 {
                        format!("{:.0} Mbps", n.link_speed_bps as f64 / 1e6)
                    } else {
                        "Unknown".into()
                    },
                ),
                ("Throughput", format_net_rate(n.send_rate + n.recv_rate)),
                ("Utilization (of link)", format_pct(n.usage_pct)),
                (
                    "IPv4 address",
                    if n.ip.is_empty() {
                        "—".into()
                    } else {
                        n.ip.clone()
                    },
                ),
                (
                    "MAC address",
                    if n.mac.is_empty() {
                        "—".into()
                    } else {
                        n.mac.clone()
                    },
                ),
                ("Total sent", format_bytes(n.total_sent)),
                ("Total received", format_bytes(n.total_recv)),
            ],
            pal,
            2,
        );
        v_flex()
            .gap_4()
            .w_full()
            .child(self.detail_heading(
                n.kind.clone(),
                format!(
                    "{} · Send {} · Receive {}",
                    n.name,
                    format_net_rate(total_send),
                    format_net_rate(total_recv)
                ),
                pal,
            ))
            .child(graph)
            .child(stats)
            .into_any_element()
    }

    fn perf_detail_gpu(&self, pal: &Palette) -> AnyElement {
        let snap = &self.snapshot;
        let Some(g) = snap.gpu() else {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child("No GPU detected")
                .into_any_element();
        };
        let gb = 1024.0 * 1024.0 * 1024.0;
        let util: Vec<GraphDatum> = snap
            .history
            .gpu
            .iter()
            .enumerate()
            .map(|(i, v)| GraphDatum {
                x: format!("{i}").into(),
                a: *v as f64,
                b: 0.0,
                a_raw: *v as f64,
                b_raw: 0.0,
            })
            .collect();
        let g1 = self.chart_frame(
            ("gpu-util", 4),
            util,
            100.0,
            vec![(pal.gpu, "Utilization")],
            |d, _| format_pct(d.a_raw as f32),
            pal,
            px(180.),
            "GPU utilization",
        );
        let mem_max = (g.mem_total as f64 / gb).max(1.0);
        let mem: Vec<GraphDatum> = snap
            .history
            .gpu_mem
            .iter()
            .enumerate()
            .map(|(i, used)| {
                let used = *used as f64;
                GraphDatum {
                    x: format!("{i}").into(),
                    a: used / gb,
                    b: 0.0,
                    a_raw: used,
                    b_raw: 0.0,
                }
            })
            .collect();
        let g2 = self.chart_frame(
            ("gpu-mem", 4),
            mem,
            mem_max,
            vec![(pal.mem, "GPU memory")],
            |d, _| format_bytes(d.a_raw as u64),
            pal,
            px(150.),
            "GPU memory usage",
        );
        let engine_name = |e: &str| match e {
            "render" => "3D".to_string(),
            "copy" => "Copy".to_string(),
            "video" => "Video".to_string(),
            "video-enhance" => "Video Enhance".to_string(),
            "compute" => "Compute".to_string(),
            "graphics" => "Graphics".to_string(),
            "memory" => "Memory".to_string(),
            "encoder" => "Encoder".to_string(),
            "decoder" => "Decoder".to_string(),
            other => other.to_string(),
        };
        let engines = h_flex()
            .gap_2()
            .flex_wrap()
            .children(g.engines.iter().map(|(name, pct)| {
                v_flex()
                    .gap_1()
                    .w(px(132.))
                    .px_2p5()
                    .py_2()
                    .rounded(px(6.))
                    .bg(pal.surface_alt)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .justify_between()
                            .w_full()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(pal.text_secondary)
                                    .child(engine_name(name)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_semibold()
                                    .child(format_pct(*pct)),
                            ),
                    )
                    .child(
                        div().w_full().h(px(4.)).rounded_full().bg(pal.track).child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(pal.gpu)
                                .w(relative((*pct / 100.0).clamp(0.0, 1.0))),
                        ),
                    )
            }));
        let mem_label = if g.vendor == "NVIDIA" {
            "dedicated GPU memory"
        } else {
            "shared system memory"
        };
        let mut stat_items: Vec<(&'static str, String)> = vec![
            ("Utilization", format_pct(g.usage_pct)),
            (
                "GPU memory",
                format!(
                    "{} / {}",
                    format_bytes(g.mem_used),
                    format_bytes(g.mem_total)
                ),
            ),
            ("GPU processes", g.processes.to_string()),
        ];
        if let Some(t) = g.temperature_c {
            stat_items.push(("Temperature", format!("{t:.0} °C")));
        }
        match (g.power_draw_w, g.power_limit_w) {
            (Some(draw), Some(limit)) => {
                stat_items.push(("Power", format!("{draw:.0} / {limit:.0} W")))
            }
            (Some(draw), None) => stat_items.push(("Power", format!("{draw:.0} W"))),
            _ => {}
        }
        if g.clock_core_mhz.is_some() || g.clock_mem_mhz.is_some() {
            let core = g
                .clock_core_mhz
                .map(|v| format!("{v} MHz"))
                .unwrap_or_else(|| "—".into());
            let mem = g
                .clock_mem_mhz
                .map(|v| format!("{v} MHz"))
                .unwrap_or_else(|| "—".into());
            stat_items.push(("Clocks", format!("{core} core · {mem} memory")));
        }
        stat_items.extend([
            (
                "Driver",
                format!("{} (kernel {})", g.driver, snap.host.kernel),
            ),
            ("Vendor", g.vendor.clone()),
            (
                "PCI bus",
                if g.pci.is_empty() {
                    "—".into()
                } else {
                    g.pci.clone()
                },
            ),
            ("Adapter", g.name.clone()),
            (
                "Engine busiest",
                g.engines
                    .first()
                    .map(|(n, p)| format!("{} {}", engine_name(n), format_pct(*p)))
                    .unwrap_or_else(|| "—".into()),
            ),
        ]);
        let stats = stat_grid(stat_items, pal, 2);
        v_flex()
            .gap_4()
            .w_full()
            .child(self.detail_heading(
                "GPU 0".into(),
                format!("{} · {} · {}", g.name, g.vendor, mem_label),
                pal,
            ))
            .child(g1)
            .child(g2)
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_semibold()
                            .text_color(pal.text_secondary)
                            .child("Engines"),
                    )
                    .child(engines),
            )
            .child(stats)
            .into_any_element()
    }
}
