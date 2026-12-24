use super::*;

impl App {
    pub(super) fn can_force49(&self) -> bool {
        self.worker.is_none()
            && self.download.view().is_none()
            && !self.review
            && self.link.is_none()
            && !self.manual_scan
    }
}
