use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::names::{canonical_vector_name, to_const_name, to_mod_name};
use crate::svg::{lint_android_vector_subset, parse_svg_dimensions};

/// A validated SVG vector asset discovered under `res/`.
#[derive(Clone, Debug, PartialEq)]
pub struct DiscoveredVector {
    /// Canonical native resource name (e.g. `"reactive_icons_settings"`).
    pub canonical_name: String,
    /// Path relative to the qualifier directory, using `/` separators
    /// (e.g. `"icons/settings.svg"`).
    pub relative_path: String,
    /// Intrinsic logical width from `viewBox` or `width`.
    pub width: f32,
    /// Intrinsic logical height from `viewBox` or `height`.
    pub height: f32,
    /// Filesystem path to the `default/` SVG.
    pub light_path: PathBuf,
    /// Optional filesystem path to the `night/` SVG.
    pub dark_path: Option<PathBuf>,
}

/// Result of generating asset Rust code, including any build warnings.
pub struct GeneratedAssets {
    pub code: String,
    pub warnings: Vec<String>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub vectors: Vec<DiscoveredVector>,
}

/// One variant of a non-vector asset (a particular qualifier directory + file path).
struct Variant {
    /// Rust expression for `::resources::QualifierSet { … }`.
    qualifier_expr: String,
    /// Path for `include_bytes!`, relative to `CARGO_MANIFEST_DIR`.
    /// e.g. `"res/xhdpi/icons/close.png"`
    include_path: String,
    /// Image dimensions `(width, height)` if this file is a recognised image format.
    dimensions: Option<(u32, u32)>,
}

struct VectorEntry {
    canonical_name: String,
    width: f32,
    height: f32,
    light_include_path: String,
    dark_include_path: Option<String>,
    light_pdf_rel: Option<String>,
    dark_pdf_rel: Option<String>,
}

/// Recursive module tree built from the flat asset list.
#[derive(Default)]
struct ModTree {
    /// const_name (SCREAMING_SNAKE_CASE) → raster/binary variants
    assets: BTreeMap<String, Vec<Variant>>,
    /// const_name (SCREAMING_SNAKE_CASE) → vector asset
    vectors: BTreeMap<String, VectorEntry>,
    /// module_name → subtree
    children: BTreeMap<String, ModTree>,
}

fn is_svg_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
}

/// Discover and validate all `.svg` vector assets under `res_path`.
///
/// Enforces:
/// - SVGs may only live in `default/` or `night/` (rejects density/locale qualifiers).
/// - Every `night/` SVG must have a matching `default/` SVG.
/// - No two relative paths may normalize to the same canonical `reactive_*` name.
/// - Every SVG must have valid positive `viewBox` or `width`/`height` dimensions.
pub fn discover_vectors(res_path: &Path) -> io::Result<Vec<DiscoveredVector>> {
    let (vectors, _) = discover_vectors_with_warnings(res_path)?;
    Ok(vectors)
}

