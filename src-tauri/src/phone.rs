//! Phone calls through the user's own phone: "call Mom", "dial 98765 43210".
//! The call is placed by opening a `tel:` link. On Windows, Phone Link handles those and dials through a
//! paired Android phone or iPhone; on macOS, FaceTime places it through a nearby iPhone (Continuity).

use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Contact {
    pub name: String,
    pub number: String,
}

#[derive(Debug, PartialEq)]
pub enum Callee {
    Number(String),
    Contact(Contact),
    /// Several contacts match: ask which one.
    Ambiguous(Vec<Contact>),
    /// Not a number and not in the list: Phone Link's own contacts may have it.
    Unknown(String),
}

static CALL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:please\s+|can you\s+|could you\s+)?(?:call|dial|phone|ring(?:\s+up)?|(?:make|place|start)\s+a\s+(?:phone\s+)?call\s+to|give)\s+(?P<who>.+?)(?:\s+a\s+(?:call|ring))?(?:\s+(?:on|using|with|via|from|through)\s+(?:my\s+)?(?:phone|mobile|cell|phone\s*link|iphone|android))?(?:\s+please)?[.!?]*$",
    )
    .unwrap()
});

/// Words after "call" that mean something other than a person: "call it a day", "call this function".
const NOT_A_CALLEE: [&str; 9] = ["it", "this", "that", "them", "me", "the function", "a function", "an api", "back later"];

/// Who a request asks to call, if it is a call request.
pub fn parse_call(text: &str) -> Option<String> {
    let c = CALL_RE.captures(text.trim())?;
    let who = c["who"].trim().trim_end_matches(['.', ',', '!', '?']).trim();
    let lower = who.to_lowercase();
    if who.is_empty() || who.len() > 60 || NOT_A_CALLEE.iter().any(|w| lower == *w || lower.starts_with(&format!("{w} "))) {
        return None;
    }
    // "give X a call" needs the "a call" part.
    if text.trim().to_lowercase().starts_with("give") && !text.to_lowercase().contains(" a call") && !text.to_lowercase().contains(" a ring") {
        return None;
    }
    Some(who.to_string())
}

/// A number said in words or digits: "98765 43210", "+44 20 7946 0958", "nine eight double seven …".
pub fn spoken_number(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut repeat = 1;
    let cleaned = s.to_lowercase().replace(['-', '(', ')', '.', ','], " ");
    for word in cleaned.split_whitespace() {
        let digit = match word {
            "zero" | "oh" | "o" => Some('0'),
            "one" => Some('1'),
            "two" => Some('2'),
            "three" => Some('3'),
            "four" => Some('4'),
            "five" => Some('5'),
            "six" => Some('6'),
            "seven" => Some('7'),
            "eight" => Some('8'),
            "nine" => Some('9'),
            _ => None,
        };
        if let Some(d) = digit {
            for _ in 0..repeat {
                out.push(d);
            }
            repeat = 1;
            continue;
        }
        match word {
            "double" => repeat = 2,
            "triple" => repeat = 3,
            "plus" if out.is_empty() => out.push('+'),
            w if w.starts_with('+') && out.is_empty() && w[1..].chars().all(|c| c.is_ascii_digit()) && w.len() > 1 => out.push_str(w),
            w if w.chars().all(|c| c.is_ascii_digit()) => {
                for _ in 0..repeat {
                    out.push_str(w);
                }
                repeat = 1;
            }
            _ => return None,
        }
    }
    let digits = out.chars().filter(char::is_ascii_digit).count();
    (3..=15).contains(&digits).then_some(out)
}

/// The contacts list from settings: one per line, `Mom = +91 98765 43210` (also `:` or `,`).
pub fn parse_contacts(text: &str) -> Vec<Contact> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let i = line.rfind(['=', ':', ','])?;
            let (name, number) = (line[..i].trim(), line[i + 1..].trim());
            let digits = number.chars().filter(char::is_ascii_digit).count();
            (!name.is_empty() && digits >= 3).then(|| Contact { name: name.to_string(), number: number.to_string() })
        })
        .collect()
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .replace(['.', ',', '\'', '’'], " ")
        .split_whitespace()
        .filter(|w| !matches!(*w, "my" | "the" | "s" | "mobile" | "phone" | "number" | "cell"))
        .map(String::from)
        .collect()
}

