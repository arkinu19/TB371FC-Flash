//! Read-only addition. No calls to legacy package, driver, or device operations.
use eframe::egui::{self, Color32};
use serde_json::Value;
use std::path::Path;
#[path = "stock_download.rs"]
pub(crate) mod transfer;

const ZIP: &str = "TB371FC_ZUI_16.0.474_Stock_Restore_EDL.zip";
const BYTES: u64 = 5_589_937_182;
const SUPPORT: &str =
    "https://support.lenovo.com/kr/ko/downloads/ds101291-rescue-and-smart-assistant-lmsa";

// Keep fallbacks for locally extended language files.
fn pick(lang: usize, words: [&'static str; 7]) -> &'static str {
    words.get(lang).copied().unwrap_or(words[1])
}

pub fn title(lang: usize) -> &'static str {
    pick(
        lang,
        [
            "플래싱",
            "Flashing",
            "書き込み",
            "刷机",
            "刷機",
            "Cài ROM",
            "Прошивка",
        ],
    )
}

pub fn show(
    ui: &mut egui::Ui,
    lang: usize,
    dir: &str,
    cat: &[Value],
    mint: Color32,
    muted: Color32,
) {
    ui.set_width(ui.available_width());
    ui.horizontal(|ui| {
        ui.colored_label(mint, "Lenovo  /  TB371FC");
        ui.heading(pick(
            lang,
            [
                "순정 복구 안내",
                "Stock recovery",
                "純正の復旧",
                "原厂恢复",
                "原廠復原",
                "Khôi phục gốc",
                "Восстановление системы",
            ],
        ));
    });
    ui.label(pick(
        lang,
        [
            "제조사 지원 페이지에서 모델 지원 여부를 확인하세요. 이 메뉴는 기기에 쓰지 않습니다.",
            "Check model eligibility with Lenovo. This page never writes to a device.",
            "対応機種をご確認ください。この画面から端末には書き込みません。",
            "请向联想确认机型支持情况。本页不会写入设备。",
            "請向聯想確認機型支援情況。本頁不會寫入裝置。",
            "Kiểm tra mẫu máy với Lenovo. Trang này không ghi vào thiết bị.",
            "Уточните поддержку модели у Lenovo. Здесь запись на устройство не выполняется.",
        ],
    ));
    ui.colored_label(Color32::from_rgb(255, 200, 127), pick(lang, [
        "복구 시 데이터가 삭제될 수 있습니다. 먼저 백업하세요. R9 OTA는 초기 설치용이 아닙니다.",
        "Back up before recovery. Data may be erased. R9 OTA is not a full installation.",
        "復旧前にバックアップしてください。データ消去の可能性があります。R9 OTA は初期導入用ではありません。",
        "恢复可能清除数据。请先备份。R9 OTA 不是完整安装包。",
        "復原可能清除資料。請先備份。R9 OTA 不是完整安裝包。",
        "Khôi phục có thể xoá dữ liệu. Hãy sao lưu trước. R9 OTA không phải bản cài đầy đủ.",
        "Сделайте резервную копию: данные могут быть удалены. R9 OTA — не полный образ."
    ]));
    ui.hyperlink_to("Lenovo Software Fix  /  support.lenovo.com", SUPPORT);
    ui.separator();
    ui.strong("ZUI 16.0.474  ·  ZIP  /  5,589,937,182 B");
    ui.label(ZIP);
    let hint = pick(
        lang,
        [
            "로컬 파일명·용량만 대조합니다. 무결성 또는 설치 가능 여부를 확인한 것은 아닙니다.",
            "Only local names and sizes are checked. Integrity and compatibility are not verified.",
            "ファイル名とサイズのみ照合。整合性と互換性は未確認です。",
            "仅核对本地名称和大小，未验证完整性或兼容性。",
            "僅核對本機名稱與大小，未驗證完整性或相容性。",
            "Chỉ so tên và kích thước. Chưa xác minh tính toàn vẹn hoặc tương thích.",
            "Проверяются только имена и размеры. Целостность и совместимость не подтверждены.",
        ],
    );
    ui.colored_label(muted, hint);
    let known = cat.iter().any(transfer::matches);
    if !known {
        ui.colored_label(Color32::LIGHT_RED, "ZUI  /  catalog.json  ≠  ZIP");
        return;
    }
    transfer::controls(ui, lang);
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(pick(
            lang,
            [
                "저장 폴더",
                "Folder",
                "フォルダー",
                "文件夹",
                "資料夾",
                "Thư mục",
                "Папка",
            ],
        ));
        ui.add(egui::Label::new(dir).truncate()).on_hover_text(dir);
    });
    // Avoid probing network shares or spinning up a slow volume on every repaint.
    let id = ui.id().with(("stock_file_sizes", dir));
    let check = pick(
        lang,
        [
            "파일 크기 확인",
            "Check sizes",
            "サイズを確認",
            "检查大小",
            "檢查大小",
            "Kiểm tra dung lượng",
            "Проверить размеры",
        ],
    );
    ui.horizontal(|ui| {
        if ui.button(check).clicked() {
            let matches = |name: &str, len: u64| {
                !dir.trim().is_empty()
                    && Path::new(dir)
                        .join(name)
                        .symlink_metadata()
                        .is_ok_and(|m| m.is_file() && m.len() == len)
            };
            let full = matches(ZIP, BYTES);
            let gi = 1u64 << 30;
            let count = (1..=6)
                .filter(|&i| {
                    matches(
                        &format!("{ZIP}.{i:03}"),
                        if i == 6 { BYTES - 5 * gi } else { gi },
                    )
                })
                .count();
            ui.data_mut(|d| {
                d.insert_temp(
                    id,
                    format!("ZIP: {}/1    ·    .001–.006: {count}/6", full as usize),
                )
            });
        }
        let summary = ui
            .data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| "ZIP: —/1    ·    .001–.006: —/6".into());
        ui.colored_label(muted, summary);
    });
}
