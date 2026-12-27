//! Screens of the whole-device backup: what to do, where, and the terms.
use super::{
    flow::*,
    kit::*,
    steps::{body, btn, footer, outcome},
    words::w,
    *,
};
use crate::backup;

/// Free space of a folder. Tests see a fixed amount, the real one keeps moving.
fn free(dir: &Path) -> Option<u64> {
    if cfg!(test) {
        return dir.ancestors().any(Path::is_dir).then_some(194 * G);
    }
    backup::free(dir)
}

impl App {
    pub(super) fn pick_backup(&mut self, ui: &mut Ui, lang: usize) {
        self.steps_footer(ui, lang);
        body(ui, "backup", |ui| {
            title(ui, w(lang, "@backup"), w(lang, "@backup_sub"));
            let mut restore = self.flow.restore;
            if option_row(ui, !restore, w(lang, "@bk_save"), w(lang, "@bk_save_sub"), "", true) {
                restore = false;
            }
            let words = (w(lang, "@bk_restore"), w(lang, "@bk_restore_sub"));
            if option_row(ui, restore, words.0, words.1, "", true) {
                restore = true;
            }
            if restore != self.flow.restore {
                self.flow.restore = restore;
                self.flow.folder.clear();
                self.flow.usual = None;
                self.flow.saved = None;
                self.flow.checks.clear();
                self.flow.end = None;
            }
            notice(ui, Tone::Good, "", w(lang, "@bk_proven"));
            self.backup_warning(ui, lang);
            let more = if restore { "@bk_restore_info" } else { "@bk_save_info" };
            notice(ui, Tone::Info, "", w(lang, more));
        });
    }

    pub(super) fn backup_place(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize) {
        let restore = self.flow.restore;
        if self.flow.folder.is_empty() && self.flow.usual.is_none() {
            let dir = if restore { backup::latest() } else { backup::usual() };
            self.flow.usual = Some(dir.is_some());
            self.flow.folder = dir.map(|d| d.display().to_string()).unwrap_or_default();
        }
        let usual = self.flow.usual == Some(true);
        if restore && self.flow.saved.is_none() && !self.flow.folder.is_empty() {
            self.flow.saved = Some(backup::inspect(Path::new(&self.flow.folder), lang));
        }
        let picked = !self.flow.folder.is_empty();
        let busy = self.flow.running == Some(Job::Inspect) && self.worker.is_some();
        let done = !busy && self.passed(Step::File);
        let good = matches!(self.flow.saved, Some(Ok(_)));

        let mut right = Vec::new();
        if busy {
            right.push((0, btn(w(lang, "@pause"), Look::Small, self.stoppable())));
        } else {
            let look = if picked { Look::Small } else { Look::Hot };
            right.push((1, btn(w(lang, if usual { "@pick_other" } else { "@pick_folder" }), look, true)));
            if restore && good && !done {
                right.push((2, btn(w(lang, "@saved_check"), Look::Hot, true)));
            }
        }
        right.push((9, btn(w(lang, self.next_key()), Look::Main, done)));
        let (codes, buttons): (Vec<_>, Vec<_>) = right.into_iter().unzip();
        match footer(ui, &[btn(w(lang, "@prev"), Look::Small, !busy)], &buttons) {
            Some(0) => return self.go(Step::Pick),
            Some(i) => match codes[i - 1] {
                0 => self.stop_worker(),
                1 => {
                    if let Some(dir) = backup::pick_folder() {
                        let dir = if restore { backup::find(dir) } else { dir };
                        self.flow.folder = dir.display().to_string();
                        self.flow.usual = Some(false);
                        self.flow.saved = None;
                        self.flow.end = None;
                    }
                }
                2 => self.start_backup(Job::Inspect),
                _ => return self.go(Step::Link),
            },
            None => {}
        }
        body(ui, "place", |ui| {
            let words = match (restore, usual) {
                (true, true) => ("@open_title", "@open_usual"),
                (true, _) => ("@open_title", "@open_sub"),
                (_, true) => ("@place_title", "@place_usual"),
                _ => ("@place_title", "@place_sub"),
            };
            if !picked {
                outcome(ui, Tone::Info, Icon::Save);
            } else if matches!(self.flow.saved, Some(Err(_))) {
                outcome(ui, Tone::Bad, Icon::Alert);
            }
            title(ui, w(lang, words.0), w(lang, words.1));
            let dir = self.flow.folder.clone();
            if picked {
                text(ui, dir.as_str(), 15., TEXT, true);
                ui.add_space(4.);
            }
            if !restore {
                boxed(ui, |ui| {
                    let whole = picked && !backup::compact(Path::new(&dir));
                    let need = if whole { "@place_need_all" } else { "@place_need_v" };
                    pair(ui, w(lang, "@place_need"), w(lang, need));
                    if let Some(free) = picked.then(|| free(Path::new(&dir))).flatten() {
                        pair(ui, w(lang, "@place_free"), &size(free));
                    }
                });
                if act(ui, w(lang, "@space_ask"), Look::Small, true) {
                    self.flow.dialog = Some(Dialog::Space);
                }
                if picked && !done {
                    notice(ui, Tone::Bad, "", w(lang, "@place_small"));
                } else {
                    notice(ui, Tone::Info, "", w(lang, "@place_new"));
                }
                return;
            }
            match &self.flow.saved {
                Some(Ok(info)) => {
                    boxed(ui, |ui| {
                        pair(ui, w(lang, "@saved_on"), &info.created);
                        pair(ui, w(lang, "@saved_size"), &size(info.bytes));
                        if info.disk < info.bytes {
                            pair(ui, w(lang, "@saved_disk"), &size(info.disk));
                        }
                    });
                }
                Some(Err(why)) => {
                    notice(ui, Tone::Bad, "", why);
                    return;
                }
                None => {
                    notice(ui, Tone::Info, "", w(lang, "@open_hint"));
                    return;
                }
            }
            if busy {
                ui.add_space(4.);
                text(ui, tr(&self.status), 15., SOFT, false);
                bar(ui, self.progress.clamp(0., 1.), 12.);
                ui.add_space(8.);
                notice(ui, Tone::Info, "", w(lang, "@saved_checking"));
                self.live_log(ui, tr);
            } else if done {
                notice(ui, Tone::Good, "", w(lang, "@saved_ok"));
            } else {
                match &self.flow.end {
                    Some(e) if e.job == Job::Inspect && e.end == End::Failed => {
                        notice(ui, Tone::Bad, "", &tr(&e.message));
                    }
                    _ => {
                        notice(ui, Tone::Info, "", w(lang, "@saved_before"));
                    }
                }
            }
        });
    }

