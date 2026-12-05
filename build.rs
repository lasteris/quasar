fn main() {
    println!("cargo:rerun-if-changed=assets/quasar.ico");
    println!("cargo:rerun-if-changed=assets/quasar.rc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/quasar.rc", embed_resource::NONE)
            .manifest_required()
            .expect("Windows icon resource");
    }
}
