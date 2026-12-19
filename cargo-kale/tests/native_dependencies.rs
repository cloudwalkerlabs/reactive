use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("kale-cargo-discovery-{}-{id}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, path: &str, content: &str) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn package(&self, name: &str, manifest: &str) {
        self.write(
            &format!("{name}/Cargo.toml"),
            &format!(
                "[package]\nname = {name:?}\nversion = \"0.1.0\"\nedition = \"2024\"\n{manifest}"
            ),
        );
        self.write(&format!("{name}/src/lib.rs"), "");
    }

    fn component(&self, name: &str, coordinate: &str) {
        self.package(
            name,
            &format!(
                "[package.metadata.kale.component]\nschema = 1\nandroid-maven = [{coordinate:?}]"
            ),
        );
    }

    fn dependencies(&self, target: &str, flags: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_cargo-kale"))
            .current_dir(&self.0)
            .env("CARGO_NET_OFFLINE", "true")
            .args([
                "kale",
                "native-dependencies",
                "-p",
                "app",
                "--target",
                target,
            ])
            .args(flags)
            .output()
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn json(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn discovers_only_active_normal_target_dependencies_of_selected_app() {
    let fixture = Fixture::new();
    fixture.write(
        "Cargo.toml",
        r#"
[workspace]
resolver = "2"
members = ["app", "sibling", "intermediate", "android-widget", "host-helper", "macros"]
"#,
    );
    fixture.package(
        "app",
        r#"
[features]
default = ["maps"]
maps = ["renamed/maps"]

[dependencies]
renamed = { package = "intermediate", path = "../intermediate" }
macros = { path = "../macros" }

[build-dependencies]
host-helper = { path = "../host-helper" }

[dev-dependencies]
host-helper = { path = "../host-helper" }
"#,
    );
    fixture.package(
        "sibling",
        r#"
[dependencies]
intermediate = { path = "../intermediate", features = ["maps"] }
"#,
    );
    fixture.package(
        "intermediate",
        r#"
[features]
maps = ["dep:android-widget"]

[target.'cfg(target_os = "android")'.dependencies]
android-widget = { path = "../android-widget", optional = true }
"#,
    );
    fixture.package(
        "macros",
        r#"
[lib]
proc-macro = true

[dependencies]
host-helper = { path = "../host-helper" }

[package.metadata.kale.component]
schema = 1
android-maven = ["example:proc-macro:1.0"]
"#,
    );
    fixture.component("android-widget", "example:maps:1.0");
    fixture.component("host-helper", "example:host-only:1.0");

    let android = "aarch64-linux-android";
    let enabled = json(fixture.dependencies(android, &[]));
    assert_eq!(enabled["schema"], 1);
    assert_eq!(enabled["android_maven"].as_array().unwrap().len(), 1);
    assert_eq!(
        enabled["android_maven"][0]["coordinate"],
        "example:maps:1.0"
    );
    let origin = enabled["android_maven"][0]["packages"][0].as_str().unwrap();
    assert!(origin.contains("/android-widget"), "{origin}");

    let disabled = json(fixture.dependencies(android, &["--no-default-features"]));
    assert_eq!(disabled["android_maven"], serde_json::json!([]));

    let explicit = json(fixture.dependencies(
        android,
        &[
            "--manifest-path",
            "app/Cargo.toml",
            "--no-default-features",
            "--features",
            "maps",
        ],
    ));
    assert_eq!(explicit, enabled);

    let ios = json(fixture.dependencies("aarch64-apple-ios", &[]));
    assert_eq!(ios["android_maven"], serde_json::json!([]));
}

#[test]
fn deduplicates_coordinates_and_reports_conflicting_origins() {
    let fixture = Fixture::new();
    fixture.write(
        "Cargo.toml",
        "[workspace]\nresolver = \"2\"\nmembers = [\"app\", \"first\", \"second\"]\n",
    );
    fixture.package(
        "app",
        r#"
[dependencies]
first = { path = "../first" }
second = { path = "../second" }
"#,
    );
    fixture.component("first", "example:maps:1.0");
    fixture.component("second", "example:maps:1.0");
    let target = "aarch64-linux-android";
    let result = json(fixture.dependencies(target, &[]));
    let entries = result["android_maven"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["packages"].as_array().unwrap().len(), 2);

    fixture.component("second", "example:maps:2.0");
    let output = fixture.dependencies(target, &[]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let error = String::from_utf8_lossy(&output.stderr);
    for expected in ["example:maps:1.0", "example:maps:2.0", "/first", "/second"] {
        assert!(error.contains(expected), "{error}");
    }

    fixture.component("second", "example:maps:1.+");
    let output = fixture.dependencies(target, &[]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("invalid Maven coordinate") && error.contains("/second"),
        "{error}"
    );
}
