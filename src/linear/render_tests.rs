//! Draws the real screens without a window and checks that every word can be
//! read in a light and in a dark Windows theme.
use super::{flow::*, *};
use egui::{epaint, Pos2, Rect, Shape};
use std::{collections::HashMap, sync::Arc, time::Instant};

struct Picture {
    w: usize,
    h: usize,
    data: Vec<[f32; 4]>,
}
#[derive(Default)]
struct Atlas(HashMap<egui::TextureId, (usize, usize, Vec<[f32; 4]>)>);

fn float(c: Color32) -> [f32; 4] {
    let c = c.to_array();
    [0, 1, 2, 3].map(|i| c[i] as f32 / 255.)
}
impl Atlas {
    fn take(&mut self, delta: &egui::TexturesDelta) {
        for (id, image) in &delta.set {
            let [w, h] = image.image.size();
            let pixels: Vec<[f32; 4]> = match &image.image {
                egui::ImageData::Color(c) => c.pixels.iter().map(|c| float(*c)).collect(),
                egui::ImageData::Font(f) => f.srgba_pixels(None).map(float).collect(),
            };
            match image.pos {
                None => {
                    self.0.insert(*id, (w, h, pixels));
                }
                Some([x, y]) => {
                    let (tw, _, all) = self.0.get_mut(id).unwrap();
                    for row in 0..h {
                        let at = (y + row) * *tw + x;
                        all[at..at + w].copy_from_slice(&pixels[row * w..(row + 1) * w]);
                    }
                }
            }
        }
    }
    fn sample(&self, id: egui::TextureId, u: f32, v: f32) -> [f32; 4] {
        let (w, h, all) = &self.0[&id];
        let (x, y) = (u * *w as f32 - 0.5, v * *h as f32 - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let get = |dx: i32, dy: i32| {
            let px = (x.floor() as i32 + dx).clamp(0, *w as i32 - 1) as usize;
            let py = (y.floor() as i32 + dy).clamp(0, *h as i32 - 1) as usize;
            all[py * w + px]
        };
        let (a, b, c, d) = (get(0, 0), get(1, 0), get(0, 1), get(1, 1));
        std::array::from_fn(|i| {
            (a[i] * (1. - fx) + b[i] * fx) * (1. - fy) + (c[i] * (1. - fx) + d[i] * fx) * fy
        })
    }
}
impl Picture {
    fn new(w: usize, h: usize) -> Self {
        let data = vec![[0., 0., 0., 1.]; w * h];
        Self { w, h, data }
    }
    fn at(&self, p: Pos2) -> [f32; 4] {
        let x = (p.x.max(0.) as usize).min(self.w - 1);
        let y = (p.y.max(0.) as usize).min(self.h - 1);
        self.data[y * self.w + x]
    }
    fn mesh(&mut self, mesh: &epaint::Mesh, clip: Rect, ppp: f32, atlas: &Atlas) {
        let left = (clip.min.x * ppp).round().clamp(0., self.w as f32) as i32;
        let right = (clip.max.x * ppp).round().clamp(0., self.w as f32) as i32;
        let top = (clip.min.y * ppp).round().clamp(0., self.h as f32) as i32;
        let bottom = (clip.max.y * ppp).round().clamp(0., self.h as f32) as i32;
        for t in mesh.indices.chunks_exact(3) {
            let mut v = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize]);
            let p = |v: &epaint::Vertex| (v.pos.x * ppp, v.pos.y * ppp);
            let edge = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
                (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
            };
            let mut area = edge(p(&v[0]), p(&v[1]), p(&v[2]));
            if area == 0. {
                continue;
            }
            if area < 0. {
                v.swap(1, 2);
                area = -area;
            }
            let q = [p(&v[0]), p(&v[1]), p(&v[2])];
            let low = |f: fn(&(f32, f32)) -> f32| q.iter().map(f).fold(f32::MAX, f32::min);
            let high = |f: fn(&(f32, f32)) -> f32| q.iter().map(f).fold(f32::MIN, f32::max);
            let (x0, x1) = (low(|p| p.0) as i32, high(|p| p.0).ceil() as i32);
            let (y0, y1) = (low(|p| p.1) as i32, high(|p| p.1).ceil() as i32);
            let color = [0, 1, 2].map(|i| float(v[i].color));
            // Shared edges belong to one triangle only, or they would blend twice.
            let own = |a: (f32, f32), b: (f32, f32)| b.1 < a.1 || (a.1 == b.1 && b.0 > a.0);
            let owns = [own(q[1], q[2]), own(q[2], q[0]), own(q[0], q[1])];
            let flat = v.iter().all(|a| a.uv == v[0].uv);
            let still = flat.then(|| atlas.sample(mesh.texture_id, v[0].uv.x, v[0].uv.y));
            for y in y0.max(top)..y1.min(bottom) {
                for x in x0.max(left)..x1.min(right) {
                    let c = (x as f32 + 0.5, y as f32 + 0.5);
                    let k = [edge(q[1], q[2], c), edge(q[2], q[0], c), edge(q[0], q[1], c)];
                    if (0..3).any(|i| k[i] < 0. || (k[i] == 0. && !owns[i])) {
                        continue;
                    }
                    let k = k.map(|k| k / area);
                    let tex = still.unwrap_or_else(|| {
                        let u = (0..3).map(|i| k[i] * v[i].uv.x).sum();
                        let w = (0..3).map(|i| k[i] * v[i].uv.y).sum();
                        atlas.sample(mesh.texture_id, u, w)
                    });
                    let src: [f32; 4] =
                        std::array::from_fn(|n| (0..3).map(|i| k[i] * color[i][n]).sum::<f32>() * tex[n]);
                    let dst = &mut self.data[y as usize * self.w + x as usize];
                    for n in 0..4 {
                        dst[n] = (src[n] + dst[n] * (1. - src[3])).min(1.);
                    }
                }
            }
        }
    }
    fn bytes(&self) -> Vec<u8> {
        self.data
            .iter()
            .flat_map(|p| p.map(|v| (v * 255.).round() as u8))
            .collect()
    }
}