fn discover_vectors_with_warnings(
    res_path: &Path,
) -> io::Result<(Vec<DiscoveredVector>, Vec<String>)> {
    if !res_path.is_dir() {
        return Ok((Vec::new(), Vec::new()));
    }

    let mut light_files: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut dark_files: BTreeMap<String, PathBuf> = BTreeMap::new();

    for entry in fs::read_dir(res_path)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().into_string().unwrap_or_default();
        let qualifier_dir = entry.path();
        let mut svgs = Vec::new();
        collect_svg_files(&qualifier_dir, &qualifier_dir, &mut svgs)?;

        if svgs.is_empty() {
            continue;
        }

        match dir_name.as_str() {
            "default" => {
                for (rel, path) in svgs {
                    light_files.insert(rel, path);
                }
            }
            "night" => {
                for (rel, path) in svgs {
                    dark_files.insert(rel, path);
                }
            }
            other => {
                let (rel, _) = &svgs[0];
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "Vector asset '{other}/{rel}' is in qualifier directory '{other}'. \
                         Vector assets (.svg) only support 'default/' and 'night/' directories \
                         (no density or locale qualifiers)."
                    ),
                ));
            }
        }
    }

    // Ensure every night/ SVG has a matching default/ SVG.
    for rel in dark_files.keys() {
        if !light_files.contains_key(rel) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "Night vector asset 'night/{rel}' has no matching 'default/{rel}' variant."
                ),
            ));
        }
    }

    // Check canonical name collisions and parse dimensions + Android subset lints.
    let mut seen_names: BTreeMap<String, String> = BTreeMap::new();
    let mut vectors = Vec::new();
    let mut warnings = Vec::new();

    for (rel, light_path) in light_files {
        let canonical = canonical_vector_name(&rel);
        if let Some(prev_rel) = seen_names.insert(canonical.clone(), rel.clone()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "Vector asset name collision: '{prev_rel}' and '{rel}' both map to \
                     canonical name '{canonical}'."
                ),
            ));
        }

        let light_content = fs::read_to_string(&light_path)?;
        let (width, height) = parse_svg_dimensions(&light_content, &light_path)?;
        warnings.extend(lint_android_vector_subset(&light_content, &light_path));

        let dark_path = dark_files.remove(&rel);
        if let Some(ref dp) = dark_path {
            let dark_content = fs::read_to_string(dp)?;
            let _ = parse_svg_dimensions(&dark_content, dp)?;
            warnings.extend(lint_android_vector_subset(&dark_content, dp));
        }

        vectors.push(DiscoveredVector {
            canonical_name: canonical,
            relative_path: rel,
            width,
            height,
            light_path,
            dark_path,
        });
    }

    Ok((vectors, warnings))
}

fn collect_svg_files(
    dir: &Path,
    qualifier_dir: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        let path = entry.path();
        if ft.is_dir() {
            collect_svg_files(&path, qualifier_dir, out)?;
        } else if ft.is_file() && is_svg_path(&path) {
            let relative = path.strip_prefix(qualifier_dir).unwrap();
            let key = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            out.push((key, path));
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn gen_assets(res_path: &Path, res_dir: &str) -> io::Result<GeneratedAssets> {
    gen_assets_with_pdfs(res_path, res_dir, None)
}

pub fn gen_assets_with_pdfs(
    res_path: &Path,
    res_dir: &str,
    pdf_out_dir: Option<&Path>,
) -> io::Result<GeneratedAssets> {
    let (vectors, warnings) = discover_vectors_with_warnings(res_path)?;

    let mut map: BTreeMap<String, Vec<Variant>> = BTreeMap::new();

    for entry in fs::read_dir(res_path)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().into_string().unwrap_or_default();
        let Some(qualifier_expr) = parse_qualifier_expr(&dir_name) else {
            continue;
        };
        let qualifier_dir = entry.path();
        collect_asset_files(
            &qualifier_dir,
            &qualifier_dir,
            res_dir,
            &dir_name,
            &qualifier_expr,
            &mut map,
        )?;
    }

    let mut root = ModTree::default();
    for (key, variants) in map {
        insert_into_tree(&mut root, &key, variants);
    }

    for v in &vectors {
        let light_include_path = format!("{res_dir}/default/{}", v.relative_path);
        let dark_include_path = v
            .dark_path
            .as_ref()
            .map(|_| format!("{res_dir}/night/{}", v.relative_path));

        let (light_pdf_rel, dark_pdf_rel) = if let Some(out_dir) = pdf_out_dir {
            let pdf_dir = out_dir.join("vector_pdfs");
            fs::create_dir_all(&pdf_dir)?;
            let light_name = format!("{}.pdf", v.canonical_name);
            let light_ok = convert_svg_to_pdf_file(&v.light_path, &pdf_dir.join(&light_name))?;
            let dark_rel = if let Some(ref dark_path) = v.dark_path {
                let dark_name = format!("{}_dark.pdf", v.canonical_name);
                if convert_svg_to_pdf_file(dark_path, &pdf_dir.join(&dark_name))? {
                    Some(format!("vector_pdfs/{dark_name}"))
                } else {
                    None
                }
            } else {
                None
            };
            (
                if light_ok {
                    Some(format!("vector_pdfs/{light_name}"))
                } else {
                    None
                },
                dark_rel,
            )
        } else {
            (None, None)
        };

        insert_vector_into_tree(
            &mut root,
            &v.relative_path,
            VectorEntry {
                canonical_name: v.canonical_name.clone(),
                width: v.width,
                height: v.height,
                light_include_path,
                dark_include_path,
                light_pdf_rel,
                dark_pdf_rel,
            },
        );
    }

    let mut out = String::new();
    writeln!(out, "pub mod assets {{").unwrap();
    emit_tree(&root, &mut out, 1);
    writeln!(out, "}}").unwrap();

    Ok(GeneratedAssets {
        code: out,
        warnings,
        vectors,
    })
}

#[cfg(target_os = "macos")]
fn convert_svg_to_pdf_file(svg_path: &Path, pdf_path: &Path) -> io::Result<bool> {
    let svg_str = fs::read_to_string(svg_path)?;
    let options = svg2pdf::usvg::Options::default();
    let tree = svg2pdf::usvg::Tree::from_str(&svg_str, &options).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "failed to parse SVG '{}' for macOS PDF fallback: {e}",
                svg_path.display()
            ),
        )
    })?;
    let pdf = svg2pdf::to_pdf(
        &tree,
        svg2pdf::ConversionOptions::default(),
        svg2pdf::PageOptions::default(),
    )
    .map_err(|e| {
        io::Error::other(format!(
            "failed to convert SVG '{}' to PDF: {e}",
            svg_path.display()
        ))
    })?;
    fs::write(pdf_path, pdf)?;
    Ok(true)
}

