//! Minimal, lossless-enough KeyValues (`.res` / `.vmt`) parser and writer.
//!
//! The TF2 HUD format is Valve's KeyValues format with a couple of extras:
//! `//` comments and `#base` / `#include` directives.  The parser keeps the
//! document order, duplicate keys, comments and directives so that editing a
//! file and writing it back does not destroy the author's comments.

use std::fmt::Write as _;

#[derive(Debug, Clone, Default)]
pub struct Document {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone)]
pub enum Item {
    Pair(Pair),
    Block(Block),
    Directive(Directive),
    Comment(String),
}

#[derive(Debug, Clone)]
pub struct Pair {
    pub key: String,
    pub value: String,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub name: String,
    pub items: Vec<Item>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct Directive {
    pub name: String,
    pub arg: String,
    pub line: usize,
}

impl Document {
    pub fn parse(input: &str) -> Result<Document, ParseError> {
        let mut parser = Parser::new(input);
        let items = parser.parse_items(false)?;
        Ok(Document { items })
    }

    pub fn to_string(&self) -> String {
        let mut out = String::new();
        write_items(&self.items, 0, &mut out);
        out
    }

    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.items.iter().filter_map(|item| match item {
            Item::Block(block) => Some(block),
            _ => None,
        })
    }

    pub fn blocks_mut(&mut self) -> impl Iterator<Item = &mut Block> {
        self.items.iter_mut().filter_map(|item| match item {
            Item::Block(block) => Some(block),
            _ => None,
        })
    }

    /// Returns the first top-level block, or creates one with `name`.
    pub fn container_mut(&mut self, name: &str) -> &mut Block {
        let index = match self
            .items
            .iter()
            .position(|item| matches!(item, Item::Block(_)))
        {
            Some(index) => index,
            None => {
                self.items.push(Item::Block(Block {
                    name: name.to_string(),
                    items: Vec::new(),
                    line: 0,
                }));
                self.items.len() - 1
            }
        };
        match &mut self.items[index] {
            Item::Block(block) => block,
            _ => unreachable!("container index points at a block"),
        }
    }

    pub fn directives(&self) -> impl Iterator<Item = &Directive> {
        self.items.iter().filter_map(|item| match item {
            Item::Directive(directive) => Some(directive),
            _ => None,
        })
    }
}

impl Block {
    pub fn new(name: impl Into<String>) -> Self {
        Block {
            name: name.into(),
            items: Vec::new(),
            line: 0,
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.items.iter().rev().find_map(|item| match item {
            Item::Pair(pair) if pair.key.eq_ignore_ascii_case(key) => Some(pair.value.as_str()),
            _ => None,
        })
    }

    pub fn get_pair(&self, key: &str) -> Option<&Pair> {
        self.items.iter().rev().find_map(|item| match item {
            Item::Pair(pair) if pair.key.eq_ignore_ascii_case(key) => Some(pair),
            _ => None,
        })
    }

    pub fn get_f32(&self, key: &str) -> Option<f32> {
        self.get(key).and_then(|value| value.trim().parse().ok())
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.get(key).and_then(|value| match value.trim() {
            "0" | "false" | "no" => Some(false),
            "1" | "true" | "yes" => Some(true),
            _ => None,
        })
    }

    pub fn set(&mut self, key: &str, value: &str) {
        if let Some(Item::Pair(pair)) = self
            .items
            .iter_mut()
            .rev()
            .find(|item| matches!(item, Item::Pair(pair) if pair.key.eq_ignore_ascii_case(key)))
        {
            pair.value = value.to_string();
            return;
        }
        self.items.push(Item::Pair(Pair {
            key: key.to_string(),
            value: value.to_string(),
            line: 0,
        }));
    }

    pub fn remove(&mut self, key: &str) -> bool {
        let before = self.items.len();
        self.items
            .retain(|item| !matches!(item, Item::Pair(pair) if pair.key.eq_ignore_ascii_case(key)));
        self.items.len() != before
    }

    pub fn block(&self, name: &str) -> Option<&Block> {
        self.items.iter().rev().find_map(|item| match item {
            Item::Block(block) if block.name.eq_ignore_ascii_case(name) => Some(block),
            _ => None,
        })
    }

    pub fn block_mut(&mut self, name: &str) -> Option<&mut Block> {
        self.items.iter_mut().rev().find_map(|item| match item {
            Item::Block(block) if block.name.eq_ignore_ascii_case(name) => Some(block),
            _ => None,
        })
    }

    pub fn ensure_block(&mut self, name: &str) -> &mut Block {
        if self.block(name).is_none() {
            self.items.push(Item::Block(Block::new(name)));
        }
        self.block_mut(name).expect("block was just inserted")
    }

    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.items.iter().filter_map(|item| match item {
            Item::Block(block) => Some(block),
            _ => None,
        })
    }

