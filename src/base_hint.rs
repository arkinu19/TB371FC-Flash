//! Read-only hint for existing devices. Never authorize or route a write from this.
use super::*;
fn device(mounts: &str) -> Option<&str> {
    let mut hits = mounts.lines().filter_map(|line| {
        let mut f = line.split_whitespace();
        let path = f.next()?;
        if f.next()? != "/vendor" {
            return None;
        }
        Some(path)
    });
    let node = hits.next()?.strip_prefix("/dev/block/")?;
    let number = node.strip_prefix("dm-")?;
    (hits.next().is_none()
        && (1..=5).contains(&number.len())
        && number.bytes().all(|c| c.is_ascii_digit()))
    .then_some(node)
}
fn candidates(sectors: &str) -> Option<String> {
    let size = sectors.trim().parse::<u64>().ok()?;
    let data = profile::compatibility("vendor-bases.json");
    let bases = data[size.to_string()].as_array()?;
    let labels: Vec<_> = bases.iter().filter_map(Value::as_str).collect();
    if labels.len() != bases.len()
        || !(1..=10).contains(&labels.len())
        || !labels.iter().all(|s| {
            (1..=16).contains(&s.len())
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
        })
    {
        return None;
    }
    Some(labels.join(" / "))
}
fn read() -> Option<String> {
    let id = flash_session::require_adb()
        .inspect_err(|_| diagnostics::event("vendor_probe=no_adb"))
        .ok()?;
    let shell = |cmdline: &str| flash_session::adb(&["-s", &id, "shell", cmdline]).ok();
    if !shell("getprop ro.product.vendor.device")?.eq_ignore_ascii_case("TB371FC") {
        return None;
    }
    let mounts = shell("grep ' /vendor ' /proc/mounts")?;
    let node = device(&mounts)?;
    let size = shell(&format!("cat /sys/class/block/{node}/size"))?;
    if flash_session::require_adb().ok()? != id {
        return None;
    }
    candidates(&size)
}
pub struct Probe {
    rx: Receiver<Option<String>>,
    done: bool,
    value: Option<String>,
}
impl Probe {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(read());
        });
        Self {
            rx,
            done: false,
            value: None,
        }
    }
    pub fn value(&self) -> Option<&str> {
        self.value.as_deref()
    }
    pub fn done(&self) -> bool {
        self.done
    }
    pub fn text(&mut self, lang: usize) -> String {
        if !self.done {
            match self.rx.try_recv() {
                Ok(value) => {
                    self.value = value;
                    self.done = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.done = true,
                Err(_) => {
                    return [
                        "기반 확인 중…",
                        "Checking base…",
                        "ベースを確認中…",
                        "正在检测基底…",
                        "正在偵測基底…",
                        "Đang kiểm tra nền…",
                        "Проверка базы…",
                    ][lang]
                        .into()
                }
            }
        }
        if let Some(group) = self.value.as_deref() {
            let msg = [
                "설치 기반 후보",
                "Possible bases",
                "ベース候補",
                "可能的基底",
                "可能的基底",
                "Nền có thể dùng",
                "Возможные базы",
            ][lang];
            format!("{msg} · {group}")
        } else {
            [
                "기반 감지 불가 · 설치 이력을 확인하세요.",
                "Base unavailable. Check your install history.",
                "検出不可。導入履歴を確認してください。",
                "无法检测，请确认安装记录。",
                "無法偵測，請確認安裝記錄。",
                "Không xác định được. Kiểm tra lịch sử cài đặt.",
                "База не определена. Проверьте историю установки.",
            ][lang]
                .into()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_vendor_layouts() {
        assert_eq!(device("/dev/block/dm-4 /vendor ext4 ro"), Some("dm-4"));
        assert_eq!(device("/dev/block/dm-4;x /vendor ext4 ro"), None);
        assert_eq!(device("/dev/block/dm-4 /vendor_dlkm ext4 ro"), None);
        assert_eq!(candidates("1966080").as_deref(), Some("r93 / r10"));
        assert_eq!(candidates("1546016").as_deref(), Some("r5 / r43 / r7"));
        assert!(candidates("0").is_none());
    }
    #[test]
    #[ignore = "requires a single authorized TB371FC; read-only"]
    fn live_vendor_hint() {
        assert!(std::env::var_os("TB371FC_QA_READ_ONLY_USB").is_some());
        println!("Candidates: {}", read().unwrap());
    }
}
