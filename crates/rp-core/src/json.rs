//! JSON as it is written. serde_json's `Value` sorts the keys, keeps the last one of equal keys and rounds the
//! numbers that an f64 cannot hold: for a program's settings that does not matter, for a text editor it changes
//! somebody's file. So serde_json only says whether a text is JSON, and the rest is done here:
//!
//! * `format` moves the white space between the signs and touches nothing else;
//! * `Value` is what the preview, the printed tree and the exported one show.

use std::collections::HashMap;

use serde::de::IgnoredAny;

use crate::text_ops::Edit;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// As it is written: `1.10`, `12345678901234567890`.
    Number(String),
    String(String),
    Array(Vec<Value>),
    /// In the order of the text; a key can be there more than once.
    Object(Vec<(String, Value)>),
}

/// As many levels are read, as by serde_json: what shows them goes one call deeper with each.
const MAX_DEPTH: usize = 127;

impl std::str::FromStr for Value {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        check(text)?;
        Reader { tokens: tokens(text) }.value(0).ok_or_else(|| "recursion limit exceeded".to_string())
    }
}

fn check(text: &str) -> Result<(), String> {
    serde_json::from_str::<IgnoredAny>(text).map(|_| ()).map_err(|e| e.to_string())
}

/// A part of an object or an array.
pub struct Child<'a> {
    /// The key, or the number in an array.
    pub name: String,
    /// Its part of a path, which no other child has: `/` and `~` in a key are written as in a JSON Pointer.
    pub step: String,
    pub value: &'a Value,
}

impl Value {
    pub fn children(&self) -> Vec<Child<'_>> {
        match self {
            Value::Array(a) => a.iter().enumerate().map(|(i, value)| Child { name: i.to_string(), step: i.to_string(), value }).collect(),
            Value::Object(o) => {
                let mut seen: HashMap<&str, usize> = HashMap::with_capacity(o.len());
                o.iter()
                    .map(|(name, value)| {
                        let n = seen.entry(name).or_default();
                        *n += 1;
                        let mut step = name.replace('~', "~0").replace('/', "~1");
                        if *n > 1 {
                            step.push_str(&format!("~{n}"));
                        }
                        Child { name: name.clone(), step, value }
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

/// The signs, strings, numbers and words of a text that is JSON, with where each starts.
fn tokens(text: &str) -> impl Iterator<Item = (usize, &str)> + Clone {
    let bytes = text.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
        at += bytes[at..].iter().take_while(|b| b.is_ascii_whitespace()).count();
        let start = at;
        at += match *bytes.get(at)? {
            b'"' => {
                let mut len = 1;
                while *bytes.get(start + len)? != b'"' {
                    len += if bytes[start + len] == b'\\' { 2 } else { 1 };
                }
                len + 1
            }
            b'{' | b'}' | b'[' | b']' | b',' | b':' => 1,
            _ => bytes[at..].iter().take_while(|b| !b.is_ascii_whitespace() && !b"{}[],:\"".contains(b)).count(),
        };
        Some((start, &text[start..at]))
    })
}

struct Reader<I> {
    tokens: I,
}

impl<'t, I: Iterator<Item = (usize, &'t str)> + Clone> Reader<I> {
    fn next(&mut self) -> Option<&'t str> {
        self.tokens.next().map(|t| t.1)
    }

    fn peek(&self) -> Option<&'t str> {
        self.tokens.clone().next().map(|t| t.1)
    }

    /// `None` when it goes too deep.
    fn value(&mut self, depth: usize) -> Option<Value> {
        let token = self.next()?;
        if depth > MAX_DEPTH {
            return None;
        }
        Some(match token {
            "null" => Value::Null,
            "true" | "false" => Value::Bool(token == "true"),
            "[" => {
                let mut items = Vec::new();
                while self.peek()? != "]" {
                    items.push(self.value(depth + 1)?);
                    if self.peek()? == "," {
                        self.next();
                    }
                }
                self.next();
                Value::Array(items)
            }
            "{" => {
                let mut items = Vec::new();
                while self.peek()? != "}" {
                    let key = string(self.next()?);
                    self.next();
                    items.push((key, self.value(depth + 1)?));
                    if self.peek()? == "," {
                        self.next();
                    }
                }
                self.next();
                Value::Object(items)
            }
            s if s.starts_with('"') => Value::String(string(s)),
            n => Value::Number(n.to_string()),
        })
    }
}

