// The picture of the public app in Explorer. Without windres it still builds, only with a plain one.
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=logo/vibeland.ico");
    if std::env::var_os("CARGO_FEATURE_CAST").is_some() || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        return;
    }
    let folder = std::env::var("OUT_DIR").unwrap();
    let (list, object) = (format!("{folder}/icon.rc"), format!("{folder}/icon.o"));
    std::fs::write(&list, "1 ICON \"logo/vibeland.ico\"\n").unwrap();
    match Command::new("windres").args([&list, "-O", "coff", "-o", &object]).status() {
        Ok(status) if status.success() => println!("cargo:rustc-link-arg-bins={object}"),
        _ => println!("cargo:warning=windres is missing, so the app gets no icon"),
    }
}
