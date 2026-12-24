use super::*;
use quasar::format::{
    GitChangedFile, GitCommitEntry, GitStatus, parse_git_changed_files, parse_git_log_output,
    parse_git_numstat, parse_git_status_output,
};
use std::{
    path::Path,
    process::{Command, Stdio},
};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn background_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn background_command_with_stderr(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn posix_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn run_ssh_capture(host: &str, remote_cmd: &str) -> Option<String> {
    let mut args = quasar::cli::env::ssh_base_options(6);
    args.push(host.to_owned());
    args.push(remote_cmd.to_owned());
    background_command("ssh")
        .args(&args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
}

pub(super) fn open_logs_folder() {
    let dir = quasar::diagnostics::logs_directory();
    let _ = std::fs::create_dir_all(&dir);
    open_in_explorer(&dir.to_string_lossy());
}

pub(super) fn run_git_file_action(
    folder: &str,
    ssh_host: Option<&str>,
    action: &str,
    file_path: &str,
) -> std::result::Result<(), String> {
    if let Some(host) = ssh_host {
        let cmd = match action {
            "stage" => format!(
                "git -C {} add -- {}",
                posix_quote(folder),
                posix_quote(file_path)
            ),
            "unstage" => format!(
                "git -C {} reset HEAD -- {} 2>/dev/null || git -C {} rm --cached -- {}",
                posix_quote(folder),
                posix_quote(file_path),
                posix_quote(folder),
                posix_quote(file_path)
            ),
            "discard" => format!(
                "git -C {} checkout -- {}",
                posix_quote(folder),
                posix_quote(file_path)
            ),
            "discard_untracked" => format!(
                "git -C {} clean -f -- {}",
                posix_quote(folder),
                posix_quote(file_path)
            ),
            "stage_all" => format!("git -C {} add -A", posix_quote(folder)),
            "unstage_all" => format!("git -C {} reset HEAD", posix_quote(folder)),
            _ => return Err("Неизвестное действие git".into()),
        };
        let mut args = quasar::cli::env::ssh_base_options(10);
        args.push(host.to_owned());
        args.push(cmd);
        let out = background_command_with_stderr("ssh")
            .args(&args)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            Err(if err.is_empty() {
                "Ошибка выполнения команды git по SSH".into()
            } else {
                err
            })
        }
    } else {
        if action == "unstage" {
            let out = background_command_with_stderr("git")
                .args(["-C", folder, "reset", "HEAD", "--", file_path])
                .output()
                .map_err(|e| e.to_string())?;
            if out.status.success() {
                return Ok(());
            }
            // Fallback for unborn HEAD (initial commit not yet created)
            let fallback = background_command_with_stderr("git")
                .args(["-C", folder, "rm", "--cached", "--", file_path])
                .output()
                .map_err(|e| e.to_string())?;
            return if fallback.status.success() {
                Ok(())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
            };
        }
        let args: Vec<&str> = match action {
            "stage" => vec!["-C", folder, "add", "--", file_path],
            "discard" => vec!["-C", folder, "checkout", "--", file_path],
            "discard_untracked" => vec!["-C", folder, "clean", "-f", "--", file_path],
            "stage_all" => vec!["-C", folder, "add", "-A"],
            "unstage_all" => vec!["-C", folder, "reset", "HEAD"],
            _ => return Err("Неизвестное действие git".into()),
        };
        let out = background_command_with_stderr("git")
            .args(&args)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            Err(if err.is_empty() {
                "Ошибка выполнения команды git".into()
            } else {
                err
            })
        }
    }
}