#[cfg(not(target_os = "macos"))]
fn convert_svg_to_pdf_file(_svg_path: &Path, _pdf_path: &Path) -> io::Result<bool> {
    Ok(false)
}

/// Walk `dir` recursively, collecting non-SVG files into `map`.
fn collect_asset_files(
    dir: &Path,
    qualifier_dir: &Path,
    res_dir: &str,
    dir_name: &str,
    qualifier_expr: &str,
    map: &mut BTreeMap<String, Vec<Variant>>,
) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let path = entry.path();

        if file_type.is_dir() {
            collect_asset_files(&path, qualifier_dir, res_dir, dir_name, qualifier_expr, map)?;
        } else if file_type.is_file() && !is_svg_path(&path) {
            let relative = path.strip_prefix(qualifier_dir).unwrap();
            let asset_key = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");

            let include_path = format!("{res_dir}/{dir_name}/{asset_key}");
            let dimensions = read_image_dimensions(&path);
            map.entry(asset_key).or_default().push(Variant {
                qualifier_expr: qualifier_expr.to_owned(),
                include_path,
                dimensions,
            });
        }
    }
    Ok(())
}

/// Insert a raster/binary asset into the module tree, splitting `key` on `/`.
fn insert_into_tree(tree: &mut ModTree, key: &str, variants: Vec<Variant>) {
    let parts: Vec<&str> = key.splitn(2, '/').collect();
    match parts.as_slice() {
        [file] => {
            let const_name = to_const_name(
                Path::new(file)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(file),
            );
            tree.assets.entry(const_name).or_default().extend(variants);
        }
        [dir, rest] => {
            let mod_name = to_mod_name(dir);
            insert_into_tree(tree.children.entry(mod_name).or_default(), rest, variants);
        }
        _ => {}
    }
}

/// Insert a vector asset into the module tree, splitting `key` on `/`.
fn insert_vector_into_tree(tree: &mut ModTree, key: &str, entry: VectorEntry) {
    let parts: Vec<&str> = key.splitn(2, '/').collect();
    match parts.as_slice() {
        [file] => {
            let const_name = to_const_name(
                Path::new(file)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(file),
            );
            tree.vectors.insert(const_name, entry);
        }
        [dir, rest] => {
            let mod_name = to_mod_name(dir);
            insert_vector_into_tree(tree.children.entry(mod_name).or_default(), rest, entry);
        }
        _ => {}
    }
}

