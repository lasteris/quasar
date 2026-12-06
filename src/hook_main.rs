use std::io::Write;

fn main() {
    let mut args = std::env::args_os();
    let _bin = args.next();
    let flag = args.next();
    let path = args.next();
    if flag.as_deref() == Some(std::ffi::OsStr::new("--quasar-cli-hook"))
        && let Some(path) = path
    {
        quasar::cli::hooks::entry(std::path::Path::new(&path));
        return;
    }
    // Fail closed: agy treats empty or errored hook output as fail-open.
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(b"{\"decision\":\"deny\",\"terminationBehavior\":\"terminate\"}\n");
    let _ = stdout.flush();
}