pub(super) fn run_git_commit(
    folder: &str,
    ssh_host: Option<&str>,
    message: &str,
) -> std::result::Result<String, String> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err("Введите сообщение коммита".into());
    }
    if let Some(host) = ssh_host {
        let cmd = format!(
            "git -C {} commit -m {}",
            posix_quote(folder),
            posix_quote(trimmed)
        );
        let mut args = quasar::cli::env::ssh_base_options(15);
        args.push(host.to_owned());
        args.push(cmd);
        let out = background_command_with_stderr("ssh")
            .args(&args)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            let first_line = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("Коммит создан")
                .trim()
                .to_owned();
            Ok(first_line)
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            let out_msg = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            Err(if !err.is_empty() {
                err
            } else if !out_msg.is_empty() {
                out_msg
            } else {
                "Не удалось создать коммит".into()
            })
        }
    } else {
        let out = background_command_with_stderr("git")
            .args(["-C", folder, "commit", "-m", trimmed])
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            let first_line = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("Коммит создан")
                .trim()
                .to_owned();
            Ok(first_line)
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            let out_msg = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            Err(if !err.is_empty() {
                err
            } else if !out_msg.is_empty() {
                out_msg
            } else {
                "Не удалось создать коммит".into()
            })
        }
    }
}

pub(super) fn git_cache_key(ssh_host: Option<&str>, folder: &str) -> String {
    format!("{}|{folder}", ssh_host.unwrap_or("local"))
}

pub(super) fn open_in_explorer(folder: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("explorer").arg(folder).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(folder).spawn();
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(folder).spawn();
    }
}

pub(super) fn reveal_file_in_explorer(folder: &str, file_path: &str) {
    let target = if Path::new(file_path).is_absolute() || folder.is_empty() {
        PathBuf::from(file_path)
    } else {
        Path::new(folder).join(file_path)
    };
    #[cfg(target_os = "windows")]
    {
        let normalized = target.to_string_lossy().replace('/', "\\");
        let _ = Command::new("explorer")
            .arg(format!("/select,{normalized}"))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg("-R").arg(&target).spawn();
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let dir = target.parent().unwrap_or(Path::new("."));
        let _ = Command::new("xdg-open").arg(dir).spawn();
    }
}

pub(super) fn open_in_terminal(folder: &str, custom_cmd: &str) {
    let custom = custom_cmd.trim();
    if !custom.is_empty() {
        #[cfg(target_os = "windows")]
        {
            let mut cmd = Command::new("cmd");
            cmd.args(["/C", "start", "", custom])
                .current_dir(folder)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW);
            if cmd.spawn().is_ok() {
                return;
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            if Command::new(custom).current_dir(folder).spawn().is_ok() {
                return;
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if Command::new("wt").args(["-d", folder]).spawn().is_err() {
            let _ = Command::new("powershell")
                .args([
                    "-NoExit",
                    "-Command",
                    &format!("Set-Location -LiteralPath '{}'", folder.replace('\'', "''")),
                ])
                .spawn();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open")
            .args(["-a", "Terminal", folder])
            .spawn();
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        for term in [
            "x-terminal-emulator",
            "gnome-terminal",
            "konsole",
            "xfce4-terminal",
            "alacritty",
            "kitty",
            "wezterm",
        ] {
            if Command::new(term).current_dir(folder).spawn().is_ok() {
                break;
            }
        }
    }
}

pub(super) fn open_in_editor(folder: &str, editor_cmd: &str) {
    let editor = if editor_cmd.trim().is_empty() {
        "code"
    } else {
        editor_cmd.trim()
    };
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", editor, folder])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new(editor).arg(folder).spawn();
    }
}

fn percent_decode_bytes(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_line_fragment(fragment: Option<&str>) -> Option<usize> {
    fragment.and_then(|frag| {
        let stripped = frag
            .strip_prefix('L')
            .or_else(|| frag.strip_prefix('l'))
            .unwrap_or(frag);
        let digits: String = stripped
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse::<usize>().ok().filter(|&n| n > 0)
    })
}

pub(super) fn parse_local_file_link(url: &str) -> Option<(String, Option<usize>)> {
    let trimmed = url.trim();
    let after_scheme = trimmed
        .strip_prefix("file://localhost/")
        .map(|s| format!("/{s}"))
        .or_else(|| trimmed.strip_prefix("file://").map(str::to_owned))?;
    let (raw_path, fragment) = match after_scheme.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (after_scheme.as_str(), None),
    };
    let line = parse_line_fragment(fragment);
    let mut decoded = percent_decode_bytes(raw_path);
    // On Windows file:///C:/... produces "/C:/..." — strip leading slash before drive letter.
    let bytes = decoded.as_bytes();
    if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
        decoded.remove(0);
    }
    if decoded.is_empty() {
        return None;
    }
    Some((decoded, line))
}

pub(super) fn parse_relative_file_link(
    url: &str,
    base_dir: &Path,
) -> Option<(String, Option<usize>)> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("file:")
        || lower.starts_with("data:")
    {
        return None;
    }
    let (raw_path, fragment) = match trimmed.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (trimmed, None),
    };
    let raw_path = raw_path.split('?').next().unwrap_or(raw_path);
    if raw_path.is_empty() {
        return None;
    }
    let decoded = percent_decode_bytes(raw_path);
    let path_obj = Path::new(&decoded);
    let resolved = if path_obj.is_absolute() {
        path_obj.to_path_buf()
    } else {
        base_dir.join(path_obj)
    };
    let normalized = resolved.to_string_lossy().replace('\\', "/");
    Some((normalized, parse_line_fragment(fragment)))
}