fn light(c: [f32; 4]) -> f32 {
    let f = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}
fn contrast(a: [f32; 4], b: [f32; 4]) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
fn flatten(shape: Shape, clip: Rect, out: &mut Vec<epaint::ClippedShape>) {
    match shape {
        Shape::Vec(list) => list.into_iter().for_each(|s| flatten(s, clip, out)),
        Shape::Noop => {}
        shape => out.push(epaint::ClippedShape {
            clip_rect: clip,
            shape,
        }),
    }
}

pub(super) fn app(fonts: &egui::FontDefinitions, language: usize) -> App {
    let mut items = catalog();
    let force = include_str!("../force49_catalog.json");
    items.extend(releases::parse(&serde_json::from_str(force).unwrap()).unwrap());
    let remote = items
        .iter()
        .map(|p| (file(p).to_owned(), "v2".to_owned()))
        .collect();
    let mut history = History::new();
    history.push("USB", "TB371FC");
    history.push("GitHub", "arkinu19 / TB371FC-OneUI9");
    App {
        updater: Default::default(),
        force_warning: false,
        force_list: false,
        port_prompts: None,
        port_prompt: None,
        download: Default::default(),
        sn: Default::default(),
        link: None,
        review: false,
        scan: None,
        scan_due: Instant::now(),
        scan_paused: false,
        manual_scan: false,
        driver: Some(edl::Driver::Ready),
        state: Some(state("", "", "")),
        usb: Some(usb_speed::Link { speed: usb_speed::Speed::Plus, slower: false }),
        feed: None,
        list_error: None,
        items,
        catalog_page: 0,
        refresh_due: Instant::now() + releases::PERIOD,
        remote: Some(remote),
        history,
        flow: Default::default(),
        languages: Arc::new(Languages::parse(include_str!("../languages.txt")).unwrap()),
        fonts: fonts.clone(),
        language,
        automatic: false,
        lock_choice: 5,
        pick: 0,
        tab: 3,
        dir: ".\\packages".into(),
        kernel_base: None,
        base_hint: None,
        confirm: String::new(),
        ack: false,
        status: "\u{c791}\u{c5c5} \u{b300}\u{ae30} \u{c911}".into(),
        progress: 0.,
        worker: None,
    }
}
pub(super) fn state(adb: &str, fastboot: &str, edl: &str) -> monitor::State {
    [Ok(adb.into()), Ok(fastboot.into()), Ok(edl.into())]
}
pub(super) fn choose(a: &mut App, goal: Goal) {
    a.begin(goal);
    let p = a.options(goal).into_iter().next();
    let p = p.unwrap_or_else(|| panic!("no package for {goal:?}"));
    a.flow.ready.insert(file(&p).to_owned());
    a.choose(p);
}
/// The public list as it is today: every version and the original, of both kinds.
pub(super) fn kernels(a: &mut App, versions: u64) {
    a.items.retain(|p| package_category(p) != 2);
    let mut remote = a.remote.take().unwrap_or_default();
    for (variant, original) in [("ksunext", "ksu"), ("nonroot", "stock")] {
        for v in 0..=versions {
            let name = format!("TB371FC-{variant}-{v}.zip");
            let mut p = serde_json::json!({
                "kind": "kernel_edl", "file": name, "size": 40533431 + v,
                "variant": if v == 0 { original } else { variant },
                "build": 10 * v + 1, "title": format!("Kernel {variant} {v}"),
                "parts": ["0".repeat(64)], "root": format!("{variant}-{v}"), "model": "TB371FC",
            });
            if v > 0 {
                p["display_version"] = v.into();
            }
            remote.insert(name, "v2".into());
            a.items.push(p);
        }
    }
    a.remote = Some(remote);
}
fn tick(a: &mut App) {
    let keys = a.check_keys();
    a.flow.checks.extend(keys);
}
fn work(a: &mut App, job: usize, progress: f32, stages: &[&str]) {
    let (tx, rx) = std::sync::mpsc::channel();
    std::mem::forget(tx);
    a.worker = Some(rx);
    a.flow.running = Some(Job::Task(job));
    a.progress = progress;
    a.status = "\u{cc98}\u{b9ac} \u{c911}\u{2026}".into();
    stages.iter().for_each(|s| diagnostics::event(s));
    for n in 0..30 {
        a.history.push("INFO", &format!("Sample {n}"));
    }
    let long = "C:\\TB371FC\\backup folder ".repeat(9);
    a.history.push("ERROR", &long);
    a.history.push("INFO", &a.status);
}
fn ended(a: &mut App, job: usize, end: End, wrote: bool, message: &str) {
    a.flow.step = Step::Run;
    let (message, switched) = (message.to_owned(), wrote);
    let job = Job::Task(job);
    a.flow.end = Some(Finish { job, end, message, wrote, switched });
}

