use scraper::{Html, Node};

pub fn html_text(html: &str) -> String {
    let document = Html::parse_document(html);
    let mut pending = vec![(document.tree.root(), false)];
    let mut text = String::new();
    let mut space = false;
    let mut lines = 0;

    while let Some((node, leaving)) = pending.pop() {
        match node.value() {
            Node::Element(element) => {
                let name = element.name();
                if element.attr("hidden").is_some()
                    || matches!(
                        name,
                        "head" | "script" | "style" | "template" | "noscript" | "iframe" | "svg"
                    )
                {
                    continue;
                }

                let breaks = match name {
                    "p" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => 2,
                    "address" | "article" | "br" | "div" | "hr" | "li" | "pre" | "section"
                    | "tr" => 1,
                    _ => 0,
                };
                lines = lines.max(breaks);
                space |= matches!(name, "td" | "th");

                if !leaving {
                    pending.push((node, true));
                    pending.extend(node.children().rev().map(|child| (child, false)));
                }
            }
            Node::Text(value) => {
                for character in value.chars() {
                    if character.is_ascii_whitespace() {
                        space = true;
                        continue;
                    }

                    if !text.is_empty() {
                        if lines > 0 {
                            text.extend(std::iter::repeat_n('\n', lines));
                        } else if space {
                            text.push(' ');
                        }
                    }
                    text.push(character);
                    space = false;
                    lines = 0;
                }
            }
            _ => pending.extend(node.children().rev().map(|child| (child, false))),
        }
    }
    text
}
