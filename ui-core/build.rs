fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_FEATURE_GTK").is_some() {
        pkg_config::Config::new()
            .probe("librsvg-2.0")
            .expect("GTK backend requires librsvg-2.0 (install librsvg2-dev / librsvg)");
    }
}
