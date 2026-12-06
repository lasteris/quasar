use anyhow::{Result, ensure};
use std::path::{Path, PathBuf};

pub fn find_agy() -> PathBuf {
    if let Some(path) = std::env::var_os("QUASAR_AGY") {
        return path.into();
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let path = PathBuf::from(profile).join("AppData/Local/agy/bin/agy.exe");
        if path.is_file() {
            return path;
        }
    }
    PathBuf::from(if cfg!(windows) { "agy.exe" } else { "agy" })
}

pub(crate) fn local_executable(program: &Path, cwd: &Path) -> PathBuf {
    if program.is_absolute() {
        return program.into();
    }
    if program.components().count() > 1 {
        return cwd.join(program);
    }
    let mut names = vec![program.to_path_buf()];
    if cfg!(windows) && program.extension().is_none() {
        names.push(program.with_extension("exe"));
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&paths) {
            let directory = if directory.is_absolute() {
                directory
            } else {
                cwd.join(directory)
            };
            for name in &names {
                let candidate = directory.join(name);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    program.into()
}

pub fn validate_ssh_target(host: &str, cwd: &str, folders: &[String]) -> Result<()> {
    ensure!(
        !host.is_empty()
            && !host.starts_with('-')
            && host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-@".contains(&c)),
        "Укажите SSH alias или user@host без пробелов"
    );
    for path in std::iter::once(cwd).chain(folders.iter().map(String::as_str)) {
        ensure!(
            path.starts_with('/')
                && !path.contains('\0')
                && !path.contains('\n')
                && !path.contains('\r'),
            "Нужен абсолютный путь на сервере: {path}"
        );
    }
    Ok(())
}

pub fn ssh_base_options(connect_timeout: u32) -> Vec<String> {
    #[allow(unused_mut)]
    let mut args = vec![
        "-T".into(),
        "-o".into(),
        "BatchMode=yes".into(),
        "-o".into(),
        format!("ConnectTimeout={connect_timeout}"),
        "-o".into(),
        "ServerAliveInterval=5".into(),
        "-o".into(),
        "ServerAliveCountMax=2".into(),
        "-o".into(),
        "StrictHostKeyChecking=yes".into(),
    ];
    #[cfg(unix)]
    {
        args.extend([
            "-o".into(),
            "ControlMaster=auto".into(),
            "-o".into(),
            "ControlPersist=120".into(),
            "-o".into(),
            "ControlPath=~/.ssh/quasar-cm-%r@%h:%p".into(),
        ]);
    }
    args
}

pub fn ssh_arguments(host: &str, cwd: &str) -> Result<Vec<String>> {
    validate_ssh_target(host, cwd, &[])?;
    let quote = |s: &str| format!("'{}'", s.replace('\'', "'\"'\"'"));
    let script = format!(
        "cd {} && exec python3 -u -c {}",
        quote(cwd),
        quote(include_str!("remote.py"))
    );
    let mut args = ssh_base_options(15);
    args.push(host.into());
    args.push(format!("sh -lc {}", quote(&script)));
    Ok(args)
}
