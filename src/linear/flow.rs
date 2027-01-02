//! What the person is doing, which step is open and what may start next.
//! The device code is the same as before: every job still goes through
//! `App::start`, and nothing here talks to the tablet.
use super::{kit::*, words::w, *};
use std::{
    collections::HashSet,
    time::{Instant, UNIX_EPOCH},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Goal {
    Full,
    Update,
    Kernel,
    Stock,
    Boot,
    Force,
    Backup,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Step {
    Pick,
    File,
    Link,
    Check,
    Run,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum End {
    Done,
    Stopped,
    Failed,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Dialog {
    Log,
    Settings,
    Clear,
    /// Why a backup reads more than it stores.
    Space,
    /// Throw away a download that was stopped.
    Drop,
}
/// Work that a screen can start. Numbers below 7 are `App::start` tasks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Job {
    Task(usize),
    Save,
    Inspect,
    Restore,
}
#[derive(Clone, Debug)]
pub(crate) struct Finish {
    pub job: Job,
    pub end: End,
    pub message: String,
    pub wrote: bool,
    pub switched: bool,
}
/// One look at the USB state, in the order the header reports it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Tablet {
    Many,
    Approve,
    Driver,
    Edl(String),
    Fastboot,
    Ready,
    /// Android answers, but not as a usable TB371FC.
    Other,
    None,
}

pub(crate) struct Flow {
    pub goal: Option<Goal>,
    pub step: Step,
    /// Which kind of kernel is listed: 0 without root, 1 KernelSU-Next.
    pub family: usize,
    pub chosen: Option<Value>,
    pub base: Option<String>,
    pub ready: HashSet<String>,
    pub checks: HashSet<&'static str>,
    /// Picture guide: which part is lit, and since when the app is waiting.
    pub guide: Option<(usize, Instant)>,
    /// This port was confirmed by the person as the tablet just connected.
    pub port: Option<String>,
    pub running: Option<Job>,
    pub end: Option<Finish>,
    pub heard: Vec<String>,
    pub dialog: Option<Dialog>,
    pub copied: bool,
    pub auto: bool,
    pub restore: bool,
    pub folder: String,
    /// The folder is the usual one, not a choice. None until that was looked up.
    pub usual: Option<bool>,
    pub saved: Option<std::result::Result<crate::backup::Info, String>>,
    pub changed: bool,
    pub moved: (f32, Instant),
    pub disk: Option<(Instant, Option<Partial>)>,
    /// The package whose stopped download may be thrown away.
    pub dropping: Option<Value>,
    pub dir_text: String,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Partial {
    pub item: Value,
    pub ratio: f32,
}
impl Default for Flow {
    fn default() -> Self {
        Self {
            goal: None,
            step: Step::Pick,
            family: 0,
            chosen: None,
            base: None,
            ready: HashSet::new(),
            checks: HashSet::new(),
            guide: None,
            port: None,
            running: None,
            end: None,
            heard: Vec::new(),
            dialog: None,
            copied: false,
            auto: false,
            restore: false,
            folder: String::new(),
            usual: None,
            saved: None,
            changed: false,
            moved: (0., Instant::now()),
            disk: None,
            dropping: None,
            dir_text: String::new(),
        }
    }
}
impl Flow {
    /// For the next job. What was checked stays, and a folder chosen for saving.
    /// An opened backup is no place for a new one.
    fn fresh(&mut self) -> Self {
        let keep = std::mem::take(self);
        let chosen = !keep.restore && keep.usual == Some(false);
        Self {
            ready: keep.ready,
            folder: if chosen { keep.folder } else { String::new() },
            usual: chosen.then_some(false),
            ..Default::default()
        }
    }
    /// Nothing is chosen yet, so the window can restart without losing anything.
    pub fn at_start(&self) -> bool {
        self.step == Step::Pick && self.running.is_none()
    }
    pub fn busy_with_dialog(&self) -> bool {
        self.dialog.is_some()
    }
    pub fn hear(&mut self, status: &str) {
        if self.heard.last().is_some_and(|old| same_amount(old, status)) {
            self.heard.pop();
        }
        if self.heard.len() < 2000 {
            self.heard.push(status.to_owned());
        }
    }
    /// Steps shown for this goal. Relocking has no file.
    pub fn steps(&self, relock: bool) -> Vec<Step> {
        let mut steps = vec![Step::Pick, Step::File, Step::Link, Step::Check, Step::Run];
        if self.goal == Some(Goal::Boot) && relock {
            steps.remove(1);
        }
        steps
    }
}

pub(super) const LOCAL: &str = "\u{b85c}\u{ceec} ZIP";
pub(super) const SPLIT: &str = "\u{bd84}\u{d560} \u{d30c}\u{c77c}";
const APPROVE: &str = "\u{c2b9}\u{c778} \u{d544}\u{c694}";

pub(super) fn usable(source: &str) -> bool {
    [LOCAL, SPLIT, "GitHub"].contains(&source)
}
fn driver_ok(driver: Option<edl::Driver>) -> bool {
    driver == Some(edl::Driver::Ready)
}
pub(super) fn can_confirm(source: &str, busy: bool, driver: Option<edl::Driver>, ack: bool) -> bool {
    usable(source) && !busy && driver_ok(driver) && ack
}
/// Only a package with one possible base is chosen for the person.
pub(super) fn selected_base<'a>(bases: &'a [&'a str], previous: Option<&str>) -> Option<&'a str> {
    match bases {
        [only] => Some(*only),
        _ => bases.iter().copied().find(|base| Some(*base) == previous),
    }
}
pub(super) fn size(n: u64) -> String {
    if n >= G {
        format!("{:.2} GiB", n as f64 / G as f64)
    } else {
        format!("{:.1} MiB", n as f64 / 1048576.)
    }
}
pub(super) fn file(p: &Value) -> &str {
    p["file"].as_str().unwrap_or("")
}
pub(super) fn bases(p: &Value) -> Vec<&str> {
    let mut list: Vec<&str> = match kind(p) {
        "kernel_edl" if kernel_edl::recovery_rom(p).is_some() => Vec::new(),
        "kernel_edl" => kernel_edl::available(p).collect(),
        "stock_kernel" => stock_kernel::bases(p),
        _ => Vec::new(),
    };
    list.sort_unstable();
    list.dedup();
    list
}
fn goal_of(p: &Value) -> Goal {
    if stock_tab::transfer::matches(p) {
        return Goal::Stock;
    }
    match package_category(p) {
        0 => Goal::Full,
        2 => Goal::Kernel,
        4 => Goal::Force,
        _ => Goal::Update,
    }
}

pub(super) fn tablet(state: Option<&monitor::State>, driver: Option<edl::Driver>) -> Tablet {
    let Some([adb, fastboot, edl]) = state else {
        return Tablet::None;
    };
    let word = |v: &std::result::Result<String, String>| v.clone().unwrap_or_default();
    let (adb, fastboot, edl) = (word(adb), word(fastboot), word(edl));
    let com = edl.starts_with("COM");
    let many = |s: &str| s.contains(", ");
    let count = [!adb.is_empty(), !fastboot.is_empty(), com]
        .iter()
        .filter(|v| **v)
        .count();
    if many(&adb) || many(&fastboot) || many(&edl) || count > 1 {
        Tablet::Many
    } else if com {
        Tablet::Edl(edl)
    } else if adb == APPROVE {
        Tablet::Approve
    } else if adb == "TB371FC" {
        Tablet::Ready
    } else if !fastboot.is_empty() {
        Tablet::Fastboot
    } else if !adb.is_empty() {
        Tablet::Other
    } else if matches!(driver, Some(edl::Driver::Missing | edl::Driver::Problem)) {
        Tablet::Driver
    } else {
        Tablet::None
    }
}

/// Order of an installation, from the controlled stage names the worker reports.
pub(super) fn phase(seen: &[String]) -> usize {
    let mut at = 0;
    for stage in seen {
        let next = match stage.trim_start_matches("stage=") {
            "connect" | "device_eligibility" | "reboot_edl" | "wait_9008"
            | "edl_target_acquired" | "manual_9008_confirmation" => 1,
            "sahara" | "delta_base_check" | "backup_layout" => 2,
            "partition_write" | "backup_read" | "backup_write" => 3,
            "verify_written_delta" | "backup_verify" => 4,
            "slot_mark" | "reset" => 5,
            _ => 0,
        };
        at = at.max(next);
    }
    at
}

impl App {
    pub(super) fn relock(&self) -> bool {
        self.flow.goal == Some(Goal::Boot) && self.lock_choice == 4
    }
    pub(super) fn tablet(&self) -> Tablet {
        tablet(self.state.as_ref(), self.driver)
    }
    pub(super) fn driver_ready(&self) -> bool {
        driver_ok(self.driver)
    }
    pub(super) fn source(&self, p: &Value) -> &'static str {
        releases::source(p, Path::new(&self.dir), &self.remote, self.feed.is_some())
    }
    pub(super) fn chosen_source(&self) -> &'static str {
        self.flow
            .chosen
            .as_ref()
            .map_or("", |p| self.source(p))
    }
    /// Whether a package can be had at all: it is on GitHub or on this PC. A list
    /// that is only being read again hides nothing and brings nothing back.
    pub(super) fn offered(&self, p: &Value) -> bool {
        let listed = self.remote.as_ref().is_none_or(|m| m.contains_key(file(p)));
        listed
            || releases::source(p, Path::new(&self.dir), &self.remote, false)
                != "\u{bbf8}\u{ac8c}\u{c2dc}"
    }
    pub(super) fn list_message(&self) -> &'static str {
        use releases::ListError::*;
        if self.feed.is_some() {
            return "@list_wait";
        }
        match self.list_error {
            Some(Certificate) => "@list_cert",
            Some(Proxy) => "@list_proxy",
            Some(Network) => "@list_net",
            Some(Other) => "@list_error",
            None => "@list_none",
        }
    }
    /// Packages for a goal, the newest first.
    pub(super) fn options(&self, goal: Goal) -> Vec<Value> {
        let mut all: Vec<Value> = self
            .items
            .iter()
            .filter(|p| goal_of(p) == goal && self.offered(p))
            .cloned()
            .collect();
        if goal == Goal::Kernel {
            let order = |p: &Value| {
                std::cmp::Reverse((
                    presentation::version(p).unwrap_or(0),
                    kernel_edl::display_build(p).unwrap_or(0),
                ))
            };
            all.sort_by_key(order);
        } else {
            all.sort_by_key(|p| std::cmp::Reverse(presentation::rom(p)));
        }
        all
    }
    pub(super) fn begin(&mut self, goal: Goal) {
        self.clear_consent();
        self.sn = Default::default();
        self.link = None;
        self.lock_choice = 5;
        self.catalog_page = 0;
        self.flow = Flow {
            goal: Some(goal),
            ..self.flow.fresh()
        };
        if goal == Goal::Stock {
            self.flow.chosen = self.options(goal).into_iter().next();
        }
        if goal == Goal::Force {
            force_catalog::add_local(&mut self.items, Path::new(&self.dir));
        }
    }
    pub(super) fn home_screen(&mut self) {
        self.clear_consent();
        self.sn = Default::default();
        self.link = None;
        self.lock_choice = 5;
        self.flow = self.flow.fresh();
    }
    pub(super) fn choose(&mut self, p: Value) {
        if self.flow.chosen.as_ref() == Some(&p) {
            return;
        }
        self.clear_consent();
        self.flow.family = presentation::is_ksu(&p) as usize;
        self.flow.base = selected_base(&bases(&p), None).map(str::to_owned);
        self.flow.chosen = Some(p);
        self.flow.changed = false;
        self.flow.end = None;
    }
    pub(super) fn go(&mut self, step: Step) {
        if self.worker.is_some() {
            return;
        }
        self.flow.step = step;
        self.flow.guide = None;
        self.flow.auto = step == Step::File;
        self.flow.end = None;
        self.flow.checks.clear();
        self.confirm.clear();
        if step == Step::Check && self.tablet() == Tablet::Ready {
            self.flow.checks.insert("@ck_one");
        }
        if step == Step::Check && self.needs_base() && self.tablet() == Tablet::Ready {
            self.base_hint = Some(base_hint::Probe::start());
        }
    }
    pub(super) fn neighbour(&self, forward: bool) -> Option<Step> {
        let steps = self.flow.steps(self.relock());
        let at = steps.iter().position(|s| *s == self.flow.step)?;
        if forward {
            steps.get(at + 1).copied()
        } else {
            at.checked_sub(1).map(|i| steps[i])
        }
    }
    /// The step's own condition for moving on. `Check` leads to the start button.
    pub(super) fn passed(&self, step: Step) -> bool {
        let flow = &self.flow;
        match (step, flow.goal) {
            (_, None) => false,
            (Step::Pick, Some(Goal::Boot | Goal::Backup)) => true,
            (Step::Pick, _) => flow.chosen.is_some(),
            (Step::File, Some(Goal::Boot)) => {
                self.relock() || self.sn.status() == sn::Message::Ready
            }
            (Step::File, Some(Goal::Backup)) => {
                if flow.restore {
                    matches!(flow.saved, Some(Ok(_))) && flow.ready.contains(&self.backup_key())
                } else {
                    self.save_folder_ok()
                }
            }
            (Step::File, _) => flow
                .chosen
                .as_ref()
                .is_some_and(|p| flow.ready.contains(file(p)) && usable(self.chosen_source())),
            (Step::Link, Some(goal)) => self.linked(goal),
            (Step::Check, Some(_)) => self.remaining() == 0,
            (Step::Run, _) => flow.end.is_some(),
        }
    }
    fn linked(&self, goal: Goal) -> bool {
        let tablet = self.tablet();
        if goal == Goal::Boot {
            return matches!(tablet, Tablet::Ready | Tablet::Fastboot);
        }
        if !self.driver_ready() {
            return false;
        }
        let android_only = self
            .flow
            .chosen
            .as_ref()
            .is_some_and(|p| kind(p) == "stock_kernel");
        match tablet {
            Tablet::Ready => true,
            Tablet::Edl(port) => !android_only && self.flow.port.as_ref() == Some(&port),
            _ => false,
        }
    }
    /// Things to tick for this job, in the order they are shown.
    pub(super) fn check_keys(&self) -> Vec<&'static str> {
        let Some(goal) = self.flow.goal else {
            return Vec::new();
        };
        let mut keys = vec!["@ck_one"];
        match goal {
            Goal::Backup if self.flow.restore => {
                return vec!["@ck_one", "@ck_slot", "@ck_same", "@ck_wipe"]
            }
            Goal::Backup => return vec!["@ck_one", "@ck_slot", "@ck_private"],
            Goal::Update | Goal::Kernel | Goal::Force => keys.push("@ck_slot"),
            _ => {}
        }
        if goal == Goal::Update {
            keys.push("@ck_version");
        }
        if self.recovery_rom().is_some() {
            keys.push("@ck_rom");
        }
        if goal != Goal::Force {
            keys.push("@ck_backup");
        }
        if self.base_mismatch() {
            keys.push("@ck_mismatch");
        }
        if goal == Goal::Force {
            keys.push("@ck_risk");
        }
        if matches!(goal, Goal::Full | Goal::Stock | Goal::Boot) {
            keys.push("@ck_wipe");
        }
        if matches!(goal, Goal::Full | Goal::Stock) {
            keys.push("@ck_brick");
        }
        keys
    }
    pub(super) fn recovery_rom(&self) -> Option<&str> {
        self.flow
            .chosen
            .as_ref()
            .filter(|_| self.flow.goal == Some(Goal::Kernel))
            .and_then(kernel_edl::recovery_rom)
    }
    pub(super) fn check_label(&self, key: &'static str, lang: usize) -> String {
        if self.relock() && key == "@ck_one" {
            return w(lang, "@ck_relock_one").to_owned();
        }
        if key == "@ck_rom" {
            if let Some(rom) = self.recovery_rom() {
                return words::f(lang, key, &[rom]);
            }
        }
        w(lang, key).to_owned()
    }
    pub(super) fn base_mismatch(&self) -> bool {
        match (&self.flow.base, self.base_hint.as_ref().and_then(|h| h.value())) {
            (Some(base), Some(hint)) => !hint.split(" / ").any(|h| h.eq_ignore_ascii_case(base)),
            _ => false,
        }
    }
    pub(super) fn needs_base(&self) -> bool {
        self.flow
            .chosen
            .as_ref()
            .is_some_and(|p| self.flow.goal == Some(Goal::Kernel) && !bases(p).is_empty())
    }
    /// How many confirmations are still missing. Zero opens the start button.
    pub(super) fn remaining(&self) -> usize {
        let mut left = self
            .check_keys()
            .iter()
            .filter(|key| !self.flow.checks.contains(*key))
            .count();
        if self.needs_base() && self.flow.base.is_none() {
            left += 1;
        }
        if self.flow.goal == Some(Goal::Boot) {
            let word = if self.relock() { "LOCK" } else { "UNLOCK" };
            if self.confirm.trim() != word {
                left += 1;
            }
        }
        left
    }
    /// Everything the start button depends on, checked again when it is pressed.
    pub(super) fn can_start(&self) -> bool {
        let Some(goal) = self.flow.goal else {
            return false;
        };
        let before = [Step::Pick, Step::File, Step::Link];
        if self.worker.is_some()
            || self.port_prompt.is_some()
            || self.remaining() > 0
            || !before.iter().all(|s| self.passed(*s))
        {
            return false;
        }
        match goal {
            Goal::Boot => self.tablet() == Tablet::Fastboot,
            Goal::Backup => true,
            _ => can_confirm(self.chosen_source(), false, self.driver, true),
        }
    }
    /// Hand one job to the worker with exactly the selection on the screen.
    pub(super) fn launch(&mut self, n: usize) {
        if self.worker.is_some() || (matches!(n, 1 | 4 | 5) && !self.can_start()) {
            return;
        }
        if n == 6 {
            // The driver can be installed from any page, which stays as it is.
            self.flow.running = Some(Job::Task(n));
            self.start(n);
            return self.after_launch();
        }
        let boot = self.flow.goal == Some(Goal::Boot);
        if n <= 1 {
            let Some(at) = self
                .flow
                .chosen
                .as_ref()
                .and_then(|p| self.items.iter().position(|item| item == p))
            else {
                self.flow.changed = true;
                return;
            };
            self.pick = at;
            self.kernel_base = self.flow.base.clone();
        }
        self.force_list = self.flow.goal == Some(Goal::Force);
        self.tab = if boot { 1 } else { 3 };
        self.ack = matches!(n, 1 | 4 | 5);
        self.prepare_run(Job::Task(n));
        self.start(n);
        self.after_launch();
    }
    pub(super) fn prepare_run(&mut self, job: Job) {
        diagnostics::forget();
        self.flow.heard.clear();
        self.flow.end = None;
        self.flow.running = Some(job);
        self.flow.moved = (0., Instant::now());
    }
    pub(super) fn after_launch(&mut self) {
        if self.worker.is_none() {
            self.flow.running = None;
        } else if self.flow.step == Step::Check && self.flow.running != Some(Job::Task(6)) {
            self.flow.step = Step::Run;
        }
    }
    pub(super) fn refresh_list(&mut self) {
        self.clear_consent();
        force_catalog::add_local(&mut self.items, Path::new(&self.dir));
        self.history
            .push("GitHub", "\u{c870}\u{d68c} \u{c911}");
        releases::clear_supplements();
        self.feed = Some(releases::refresh());
        self.refresh_due = Instant::now() + releases::PERIOD;
    }
    pub(super) fn rescan(&mut self) {
        self.manual_scan = true;
        self.scan_due = Instant::now();
    }
    pub(super) fn set_folder(&mut self, dir: String) {
        if !dir.trim().is_empty() && dir != self.dir && self.worker.is_none() {
            self.dir = dir;
            self.flow.ready.clear();
            self.flow.disk = None;
            self.clear_consent();
            force_catalog::add_local(&mut self.items, Path::new(&self.dir));
        }
    }

    /// Keep the screen in step with the worker, the list and the tablet.
    pub(super) fn flow_tick(&mut self, ctx: &egui::Context, _lang: usize) {
        if (self.progress - self.flow.moved.0).abs() > 0.0005 {
            self.flow.moved = (self.progress, Instant::now());
        }
        if self.worker.is_none() {
            if let Some(job) = self.flow.running.take() {
                self.finish_job(job);
            }
            let gone = self
                .flow
                .chosen
                .as_ref()
                .is_some_and(|p| !self.items.contains(p));
            if gone {
                self.clear_consent();
                self.flow.chosen = None;
                self.flow.base = None;
                self.flow.ready.clear();
                if self.flow.end.is_none() {
                    self.flow.changed = self.flow.goal != Some(Goal::Stock);
                    self.flow.step = Step::Pick;
                }
            }
            if self.flow.goal == Some(Goal::Stock) && self.flow.chosen.is_none() {
                self.flow.chosen = self.options(Goal::Stock).into_iter().next();
            }
        }
        let tablet = self.tablet();
        if let Some(port) = &self.flow.port {
            // While a job runs the scan may be late, so keep the confirmed port.
            if self.worker.is_none() && tablet != Tablet::Edl(port.clone()) {
                self.flow.port = None;
                self.flow.checks.remove("@ck_one");
                self.flow.checks.remove("@ck_rom");
            }
        }
        if self.flow.guide.is_some() || self.flow.step >= Step::Link {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if self.flow.step == Step::File
            && self.flow.auto
            && self.worker.is_none()
            && self.feed.is_none()
        {
            self.flow.auto = false;
            let need = self
                .flow
                .chosen
                .as_ref()
                .is_some_and(|p| !self.flow.ready.contains(file(p)));
            let package = !matches!(self.flow.goal, Some(Goal::Boot | Goal::Backup) | None);
            if need && package && usable(self.chosen_source()) {
                self.launch(0);
            }
        }
    }
    fn finish_job(&mut self, job: Job) {
        let end = if self.progress >= 1. {
            End::Done
        } else if self.progress < 0. {
            End::Failed
        } else {
            End::Stopped
        };
        let seen = diagnostics::seen();
        let has = |name: &str| seen.iter().any(|s| s == name);
        let finish = Finish {
            job,
            end,
            message: self.status.clone(),
            wrote: has("stage=partition_write") || has("stage=backup_write"),
            switched: has("stage=reboot_edl") || has("stage=sahara"),
        };
        match job {
            Job::Task(6) => {
                self.rescan();
                if end == End::Failed {
                    // No page belongs to this job, so the log says why.
                    self.flow.dialog = Some(Dialog::Log);
                    self.flow.copied = false;
                }
                return;
            }
            Job::Task(0) if end == End::Done => {
                if let Some(p) = &self.flow.chosen {
                    self.flow.ready.insert(file(p).to_owned());
                }
            }
            Job::Inspect if end == End::Done => {
                let key = self.backup_key();
                self.flow.ready.insert(key);
            }
            _ => {}
        }
        self.flow.disk = None;
        self.flow.end = Some(finish);
    }
    /// A download that was stopped before. The folder is read at most every 3 s.
    pub(super) fn unfinished(&mut self) -> Option<Partial> {
        let fresh = self
            .flow
            .disk
            .as_ref()
            .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(3));
        if !fresh {
            let mut items = self.items.clone();
            items.retain(|p| self.offered(p));
            let found = partial(&items, Path::new(&self.dir));
            self.flow.disk = Some((Instant::now(), found));
        }
        self.flow.disk.as_ref().and_then(|(_, p)| p.clone())
    }
    pub(super) fn resume(&mut self, item: Value) {
        self.begin(goal_of(&item));
        self.choose(item);
        self.go(Step::File);
    }
}

