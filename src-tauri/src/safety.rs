//! Which actions wait for the user's Allow. The model flags sensitive actions itself, and these rules
//! catch the obvious cases when it forgets: risky shortcuts, installers, destructive shell text, and
//! pressing controls whose names send, pay or delete.

use crate::input::normalize_keys;
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::LazyLock;

pub const ACTION_TOOLS: [&str; 10] =
    ["press", "click", "double_click", "right_click", "drag", "type_text", "press_keys", "scroll", "open", "phone_call"];

const RISKY_COMBOS: [&[&str]; 7] = [
    &["shift", "delete"],
    &["alt", "f4"],
    &["command", "q"],
    &["command", "backspace"],
    &["command", "delete"],
    &["ctrl", "shift", "delete"],
    &["ctrl", "alt", "delete"],
];

const RISKY_OPEN_SUFFIXES: [&str; 12] =
    [".exe", ".msi", ".bat", ".cmd", ".ps1", ".sh", ".command", ".app", ".scr", ".vbs", ".pkg", ".dmg"];

const RISKY_WORDS: [&str; 12] = [
    "rm -rf", "rm -r ", "del /", "rd /s", "rmdir /s", "format ", "drop table", "drop database", "shutdown",
    "mkfs", "remove-item", ":(){",
];

static RISKY_CONTROL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:call|dial|send|delete|remove|erase|discard|pay|buy|purchase|order|checkout|submit|post|publish|transfer|uninstall|reset|sign out|log out|empty trash|permanently)\b",
    )
    .unwrap()
});

pub fn risky_control(name: &str) -> bool {
    RISKY_CONTROL.is_match(name)
}

pub fn is_action(name: &str) -> bool {
    ACTION_TOOLS.contains(&name)
}

/// `control` describes the listed control the action is on, such as `button "Send"`.
pub fn needs_review(name: &str, args: &Value, confirm_all: bool, control: Option<&str>) -> bool {
    if !is_action(name) {
        return false;
    }
    // A call reaches another person straight away: always ask.
    if confirm_all || name == "phone_call" || args.get("sensitive").and_then(Value::as_bool).unwrap_or(false) {
        return true;
    }
    if let Some(c) = control {
        if matches!(name, "press" | "click" | "double_click") && risky_control(c) {
            return true;
        }
    }
    match name {
        "press_keys" => {
            let keys: Vec<String> = args
                .get("keys")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let set: HashSet<String> = normalize_keys(&keys)
                .into_iter()
                .map(|k| if k == "win" && cfg!(target_os = "macos") { "command".into() } else { k })
                .collect();
            RISKY_COMBOS.iter().any(|combo| combo.iter().all(|k| set.contains(*k)))
        }
        "open" => {
            let t = args.get("target").and_then(Value::as_str).unwrap_or("").to_lowercase();
            RISKY_OPEN_SUFFIXES.iter().any(|s| t.trim_end_matches('"').ends_with(s))
        }
        "type_text" => {
            let t = args.get("text").and_then(Value::as_str).unwrap_or("").to_lowercase();
            RISKY_WORDS.iter().any(|w| t.contains(w))
        }
        _ => false,
    }
}

/// One line for the user: what the action is, what it is on, and why.
pub fn describe(name: &str, args: &Value, control: Option<&str>) -> String {
    let s = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut text = match name {
        "click" => "Click".to_string(),
        "double_click" => "Double-click".to_string(),
        "right_click" => "Right-click".to_string(),
        "press" => "Press".to_string(),
        "drag" => "Drag".to_string(),
        "type_text" => format!("Type “{}”", crate::util::clip(&s("text"), 80)),
        "press_keys" => {
            let keys: Vec<String> = args
                .get("keys")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            format!("Press {}", keys.join("+"))
        }
        "scroll" => {
            let n = args.get("amount").and_then(Value::as_i64).unwrap_or(0);
            if n >= 0 { "Scroll up".into() } else { "Scroll down".into() }
        }
        "open" => format!("Open {}", s("target")),
        "phone_call" => crate::phone::describe(&s("who")),
        "point" => format!("Point: {}", s("label")),
        "annotate" => format!("Draw a {}", s("shape")),
        "say" => format!("Say “{}”", crate::util::clip(&s("text"), 80)),
        "wait" => "Wait".into(),
        "screenshot" => "Look at the screen".into(),
        other => other.replace('_', " "),
    };
    if let Some(c) = control {
        text.push_str(&format!(" {c}"));
    }
    let reason = s("reason");
    if !reason.is_empty() {
        text.push_str(&format!(" — {reason}"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rules() {
        assert!(needs_review("click", &json!({"x":1,"y":2,"sensitive":true}), false, None));
        assert!(!needs_review("click", &json!({"x":1,"y":2}), false, None));
        assert!(needs_review("click", &json!({}), true, None));
        assert!(!needs_review("say", &json!({}), true, None));
        assert!(needs_review("press_keys", &json!({"keys":["alt","F4"]}), false, None));
        assert!(needs_review("press_keys", &json!({"keys":["shift+delete"]}), false, None));
        assert!(!needs_review("press_keys", &json!({"keys":["ctrl","c"]}), false, None));
        assert!(needs_review("open", &json!({"target":"C:/x/setup.exe"}), false, None));
        assert!(!needs_review("open", &json!({"target":"chrome"}), false, None));
        assert!(needs_review("type_text", &json!({"text":"rm -rf /"}), false, None));
        assert!(needs_review("press", &json!({"element":3}), false, Some("button \"Send\"")));
        assert!(!needs_review("press", &json!({"element":3}), false, Some("button \"Sender info\"")));
    }
}