fn emit_tree(tree: &ModTree, out: &mut String, depth: usize) {
    let indent = "    ".repeat(depth);
    for (const_name, variants) in &tree.assets {
        emit_asset_const(const_name, variants, out, depth);
    }
    for (const_name, vector) in &tree.vectors {
        emit_vector_const(const_name, vector, out, depth);
    }
    for (mod_name, child) in &tree.children {
        writeln!(out, "{indent}pub mod {mod_name} {{").unwrap();
        emit_tree(child, out, depth + 1);
        writeln!(out, "{indent}}}").unwrap();
    }
}

fn emit_vector_const(name: &str, v: &VectorEntry, out: &mut String, depth: usize) {
    let indent = "    ".repeat(depth);
    let i2 = "    ".repeat(depth + 1);

    writeln!(
        out,
        "{indent}pub const {name}: ::resources::VectorAsset = ::resources::VectorAsset {{"
    )
    .unwrap();
    writeln!(out, "{i2}name: {:?},", v.canonical_name).unwrap();
    writeln!(out, "{i2}width: {:?}_f32,", v.width).unwrap();
    writeln!(out, "{i2}height: {:?}_f32,", v.height).unwrap();

    // SVG bytes: omitted on Android and iOS (native compiled resources), embedded on desktop.
    writeln!(out, "{i2}light_bytes: {{").unwrap();
    writeln!(
        out,
        "{i2}    #[cfg(any(target_os = \"android\", target_os = \"ios\"))]"
    )
    .unwrap();
    writeln!(out, "{i2}    {{ None }}").unwrap();
    writeln!(
        out,
        "{i2}    #[cfg(not(any(target_os = \"android\", target_os = \"ios\")))]"
    )
    .unwrap();
    writeln!(
        out,
        "{i2}    {{ Some(include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{}\"))) }}",
        v.light_include_path
    )
    .unwrap();
    writeln!(out, "{i2}}},").unwrap();

    match &v.dark_include_path {
        Some(dark_path) => {
            writeln!(out, "{i2}dark_bytes: {{").unwrap();
            writeln!(
                out,
                "{i2}    #[cfg(any(target_os = \"android\", target_os = \"ios\"))]"
            )
            .unwrap();
            writeln!(out, "{i2}    {{ None }}").unwrap();
            writeln!(
                out,
                "{i2}    #[cfg(not(any(target_os = \"android\", target_os = \"ios\")))]"
            )
            .unwrap();
            writeln!(
                out,
                "{i2}    {{ Some(include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{dark_path}\"))) }}"
            )
            .unwrap();
            writeln!(out, "{i2}}},").unwrap();
        }
        None => {
            writeln!(out, "{i2}dark_bytes: None,").unwrap();
        }
    }

    match &v.light_pdf_rel {
        Some(pdf_rel) => {
            writeln!(out, "{i2}light_pdf_bytes: {{").unwrap();
            writeln!(out, "{i2}    #[cfg(target_os = \"macos\")]").unwrap();
            writeln!(
                out,
                "{i2}    {{ Some(include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{pdf_rel}\"))) }}"
            )
            .unwrap();
            writeln!(out, "{i2}    #[cfg(not(target_os = \"macos\"))]").unwrap();
            writeln!(out, "{i2}    {{ None }}").unwrap();
            writeln!(out, "{i2}}},").unwrap();
        }
        None => {
            writeln!(out, "{i2}light_pdf_bytes: None,").unwrap();
        }
    }

    match &v.dark_pdf_rel {
        Some(pdf_rel) => {
            writeln!(out, "{i2}dark_pdf_bytes: {{").unwrap();
            writeln!(out, "{i2}    #[cfg(target_os = \"macos\")]").unwrap();
            writeln!(
                out,
                "{i2}    {{ Some(include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{pdf_rel}\"))) }}"
            )
            .unwrap();
            writeln!(out, "{i2}    #[cfg(not(target_os = \"macos\"))]").unwrap();
            writeln!(out, "{i2}    {{ None }}").unwrap();
            writeln!(out, "{i2}}},").unwrap();
        }
        None => {
            writeln!(out, "{i2}dark_pdf_bytes: None,").unwrap();
        }
    }

    writeln!(out, "{indent}}};").unwrap();
}