fn partial(items: &[Value], dir: &Path) -> Option<Partial> {
    let mut best: Option<(std::time::SystemTime, Partial)> = None;
    for p in items {
        let name = file(p);
        let total = p["size"].as_u64().unwrap_or(0);
        let count = p["parts"].as_array().map_or(0, Vec::len);
        if name.is_empty() || total == 0 || dir.join(name).exists() {
            continue;
        }
        let (mut sum, mut time, mut whole) = (0u64, UNIX_EPOCH, 0);
        for i in 1..=count {
            let part = dir.join(format!("{name}.{i:03}"));
            let open = dir.join(format!("{name}.{i:03}.partial"));
            whole += usize::from(part.is_file());
            for path in [part, open] {
                if let Ok(meta) = fs::metadata(path) {
                    sum += meta.len();
                    time = time.max(meta.modified().unwrap_or(UNIX_EPOCH));
                }
            }
        }
        if sum == 0 || whole == count {
            continue;
        }
        let ratio = (sum as f64 / total as f64).min(0.99) as f32;
        if best.as_ref().is_none_or(|(t, _)| time > *t) {
            let item = p.clone();
            best = Some((time, Partial { item, ratio }));
        }
    }
    best.map(|(_, p)| p)
}

/// What a stopped download left behind: its parts, finished or not.
pub(super) fn leftovers(item: &Value, dir: &Path) -> Vec<(PathBuf, u64)> {
    if partial(std::slice::from_ref(item), dir).is_none() {
        return Vec::new();
    }
    let count = item["parts"].as_array().map_or(0, Vec::len);
    (1..=count)
        .flat_map(|i| ["", ".partial"].map(|end| dir.join(format!("{}.{i:03}{end}", file(item)))))
        .filter_map(|path| {
            let meta = fs::symlink_metadata(&path).ok().filter(|m| m.is_file())?;
            Some((path, meta.len()))
        })
        .collect()
}

