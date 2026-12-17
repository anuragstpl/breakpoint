//! Everyday commands that need no model: "make it bigger", "scroll down", "open Chrome", "write who are you".
//! Each is a fixed list of key presses, typing, scrolling or an app launch, so it runs at once instead
//! of waiting seconds for a model turn. Anything that does not match exactly goes to the model.

use regex::Regex;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Press(Vec<String>),
    Type(String),
    /// Clicks; positive is up.
    Scroll(i32),
    Open(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub done: String,
    pub steps: Vec<Step>,
}

const SCROLL: i32 = 5;
const SCROLL_A_LOT: i32 = 15;
const VOLUME_STEPS: usize = 5;
const MAX_COMMAND: usize = 200;
const AGAIN_WINDOW: Duration = Duration::from_secs(15);

const MAC: bool = cfg!(target_os = "macos");

fn k(keys: &[&str]) -> Vec<Step> {
    vec![Step::Press(keys.iter().map(|s| s.to_string()).collect())]
}

fn m(win: &[&str], mac: &[&str]) -> Vec<Step> {
    if MAC { k(mac) } else { k(win) }
}

const OBJECT: &str = r"(?:\s+(?:it|this|that|the (?:page|text|file|window|tab|screen|document)))?";

static POLITE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:please|can you|could you|would you|ok(?:ay)?|now|and|then|hey)[\s,]+").unwrap());
static TRAILING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i),?\s(?:please|for me|now)$").unwrap());
static TYPE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)^(?:type|write|dictate)\s*:?\s+(?P<text>.+)$").unwrap());
static NOT_DICTATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:an?|the|my|me|some|up|down|out|about|this|that|it)\b").unwrap());
static OPEN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:open|launch|start|run)\s+(?:up\s+)?(?:the\s+)?(?P<app>[\w .+&'\-]{2,40}?)(?:\s+app)?$").unwrap());
static SEARCH_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:search|google|look up)\s+(?:the web\s+|google\s+|online\s+)?(?:for\s+)?(?P<q>.{2,150})$").unwrap()
});
static GOTO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:go to|open|visit)\s+(?P<site>(?:www\.)?[a-z0-9\-]+(?:\.[a-z0-9\-]+)*\.(?:com|org|net|io|dev|ai|in|co|uk|app|edu|gov)(?:/\S*)?)$").unwrap()
});
static AGAIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:again|once more|one more time|more|keep (?:going|scrolling)|scroll more|(?:a )?(?:little|bit) more|a little|a bit more)$").unwrap()
});
static LITTLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)little|bit").unwrap());

struct Entry {
    re: Regex,
    done: &'static str,
    steps: Vec<Step>,
}

