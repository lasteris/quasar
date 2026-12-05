fn main() {
    if let Some(path) = std::env::args_os().nth(2) {
        quasar::cli::hooks::entry(std::path::Path::new(&path));
    }
}