/// Work out who "call <who>" means.
pub fn resolve(who: &str, contacts: &[Contact]) -> Callee {
    if let Some(n) = spoken_number(who) {
        return Callee::Number(n);
    }
    let want = words(who);
    if want.is_empty() {
        return Callee::Unknown(who.to_string());
    }
    let exact: Vec<&Contact> = contacts.iter().filter(|c| words(&c.name) == want).collect();
    // Otherwise every word said starts a word of the name: "call Sam" → "Sam Carter".
    let hits: Vec<&Contact> = if exact.is_empty() {
        contacts
            .iter()
            .filter(|c| {
                let name = words(&c.name);
                want.iter().all(|w| name.iter().any(|n| n.starts_with(w.as_str())))
            })
            .collect()
    } else {
        exact
    };
    match hits.len() {
        0 => Callee::Unknown(who.to_string()),
        1 => Callee::Contact(hits[0].clone()),
        _ => Callee::Ambiguous(hits.into_iter().take(5).cloned().collect()),
    }
}

/// The `tel:` link for a number: only + and digits.
pub fn tel_uri(number: &str) -> Option<String> {
    let mut n: String = number.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
    if n.rfind('+').is_some_and(|i| i > 0) {
        n.retain(|c| c != '+');
    }
    let digits = n.chars().filter(char::is_ascii_digit).count();
    (3..=15).contains(&digits).then(|| format!("tel:{n}"))
}

/// Place the call: hands the number to Phone Link (Windows) or FaceTime (macOS).
pub fn dial(number: &str) -> anyhow::Result<()> {
    let uri = tel_uri(number).ok_or_else(|| anyhow::anyhow!("“{number}” isn't a phone number"))?;
    crate::apps::open_uri(&uri)
}

/// The contacts saved in settings.
pub fn contacts() -> Vec<Contact> {
    parse_contacts(&crate::config::load().phone_contacts)
}

/// "Call Mom (+91 98765 43210)", for the review prompt.
pub fn describe(who: &str) -> String {
    match resolve(who, &contacts()) {
        Callee::Contact(c) => format!("Call {} ({})", c.name, c.number),
        Callee::Number(n) => format!("Call {n}"),
        _ => format!("Call {who}"),
    }
}

/// What the app that places calls is called here, for messages.
pub const CALLER_APP: &str = if cfg!(windows) {
    "Phone Link"
} else if cfg!(target_os = "macos") {
    "FaceTime"
} else {
    "your calling app"
};

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Vec<Contact> {
        parse_contacts("Mom = +91 98765 43210\nSam Carter: 020 7946 0958\nSam Lee, 555 0100\nbad line\nDr. Rao = 080-1234-5678")
    }

    #[test]
    fn finds_call_requests() {
        assert_eq!(parse_call("Call Mom.").as_deref(), Some("Mom"));
        assert_eq!(parse_call("please dial 98765 43210").as_deref(), Some("98765 43210"));
        assert_eq!(parse_call("call Sam Carter on my phone").as_deref(), Some("Sam Carter"));
        assert_eq!(parse_call("Give Mom a call").as_deref(), Some("Mom"));
        assert_eq!(parse_call("make a call to Dr. Rao").as_deref(), Some("Dr. Rao"));
        assert!(parse_call("call it a day").is_none());
        assert!(parse_call("call this function twice").is_none());
        assert!(parse_call("give me the summary").is_none());
        assert!(parse_call("open YouTube").is_none());
    }

    #[test]
    fn reads_numbers() {
        assert_eq!(spoken_number("98765 43210").as_deref(), Some("9876543210"));
        assert_eq!(spoken_number("+44 20 7946 0958").as_deref(), Some("+442079460958"));
        assert_eq!(spoken_number("nine eight double seven six").as_deref(), Some("98776"));
        assert_eq!(spoken_number("plus nine one 98765").as_deref(), Some("+9198765"));
        assert!(spoken_number("Mom").is_none());
        assert!(spoken_number("12").is_none());
    }

    #[test]
    fn resolves_contacts() {
        let b = book();
        assert_eq!(b.len(), 4);
        assert!(matches!(resolve("mom", &b), Callee::Contact(c) if c.number == "+91 98765 43210"));
        assert!(matches!(resolve("my mom's phone", &b), Callee::Contact(c) if c.name == "Mom"));
        assert!(matches!(resolve("Sam", &b), Callee::Ambiguous(v) if v.len() == 2));
        assert!(matches!(resolve("sam lee", &b), Callee::Contact(c) if c.name == "Sam Lee"));
        assert!(matches!(resolve("Dr Rao", &b), Callee::Contact(_)));
        assert!(matches!(resolve("Priya", &b), Callee::Unknown(_)));
        assert!(matches!(resolve("98765 43210", &b), Callee::Number(n) if n == "9876543210"));
    }

    #[test]
    fn builds_tel_links() {
        assert_eq!(tel_uri("+91 98765-43210").as_deref(), Some("tel:+919876543210"));
        assert_eq!(tel_uri("(020) 7946 0958").as_deref(), Some("tel:02079460958"));
        assert_eq!(tel_uri("12"), None);
        assert_eq!(tel_uri("98+765"), Some("tel:98765".into()));
    }
}
