use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/quasar.ico");
    println!("cargo:rerun-if-changed=assets/quasar.rc");
    emit_git_version();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/quasar.rc", embed_resource::NONE)
            .manifest_required()
            .expect("Windows icon resource");
    }
}

fn emit_git_version() {
    println!("cargo:rerun-if-changed=.git/HEAD");
    if let Ok(head) = std::fs::read_to_string(".git/HEAD")
        && let Some(ref_path) = head.trim().strip_prefix("ref: ")
    {
        println!("cargo:rerun-if-changed=.git/{ref_path}");
        println!("cargo:rerun-if-changed=.git/packed-refs");
    }

    let count = git(&["rev-list", "--count", "HEAD"]);
    let sha = git(&["rev-parse", "--short", "HEAD"]);
    let version = match (count, sha) {
        (Some(count), Some(sha)) => format!("{count}-{sha}"),
        _ => std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into()),
    };
    println!("cargo:rustc-env=QUASAR_BUILD_VERSION={version}");
}

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}