const SLOW: Option<usb_speed::Link> =
    Some(usb_speed::Link { speed: usb_speed::Speed::High, slower: true });
type Scene = (&'static str, fn(&mut App));
const SCENES: &[Scene] = &[
    ("01-home", |_| {}),
    ("02-home-ready", |a| a.state = Some(state("TB371FC", "", ""))),
    ("03-home-driver", |a| a.driver = Some(edl::Driver::Missing)),
    ("03b-home-driver-wait", |a| a.driver = None),
    ("03c-home-driver-problem", |a| a.driver = Some(edl::Driver::Problem)),
    ("03d-home-driver-unknown", |a| a.driver = Some(edl::Driver::Unknown)),
    ("04-pick-full", |a| a.begin(Goal::Full)),
    ("04-Certificate", |a| {
        a.items.clear();
        a.list_error = Some(releases::ListError::Certificate);
        a.begin(Goal::Full);
    }),
    ("04-Proxy", |a| {
        a.items.clear();
        a.list_error = Some(releases::ListError::Proxy);
        a.begin(Goal::Full);
    }),
    ("04-Network", |a| {
        a.items.clear();
        a.list_error = Some(releases::ListError::Network);
        a.begin(Goal::Full);
    }),
    ("04-Other", |a| {
        a.items.clear();
        a.list_error = Some(releases::ListError::Other);
        a.begin(Goal::Full);
    }),
    ("04-Empty", |a| {
        a.items.clear();
        a.list_error = None;
        a.begin(Goal::Full);
    }),
    ("05-pick-kernel", |a| choose(a, Goal::Kernel)),
    ("05b-kernel-versions", |a| {
        kernels(a, 6);
        a.begin(Goal::Kernel);
        let p = a.options(Goal::Kernel).remove(0);
        a.choose(p);
    }),
    ("05c-kernel-pages", |a| {
        kernels(a, 14);
        a.begin(Goal::Kernel);
        a.flow.family = 1;
        a.catalog_page = 1;
    }),
    ("06-pick-update", |a| choose(a, Goal::Update)),
    ("07-pick-force", |a| choose(a, Goal::Force)),
    ("08-pick-boot", |a| a.begin(Goal::Boot)),
    ("09-file-ready", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::File;
    }),
    ("10-file-download", |a| {
        choose(a, Goal::Full);
        a.flow.ready.clear();
        a.flow.step = Step::File;
        a.download = download::Job::preview(Some(5 << 30));
        work(a, 0, 0.42, &[]);
    }),
    ("11-file-failed", |a| {
        choose(a, Goal::Full);
        a.flow.ready.clear();
        ended(a, 0, End::Failed, false, "SHA-256");
        a.flow.step = Step::File;
    }),
    ("12-file-offline", |a| {
        choose(a, Goal::Full);
        a.flow.ready.clear();
        a.remote = None;
        a.flow.step = Step::File;
    }),
    ("13-file-token", |a| {
        a.begin(Goal::Boot);
        a.flow.step = Step::File;
    }),
    ("14-link-none", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Link;
    }),
    ("15-link-approve", |a| {
        choose(a, Goal::Kernel);
        a.state = Some(state("\u{c2b9}\u{c778} \u{d544}\u{c694}", "", ""));
        a.flow.step = Step::Link;
    }),
    ("16-link-driver", |a| {
        choose(a, Goal::Full);
        a.driver = Some(edl::Driver::Missing);
        a.flow.step = Step::Link;
    }),
    ("17-link-guide", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Link;
        a.flow.guide = Some((1, Instant::now()));
    }),
    ("18-link-guide-found", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Link;
        a.flow.guide = Some((2, Instant::now()));
        a.state = Some(state("", "", "COM5"));
    }),
    ("18b-backup-port", |a| {
        a.begin(Goal::Backup);
        a.flow.step = Step::Link;
        a.state = Some(state("", "", "COM5"));
    }),
    ("19-link-ready", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Link;
        a.state = Some(state("TB371FC", "", ""));
    }),
    ("20-link-9008", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Link;
        a.flow.port = Some("COM5".into());
        a.state = Some(state("", "", "COM5"));
    }),
    ("21-link-boot", |a| {
        a.begin(Goal::Boot);
        a.flow.step = Step::Link;
        a.state = Some(state("TB371FC", "", ""));
    }),
    ("22-check-full", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Check;
        a.state = Some(state("TB371FC", "", ""));
    }),
    ("23-check-full-ok", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Check;
        a.state = Some(state("TB371FC", "", ""));
        tick(a);
    }),
    ("24-check-kernel", |a| {
        choose(a, Goal::Kernel);
        let with_base = |p: &Value| bases(p).len() > 1;
        if let Some(p) = a.options(Goal::Kernel).into_iter().find(with_base) {
            a.flow.ready.insert(file(&p).to_owned());
            a.choose(p);
        } else {
            panic!("no kernel with a base question");
        }
        a.flow.base = None;
        a.flow.step = Step::Check;
        a.state = Some(state("TB371FC", "", ""));
    }),
    ("24-check-recovery", |a| {
        kernels(a, 3);
        a.begin(Goal::Kernel);
        let mut p = a.options(Goal::Kernel).remove(0);
        p["edl_recovery"] = serde_json::json!({"rom": "R99.9"});
        a.flow.ready.insert(file(&p).to_owned());
        a.choose(p);
        a.flow.step = Step::Check;
        a.state = Some(state("", "", "COM5"));
        a.flow.port = Some("COM5".into());
        tick(a);
    }),
    ("25-check-force", |a| {
        choose(a, Goal::Force);
        a.flow.step = Step::Check;
        a.state = Some(state("TB371FC", "", ""));
    }),
    ("26-check-boot", |a| {
        a.begin(Goal::Boot);
        a.flow.step = Step::Check;
        a.state = Some(state("", "HA1", ""));
    }),
    ("27-check-relock-ok", |a| {
        a.begin(Goal::Boot);
        a.lock_choice = 4;
        a.flow.step = Step::Check;
        a.state = Some(state("", "HA1", ""));
        a.confirm = "LOCK".into();
        tick(a);
    }),
    ("28-run-start", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Run;
        work(a, 1, 0.04, &[]);
    }),
    ("29-run-write", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Run;
        work(a, 1, 0.63, &["stage=sahara", "stage=partition_write"]);
    }),
    ("30-run-boot", |a| {
        a.begin(Goal::Boot);
        a.flow.step = Step::Run;
        work(a, 5, 0.3, &[]);
    }),
    ("31-done", |a| {
        choose(a, Goal::Full);
        ended(a, 1, End::Done, true, "OK");
    }),
    ("32-failed-before", |a| {
        choose(a, Goal::Full);
        ended(a, 1, End::Failed, false, "COM5");
    }),
    ("33-failed-wrote", |a| {
        choose(a, Goal::Kernel);
        ended(a, 1, End::Failed, true, "COM5");
    }),
    ("33a-failed-lock", |a| {
        choose(a, Goal::Kernel);
        let text = format!("{} · {}", kernel_edl::UNMET, kernel_edl::AVB_OFF);
        ended(a, 1, End::Failed, false, &text);
    }),
    ("34-done-boot", |a| {
        a.begin(Goal::Boot);
        ended(a, 5, End::Done, false, "OK");
    }),
    ("34a-locked", |a| {
        a.begin(Goal::Boot);
        a.lock_choice = 4;
        ended(a, 4, End::Done, false, relock::ALREADY_LOCKED);
    }),
    ("34b-confirm-lock", |a| {
        a.begin(Goal::Boot);
        a.lock_choice = 4;
        ended(a, 4, End::Done, false, relock::LOCK_SENT);
    }),
    ("34c-unknown-lock", |a| {
        a.begin(Goal::Boot);
        a.lock_choice = 4;
        ended(a, 4, End::Failed, false, relock::UNCONFIRMED);
    }),
    ("35-log", |a| {
        for n in 0..12 {
            a.history.push("QA", &format!("Sample {n}"));
        }
        for line in [
            r"tool=QSaharaServer start port=COM5 args=-v 1 -p \\.\COM5 -s 13:tools\prog_firehose_ddr.elf",
            "[QSaharaServer] 13:22:24: EVENT: STATE <-- SAHARA_WAIT_HELLO",
            "[QSaharaServer] 13:22:24: INFO: function: sahara_rx_data:271 Read 8 bytes, Header indicates command 1 and packet length 48 bytes",
            "tool=QSaharaServer exit=1 after=90172ms lines=36 bytes=1290",
        ] {
            a.history.raw(line);
        }
        a.history.push("ERROR", "\u{c911}\u{b2e8} \u{b7} Firehose \u{b85c}\u{b354} \u{c804}\u{c1a1} \u{c2e4}\u{d328}");
        a.flow.dialog = Some(Dialog::Log);
    }),
    ("36-settings", |a| a.flow.dialog = Some(Dialog::Settings)),
    ("37-clear", |a| a.flow.dialog = Some(Dialog::Clear)),
    ("38-port", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Run;
        work(a, 1, 0.04, &[]);
        a.port_prompt = Some(manual_port::preview());
    }),
    ("38b-firmware", |a| {
        restoring(a, Step::Run);
        work(a, 1, 0.08, &["stage=sahara", "stage=backup_layout"]);
        a.flow.running = Some(Job::Restore);
        a.status = fill(a.language, "@sb_firmware", &[]);
        let parts = [
            "abl_a", "tz_a", "hyp_a", "keymaster_a", "aop_a", "devcfg_a", "cmnlib_a",
            "cmnlib64_a", "qupfw_a", "uefisecapp_a", "featenabler_a", "imagefv_a",
        ];
        a.port_prompt = Some(manual_port::preview_firmware(&parts, a.language));
    }),
    ("39-update", |a| a.updater = update::Updater::preview()),
    ("40-pick-stock", |a| {
        a.begin(Goal::Stock);
    }),
    ("41-backup-pick", |a| a.begin(Goal::Backup)),
    ("42-backup-place", |a| {
        a.begin(Goal::Backup);
        a.flow.step = Step::File;
    }),
    ("43-backup-place-ok", |a| {
        a.begin(Goal::Backup);
        a.flow.folder = "C:\\".into();
        a.flow.step = Step::File;
    }),
    ("43b-backup-usual", |a| {
        a.begin(Goal::Backup);
        a.flow.folder = "C:\\Users\\user\\TB371FC_Backups".into();
        a.flow.usual = Some(true);
        a.flow.step = Step::File;
    }),
    ("39b-backup-space", |a| {
        a.begin(Goal::Backup);
        a.flow.folder = "C:\\".into();
        a.flow.step = Step::File;
        a.flow.dialog = Some(Dialog::Space);
    }),
    ("45b-restore-usual", |a| {
        restoring(a, Step::File);
        a.flow.usual = Some(true);
        a.flow.ready.clear();
    }),
    ("44-restore-pick", |a| restoring(a, Step::Pick)),
    ("45-restore-open", |a| {
        restoring(a, Step::File);
        a.flow.ready.clear();
    }),
    ("46-restore-checking", |a| {
        restoring(a, Step::File);
        a.flow.ready.clear();
        work(a, 0, 0.42, &[]);
        a.flow.running = Some(Job::Inspect);
        a.status = fill(a.language, "@sb_check", &["48.8 GiB", "118.2 GiB"]);
    }),
    ("47-restore-ready", |a| restoring(a, Step::File)),
    ("48-restore-bad", |a| {
        restoring(a, Step::File);
        a.flow.saved = Some(Err(fill(a.language, "@saved_bad", &[])));
    }),
    ("49-check-backup", |a| {
        a.begin(Goal::Backup);
        a.flow.folder = "C:\\".into();
        a.flow.step = Step::Check;
        a.state = Some(state("TB371FC", "", ""));
    }),
    ("50-check-restore", |a| {
        restoring(a, Step::Check);
        a.state = Some(state("TB371FC", "", ""));
        tick(a);
    }),
    ("51-run-backup", |a| {
        a.begin(Goal::Backup);
        a.flow.step = Step::Run;
        work(a, 1, 0.42, &["stage=sahara", "stage=backup_read"]);
        a.flow.running = Some(Job::Save);
        a.status = fill(a.language, "@sb_read", &["46.2 GiB", "118.2 GiB"]);
    }),
    ("52-run-restore", |a| {
        restoring(a, Step::Run);
        work(a, 1, 0.63, &["stage=sahara", "stage=backup_write"]);
        a.flow.running = Some(Job::Restore);
        a.status = fill(a.language, "@sb_write", &["72.4 GiB", "117.6 GiB"]);
    }),
    ("53-done-backup", |a| {
        a.begin(Goal::Backup);
        let with = ["118.2 GiB", "41.3 GiB", "D:\\TB371FC-Backup-20261224-1530"];
        let text = fill(a.language, "@sb_saved", &with);
        ended(a, 1, End::Done, false, &text);
    }),
    ("54-done-restore", |a| {
        restoring(a, Step::Run);
        let text = fill(a.language, "@sb_restored", &[]);
        ended(a, 1, End::Done, true, &text);
    }),
    ("55-failed-restore", |a| {
        restoring(a, Step::Run);
        let text = fill(a.language, "@se_firmware", &["abl_a"]);
        ended(a, 1, End::Failed, false, &text);
    }),
    ("56-failed-backup", |a| {
        a.begin(Goal::Backup);
        let text = fill(a.language, "@se_space_most", &["118.5 GiB"]);
        ended(a, 1, End::Failed, false, &text);
    }),
    ("57-link-guide-power", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Link;
        a.flow.guide = Some((0, Instant::now()));
    }),
    ("58-pick-long", |a| {
        a.begin(Goal::Full);
        let p = a.options(Goal::Full).remove(0);
        for i in 0..20 {
            let mut p = p.clone();
            p["file"] = format!("extra-{i}.zip").into();
            a.items.push(p);
        }
        a.catalog_page = 1;
    }),
    ("38b-settings-error", |a| {
        a.list_error = Some(releases::ListError::Certificate);
        a.flow.dialog = Some(Dialog::Settings);
    }),
    ("01b-home-error", |a| {
        a.items.clear();
        a.list_error = Some(releases::ListError::Proxy);
    }),
    ("38a-settings-full", |a| {
        a.driver = Some(edl::Driver::Problem);
        a.flow.dialog = Some(Dialog::Settings);
    }),
    ("60-home-resume", |a| {
        let item = a.options(Goal::Full).remove(0);
        a.flow.disk = Some((Instant::now(), Some(Partial { item, ratio: 0.4 })));
    }),
    ("39c-drop", |a| {
        let item = a.options(Goal::Full).remove(0);
        a.flow.dropping = Some(item);
        a.flow.dialog = Some(Dialog::Drop);
    }),
    ("60b-file-paused", |a| {
        choose(a, Goal::Full);
        a.flow.ready.clear();
        a.flow.step = Step::File;
        let item = a.flow.chosen.clone().unwrap();
        a.flow.disk = Some((Instant::now(), Some(Partial { item, ratio: 0.4 })));
    }),
    ("60c-pick-kernel-few", |a| {
        kernels(a, 2);
        a.begin(Goal::Kernel);
        a.items.retain(|p| !presentation::is_ksu(p));
        a.flow.family = 1;
    }),
    ("61-link-driver-problem", |a| {
        choose(a, Goal::Full);
        a.driver = Some(edl::Driver::Problem);
        a.flow.step = Step::Link;
    }),
    ("63-link-slow", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Link;
        a.state = Some(state("TB371FC", "", ""));
        a.usb = SLOW;
    }),
    ("64-link-slow-9008", |a| {
        choose(a, Goal::Full);
        a.flow.step = Step::Link;
        a.state = Some(state("", "", "COM5"));
        a.usb = SLOW;
        a.flow.port = Some("COM5".into());
    }),
    ("65-link-slow-boot", |a| {
        a.begin(Goal::Boot);
        a.flow.step = Step::Link;
        a.state = Some(state("TB371FC", "", ""));
        a.usb = SLOW;
    }),
    ("62-link-guide-driver", |a| {
        choose(a, Goal::Full);
        a.driver = Some(edl::Driver::Problem);
        a.flow.step = Step::Link;
        a.flow.guide = Some((2, Instant::now()));
        a.state = Some(state("", "", "COM5"));
    }),
];
fn restoring(a: &mut App, step: Step) {
    a.begin(Goal::Backup);
    a.flow.restore = true;
    a.flow.folder = "D:\\TB371FC-Backup-20261224-1530".into();
    a.flow.saved = Some(Ok(crate::backup::Info {
        created: "2026-12-24 15:30".into(),
        bytes: 126_900_000_000,
        disk: 44_300_000_000,
    }));
    let key = a.backup_key();
    a.flow.ready.insert(key);
    a.flow.step = step;
}