/// Puts the files that `why` is about out of the way. They get another name
/// instead of being deleted.
pub(super) fn set_aside(item: &Value, dir: &Path, why: &str) {
    let count = item["parts"].as_array().map_or(0, Vec::len);
    let parts = (1..=count).map(|i| format!("{}.{i:03}", file(item)));
    let named = parts.filter(|part| why.contains(part.as_str()));
    for name in named.chain([file(item).to_owned()]) {
        let old = dir.join(&name);
        if old.is_file() {
            let _ = fs::rename(&old, dir.join(format!("{name}.damaged")));
        }
    }
}

impl App {
    pub(super) fn first_screen(&mut self, ui: &mut Ui, lang: usize) {
        fill_page(ui, "home", |ui| {
                text(ui, w(lang, "@home_title"), 28., TEXT, true);
                ui.add_space(2.);
                let versions = self.version_line(lang);
                let cards = [
                    (
                        Goal::Full,
                        Card {
                            icon: Icon::Cube,
                            tag: w(lang, "@tag_wipe"),
                            tag_color: ERROR,
                            head: w(lang, "@full"),
                            body: w(lang, "@full_sub"),
                            foot: &versions,
                        },
                    ),
                    (
                        Goal::Update,
                        Card {
                            icon: Icon::Up,
                            tag: w(lang, "@tag_version"),
                            tag_color: HOT,
                            head: w(lang, "@update"),
                            body: w(lang, "@update_sub"),
                            foot: w(lang, "@update_foot"),
                        },
                    ),
                    (
                        Goal::Kernel,
                        Card {
                            icon: Icon::Chip,
                            tag: w(lang, "@tag_slot"),
                            tag_color: SOFT,
                            head: w(lang, "@kernel"),
                            body: w(lang, "@kernel_sub"),
                            foot: "NonRoot \u{b7} KernelSU-Next",
                        },
                    ),
                    (
                        Goal::Stock,
                        Card {
                            icon: Icon::Undo,
                            tag: w(lang, "@tag_wipe"),
                            tag_color: ERROR,
                            head: w(lang, "@stock"),
                            body: w(lang, "@stock_sub"),
                            foot: w(lang, "@stock_foot"),
                        },
                    ),
                ];
                let mut go = None;
                let gap = 10.;
                let full = ui.available_width();
                let columns = if full >= 2. * 340. + gap { 2 } else { 1 };
                let width = (full - gap * (columns - 1) as f32) / columns as f32;
                ui.spacing_mut().item_spacing = vec2(gap, gap);
                for row in cards.chunks(columns) {
                    let height = row
                        .iter()
                        .map(|(_, card)| card.height(ui, width))
                        .fold(0., f32::max);
                    ui.horizontal(|ui| {
                        for (goal, card) in row {
                            if card.show(ui, width, height) {
                                go = Some(*goal);
                            }
                        }
                    });
                }
                ui.spacing_mut().item_spacing.y = 10.;
                let mut small = vec![
                    (Goal::Boot, Icon::Lock, ACCENT, "@boot", "@boot_sub"),
                    (Goal::Force, Icon::Alert, HOT, "@force", "@force_sub"),
                ];
                if crate::backup::READY {
                    small.insert(0, (Goal::Backup, Icon::Save, ACCENT, "@backup", "@backup_sub"));
                }
                for row in small.chunks(columns) {
                    let n = row.len() as f32;
                    let width = (full - gap * (n - 1.)) / n;
                    let height = row
                        .iter()
                        .map(|e| entry_height(ui, width, w(lang, e.3), w(lang, e.4)))
                        .fold(0., f32::max);
                    ui.horizontal(|ui| {
                        for &(goal, icon, color, head, sub) in row {
                            let size = vec2(width, height);
                            if entry(ui, size, icon, color, w(lang, head), w(lang, sub)) {
                                go = Some(goal);
                            }
                        }
                    });
                }
                if let Some(partial) = self.unfinished() {
                    match self.resume_strip(ui, lang, &partial) {
                        Some(true) => {
                            self.resume(partial.item);
                            return;
                        }
                        Some(false) => {
                            self.flow.dropping = Some(partial.item);
                            self.flow.dialog = Some(Dialog::Drop);
                        }
                        None => {}
                    }
                }
                if let Some(goal) = go {
                    self.begin(goal);
                }
            });
    }
    /// True to go on with the download, false to throw it away.
    fn resume_strip(&self, ui: &mut Ui, lang: usize, partial: &Partial) -> Option<bool> {
        boxed(ui, |ui| {
            let name = presentation::title(&partial.item, lang);
            let mut clicked = None;
            // A fixed height, or the row takes everything that is left.
            let size = vec2(ui.available_width(), 46.);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                let free = self.worker.is_none();
                if act(ui, w(lang, "@resume"), Look::Small, free) {
                    clicked = Some(true);
                }
                if act(ui, w(lang, "@drop"), Look::Small, free) {
                    clicked = Some(false);
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    let line = words::f(lang, "@resume_file", &[&name]);
                    text(ui, line, 14., TEXT, false);
                    ui.horizontal(|ui| {
                        let percent = format!("{:.0}%", partial.ratio * 100.);
                        ui.spacing_mut().item_spacing.x = 12.;
                        let room = (ui.available_width() - 56.).max(40.);
                        ui.scope(|ui| {
                            ui.set_max_width(room);
                            bar(ui, partial.ratio, 8.);
                        });
                        text(ui, percent, 13., SOFT, false);
                    });
                });
            });
            clicked
        })
    }
    /// "R12 \u{b7} R11.3 ..." from the packages in the list.
    fn version_line(&self, lang: usize) -> String {
        let mut names: Vec<String> = Vec::new();
        for p in self.options(Goal::Full) {
            let title = presentation::title(&p, lang);
            let name = title
                .split(|c: char| c.is_whitespace() || c == '\u{b7}')
                .find(|s| {
                    s.strip_prefix('R')
                        .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
                })
                .map(str::to_owned)
                .unwrap_or(title);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names.truncate(4);
        if names.is_empty() {
            let key = if self.feed.is_some() {
                "@list_wait"
            } else if self.list_error.is_some() {
                "@list_failed_short"
            } else {
                "@list_empty_short"
            };
            w(lang, key).to_owned()
        } else {
            names.join(" \u{b7} ")
        }
    }

    /// A line for the log, with a hint when the cable or port holds it back.
    pub(crate) fn usb_words(&self, link: usb_speed::Link) -> String {
        let more = if link.slower { w(self.language, "@u_slow") } else { "" };
        let dot = if more.is_empty() { "" } else { " \u{b7} " };
        format!("{}{dot}{more}", link.label())
    }
    pub(super) fn state_words(&self, lang: usize) -> (Icon, Color32, String, String) {
        let tablet = self.tablet();
        let writing = matches!(
            self.flow.running,
            Some(Job::Task(1 | 3 | 4 | 5) | Job::Save | Job::Restore)
        );
        let say = |icon, color, head, sub| {
            (icon, color, w(lang, head).to_owned(), w(lang, sub).to_owned())
        };
        let edl_goal = !matches!(self.flow.goal, None | Some(Goal::Boot));
        match tablet {
            Tablet::Many => say(Icon::Alert, HOT, "@st_many", "@st_many_sub"),
            Tablet::Approve => say(Icon::Alert, HOT, "@st_ok", "@st_ok_sub"),
            Tablet::Driver if edl_goal => say(Icon::Alert, HOT, "@st_driver", "@st_driver_sub"),
            Tablet::Edl(port) => (
                Icon::Usb,
                OK,
                w(lang, "@st_edl").to_owned(),
                words::f(lang, "@st_edl_sub", &[&port]),
            ),
            Tablet::Fastboot => say(Icon::Usb, OK, "@st_fast", "@st_fast_sub"),
            Tablet::Ready => say(Icon::Tablet, OK, "@st_ready", "@st_ready_sub"),
            Tablet::Other => say(Icon::Alert, HOT, "@st_other", "@st_other_sub"),
            _ if self.flow.guide.is_some() => say(Icon::Usb, HOT, "@st_wait", "@st_wait_sub"),
            _ if writing => say(Icon::Usb, SOFT, "@st_work", "@st_work_sub"),
            _ => say(Icon::Usb, SOFT, "@st_none", "@st_none_sub"),
        }
    }
    pub(super) fn state_line(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize) {
        let (icon, color, head, mut sub) = self.state_words(lang);
        let one = matches!(self.tablet(), Tablet::Ready | Tablet::Fastboot | Tablet::Edl(_));
        if let Some(link) = self.usb.filter(|_| one) {
            sub = format!("{sub} \u{b7} {}", link.label());
        }
        let idle = self.worker.is_none();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_height(44.);
            ui.spacing_mut().item_spacing.x = 10.;
            if act_with(ui, Some(Icon::Gear), w(lang, "@settings"), Look::Small, idle) {
                self.open_settings();
            }
            if act_with(ui, Some(Icon::Log), w(lang, "@log"), Look::Small, true) {
                self.flow.dialog = Some(Dialog::Log);
                self.flow.copied = false;
            }
            self.driver_button(ui, tr, idle);
            if let Some((label, ready)) = self.updater.header(tr) {
                let usable = ready && self.can_update(ui.ctx());
                if act_with(ui, Some(Icon::Up), &label, Look::Small, usable) {
                    self.updater.open();
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 14.;
                symbol(ui, icon, 26., color);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.;
                    text(ui, head, 15., TEXT, true);
                    text(ui, sub, 13., SOFT, false);
                });
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(adb: &str, fastboot: &str, edl: &str) -> monitor::State {
        [Ok(adb.into()), Ok(fastboot.into()), Ok(edl.into())]
    }
    #[test]
    fn one_tablet_state_at_a_time() {
        let ready = Some(edl::Driver::Ready);
        let see = |a, f, e, d| tablet(Some(&state(a, f, e)), d);
        assert_eq!(see("TB371FC", "", "", ready), Tablet::Ready);
        assert_eq!(see("TB371FC", "", "COM5", ready), Tablet::Many);
        assert_eq!(see("USB, x", "", "", ready), Tablet::Many);
        assert_eq!(see("", "", "COM5", ready), Tablet::Edl("COM5".into()));
        assert_eq!(see(APPROVE, "", "", ready), Tablet::Approve);
        assert_eq!(see("", "x", "", ready), Tablet::Fastboot);
        assert_eq!(see("Offline", "", "", ready), Tablet::Other);
        let missing = Some(edl::Driver::Missing);
        assert_eq!(see("", "", "", missing), Tablet::Driver);
        assert_eq!(see("TB371FC", "", "", missing), Tablet::Ready);
        assert_eq!(see("", "", "", ready), Tablet::None);
        assert_eq!(tablet(None, ready), Tablet::None);
    }
    #[test]
    fn select_only_unique_or_explicit_base() {
        assert_eq!(selected_base(&[], None), None);
        assert_eq!(selected_base(&["future"], None), Some("future"));
        assert_eq!(selected_base(&["a", "b"], None), None);
        assert_eq!(selected_base(&["a", "b"], Some("stale")), None);
        assert_eq!(selected_base(&["a", "b"], Some("b")), Some("b"));
    }
    #[test]
    fn no_start_while_busy_or_unconfirmed() {
        let other = [
            "\u{c870}\u{d68c} \u{c911}",
            "\u{c870}\u{d68c} \u{c2e4}\u{d328}",
            "\u{bbf8}\u{ac8c}\u{c2dc}",
            "",
        ];
        for source in [LOCAL, SPLIT, "GitHub"].into_iter().chain(other) {
            for (busy, ack) in [(false, false), (false, true), (true, false), (true, true)] {
                for driver in [
                    Some(edl::Driver::Ready),
                    Some(edl::Driver::Missing),
                    Some(edl::Driver::Problem),
                    Some(edl::Driver::Unknown),
                    None,
                ] {
                    let expect = !other.contains(&source)
                        && !busy
                        && ack
                        && driver == Some(edl::Driver::Ready);
                    assert_eq!(can_confirm(source, busy, driver, ack), expect);
                }
            }
        }
    }
    #[test]
    fn every_package_has_one_goal() {
        let items = catalog();
        assert!(!items.is_empty());
        for goal in [Goal::Full, Goal::Update, Goal::Kernel] {
            assert!(items.iter().any(|p| goal_of(p) == goal), "{goal:?}");
        }
    }
    #[test]
    fn phases_only_move_forward() {
        let seen = |s: &[&str]| s.iter().map(|x| format!("stage={x}")).collect::<Vec<_>>();
        assert_eq!(phase(&seen(&["verify_zip", "verify_kernel", "adb_enumerate"])), 0);
        assert_eq!(phase(&seen(&["connect", "wait_9008"])), 1);
        assert_eq!(phase(&seen(&["connect", "sahara", "recheck_9008"])), 2);
        assert_eq!(phase(&seen(&["sahara", "partition_write", "verify_kernel"])), 3);
        assert_eq!(phase(&seen(&["partition_write", "verify_written_delta"])), 4);
        assert_eq!(phase(&seen(&["partition_write", "slot_mark", "reset"])), 5);
    }
    #[test]
    fn finds_a_stopped_download() {
        let dir = tempfile::tempdir().unwrap();
        let item = catalog()
            .into_iter()
            .find(|p| p["parts"].as_array().is_some_and(|a| a.len() > 1))
            .unwrap();
        let items = vec![item.clone()];
        assert_eq!(partial(&items, dir.path()), None);
        let half = File::create(dir.path().join(format!("{}.001.partial", file(&item)))).unwrap();
        half.set_len(item["size"].as_u64().unwrap() / 4).unwrap();
        let found = partial(&items, dir.path()).unwrap();
        assert_eq!(found.item, item);
        assert!((found.ratio - 0.25).abs() < 0.01);
        // Only this download can be thrown away, nothing that is complete.
        for name in ["other.zip.001.partial".to_owned(), format!("{}.txt", file(&item))] {
            fs::write(dir.path().join(name), "keep").unwrap();
        }
        let names = |dir: &Path| -> Vec<_> { leftovers(&item, dir).into_iter().map(|(p, _)| p).collect() };
        assert_eq!(names(dir.path()), [dir.path().join(format!("{}.001.partial", file(&item)))]);
        fs::write(dir.path().join(file(&item)), "x").unwrap();
        assert_eq!(partial(&items, dir.path()), None);
        assert!(names(dir.path()).is_empty());
    }
    #[test]
    fn damaged_files_make_room_for_new_ones() {
        let dir = tempfile::tempdir().unwrap();
        let item = serde_json::json!({"file": "a.zip", "parts": ["", "", ""]});
        for name in ["a.zip.001", "a.zip.002", "a.zip.003"] {
            fs::write(dir.path().join(name), "x").unwrap();
        }
        set_aside(&item, dir.path(), "\u{c911}\u{b2e8} \u{b7} a.zip.002");
        let has = |name: &str| dir.path().join(name).is_file();
        assert!(has("a.zip.001") && has("a.zip.003") && has("a.zip.002.damaged"));
        assert!(!has("a.zip.002"));
        fs::write(dir.path().join("a.zip"), "x").unwrap();
        set_aside(&item, dir.path(), "ZIP");
        assert!(!has("a.zip") && has("a.zip.damaged") && has("a.zip.001"));
    }
    #[test]
    fn updates_are_listed_newest_first() {
        let fonts = load_fonts().unwrap();
        let mut a = render_tests::app(&fonts, 0);
        a.items = ["R9.3", "R12", "R5_to_R7", "R12.2", "R10"]
            .map(|v| serde_json::json!({"kind": "edl_delta", "file": format!("TB371FC_OneUI9.0_{v}_EDL_Delta.zip")}))
            .into();
        a.remote = None;
        let seen: Vec<_> = a.options(Goal::Update).iter().map(presentation::rom).collect();
        assert_eq!(seen, [vec![12, 2], vec![12], vec![10], vec![9, 3], vec![7]]);
    }
}
