//! Safe replacements for eval() on provider payloads (port of utils/safe-parse.js).
//! All functions are pure and never execute untrusted code.

use base64::{engine::general_purpose::STANDARD, Engine};
use std::collections::HashMap;
use std::sync::OnceLock;

fn proxy_lines_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"\b((?:\d{1,3}\.){3}\d{1,3})\s*:\s*(\d{1,5})\b").unwrap())
}

fn ipv4_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"\b(?:\d{1,3}\.){3}\d{1,3}\b").unwrap())
}

/// Evaluate a restricted arithmetic expression: integers/decimals, + - * / %,
/// parentheses and whitespace only.
pub fn safe_arithmetic(expr: &str) -> Option<f64> {
    let src = expr.trim();
    if src.is_empty() || src.len() > 200 {
        return None;
    }
    if !src.chars().all(|c| {
        c.is_ascii_digit() || matches!(c, '+' | '-' | '*' | '/' | '%' | '(' | ')' | '.' | ' ')
    }) {
        return None;
    }
    // Tokenize: \d+(?:\.\d+)? | [+\-*/%()]
    let mut tokens: Vec<String> = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == ' ' {
            i += 1;
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            tokens.push(chars[start..i].iter().collect());
        } else if matches!(c, '+' | '-' | '*' | '/' | '%' | '(' | ')') {
            tokens.push(c.to_string());
            i += 1;
        } else {
            // A '.' not part of a number: JS token regex would skip it, but the
            // charset check above allowed it; JS then fails pos!==length only
            // if tokens remain — actually '.' produces no token, so "1." === 1
            // in JS. Mirror that by skipping.
            i += 1;
        }
    }
    if tokens.is_empty() {
        return None;
    }
    let mut parser = Parser { tokens, pos: 0 };
    let value = parser.additive()?;
    if parser.pos != parser.tokens.len() || !value.is_finite() {
        return None;
    }
    Some(value)
}

struct Parser {
    tokens: Vec<String>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.pos).map(|s| s.as_str())
    }
    fn eat(&mut self) -> Option<String> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }
    fn primary(&mut self) -> Option<f64> {
        match self.peek()? {
            "(" => {
                self.eat();
                let v = self.additive()?;
                if self.peek() != Some(")") {
                    return None;
                }
                self.eat();
                Some(v)
            }
            "-" | "+" => {
                let op = self.eat().unwrap();
                let v = self.primary()?;
                Some(if op == "-" { -v } else { v })
            }
            t if t
                .chars()
                .next()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false) =>
            {
                let t = self.eat().unwrap();
                t.parse().ok()
            }
            _ => None,
        }
    }
    fn multiplicative(&mut self) -> Option<f64> {
        let mut left = self.primary()?;
        while matches!(self.peek(), Some("*") | Some("/") | Some("%")) {
            let op = self.eat().unwrap();
            let right = self.primary()?;
            if (op == "/" || op == "%") && right == 0.0 {
                return None;
            }
            left = match op.as_str() {
                "*" => left * right,
                "/" => left / right,
                _ => left % right,
            };
        }
        Some(left)
    }
    fn additive(&mut self) -> Option<f64> {
        let mut left = self.multiplicative()?;
        while matches!(self.peek(), Some("+") | Some("-")) {
            let op = self.eat().unwrap();
            let right = self.multiplicative()?;
            left = if op == "+" {
                left + right
            } else {
                left - right
            };
        }
        Some(left)
    }
}

/// Extract an IPv4 address from an obfuscated proxynova `ip` field.
pub fn parse_obfuscated_ip(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Some(s.to_string());
    }
    // Concatenated quoted literals: 'a' + "b" + 'c'
    let mut literals = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\'' || chars[i] == '"' {
            let quote = chars[i];
            let start = i + 1;
            let mut j = start;
            while j < chars.len() && chars[j] != quote {
                j += 1;
            }
            if j < chars.len() {
                literals.push(chars[start..j].iter().collect::<String>());
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    if !literals.is_empty() {
        let joined: String = literals.concat();
        if !joined.is_empty() && joined.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Some(joined);
        }
    }
    ipv4_re().find(s).map(|m| m.as_str().to_string())
}

fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' || c == '$' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn substitute_vars(rhs: &str, vars: &HashMap<String, i64>) -> String {
    // Replace identifier tokens with their value, or \0 when unknown
    // (which makes safe_arithmetic reject the expression, as in JS).
    let mut out = String::new();
    let chars: Vec<char> = rhs.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_alphabetic() || c == '_' || c == '$' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '$')
            {
                i += 1;
            }
            let name: String = chars[start..i].iter().collect();
            match vars.get(&name) {
                Some(v) => out.push_str(&v.to_string()),
                None => out.push('\0'),
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

fn resolve_token(t: &str, vars: &HashMap<String, i64>) -> Option<i64> {
    if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) {
        t.parse().ok()
    } else {
        vars.get(t).copied()
    }
}

/// Resolve spys.one style variable assignments without eval().
pub fn parse_spys_vars(script_text: &str) -> HashMap<String, i64> {
    let mut vars: HashMap<String, i64> = HashMap::new();
    for stmt in script_text.split(';') {
        let Some(eq) = stmt.find('=') else { continue };
        let name = stmt[..eq].trim();
        let rhs = stmt[eq + 1..].trim();
        if !is_ident(name) || rhs.is_empty() {
            continue;
        }
        if rhs.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(v) = rhs.parse::<i64>() {
                vars.insert(name.to_string(), v);
            }
            continue;
        }
        // x^y where each side is a literal or a known variable.
        let xor_parts: Vec<&str> = rhs.split('^').collect();
        if xor_parts.len() == 2 {
            let a_tok = xor_parts[0].trim();
            let b_tok = xor_parts[1].trim();
            if (is_ident(a_tok) || a_tok.bytes().all(|b| b.is_ascii_digit()))
                && (is_ident(b_tok) || b_tok.bytes().all(|b| b.is_ascii_digit()))
            {
                if let (Some(a), Some(b)) =
                    (resolve_token(a_tok, &vars), resolve_token(b_tok, &vars))
                {
                    vars.insert(name.to_string(), a ^ b);
                }
                continue;
            }
        }
        let substituted = substitute_vars(rhs, &vars);
        if let Some(value) = safe_arithmetic(&substituted) {
            // JS stores the raw number (may be fractional); later integer
            // checks gate its use. Keep integer part only when integral,
            // matching Number.isInteger checks downstream.
            if value.fract() == 0.0 && value.abs() < 9.007_199_254_740_992e15 {
                vars.insert(name.to_string(), value as i64);
            }
        }
    }
    vars
}

