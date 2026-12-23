//! Incrusta en el .exe el manifiesto (Common Controls v6, para que los
//! controles nativos tengan el estilo actual) y los recursos: el icono y los
//! datos que enseñan el Administrador de tareas y las Propiedades.

#[path = "../../assets/recursos.rs"]
mod recursos;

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
        std::fs::write(&res, recursos::resources("Kyse", "kyse.exe", None)).expect("escribir los recursos");
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
}
