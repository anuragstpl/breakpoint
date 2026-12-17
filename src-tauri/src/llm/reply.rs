//! For account bridges (ChatGPT via Codex, Gemini CLI, OpenCode): the conversation as plain text, and a
//! JSON reply `{"say", "calls", "done"}` turned back into tool calls. `ReplyStream` reads the reply while
//! the model is still writing it, so the first action runs before the last is written.

use super::{Msg, Part, ToolCall, ToolSpec};
use serde_json::{json, Value};

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["say", "calls", "done"],
        "properties": {
            "say": {"type": "string"},
            "done": {"type": "boolean"},
            "calls": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["name", "arguments_json"],
                    "properties": {"name": {"type": "string"}, "arguments_json": {"type": "string"}}
                }
            }
        }
    })
}

pub const RULES: &str = r#"# How you act
You are the brain of Breakpoint, a program that controls this computer for the user. You have no tools of
your own in this session, and you need none: Breakpoint carries out every action you list in "calls" on the
real screen, then shows you a new screenshot. Listing a call IS clicking, typing or pointing. Never say you
cannot interact with the screen.

Reply with ONLY one JSON object, no prose and no code fence:
{"say": "<text for the user>", "calls": [{"name": "<action name>", "arguments_json": "<the action's arguments as a JSON object, encoded as a string>"}], "done": <true or false>}
- To act, list one or more calls from the actions above. They run in order.
- Be fast: when these calls will finish the task (open an app, press a shortcut, type the text asked for), set
  "done" to true and put what you did in "say". Breakpoint runs them and stops without showing you the screen
  again. Set "done" to false when you need to see the result before the next step.
- When the task is finished, or you need the user, put your answer in "say" and leave "calls" empty.
- Do not run shell commands or read files. Only the listed actions touch the computer."#;

pub const PLANNER: &str = "You are the planner inside Breakpoint, a desktop assistant. Each message brings the user's request or \
the results of the last actions, plus a screenshot. Decide the next UI actions and return them as data; \
Breakpoint carries them out and shows you the screen again.";

pub fn render_lines(msgs: &[Msg]) -> Vec<String> {
    let mut lines = Vec::new();
    for m in msgs {
        match m {
            Msg::User(parts) => {
                let mut text: Vec<String> = parts.iter().filter_map(|p| if let Part::Text(t) = p { Some(t.clone()) } else { None }).collect();
                if parts.iter().any(|p| matches!(p, Part::Image(_))) {
                    text.push("[screenshot attached]".into());
                }
                lines.push(format!("USER: {}", text.join("\n")));
            }
            Msg::Assistant { text, calls, .. } => {
                if !text.is_empty() {
                    lines.push(format!("YOU SAID: {text}"));
                }
                for c in calls {
                    lines.push(format!("YOU CALLED: {}({})", c.name, c.arguments));
                }
            }
            Msg::Tool { text, .. } => lines.push(format!("RESULT: {text}")),
        }
    }
    lines
}

pub fn render_tools(tools: &[ToolSpec]) -> String {
    let mut lines = vec!["# Actions Breakpoint can do for you".to_string()];
    for t in tools {
        let props = t.parameters.get("properties").cloned().unwrap_or(json!({}));
        lines.push(format!("- {}: {} Arguments: {}", t.name, t.description, props));
    }
    lines.push(String::new());
    lines.push("The newest screenshot is attached. Coordinates are pixels in that image.".into());
    lines.join("\n")
}

pub fn render_prompt(system: &str, msgs: &[Msg], tools: &[ToolSpec]) -> String {
    let mut lines = vec![
        "This is a planning task: look at the screenshot and decide the next UI actions, returned as data.".to_string(),
        "You do not execute anything yourself; Breakpoint runs the actions you return.".into(),
        String::new(),
        "# Instructions".into(),
        system.to_string(),
        String::new(),
    ];
    lines.extend(render_lines(msgs));
    lines.push(String::new());
    lines.push(render_tools(tools));
    lines.push(String::new());
    lines.push(RULES.into());
    lines.join("\n")
}

pub fn newest_image(msgs: &[Msg]) -> Option<std::sync::Arc<String>> {
    msgs.iter().rev().find_map(|m| match m {
        Msg::User(parts) => parts.iter().rev().find_map(|p| if let Part::Image(b) = p { Some(b.clone()) } else { None }),
        _ => None,
    })
}

pub fn to_call(c: &Value) -> ToolCall {
    let args = c.get("arguments_json").or_else(|| c.get("arguments")).cloned().unwrap_or(json!({}));
    let arguments = match args {
        Value::String(s) => s,
        other => other.to_string(),
    };
    ToolCall { id: super::new_call_id(), name: c.get("name").and_then(Value::as_str).unwrap_or("").to_string(), arguments }
}

