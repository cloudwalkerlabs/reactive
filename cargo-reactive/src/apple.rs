//! macOS: the desktop binary wrapped in an `.app` bundle.
//! iOS: an XcodeGen project whose build phase builds the crate's static
//! library, plus a `main.m` that calls `reactive_main`.

use crate::project::Project;
use crate::util::{self, output, render, run, slash_path, status, write_if_changed};
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const PROJECT_YML: &str = include_str!("../templates/ios/project.yml");
const MAIN_M: &str = include_str!("../templates/ios/main.m");
const HELPER_VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_IOS_TARGET: &str = "16.0";

// ---- macOS ----------------------------------------------------------------

/// Builds the desktop binary and wraps it in `target/reactive/macos/<Name>.app`.
pub fn bundle_macos(project: &Project, release: bool) -> Result<PathBuf> {
    let bin = project
        .bin_name
        .as_deref()
        .context("macOS needs a binary target: add src/main.rs calling `<crate>::run()`")?;
    crate::desktop::cargo_build(project, release)?;

    let profile = if release { "release" } else { "debug" };
    let app = project
        .target_dir
        .join("reactive/macos")
        .join(format!("{}.app", project.name));
    let contents = app.join("Contents");
    let exe = contents.join("MacOS").join(bin);
    std::fs::create_dir_all(exe.parent().unwrap())?;
    std::fs::copy(project.target_dir.join(profile).join(bin), &exe)
        .context("copy binary into the app bundle")?;

    let icon = match project.icon()? {
        Some(icon) => {
            make_icns(icon, &contents.join("Resources/AppIcon.icns"))?;
            "  <key>CFBundleIconFile</key><string>AppIcon</string>\n"
        }
        None => "",
    };
    let macos_assets = project.target_dir.join("reactive/macos/Assets.xcassets");
    if stage_vector_xcassets(project, &macos_assets)? {
        let resources_dir = contents.join("Resources");
        std::fs::create_dir_all(&resources_dir)?;
        compile_xcassets_macos(&macos_assets, &resources_dir)?;
    }
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>{bin}</string>
  <key>CFBundleIdentifier</key><string>{id}</string>
  <key>CFBundleName</key><string>{name}</string>
  <key>CFBundleDisplayName</key><string>{name}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>{version}</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>NSHighResolutionCapable</key><true/>
{icon}</dict>
</plist>
"#,
        id = project.identifier,
        name = xml_escape(&project.name),
        version = project.version,
    );
    write_if_changed(&contents.join("Info.plist"), plist)?;
    status("Bundled", app.display());
    Ok(app)
}

pub fn run_macos(project: &Project, release: bool) -> Result<()> {
    let app = bundle_macos(project, release)?;
    // Run the bundled executable directly rather than through `open`, so its
    // output stays in this terminal; it still gets the bundle's identity.
    let exe = app
        .join("Contents/MacOS")
        .join(project.bin_name.as_deref().unwrap());
    run(&mut Command::new(exe))
}

fn make_icns(png: &Path, icns: &Path) -> Result<()> {
    let iconset = icns.with_extension("iconset");
    std::fs::create_dir_all(&iconset)?;
    for size in [16, 32, 128, 256, 512] {
        for scale in [1, 2] {
            let name = if scale == 1 {
                format!("icon_{size}x{size}.png")
            } else {
                format!("icon_{size}x{size}@2x.png")
            };
            let px = (size * scale).to_string();
            output(
                Command::new("sips")
                    .args(["-z", &px, &px])
                    .arg(png)
                    .arg("--out")
                    .arg(iconset.join(name)),
            )?;
        }
    }
    output(
        Command::new("iconutil")
            .args(["-c", "icns", "-o"])
            .arg(icns)
            .arg(&iconset),
    )?;
    std::fs::remove_dir_all(&iconset)?;
    Ok(())
}