/// Draw one scene and return the picture with everything that is hard to read.
fn draw(
    fonts: &egui::FontDefinitions,
    scene: &Scene,
    lang: usize,
    system: egui::Theme,
    size: [f32; 2],
    ppp: f32,
) -> (Picture, Vec<String>) {
    diagnostics::forget();
    let mut app = app(fonts, lang);
    scene.1(&mut app);
    let ctx = egui::Context::default();
    ctx.set_fonts(localized_fonts(fonts.clone(), lang));
    theme(&ctx);
    ctx.set_pixels_per_point(ppp);
    let mut atlas = Atlas::default();
    let mut last = None;
    for pass in 0..14 {
        let input = egui::RawInput {
            system_theme: Some(system),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size.into())),
            time: Some(pass as f64),
            ..Default::default()
        };
        super::kit::OVER.set(0.);
        let output = ctx.run(input, |ctx| {
            let languages = app.languages.clone();
            let tr = |s: &str| languages.translate(lang, s).to_string();
            app.workspace(ctx, &tr, lang);
            if let Some(prompt) = &mut app.port_prompt {
                prompt.display(ctx, &tr);
            }
            let idle = app.can_update(ctx);
            app.updater.show(ctx, &tr, idle);
        });
        atlas.take(&output.textures_delta);
        last = Some(output.shapes);
    }
    let mut shapes = Vec::new();
    for s in last.unwrap() {
        flatten(s.shape, s.clip_rect, &mut shapes);
    }
    let mut picture = Picture::new((size[0] * ppp) as usize, (size[1] * ppp) as usize);
    let mut bad = Vec::new();
    if super::kit::OVER.get() > 0.5 {
        bad.push(format!("scrolls by {:.0}", super::kit::OVER.get()));
    }
    let mut seen: Vec<(Rect, String)> = Vec::new();
    let screen = Rect::from_min_size(Pos2::ZERO, size.into());
    for s in shapes {
        let words = match &s.shape {
            Shape::Text(t) => {
                let area = t.galley.mesh_bounds.translate(t.pos.to_vec2());
                let short: String = t.galley.text().chars().take(40).collect();
                Some((area, short, t.galley.elided))
            }
            _ => None,
        };
        let clip = s.clip_rect;
        for part in ctx.tessellate(vec![s], ppp) {
            let epaint::Primitive::Mesh(mesh) = &part.primitive else {
                continue;
            };
            if let Some((area, short, elided)) = &words {
                let mut worst = f32::MAX;
                for glyph in mesh.vertices.chunks_exact(4) {
                    let r = Rect::from_two_pos(glyph[0].pos, glyph[3].pos);
                    let c = float(glyph[0].color);
                    if c[3] == 0. || !clip.shrink(1.).contains_rect(r) {
                        continue;
                    }
                    for p in [r.min, r.max, r.center()] {
                        let back = picture.at((p.to_vec2() * ppp).to_pos2());
                        let ink = std::array::from_fn(|i| c[i] + back[i] * (1. - c[3]));
                        worst = worst.min(contrast(ink, back));
                    }
                }
                if worst < 4.5 {
                    bad.push(format!("contrast {worst:.2}: {short}"));
                }
                let view = clip.intersect(screen);
                if area.min.x < view.min.x - 1. || area.max.x > view.max.x + 1. {
                    bad.push(format!("cut {area:?} in {view:?}: {short}"));
                }
                if *elided {
                    bad.push(format!("elided: {short}"));
                }
                let inner = area.intersect(clip).shrink(2.);
                if inner.is_positive() && !("35".."41").contains(&scene.0) {
                    for (other, text) in &seen {
                        if other.intersect(inner).is_positive() {
                            bad.push(format!("overlap: {text} / {short}"));
                        }
                    }
                    seen.push((inner, short.clone()));
                }
            }
            picture.mesh(mesh, part.clip_rect, ppp, &atlas);
        }
    }
    (picture, bad)
}

