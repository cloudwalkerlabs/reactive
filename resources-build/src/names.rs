/// `close`, `hero-image` → `CLOSE`, `HERO_IMAGE`
pub fn to_const_name(stem: &str) -> String {
    let s = stem.replace('-', "_").to_uppercase();
    if s.starts_with(|c: char| c.is_ascii_digit()) {
        format!("_{s}")
    } else {
        s
    }
}

/// `icons`, `hero-images` → `icons`, `hero_images`
pub fn to_mod_name(dir: &str) -> String {
    let s = dir.replace('-', "_").to_lowercase();
    if s.starts_with(|c: char| c.is_ascii_digit()) {
        format!("_{s}")
    } else {
        s
    }
}

/// `unread-messages`, `greeting` → `UnreadMessages`, `Greeting`
pub fn to_pascal_case(s: &str) -> String {
    s.split('-')
        .map(|word| {
            let mut c = word.chars();
            match c.next() {
                None => String::new(),
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            }
        })
        .collect()
}

/// `user-name`, `count` → `user_name`, `count`
pub fn to_snake_case(s: &str) -> String {
    s.replace('-', "_")
}

/// Canonical native resource name for a vector asset relative path.
///
/// Maps e.g. `icons/arrow-left.svg` → `"reactive_icons_arrow_left"`, matching
/// Android's `[a-z0-9_]` resource rules and Apple `.imageset` names while
/// avoiding collisions with host app resources such as `AppIcon`.
pub fn canonical_vector_name(relative_path: &str) -> String {
    let stripped = relative_path
        .strip_suffix(".svg")
        .or_else(|| relative_path.strip_suffix(".SVG"))
        .unwrap_or(relative_path);
    let mut out = String::from("reactive_");
    let mut prev_underscore = true;
    for ch in stripped.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower);
            prev_underscore = false;
        } else if !prev_underscore {
            out.push('_');
            prev_underscore = true;
        }
    }
    if out.ends_with('_') && out.len() > "reactive_".len() {
        out.pop();
    }
    out
}

/// Rough sanity check that a string could be a BCP-47 locale identifier.
pub fn is_valid_locale(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
