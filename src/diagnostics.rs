use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ROTATIONS: usize = 3;

static LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub fn logs_directory() -> PathBuf {
    if let Some(dir) = std::env::var_os("QUASAR_DATA_DIR") {
        let base = PathBuf::from(dir);
        return base
            .parent()
            .map(|p| p.join("logs"))
            .unwrap_or_else(|| base.join("logs"));
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Quasar")
        .join("logs")
}

pub fn log_file_path() -> PathBuf {
    logs_directory().join("quasar.log")
}

pub fn log_info(target: &str, message: &str) {
    write_record("INFO", target, message);
}

pub fn log_warn(target: &str, message: &str) {
    write_record("WARN", target, message);
}

pub fn log_error(target: &str, message: &str) {
    write_record("ERROR", target, message);
}

fn write_record(level: &str, target: &str, message: &str) {
    let lock = LOG_LOCK.get_or_init(|| Mutex::new(()));
    let Ok(_guard) = lock.lock() else {
        return;
    };
    let dir = logs_directory();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("quasar.log");
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() >= MAX_LOG_BYTES
    {
        rotate_logs(&dir);
    }
    let ts = crate::format::format_timestamp_full(crate::model::now());
    let clean = message.replace(['\r', '\n'], " ");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{ts}] [{level}] [{target}] {clean}");
    }
}

fn rotate_logs(dir: &Path) {
    for idx in (1..MAX_ROTATIONS).rev() {
        let from = dir.join(format!("quasar.log.{idx}"));
        let to = dir.join(format!("quasar.log.{}", idx + 1));
        if from.exists() {
            let _ = fs::rename(&from, &to);
        }
    }
    let active = dir.join("quasar.log");
    let first = dir.join("quasar.log.1");
    if active.exists() {
        let _ = fs::rename(&active, &first);
    }
}
