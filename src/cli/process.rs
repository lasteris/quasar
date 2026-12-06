use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};

pub enum Line {
    Out(String),
    Err(String),
    End,
}
pub struct Process {
    pub child: Child,
    pub input: Option<ChildStdin>,
    pub lines: Receiver<Line>,
    ended: usize,
}
impl Process {
    pub fn spawn(mut command: Command) -> Result<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Не удалось запустить agy или SSH")?;
        let input = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let (tx, lines) = mpsc::sync_channel(1024);
        let err_tx = tx.clone();
        thread::spawn(move || {
            pump_lines(stdout, &tx, Line::Out);
            let _ = tx.send(Line::End);
        });
        thread::spawn(move || {
            pump_lines(stderr, &err_tx, Line::Err);
            let _ = err_tx.send(Line::End);
        });
        Ok(Self {
            child,
            input,
            lines,
            ended: 0,
        })
    }
    pub fn write(&mut self, value: &Value) -> Result<()> {
        let input = self.input.as_mut().context("stdin agy закрыт")?;
        serde_json::to_writer(&mut *input, value)?;
        input.write_all(b"\n")?;
        input.flush()?;
        Ok(())
    }
    pub fn end(&mut self) {
        self.ended += 1;
    }
    pub fn drained(&self) -> bool {
        self.ended >= 2
    }
    pub fn stop(&mut self) {
        self.input.take();
        let grace = std::time::Instant::now() + std::time::Duration::from_millis(200);
        loop {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            if std::time::Instant::now() >= grace {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            if let Ok(mut killer) = Command::new("taskkill.exe")
                .args(["/PID", &self.child.id().to_string(), "/T", "/F"])
                .creation_flags(0x08000000)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
                while killer.try_wait().ok().flatten().is_none() {
                    if std::time::Instant::now() >= deadline {
                        let _ = killer.kill();
                        let _ = killer.wait();
                        break;
                    }
                    thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        self.stop();
    }
}

fn pump_lines<R: Read>(stream: R, tx: &SyncSender<Line>, wrap: fn(String) -> Line) {
    const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let mut total = 0usize;
        loop {
            let chunk = match reader.fill_buf() {
                Ok([]) => {
                    if buf.is_empty() {
                        return;
                    }
                    break;
                }
                Ok(available) => available,
                Err(_) => return,
            };
            if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
                let take = (pos + 1).min(MAX_LINE_BYTES.saturating_sub(buf.len()));
                buf.extend_from_slice(&chunk[..take]);
                reader.consume(pos + 1);
                break;
            }
            let len = chunk.len();
            if buf.len() < MAX_LINE_BYTES {
                let take = len.min(MAX_LINE_BYTES - buf.len());
                buf.extend_from_slice(&chunk[..take]);
            }
            total = total.saturating_add(len);
            reader.consume(len);
            if total >= MAX_LINE_BYTES {
                // Drain until newline or EOF without growing memory further.
                loop {
                    match reader.fill_buf() {
                        Ok([]) | Err(_) => break,
                        Ok(rest) => {
                            if let Some(pos) = rest.iter().position(|&b| b == b'\n') {
                                reader.consume(pos + 1);
                                break;
                            }
                            let rest_len = rest.len();
                            reader.consume(rest_len);
                        }
                    }
                }
                break;
            }
        }
        while matches!(buf.last(), Some(b'\n' | b'\r')) {
            buf.pop();
        }
        let text = String::from_utf8_lossy(&buf).into_owned();
        if tx.send(wrap(text)).is_err() {
            break;
        }
    }
}

pub struct OneShotOutput {
    pub stdout: String,
    pub stderr: String,
    pub executable: Option<String>,
    pub status: ExitStatus,
}

/// Collects stdout/stderr from a short-lived local or remote SSH relay process,
/// sending periodic heartbeats when `remote` is true and checking `should_abort`.
pub fn collect_one_shot(
    process: &mut Process,
    remote: bool,
    timeout: Duration,
    timeout_msg: &str,
    mut on_tick: impl FnMut() -> bool,
) -> Result<Option<OneShotOutput>> {
    let mut stdout = String::new();
    let mut stderr = String::new();
    let mut executable = None;
    let deadline = Instant::now() + timeout;
    let mut heartbeat = Instant::now();
    loop {
        if on_tick() {
            return Ok(None);
        }
        while let Ok(line) = process.lines.try_recv() {
            match line {
                Line::Out(line) => {
                    if let Some(path) = line.strip_prefix("QUASAR_AGY_EXECUTABLE=") {
                        executable = Some(path.to_owned());
                    } else {
                        stdout.push_str(&line);
                        stdout.push('\n');
                    }
                }
                Line::Err(line) => {
                    stderr.push_str(&line);
                    stderr.push('\n');
                }
                Line::End => process.end(),
            }
        }
        if process.drained() {
            let status = process.child.wait()?;
            return Ok(Some(OneShotOutput {
                stdout,
                stderr,
                executable,
                status,
            }));
        }
        if remote && heartbeat.elapsed() >= Duration::from_secs(1) {
            let _ = process.write(&json!({"event": "heartbeat"}));
            heartbeat = Instant::now();
        }
        ensure!(Instant::now() < deadline, "{timeout_msg}");
        thread::sleep(Duration::from_millis(25));
    }
}
