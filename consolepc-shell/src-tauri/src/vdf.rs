//! A small parser for Valve's KeyValues text format (.vdf / .acf):
//!
//! ```text
//! "AppState"
//! {
//!     "appid"     "620"
//!     "name"      "Portal 2"
//! }
//! ```

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Block(Block),
}

/// Keys are stored lower-case: Steam isn't consistent about case.
pub type Block = BTreeMap<String, Value>;

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Block(b) => b.get(&key.to_lowercase()),
            Value::Text(_) => None,
        }
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::Text(t) => Some(t),
            Value::Block(_) => None,
        }
    }

    pub fn block(&self) -> Option<&Block> {
        match self {
            Value::Block(b) => Some(b),
            Value::Text(_) => None,
        }
    }
}

/// Parse a whole file into its top-level block.
pub fn parse(input: &str) -> Value {
    let tokens = tokenize(input);
    let mut pos = 0;
    Value::Block(parse_block(&tokens, &mut pos))
}

#[derive(Debug, PartialEq)]
enum Token {
    Str(String),
    Open,
    Close,
}

fn tokenize(input: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => tokens.push(Token::Open),
            '}' => tokens.push(Token::Close),
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => break,
                        },
                        other => s.push(other),
                    }
                }
                tokens.push(Token::Str(s));
            }
            '/' if chars.peek() == Some(&'/') => {
                // Comment to end of line.
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            c if c.is_whitespace() => {}
            _ => {
                // Unquoted token (rare); read to whitespace or brace.
                let mut s = String::from(c);
                while let Some(&n) = chars.peek() {
                    if n.is_whitespace() || n == '{' || n == '}' || n == '"' {
                        break;
                    }
                    s.push(n);
                    chars.next();
                }
                tokens.push(Token::Str(s));
            }
        }
    }
    tokens
}

fn parse_block(tokens: &[Token], pos: &mut usize) -> Block {
    let mut block = Block::new();
    while *pos < tokens.len() {
        match &tokens[*pos] {
            Token::Close => {
                *pos += 1;
                return block;
            }
            Token::Open => {
                // Stray brace; skip it.
                *pos += 1;
            }
            Token::Str(key) => {
                let key = key.to_lowercase();
                *pos += 1;
                match tokens.get(*pos) {
                    Some(Token::Str(v)) => {
                        block.insert(key, Value::Text(v.clone()));
                        *pos += 1;
                    }
                    Some(Token::Open) => {
                        *pos += 1;
                        let child = parse_block(tokens, pos);
                        block.insert(key, Value::Block(child));
                    }
                    _ => return block,
                }
            }
        }
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manifest() {
        let v = parse(
            r#""AppState"
            {
                "appid"		"620"
                "Name"		"Portal 2"
                "StateFlags"		"4"
                "UserConfig" { "language" "english" }
            }"#,
        );
        let app = v.get("appstate").unwrap();
        assert_eq!(app.text("appid"), Some("620"));
        assert_eq!(app.text("name"), Some("Portal 2"));
        assert_eq!(app.get("userconfig").unwrap().text("language"), Some("english"));
    }

    #[test]
    fn handles_escapes_and_comments() {
        let v = parse("// hi\n\"a\" { \"path\" \"C:\\\\Games\\\\Steam\" }");
        assert_eq!(v.get("a").unwrap().text("path"), Some("C:\\Games\\Steam"));
    }
}
