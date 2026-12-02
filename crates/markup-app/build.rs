//! Gives the Windows executable its icon and version details.

fn main() {
    // The release label is baked into the program, so a new label needs a new build.
    println!("cargo:rerun-if-env-changed=MARKUP_RELEASE");
    println!("cargo:rerun-if-changed=../../packaging/windows/Markup.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon(concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/windows/Markup.ico"));
        resource.set("ProductName", "Markup");
        resource.set("FileDescription", "Markup");
        resource.compile().expect("the Windows resources should compile");
    }
}
