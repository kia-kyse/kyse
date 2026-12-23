//! Embeds in the .exe the manifest (Common Controls v6, so native controls get
//! the current style) and the resources: the icon and the details shown by Task
//! Manager and Properties.

#[path = "../../assets/resources.rs"]
mod resources;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' \
             version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
        let res = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("kyse.res");
        std::fs::write(&res, resources::resources("Kyse", "kyse.exe", None)).expect("write the resources");
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
}