/// A string without its quotes and escapes. One with half a character in it (`"\ud800"`) stays as it is written.
fn string(token: &str) -> String {
    let inner = &token[1..token.len() - 1];
    if inner.contains('\\') { serde_json::from_str(token).unwrap_or_else(|_| inner.to_string()) } else { inner.to_string() }
}

/// The edit that writes JSON with a line for each value (`pretty`) or without any white space. Every key,
/// number and string stays as it is written, and the cursor at its letter. An error when it is no JSON.
pub fn format(text: &str, pretty: bool, cursor: usize) -> Result<Edit, String> {
    check(text)?;
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut depth = 0usize;
    let mut moved = None;
    let mut before = "";
    for (start, token) in tokens(text) {
        let closes = matches!(token, "}" | "]");
        depth -= closes as usize;
        let empty = closes && matches!(before, "{" | "[");
        if pretty && (closes || matches!(before, "{" | "[" | ",")) && !empty {
            out.push('\n');
            out.extend(std::iter::repeat_n("  ", depth));
        } else if pretty && before == ":" {
            out.push(' ');
        }
        if moved.is_none() && cursor < start + token.len() {
            moved = Some(out.len() + cursor.saturating_sub(start));
        }
        out.push_str(token);
        depth += matches!(token, "{" | "[") as usize;
        before = token;
    }
    let moved = moved.unwrap_or(out.len());
    // (a line break at the end of the file is not part of the value)
    if text.ends_with('\n') {
        out.push('\n');
    }
    Ok(Edit { range: 0..text.len(), replacement: out, selection: moved..moved })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = r#"{"b":12345678901234567890.10,"a/b":[1e400,-0.0, {}, [ ] ],
        "b" : "żó\u0142w \"{,", "~":{"x":null}, "ok":true}
"#;

    #[test]
    fn formatting_moves_white_space_only() {
        let pretty = format(TEXT, true, 0).unwrap().replacement;
        assert_eq!(
            pretty,
            "{\n  \"b\": 12345678901234567890.10,\n  \"a/b\": [\n    1e400,\n    -0.0,\n    {},\n    []\n  ],\n  \
             \"b\": \"żó\\u0142w \\\"{,\",\n  \"~\": {\n    \"x\": null\n  },\n  \"ok\": true\n}\n"
        );
        let small = format(&pretty, false, 0).unwrap().replacement;
        assert_eq!(
            small,
            "{\"b\":12345678901234567890.10,\"a/b\":[1e400,-0.0,{},[]],\"b\":\"żó\\u0142w \\\"{,\",\"~\":{\"x\":null},\"ok\":true}\n"
        );
        assert_eq!(format(&small, true, 0).unwrap().replacement, pretty);
        for no_json in ["", "{", "[1,]", "{\"a\":01}", "[1] 2", "{'a':1}"] {
            assert!(format(no_json, true, 0).is_err(), "{no_json}");
        }
        // (deeper than anything that shows it can go)
        let deep = "[".repeat(5000) + &"]".repeat(5000);
        assert!(format(&deep, false, 0).is_ok() && deep.parse::<Value>().is_err());
    }

    #[test]
    fn the_cursor_stays_at_its_letter() {
        let at = TEXT.find("u0142").unwrap();
        for pretty in [true, false] {
            let edit = format(TEXT, pretty, at).unwrap();
            assert!(edit.replacement[edit.selection.start..].starts_with("u0142"));
            assert_eq!(format(TEXT, pretty, 0).unwrap().selection, 0..0);
        }
        assert_eq!(format("[1]  \n", true, 6).unwrap().selection, 7..7);
    }

    #[test]
    fn a_value_has_all_that_is_written() {
        let value: Value = TEXT.parse().unwrap();
        let children = value.children();
        let names: Vec<&str> = children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["b", "a/b", "b", "~", "ok"]);
        let steps: Vec<&str> = children.iter().map(|c| c.step.as_str()).collect();
        assert_eq!(steps, ["b", "a~1b", "b~2", "~0", "ok"]);
        assert_eq!(*children[0].value, Value::Number("12345678901234567890.10".into()));
        assert_eq!(*children[2].value, Value::String("żółw \"{,".into()));
        let list = children[1].value.children();
        assert_eq!((list.len(), list[3].step.as_str(), list[3].value), (4, "3", &Value::Array(Vec::new())));
        assert_eq!(r#"["\ud800"]"#.parse(), Ok(Value::Array(vec![Value::String(r"\ud800".into())])));
        assert_eq!(" 1 ".parse(), Ok(Value::Number("1".into())));
    }
}