static TABLE: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let vol = |key: &str| vec![Step::Press(vec![key.to_string()]); VOLUME_STEPS];
    let rows: Vec<(String, &'static str, Vec<Step>)> = vec![
        (format!(r"(?:zoom in|make{OBJECT} (?:bigger|larger)|bigger|enlarge{OBJECT})"), "Zoomed in.", k(&["mod", "="])),
        (format!(r"(?:zoom out|make{OBJECT} smaller|smaller)"), "Zoomed out.", k(&["mod", "-"])),
        (r"(?:reset (?:the )?zoom|normal size|actual size)".into(), "Zoom reset.", k(&["mod", "0"])),
        (r"scroll (?:down )?a lot|scroll way down".into(), "Scrolled down.", vec![Step::Scroll(-SCROLL_A_LOT)]),
        (r"scroll up a lot|scroll way up".into(), "Scrolled up.", vec![Step::Scroll(SCROLL_A_LOT)]),
        (r"scroll(?: down)?|down a bit".into(), "Scrolled down.", vec![Step::Scroll(-SCROLL)]),
        (r"scroll up|up a bit".into(), "Scrolled up.", vec![Step::Scroll(SCROLL)]),
        (r"(?:scroll |go )?(?:to )?the top".into(), "At the top.", m(&["ctrl", "home"], &["command", "up"])),
        (r"(?:scroll |go )?(?:to )?the bottom".into(), "At the bottom.", m(&["ctrl", "end"], &["command", "down"])),
        (r"(?:open )?find(?: on| in)?(?: the| this)? page|open find|find bar".into(), "Opened find.", k(&["mod", "f"])),
        (r"page down".into(), "Paged down.", k(&["pagedown"])),
        (r"page up".into(), "Paged up.", k(&["pageup"])),
        (r"go back|back".into(), "Went back.", m(&["alt", "left"], &["command", "["])),
        (r"go forward|forward".into(), "Went forward.", m(&["alt", "right"], &["command", "]"])),
        (r"(?:open )?(?:a )?new tab".into(), "Opened a new tab.", k(&["mod", "t"])),
        (r"close (?:the |this )?tab".into(), "Closed the tab.", k(&["mod", "w"])),
        (r"(?:go to )?(?:the )?next tab".into(), "Next tab.", k(&["ctrl", "tab"])),
        (r"(?:go to )?(?:the )?previous tab|last tab".into(), "Previous tab.", k(&["ctrl", "shift", "tab"])),
        (r"reopen (?:the )?(?:closed )?tab".into(), "Reopened the tab.", k(&["mod", "shift", "t"])),
        (r"(?:open )?(?:a )?new window".into(), "Opened a new window.", k(&["mod", "n"])),
        (r"(?:refresh|reload)(?: the page| it| this)?".into(), "Reloaded.", m(&["f5"], &["command", "r"])),
        (format!(r"copy{OBJECT}"), "Copied.", k(&["mod", "c"])),
        (format!(r"paste{OBJECT}"), "Pasted.", k(&["mod", "v"])),
        (format!(r"cut{OBJECT}"), "Cut.", k(&["mod", "x"])),
        (format!(r"undo{OBJECT}"), "Undone.", k(&["mod", "z"])),
        (format!(r"redo{OBJECT}"), "Redone.", m(&["ctrl", "y"], &["command", "shift", "z"])),
        (r"select all|select everything".into(), "Selected everything.", k(&["mod", "a"])),
        (format!(r"save{OBJECT}"), "Saved.", k(&["mod", "s"])),
        (format!(r"print{OBJECT}"), "Opened print.", k(&["mod", "p"])),
        (format!(r"minimi[sz]e{OBJECT}"), "Minimized.", m(&["win", "down"], &["command", "m"])),
        (format!(r"maximi[sz]e{OBJECT}"), "Maximized.", m(&["win", "up"], &["ctrl", "command", "f"])),
        (r"show (?:me )?(?:the )?desktop".into(), "Showing the desktop.", m(&["win", "d"], &["f11"])),
        (r"switch (?:windows?|apps?)".into(), "Switched windows.", m(&["alt", "tab"], &["command", "tab"])),
        (r"close (?:this |the )?window".into(), "Closed the window.", m(&["alt", "f4"], &["command", "w"])),
        (r"(?:take a )?screenshot|screen ?shot".into(), "Opened the screenshot tool.", m(&["win", "shift", "s"], &["command", "shift", "4"])),
        (r"lock (?:the )?(?:screen|computer|pc)".into(), "Locked.", m(&["win", "l"], &["ctrl", "command", "q"])),
        (r"(?:turn )?(?:the )?volume up|louder".into(), "Volume up.", vol("volumeup")),
        (r"(?:turn )?(?:the )?volume down|quieter|softer".into(), "Volume down.", vol("volumedown")),
        (r"mute|unmute".into(), "Toggled mute.", k(&["volumemute"])),
        (r"(?:play|pause|resume)(?: (?:the )?(?:music|video|song))?".into(), "Play / pause.", k(&["playpause"])),
        (r"next (?:song|track)|skip (?:song|track)".into(), "Next track.", k(&["nexttrack"])),
        (r"previous (?:song|track)".into(), "Previous track.", k(&["prevtrack"])),
        (r"(?:hit |press )?(enter|escape|tab|space|delete|backspace|home|end)(?: key)?".into(), "Pressed {0}.", vec![]),
    ];
    rows.into_iter()
        .map(|(p, done, steps)| Entry { re: Regex::new(&format!("(?i)^(?:{p})$")).unwrap(), done, steps })
        .collect()
});

fn clean(text: &str) -> String {
    let mut t = text.trim().to_string();
    loop {
        let s = POLITE.replace(&t, "").to_string();
        if s == t {
            break;
        }
        t = s;
    }
    t
}

fn tidy(text: &str) -> String {
    let t = clean(text);
    let t = t.trim_end_matches(|c: char| " .,!?".contains(c));
    TRAILING.replace(t, "").to_string()
}

/// Parse a sentence into a command, or None for the model. `can_open` says whether an app name resolves.
pub fn parse(text: &str, can_open: &dyn Fn(&str) -> bool) -> Option<Command> {
    let said = clean(text);
    if said.is_empty() || said.len() > MAX_COMMAND {
        return None;
    }
    if let Some(c) = TYPE_RE.captures(&said) {
        let mut words = c["text"].trim().to_string();
        if words.ends_with('.') && !words.ends_with("..") {
            words.pop(); // speech-to-text adds a full stop
        }
        if !words.is_empty() && !NOT_DICTATION.is_match(&words) {
            return Some(Command { done: format!("Typed “{words}”."), steps: vec![Step::Type(words)] });
        }
        return None;
    }
    let said = tidy(&said);
    for e in TABLE.iter() {
        if let Some(c) = e.re.captures(&said) {
            if e.steps.is_empty() {
                let key = c.get(1).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
                return Some(Command { done: e.done.replace("{0}", &key), steps: vec![Step::Press(vec![key])] });
            }
            return Some(Command { done: e.done.to_string(), steps: e.steps.clone() });
        }
    }
    if let Some(c) = GOTO_RE.captures(&said) {
        let site = c["site"].to_string();
        return Some(Command { done: format!("Opened {site}."), steps: vec![Step::Open(format!("https://{site}"))] });
    }
    if let Some(c) = SEARCH_RE.captures(&said) {
        let q = c["q"].trim().to_string();
        let url = format!("https://www.google.com/search?q={}", url::form_urlencoded::byte_serialize(q.as_bytes()).collect::<String>());
        return Some(Command { done: format!("Searched for “{q}”."), steps: vec![Step::Open(url)] });
    }
    if let Some(c) = OPEN_RE.captures(&said) {
        let app = c["app"].trim().to_string();
        let lower = app.to_lowercase();
        let control_words = ["menu", "tab", "button", "link", "folder", "file", "settings page", "email", "message"];
        if !control_words.iter().any(|w| lower.ends_with(w)) && can_open(&app) {
            return Some(Command { done: format!("Opened {app}."), steps: vec![Step::Open(app)] });
        }
    }
    None
}

