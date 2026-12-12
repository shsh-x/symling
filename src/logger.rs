use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

static LOG_PATH: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

/// Initializes the file logger to write `symling.log` next to `db_path`.
pub fn init(db_path: &Path) {
    let log_path = db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.join("symling.log"))
        .unwrap_or_else(|| PathBuf::from("symling.log"));

    if let Some(parent) = log_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let cell = LOG_PATH.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = cell.lock() {
        *guard = Some(log_path);
    }
}

pub fn info(msg: &str) {
    write_line("INFO", msg);
}

pub fn warn(msg: &str) {
    write_line("WARN", msg);
}

pub fn error(msg: &str) {
    write_line("ERROR", msg);
}

fn write_line(level: &str, msg: &str) {
    let Some(cell) = LOG_PATH.get() else {
        return;
    };
    let Ok(guard) = cell.lock() else {
        return;
    };
    let Some(ref path) = *guard else {
        return;
    };

    write_line_to_path(path, level, msg);
}

pub(crate) fn write_line_to_path(path: &Path, level: &str, msg: &str) {
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() >= MAX_LOG_BYTES {
            let backup = path.with_extension("log.1");
            if fs::rename(path, &backup).is_err() {
                let _ = OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .open(path);
            }
        }
    }

    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };

    let ts = format_utc_timestamp();
    let _ = writeln!(file, "{ts} [{level}] {msg}");
}

fn format_utc_timestamp() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = dur.as_secs() as i64;
    let millis = dur.subsec_millis();

    let days = total_secs.div_euclid(86_400);
    let secs = total_secs.rem_euclid(86_400);
    let hour = secs / 3_600;
    let min = (secs % 3_600) / 60;
    let sec = secs % 60;
    let (year, month, day) = civil_from_days(days);

    format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02}.{millis:03}")
}

/// Howard Hinnant's civil-from-days algorithm (epoch 1970-01-01).
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

#[cfg(test)]
#[path = "logger_tests.rs"]
mod tests;
