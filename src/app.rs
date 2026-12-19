//! Application state, background polling, and commands.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use gpui_kit::component::{
    Sizable as _, VirtualListScrollHandle, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    notification::NotificationType,
    v_flex,
};
use gpui_kit::*;

use crate::columns::{ColumnLayout, DetailColumn, ProcColumn, ResizeOrigin};
use crate::settings::Settings;
use crate::sys::{
    self, ProcGroup, ProcessInfo, ServiceInfo, Snapshot, StartupApp, actions, desktop,
};
use crate::theme::{self, Appearance, Palette};

actions!(
    task_manager,
    [
        FocusSearch,
        RefreshNow,
        EndTask,
        NextPage,
        PrevPage,
        ToggleNav
    ]
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Processes,
    Performance,
    AppHistory,
    StartupApps,
    Users,
    Details,
    Services,
    Settings,
}

impl Page {
    pub const NAV: [Page; 7] = [
        Page::Processes,
        Page::Performance,
        Page::AppHistory,
        Page::StartupApps,
        Page::Users,
        Page::Details,
        Page::Services,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::Processes => "Processes",
            Page::Performance => "Performance",
            Page::AppHistory => "App history",
            Page::StartupApps => "Startup apps",
            Page::Users => "Users",
            Page::Details => "Details",
            Page::Services => "Services",
            Page::Settings => "Settings",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Page::Processes => "processes",
            Page::Performance => "performance",
            Page::AppHistory => "app_history",
            Page::StartupApps => "startup_apps",
            Page::Users => "users",
            Page::Details => "details",
            Page::Services => "services",
            Page::Settings => "settings",
        }
    }

    pub fn from_key(key: &str) -> Page {
        match key {
            "performance" => Page::Performance,
            "app_history" => Page::AppHistory,
            "startup_apps" => Page::StartupApps,
            "users" => Page::Users,
            "details" => Page::Details,
            "services" => Page::Services,
            "settings" => Page::Settings,
            _ => Page::Processes,
        }
    }

    pub fn icon(self) -> gpui_kit::assets::IconName {
        use gpui_kit::assets::IconName as I;
        match self {
            Page::Processes => I::LayoutGrid,
            Page::Performance => I::ChartNoAxesCombined,
            Page::AppHistory => I::RotateCcw,
            Page::StartupApps => I::Rocket,
            Page::Users => I::Users,
            Page::Details => I::ListTree,
            Page::Services => I::Settings2,
            Page::Settings => I::Settings,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PerfTab {
    Cpu,
    Memory,
    Disk,
    Net,
    Gpu,
}

impl PerfTab {
    pub const ALL: [PerfTab; 5] = [
        PerfTab::Cpu,
        PerfTab::Memory,
        PerfTab::Disk,
        PerfTab::Net,
        PerfTab::Gpu,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PerfTab::Cpu => "CPU",
            PerfTab::Memory => "Memory",
            PerfTab::Disk => "Disk",
            PerfTab::Net => "Wi-Fi",
            PerfTab::Gpu => "GPU",
        }
    }

    pub fn index(self) -> usize {
        match self {
            PerfTab::Cpu => 0,
            PerfTab::Memory => 1,
            PerfTab::Disk => 2,
            PerfTab::Net => 3,
            PerfTab::Gpu => 4,
        }
    }

    pub fn icon(self) -> gpui_kit::assets::IconName {
        use gpui_kit::assets::IconName as I;
        match self {
            PerfTab::Cpu => I::Cpu,
            PerfTab::Memory => I::MemoryStick,
            PerfTab::Disk => I::HardDrive,
            PerfTab::Net => I::Wifi,
            PerfTab::Gpu => I::Microchip,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    #[default]
    Name,
    Status,
    Cpu,
    Memory,
    Network,
    Disk,
    Gpu,
    GpuMemory,
    GpuEngine,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DetailsSort {
    Name,
    Pid,
    Status,
    User,
    #[default]
    Cpu,
    Memory,
    Description,
    Handles,
    Threads,
    Priority,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProcRow {
    Section { group: ProcGroup, count: usize },
    App { key: String },
    Process { pid: u32, in_app: bool },
    Empty,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcSel {
    App(String),
    Pid(u32),
}

pub struct ProcView {
    pub sort: SortKey,
    pub desc: bool,
    pub rows: Vec<ProcRow>,
    pub item_sizes: Rc<Vec<Size<Pixels>>>,
    pub scroll: VirtualListScrollHandle,
    pub selected: Option<ProcSel>,
    pub expanded: HashSet<String>,
    pub collapsed: [bool; 3],
    pub matching_pids: HashSet<u32>,
}

pub struct DetailsView {
    pub sort: DetailsSort,
    pub desc: bool,
    pub pids: Vec<u32>,
    pub item_sizes: Rc<Vec<Size<Pixels>>>,
    pub scroll: VirtualListScrollHandle,
    pub selected: Option<u32>,
}

pub struct ServicesView {
    pub rows: Vec<ServiceInfo>,
    pub item_sizes: Rc<Vec<Size<Pixels>>>,
    pub scroll: VirtualListScrollHandle,
    pub selected: Option<String>,
    pub sort_desc: bool,
    pub pending: Option<(String, &'static str)>,
}

impl Default for ServicesView {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            item_sizes: Rc::new(Vec::new()),
            scroll: VirtualListScrollHandle::new(),
            selected: None,
            sort_desc: false,
            pending: None,
        }
    }
}

pub struct StartupView {
    pub rows: Vec<StartupApp>,
    pub item_sizes: Rc<Vec<Size<Pixels>>>,
    pub scroll: VirtualListScrollHandle,
    pub selected: Option<String>,
    pub show_all: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UserRow {
    User { uid: u32, count: usize },
    Process { pid: u32 },
}

pub struct UsersView {
    pub rows: Vec<UserRow>,
    pub item_sizes: Rc<Vec<Size<Pixels>>>,
    pub scroll: VirtualListScrollHandle,
    pub expanded: HashSet<u32>,
    pub selected: Option<ProcSel>,
}

pub struct HistoryView {
    pub rows: Vec<sys::AppHistoryEntry>,
    pub item_sizes: Rc<Vec<Size<Pixels>>>,
    pub scroll: VirtualListScrollHandle,
    pub selected: Option<String>,
}

impl Default for HistoryView {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            item_sizes: Rc::new(Vec::new()),
            scroll: VirtualListScrollHandle::new(),
            selected: None,
        }
    }
}

impl Default for ProcView {
    fn default() -> Self {
        Self {
            sort: SortKey::Cpu,
            desc: true,
            rows: Vec::new(),
            item_sizes: Rc::new(Vec::new()),
            scroll: VirtualListScrollHandle::new(),
            selected: None,
            expanded: HashSet::new(),
            collapsed: [false; 3],
            matching_pids: HashSet::new(),
        }
    }
}

impl Default for DetailsView {
    fn default() -> Self {
        Self {
            sort: DetailsSort::Cpu,
            desc: true,
            pids: Vec::new(),
            item_sizes: Rc::new(Vec::new()),
            scroll: VirtualListScrollHandle::new(),
            selected: None,
        }
    }
}

impl Default for StartupView {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            item_sizes: Rc::new(Vec::new()),
            scroll: VirtualListScrollHandle::new(),
            selected: None,
            show_all: false,
        }
    }
}

impl Default for UsersView {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            item_sizes: Rc::new(Vec::new()),
            scroll: VirtualListScrollHandle::new(),
            expanded: HashSet::new(),
            selected: None,
        }
    }
}

