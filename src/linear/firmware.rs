use super::*;
fn base_label(base: &str) -> &str {
    match base {
        "r113" => "r113 · WQDB",
        "r93" => "r93 · R9.3 / R10+ (non-WQDB)",
        _ => base,
    }
}
fn local(lang: usize, labels: [&'static str; 7]) -> &'static str {
    labels.get(lang).copied().unwrap_or(labels[1])
}
fn selected_base<'a>(bases: &'a [&'a str], previous: Option<&str>) -> Option<&'a str> {
    match bases {
        [only] => Some(*only),
        _ => bases.iter().copied().find(|base| Some(*base) == previous),
    }
}

fn warning(category: usize, i: &str) -> &'static str {
    if category == 0 {
        return "전체 설치 시 내부 데이터가 초기화됩니다. 먼저 백업하세요.";
    }
    match i {
        "edl_force49" => "실기 미검증 · 시스템 손상과 데이터 손실 위험이 있습니다. 백업 후 진행하세요. 비루팅 #49로 변경됩니다.",
        "stock_kernel" => "One UI 커널만 복원합니다. Android에서 USB 디버깅을 승인하세요. 수동 9008은 지원하지 않습니다.",
        "kernel_edl" => "Android에서 USB 디버깅을 승인하거나 이미 9008에 연결된 TB371FC 한 대만 사용하세요. A 슬롯의 boot_a와 vbmeta_a만 교체합니다.",
        _ => "현재 설치된 시스템이 패키지 지원 대상에 해당하는지 확인하세요.",
    }
}
fn size(n: u64) -> String {
    if n >= G {
        format!("{:.2} GiB", n as f64 / G as f64)
    } else {
        format!("{:.1} MiB", n as f64 / 1048576.)
    }
}
// Measure the localized title, including its build number, before drawing it.
fn title_size(ui: &Ui, item: &Entry<'_>, width: f32, preferred: f32) -> f32 {
    let mut size = preferred;
    while size > 10.5 {
        let font = FontId::new(size, egui::FontFamily::Name("heading".into()));
        if ui
            .painter()
            .layout_no_wrap(item.title.clone(), font, TEXT)
            .size()
            .x
            + 1.0
            <= width
        {
            break;
        }
        size -= 0.5;
    }
    size
}
fn source_action(src: &str) -> Option<&'static str> {
    match src {
        "로컬 ZIP" => Some("로컬 파일 검증"),
        "분할 파일" => Some("병합 및 검증"),
        "GitHub" => Some("다운로드 및 검증"),
        _ => None,
    }
}
// Keep the preflight and the actual write as different actions.
fn review_available(source: &str, busy: bool, transfer: bool) -> bool {
    source_action(source).is_some() && !busy && !transfer
}
fn flash_available(available: bool, driver: Option<edl::Driver>) -> bool {
    available && driver == Some(edl::Driver::Ready)
}
fn can_confirm(available: bool, driver: Option<edl::Driver>, acknowledged: bool) -> bool {
    flash_available(available, driver) && acknowledged
}
fn rows_per_page(available: f32, row: f32, count: usize) -> usize {
    let without_footer = (available / row).floor().max(1.) as usize;
    if count <= without_footer {
        without_footer
    } else {
        ((available - row - 3.) / row).floor().max(1.) as usize
    }
}
struct Entry<'a> {
    index: usize,
    profile: String,
    category: usize,
    ksu: bool,
    title: String,
    name: &'a str,
    bytes: u64,
    source: &'static str,
    remote: bool,
    cached: bool,
}
impl Entry<'_> {
    fn in_source(&self, filter: usize) -> bool {
        match filter {
            1 => self.remote,
            2 => self.cached,
            _ => true,
        }
    }
}
fn kernel_family(present: [bool; 2], current: bool) -> bool {
    match present {
        [true, false] => false,
        [false, true] => true,
        _ => current,
    }
}
impl App {
    fn reload_tests(&mut self) {
        self.clear_consent();
        self.pick = 0;
        self.catalog_page = 0;
        self.test_items.clear();
        self.test_error.clear();
        match releases::test_catalog(Path::new(&self.test_dir)) {
            Ok(items) => self.test_items = items,
            Err(e) => self.test_error = e.to_string(),
        }
    }
    pub(super) fn firmware(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        s: Scale,
        tr: &Translate<'_>,
        lang: usize,
        busy: bool,
        transfer: bool,
    ) {
        let testing = self.filter == 3;
        let cat = if testing {
            let mut items=self.test_items.clone();
            for item in &mut items {crate::presentation::inherit(item,&self.items);}
            items
        } else {
            self.items.clone()
        };
        let mut rows = Vec::new();
        for (i, p) in cat.iter().enumerate() {
            let name = p["file"].as_str().unwrap();
            let source = if testing {
                releases::source(
                    p,
                    Path::new(&self.test_dir),
                    &Some(Default::default()),
                    false,
                )
            } else {
                releases::source(p, Path::new(&self.dir), &self.remote, self.feed.is_some())
            };
            rows.push(Entry {
                index: i,
                profile: kind(p).to_owned(),
                category: package_category(p),
                ksu: crate::presentation::is_ksu(p),
                title: tr(&crate::presentation::title(p, lang)),
                name,
                bytes: p["size"].as_u64().unwrap(),
                source,
                remote: !testing
                    && self
                        .remote
                        .as_ref()
                        .is_some_and(|map| map.contains_key(name)),
                cached: matches!(source, "로컬 ZIP" | "분할 파일"),
            });
        }
        let w = ((r.width() - s.gap) * 0.505).round();
        let list = area(r.left(), r.top(), w, r.height());
        let right = area(
            list.right() + s.gap,
            r.top(),
            r.right() - list.right() - s.gap,
            r.height(),
        );
        panel(ui, list);
        panel(ui, right);
        let mut u = box_ui(ui, "catalog", list.shrink(s.pad));
        let inner = u.max_rect();
        let x = inner.left();
        let y = inner.top();
        let wide = inner.width();
        let heading = local(
            lang,
            [
                "펌웨어",
                "Firmware",
                "ファームウェア",
                "固件",
                "韌體",
                "Phần mềm",
                "Прошивки",
            ],
        );
        let refresh = if s.small { 102. } else { 120. };
        let category_id = egui::Id::new("firmware-category");
        let stored_category = ui.ctx().data(|data| data.get_temp::<usize>(category_id));
        let category = if self.force_list { 4 } else { stored_category.unwrap_or_else(|| {
            if testing {
                2
            } else {
                rows.get(self.pick).map_or(0, |item| item.category.min(2))
            }
        }).min(2) };
        if !self.force_list {
            ui.ctx().data_mut(|data| data.insert_temp(category_id, category));
        }
        let heading = if self.force_list { force49::labels(lang).title } else { heading };
        line(
            &mut u,
            area(x, y, wide - refresh - 4., s.row),
            heading,
            s.title,
            TEXT,
            true,
        );
        if button(
            &mut u,
            area(inner.right() - refresh, y, refresh, s.row),
            tr(if !testing && self.feed.is_some() {
                "조회 중"
            } else {
                "새로고침"
            }),
            !busy && !transfer && (testing || self.feed.is_none()),
            false,
        ) {
            if testing {
                self.reload_tests();
                return;
            }
            self.clear_consent();
            crate::force_catalog::add_local(&mut self.items, Path::new(&self.dir));
            self.history.push("GitHub", "조회 중");
            releases::clear_supplements();
            self.feed = Some(releases::refresh());
            self.refresh_due = std::time::Instant::now() + releases::PERIOD;
        }
        let src = local(
            lang,
            [
                "출처",
                "Source",
                "入手元",
                "来源",
                "來源",
                "Nguồn",
                "Источник",
            ],
        );
        let row_gap = if s.small { 3. } else { 6. };
        let tabs_y = y + s.row + row_gap;
        let tabs = ["시스템 재설치", "업데이트 EDL 플래싱", "커널 설치"];
        let gap = 4.;
        let mut labels = tabs.map(tr);
        // Leave room for the full titles in the main layout. For narrow windows
        // prefer short, readable labels over clipping long localized tab names.
        let measured = labels
            .iter()
            .map(|label| {
                u.painter()
                    .layout_no_wrap(label.clone(), FontId::proportional(11.), TEXT)
                    .size()
                    .x
                    + 14.
            })
            .sum::<f32>();
        if measured + 2. * gap > wide {
            labels = [
                local(
                    lang,
                    [
                        "시스템 재설치",
                        "Reinstall",
                        "再インストール",
                        "重装系统",
                        "重裝系統",
                        "Cài lại",
                        "Переустановка",
                    ],
                ),
                local(
                    lang,
                    [
                        "EDL 업데이트",
                        "EDL updates",
                        "EDL 更新",
                        "EDL 更新",
                        "EDL 更新",
                        "Cập nhật EDL",
                        "Обновление EDL",
                    ],
                ),
                local(
                    lang,
                    [
                        "커널 설치",
                        "Kernels",
                        "カーネル",
                        "内核",
                        "核心",
                        "Nhân",
                        "Ядро",
                    ],
                ),
            ]
            .map(str::to_owned);
        }
        let mut font_size = s.body;
        let widths = loop {
            let widths = labels.each_ref().map(|label| {
                u.painter()
                    .layout_no_wrap(label.clone(), FontId::proportional(font_size), TEXT)
                    .size()
                    .x
                    + 14.
            });
            if widths.iter().sum::<f32>() + 2. * gap <= wide || font_size <= 10. {
                break widths;
            }
            font_size -= 0.5;
        };
        let extra = (wide - 2. * gap - widths.iter().sum::<f32>()) / 3.;
        let mut left = x;
        for (index, title) in labels.into_iter().enumerate() {
            let unit = widths[index] + extra;
            let bounds = area(left, tabs_y, unit, s.row);
            left += unit + gap;
            if sized_button(
                &mut u,
                bounds,
                title,
                !busy && !transfer,
                category == index,
                Some(font_size),
            ) && category != index
            {
                self.force_list = false;
                ui.ctx()
                    .data_mut(|data| data.insert_temp(category_id, index));
                ui.ctx().request_repaint();
                self.clear_consent();
                self.catalog_page = 0;
                // A local-only or GitHub-only filter from another category can hide
                // every EDL update. Enter each category with its full list.
                self.filter = 0;
                self.pick = 0;
                return;
            }
        }
        let filter = area(x, tabs_y + s.row + row_gap, wide, s.row);
        // Reuse the source row to preserve paging space in the minimum window.
        let family_id = egui::Id::new(("kernel-family", testing));
        let mut family = ui
            .ctx()
            .data(|data| data.get_temp::<bool>(family_id))
            .unwrap_or_else(|| {
                rows.get(self.pick)
                    .is_some_and(|item| item.category == 2 && item.ksu)
            });
        let label_w = if category == 2 {
            let span = if s.small { 144. } else { 172. };
            let mut present = [false; 2];
            for item in rows
                .iter()
                .filter(|item| item.category == 2 && item.in_source(self.filter))
            {
                present[item.ksu as usize] = true;
            }
            let current = kernel_family(present, family);
            if current != family {
                self.clear_consent();
                self.catalog_page = 0;
            }
            family = current;
            ui.ctx()
                .data_mut(|data| data.insert_temp(family_id, current));
            for (ksu, title, start, width) in [
                (false, "Original", 0., span * 0.56 - gap),
                (true, "KSU", span * 0.56, span * 0.44 - gap),
            ] {
                if sized_button(
                    &mut u,
                    area(x + start, filter.top(), width, s.row),
                    title.into(),
                    !busy && !transfer && present[ksu as usize],
                    current == ksu,
                    Some(s.body),
                ) && current != ksu
                {
                    ui.ctx().data_mut(|data| data.insert_temp(family_id, ksu));
                    self.clear_consent();
                    self.catalog_page = 0;
                    ui.ctx().request_repaint();
                    return;
                }
            }
            span
        } else {
            let width = if s.small { 76. } else { 93. };
            line(
                &mut u,
                area(x, filter.top(), width, s.row),
                src,
                s.body,
                SOFT,
                false,
            );
            width
        };
        let mut sub = box_ui(
            &mut u,
            "filter",
            area(x + label_w, filter.top(), wide - label_w, s.row),
        );
        if busy || transfer {
            sub.disable();
        }
        let labels = [
            format!("{} · GitHub + ZIP", tr("전체")),
            local(
                lang,
                [
                    "GitHub 릴리스",
                    "GitHub Releases",
                    "GitHub リリース",
                    "GitHub 发布",
                    "GitHub 發行版",
                    "Bản phát hành GitHub",
                    "Релизы GitHub",
                ],
            )
            .to_owned(),
            tr("로컬 파일"),
            local(
                lang,
                [
                    "테스트 커널 · 로컬",
                    "Test kernel · Local",
                    "テストカーネル",
                    "测试内核",
                    "測試核心",
                    "Nhân thử nghiệm",
                    "Тестовое ядро",
                ],
            )
            .into(),
        ];
        let mut f = self.filter;
        egui::ComboBox::from_id_salt("catalog-source")
            .width(wide - label_w)
            .selected_text(&labels[f])
            .show_ui(&mut sub, |ui| {
                let count = if category == 2 {
                    labels.len()
                } else {
                    labels.len() - 1
                };
                for (i, l) in labels.iter().take(count).enumerate() {
                    ui.selectable_value(&mut f, i, l);
                }
            });
        if f != self.filter {
            self.filter = f;
            if f == 3 {
                if self.test_dir.is_empty() {
                    self.test_dir = self.dir.clone();
                }
                self.reload_tests();
                return;
            }
            self.clear_consent();
            self.pick = 0;
            self.catalog_page = 0;
            ui.ctx().request_repaint();
            return;
        }
        let top = filter.bottom() + if s.small { 5. } else { 10. };
        let mut visible: Vec<_> = rows
            .iter()
            .filter(|item| item.category == category)
            .filter(|item| category != 2 || item.ksu == family)
            .filter(|item| item.in_source(self.filter))
            .collect();
        if category==2 {
            visible.sort_by_key(|item| {
                let p = &cat[item.index];
                std::cmp::Reverse((crate::presentation::version(p).unwrap_or(0),
                                   kernel_edl::display_build(p).unwrap_or(0)))
            });
        }
        let available = inner.bottom() - top;
        let per_page = rows_per_page(available, s.row, visible.len());
        if stored_category.is_none() {
            self.catalog_page = visible
                .iter()
                .position(|item| item.index == self.pick)
                .map_or(0, |index| index / per_page);
        }
        let pages = visible.len().max(1).div_ceil(per_page);
        self.catalog_page = self.catalog_page.min(pages - 1);
        let footer = if pages > 1 { s.row + 3. } else { 0. };
        if pages > 1 {
            let py = inner.bottom() - s.row;
            if button(
                &mut u,
                area(x, py, 38., s.row),
                "<".into(),
                !busy && !transfer && self.catalog_page > 0,
                false,
            ) {
                self.catalog_page -= 1;
                self.clear_consent();
            }
            if button(
                &mut u,
                area(inner.right() - 38., py, 38., s.row),
                ">".into(),
                !busy && !transfer && self.catalog_page + 1 < pages,
                false,
            ) {
                self.catalog_page += 1;
                self.clear_consent();
            }
            line(
                &mut u,
                area(x + 43., py, wide - 86., s.row),
                &format!("{}/{}", self.catalog_page + 1, pages),
                s.body,
                SOFT,
                false,
            );
        }
        let visible: Vec<_> = visible
            .into_iter()
            .skip(self.catalog_page * per_page)
            .take(per_page)
            .collect();
        if !busy && !transfer && !visible.iter().any(|item| item.index == self.pick) {
            if let Some(first) = visible.first() {
                self.clear_consent();
                self.pick = first.index;
            }
        }
        let item_h = ((inner.bottom() - footer - top) / visible.len().max(1) as f32)
            .min(if s.small { 43. } else { 66. });
        if visible.is_empty() {
            let mut hint = box_ui(&mut u, "empty", area(x, top, wide, inner.bottom() - top));
            let msg = if testing {
                local(
                    lang,
                    [
                        "테스트 커널 목록과 분할 ZIP 파일이 필요합니다.",
                        "Select a folder containing the test kernel manifest and ZIP parts.",
                        "テストカーネルの一覧と分割 ZIP があるフォルダーを選択してください。",
                        "请选择包含测试内核清单和 ZIP 分卷的文件夹。",
                        "請選擇包含測試核心清單與 ZIP 分卷的資料夾。",
                        "Chọn thư mục chứa danh sách nhân thử nghiệm và các phần ZIP.",
                        "Выберите папку со списком тестовых ядер и частями ZIP.",
                    ],
                )
            } else if self.filter == 2 {
                "해당 ZIP을 폴더에 넣거나 GitHub 목록을 새로고침하세요."
            } else if self.feed.is_some() {
                "조회 중"
            } else if self.remote.is_none() {
                "조회 실패"
            } else {
                "게시된 호환 패키지가 없습니다."
            };
            hint.colored_label(SOFT, tr(msg));
        }
        let has = visible.iter().any(|item| item.index == self.pick);
        if !has && !busy && !transfer {
            self.clear_consent();
            if let Some(first) = visible.first() {
                self.pick = first.index;
            }
        }
        for (j, item) in visible.iter().enumerate() {
            let b = area(x, top + j as f32 * item_h, wide, item_h - 1.);
            let selected = item.index == self.pick;
            let response = u.interact(b, u.id().with(("package", item.index)), Sense::click());
            let fill = if selected {
                ACTIVE
            } else if !busy && response.hovered() {
                Color32::from_rgb(44, 45, 52)
            } else {
                TILE
            };
            u.painter().rect(
                b,
                4.,
                fill,
                Stroke::new(1_f32, if selected { PRIMARY } else { EDGE }),
                StrokeKind::Inside,
            );
            let offset = if s.small { 13. } else { 19. };
            let center = pos2(x + offset, b.center().y);
            let marker = if item.cached || item.remote || selected {
                TEXT
            } else {
                SOFT
            };
            u.painter().circle_stroke(
                center,
                if s.small { 5. } else { 7. },
                Stroke::new(1.4_f32, marker),
            );
            if selected {
                u.painter()
                    .circle_filled(center, if s.small { 2.4 } else { 3. }, TEXT);
            }
            let base = x + offset * 2.;
            let label = if item_h >= 38. {
                b.top() + b.height() * 0.29
            } else {
                b.center().y
            };
            let meta = if selected {
                Color32::from_rgb(220, 224, 255)
            } else {
                SOFT
            };
            let right = b.right() - s.pad * 0.65;
            let reserve_title = item.profile == "kernel_edl"
                || title_size(&u, item, right - base - 68., s.body) < s.body;
            let text_end = if reserve_title && item_h < 38. {
                right
            } else {
                let y = if reserve_title {
                    b.center().y + b.height() * 0.23
                } else {
                    b.center().y
                };
                u.painter()
                    .text(
                        pos2(right, y),
                        Align2::RIGHT_CENTER,
                        size(item.bytes),
                        FontId::proportional(s.body - 1.),
                        meta,
                    )
                    .left()
            };
            let width = (if reserve_title { right } else { text_end }) - base - 5.;
            let heading = title_size(&u, item, width, s.body);
            line(
                &mut u,
                area(base, label - 10., width, 20.),
                &item.title,
                heading,
                if selected { TEXT } else { marker },
                true,
            );
            if item_h >= 38. {
                line(
                    &mut u,
                    area(
                        base,
                        b.center().y - 1.,
                        text_end - base - 4.,
                        b.height() / 2.,
                    ),
                    item.name,
                    s.body - 2.,
                    meta,
                    false,
                );
            }
            if !busy && !transfer && response.clicked() {
                self.clear_consent();
                self.history
                    .push(if testing { "TEST" } else { "GitHub" }, item.name);
                self.pick = item.index;
                self.tab = 0;
            }
            let tag = self
                .remote
                .as_ref()
                .filter(|_| !testing)
                .and_then(|r| r.get(item.name))
                .map_or_else(|| tr(item.source), Clone::clone);
            response.on_hover_text(format!("{}\n{}\n{}", item.title, item.name, tag));
        }
        let Some(item) = rows.get(self.pick).filter(|item| {
            item.category == category
                && (busy || visible.iter().any(|shown| shown.index == item.index))
        }) else {
            let mut pane = box_ui(ui, "empty-detail", right.shrink(s.pad));
            if testing {
                pane.heading(format!("TB371FC · {}", labels[3]));
                pane.label("tb371fc-flash-v1.json + ZIP.001");
                pane.label(tr(
                    "목록과 ZIP 조각이 있는 폴더 경로를 붙여넣고 새로고침하세요.",
                ));
                pane.add_enabled(!busy, egui::TextEdit::singleline(&mut self.test_dir));
                if pane
                    .add_enabled(!busy, Button::new(tr("새로고침")))
                    .clicked()
                {
                    self.reload_tests();
                }
                if !self.test_error.is_empty() {
                    pane.colored_label(
                        WARN,
                        local(
                            lang,
                            [
                                "테스트 커널 목록을 불러오지 못했습니다.",
                                "Could not load the test kernel list.",
                                "テストカーネル一覧を読み込めませんでした。",
                                "无法加载测试内核列表。",
                                "無法載入測試核心清單。",
                                "Không thể tải danh sách nhân thử nghiệm.",
                                "Не удалось загрузить список тестовых ядер.",
                            ],
                        ),
                    )
                    .on_hover_text(&self.test_error);
                }
                return;
            }
            pane.label(tr(if self.feed.is_some() {
                "조회 중"
            } else if self.remote.is_none() {
                "조회 실패"
            } else {
                "게시된 호환 패키지가 없습니다."
            }));
            return;
        };
        let mut detail = box_ui(ui, "detail", right.shrink(s.pad));
        let b = detail.max_rect();
        let x = b.left();
        let y = b.top();
        let w = b.width();
        let title_h = if s.small { 19. } else { 28. };
        let heading = title_size(&detail, item, w, s.title);
        line(
            &mut detail,
            area(x, y, w, title_h),
            &item.title,
            heading,
            TEXT,
            true,
        );
        let sub_h = if s.small { 17. } else { 22. };
        line(
            &mut detail,
            area(x, y + title_h, w, sub_h),
            item.name,
            s.body - 1.,
            SOFT,
            false,
        );
        let y = y + title_h + sub_h + if s.small { 4. } else { 11. };
        let srcval = if std::env::args().any(|a| matches!(a.as_str(), "--preview" | "--ui-smoke")) {
            tr("GitHub · 오프라인 미리보기")
        } else if item.source == "GitHub" {
            self.remote
                .as_ref()
                .and_then(|map| map.get(item.name))
                .map(|tag| format!("GitHub · {tag}"))
                .unwrap_or_else(|| "GitHub".into())
        } else {
            tr(item.source)
        };
        let sz = local(
            lang,
            [
                "크기",
                "Size",
                "容量",
                "大小",
                "大小",
                "Dung lượng",
                "Размер",
            ],
        );
        let target = local(
            lang,
            [
                "대상",
                "Target",
                "対象",
                "机型",
                "型號",
                "Thiết bị",
                "Модель",
            ],
        );
        let key = if s.small { 77. } else { 99. };
        let row_h = if s.small { 17. } else { 23. };
        let job = self.download.view();
        if let Some(v) = job {
            download_view::stats(
                &mut detail,
                area(x, y, w, row_h * if s.small { 2. } else { 3. }),
                s,
                v,
                lang,
            );
        } else {
            let mut pair = |y, key_name: &str, val: String| {
                line(
                    &mut detail,
                    area(x, y, key - 3., row_h),
                    key_name,
                    s.body - 0.5,
                    SOFT,
                    false,
                );
                line(
                    &mut detail,
                    area(x + key, y, w - key, row_h),
                    val,
                    s.body - 0.5,
                    TEXT,
                    false,
                );
            };
            pair(y, src, srcval);
            if s.small {
                pair(y + row_h, sz, format!("{}   ·   TB371FC", size(item.bytes)))
            } else {
                pair(y + row_h, sz, size(item.bytes));
                pair(y + row_h * 2., target, "TB371FC".into());
            }
        }
        let path_y = y + row_h * if s.small { 2. } else { 3. } + if s.small { 4. } else { 9. };
        line(
            &mut detail,
            area(x, path_y, key - 3., s.row),
            if s.small && lang == 6 {
                "Папка".into()
            } else if s.small && lang == 1 {
                "Folder".into()
            } else {
                tr("저장 폴더")
            },
            s.body - 0.5,
            SOFT,
            false,
        );
        let mut path_ui = box_ui(&mut detail, "dir", area(x + key, path_y, w - key, s.row));
        if busy {
            path_ui.disable()
        }
        let folder = if testing {
            &mut self.test_dir
        } else {
            &mut self.dir
        };
        if path_ui
            .add_sized(
                [w - key, s.row],
                egui::TextEdit::singleline(folder).vertical_align(Align::Center),
            )
            .on_hover_text(folder.as_str())
            .changed()
        {
            self.clear_consent();
            if testing {
                self.test_items.clear();
                self.test_error.clear();
                return;
            }
        }
        let action = source_action(item.source);
        let manual_9008 = !flash_session::requires_adb(&item.profile);
        let (driver_reason, driver_tip, install_button) = match self.driver {
            Some(edl::Driver::Ready) => (None, None, None),
            Some(edl::Driver::Missing) => (
                Some("설치 필요"),
                Some(edl::INSTALL),
                Some("9008 드라이버 설치"),
            ),
            Some(edl::Driver::Problem) => (
                Some("포트 오류"),
                Some(edl::REPAIR),
                Some("9008 드라이버 재설치"),
            ),
            Some(edl::Driver::Unknown) => (
                Some(edl::Driver::Unknown.message()),
                Some(
                    self.state
                        .as_ref()
                        .and_then(|s| s[2].as_ref().err())
                        .map(String::as_str)
                        .unwrap_or("상단에서 9008 드라이버 상태를 확인하세요."),
                ),
                None,
            ),
            None => (
                Some("9008 드라이버 조회 중"),
                Some("상단에서 9008 드라이버 상태를 확인하세요."),
                None,
            ),
        };
        let driver_status = driver_reason.map(|reason| {
            let reason = tr(reason);
            if let Some(button) = install_button {
                format!("{reason} · {}", tr(button))
            } else {
                reason
            }
        });
        let actions = b.bottom() - s.row;
        let progress_h = if s.small { 5. } else { 9. };
        let progress = actions - progress_h - s.gap;
        let status_y = progress - if s.small { 21. } else { 31. };
        let warning_y = path_y + s.row + if s.small { 4. } else { 11. };
        let mut instructions = box_ui(
            &mut detail,
            "warning",
            area(x, warning_y, w, status_y - warning_y - 1.),
        );
        let message = tr(warning(item.category, &item.profile));
        let mut warning_size = s.body - 0.5;
        while warning_size > 10.5
            && instructions
                .painter()
                .layout(message.clone(), FontId::proportional(warning_size), WARN, w)
                .size()
                .y
                > instructions.available_height()
        {
            warning_size -= 0.5;
        }
        instructions
            .label(RichText::new(&message).size(warning_size).color(WARN))
            .on_hover_text(&message);
        if instructions.available_height() > if s.small { 45. } else { 55. } {
            let tip = if job.is_some() {
                Some(local(
                    lang,
                    [
                        "다운로드를 중단해도 다음에 같은 폴더에서 이어받을 수 있습니다.",
                        "Stop now and resume in the same folder later.",
                        "中止後は同じフォルダーで再開できます。",
                        "停止后可在同一文件夹内继续下载。",
                        "停止後可在同一資料夾中繼續下載。",
                        "Có thể tải tiếp trong cùng thư mục sau khi dừng.",
                        "После остановки продолжите загрузку в ту же папку.",
                    ],
                ))
            } else if let Some(tip) = driver_tip {
                Some(tip)
            } else if action.is_none() {
                Some("해당 ZIP을 폴더에 넣거나 GitHub 목록을 새로고침하세요.")
            } else if item.profile == "stock_kernel" {
                Some("TB371FC의 활성 슬롯이 A인지 직접 확인하세요. 설치 기반이 다르면 부팅되지 않을 수 있습니다.")
            } else if manual_9008 {
                Some("USB 디버깅을 승인하거나, 압축 해제 후 안내에 따라 9008 모드로 연결하세요.")
            } else {
                None
            };
            if let Some(tip) = tip {
                instructions.label(RichText::new(tr(tip)).size(s.body - 1.).color(SOFT));
            }
        }
        let mut amount = 0.;
        let status = if let Some(v) = job {
            amount = v.ratio();
            download_view::label(v, lang)
        } else if busy {
            amount = self.progress.clamp(0., 1.);
            tr(&self.status)
        } else if let Some(status) = &driver_status {
            status.clone()
        } else {
            tr("작업 대기 중")
        };
        line(
            &mut detail,
            area(x, status_y, w - 54., progress - status_y),
            status,
            s.body - 0.5,
            if busy && self.progress < 0. {
                ERROR
            } else if !busy && driver_status.is_some() {
                WARN
            } else {
                TEXT
            },
            true,
        );
        detail.painter().text(
            pos2(b.right(), (status_y + progress) / 2.),
            Align2::RIGHT_CENTER,
            if let Some(v) = job {
                v.percent().map_or_else(|| "—".into(), |p| format!("{p}%"))
            } else if busy {
                format!("{:.0}%", amount * 100.)
            } else {
                "—".to_owned()
            },
            FontId::proportional(s.body),
            SOFT,
        );
        let stripe = area(x, progress, w, progress_h);
        detail.painter().rect_filled(stripe, 3., EDGE);
        if amount > 0. {
            detail
                .painter()
                .rect_filled(area(x, progress, w * amount, progress_h), 3., ACCENT);
        }
        let left = (w - 6.) * 0.51;
        let usable = review_available(item.source, busy, transfer);
        if let Some(v) = job {
            download_view::stop(self, &mut detail, area(x, actions, left, s.row), v, lang)
        } else if button(
            &mut detail,
            area(x, actions, left, s.row),
            tr(action.unwrap_or("다운로드 및 검증")),
            usable,
            false,
        ) {
            self.start(0)
        }
        if button(
            &mut detail,
            area(x + left + 6., actions, w - left - 6., s.row),
            tr("EDL 플래싱 시작"),
            flash_available(usable, self.driver),
            true,
        ) {
            self.clear_consent();
            self.review = true;
            if matches!(item.profile.as_str(),"kernel_edl"|"stock_kernel") && !std::env::args().any(|s|matches!(s.as_str(),"--preview"|"--ui-smoke")){
                self.base_hint=Some(crate::base_hint::Probe::start());
            }
        }
        if self.review {
            if driver_reason.is_some() {
                self.ack = false;
                self.confirm.clear();
            }
            let mut dismiss = false;
            let mut perform = false;
            let result = egui::Modal::new(egui::Id::new("confirm-edl")).show(ui.ctx(), |ui| {
                s.tune(ui);
                ui.set_width(515.);
                ui.spacing_mut().item_spacing.y = 8.;
                ui.heading(&item.title);
                ui.label(item.name);
                ui.colored_label(WARN, tr(warning(item.category, &item.profile)));
                if let Some(status) = &driver_status {
                    ui.colored_label(WARN, status);
                    ui.label(tr("드라이버가 준비되면 다시 동의하고 확인하세요."));
                } else if manual_9008 {
                    ui.label(tr(
                        "USB 디버깅을 승인하거나, 압축 해제 후 안내에 따라 9008 모드로 연결하세요.",
                    ));
                    ui.colored_label(WARN, tr(
                        "수동 9008에서는 모델을 자동 확인할 수 없습니다. 다른 기기를 분리하고 TB371FC인지 확인하세요.",
                    ));
                }
                let mut base_ready = true;
                if matches!(item.profile.as_str(), "kernel_edl" | "stock_kernel") {
                    let mut bases = if item.profile == "kernel_edl" {
                        kernel_edl::available(&cat[item.index]).collect::<Vec<_>>()
                    } else {
                        stock_kernel::bases(&cat[item.index])
                    };
                    bases.sort_unstable();
                    bases.dedup();
                    let previous = self.kernel_base.clone();
                    self.kernel_base = selected_base(&bases, previous.as_deref()).map(str::to_owned);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("설치 기반"));
                        match bases.as_slice() {
                            [] => { ui.colored_label(WARN, tr("호환되는 커널을 찾지 못했습니다.")); }
                            [only] => { ui.strong(*only); }
                            _ => {
                                egui::ComboBox::from_id_salt("kernel-installation-base")
                                    .selected_text(self.kernel_base.as_deref().map(base_label).map(str::to_owned).unwrap_or_else(|| tr("설치 기반 선택")))
                                    .show_ui(ui, |ui| {
                                        for &base in &bases {
                                            ui.selectable_value(&mut self.kernel_base, Some(base.to_owned()), base_label(base));
                                        }
                                    });
                            }
                        }
                    });
                    if let Some(probe)=&mut self.base_hint {
                        ui.label(probe.text(lang));
                    }
                    base_ready = self.kernel_base.is_some();
                    if previous != self.kernel_base || !base_ready {
                        self.ack = false;
                    }
                    ui.colored_label(WARN, tr("TB371FC의 활성 슬롯이 A인지 직접 확인하세요. 설치 기반이 다르면 부팅되지 않을 수 있습니다."));
                }
                ui.separator();
                ui.add_enabled_ui(driver_reason.is_none() && base_ready, |ui| {
                    ui.checkbox(&mut self.ack, tr(controls::CONSENT));
                });
                ui.horizontal(|ui| {
                    dismiss = ui.button(tr("닫기")).clicked();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ready = base_ready && can_confirm(usable, self.driver, self.ack);
                        perform = ui
                            .add_enabled(
                                ready,
                                Button::new(tr("EDL 플래싱 시작")).min_size(vec2(194., s.row)),
                            )
                            .clicked();
                    });
                });
            });
            if dismiss || result.should_close() {
                self.clear_consent();
            } else if perform {
                self.review = false;
                self.start(1)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn select_available_kernel_family_for_current_source() {
        for current in [false, true] {
            assert!(!kernel_family([true, false], current));
            assert!(kernel_family([false, true], current));
            assert_eq!(kernel_family([true, true], current), current);
            assert_eq!(kernel_family([false, false], current), current);
        }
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
        for source in [
            "로컬 ZIP",
            "분할 파일",
            "GitHub",
            "조회 중",
            "조회 실패",
            "미게시",
            "",
        ] {
            for bits in 0..8 {
                let (busy, transfer, acknowledged) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
                let allowed = review_available(source, busy, transfer);
                let expect = bits == 4 && matches!(source, "로컬 ZIP" | "분할 파일" | "GitHub");
                for driver in [
                    Some(edl::Driver::Ready),
                    Some(edl::Driver::Missing),
                    Some(edl::Driver::Problem),
                    Some(edl::Driver::Unknown),
                    None,
                ] {
                    let ready = driver == Some(edl::Driver::Ready);
                    assert_eq!(flash_available(allowed, driver), allowed && ready);
                    assert_eq!(can_confirm(allowed, driver, acknowledged), expect && ready);
                }
            }
        }
    }
    #[test]
    fn minimum_window_has_space_for_tabs_rows_and_paging() {
        let s = Scale::new(area(0., 0., 800., 424.));
        assert!(s.small);
        let controls = 3. * s.row + 2. * 3. + 5.;
        let log = log_view::rows_height(s) + 29.;
        let available = 424. - 31. - 29. - log - 4. * s.gap - 2. * s.pad - controls;
        let per_page = rows_per_page(available, s.row, 18);
        assert!(per_page >= 4);
        assert!(per_page as f32 * s.row + s.row + 3. <= available);
        assert_eq!(
            rows_per_page(available, s.row, 1),
            (available / s.row).floor() as usize
        );
        assert!(rows_per_page(available, s.row, 0) > 0);
    }
    #[test]
    fn catalog_readiness() {
        assert!(!catalog().is_empty());
        for src in ["로컬 ZIP", "분할 파일", "GitHub"] {
            assert!(source_action(src).is_some());
        }
        for src in ["조회 중", "조회 실패", "미게시", ""] {
            assert!(source_action(src).is_none());
        }
        for p in &catalog() {
            assert!(!warning(package_category(p), kind(p)).is_empty())
        }
    }
}