fn emit_asset_const(name: &str, variants: &[Variant], out: &mut String, depth: usize) {
    let indent = "    ".repeat(depth);
    let i2 = "    ".repeat(depth + 1);
    let i3 = "    ".repeat(depth + 2);

    let (default, rest) = variants
        .split_first()
        .expect("asset must have at least one variant");

    writeln!(
        out,
        "{indent}pub static {name}: &::resources::AssetDescriptor<::resources::BinaryData> = \
         &::resources::AssetDescriptor {{"
    )
    .unwrap();

    writeln!(out, "{i2}default_variant: ::resources::AssetVariant {{").unwrap();
    writeln!(out, "{i3}qualifiers: {},", default.qualifier_expr).unwrap();
    writeln!(
        out,
        "{i3}value: {},",
        binary_data_expr(&default.include_path, default.dimensions)
    )
    .unwrap();
    writeln!(out, "{i2}}},").unwrap();

    writeln!(out, "{i2}other_variants: ::std::borrow::Cow::Borrowed(&[").unwrap();
    for v in rest {
        writeln!(out, "{i3}::resources::AssetVariant {{").unwrap();
        writeln!(out, "{i3}    qualifiers: {},", v.qualifier_expr).unwrap();
        writeln!(
            out,
            "{i3}    value: {},",
            binary_data_expr(&v.include_path, v.dimensions)
        )
        .unwrap();
        writeln!(out, "{i3}}},").unwrap();
    }
    writeln!(out, "{i2}]),").unwrap();
    writeln!(out, "{indent}}};").unwrap();
}

/// Build a `::resources::BinaryData` expression for a given asset.
fn binary_data_expr(include_path: &str, dimensions: Option<(u32, u32)>) -> String {
    let bytes =
        format!("include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{include_path}\"))");
    match dimensions {
        Some((w, h)) => {
            format!("::resources::BinaryData::Image {{ data: {bytes}, width: {w}, height: {h} }}")
        }
        None => format!("::resources::BinaryData::Unknown({bytes})"),
    }
}

/// Try to read the pixel dimensions of a recognised image file.
///
/// Delegates to the `imagesize` crate; returns `None` for unrecognised formats.
fn read_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    let size = imagesize::size(path).ok()?;
    Some((size.width as u32, size.height as u32))
}