pub struct JobResult {
    pub message: Result<String, String>,
    pub refresh_services: bool,
    pub refresh_startup: bool,
}

pub const ROW_APP: Pixels = px(36.);
pub const ROW_PROC: Pixels = px(32.);
pub const ROW_SECTION: Pixels = px(36.);

pub struct TaskManagerApp {
    pub sampler: sys::Sampler,
    pub snapshot: Arc<Snapshot>,
    pub settings: Settings,
    pub appearance: Appearance,
    pub page: Page,
    pub perf_tab: PerfTab,
    pub nav_expanded: bool,
    pub search: Entity<InputState>,
    pub search_query: String,
    pub pv: ProcView,
    pub dv: DetailsView,
    pub sv: ServicesView,
    pub stv: StartupView,
    pub uv: UsersView,
    pub av: HistoryView,
    pub perf_scroll: ScrollHandle,
    pub cores_scroll: ScrollHandle,
    pub settings_scroll: ScrollHandle,
    /// Processes table columns: order and widths, user-customizable.
    pub proc_cols: ColumnLayout<ProcColumn>,
    /// Details table columns: order and widths, user-customizable.
    pub detail_cols: ColumnLayout<DetailColumn>,
    pub proc_resize: Option<ResizeOrigin>,
    pub detail_resize: Option<ResizeOrigin>,
    /// Insertion gap (column index) for an in-progress header drag.
    pub proc_col_gap: Option<usize>,
    pub detail_col_gap: Option<usize>,
    /// Horizontal scroll for the table header + rows (they scroll together).
    pub proc_hscroll: ScrollHandle,
    pub detail_hscroll: ScrollHandle,
    pub run_task_input: Entity<InputState>,
    pub run_task_admin: bool,
    pub affinity_input: Entity<InputState>,
    pub affinity_pid: Option<u32>,
    pub affinity_name: String,
    pub job_tx: Sender<JobResult>,
    pub job_rx: Receiver<JobResult>,
    pub focus_handle: FocusHandle,
}

