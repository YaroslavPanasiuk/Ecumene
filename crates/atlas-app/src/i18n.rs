//! Short names for translation.

pub fn tr(text: &str) -> String {
    gettextrs::gettext(text)
}

/// Translates, then fills each `{}` in turn.
pub fn trf(text: &str, args: &[&str]) -> String {
    let translated = tr(text);
    let mut parts = translated.split("{}");
    let mut out = parts.next().unwrap_or_default().to_string();
    let mut args = args.iter();
    for part in parts {
        out.push_str(args.next().unwrap_or(&""));
        out.push_str(part);
    }
    out
}
