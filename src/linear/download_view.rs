use super::*;
use crate::download::{Stage, View};

pub(super) fn label(v: View, lang: usize) -> String {
    let state = match v.stage {
        Stage::Receiving => [
            "다운로드 중",
            "Downloading",
            "取得中",
            "下载中",
            "下載中",
            "Đang tải",
            "Загрузка",
        ],
        Stage::Stopping => [
            "중단 중",
            "Stopping",
            "中止中",
            "停止中",
            "停止中",
            "Đang dừng",
            "Остановка",
        ],
        Stage::Checking => [
            "검증·병합 중",
            "Verifying",
            "検証中",
            "正在校验",
            "正在驗證",
            "Xác minh",
            "Проверка",
        ],
    }[lang.min(6)];
    format!(
        "{}{}  ·  {}/{}",
        if v.preview { "QA  ·  " } else { "" },
        state,
        v.part.index,
        v.part.count
    )
}
pub(super) fn stop(app: &App, ui: &mut Ui, r: Rect, v: View, lang: usize) {
    let allowed = v.stage == Stage::Receiving;
    let text = if allowed {
        [
            "다운로드 중단",
            "Stop download",
            "ダウンロード中止",
            "停止下载",
            "停止下載",
            "Dừng tải",
            "Остановить",
        ][lang.min(6)]
        .to_owned()
    } else if v.stage == Stage::Checking {
        "SHA-256".into()
    } else {
        "…".into()
    };
    if button(ui, r, text, allowed, false) {
        // May have just advanced to verification: atomically re-check in Job.
        app.download.stop();
    }
}
pub(super) fn stats(ui: &mut Ui, r: Rect, s: Scale, v: View, lang: usize) {
    let l = lang.min(6);
    let total = v.part.total;
    let units = if total >= G || (total == 0 && v.received >= G) {
        (G as f64, "GiB")
    } else {
        (1048576., "MiB")
    };
    let transferred = if total > 0 {
        format!(
            "{:.2} / {:.2} {}",
            v.received as f64 / units.0,
            total as f64 / units.0,
            units.1
        )
    } else {
        format!("{:.2} / — {}", v.received as f64 / units.0, units.1)
    };
    let pct = match v.percent() {
        Some(p) => {
            let left = 100 - p;
            let rest = [
                format!("{left}% 남음"),
                format!("{left}% left"),
                format!("残り {left}%"),
                format!("剩余 {left}%"),
                format!("剩餘 {left}%"),
                format!("Còn {left}%"),
                format!("Ост. {left}%"),
            ];
            format!("{p}%   ·   {}", rest[l])
        }
        None => "—".to_owned(),
    };
    let speed = match v.rate {
        Some(r) if r > 0. && r < 10485.76 => "< 0.01 MiB/s".into(),
        Some(r) => format!("{:.2} MiB/s", r / 1048576.),
        None => "— MiB/s".into(),
    };
    let eta = match v.seconds() {
        Some(n) if n < 3600 => format!("{:02}:{:02}", n / 60, n % 60),
        Some(n) if n < 360000 => format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60),
        Some(_) => "> 99 h".into(),
        None => "—".into(),
    };
    let eta = format!(
        "{}  {}",
        [
            "남은 시간",
            "ETA",
            "残り時間",
            "剩余时间",
            "剩餘時間",
            "Thời gian",
            "Осталось"
        ][l],
        eta
    );
    let size = if s.small { 12. } else { 14. };
    let h = r.height() / 2.;
    for (k, (left, right)) in [(transferred, pct), (speed, eta)].into_iter().enumerate() {
        let y = r.top() + k as f32 * h;
        let right_rect = ui.painter().text(
            pos2(r.right(), y + h * 0.5),
            Align2::RIGHT_CENTER,
            right,
            FontId::proportional(size),
            if k == 0 { ACCENT } else { TEXT },
        );
        line(
            ui,
            area(r.left(), y, right_rect.left() - r.left() - 5., h),
            left,
            size,
            if k == 0 { TEXT } else { OK },
            k != 0,
        );
    }
}
