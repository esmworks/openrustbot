//! Settings › General's check of the server's own data, for a manager: turns left running, cards left waiting,
//! folders left behind, the database and the free disk space, with a repair for those that have one. It runs when
//! asked, never on its own: counting folders and reading the database take a while on a big server.

use crate::panels::Loaded;
use crate::settings::item;
use crate::text::t;
use crate::Host;
use protocol::{DoctorCheck, DoctorStatus};
use rune::El;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

#[derive(Default)]
pub struct Doctor {
    /// Once a manager asked for it.
    report: Option<protocol::DoctorReport>,
    busy: bool,
    /// Why the last check did not come back (an older server has none).
    error: Option<String>,
}

impl Doctor {
    /// As the settings open: the last report is old, but a check that still runs is still waited for.
    pub(crate) fn forget(&mut self) {
        (self.report, self.error) = (None, None);
    }

    pub(crate) fn loaded(&mut self, report: Result<protocol::DoctorReport, String>) {
        self.busy = false;
        match report {
            Ok(r) => (self.report, self.error) = (Some(r), None),
            Err(why) => self.error = Some(why),
        }
    }
}

fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    let mut v = bytes as f64 / 1024.0;
    let mut unit = UNITS[0];
    for u in &UNITS[1..] {
        if v < 1024.0 {
            break;
        }
        v /= 1024.0;
        unit = u;
    }
    format!("{v:.1} {unit}")
}

fn words(c: &DoctorCheck) -> (String, String) {
    let n = c.count.to_string();
    let bytes = c.bytes.map(size).unwrap_or_default();
    match c.id.as_str() {
        "stuck_turns" => (t!("doctor_turns").into(), if c.count == 0 { t!("doctor_turns_ok").into() } else { t!("doctor_turns_found", count = n) }),
        "stale_cards" => (t!("doctor_cards").into(), if c.count == 0 { t!("doctor_cards_ok").into() } else { t!("doctor_cards_found", count = n) }),
        "stray_folders" => (t!("doctor_folders").into(), if c.count == 0 { t!("doctor_folders_ok").into() } else { t!("doctor_folders_found", count = n, size = bytes) }),
        "refused_events" => (t!("doctor_events").into(), if c.count == 0 { t!("doctor_events_ok").into() } else { t!("doctor_events_found", count = n) }),
        "database" => (t!("doctor_database").into(), if c.status == DoctorStatus::Ok { t!("doctor_database_ok").into() } else { t!("doctor_database_bad").into() }),
        "disk" => (
            t!("doctor_disk").into(),
            match (c.status, c.bytes) {
                (_, None) => t!("doctor_disk_unknown").into(),
                (DoctorStatus::Ok, Some(_)) => t!("doctor_disk_ok", size = bytes),
                (_, Some(_)) => t!("doctor_disk_low", size = bytes),
            },
        ),
        other => (other.to_owned(), String::new()),
    }
}

pub(crate) fn card(s: &Host, p: &Pal) -> Option<El> {
    if !s.manages() {
        return None;
    }
    let busy = s.settings.doctor.busy;
    let check = button(p, "doctor-check", if busy { t!("doctor_checking") } else { t!("doctor_check") }, Variant::Neutral, None, !busy).on_press(|s: &mut Host| s.run_doctor(None));
    let mut rows = vec![item(p, "doctor-run", None, t!("doctor_run"), s.settings.doctor.error.as_ref().map(|why| t!("doctor_failed", why = why)), vec![check])];
    if let Some(report) = &s.settings.doctor.report {
        for c in &report.checks {
            let (title, hint) = words(c);
            let controls = if c.repairable {
                let id = c.id.clone();
                vec![button(p, &format!("doctor-repair-{}", c.id), t!("doctor_repair"), Variant::Ghost, None, !busy).on_press(move |s: &mut Host| s.run_doctor(Some(id.clone())))]
            } else {
                vec![]
            };
            rows.push(item(p, &format!("doctor-{}", c.id), None, title, Some(hint), controls));
        }
        if let Some(to) = &report.moved_to {
            rows.push(item(p, "doctor-moved", None, t!("doctor_moved"), Some(to.clone()), vec![]));
        }
    }
    Some(crate::settings::card(p, "doctor", Some(t!("doctor_title")), Some(t!("doctor_hint").into()), rows))
}

impl Host {
    /// Checks again, after repairing `repair` when given.
    fn run_doctor(&mut self, repair: Option<String>) {
        self.settings.doctor.busy = true;
        let api = self.api.clone();
        self.job(async move {
            let report = match repair {
                Some(id) => api.doctor_repair(vec![id]).await,
                None => api.doctor().await,
            };
            Ok(Loaded::Doctor(report.map_err(|e| format!("{e:#}"))))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::Doctor;

    #[test]
    fn a_check_that_runs_is_still_waited_for_when_the_settings_open_again() {
        let mut d = Doctor { report: Some(Default::default()), busy: true, error: Some("x".into()) };
        d.forget();
        assert!(d.busy && d.report.is_none() && d.error.is_none());
        d.loaded(Ok(Default::default()));
        assert!(!d.busy && d.report.is_some());
    }
}