pub(super) fn open_file_in_editor(folder: &str, file_path: &str, editor_cmd: &str) {
    open_file_at_line_in_editor(folder, file_path, None, editor_cmd);
}

pub(super) fn open_file_at_line_in_editor(
    folder: &str,
    file_path: &str,
    line: Option<usize>,
    editor_cmd: &str,
) {
    let target = if Path::new(file_path).is_absolute() || folder.is_empty() {
        file_path.to_owned()
    } else {
        Path::new(folder)
            .join(file_path)
            .to_string_lossy()
            .into_owned()
    };
    let editor = if editor_cmd.trim().is_empty() {
        "code"
    } else {
        editor_cmd.trim()
    };
    let base = Path::new(editor)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(editor)
        .to_ascii_lowercase();
    let args: Vec<String> = match (line, base.as_str()) {
        (Some(ln), "code" | "code-insiders" | "cursor" | "windsurf" | "codium") => {
            vec!["--goto".into(), format!("{target}:{ln}")]
        }
        (Some(ln), "zed") => vec![format!("{target}:{ln}")],
        _ => vec![target],
    };
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("cmd");
        cmd.arg("/C")
            .arg(editor)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new(editor).args(&args).spawn();
    }
}

pub(super) fn play_question_sound(enabled: bool) {
    if !enabled {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBeep(u_type: u32) -> i32;
        }
        // MB_ICONASTERISK (0x40) reliably maps to an assigned sound in default Windows schemes.
        const MB_ICONASTERISK: u32 = 0x0000_0040;
        // SAFETY: MessageBeep is a standard Win32 API that accepts a constant sound type flag.
        unsafe {
            MessageBeep(MB_ICONASTERISK);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = enabled;
    }
}

pub(super) fn notify_windows(enabled: bool, title: &str, body: &str) {
    if !enabled {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        let title = escape_xml(title);
        let body = escape_xml(body);
        let script = format!(
            "$ErrorActionPreference='SilentlyContinue'; \
            [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; \
            [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null; \
            $xml = New-Object Windows.Data.Xml.Dom.XmlDocument; \
            $xml.LoadXml('<toast><visual><binding template=\"ToastText02\"><text id=\"1\">{title}</text><text id=\"2\">{body}</text></binding></visual></toast>'); \
            $toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
            [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Quasar').Show($toast)"
        );
        std::thread::spawn(move || {
            let mut cmd = background_command("powershell");
            cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]);
            let _ = cmd.output();
        });
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (title, body);
    }
}

#[cfg(target_os = "windows")]
fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum GitDiffScope {
    #[default]
    All,
    Staged,
    Unstaged,
}

pub(super) struct GitDiffSnapshot {
    pub status: Option<GitStatus>,
    pub files: Vec<GitChangedFile>,
    pub commits: Vec<GitCommitEntry>,
    pub diff: String,
    pub error: Option<String>,
    pub notice: Option<String>,
}