const AGAIN_PRESSES: [&[&str]; 8] = [
    &["mod", "="],
    &["mod", "-"],
    &["volumeup"],
    &["volumedown"],
    &["pagedown"],
    &["pageup"],
    &["ctrl", "tab"],
    &["ctrl", "shift", "tab"],
];

fn repeatable(c: &Command) -> bool {
    c.steps.iter().all(|s| match s {
        Step::Scroll(_) => true,
        Step::Press(keys) => AGAIN_PRESSES.iter().any(|p| p.len() == keys.len() && p.iter().zip(keys).all(|(a, b)| a == b)),
        _ => false,
    })
}

/// Parses commands and remembers the last repeatable one, so "again" or "a little more" repeats it.
#[derive(Default)]
pub struct Recall {
    last: Option<(Command, Instant)>,
}

impl Recall {
    pub fn parse(&mut self, text: &str, can_open: &dyn Fn(&str) -> bool) -> Option<Command> {
        let said = tidy(text);
        if AGAIN.is_match(&said) {
            let (last, at) = self.last.as_mut()?;
            if at.elapsed() > AGAIN_WINDOW {
                return None;
            }
            *at = Instant::now();
            if !LITTLE.is_match(&said) {
                return Some(last.clone());
            }
            let steps = last
                .steps
                .iter()
                .map(|s| match s {
                    Step::Scroll(n) => Step::Scroll((*n as f32 / 2.0).round() as i32),
                    other => other.clone(),
                })
                .collect();
            return Some(Command { done: last.done.clone(), steps });
        }
        let cmd = parse(text, can_open)?;
        if repeatable(&cmd) {
            self.last = Some((cmd.clone(), Instant::now()));
        }
        Some(cmd)
    }
}

/// "click Save", "open the File menu", "go to the Inbox tab": the name of one control.
static CONTROL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:click(?: on)?|press|tap|hit|select|choose|open|go to|switch to)\s+(?:the\s+)?(?P<name>.{1,40}?)(?:\s+(?P<kind>button|tab|menu|link|item|option|checkbox|field))?$").unwrap()
});

pub fn control_request(text: &str) -> Option<(String, Option<String>)> {
    let said = tidy(text);
    let c = CONTROL_RE.captures(&said)?;
    Some((c["name"].trim().to_string(), c.name("kind").map(|m| m.as_str().to_lowercase())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(t: &str) -> Option<Command> {
        parse(t, &|a: &str| a.eq_ignore_ascii_case("chrome"))
    }

    #[test]
    fn everyday() {
        assert_eq!(p("Scroll down.").unwrap().steps, vec![Step::Scroll(-5)]);
        assert_eq!(p("please zoom in").unwrap().done, "Zoomed in.");
        assert_eq!(p("make it bigger").unwrap().done, "Zoomed in.");
        assert_eq!(p("press enter").unwrap().steps, vec![Step::Press(vec!["enter".into()])]);
        assert_eq!(p("write who are you.").unwrap().steps, vec![Step::Type("who are you".into())]);
        assert!(p("write an email to bob").is_none());
        assert_eq!(p("open Chrome").unwrap().steps, vec![Step::Open("Chrome".into())]);
        assert!(p("open the file menu").is_none());
        assert!(p("open photoshop").is_none());
        assert!(p("book me a flight to Delhi").is_none());
        assert!(p("go to github.com").is_some());
        assert!(p("search for rust tauri").is_some());
    }

    #[test]
    fn again() {
        let mut r = Recall::default();
        let none = |_: &str| false;
        assert!(r.parse("again", &none).is_none());
        r.parse("scroll down", &none).unwrap();
        assert_eq!(r.parse("again", &none).unwrap().steps, vec![Step::Scroll(-5)]);
        assert_eq!(r.parse("a little more", &none).unwrap().steps, vec![Step::Scroll(-3)]);
    }

    #[test]
    fn controls() {
        assert_eq!(control_request("click Save"), Some(("Save".into(), None)));
        assert_eq!(control_request("open the File menu"), Some(("File".into(), Some("menu".into()))));
    }
}