    pub fn pairs(&self) -> impl Iterator<Item = &Pair> {
        self.items.iter().filter_map(|item| match item {
            Item::Pair(pair) => Some(pair),
            _ => None,
        })
    }

    pub fn direct_control_name(&self) -> Option<&str> {
        self.get("ControlName")
    }
}

fn write_items(items: &[Item], indent: usize, out: &mut String) {
    let tabs = "\t".repeat(indent);
    for item in items {
        match item {
            Item::Pair(pair) => {
                let _ = writeln!(
                    out,
                    "{}\"{}\"\t\t\"{}\"",
                    tabs,
                    escape(&pair.key),
                    escape(&pair.value)
                );
            }
            Item::Block(block) => {
                let _ = writeln!(out, "{}\"{}\"", tabs, escape(&block.name));
                let _ = writeln!(out, "{}{{", tabs);
                write_items(&block.items, indent + 1, out);
                let _ = writeln!(out, "{}}}", tabs);
                if indent == 0 {
                    out.push('\n');
                }
            }
            Item::Directive(directive) => {
                if directive.arg.is_empty() {
                    let _ = writeln!(out, "{}#{}", tabs, directive.name);
                } else {
                    let _ = writeln!(
                        out,
                        "{}#{} \"{}\"",
                        tabs,
                        directive.name,
                        escape(&directive.arg)
                    );
                }
            }
            Item::Comment(comment) => {
                if comment.contains('\n') {
                    for line in comment.lines() {
                        let _ = writeln!(out, "{}{}", tabs, line);
                    }
                } else {
                    let _ = writeln!(out, "{}{}", tabs, comment);
                }
            }
        }
    }
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
    line: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Parser {
            src: src.as_bytes(),
            pos: 0,
            line: 1,
        }
    }

    fn error(&self, message: impl Into<String>) -> ParseError {
        ParseError {
            line: self.line,
            message: message.into(),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn peek_next(&self) -> Option<u8> {
        self.src.get(self.pos + 1).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        if byte == b'\n' {
            self.line += 1;
        }
        Some(byte)
    }

    fn skip_whitespace(&mut self) {
        while let Some(byte) = self.peek() {
            if byte.is_ascii_whitespace() {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn skip_space_and_comments(&mut self, comments: &mut Vec<Item>) -> Result<(), ParseError> {
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some(b'/') if self.peek_next() == Some(b'/') => {
                    comments.push(Item::Comment(self.take_line_comment()));
                }
                Some(b'/') if self.peek_next() == Some(b'*') => {
                    comments.push(Item::Comment(self.take_block_comment()?));
                }
                _ => return Ok(()),
            }
        }
    }

    fn parse_items(&mut self, in_block: bool) -> Result<Vec<Item>, ParseError> {
        let mut items = Vec::new();
        loop {
            self.skip_whitespace();
            match self.peek() {
                None => {
                    if in_block {
                        return Err(self.error("unexpected end of file, expected '}'"));
                    }
                    break;
                }
                Some(b'}') => {
                    if in_block {
                        self.bump();
                        break;
                    }
                    return Err(self.error("unexpected '}'"));
                }
                Some(b'/') if self.peek_next() == Some(b'/') => {
                    let comment = self.take_line_comment();
                    items.push(Item::Comment(comment));
                }
                Some(b'/') if self.peek_next() == Some(b'*') => {
                    let comment = self.take_block_comment()?;
                    items.push(Item::Comment(comment));
                }
                Some(b'#') => {
                    items.push(Item::Directive(self.take_directive()?));
                }
                Some(_) => {
                    let name = self.take_token()?;
                    let mut between = Vec::new();
                    self.skip_space_and_comments(&mut between)?;
                    match self.peek() {
                        Some(b'{') => {
                            self.bump();
                            let block_items = self.parse_items(true)?;
                            items.extend(between);
                            items.push(Item::Block(Block {
                                name,
                                items: block_items,
                                line: self.line,
                            }));
                        }
                        Some(_) => {
                            let value = self.take_token()?;
                            items.extend(between);
                            items.push(Item::Pair(Pair {
                                key: name,
                                value,
                                line: self.line,
                            }));
                        }
                        None => {
                            return Err(
                                self.error(format!("unexpected end of file after key '{name}'"))
                            )
                        }
                    }
                }
            }
        }
        Ok(items)
    }

    fn take_line_comment(&mut self) -> String {
        let mut out = Vec::from(&b"//"[..]);
        self.bump();
        self.bump();
        while let Some(byte) = self.peek() {
            if byte == b'\n' {
                break;
            }
            out.push(byte);
            self.bump();
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn take_block_comment(&mut self) -> Result<String, ParseError> {
        let mut out = Vec::from(&b"/*"[..]);
        self.bump();
        self.bump();
        loop {
            match self.peek() {
                None => return Err(self.error("unterminated block comment")),
                Some(b'*') if self.peek_next() == Some(b'/') => {
                    self.bump();
                    self.bump();
                    out.extend_from_slice(b"*/");
                    return Ok(String::from_utf8_lossy(&out).into_owned());
                }
                Some(byte) => {
                    out.push(byte);
                    self.bump();
                }
            }
        }
    }

    fn take_directive(&mut self) -> Result<Directive, ParseError> {
        let line = self.line;
        self.bump(); // '#'
        let name = self.take_token()?;
        let mut rest = String::new();
        while let Some(byte) = self.peek() {
            if byte == b'\n' {
                break;
            }
            // A trailing comment is not part of the argument.
            if byte == b'/' && self.peek_next() == Some(b'/') {
                while let Some(byte) = self.peek() {
                    if byte == b'\n' {
                        break;
                    }
                    self.bump();
                }
                break;
            }
            rest.push(byte as char);
            self.bump();
        }
        let arg = rest.trim().trim_matches('"').trim().to_string();
        Ok(Directive { name, arg, line })
    }

    fn take_token(&mut self) -> Result<String, ParseError> {
        if self.peek() == Some(b'"') {
            return self.take_quoted();
        }
        let mut out = Vec::new();
        while let Some(byte) = self.peek() {
            if byte.is_ascii_whitespace()
                || byte == b'{'
                || byte == b'}'
                || byte == b'"'
                || (byte == b'/' && self.peek_next() == Some(b'/'))
            {
                break;
            }
            out.push(byte);
            self.bump();
        }
        if out.is_empty() {
            return Err(self.error("expected a key or value"));
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    fn take_quoted(&mut self) -> Result<String, ParseError> {
        self.bump(); // opening quote
        let mut out = Vec::new();
        loop {
            match self.bump() {
                None => return Err(self.error("unterminated quoted string")),
                Some(b'"') => return Ok(String::from_utf8_lossy(&out).into_owned()),
                Some(b'\\') => match self.bump() {
                    Some(b'n') => out.push(b'\n'),
                    Some(b't') => out.push(b'\t'),
                    Some(b'\\') => out.push(b'\\'),
                    Some(b'"') => out.push(b'"'),
                    Some(other) => {
                        out.push(b'\\');
                        out.push(other);
                    }
                    None => return Err(self.error("unterminated escape sequence")),
                },
                Some(byte) => out.push(byte),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_roundtrips() {
        let src = r#"
// a comment
"Resource/UI/Test.res"
{
    "Panel"
    {
        "ControlName" "EditablePanel"
        "XPos" "c-10"
        // nested comment
        "if_mvm"
        {
            "Visible" "0"
        }
    }
}
#base "other.res"
"#;
        let doc = Document::parse(src).unwrap();
        let text = doc.to_string();
        let doc2 = Document::parse(&text).unwrap();
        assert_eq!(doc.blocks().count(), doc2.blocks().count());
        let block = doc.blocks().next().unwrap();
        assert_eq!(block.name, "Resource/UI/Test.res");
        let panel = block.blocks().next().unwrap();
        assert_eq!(panel.get("XPos"), Some("c-10"));
        assert_eq!(panel.block("if_mvm").unwrap().get("Visible"), Some("0"));
    }

    #[test]
    fn duplicate_keys_last_wins() {
        let doc = Document::parse("\"A\" { \"X\" \"1\" \"X\" \"2\" }").unwrap();
        assert_eq!(doc.blocks().next().unwrap().get("X"), Some("2"));
    }

    #[test]
    fn accepts_trailing_and_inline_comments() {
        let src = r#"
"Resource/UI/Test.res"
{
    "Panel" // comment after a key
    {
        "ControlName" "EditablePanel" // comment after a value
        "XPos" /* block */ "10"
    }
}
"#;
        let doc = Document::parse(src).unwrap();
        let panel = doc.blocks().next().unwrap().blocks().next().unwrap();
        assert_eq!(panel.get("ControlName"), Some("EditablePanel"));
        assert_eq!(panel.get("XPos"), Some("10"));
        let reparsed = Document::parse(&doc.to_string()).unwrap();
        assert_eq!(
            reparsed
                .blocks()
                .next()
                .unwrap()
                .blocks()
                .next()
                .unwrap()
                .get("XPos"),
            Some("10")
        );
    }

    #[test]
    fn keeps_utf8_text() {
        let doc = Document::parse("\"Панель\" { \"Текст\" \"Привет\" }").unwrap();
        let block = doc.blocks().next().unwrap();
        assert_eq!(block.name, "Панель");
        assert_eq!(block.get("Текст"), Some("Привет"));
    }
}
