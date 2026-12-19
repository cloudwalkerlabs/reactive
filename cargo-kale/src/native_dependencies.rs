//! Discover build-time companion artifacts declared by Cargo components.

use crate::{project::cargo, util::output};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::process::Command;

const SCHEMA: u32 = 1;

#[derive(clap::Args)]
pub(crate) struct Args {
    /// Cargo package to build.
    #[arg(short, long)]
    package: String,
    /// Cargo manifest to start from.
    #[arg(long)]
    manifest_path: Option<PathBuf>,
    /// Rust target triple for the native build.
    #[arg(long)]
    target: String,
    /// Features enabled for this Cargo build.
    #[arg(short = 'F', long)]
    features: Vec<String>,
    /// Build without the Cargo package's default features.
    #[arg(long)]
    no_default_features: bool,
    /// Enable all Cargo features.
    #[arg(long)]
    all_features: bool,
}

#[derive(Deserialize)]
struct CargoMetadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    metadata: serde_json::Value,
}

impl Package {
    fn component_metadata(&self) -> Option<&serde_json::Value> {
        self.metadata.pointer("/kale/component")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Component {
    schema: u32,
    #[serde(default)]
    android_maven: Vec<String>,
}

#[derive(Debug, Serialize)]
struct NativeDependencies {
    schema: u32,
    android_maven: Vec<MavenDependency>,
}

#[derive(Debug, Serialize)]
struct MavenDependency {
    coordinate: String,
    packages: BTreeSet<String>,
}

pub(crate) fn print(args: &Args) -> Result<()> {
    let output = discover(args)?;
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}

fn discover(args: &Args) -> Result<NativeDependencies> {
    let mut tree = Command::new(cargo());
    tree.args([
        "tree",
        "--package",
        &args.package,
        "--target",
        &args.target,
        "--edges",
        "normal,no-proc-macro",
        "--prefix",
        "none",
        "--format",
        "{p}",
        "--color",
        "never",
    ]);
    args.apply_manifest_and_features(&mut tree);
    let tree = output(&mut tree)?;

    // Cargo metadata describes packages across the workspace, including features
    // enabled by other members. Use the selected app's normal dependency tree
    // for membership, and Cargo metadata for each package's declaration.
    let mut metadata = Command::new(cargo());
    metadata.args([
        "metadata",
        "--format-version",
        "1",
        "--filter-platform",
        &args.target,
    ]);
    args.apply_manifest_and_features(&mut metadata);
    let metadata: CargoMetadata =
        serde_json::from_str(&output(&mut metadata)?).context("parse Cargo metadata")?;

    resolve(&tree, &metadata)
}

impl Args {
    fn apply_manifest_and_features(&self, command: &mut Command) {
        if let Some(path) = &self.manifest_path {
            command.arg("--manifest-path").arg(path);
        }
        for features in &self.features {
            command.arg("--features").arg(features);
        }
        if self.no_default_features {
            command.arg("--no-default-features");
        }
        if self.all_features {
            command.arg("--all-features");
        }
    }
}

fn resolve(tree: &str, metadata: &CargoMetadata) -> Result<NativeDependencies> {
    // A Cargo tree row starts with the package's name and version, optionally
    // followed by a source and/or the deduplication marker. Treat collisions as
    // ambiguous when they can influence native dependency selection.
    let mut candidates: HashMap<(&str, &str), Vec<&Package>> = HashMap::new();
    for package in &metadata.packages {
        candidates
            .entry((&package.name, &package.version))
            .or_default()
            .push(package);
    }

    let mut selected = BTreeSet::new();
    let mut modules: BTreeMap<(String, String), MavenDependency> = BTreeMap::new();
    for row in tree.lines() {
        let mut fields = row.split_whitespace();
        let name = fields.next();
        let version = fields.next().and_then(|value| value.strip_prefix('v'));
        let (Some(name), Some(version)) = (name, version) else {
            bail!("unrecognized Cargo dependency tree entry: {row}");
        };
        if !selected.insert((name, version)) {
            continue;
        }

        let candidates = candidates
            .get(&(name, version))
            .with_context(|| format!("Cargo metadata is missing dependency {name} {version}"))?;
        if !candidates
            .iter()
            .any(|package| package.component_metadata().is_some())
        {
            continue;
        }
        let [package] = candidates.as_slice() else {
            let mut ids: Vec<_> = candidates
                .iter()
                .map(|package| package.id.as_str())
                .collect();
            ids.sort_unstable();
            bail!(
                "ambiguous Cargo package {name} {version}: {}",
                ids.join(", ")
            );
        };
        let metadata = package
            .component_metadata()
            .expect("component metadata present");
        let component: Component = serde_json::from_value(metadata.clone()).with_context(|| {
            format!(
                "invalid [package.metadata.kale.component] in {}",
                package.id
            )
        })?;
        if component.schema != SCHEMA {
            bail!(
                "unsupported component schema {} in {} (expected {SCHEMA})",
                component.schema,
                package.id
            );
        }

        for coordinate in &component.android_maven {
            let (group, artifact) = maven_module(coordinate)
                .with_context(|| format!("invalid Maven coordinate in {}", package.id))?;
            let dependency = modules
                .entry((group.to_owned(), artifact.to_owned()))
                .or_insert_with(|| MavenDependency {
                    coordinate: coordinate.clone(),
                    packages: BTreeSet::new(),
                });
            if dependency.coordinate != *coordinate {
                bail!(
                    "conflicting Maven declarations: {} from {}; {} from {}",
                    dependency.coordinate,
                    dependency
                        .packages
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", "),
                    coordinate,
                    package.id
                );
            }
            dependency.packages.insert(package.id.clone());
        }
    }

    Ok(NativeDependencies {
        schema: SCHEMA,
        android_maven: modules.into_values().collect(),
    })
}

fn maven_module(coordinate: &str) -> Result<(&str, &str)> {
    let parts: Vec<_> = coordinate.split(':').collect();
    if let [group, artifact, _] = parts.as_slice()
        && parts.iter().all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        })
    {
        return Ok((group, artifact));
    }
    bail!("expected a fixed group:artifact:version, got {coordinate:?}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reports_ambiguous_cargo_package_origins() {
        let metadata = serde_json::from_value(json!({
            "packages": [
                {
                    "id": "path+file:///first/widget#0.1.0", "name": "widget", "version": "0.1.0",
                    "metadata": { "kale": { "component": { "schema": 1 } } }
                },
                {
                    "id": "registry+https://example.com/index#widget@0.1.0",
                    "name": "widget", "version": "0.1.0", "metadata": null
                }
            ]
        }))
        .unwrap();
        let error = resolve("widget v0.1.0", &metadata).unwrap_err().to_string();
        assert!(
            error.contains("ambiguous Cargo package widget 0.1.0"),
            "{error}"
        );
        assert!(error.contains("file:///first/widget"), "{error}");
        assert!(error.contains("https://example.com/index"), "{error}");
    }

    #[test]
    fn reports_unsupported_component_schema() {
        let metadata = serde_json::from_value(json!({
            "packages": [{
                "id": "path+file:///widget#0.1.0", "name": "widget", "version": "0.1.0",
                "metadata": { "kale": { "component": { "schema": 2 } } }
            }]
        }))
        .unwrap();
        let error = resolve("widget v0.1.0", &metadata).unwrap_err().to_string();
        assert!(
            error.contains("unsupported component schema 2") && error.contains("file:///widget"),
            "{error}"
        );
    }
}
