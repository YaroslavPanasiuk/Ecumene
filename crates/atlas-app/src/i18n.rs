//! Short names for translation.

use gettextrs::{LocaleCategory, bind_textdomain_codeset, bindtextdomain, setlocale, textdomain};

const DOMAIN: &str = "ecumene";

/// Finds the installed translations. Without them the program speaks English.
pub fn init() {
    let Some(dir) = option_env!("ECUMENE_LOCALEDIR") else { return };
    setlocale(LocaleCategory::LcAll, "");
    let ready = bindtextdomain(DOMAIN, dir)
        .and_then(|_| bind_textdomain_codeset(DOMAIN, "UTF-8"))
        .and_then(|_| textdomain(DOMAIN));
    if let Err(error) = ready {
        gtk::glib::g_warning!("ecumene", "no translations: {error}");
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_are_filled_in_order() {
        assert_eq!(trf("{} holds {}", &["A", "{}"]), "A holds {}");
        assert_eq!(trf("{} and {}", &["A"]), "A and ");
    }
}