    pub(super) fn backup_terms(&mut self, ui: &mut Ui, lang: usize) {
        if self.flow.restore {
            notice(ui, Tone::Bad, "", w(lang, "@bk_restore_info"));
        }
        self.backup_warning(ui, lang);
    }

    /// Reported by users: a restored lock may stay shut.
    fn backup_warning(&self, ui: &mut Ui, lang: usize) {
        if self.flow.restore {
            return notice(ui, Tone::Warn, "", w(lang, "@bk_report"));
        }
        let rest = format!("{}\n{}", w(lang, "@bk_report"), w(lang, "@bk_trust"));
        notice(ui, Tone::Bad, w(lang, "@bk_lock"), &rest);
    }

    pub(super) fn start_backup(&mut self, job: Job) {
        #[cfg(test)]
        if job == Job::Inspect || self.can_start() {
            STARTED.with_borrow_mut(|v| v.push(format!("{job:?}")));
            return;
        }
        let shown = |a: String| matches!(a.as_str(), "--preview" | "--ui-smoke");
        if self.worker.is_some()
            || self.flow.folder.is_empty()
            || std::env::args().any(shown)
            || (job != Job::Inspect && !self.can_start())
        {
            return;
        }
        if !self.updater.hold() {
            return;
        }
        self.prepare_run(job);
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        let (prompts, requests) = mpsc::channel();
        self.port_prompts = (job != Job::Inspect).then_some(requests);
        self.scan_paused = false;
        let (folder, lang) = (PathBuf::from(&self.flow.folder), self.language);
        let name = match job {
            Job::Save => "@bk_save",
            Job::Restore => "@bk_restore",
            _ => "@saved_check",
        };
        self.history.push(w(lang, name), &self.flow.folder);
        self.progress = 0.;
        self.status = "\u{cc98}\u{b9ac} \u{c911}\u{2026}".into();
        self.ack = false;
        let dl = download::Job::new(None);
        self.download = dl.clone();
        thread::spawn(move || {
            let ctl = &dl.prewrite;
            let trace = diagnostics::begin(usize::from(job != Job::Inspect), None, &tx);
            diagnostics::event(&format!("kind=backup job={job:?}"));
            let result = backup::run_job(job, &folder, lang, &tx, &prompts, ctl);
            let saved = diagnostics::finish(&result, ctl.cancelled());
            if trace.is_some() && !saved {
                note(&tx, 0., "진단 로그 일부를 저장하지 못했습니다.");
            }
            match result {
                Ok(text) => note(&tx, 1., text),
                Err(e) if ctl.cancelled() => note(&tx, 0., e.to_string()),
                Err(e) => note(&tx, -1., format!("\u{c911}\u{b2e8} \u{b7} {e}")),
            }
        });
        self.after_launch();
    }
    pub(super) fn backup_key(&self) -> String {
        backup::key(Path::new(&self.flow.folder))
    }
    pub(super) fn save_folder_ok(&self) -> bool {
        let dir = Path::new(&self.flow.folder);
        !self.flow.folder.is_empty()
            && (dir.is_dir() || self.flow.usual == Some(true))
            && free(dir).is_some_and(|n| n >= backup::least(dir))
    }
}