pub(super) fn fetch_git_diff_blocking(
    folder: &str,
    ssh_host: Option<&str>,
    file_filter: Option<&str>,
    scope: GitDiffScope,
    commit_hash: Option<&str>,
) -> GitDiffSnapshot {
    let status_out = if let Some(host) = ssh_host {
        let cmd = format!(
            "git -C {} status --porcelain=v1 --branch",
            posix_quote(folder)
        );
        run_ssh_capture(host, &cmd).unwrap_or_default()
    } else {
        background_command("git")
            .args(["-C", folder, "status", "--porcelain=v1", "--branch"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .unwrap_or_default()
    };
    let status = parse_git_status_output(&status_out);
    let mut files = parse_git_changed_files(&status_out);

    // Fetch per-file +/- line stats
    if !files.is_empty() {
        let numstat_out = if let Some(host) = ssh_host {
            let cmd = format!(
                "git -C {} diff --numstat HEAD 2>/dev/null || git -C {} diff --numstat",
                posix_quote(folder),
                posix_quote(folder)
            );
            run_ssh_capture(host, &cmd).unwrap_or_default()
        } else {
            background_command("git")
                .args(["-C", folder, "diff", "--numstat", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .unwrap_or_else(|| {
                    background_command("git")
                        .args(["-C", folder, "diff", "--numstat"])
                        .output()
                        .ok()
                        .and_then(|o| String::from_utf8(o.stdout).ok())
                        .unwrap_or_default()
                })
        };
        let stats = parse_git_numstat(&numstat_out);
        for file in &mut files {
            if let Some(&(a, r)) = stats.get(&file.path) {
                file.added = a;
                file.removed = r;
            }
        }
    }

    // Fetch recent commits for History tab
    let log_out = if let Some(host) = ssh_host {
        let cmd = format!(
            "git -C {} log -n 25 --format=%h%x1f%H%x1f%an%x1f%ar%x1f%s 2>/dev/null",
            posix_quote(folder)
        );
        run_ssh_capture(host, &cmd).unwrap_or_default()
    } else {
        background_command("git")
            .args([
                "-C",
                folder,
                "log",
                "-n",
                "25",
                "--format=%h%x1f%H%x1f%an%x1f%ar%x1f%s",
            ])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .unwrap_or_default()
    };
    let commits = parse_git_log_output(&log_out);

    let mut raw_diff = if let Some(hash) = commit_hash {
        if let Some(host) = ssh_host {
            let cmd = format!(
                "git -C {} show --patch --no-color {} 2>/dev/null",
                posix_quote(folder),
                posix_quote(hash)
            );
            run_ssh_capture(host, &cmd).unwrap_or_default()
        } else {
            background_command("git")
                .args(["-C", folder, "show", "--patch", "--no-color", hash])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .unwrap_or_default()
        }
    } else if let Some(host) = ssh_host {
        let filter_arg = file_filter
            .map(|f| format!(" -- {}", posix_quote(f)))
            .unwrap_or_default();
        let cmd = match scope {
            GitDiffScope::Staged => {
                format!("git -C {} diff --cached{filter_arg}", posix_quote(folder))
            }
            GitDiffScope::Unstaged => {
                format!("git -C {} diff{filter_arg}", posix_quote(folder))
            }
            GitDiffScope::All => format!(
                "git -C {} diff HEAD{filter_arg} 2>/dev/null || git -C {} diff{filter_arg}",
                posix_quote(folder),
                posix_quote(folder)
            ),
        };
        run_ssh_capture(host, &cmd).unwrap_or_default()
    } else {
        match scope {
            GitDiffScope::Staged => {
                let mut args = vec!["-C", folder, "diff", "--cached"];
                if let Some(f) = file_filter {
                    args.push("--");
                    args.push(f);
                }
                background_command("git")
                    .args(&args)
                    .output()
                    .ok()
                    .and_then(|o| String::from_utf8(o.stdout).ok())
                    .unwrap_or_default()
            }
            GitDiffScope::Unstaged => {
                let mut args = vec!["-C", folder, "diff"];
                if let Some(f) = file_filter {
                    args.push("--");
                    args.push(f);
                }
                background_command("git")
                    .args(&args)
                    .output()
                    .ok()
                    .and_then(|o| String::from_utf8(o.stdout).ok())
                    .unwrap_or_default()
            }
            GitDiffScope::All => {
                let mut args = vec!["-C", folder, "diff", "HEAD"];
                if let Some(f) = file_filter {
                    args.push("--");
                    args.push(f);
                }
                let head_diff = background_command("git")
                    .args(&args)
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .and_then(|o| String::from_utf8(o.stdout).ok());
                head_diff.unwrap_or_else(|| {
                    let mut fallback = vec!["-C", folder, "diff"];
                    if let Some(f) = file_filter {
                        fallback.push("--");
                        fallback.push(f);
                    }
                    background_command("git")
                        .args(&fallback)
                        .output()
                        .ok()
                        .and_then(|o| String::from_utf8(o.stdout).ok())
                        .unwrap_or_default()
                })
            }
        }
    };

    // Show contents of untracked (`??`) files when selected individually (outside Staged/History).
    if commit_hash.is_none()
        && scope != GitDiffScope::Staged
        && raw_diff.trim().is_empty()
        && let Some(file) = file_filter
        && files.iter().any(|f| f.path == file && f.is_untracked())
    {
        let content = if let Some(host) = ssh_host {
            let cmd = format!(
                "head -c 40000 {}/{} 2>/dev/null",
                posix_quote(folder),
                posix_quote(file)
            );
            run_ssh_capture(host, &cmd)
        } else {
            std::fs::read(Path::new(folder).join(file))
                .ok()
                .map(|bytes| {
                    let slice = if bytes.len() > 40_000 {
                        &bytes[..40_000]
                    } else {
                        &bytes[..]
                    };
                    String::from_utf8_lossy(slice).into_owned()
                })
        };
        if let Some(text) = content {
            let mut synthetic = format!("--- /dev/null\n+++ b/{file}\n");
            for line in text.lines() {
                synthetic.push('+');
                synthetic.push_str(line);
                synthetic.push('\n');
            }
            raw_diff = synthetic;
        }
    }

    const MAX_CHARS: usize = 80_000;
    let diff = if raw_diff.chars().count() > MAX_CHARS {
        let clipped: String = raw_diff.chars().take(MAX_CHARS).collect();
        format!("{clipped}\n\n… (diff сокращён для быстрого отображения)")
    } else {
        raw_diff
    };
    GitDiffSnapshot {
        status,
        files,
        commits,
        diff,
        error: None,
        notice: None,
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct GitRepoContext {
    pub last_commit: Option<String>,
    pub dirty_files: Vec<String>,
}

pub(super) fn fetch_git_context(folder: &str, ssh_host: Option<&str>) -> GitRepoContext {
    if folder.is_empty() {
        return GitRepoContext::default();
    }
    if let Some(host) = ssh_host {
        let log_out = run_ssh_capture(
            host,
            &format!(
                "git -C {} log -n 1 --pretty=%s 2>/dev/null",
                posix_quote(folder)
            ),
        )
        .unwrap_or_default();
        let st_out = run_ssh_capture(
            host,
            &format!(
                "git -C {} status --porcelain=v1 2>/dev/null",
                posix_quote(folder)
            ),
        )
        .unwrap_or_default();
        let last_commit = log_out
            .lines()
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let dirty_files = parse_git_changed_files(&st_out)
            .into_iter()
            .take(4)
            .map(|f| f.path)
            .collect();
        GitRepoContext {
            last_commit,
            dirty_files,
        }
    } else {
        let log_out = background_command("git")
            .args(["-C", folder, "log", "-n", "1", "--pretty=%s"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .unwrap_or_default();
        let st_out = background_command("git")
            .args(["-C", folder, "status", "--porcelain=v1"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .unwrap_or_default();
        let last_commit = log_out
            .lines()
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let dirty_files = parse_git_changed_files(&st_out)
            .into_iter()
            .take(4)
            .map(|f| f.path)
            .collect();
        GitRepoContext {
            last_commit,
            dirty_files,
        }
    }
}

fn collect_project_files(folders: &[String]) -> Vec<String> {
    let mut results = Vec::new();
    const MAX_FILES: usize = 600;
    const MAX_DEPTH: usize = 5;
    for root_str in folders {
        let root = Path::new(root_str);
        if !root.is_dir() {
            continue;
        }
        walk_dir(root, root, 0, MAX_DEPTH, MAX_FILES, &mut results);
        if results.len() >= MAX_FILES {
            break;
        }
    }
    results.sort();
    results.dedup();
    results
}

fn collect_remote_files(host: &str, folder: &str) -> Vec<String> {
    let cmd = format!(
        "cd {} && (git ls-files 2>/dev/null || find . -maxdepth 4 -type f ! -path '*/.git/*' | sed 's|^\\./||') | head -n 600",
        posix_quote(folder)
    );
    let out = run_ssh_capture(host, &cmd).unwrap_or_default();
    let mut files: Vec<String> = out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    files.sort();
    files.dedup();
    files
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    depth: usize,
    max_depth: usize,
    max_files: usize,
    out: &mut Vec<String>,
) {
    if depth > max_depth || out.len() >= max_files {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= max_files {
            break;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            ".git" | "target" | "target-core" | "node_modules" | ".venv" | "dist" | "build"
        ) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            walk_dir(root, &path, depth + 1, max_depth, max_files, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

impl Shell {
    pub(super) fn ensure_git_status(&mut self, folder: &str, ssh_host: Option<&str>) {
        let key = git_cache_key(ssh_host, folder);
        if let Some((at, _)) = self.git_status_cache.get(&key)
            && at.elapsed() < Duration::from_secs(15)
        {
            return;
        }
        if self.git_status_rx.as_ref().is_some_and(|(k, _)| k == &key) {
            return;
        }
        let folder_owned = folder.to_owned();
        let host_owned = ssh_host.map(ToOwned::to_owned);
        let (tx, rx) = mpsc::channel();
        self.git_status_rx = Some((key, rx));
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let status = if let Some(host) = host_owned.as_deref() {
                let cmd = format!(
                    "git -C {} status --porcelain=v1 --branch",
                    posix_quote(&folder_owned)
                );
                run_ssh_capture(host, &cmd).and_then(|s| parse_git_status_output(&s))
            } else {
                background_command("git")
                    .args(["-C", &folder_owned, "status", "--porcelain=v1", "--branch"])
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .and_then(|o| String::from_utf8(o.stdout).ok())
                    .and_then(|s| parse_git_status_output(&s))
            };
            let _ = tx.send(status);
            wakeup();
        });
    }

    pub(super) fn ensure_file_index(
        &mut self,
        cache_key: &str,
        folders: &[String],
        ssh_host: Option<&str>,
    ) {
        if self.file_index_cache.contains_key(cache_key) {
            return;
        }
        if self
            .file_index_rx
            .as_ref()
            .is_some_and(|(k, _)| k == cache_key)
        {
            return;
        }
        let key_owned = cache_key.to_owned();
        let folders_owned = folders.to_vec();
        let host_owned = ssh_host.map(ToOwned::to_owned);
        let (tx, rx) = mpsc::channel();
        self.file_index_rx = Some((key_owned, rx));
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let files = if let Some(host) = host_owned.as_deref() {
                folders_owned
                    .first()
                    .map(|f| collect_remote_files(host, f))
                    .unwrap_or_default()
            } else {
                collect_project_files(&folders_owned)
            };
            let _ = tx.send(files);
            wakeup();
        });
    }

    pub(super) fn pick_attachments(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        if self.attach_rx.is_some() {
            return;
        }
        let start_dir = self
            .workspace
            .chats
            .iter()
            .find(|c| c.id == chat_id)
            .and_then(|c| c.folders.first())
            .map(PathBuf::from);
        let (tx, rx) = mpsc::channel();
        self.attach_rx = Some((chat_id.to_owned(), rx));
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title("Прикрепить файлы к сообщению");
            if let Some(dir) = start_dir
                && dir.is_dir()
            {
                dialog = dialog.set_directory(dir);
            }
            let _ = tx.send(dialog.pick_files());
            wakeup();
        });
        cx.notify();
    }

    pub(super) fn invalidate_chat_caches(&mut self, chat_id: &str) {
        if let Some(chat) = self.workspace.chats.iter().find(|c| c.id == chat_id) {
            if let Some(folder) = chat.folders.first() {
                let key = git_cache_key(chat.ssh_host.as_deref(), folder);
                self.git_status_cache.remove(&key);
            }
            let file_key = Self::file_index_cache_key(chat.ssh_host.as_deref(), &chat.folders);
            self.file_index_cache.remove(&file_key);
        }
    }

    pub(super) fn current_git_status(
        &self,
        folder: &str,
        ssh_host: Option<&str>,
    ) -> Option<&GitStatus> {
        let key = git_cache_key(ssh_host, folder);
        self.git_status_cache
            .get(&key)
            .and_then(|(_, status)| status.as_ref())
    }

    pub(super) fn ensure_git_context(&mut self, folder: &str, ssh_host: Option<&str>) {
        let key = git_cache_key(ssh_host, folder);
        if let Some((at, _)) = self.git_context_cache.get(&key)
            && at.elapsed() < Duration::from_secs(20)
        {
            return;
        }
        if self.git_context_rx.as_ref().is_some_and(|(k, _)| k == &key) {
            return;
        }
        let folder_owned = folder.to_owned();
        let host_owned = ssh_host.map(ToOwned::to_owned);
        let (tx, rx) = mpsc::channel();
        self.git_context_rx = Some((key, rx));
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let ctx = fetch_git_context(&folder_owned, host_owned.as_deref());
            let _ = tx.send(ctx);
            wakeup();
        });
    }

    pub(super) fn current_git_context(
        &self,
        folder: &str,
        ssh_host: Option<&str>,
    ) -> Option<&GitRepoContext> {
        let key = git_cache_key(ssh_host, folder);
        self.git_context_cache.get(&key).map(|(_, ctx)| ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_local_file_link, parse_relative_file_link};
    use std::path::Path;

    #[test]
    fn parses_windows_file_url_with_line_range() {
        assert_eq!(
            parse_local_file_link("file:///C:/repo/src/Foo.java#L42-L58"),
            Some(("C:/repo/src/Foo.java".into(), Some(42)))
        );
    }

    #[test]
    fn parses_percent_encoded_utf8_and_spaces() {
        assert_eq!(
            parse_local_file_link("file:///C:/My%20Repo/%D0%A2%D0%B5%D1%81%D1%82.rs#L7"),
            Some(("C:/My Repo/Тест.rs".into(), Some(7)))
        );
    }

    #[test]
    fn parses_localhost_file_url_and_ignores_http() {
        assert_eq!(
            parse_local_file_link("file://localhost/C:/repo/a.js"),
            Some(("C:/repo/a.js".into(), None))
        );
        assert_eq!(parse_local_file_link("https://example.com/file.rs"), None);
    }

    #[test]
    fn parses_relative_markdown_file_link_with_line_range() {
        let base = Path::new("G:/youtrack/yt/recovered-source");
        assert_eq!(
            parse_relative_file_link("modules/app/Foo.java#L35-L82", base),
            Some((
                "G:/youtrack/yt/recovered-source/modules/app/Foo.java".into(),
                Some(35)
            ))
        );
        assert_eq!(
            parse_relative_file_link("../lib/bar.jar", base),
            Some((
                "G:/youtrack/yt/recovered-source/../lib/bar.jar".into(),
                None
            ))
        );
        assert_eq!(
            parse_relative_file_link("https://example.com/doc.md", base),
            None
        );
        assert_eq!(parse_relative_file_link("#section-1", base), None);
    }
}