impl TaskManagerApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = Settings::load();
        let appearance = match settings.theme.as_str() {
            "dark" => Appearance::Dark,
            "light" => Appearance::Light,
            _ => match window.appearance() {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
                _ => Appearance::Light,
            },
        };
        theme::apply(cx, appearance);

        let sampler = sys::Sampler::start(settings.speed_ms);
        // Prime the first sample synchronously so the window never opens empty.
        let deadline = std::time::Instant::now() + Duration::from_millis(700);
        while !sampler.started.load(std::sync::atomic::Ordering::Relaxed)
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        let snapshot = sampler.snapshot();

        let search = cx
            .new(|cx| InputState::new(window, cx).placeholder("Search processes, apps, services"));
        cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let q = state.read(cx).value().trim().to_string();
                    if q != this.search_query {
                        this.search_query = q;
                        this.rebuild_lists();
                        cx.notify();
                    }
                }
            },
        )
        .detach();

        let run_task_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("e.g. gnome-calculator, or: sh -c 'sleep 30'")
        });
        let affinity_input = cx.new(|cx| InputState::new(window, cx).placeholder("0,1,2-5"));

        // Enter submits the "Create new task" dialog, like the OK button.
        cx.subscribe_in(
            &run_task_input,
            window,
            |this: &mut Self, _state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.run_new_task(window, cx);
                    window.close_dialog(cx);
                }
            },
        )
        .detach();
        // Enter applies the affinity dialog.
        cx.subscribe_in(
            &affinity_input,
            window,
            |this: &mut Self, _state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) && this.affinity_pid.is_some() {
                    let name = this.affinity_name.clone();
                    this.apply_affinity(&name, window, cx);
                    window.close_dialog(cx);
                }
            },
        )
        .detach();

        let (job_tx, job_rx) = std::sync::mpsc::channel();

        let proc_cols = ColumnLayout::<ProcColumn>::from_settings(
            &settings.proc_column_order,
            &settings.proc_column_widths,
            &settings.proc_hidden_columns,
        );
        let detail_cols = ColumnLayout::<DetailColumn>::from_settings(
            &settings.detail_column_order,
            &settings.detail_column_widths,
            &settings.detail_hidden_columns,
        );

        let mut app = Self {
            sampler,
            snapshot,
            page: Page::from_key(&settings.start_page),
            perf_tab: PerfTab::Cpu,
            nav_expanded: !settings.compact_nav,
            settings,
            appearance,
            search,
            search_query: String::new(),
            pv: ProcView {
                sort: SortKey::Cpu,
                desc: true,
                item_sizes: Rc::new(Vec::new()),
                scroll: VirtualListScrollHandle::new(),
                ..Default::default()
            },
            dv: DetailsView {
                sort: DetailsSort::Cpu,
                desc: true,
                item_sizes: Rc::new(Vec::new()),
                scroll: VirtualListScrollHandle::new(),
                ..Default::default()
            },
            sv: ServicesView::default(),
            stv: StartupView::default(),
            uv: UsersView::default(),
            av: HistoryView::default(),
            perf_scroll: ScrollHandle::new(),
            cores_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            proc_cols,
            detail_cols,
            proc_resize: None,
            detail_resize: None,
            proc_col_gap: None,
            detail_col_gap: None,
            proc_hscroll: ScrollHandle::new(),
            detail_hscroll: ScrollHandle::new(),
            run_task_input,
            run_task_admin: false,
            affinity_input,
            affinity_pid: None,
            affinity_name: String::new(),
            job_tx,
            job_rx,
            focus_handle: cx.focus_handle(),
        };
        app.rebuild_lists();
        window.focus(&app.focus_handle, cx);

        // Poll the sampler in the background; the UI only redraws when a new
        // snapshot or an async job result arrives (on-demand rendering).
        cx.spawn_in(window, async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let alive = entity.update_in(cx, |this, window, cx| this.poll(window, cx));
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        app
    }

    // ------------------------------------------------------------------
    // Polling
    // ------------------------------------------------------------------

    fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        if let Some(snap) = self.sampler.take_if_dirty() {
            self.snapshot = snap;
            self.rebuild_lists();
            changed = true;
        }
        while let Ok(job) = self.job_rx.try_recv() {
            match &job.message {
                Ok(msg) => window.push_notification((NotificationType::Success, msg.clone()), cx),
                Err(err) => window.push_notification((NotificationType::Error, err.clone()), cx),
            }
            if job.refresh_services {
                self.sampler.request_services_refresh();
            }
            if job.refresh_startup {
                self.sampler.request_startup_refresh();
            }
            self.sv.pending = None;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    pub fn refresh_lists(&mut self, cx: &mut Context<Self>) {
        self.rebuild_lists();
        cx.notify();
    }

    pub fn rebuild_lists(&mut self) {
        self.rebuild_proc_rows();
        self.rebuild_details_rows();
        self.rebuild_service_rows();
        self.rebuild_startup_rows();
        self.rebuild_users_rows();
        self.rebuild_history_rows();
    }

    fn matches(&self, haystack: &[&str]) -> bool {
        if self.search_query.is_empty() {
            return true;
        }
        let q = self.search_query.to_lowercase();
        haystack.iter().any(|h| h.to_lowercase().contains(&q))
    }

    pub fn proc_matches(&self, p: &ProcessInfo) -> bool {
        if self.search_query.is_empty() {
            return true;
        }
        let pid_str = p.pid.to_string();
        self.matches(&[
            &p.display_name,
            &p.name,
            &p.cmdline,
            &p.exe,
            &p.description,
            &p.app_name,
            &p.user,
            &p.unit,
            &pid_str,
        ])
    }

    pub(crate) fn rebuild_proc_rows(&mut self) {
        let snap = self.snapshot.clone();
        let q = self.search_query.clone();
        let sort = self.pv.sort;
        let desc = self.pv.desc;
        let expanded = &self.pv.expanded;
        let collapsed = self.pv.collapsed;
        let mut rows: Vec<ProcRow> = Vec::new();
        let mut sizes: Vec<Size<Pixels>> = Vec::new();
        let mut matching: HashSet<u32> = HashSet::new();

        let cmp_f32 = |a: f32, b: f32| a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal);

        // ----- Apps -----
        let mut app_keys: Vec<&String> = snap.groups.keys().collect();
        let name_key = |k: &String| {
            snap.groups
                .get(k)
                .map(|g| g.name.to_lowercase())
                .unwrap_or_default()
        };
        app_keys.sort_by(|a, b| {
            let ord = match sort {
                SortKey::Name => name_key(a).cmp(&name_key(b)),
                SortKey::Status => {
                    let sa = snap.groups.get(*a).map(|g| g.suspended).unwrap_or(false);
                    let sb = snap.groups.get(*b).map(|g| g.suspended).unwrap_or(false);
                    sa.cmp(&sb)
                }
                SortKey::Cpu => {
                    let ca = snap.groups.get(*a).map(|g| g.cpu_pct).unwrap_or(0.0);
                    let cb = snap.groups.get(*b).map(|g| g.cpu_pct).unwrap_or(0.0);
                    cmp_f32(ca, cb)
                }
                SortKey::Memory => {
                    let ca = snap.groups.get(*a).map(|g| g.memory).unwrap_or(0);
                    let cb = snap.groups.get(*b).map(|g| g.memory).unwrap_or(0);
                    ca.cmp(&cb)
                }
                SortKey::Disk => {
                    let ca = snap.groups.get(*a).map(|g| g.disk_rate).unwrap_or(0.0);
                    let cb = snap.groups.get(*b).map(|g| g.disk_rate).unwrap_or(0.0);
                    cmp_f32(ca as f32, cb as f32)
                }
                SortKey::Network => {
                    let ca = snap.groups.get(*a).map(|g| g.net_send_rate + g.net_recv_rate).unwrap_or(0.0);
                    let cb = snap.groups.get(*b).map(|g| g.net_send_rate + g.net_recv_rate).unwrap_or(0.0);
                    cmp_f32(ca as f32, cb as f32)
                }
                SortKey::Gpu => {
                    let ca = snap.groups.get(*a).map(|g| g.gpu_pct).unwrap_or(0.0);
                    let cb = snap.groups.get(*b).map(|g| g.gpu_pct).unwrap_or(0.0);
                    cmp_f32(ca, cb)
                }
                SortKey::GpuMemory => {
                    let ca = snap.groups.get(*a).map(|g| g.gpu_mem).unwrap_or(0);
                    let cb = snap.groups.get(*b).map(|g| g.gpu_mem).unwrap_or(0);
                    ca.cmp(&cb)
                }
                SortKey::GpuEngine => {
                    let ea = snap
                        .groups
                        .get(*a)
                        .map(|g| g.gpu_engine.to_lowercase())
                        .unwrap_or_default();
                    let eb = snap
                        .groups
                        .get(*b)
                        .map(|g| g.gpu_engine.to_lowercase())
                        .unwrap_or_default();
                    ea.cmp(&eb)
                }
            };
            let ord = if desc { ord.reverse() } else { ord };
            ord.then_with(|| name_key(a).cmp(&name_key(b)))
        });

        // Children of each app.
        let mut app_children: Vec<(String, Vec<u32>)> = Vec::new();
        for key in &app_keys {
            let Some(g) = snap.groups.get(*key) else {
                continue;
            };
            let mut pids = g.pids.clone();
            if !q.is_empty() {
                let group_matches = g.name.to_lowercase().contains(&q.to_lowercase());
                let filtered: Vec<u32> = pids
                    .iter()
                    .copied()
                    .filter(|pid| {
                        group_matches
                            || snap
                                .process(*pid)
                                .map(|p| self.proc_matches(p))
                                .unwrap_or(false)
                    })
                    .collect();
                if filtered.is_empty() && !group_matches {
                    continue;
                }
                pids = filtered;
            }
            let p_sort = sort;
            pids.sort_by(|a, b| {
                let pa = snap.process(*a);
                let pb = snap.process(*b);
                let ord = match p_sort {
                    SortKey::Name | SortKey::Status => {
                        let na = pa
                            .map(|p| p.display_name.to_lowercase())
                            .unwrap_or_default();
                        let nb = pb
                            .map(|p| p.display_name.to_lowercase())
                            .unwrap_or_default();
                        na.cmp(&nb)
                    }
                    SortKey::Cpu => cmp_f32(
                        pa.map(|p| p.cpu_pct).unwrap_or(0.0),
                        pb.map(|p| p.cpu_pct).unwrap_or(0.0),
                    ),
                    SortKey::Memory => pa
                        .map(|p| p.memory)
                        .unwrap_or(0)
                        .cmp(&pb.map(|p| p.memory).unwrap_or(0)),
                    SortKey::Disk => cmp_f32(
                        pa.map(|p| (p.disk_read_rate + p.disk_write_rate) as f32)
                            .unwrap_or(0.0),
                        pb.map(|p| (p.disk_read_rate + p.disk_write_rate) as f32)
                            .unwrap_or(0.0),
                    ),
                    SortKey::Network => cmp_f32(
                        pa.map(|p| (p.net_send_rate + p.net_recv_rate) as f32)
                            .unwrap_or(0.0),
                        pb.map(|p| (p.net_send_rate + p.net_recv_rate) as f32)
                            .unwrap_or(0.0),
                    ),
                    SortKey::Gpu => cmp_f32(
                        pa.map(|p| p.gpu_pct).unwrap_or(0.0),
                        pb.map(|p| p.gpu_pct).unwrap_or(0.0),
                    ),
                    SortKey::GpuMemory => pa
                        .map(|p| p.gpu_mem)
                        .unwrap_or(0)
                        .cmp(&pb.map(|p| p.gpu_mem).unwrap_or(0)),
                    SortKey::GpuEngine => {
                        let ea = pa.map(|p| p.gpu_engine.to_lowercase()).unwrap_or_default();
                        let eb = pb.map(|p| p.gpu_engine.to_lowercase()).unwrap_or_default();
                        ea.cmp(&eb)
                    }
                };
                let ord = if desc { ord.reverse() } else { ord };
                ord.then_with(|| a.cmp(b))
            });
            for p in &pids {
                matching.insert(*p);
            }
            app_children.push(((*key).clone(), pids));
        }

        if !app_children.is_empty() || q.is_empty() {
            let count = app_children.len();
            rows.push(ProcRow::Section {
                group: ProcGroup::Apps,
                count,
            });
            sizes.push(size(px(0.), ROW_SECTION));
            if !collapsed[0] {
                for (key, pids) in app_children {
                    if pids.is_empty() {
                        continue;
                    }
                    rows.push(ProcRow::App { key: key.clone() });
                    sizes.push(size(px(0.), ROW_APP));
                    if expanded.contains(&key) {
                        for pid in pids {
                            rows.push(ProcRow::Process { pid, in_app: true });
                            sizes.push(size(px(0.), ROW_PROC));
                        }
                    }
                }
            }
        }

        // ----- Background / System processes -----
        let mut sort_pids = |group: ProcGroup| -> Vec<u32> {
            let mut pids: Vec<u32> = snap
                .processes
                .iter()
                .filter(|p| p.group == group && p.app_key.is_none() && self.proc_matches(p))
                .map(|p| p.pid)
                .collect();
            pids.sort_by(|a, b| {
                let pa = snap.process(*a);
                let pb = snap.process(*b);
                let ord = match sort {
                    SortKey::Name => {
                        let na = pa
                            .map(|p| p.display_name.to_lowercase())
                            .unwrap_or_default();
                        let nb = pb
                            .map(|p| p.display_name.to_lowercase())
                            .unwrap_or_default();
                        na.cmp(&nb)
                    }
                    SortKey::Status => pa
                        .map(|p| p.status.clone())
                        .unwrap_or_default()
                        .cmp(&pb.map(|p| p.status.clone()).unwrap_or_default()),
                    SortKey::Cpu => cmp_f32(
                        pa.map(|p| p.cpu_pct).unwrap_or(0.0),
                        pb.map(|p| p.cpu_pct).unwrap_or(0.0),
                    ),
                    SortKey::Memory => pa
                        .map(|p| p.memory)
                        .unwrap_or(0)
                        .cmp(&pb.map(|p| p.memory).unwrap_or(0)),
                    SortKey::Disk => cmp_f32(
                        pa.map(|p| (p.disk_read_rate + p.disk_write_rate) as f32)
                            .unwrap_or(0.0),
                        pb.map(|p| (p.disk_read_rate + p.disk_write_rate) as f32)
                            .unwrap_or(0.0),
                    ),
                    SortKey::Network => cmp_f32(
                        pa.map(|p| (p.net_send_rate + p.net_recv_rate) as f32)
                            .unwrap_or(0.0),
                        pb.map(|p| (p.net_send_rate + p.net_recv_rate) as f32)
                            .unwrap_or(0.0),
                    ),
                    SortKey::Gpu => cmp_f32(
                        pa.map(|p| p.gpu_pct).unwrap_or(0.0),
                        pb.map(|p| p.gpu_pct).unwrap_or(0.0),
                    ),
                    SortKey::GpuMemory => pa
                        .map(|p| p.gpu_mem)
                        .unwrap_or(0)
                        .cmp(&pb.map(|p| p.gpu_mem).unwrap_or(0)),
                    SortKey::GpuEngine => {
                        let ea = pa.map(|p| p.gpu_engine.to_lowercase()).unwrap_or_default();
                        let eb = pb.map(|p| p.gpu_engine.to_lowercase()).unwrap_or_default();
                        ea.cmp(&eb)
                    }
                };
                let ord = if desc { ord.reverse() } else { ord };
                ord.then_with(|| {
                    pa.map(|p| p.display_name.to_lowercase())
                        .unwrap_or_default()
                        .cmp(
                            &pb.map(|p| p.display_name.to_lowercase())
                                .unwrap_or_default(),
                        )
                })
            });
            pids
        };

        for (gi, group) in [ProcGroup::Background, ProcGroup::System]
            .iter()
            .enumerate()
        {
            let pids = sort_pids(*group);
            if pids.is_empty() && !q.is_empty() {
                continue;
            }
            if group == &ProcGroup::System && pids.is_empty() {
                continue;
            }
            rows.push(ProcRow::Section {
                group: *group,
                count: pids.len(),
            });
            sizes.push(size(px(0.), ROW_SECTION));
            if !collapsed[gi + 1] {
                for pid in pids {
                    matching.insert(pid);
                    rows.push(ProcRow::Process { pid, in_app: false });
                    sizes.push(size(px(0.), ROW_PROC));
                }
            }
        }
        if rows.is_empty() {
            rows.push(ProcRow::Empty);
            sizes.push(size(px(0.), px(120.)));
        }
        self.pv.matching_pids = matching;
        self.pv.rows = rows;
        self.pv.item_sizes = Rc::new(sizes);
    }

    pub(crate) fn rebuild_details_rows(&mut self) {
        let snap = self.snapshot.clone();
        let sort = self.dv.sort;
        let desc = self.dv.desc;
        let mut pids: Vec<u32> = snap
            .processes
            .iter()
            .filter(|p| self.proc_matches(p))
            .map(|p| p.pid)
            .collect();
        pids.sort_by(|a, b| {
            let pa = snap.process(*a);
            let pb = snap.process(*b);
            let ord = match sort {
                DetailsSort::Name => pa
                    .map(|p| p.display_name.to_lowercase())
                    .unwrap_or_default()
                    .cmp(
                        &pb.map(|p| p.display_name.to_lowercase())
                            .unwrap_or_default(),
                    ),
                DetailsSort::Pid => a.cmp(b),
                DetailsSort::Status => pa
                    .map(|p| p.status.clone())
                    .unwrap_or_default()
                    .cmp(&pb.map(|p| p.status.clone()).unwrap_or_default()),
                DetailsSort::User => pa
                    .map(|p| p.user.clone())
                    .unwrap_or_default()
                    .cmp(&pb.map(|p| p.user.clone()).unwrap_or_default()),
                DetailsSort::Cpu => pa
                    .map(|p| p.cpu_pct)
                    .unwrap_or(0.0)
                    .partial_cmp(&pb.map(|p| p.cpu_pct).unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal),
                DetailsSort::Memory => pa
                    .map(|p| p.memory)
                    .unwrap_or(0)
                    .cmp(&pb.map(|p| p.memory).unwrap_or(0)),
                DetailsSort::Description => pa
                    .map(|p| p.description.to_lowercase())
                    .unwrap_or_default()
                    .cmp(&pb.map(|p| p.description.to_lowercase()).unwrap_or_default()),
                DetailsSort::Handles => pa
                    .map(|p| p.handles)
                    .unwrap_or(0)
                    .cmp(&pb.map(|p| p.handles).unwrap_or(0)),
                DetailsSort::Threads => pa
                    .map(|p| p.threads)
                    .unwrap_or(0)
                    .cmp(&pb.map(|p| p.threads).unwrap_or(0)),
                DetailsSort::Priority => pa
                    .map(|p| p.nice)
                    .unwrap_or(0)
                    .cmp(&pb.map(|p| p.nice).unwrap_or(0)),
            };
            let ord = if desc { ord.reverse() } else { ord };
            ord.then_with(|| a.cmp(b))
        });
        self.dv.item_sizes = Rc::new(pids.iter().map(|_| size(px(0.), px(28.))).collect());
        self.dv.pids = pids;
    }

    fn rebuild_service_rows(&mut self) {
        let q = self.search_query.to_lowercase();
        let pending = self.sv.pending.as_ref().map(|(u, _)| u.clone());
        let mut rows: Vec<ServiceInfo> = self
            .snapshot
            .services
            .iter()
            .filter(|s| {
                q.is_empty()
                    || s.name.to_lowercase().contains(&q)
                    || s.description.to_lowercase().contains(&q)
                    || s.group.to_lowercase().contains(&q)
                    || s.pid.to_string().contains(&q)
            })
            .cloned()
            .collect();
        rows.sort_by(|a, b| {
            let a_run = a.status == "Running";
            let b_run = b.status == "Running";
            let ord = b_run
                .cmp(&a_run)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            if self.sv.sort_desc {
                ord.reverse()
            } else {
                ord
            }
        });
        self.sv.item_sizes = Rc::new(rows.iter().map(|_| size(px(0.), px(34.))).collect());
        self.sv.rows = rows;
        let _ = pending;
    }

    fn rebuild_startup_rows(&mut self) {
        let q = self.search_query.to_lowercase();
        let rows: Vec<StartupApp> = self
            .snapshot
            .startup
            .iter()
            .filter(|s| {
                q.is_empty()
                    || s.name.to_lowercase().contains(&q)
                    || s.publisher.to_lowercase().contains(&q)
                    || s.command.to_lowercase().contains(&q)
                    || s.id.to_lowercase().contains(&q)
            })
            .cloned()
            .collect();
        self.stv.item_sizes = Rc::new(rows.iter().map(|_| size(px(0.), px(40.))).collect());
        self.stv.rows = rows;
    }

    pub(crate) fn rebuild_users_rows(&mut self) {
        let snap = self.snapshot.clone();
        let mut rows: Vec<UserRow> = Vec::new();
        let mut sizes: Vec<Size<Pixels>> = Vec::new();
        for u in &snap.users {
            if u.uid < 1000 {
                continue;
            }
            rows.push(UserRow::User {
                uid: u.uid,
                count: u.pids.len(),
            });
            sizes.push(size(px(0.), px(42.)));
            if self.uv.expanded.contains(&u.uid) {
                for pid in &u.pids {
                    if let Some(p) = snap.process(*pid) {
                        if !self.proc_matches(p) {
                            continue;
                        }
                        rows.push(UserRow::Process { pid: *pid });
                        sizes.push(size(px(0.), px(32.)));
                    }
                }
            }
        }
        self.uv.item_sizes = Rc::new(sizes);
        self.uv.rows = rows;
    }

    fn rebuild_history_rows(&mut self) {
        let q = self.search_query.to_lowercase();
        let rows: Vec<sys::AppHistoryEntry> = self
            .snapshot
            .app_history
            .iter()
            .filter(|e| {
                e.key != APP_HISTORY_SELF
                    && (q.is_empty()
                        || e.name.to_lowercase().contains(&q)
                        || e.key.to_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        self.av.item_sizes = Rc::new(rows.iter().map(|_| size(px(0.), px(36.))).collect());
        self.av.rows = rows;
    }

    // ------------------------------------------------------------------
    // Navigation & theme
    // ------------------------------------------------------------------

    pub fn goto_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        cx.notify();
    }

    pub fn cycle_page(&mut self, forward: bool, cx: &mut Context<Self>) {
        let all = [
            Page::Processes,
            Page::Performance,
            Page::AppHistory,
            Page::StartupApps,
            Page::Users,
            Page::Details,
            Page::Services,
            Page::Settings,
        ];
        let idx = all.iter().position(|p| *p == self.page).unwrap_or(0);
        let next = if forward {
            (idx + 1) % all.len()
        } else {
            (idx + all.len() - 1) % all.len()
        };
        self.page = all[next];
        cx.notify();
    }

    pub fn toggle_nav(&mut self, cx: &mut Context<Self>) {
        self.nav_expanded = !self.nav_expanded;
        self.settings.compact_nav = !self.nav_expanded;
        self.settings.save();
        cx.notify();
    }

    pub fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        self.appearance = appearance;
        self.settings.theme = match appearance {
            Appearance::Light => "light".into(),
            Appearance::Dark => "dark".into(),
        };
        self.settings.save();
        theme::apply(cx, appearance);
        cx.notify();
    }

    pub fn set_theme_pref(&mut self, pref: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.theme = pref.to_string();
        let appearance = match pref {
            "dark" => Appearance::Dark,
            "light" => Appearance::Light,
            _ => match window.appearance() {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
                _ => Appearance::Light,
            },
        };
        self.appearance = appearance;
        self.settings.save();
        theme::apply(cx, appearance);
        cx.notify();
    }

    pub fn set_speed(&mut self, speed_ms: u64, cx: &mut Context<Self>) {
        self.settings.speed_ms = speed_ms;
        self.settings.save();
        self.sampler.set_interval(speed_ms);
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Table column customization
    // ------------------------------------------------------------------

    pub fn persist_proc_columns(&mut self) {
        self.settings.proc_column_order = self.proc_cols.order_keys();
        self.settings.proc_column_widths = self.proc_cols.width_map();
        self.settings.proc_hidden_columns = self.proc_cols.hidden_keys();
        self.settings.save();
    }

    pub fn persist_detail_columns(&mut self) {
        self.settings.detail_column_order = self.detail_cols.order_keys();
        self.settings.detail_column_widths = self.detail_cols.width_map();
        self.settings.detail_hidden_columns = self.detail_cols.hidden_keys();
        self.settings.save();
    }

    pub fn set_proc_column_visible(&mut self, key: &str, visible: bool, cx: &mut Context<Self>) {
        if self.proc_cols.set_visible_by_key(key, visible) {
            self.persist_proc_columns();
            cx.notify();
        }
    }

    pub fn set_detail_column_visible(&mut self, key: &str, visible: bool, cx: &mut Context<Self>) {
        if self.detail_cols.set_visible_by_key(key, visible) {
            self.persist_detail_columns();
            cx.notify();
        }
    }

    pub fn finish_proc_resize(&mut self, cx: &mut Context<Self>) {
        if self.proc_resize.take().is_some() {
            self.persist_proc_columns();
            cx.notify();
        }
    }

    pub fn finish_detail_resize(&mut self, cx: &mut Context<Self>) {
        if self.detail_resize.take().is_some() {
            self.persist_detail_columns();
            cx.notify();
        }
    }

    pub fn reset_proc_column_width(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.proc_cols.reset_width_by_key(key) {
            self.persist_proc_columns();
        }
        cx.notify();
    }

    pub fn reset_detail_column_width(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.detail_cols.reset_width_by_key(key) {
            self.persist_detail_columns();
        }
        cx.notify();
    }

    pub fn reset_proc_columns(&mut self, cx: &mut Context<Self>) {
        self.proc_cols.reset();
        self.proc_resize = None;
        self.proc_col_gap = None;
        self.persist_proc_columns();
        cx.notify();
    }

    pub fn reset_detail_columns(&mut self, cx: &mut Context<Self>) {
        self.detail_cols.reset();
        self.detail_resize = None;
        self.detail_col_gap = None;
        self.persist_detail_columns();
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Process selection & commands
    // ------------------------------------------------------------------

    pub fn select_proc(&mut self, sel: Option<ProcSel>, cx: &mut Context<Self>) {
        self.pv.selected = sel.clone();
        cx.notify();
    }

    /// PIDs (with display names) targeted by the current selection on the
    /// Processes, Details or Users pages.
    pub fn selected_targets(&self) -> Vec<(u32, String)> {
        let snap = &self.snapshot;
        match self.page {
            Page::Processes => match &self.pv.selected {
                Some(ProcSel::App(key)) => snap
                    .groups
                    .get(key)
                    .map(|g| {
                        g.pids
                            .iter()
                            .map(|pid| {
                                let name = snap
                                    .process(*pid)
                                    .map(|p| p.display_name.clone())
                                    .unwrap_or_else(|| g.name.clone());
                                (*pid, name)
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                Some(ProcSel::Pid(pid)) => snap
                    .process(*pid)
                    .map(|p| vec![(*pid, p.display_name.clone())])
                    .unwrap_or_default(),
                None => Vec::new(),
            },
            Page::Details => self
                .dv
                .selected
                .and_then(|pid| {
                    snap.process(pid)
                        .map(|p| vec![(pid, p.display_name.clone())])
                })
                .unwrap_or_default(),
            Page::Users => match &self.uv.selected {
                Some(ProcSel::Pid(pid)) => snap
                    .process(*pid)
                    .map(|p| vec![(*pid, p.display_name.clone())])
                    .unwrap_or_default(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    pub fn selected_label(&self) -> Option<String> {
        match self.page {
            Page::Processes => match &self.pv.selected {
                Some(ProcSel::App(key)) => self.snapshot.groups.get(key).map(|g| g.name.clone()),
                Some(ProcSel::Pid(pid)) => {
                    self.snapshot.process(*pid).map(|p| p.display_name.clone())
                }
                None => None,
            },
            Page::Details => self
                .dv
                .selected
                .and_then(|pid| self.snapshot.process(pid).map(|p| p.display_name.clone())),
            Page::Users => match &self.uv.selected {
                Some(ProcSel::Pid(pid)) => {
                    self.snapshot.process(*pid).map(|p| p.display_name.clone())
                }
                _ => None,
            },
            _ => None,
        }
    }

    pub fn selected_is_efficiency(&self) -> bool {
        let targets = self.selected_targets();
        !targets.is_empty()
            && targets.iter().all(|(pid, _)| {
                self.snapshot
                    .process(*pid)
                    .map(|p| p.efficiency)
                    .unwrap_or(false)
            })
    }

    pub fn end_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.selected_targets();
        if targets.is_empty() {
            window.push_notification((NotificationType::Warning, "Select a process first."), cx);
            return;
        }
        let label = self.selected_label().unwrap_or_else(|| "this task".into());
        if self.settings.confirm_end_task && targets.len() > 1 {
            self.confirm_end_tasks(targets, label, window, cx);
        } else {
            self.end_tasks_now(&targets, window, cx);
        }
    }

    pub fn end_tasks_now(
        &mut self,
        targets: &[(u32, String)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (ok, errors) = actions::end_tasks(targets);
        if ok > 0 {
            let msg = if targets.len() == 1 {
                format!(
                    "Ended task {}",
                    actions::describe(targets[0].0, &targets[0].1)
                )
            } else {
                format!("Ended {} tasks", ok)
            };
            window.push_notification((NotificationType::Success, msg), cx);
        }
        if let Some(first) = errors.first() {
            window.push_notification(
                (
                    NotificationType::Error,
                    format!(
                        "Could not end {}: {first}",
                        actions::describe(targets[0].0, &targets[0].1)
                    ),
                ),
                cx,
            );
        }
        // Clear selection if the selected process no longer exists.
        if let Some(ProcSel::Pid(pid)) = self.pv.selected {
            if targets.iter().any(|(p, _)| *p == pid) {
                self.pv.selected = None;
            }
        }
        if self.page == Page::Details {
            self.dv.selected = None;
        }
        self.uv.selected = None;
        cx.notify();
    }

    fn confirm_end_tasks(
        &mut self,
        targets: Vec<(u32, String)>,
        label: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, _| {
            let view = view.clone();
            let targets = targets.clone();
            dialog
                .title("End task")
                .w(px(420.))
                .child(format!(
                    "Are you sure you want to end “{label}” and its {} process(es)? Unsaved data may be lost.",
                    targets.len()
                ))
                .footer(
                    h_flex()
                        .justify_end()
                        .w_full()
                        .gap_2()
                        .child(
                            Button::new("confirm-end")
                                .danger()
                                .label("End task")
                                .on_click(move |_, window, cx| {
                                    let targets = targets.clone();
                                    let _ = view.update(cx, |this, cx| {
                                        this.end_tasks_now(&targets, window, cx);
                                    });
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("cancel-end")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        ),
                )
        });
    }

    pub fn toggle_efficiency_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.selected_targets();
        if targets.is_empty() {
            window.push_notification((NotificationType::Warning, "Select a process first."), cx);
            return;
        }
        let enable = !self.selected_is_efficiency();
        let mut errors = Vec::new();
        for (pid, name) in &targets {
            if let Err(e) = actions::set_efficiency(*pid, name, enable) {
                errors.push(format!("{}: {e}", actions::describe(*pid, name)));
            }
        }
        if let Some(err) = errors.first() {
            window.push_notification((NotificationType::Error, err.clone()), cx);
        } else {
            let msg = if enable {
                format!(
                    "Efficiency mode enabled for {}",
                    self.selected_label().unwrap_or_else(|| "task".into())
                )
            } else {
                format!(
                    "Efficiency mode disabled for {}",
                    self.selected_label().unwrap_or_else(|| "task".into())
                )
            };
            window.push_notification((NotificationType::Success, msg), cx);
        }
        cx.notify();
    }

    pub fn toggle_expand_app(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.pv.expanded.remove(key) {
            self.pv.expanded.insert(key.to_string());
        }
        self.rebuild_proc_rows();
        cx.notify();
    }

    pub fn toggle_section(&mut self, group: ProcGroup, cx: &mut Context<Self>) {
        let idx = match group {
            ProcGroup::Apps => 0,
            ProcGroup::Background => 1,
            ProcGroup::System => 2,
        };
        self.pv.collapsed[idx] = !self.pv.collapsed[idx];
        self.rebuild_proc_rows();
        cx.notify();
    }

    pub fn set_proc_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {
        if self.pv.sort == key {
            self.pv.desc = !self.pv.desc;
        } else {
            self.pv.sort = key;
            self.pv.desc = !matches!(key, SortKey::Name | SortKey::GpuEngine | SortKey::Network);
        }
        self.rebuild_proc_rows();
        cx.notify();
    }

    pub fn set_details_sort(&mut self, key: DetailsSort, cx: &mut Context<Self>) {
        if self.dv.sort == key {
            self.dv.desc = !self.dv.desc;
        } else {
            self.dv.sort = key;
            self.dv.desc = matches!(
                key,
                DetailsSort::Cpu
                    | DetailsSort::Memory
                    | DetailsSort::Handles
                    | DetailsSort::Threads
                    | DetailsSort::Pid
            );
        }
        self.rebuild_details_rows();
        cx.notify();
    }

    pub fn select_details(&mut self, pid: Option<u32>, cx: &mut Context<Self>) {
        self.dv.selected = pid;
        cx.notify();
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |state, cx| state.focus(window, cx));
    }

    // ------------------------------------------------------------------
    // Startup apps & services
    // ------------------------------------------------------------------

    pub fn set_startup_enabled(
        &mut self,
        id: &str,
        enable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(app) = self.snapshot.startup.iter().find(|a| a.id == id).cloned() else {
            return;
        };
        match desktop::set_startup_enabled(&app, enable) {
            Ok(()) => {
                window.push_notification(
                    (
                        NotificationType::Success,
                        format!(
                            "{} {}",
                            app.name,
                            if enable { "enabled" } else { "disabled" }
                        ),
                    ),
                    cx,
                );
                self.sampler.request_startup_refresh();
            }
            Err(e) => window.push_notification(
                (
                    NotificationType::Error,
                    format!("Could not update startup app: {e}"),
                ),
                cx,
            ),
        }
        cx.notify();
    }

    pub fn toggle_selected_startup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.stv.selected.clone() else {
            window.push_notification(
                (NotificationType::Warning, "Select a startup app first."),
                cx,
            );
            return;
        };
        let Some(app) = self.stv.rows.iter().find(|a| a.id == id) else {
            return;
        };
        let enable = !app.enabled;
        self.set_startup_enabled(&id, enable, window, cx);
    }

    pub fn run_service_action(
        &mut self,
        unit: String,
        action: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sv.pending.is_some() {
            return;
        }
        self.sv.pending = Some((unit.clone(), action));
        self.sv.selected = Some(unit.clone());
        let tx = self.job_tx.clone();
        let unit_bg = unit.clone();
        let unit_msg = unit.clone();
        std::thread::spawn(move || {
            let res = actions::service_action(&unit_bg, action);
            let _ = tx.send(JobResult {
                message: res,
                refresh_services: true,
                refresh_startup: false,
            });
        });
        window.push_notification(
            (
                NotificationType::Info,
                format!("Requested {action} for {unit_msg}…"),
            ),
            cx,
        );
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Dialogs
    // ------------------------------------------------------------------

    /// End a process together with all of its descendants.
    pub fn end_task_tree(&mut self, pid: u32, window: &mut Window, cx: &mut Context<Self>) {
        let snap = self.snapshot.clone();
        let mut targets: Vec<(u32, String)> = Vec::new();
        let mut stack = vec![pid];
        let mut seen = HashSet::new();
        while let Some(cur) = stack.pop() {
            if !seen.insert(cur) {
                continue;
            }
            if let Some(p) = snap.process(cur) {
                targets.push((p.pid, p.display_name.clone()));
                for child in snap.processes.iter().filter(|q| q.ppid == cur) {
                    stack.push(child.pid);
                }
            }
        }
        self.end_tasks_now(&targets, window, cx);
    }

    pub fn open_run_task_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        let input = self.run_task_input.clone();
        let initial_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if initial_focus.replace(false) {
                input.update(cx, |state, cx| state.focus(window, cx));
            }
            let view_footer = view.clone();
            let view_cancel = view.clone();
            let view_admin = view.clone();
            let admin = view
                .upgrade()
                .map(|v| v.read(cx).run_task_admin)
                .unwrap_or(false);
            dialog
                .title("Create new task")
                .w(px(480.))
                .child(
                    v_flex()
                        .gap_3()
                        .child(
                            div()
                                .text_sm()
                                .text_color(Palette::global(cx).text_secondary)
                                .child("Type the name of a program, folder, or command, and Task Manager will open it for you."),
                        )
                        .child(Input::new(&input).small())
                        .child(
                            gpui_kit::component::checkbox::Checkbox::new("run-task-admin")
                                .label("Create this task with administrative privileges")
                                .checked(admin)
                                .on_change(move |checked, _, cx| {
                                    let _ = view_admin.update(cx, |this, cx| {
                                        this.run_task_admin = *checked;
                                        cx.notify();
                                    });
                                }),
                        ),
                )
                .footer(
                    h_flex()
                        .justify_end()
                        .w_full()
                        .gap_2()
                        .child(
                            Button::new("run-task-ok")
                                .primary()
                                .label("Create this task")
                                .on_click(move |_, window, cx| {
                                    let _ = view_footer.update(cx, |this, cx| this.run_new_task(window, cx));
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("run-task-cancel")
                                .label("Cancel")
                                .on_click(move |_, window, cx| {
                                    let _ = view_cancel.update(cx, |this, _| this.run_task_admin = false);
                                    window.close_dialog(cx);
                                }),
                        ),
                )
        });
    }

    pub fn run_new_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let command = self.run_task_input.read(cx).value().trim().to_string();
        let result = if self.run_task_admin {
            let cmd = format!("pkexec /bin/sh -c {}", shell_quote(&command));
            actions::run_new_task(&cmd, None)
        } else {
            actions::run_new_task(&command, None)
        };
        match result {
            Ok(msg) => {
                window.push_notification((NotificationType::Success, msg), cx);
                self.run_task_input.update(cx, |state, cx| {
                    state.set_value("", window, cx);
                });
            }
            Err(e) => window.push_notification((NotificationType::Error, e), cx),
        }
        self.run_task_admin = false;
    }

    pub fn open_properties_dialog(
        &mut self,
        pid: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.snapshot.process(pid).cloned() else {
            window.push_notification(
                (NotificationType::Error, "The process has already exited."),
                cx,
            );
            return;
        };
        window.open_dialog(cx, move |dialog, _, cx| {
            let pal = Palette::global(cx).clone();
            let row = |label: &'static str, value: String| {
                v_flex()
                    .gap_0p5()
                    .child(div().text_xs().text_color(pal.text_secondary).child(label))
                    .child(div().text_sm().child(value))
            };
            dialog
                .title(format!("{} — Properties", p.display_name))
                .w(px(560.))
                .child(
                    v_flex()
                        .gap_3()
                        .child(
                            div()
                                .p_3()
                                .rounded_md()
                                .bg(pal.surface_alt)
                                .border_1()
                                .border_color(pal.border)
                                .text_xs()
                                .child(p.cmdline.clone()),
                        )
                        .child(
                            div()
                                .grid()
                                .grid_cols(2)
                                .gap_3()
                                .child(row("Name", p.display_name.clone()))
                                .child(row("PID", p.pid.to_string()))
                                .child(row("User", p.user.clone()))
                                .child(row(
                                    "Started",
                                    crate::util::format_local_datetime(p.start_time),
                                ))
                                .child(row("Executable", p.exe.clone()))
                                .child(row(
                                    "Description",
                                    if p.description.is_empty() {
                                        "—".into()
                                    } else {
                                        p.description.clone()
                                    },
                                ))
                                .child(row("systemd unit", p.unit.clone()))
                                .child(row(
                                    "Memory (resident)",
                                    crate::util::format_memory(p.memory),
                                ))
                                .child(row(
                                    "Memory (private)",
                                    crate::util::format_memory(p.private_memory),
                                ))
                                .child(row(
                                    "Threads / handles",
                                    format!("{} / {}", p.threads, p.handles),
                                ))
                                .child(row(
                                    "CPU time",
                                    crate::util::format_cpu_time(p.cpu_time_secs),
                                ))
                                .child(row(
                                    "Priority",
                                    format!(
                                        "{} (nice {})",
                                        actions::PriorityClass::from_nice(p.nice).label(),
                                        p.nice
                                    ),
                                )),
                        ),
                )
                .footer(
                    h_flex().justify_end().w_full().child(
                        Button::new("props-close")
                            .primary()
                            .label("Close")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
                )
        });
    }

    pub fn open_affinity_dialog(&mut self, pid: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.snapshot.process(pid).cloned() else {
            return;
        };
        let initial = actions::get_affinity(pid)
            .map(|cpus| {
                cpus.iter()
                    .map(|c| c.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .unwrap_or_default();
        self.affinity_pid = Some(pid);
        self.affinity_name = p.display_name.clone();
        self.affinity_input
            .update(cx, |state, cx| state.set_value(initial, window, cx));
        let view = cx.entity().downgrade();
        let name = p.display_name.clone();
        let ncpu = p.ncpu;
        let input = self.affinity_input.clone();
        let pal = Palette::global(cx).clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let view_ok = view.clone();
            let ncpu = ncpu;
            let name = name.clone();
            dialog
                .title(format!("Processor affinity — {name}"))
                .w(px(440.))
                .child(
                    v_flex()
                        .gap_3()
                        .child(
                            div()
                                .text_sm()
                                .text_color(pal.text_secondary)
                                .child(format!(
                                    "Select the logical processors this process may run on (0–{}). Enter a list such as 0,1,2-5.",
                                    ncpu.saturating_sub(1)
                                )),
                        )
                        .child(Input::new(&input).small()),
                )
                .footer(
                    h_flex()
                        .justify_end()
                        .w_full()
                        .gap_2()
                        .child(
                            Button::new("affinity-ok")
                                .primary()
                                .label("OK")
                                .on_click(move |_, window, cx| {
                                    let name = name.clone();
                                    let _ = view_ok.update(cx, |this, cx| {
                                        this.apply_affinity(&name, window, cx);
                                    });
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("affinity-cancel")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        ),
                )
        });
    }

    pub fn apply_affinity(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pid) = self.affinity_pid else { return };
        let text = self.affinity_input.read(cx).value().to_string();
        match parse_cpu_list(&text, self.snapshot.cpu.logical) {
            Ok(cpus) if !cpus.is_empty() => match actions::set_affinity(pid, name, &cpus) {
                Ok(msg) => window.push_notification((NotificationType::Success, msg), cx),
                Err(e) => window.push_notification(
                    (
                        NotificationType::Error,
                        format!("Could not set affinity: {e}"),
                    ),
                    cx,
                ),
            },
            _ => window.push_notification(
                (
                    NotificationType::Error,
                    "Enter a valid processor list, e.g. 0,1,2-5.",
                ),
                cx,
            ),
        }
        cx.notify();
    }

    pub fn set_priority_for(
        &mut self,
        pid: u32,
        name: &str,
        class: actions::PriorityClass,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match actions::set_priority(pid, name, class) {
            Ok(msg) => window.push_notification((NotificationType::Success, msg), cx),
            Err(e) => window.push_notification(
                (
                    NotificationType::Error,
                    format!("Could not set priority: {e}"),
                ),
                cx,
            ),
        }
    }

    pub fn copy_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        window.push_notification((NotificationType::Info, "Copied to clipboard"), cx);
    }

    // ------------------------------------------------------------------
    // Keyboard actions
    // ------------------------------------------------------------------

    pub(crate) fn on_focus_search(
        &mut self,
        _: &FocusSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_search(window, cx);
    }

    pub(crate) fn on_refresh(
        &mut self,
        _: &RefreshNow,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sampler.request_services_refresh();
        self.sampler.request_startup_refresh();
        self.rebuild_lists();
        cx.notify();
    }

    pub(crate) fn on_end_task(&mut self, _: &EndTask, window: &mut Window, cx: &mut Context<Self>) {
        self.end_selected(window, cx);
    }

    pub(crate) fn on_next_page(
        &mut self,
        _: &NextPage,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cycle_page(true, cx);
    }

    pub(crate) fn on_prev_page(
        &mut self,
        _: &PrevPage,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cycle_page(false, cx);
    }

    pub(crate) fn on_toggle_nav(
        &mut self,
        _: &ToggleNav,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_nav(cx);
    }

    /// Move the selection in the current list page by `delta` rows.
    pub fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        match self.page {
            Page::Processes => {
                let n = self.pv.rows.len();
                if n == 0 {
                    return;
                }
                let cur = self
                    .pv
                    .rows
                    .iter()
                    .position(|r| match (r, &self.pv.selected) {
                        (ProcRow::App { key }, Some(ProcSel::App(k))) => key == k,
                        (ProcRow::Process { pid, .. }, Some(ProcSel::Pid(p))) => pid == p,
                        _ => false,
                    });
                let mut next = match cur {
                    Some(i) => (i as isize + delta).clamp(0, n as isize - 1) as usize,
                    None => {
                        if delta >= 0 {
                            0
                        } else {
                            n - 1
                        }
                    }
                };
                for _ in 0..n {
                    match &self.pv.rows[next] {
                        ProcRow::App { key } => {
                            self.pv.selected = Some(ProcSel::App(key.clone()));
                            break;
                        }
                        ProcRow::Process { pid, .. } => {
                            self.pv.selected = Some(ProcSel::Pid(*pid));
                            break;
                        }
                        _ => {
                            next = (next as isize + if delta >= 0 { 1 } else { -1 })
                                .clamp(0, n as isize - 1)
                                as usize;
                        }
                    }
                }
            }
            Page::Details => {
                let n = self.dv.pids.len();
                if n == 0 {
                    return;
                }
                let cur = self
                    .dv
                    .selected
                    .and_then(|pid| self.dv.pids.iter().position(|p| *p == pid));
                let next = match cur {
                    Some(i) => (i as isize + delta).clamp(0, n as isize - 1) as usize,
                    None => {
                        if delta >= 0 {
                            0
                        } else {
                            n - 1
                        }
                    }
                };
                self.dv.selected = Some(self.dv.pids[next]);
            }
            Page::Services => {
                let n = self.sv.rows.len();
                if n == 0 {
                    return;
                }
                let cur = self
                    .sv
                    .selected
                    .as_ref()
                    .and_then(|u| self.sv.rows.iter().position(|r| &r.name == u));
                let next = match cur {
                    Some(i) => (i as isize + delta).clamp(0, n as isize - 1) as usize,
                    None => 0,
                };
                self.sv.selected = Some(self.sv.rows[next].name.clone());
            }
            _ => return,
        }
        cx.notify();
    }
}

/// Placeholder key for a pseudo-entry; kept so filters can exclude internal rows.
pub const APP_HISTORY_SELF: &str = "__self__";

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Parse "0,1,2-5" into a list of logical CPU indices.
pub fn parse_cpu_list(text: &str, ncpu: usize) -> Result<Vec<usize>, ()> {
    let mut out = Vec::new();
    for part in text.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((a, b)) = part.split_once('-') {
            let a: usize = a.trim().parse().map_err(|_| ())?;
            let b: usize = b.trim().parse().map_err(|_| ())?;
            if a > b || b >= ncpu {
                return Err(());
            }
            for i in a..=b {
                out.push(i);
            }
        } else {
            let i: usize = part.parse().map_err(|_| ())?;
            if i >= ncpu {
                return Err(());
            }
            out.push(i);
        }
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

impl Render for TaskManagerApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.view(window, cx)
    }
}