fn folder() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("screens");
    fs::create_dir_all(&dir).unwrap();
    dir
}
fn save(picture: &Picture, name: &str) {
    let path = folder().join(format!("{name}.png"));
    let (w, h) = (picture.w as u32, picture.h as u32);
    image::RgbaImage::from_raw(w, h, picture.bytes())
        .unwrap()
        .save(path)
        .unwrap();
}

/// The smallest window: its size after the zoom, and the zoom.
fn small() -> ([f32; 2], f32) {
    let zoom = fit(SMALLEST.into());
    (SMALLEST.map(|v| v / zoom), zoom)
}

#[test]
#[ignore = "writes pictures of every screen to target/screens"]
fn pictures() {
    let fonts = load_fonts().unwrap();
    for scene in SCENES {
        let (p, bad) = draw(&fonts, scene, 0, egui::Theme::Light, [1060., 670.], 1.);
        save(&p, scene.0);
        bad.iter().for_each(|b| println!("{}: {b}", scene.0));
    }
    for scene in SCENES {
        let (size, zoom) = small();
        let (p, bad) = draw(&fonts, scene, 0, egui::Theme::Light, size, zoom);
        save(&p, &format!("min-{}", scene.0));
        bad.iter().for_each(|b| println!("min {}: {b}", scene.0));
    }
    // A maximised window on a 2560x1440 screen, and the first screen for the README.
    let mut problems = Vec::new();
    for scene in SCENES {
        let (p, bad) = draw(&fonts, scene, 0, egui::Theme::Light, [1230., 670.], 1.);
        save(&p, &format!("max-{}", scene.0));
        problems.extend(bad.iter().map(|b| format!("max {}: {b}", scene.0)));
    }
    for lang in 0..7 {
        let (p, _) = draw(&fonts, &SCENES[1], lang, egui::Theme::Light, DESIGN, 1.);
        save(&p, &format!("readme-{lang}"));
    }
    problems.iter().for_each(|b| println!("{b}"));
    assert!(problems.is_empty());
}