/// Parse a qualifier directory name into a Rust `QualifierSet { … }` expression.
fn parse_qualifier_expr(dir_name: &str) -> Option<String> {
    if dir_name == "default" {
        return Some(
            "::resources::QualifierSet { locale: None, density: None, color_scheme: None }".into(),
        );
    }

    let mut locale_parts: Vec<&str> = Vec::new();
    let mut density = "None".to_string();
    let mut color_scheme = "None".to_string();
    let mut matched = false;

    for token in dir_name.split('-') {
        match token {
            "ldpi" => {
                density = "Some(::resources::Density::Ldpi)".into();
                matched = true;
            }
            "mdpi" => {
                density = "Some(::resources::Density::Mdpi)".into();
                matched = true;
            }
            "hdpi" => {
                density = "Some(::resources::Density::Hdpi)".into();
                matched = true;
            }
            "xhdpi" => {
                density = "Some(::resources::Density::Xhdpi)".into();
                matched = true;
            }
            "xxhdpi" => {
                density = "Some(::resources::Density::Xxhdpi)".into();
                matched = true;
            }
            "xxxhdpi" => {
                density = "Some(::resources::Density::Xxxhdpi)".into();
                matched = true;
            }
            "night" => {
                color_scheme = "Some(::resources::ColorScheme::Dark)".into();
                matched = true;
            }
            t => {
                if locale_parts.is_empty() {
                    let is_lang =
                        t.len() >= 2 && t.len() <= 3 && t.chars().all(|c| c.is_ascii_lowercase());
                    if !is_lang {
                        return None;
                    }
                }
                locale_parts.push(t);
                matched = true;
            }
        }
    }

    if !matched {
        return None;
    }

    let locale = if locale_parts.is_empty() {
        "None".to_string()
    } else {
        let locale_str = locale_parts.join("-");
        format!("Some({locale_str:?})")
    };

    Some(format!(
        "::resources::QualifierSet {{ locale: {locale}, density: {density}, color_scheme: {color_scheme} }}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp_res_dir(name: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "reactive_resources_build_{name}_{}_{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn generates_vector_asset_with_dark_variant_and_canonical_names() {
        let res = temp_res_dir("basic");
        fs::create_dir_all(res.join("default/icons")).unwrap();
        fs::create_dir_all(res.join("night/icons")).unwrap();
        fs::write(
            res.join("default/icons/arrow-left.svg"),
            r#"<svg viewBox="0 0 24 24"><path d="M10 10"/></svg>"#,
        )
        .unwrap();
        fs::write(
            res.join("night/icons/arrow-left.svg"),
            r#"<svg viewBox="0 0 24 24"><path d="M10 10"/></svg>"#,
        )
        .unwrap();

        let generated = gen_assets(&res, "res").unwrap();
        assert!(generated.warnings.is_empty());
        assert_eq!(generated.vectors.len(), 1);
        assert_eq!(
            generated.vectors[0].canonical_name,
            "reactive_icons_arrow_left"
        );
        assert_eq!(generated.vectors[0].width, 24.0);
        assert_eq!(generated.vectors[0].height, 24.0);
        assert!(generated.vectors[0].dark_path.is_some());
        assert!(
            generated
                .code
                .contains("pub const ARROW_LEFT: ::resources::VectorAsset")
        );
        assert!(generated.code.contains("\"reactive_icons_arrow_left\""));
        assert!(generated.code.contains("res/default/icons/arrow-left.svg"));
        assert!(generated.code.contains("res/night/icons/arrow-left.svg"));

        let _ = fs::remove_dir_all(&res);
    }

    #[test]
    fn rejects_density_qualified_svg() {
        let res = temp_res_dir("density");
        fs::create_dir_all(res.join("xhdpi/icons")).unwrap();
        fs::write(
            res.join("xhdpi/icons/star.svg"),
            r#"<svg viewBox="0 0 24 24"></svg>"#,
        )
        .unwrap();

        let err = gen_assets(&res, "res").err().unwrap();
        assert!(err.to_string().contains("xhdpi"));
        assert!(err.to_string().contains("default/"));

        let _ = fs::remove_dir_all(&res);
    }

    #[test]
    fn rejects_orphan_night_svg() {
        let res = temp_res_dir("orphan_night");
        fs::create_dir_all(res.join("night/icons")).unwrap();
        fs::write(
            res.join("night/icons/moon.svg"),
            r#"<svg viewBox="0 0 24 24"></svg>"#,
        )
        .unwrap();

        let err = gen_assets(&res, "res").err().unwrap();
        assert!(err.to_string().contains("default/icons/moon.svg"));

        let _ = fs::remove_dir_all(&res);
    }

    #[test]
    fn rejects_canonical_name_collision() {
        let res = temp_res_dir("collision");
        fs::create_dir_all(res.join("default/icons")).unwrap();
        fs::write(
            res.join("default/icons/star-filled.svg"),
            r#"<svg viewBox="0 0 24 24"></svg>"#,
        )
        .unwrap();
        fs::write(
            res.join("default/icons/star_filled.svg"),
            r#"<svg viewBox="0 0 24 24"></svg>"#,
        )
        .unwrap();

        let err = gen_assets(&res, "res").err().unwrap();
        assert!(err.to_string().contains("collision"));
        assert!(err.to_string().contains("reactive_icons_star_filled"));

        let _ = fs::remove_dir_all(&res);
    }

    #[test]
    fn emits_android_subset_lint_warnings() {
        let res = temp_res_dir("lint");
        fs::create_dir_all(res.join("default/icons")).unwrap();
        fs::write(
            res.join("default/icons/blur.svg"),
            r#"<svg viewBox="0 0 24 24"><filter id="f"/><text>A</text></svg>"#,
        )
        .unwrap();

        let generated = gen_assets(&res, "res").unwrap();
        assert_eq!(generated.warnings.len(), 2);
        assert!(generated.warnings.iter().any(|w| w.contains("<filter>")));
        assert!(generated.warnings.iter().any(|w| w.contains("<text>")));

        let _ = fs::remove_dir_all(&res);
    }
}