/// Stages `.svg` vector assets from `<crate_dir>/res` into an Apple `.xcassets`
/// catalog with `preserves-vector-representation: true`. Returns `true` if at
/// least one vector asset was staged.
pub fn stage_vector_xcassets(project: &Project, assets_dir: &Path) -> Result<bool> {
    let res_dir = project.crate_dir.join("res");
    let vectors = resources_build::discover_vectors(&res_dir)
        .with_context(|| format!("discover vector assets in {}", res_dir.display()))?;

    let mut active_sets = std::collections::HashSet::new();
    for v in &vectors {
        let set_name = format!("{}.imageset", v.canonical_name);
        active_sets.insert(set_name.clone());
        let set_dir = assets_dir.join(&set_name);

        let light_filename = format!("{}.svg", v.canonical_name);
        write_if_changed(
            &set_dir.join(&light_filename),
            std::fs::read(&v.light_path)?,
        )?;

        let mut images = vec![serde_json::json!({
            "filename": light_filename,
            "idiom": "universal"
        })];

        if let Some(ref dark_path) = v.dark_path {
            let dark_filename = format!("{}_dark.svg", v.canonical_name);
            write_if_changed(&set_dir.join(&dark_filename), std::fs::read(dark_path)?)?;
            images.push(serde_json::json!({
                "appearances": [{ "appearance": "luminosity", "value": "dark" }],
                "filename": dark_filename,
                "idiom": "universal"
            }));
        }

        let contents = serde_json::json!({
            "images": images,
            "info": { "author": "cargo-reactive", "version": 1 },
            "properties": {
                "preserves-vector-representation": true
            }
        });
        let json = format!("{}\n", serde_json::to_string_pretty(&contents)?);
        write_if_changed(&set_dir.join("Contents.json"), json)?;
    }

    // Remove stale reactive_*.imageset directories while leaving AppIcon or user assets alone.
    if assets_dir.is_dir() {
        for entry in std::fs::read_dir(assets_dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("reactive_")
                && name.ends_with(".imageset")
                && !active_sets.contains(&name)
            {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }

    if !vectors.is_empty() {
        write_if_changed(
            &assets_dir.join("Contents.json"),
            "{\n  \"info\" : { \"author\" : \"cargo-reactive\", \"version\" : 1 }\n}\n",
        )?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn compile_xcassets_macos(assets_dir: &Path, resources_dir: &Path) -> Result<()> {
    let plist_out = assets_dir
        .parent()
        .unwrap_or(assets_dir)
        .join("assetcatalog_generated_info.plist");
    output(
        Command::new("xcrun")
            .args(["actool", "--compile"])
            .arg(resources_dir)
            .args([
                "--platform",
                "macosx",
                "--minimum-deployment-target",
                "11.0",
                "--output-partial-info-plist",
            ])
            .arg(&plist_out)
            .arg(assets_dir),
    )
    .context("compile macOS Assets.xcassets with actool")?;
    Ok(())
}

// ---- iOS ------------------------------------------------------------------

pub struct IosOptions {
    pub release: bool,
    /// Simulator name or UDID.
    pub device: Option<String>,
}

/// Returns the directory holding the Xcode project, generating it unless
/// ejected.
pub fn prepare_ios(project: &Project) -> Result<PathBuf> {
    let (dir, ejected) = project.platform_dir("ios");
    if !ejected {
        generate_ios(project, &dir)?;
    }
    if dir.join("project.yml").is_file() {
        let xcodegen =
            which("xcodegen").context("XcodeGen is required for iOS: `brew install xcodegen`")?;
        run(Command::new(xcodegen)
            .args(["generate", "--quiet", "--spec", "project.yml"])
            .current_dir(&dir))?;
    }
    Ok(dir)
}

pub fn generate_ios(project: &Project, dir: &Path) -> Result<()> {
    status("Generating", dir.display());
    let ios = &project.metadata.ios;
    let xcode_name = xcode_name(project);
    let mut vars = HashMap::new();
    vars.insert("xcode_name", xcode_name.clone());
    vars.insert("app_name", yaml_escape(&project.name));
    vars.insert("identifier", project.identifier.clone());
    vars.insert("package", project.package.clone());
    vars.insert("lib_name", project.lib_name.clone());
    vars.insert("version", project.version.clone());
    vars.insert(
        "build_number",
        ios.build_number.clone().unwrap_or_else(|| "1".into()),
    );
    vars.insert(
        "deployment_target",
        ios.deployment_target
            .clone()
            .unwrap_or_else(|| DEFAULT_IOS_TARGET.into()),
    );
    vars.insert(
        "development_team",
        ios.development_team.clone().unwrap_or_default(),
    );
    vars.insert(
        "crate_dir",
        yaml_escape(&slash_path(&util::relative_path(dir, &project.crate_dir))),
    );
    vars.insert("helper_version", HELPER_VERSION.into());

    let assets_dir = dir.join("Assets.xcassets");
    let appicon = assets_dir.join("AppIcon.appiconset");
    let has_icon = match project.icon()? {
        Some(icon) => {
            write_if_changed(&appicon.join("icon.png"), std::fs::read(icon)?)?;
            write_if_changed(
                &appicon.join("Contents.json"),
                r#"{
  "images" : [
    { "filename" : "icon.png", "idiom" : "universal", "platform" : "ios", "size" : "1024x1024" }
  ],
  "info" : { "author" : "cargo-reactive", "version" : 1 }
}
"#,
            )?;
            true
        }
        None => {
            let _ = std::fs::remove_dir_all(&appicon);
            false
        }
    };
    let has_vectors = stage_vector_xcassets(project, &assets_dir)?;
    if has_icon || has_vectors {
        write_if_changed(
            &assets_dir.join("Contents.json"),
            "{\n  \"info\" : { \"author\" : \"cargo-reactive\", \"version\" : 1 }\n}\n",
        )?;
        vars.insert("icon_source", "      - Assets.xcassets\n".into());
    } else {
        let _ = std::fs::remove_dir_all(&assets_dir);
        vars.insert("icon_source", String::new());
    }
    vars.insert(
        "icon_setting",
        if has_icon {
            "        ASSETCATALOG_COMPILER_APPICON_NAME: AppIcon\n".into()
        } else if has_vectors {
            "        ASSETCATALOG_COMPILER_APPICON_NAME: \"\"\n".into()
        } else {
            String::new()
        },
    );

    write_if_changed(&dir.join("project.yml"), render(PROJECT_YML, &vars)?)?;
    write_if_changed(&dir.join("main.m"), MAIN_M)?;
    Ok(())
}

/// Called from the app crate so Cargo discovers its workspace and .cargo/config.toml.
pub fn build_archive(version: &str, package: &str) -> Result<()> {
    check_helper_version(version)?;
    let setting =
        |name| std::env::var(name).with_context(|| format!("missing Xcode setting {name}"));
    let platform = setting("PLATFORM_NAME")?;
    let release = setting("CONFIGURATION")? == "Release";
    let profile = if release { "release" } else { "debug" };
    let destination = PathBuf::from(setting("DERIVED_FILE_DIR")?).join("rust");
    let project = Project::load(Some(Path::new("Cargo.toml")), Some(package))?;
    let library = format!("lib{}.a", project.lib_name);
    // Xcode gives the build phase the iOS SDK, but Cargo also compiles native
    // host dependencies for proc macros and build scripts. Give those tools
    // the macOS SDK. Rust and cc resolve the iOS SDK for their target builds.
    let host_sdk = output(Command::new("xcrun").args(["--sdk", "macosx", "--show-sdk-path"]))?;
    let mut archives = Vec::new();
    for arch in setting("ARCHS")?.split_whitespace() {
        let target = rust_target(&platform, arch)?;
        let mut build = Command::new(crate::project::cargo());
        build.args(["build", "--lib", "-p", package, "--target", target]);
        build
            .env("SDKROOT", &host_sdk)
            .env("REACTIVE_APP_ID", setting("PRODUCT_BUNDLE_IDENTIFIER")?);
        if release {
            build.arg("--release");
        }
        run(&mut build)?;
        archives.push(project.target_dir.join(target).join(profile).join(&library));
    }
    if archives.is_empty() {
        bail!("Xcode ARCHS contains no architectures");
    }
    std::fs::create_dir_all(&destination)?;
    run(Command::new("lipo")
        .arg("-create")
        .args(archives)
        .arg("-output")
        .arg(destination.join(library)))
}

fn check_helper_version(required: &str) -> Result<()> {
    if required != HELPER_VERSION {
        bail!(
            "Xcode requires iOS helper {required}, but this cargo-reactive provides {HELPER_VERSION}. Install the pinned CLI or set REACTIVE_IOS_HELPER to its executable."
        );
    }
    Ok(())
}

fn rust_target(platform: &str, arch: &str) -> Result<&'static str> {
    match (platform, arch) {
        ("iphoneos", "arm64") => Ok("aarch64-apple-ios"),
        ("iphonesimulator", "arm64") => Ok("aarch64-apple-ios-sim"),
        ("iphonesimulator", "x86_64") => Ok("x86_64-apple-ios"),
        _ => bail!("unsupported Xcode platform/architecture {platform}/{arch}"),
    }
}

fn xcodebuild(dir: &Path) -> Command {
    let mut cmd = Command::new("xcodebuild");
    cmd.current_dir(dir);
    if std::env::var_os("REACTIVE_IOS_HELPER").is_none()
        && let Ok(exe) = std::env::current_exe()
    {
        cmd.env("REACTIVE_IOS_HELPER", exe);
    }
    cmd
}

pub fn build_ios(project: &Project, opts: &IosOptions) -> Result<()> {
    let (_, ejected) = project.platform_dir("ios");
    let dir = prepare_ios(project)?;
    let name = xcode_name(project);
    if !ejected && project.metadata.ios.development_team.is_none() {
        bail!(
            "building for a device needs a signing team: set `development_team` in \
             [package.metadata.reactive.ios]. Use `cargo reactive run --target ios` for the simulator."
        );
    }
    let config = if opts.release { "Release" } else { "Debug" };
    let derived = derived_data(project);
    run(xcodebuild(&dir)
        .args(["-project", &format!("{name}.xcodeproj"), "-scheme", &name])
        .args([
            "-configuration",
            config,
            "-destination",
            "generic/platform=iOS",
        ])
        .arg("-derivedDataPath")
        .arg(&derived)
        .args(["-allowProvisioningUpdates", "build"]))?;
    status(
        "Finished",
        derived
            .join(format!("Build/Products/{config}-iphoneos/{name}.app"))
            .display(),
    );
    Ok(())
}

pub fn run_ios(project: &Project, opts: &IosOptions) -> Result<()> {
    let dir = prepare_ios(project)?;
    let name = xcode_name(project);
    let udid = boot_simulator(opts.device.as_deref())?;
    let config = if opts.release { "Release" } else { "Debug" };
    let derived = derived_data(project);
    run(xcodebuild(&dir)
        .args(["-project", &format!("{name}.xcodeproj"), "-scheme", &name])
        .args(["-configuration", config])
        .args(["-destination", &format!("id={udid}")])
        .arg("-derivedDataPath")
        .arg(&derived)
        .arg("build"))?;

    let app = derived.join(format!(
        "Build/Products/{config}-iphonesimulator/{name}.app"
    ));
    run(Command::new("xcrun")
        .args(["simctl", "install", &udid])
        .arg(&app))?;
    run(Command::new("xcrun").args([
        "simctl",
        "launch",
        "--console-pty",
        "--terminate-running-process",
        &udid,
        &project.identifier,
    ]))
}

pub fn open_ios(project: &Project) -> Result<()> {
    let dir = prepare_ios(project)?;
    run(Command::new("open").arg(dir.join(format!("{}.xcodeproj", xcode_name(project)))))
}

/// Returns the UDID of the requested simulator (name or UDID), the booted one,
/// or the newest available iPhone, booting it if needed.
fn boot_simulator(requested: Option<&str>) -> Result<String> {
    let json = output(Command::new("xcrun").args(["simctl", "list", "devices", "available", "-j"]))
        .context("list simulators (is Xcode installed?)")?;
    let list: serde_json::Value = serde_json::from_str(&json)?;
    let mut devices: Vec<(String, String, String)> = Vec::new(); // (runtime, name, udid)
    let mut booted = None;
    for (runtime, entries) in list["devices"].as_object().into_iter().flatten() {
        if !runtime.contains("iOS") {
            continue;
        }
        for d in entries.as_array().into_iter().flatten() {
            let name = d["name"].as_str().unwrap_or_default().to_string();
            let udid = d["udid"].as_str().unwrap_or_default().to_string();
            if requested.is_some_and(|r| r == name || r == udid) {
                return boot(udid, d["state"].as_str() == Some("Booted"));
            }
            if d["state"].as_str() == Some("Booted") {
                booted.get_or_insert(udid.clone());
            }
            devices.push((runtime.clone(), name, udid));
        }
    }
    if let Some(r) = requested {
        bail!("no available iOS simulator named `{r}`");
    }
    if let Some(udid) = booted {
        return Ok(udid);
    }
    // Runtime keys end in the version (…SimRuntime.iOS-18-2), so the last
    // matching key sorts newest.
    devices.sort();
    let (_, name, udid) = devices
        .into_iter()
        .rev()
        .find(|(_, name, _)| name.starts_with("iPhone"))
        .context("no iPhone simulator available; add one in Xcode")?;
    status("Simulator", &name);
    boot(udid, false)
}

fn boot(udid: String, booted: bool) -> Result<String> {
    if !booted {
        run(Command::new("xcrun").args(["simctl", "boot", &udid]))?;
    }
    let _ = Command::new("open").args(["-a", "Simulator"]).status();
    Ok(udid)
}

fn derived_data(project: &Project) -> PathBuf {
    project.target_dir.join("reactive/ios-derived-data")
}

/// Xcode target and scheme name: the display name without characters that
/// make shell and build-setting quoting painful.
fn xcode_name(project: &Project) -> String {
    let name: String = project
        .name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        project.lib_name.clone()
    } else {
        name
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn yaml_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

pub fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Metadata;

    fn sample_project(crate_dir: PathBuf, target_dir: PathBuf) -> Project {
        Project {
            package: "sample-app".into(),
            lib_name: "sample_app".into(),
            bin_name: None,
            version: "0.1.0".into(),
            crate_dir,
            target_dir,
            name: "Sample App".into(),
            identifier: "com.example.sample_app".into(),
            icon: None,
            metadata: Metadata::default(),
            framework_root: None,
        }
    }

    #[test]
    fn ios_target_mapping() {
        assert_eq!(
            rust_target("iphoneos", "arm64").unwrap(),
            "aarch64-apple-ios"
        );
        assert_eq!(
            rust_target("iphonesimulator", "arm64").unwrap(),
            "aarch64-apple-ios-sim"
        );
        assert_eq!(
            rust_target("iphonesimulator", "x86_64").unwrap(),
            "x86_64-apple-ios"
        );
        assert!(rust_target("iphoneos", "x86_64").is_err());
        assert!(rust_target("macosx", "arm64").is_err());
    }

    #[test]
    fn helper_version_check() {
        assert!(check_helper_version(HELPER_VERSION).is_ok());
        let err = check_helper_version("9.9.9").unwrap_err().to_string();
        assert!(err.contains("9.9.9"));
        assert!(err.contains(HELPER_VERSION));
        assert!(err.contains("REACTIVE_IOS_HELPER"));
    }

    #[test]
    fn generate_ios_uses_relative_crate_dir_and_helper() {
        let root =
            std::env::temp_dir().join(format!("reactive-ios-gen-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let crate_dir = root.join("workspace dir").join("crates").join("sample-app");
        let target_dir = root.join("workspace dir").join("custom-target");
        let ios_dir = crate_dir.join("ios");
        std::fs::create_dir_all(&crate_dir).unwrap();

        let project = sample_project(crate_dir.clone(), target_dir);
        generate_ios(&project, &ios_dir).unwrap();

        let spec = std::fs::read_to_string(ios_dir.join("project.yml")).unwrap();
        assert!(spec.contains(&format!(
            "REACTIVE_IOS_HELPER_VERSION: \"{HELPER_VERSION}\""
        )));
        assert!(spec.contains("REACTIVE_CRATE_DIR: \"$(PROJECT_DIR)/..\""));
        assert!(spec.contains("REACTIVE_PACKAGE: \"sample-app\""));
        assert!(!spec.contains(&crate_dir.to_string_lossy().to_string()));
        assert!(!ios_dir.join("build-rust.sh").exists());
        assert!(ios_dir.join("main.m").is_file());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn prepare_ios_respects_direct_xcodeproj_without_spec() {
        let root = std::env::temp_dir().join(format!(
            "reactive-ios-direct-xcodeproj-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let crate_dir = root.join("sample-app");
        let ios_dir = crate_dir.join("ios");
        let xcodeproj = ios_dir.join("SampleApp.xcodeproj");
        std::fs::create_dir_all(&xcodeproj).unwrap();
        let pbxproj = xcodeproj.join("project.pbxproj");
        std::fs::write(&pbxproj, "// hand-maintained\n").unwrap();

        let project = sample_project(crate_dir, root.join("target"));
        let prepared = prepare_ios(&project).unwrap();

        assert_eq!(prepared, ios_dir);
        assert!(!ios_dir.join("project.yml").exists());
        assert_eq!(
            std::fs::read_to_string(&pbxproj).unwrap(),
            "// hand-maintained\n"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stage_vector_xcassets_emits_universal_and_dark_imagesets_and_cleans_stale() {
        let root =
            std::env::temp_dir().join(format!("reactive-xcassets-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let crate_dir = root.join("sample-app");
        let svg = r#"<svg viewBox="0 0 24 24"><path d="M0 0h24v24H0z"/></svg>"#;
        std::fs::create_dir_all(crate_dir.join("res/default/icons")).unwrap();
        std::fs::create_dir_all(crate_dir.join("res/night/icons")).unwrap();
        std::fs::write(crate_dir.join("res/default/icons/star.svg"), svg).unwrap();
        std::fs::write(crate_dir.join("res/night/icons/star.svg"), svg).unwrap();
        std::fs::write(crate_dir.join("res/default/icons/settings.svg"), svg).unwrap();

        let assets_dir = root.join("Assets.xcassets");
        // Seed a stale reactive imageset and a non-reactive AppIcon set to verify cleanup rules.
        std::fs::create_dir_all(assets_dir.join("reactive_old.imageset")).unwrap();
        std::fs::create_dir_all(assets_dir.join("AppIcon.appiconset")).unwrap();

        let project = sample_project(crate_dir, root.join("target"));
        assert!(stage_vector_xcassets(&project, &assets_dir).unwrap());

        assert!(!assets_dir.join("reactive_old.imageset").exists());
        assert!(assets_dir.join("AppIcon.appiconset").is_dir());

        let star_json: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(assets_dir.join("reactive_icons_star.imageset/Contents.json"))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            star_json["properties"]["preserves-vector-representation"],
            serde_json::json!(true)
        );
        assert_eq!(star_json["images"].as_array().unwrap().len(), 2);
        assert_eq!(
            star_json["images"][1]["appearances"][0]["value"],
            serde_json::json!("dark")
        );

        let settings_json: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(
                assets_dir.join("reactive_icons_settings.imageset/Contents.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(settings_json["images"].as_array().unwrap().len(), 1);

        let _ = std::fs::remove_dir_all(&root);
    }
}