#[test]
#[ignore = "slow: every screen, both themes, seven languages, two sizes"]
fn every_word_is_readable_in_light_and_dark_windows() {
    let fonts = load_fonts().unwrap();
    // One language per process, so that all seven can run at the same time.
    let only: Option<usize> =
        std::env::var("TB371FC_SCREEN_LANG").ok().map(|v| v.parse().unwrap());
    let mut all = Vec::new();
    for (size, ppp) in [(DESIGN, 1.), small()] {
        for lang in (0..7).filter(|n| only.is_none_or(|one| one == *n)) {
            for scene in SCENES {
                let (day, bad) = draw(&fonts, scene, lang, egui::Theme::Light, size, ppp);
                all.extend(bad.iter().map(|b| format!("{size:?} {lang} {}: {b}", scene.0)));
                let (night, bad) = draw(&fonts, scene, lang, egui::Theme::Dark, size, ppp);
                all.extend(bad.iter().map(|b| format!("{size:?} {lang} {} dark: {b}", scene.0)));
                if day.bytes() != night.bytes() {
                    all.push(format!("{size:?} {lang} {}: themes differ", scene.0));
                }
            }
        }
    }
    all.iter().for_each(|b| println!("{b}"));
    assert!(all.is_empty(), "{} problems", all.len());
}
