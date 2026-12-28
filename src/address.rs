//! The addresses in notes that are handed to the desktop when someone opens them. A note can come from anywhere, so an
//! address is held to what it may ask for.

/// What a `mailto:` address may fill in. Mail programs know more, such as files to attach.
const MAIL_FIELDS: [&str; 5] = ["to", "cc", "bcc", "subject", "body"];

/// `address` as it is handed on, or `None` for one that is not opened.
pub fn to_open(address: &str, new_editor: bool) -> Option<String> {
    let (scheme, rest) = address.split_once(':')?;
    let scheme = scheme.to_ascii_lowercase();
    match scheme.as_str() {
        "http" | "https" if rest.starts_with("//") => Some(format!("{scheme}:{rest}")),
        "mailto" if new_editor => Some(mail(rest)),
        "tel" if new_editor => Some(format!("tel:{rest}")),
        _ => None,
    }
}

/// A `mailto:` address with nothing in it but [`MAIL_FIELDS`].
fn mail(rest: &str) -> String {
    let rest = rest.split('#').next().unwrap_or_default();
    let (to, fields) = rest.split_once('?').unwrap_or((rest, ""));
    let fields: Vec<String> = fields
        .split('&')
        .filter_map(|f| {
            let (name, value) = f.split_once('=')?;
            let name = name.to_ascii_lowercase();
            // A line break in a header would begin another one.
            let kept =
                MAIL_FIELDS.contains(&name.as_str()) && (name == "body" || !has_line_break(value));
            // Signs that a program may take for the start of another field.
            let value = value.replace('?', "%3F").replace(';', "%3B");
            kept.then(|| format!("{name}={value}"))
        })
        .collect();
    let to = if has_line_break(to) { "" } else { to };
    let ask = if fields.is_empty() { "" } else { "?" };
    format!("mailto:{to}{ask}{}", fields.join("&"))
}

fn has_line_break(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    value.contains(['\n', '\r']) || value.contains("%0a") || value.contains("%0d")
}

#[cfg(test)]
mod tests {
    use super::to_open;

    #[test]
    fn web_mail_and_phone_addresses_are_opened_and_nothing_else() {
        for (address, new, old) in [
            (
                "https://a.org/x?attach=1#y",
                Some("https://a.org/x?attach=1#y"),
                true,
            ),
            ("HTTP://a.org/X", Some("http://a.org/X"), true),
            ("tel:+49-30-1234", Some("tel:+49-30-1234"), false),
            ("MailTo:ann@a.org", Some("mailto:ann@a.org"), false),
            // A link never names a file for the mail program to attach.
            (
                "mailto:a@b.org?attach=/x&subject=y",
                Some("mailto:a@b.org?subject=y"),
                false,
            ),
            ("http:a", None, false),
            ("file:///home/ann/x", None, false),
            ("javascript:alert(1)", None, false),
            ("smb://host/x", None, false),
            ("made-up://org.example.Todo/milk", None, false),
            ("/home/ann/x", None, false),
            ("../x.desktop", None, false),
            ("-h", None, false),
            ("", None, false),
        ] {
            assert_eq!(to_open(address, true).as_deref(), new, "{address}");
            let before = to_open(address, false);
            assert_eq!(before.as_deref(), new.filter(|_| old), "{address}");
        }
    }
}