pub struct Parsed {
    pub say: String,
    pub calls: Vec<ToolCall>,
    pub done: bool,
}

/// The whole reply; prose that holds no JSON object is the answer.
pub fn parse(text: &str) -> Parsed {
    let t = text.trim();
    let t = t.strip_prefix("```json").or_else(|| t.strip_prefix("```")).unwrap_or(t);
    let t = t.strip_suffix("```").unwrap_or(t);
    let mut start = t.find('{');
    while let Some(s) = start {
        let mut de = serde_json::Deserializer::from_str(&t[s..]).into_iter::<Value>();
        if let Some(Ok(Value::Object(obj))) = de.next() {
            if obj.contains_key("calls") || obj.contains_key("say") {
                let calls = obj.get("calls").and_then(Value::as_array).map(|a| a.iter().filter(|c| c.is_object()).map(to_call).collect()).unwrap_or_default();
                return Parsed {
                    say: obj.get("say").and_then(Value::as_str).unwrap_or("").to_string(),
                    calls,
                    done: obj.get("done").and_then(Value::as_bool).unwrap_or(false),
                };
            }
        }
        start = t[s + 1..].find('{').map(|i| i + s + 1);
    }
    Parsed { say: text.trim().to_string(), calls: vec![], done: false }
}

/// Reads `{"say": …, "calls": [ … ], "done": …}` as it streams in.
#[derive(Default)]
pub struct ReplyStream {
    pub text: String,
    pub say: Option<String>,
    pub calls: usize,
    /// Byte offset just after `"calls": [`, once seen.
    array_at: Option<usize>,
    /// How far into the array has been read.
    pos: usize,
    closed: bool,
}

impl ReplyStream {
    /// Feed more text; returns the calls whose objects have closed since the last feed.
    pub fn feed(&mut self, delta: &str) -> Vec<ToolCall> {
        self.text.push_str(delta);
        if self.say.is_none() {
            self.say = read_string_field(&self.text, "say");
        }
        let mut found = Vec::new();
        if self.array_at.is_none() {
            if let Some(i) = find_key(&self.text, "calls") {
                let rest = &self.text[i..];
                if let Some(b) = rest.find('[') {
                    if rest[..b].trim_start_matches(':').trim().is_empty() || rest[..b].trim() == ":" {
                        self.array_at = Some(i + b + 1);
                        self.pos = i + b + 1;
                    }
                }
            }
        }
        if self.array_at.is_none() || self.closed {
            return found;
        }
        loop {
            let rest = &self.text[self.pos..];
            let skip = rest.len() - rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',').len();
            let at = self.pos + skip;
            if at >= self.text.len() {
                break;
            }
            if self.text[at..].starts_with(']') {
                self.closed = true;
                break;
            }
            let mut de = serde_json::Deserializer::from_str(&self.text[at..]).into_iter::<Value>();
            match de.next() {
                Some(Ok(v)) => {
                    let end = at + de.byte_offset();
                    if v.is_object() {
                        found.push(to_call(&v));
                        self.calls += 1;
                    }
                    self.pos = end;
                }
                _ => break, // still being written
            }
        }
        found
    }
}

fn find_key(text: &str, key: &str) -> Option<usize> {
    let needle = format!("\"{key}\"");
    text.find(&needle).map(|i| i + needle.len())
}

fn read_string_field(text: &str, key: &str) -> Option<String> {
    let after = find_key(text, key)?;
    let rest = text[after..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut de = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
    match de.next() {
        Some(Ok(Value::String(s))) => Some(s),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_whole() {
        let p = parse("```json\n{\"say\":\"hi\",\"calls\":[{\"name\":\"click\",\"arguments_json\":\"{\\\"x\\\":1}\"}],\"done\":true}\n```");
        assert_eq!(p.say, "hi");
        assert_eq!(p.calls.len(), 1);
        assert_eq!(p.calls[0].arguments, "{\"x\":1}");
        assert!(p.done);
        let prose = parse("I can't do that");
        assert_eq!(prose.say, "I can't do that");
    }

    #[test]
    fn streams_calls() {
        let full = r#"{"say": "Opening", "calls": [{"name": "open", "arguments_json": "{\"target\":\"notepad\"}"}, {"name": "type_text", "arguments_json": "{\"text\":\"hi\"}"}], "done": true}"#;
        let mut r = ReplyStream::default();
        let mut got = Vec::new();
        for ch in full.as_bytes().chunks(7) {
            got.extend(r.feed(std::str::from_utf8(ch).unwrap()));
        }
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].name, "open");
        assert_eq!(r.say.as_deref(), Some("Opening"));
    }
}