/// Decode a spys.one obfuscated port expression into concatenated digits.
pub fn decode_spys_port(expr: &str, vars: &HashMap<String, i64>) -> Option<String> {
    // Groups: \([^()]*\)
    let mut groups: Vec<String> = Vec::new();
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '(' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '(' && chars[j] != ')' {
                j += 1;
            }
            if j < chars.len() && chars[j] == ')' {
                groups.push(chars[i..=j].iter().collect());
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    if groups.is_empty() {
        return None;
    }
    let mut digits = String::new();
    for group in &groups {
        let inner = group[1..group.len() - 1].trim();
        let xor_parts: Vec<&str> = inner.split('^').collect();
        let mut handled = false;
        if xor_parts.len() == 2 {
            let a_tok = xor_parts[0].trim();
            let b_tok = xor_parts[1].trim();
            if (is_ident(a_tok) || (!a_tok.is_empty() && a_tok.bytes().all(|b| b.is_ascii_digit())))
                && (is_ident(b_tok)
                    || (!b_tok.is_empty() && b_tok.bytes().all(|b| b.is_ascii_digit())))
            {
                let a = resolve_token(a_tok, vars)?;
                let b = resolve_token(b_tok, vars)?;
                digits.push_str(&(a ^ b).to_string());
                handled = true;
            }
        }
        if !handled {
            let substituted = substitute_vars(group, vars);
            let value = safe_arithmetic(&substituted)?;
            // JS String(value): integers print without decimal point.
            if value.fract() == 0.0 {
                digits.push_str(&(value as i64).to_string());
            } else {
                digits.push_str(&value.to_string());
            }
        }
    }
    if !digits.is_empty() && digits.len() <= 5 && digits.bytes().all(|b| b.is_ascii_digit()) {
        Some(digits)
    } else {
        None
    }
}

/// Decode a base64 `ip:port` blob (proxy-list.org).
pub fn decode_base64_proxy(b64: &str) -> Option<(String, String)> {
    let trimmed = b64.trim();
    if trimmed.is_empty()
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
    {
        return None;
    }
    let decoded = STANDARD.decode(trimmed).ok()?;
    let text = String::from_utf8_lossy(&decoded);
    let caps = regex::Regex::new(r"^\s*((?:\d{1,3}\.){3}\d{1,3})\s*:\s*(\d{1,5})\s*$")
        .unwrap()
        .captures(&text)?;
    Some((caps[1].to_string(), caps[2].to_string()))
}

/// Extract every `ip:port` pair from a plain-text proxy list.
pub fn parse_proxy_lines(text: &str) -> Vec<(String, String)> {
    proxy_lines_re()
        .captures_iter(text)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic() {
        assert_eq!(safe_arithmetic("1+2*3"), Some(7.0));
        assert_eq!(safe_arithmetic("(1+2)*3"), Some(9.0));
        assert_eq!(safe_arithmetic("-4 + 10"), Some(6.0));
        assert_eq!(safe_arithmetic("10 % 3"), Some(1.0));
    }

    #[test]
    fn arithmetic_refuses_injection() {
        for bad in [
            "process.exit(1)",
            "require(\"fs\")",
            "1;console.log(1)",
            "alert(1)",
            "",
            "1/0",
            "1+",
            "(1+2",
        ] {
            assert_eq!(safe_arithmetic(bad), None, "{bad}");
        }
    }

    #[test]
    fn obfuscated_ip() {
        assert_eq!(
            parse_obfuscated_ip(Some("8.8.8.8")).as_deref(),
            Some("8.8.8.8")
        );
        assert_eq!(
            parse_obfuscated_ip(Some("'12.34.' + '56.78'")).as_deref(),
            Some("12.34.56.78")
        );
        assert_eq!(
            parse_obfuscated_ip(Some("foo 9.9.9.9 bar")).as_deref(),
            Some("9.9.9.9")
        );
        assert_eq!(parse_obfuscated_ip(Some("nothing here")), None);
        assert_eq!(parse_obfuscated_ip(None), None);
    }

    #[test]
    fn spys_decoding() {
        let vars = parse_spys_vars("a=1;b=2;c=a^b;d=48");
        assert_eq!(vars["a"], 1);
        assert_eq!(vars["b"], 2);
        assert_eq!(vars["c"], 3);
        assert_eq!(vars["d"], 48);

        let vars = parse_spys_vars("a=1;b=2;z=0;n=8");
        assert_eq!(
            decode_spys_port("+(n^z)+(a^z)+(b^z)", &vars).as_deref(),
            Some("812")
        );
        assert_eq!(decode_spys_port("+(q^w)", &HashMap::new()), None);
        assert_eq!(decode_spys_port("no groups", &HashMap::new()), None);
    }

    #[test]
    fn base64_proxy() {
        let b64 = STANDARD.encode("1.2.3.4:8080");
        assert_eq!(
            decode_base64_proxy(&b64),
            Some(("1.2.3.4".to_string(), "8080".to_string()))
        );
        assert_eq!(decode_base64_proxy("!!!"), None);
        assert_eq!(decode_base64_proxy(&STANDARD.encode("hello")), None);
    }

    #[test]
    fn proxy_lines() {
        let text = "1.2.3.4:80\nnoise\n5.6.7.8 : 3128\nbad:port";
        assert_eq!(
            parse_proxy_lines(text),
            vec![
                ("1.2.3.4".to_string(), "80".to_string()),
                ("5.6.7.8".to_string(), "3128".to_string())
            ]
        );
        assert!(parse_proxy_lines("").is_empty());
    }
}
