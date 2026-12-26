//! Puts the icon and version into beamy.exe.

fn main() {
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("packaging/icon.ico").set("ProductName", "Beamy").set("FileDescription", "Beamy");
        resource.compile().expect("the icon goes into beamy.exe");
    }
}
