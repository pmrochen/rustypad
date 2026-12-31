//! Evaluates math expressions in the text: `2+2`, `sin(PI)^2`, `=sum(1; 2,5; 3)`.
//!
//! The parsing and the calculation are exmex's. This module gets around what exmex does not do, or
//! does in a way people do not expect in a text editor:
//!
//! - What people write is first turned into the one spelling exmex takes (`normalize`): names in any
//!   case and Excel's names (`Pi`, `SQRT`, `POWER`), `×`, `÷`, `−`, `**`, `²`, `√`, `50%`, `5!`,
//!   `2pi`, `3 x 4`, functions of any number of arguments, thousands separators, decimal commas,
//!   `1e-7` and `0xFF`. Only text that is an expression from start to end reaches exmex, whose
//!   parser can panic on some that is not (`2+{`), and a panic ends rustypad.
//! - exmex calculates with rustypad's own number (`Num`): whole numbers are exact up to 38 digits
//!   (`3^40`), and a division by zero is an error instead of `inf`.
//! - Rounding errors are not shown: `0.1+0.2` is 0.3 and `sin(PI)` is 0.
//!
//! The rules are Excel's: `log` is the decimal logarithm, `%` after a number is a hundredth of it, and
//! the remainder (`17 % 5`, `mod`) has the divisor's sign. Only for powers there is a choice, the
//! setting [`PowerRules`]: exmex has Excel's, and for the other `normalize` writes parentheses.

use std::ops::Range;
use std::str::FromStr;

use exmex::{BinOp, Express, FlatEx, MakeOperators, MatchLiteral, Operator};
use serde::{Deserialize, Serialize};

use crate::text_ops::Edit;

/// Longer texts are not looked at: nobody writes such an expression, and a selection is evaluated on
/// the UI thread.
pub const MAX_BYTES: usize = 1000;

/// How powers are worked out (a setting).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PowerRules {
    /// A sign goes before the power (`-2^2` is 4), and powers are worked out from the left
    /// (`2^3^2` is 64).
    #[default]
    Excel,
    /// As in mathematics and most programming languages: the power goes before a sign (-4), and
    /// powers are worked out from the right (512).
    Programming,
}

/// How an expression is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rules {
    pub powers: PowerRules,
    /// The system's decimal separator is a comma. Decides only what can be read two ways: `1,500`,
    /// which is 1.5 to some and 1500 to others.
    pub decimal_comma: bool,
}

/// Why a text has no result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    NotAnExpression,
    /// A name that is neither a function nor a constant.
    UnknownName(String),
    DivisionByZero,
    /// Not a real number: `sqrt(-1)`, `ln(0)`.
    Undefined,
    TooLarge,
}

/// What an expression comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The result, with a decimal comma when the expression has one.
    pub text: String,
    /// Whether to offer the result without being asked: something is calculated (not `42` or `50%`),
    /// and the text does not look like a date, a post code or a telephone number.
    pub worth_offering: bool,
}

/// Evaluates `text`, which may start with an `=` as in Excel.
pub fn evaluate(text: &str, rules: Rules) -> Result<Outcome, Error> {
    let text = text.trim();
    let text = text.strip_prefix('=').unwrap_or(text).trim();
    if text.is_empty() || text.len() > MAX_BYTES {
        return Err(Error::NotAnExpression);
    }
    let n = normalize(text, rules)?;
    let expression = FlatEx::<Num, Operators, Literals>::parse_wo_compile(&n.text).map_err(|_| Error::NotAnExpression)?;
    let value = expression.eval(&[]).map_err(|_| Error::NotAnExpression)?;
    let mut result = value.show()?;
    if n.decimal_comma {
        result = result.replace('.', ",");
    }
    Ok(Outcome { worth_offering: n.calculates && !looks_like_a_code(text) && result != text, text: result })
}

/// The expression that `text` (the clipboard's) consists of: one line that can be evaluated, without the
/// spaces and line ends around it.
pub fn only_line(text: &str, rules: Rules) -> Option<&str> {
    let line = text.trim();
    (!line.contains(['\n', '\r']) && evaluate(line, rules).is_ok()).then_some(line)
}

/// What Enter puts in the place of `line`, which has the cursor at byte `caret`, after its indentation:
/// the result, when the line starts with `=` and can be evaluated. `None` leaves Enter as it is.
pub fn resolve_line(line: &str, caret: usize, rules: Rules) -> Option<String> {
    let indent = line.len() - line.trim_start().len();
    // (before the `=`, Enter puts a line above, as anywhere)
    if caret <= indent || !line[indent..].starts_with('=') {
        return None;
    }
    Some(evaluate(line, rules).ok()?.text)
}

/// The command Evaluate expression: the selection, or with nothing selected the line of the cursor,
/// is replaced by its result. Several lines are evaluated one by one, and those that are not an
/// expression stay; the second value tells that there were some. When nothing can be evaluated the
/// error is the first line's.
pub fn evaluate_edit(text: &str, sel: Range<usize>, rules: Rules) -> Result<(Edit, bool), Error> {
    let range = if sel.is_empty() { crate::text_ops::line_span(text, &sel) } else { sel };
    let mut first_error = None;
    let mut evaluated = false;
    let lines: Vec<String> = text[range.clone()]
        .split('\n')
        .map(|line| {
            let body = line.trim();
            if body.is_empty() {
                return line.to_string();
            }
            match evaluate(body, rules) {
                Ok(outcome) => {
                    evaluated = true;
                    with_spaces_of(line, &outcome.text)
                }
                Err(e) => {
                    first_error.get_or_insert(e);
                    line.to_string()
                }
            }
        })
        .collect();
    if !evaluated {
        return Err(first_error.unwrap_or(Error::NotAnExpression));
    }
    let replacement = lines.join("\n");
    let end = range.start + replacement.len();
    // (several lines stay selected, one result has the cursor after it)
    let selection = if lines.len() > 1 { range.start..end } else { end..end };
    Ok((Edit { range, replacement, selection }, first_error.is_some()))
}

/// `result` with the spaces that `text` has around it.
pub fn with_spaces_of(text: &str, result: &str) -> String {
    let start = text.len() - text.trim_start().len();
    format!("{}{result}{}", &text[..start], &text[start + text.trim().len()..])
}

/// Dates (`2026-12-28`, `28/12/2026`), post codes (`00-950`) and telephone numbers (`555-12-34`):
/// digits joined by the same `-` or `/`, without spaces, with a zero in front of one of them, a year
/// among them, or two hyphens.
fn looks_like_a_code(text: &str) -> bool {
    ['-', '/'].into_iter().any(|separator| {
        let parts: Vec<&str> = text.split(separator).collect();
        parts.len() > 1
            && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            && (parts.iter().any(|p| p.len() > 1 && p.starts_with('0'))
                || (parts.len() == 3 && (separator == '-' || parts.iter().any(|p| p.len() == 4)))
                || (parts.len() > 3 && separator == '-'))
    })
}

// ---------------------------------------------------------------- what people write → what exmex takes

struct Normalized {
    /// The expression for exmex: numbers with a space after them, every call with one argument, and
    /// the functions of two between their arguments.
    text: String,
    decimal_comma: bool,
    calculates: bool,
}

/// How a function is written for exmex.
#[derive(Clone, Copy)]
enum Function {
    /// `name(x)`.
    One(&'static str),
    /// The operator between two arguments.
    Two(&'static str),
    /// One argument, or the operator between two (`round(x)`, `round(x; 2)`).
    OneOrTwo(&'static str, &'static str),
    /// The operator between any number of arguments.
    Any(&'static str),
    Average,
}

/// The functions by the names people know them by (in small letters), Excel's among them.
fn function(name: &str) -> Option<Function> {
    use Function::*;
    Some(match name {
        "abs" => One("abs"),
        "sign" | "signum" | "sgn" => One("sign"),
        "sqrt" => One("sqrt"),
        "cbrt" => One("cbrt"),
        "exp" => One("exp"),
        "ln" => One("ln"),
        "log2" => One("log2"),
        "log10" | "lg" => One("log10"),
        "log" => OneOrTwo("log10", "logbase"),
        "sin" => One("sin"),
        "cos" => One("cos"),
        "tan" | "tg" => One("tan"),
        "cot" | "ctg" => One("cot"),
        "asin" | "arcsin" => One("asin"),
        "acos" | "arccos" => One("acos"),
        "atan" | "arctan" => One("atan"),
        "sinh" => One("sinh"),
        "cosh" => One("cosh"),
        "tanh" => One("tanh"),
        "asinh" => One("asinh"),
        "acosh" => One("acosh"),
        "atanh" => One("atanh"),
        "floor" | "int" => One("floor"),
        "ceil" | "ceiling" => One("ceil"),
        "trunc" => One("trunc"),
        "fract" | "frac" => One("fract"),
        "round" => OneOrTwo("round", "roundto"),
        "fact" | "factorial" => One("fact"),
        "radians" | "rad" => One("radians"),
        "degrees" | "deg" => One("degrees"),
        "pow" | "power" => Two("^"),
        "mod" => Two("%"),
        "atan2" => Two("atan2"),
        "hypot" => Two("hypot"),
        "min" => Any("min"),
        "max" => Any("max"),
        "sum" => Any("+"),
        "avg" | "average" | "mean" => Average,
        _ => return None,
    })
}

impl Function {
    fn call(self, args: &[String]) -> Option<String> {
        // (in parentheses, as a call goes before the operators around it)
        let fold = |op: &str| {
            let first = format!("({})", args[0]);
            args[1..].iter().fold(first, |all, arg| format!("({all}{op}({arg}))"))
        };
        Some(match (self, args.len()) {
            (Function::One(name) | Function::OneOrTwo(name, _), 1) => format!("{name}({})", args[0]),
            (Function::Two(op) | Function::OneOrTwo(_, op), 2) => fold(op),
            (Function::Any(op), 1..) => fold(op),
            (Function::Average, 1..) => format!("({}/{} )", fold("+"), args.len()),
            _ => return None,
        })
    }

    /// Whether it takes one argument only, so that a comma in it is a decimal comma (`sqrt(1,5)`).
    fn takes_one(self) -> bool {
        matches!(self, Function::One(_))
    }
}

/// The constants: π, τ and e.
fn constant(name: &str) -> Option<&'static str> {
    Some(match name {
        "pi" | "π" => "PI ",
        "tau" | "τ" => "TAU ",
        "e" => "E ",
        _ => return None,
    })
}

/// An open parenthesis: the function it belongs to, the arguments before the current one, and the
/// text in front of it.
struct Open {
    function: Option<Function>,
    args: Vec<String>,
    before: String,
    /// `Normalizer::powers_open` in front of it.
    powers_open: usize,
}

struct Normalizer<'a> {
    chars: Vec<char>,
    at: usize,
    /// The expression, or the current argument while a parenthesis is open.
    out: String,
    /// Where the last operand starts in `out`, for what comes after an operand (`5!`, `50%`).
    operand: usize,
    /// An operand has just ended: an operator, a separator or a closing parenthesis may follow.
    ended: bool,
    open: Vec<Open>,
    /// The arguments are separated by semicolons, so a comma is always a decimal one.
    semicolons: bool,
    decimal_comma: bool,
    calculates: bool,
    rules: Rules,
    /// The parentheses written around the powers before the current place (`PowerRules::Programming`),
    /// to be closed where these end.
    powers_open: usize,
    source: &'a str,
}

fn normalize(source: &str, rules: Rules) -> Result<Normalized, Error> {
    let mut n = Normalizer {
        chars: source.chars().collect(),
        at: 0,
        out: String::with_capacity(source.len() * 2),
        operand: 0,
        ended: false,
        open: Vec::new(),
        semicolons: source.contains(';'),
        decimal_comma: false,
        calculates: false,
        rules,
        powers_open: 0,
        source,
    };
    n.run()?;
    Ok(Normalized { text: n.out, decimal_comma: n.decimal_comma, calculates: n.calculates })
}

impl Normalizer<'_> {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    /// The next character that is not a space, from `ahead` on.
    fn peek_word(&self, ahead: usize) -> Option<char> {
        self.chars[(self.at + ahead).min(self.chars.len())..].iter().copied().find(|c| !c.is_whitespace())
    }

    fn run(&mut self) -> Result<(), Error> {
        while let Some(c) = self.peek(0) {
            if c.is_whitespace() {
                self.at += 1;
            } else if self.ended {
                self.after_operand(c)?;
            } else {
                self.operand(c)?;
            }
        }
        // (as Excel, which closes what is left open; not offered, as the text may be only a part)
        if !self.open.is_empty() {
            while !self.open.is_empty() {
                self.close()?;
            }
            self.calculates = false;
        }
        self.end_powers();
        if self.ended { Ok(()) } else { Err(Error::NotAnExpression) }
    }

    /// Where an operand is due: a number, a name, a parenthesis, or a sign before one of them.
    fn operand(&mut self, c: char) -> Result<(), Error> {
        match c {
            '-' | '−' | '+' => {
                self.at += 1;
                self.out.push(if c == '+' { '+' } else { '-' });
            }
            '√' => {
                self.at += 1;
                self.out.push_str("sqrt ");
                self.calculates = true;
            }
            '(' => {
                self.at += 1;
                self.push(None);
            }
            '0'..='9' | '.' => {
                let number = self.number()?;
                self.operand = self.out.len();
                self.out.push_str(&number);
                self.out.push(' ');
                self.ended = true;
            }
            _ => self.name()?,
        }
        Ok(())
    }

    /// Closes the parentheses around the powers that end here.
    fn end_powers(&mut self) {
        self.out.extend(std::iter::repeat_n(')', std::mem::take(&mut self.powers_open)));
    }

    fn after_operand(&mut self, c: char) -> Result<(), Error> {
        let op = match c {
            '*' if self.peek(1) == Some('*') => {
                self.at += 1;
                '^'
            }
            '+' | '*' | '/' | '^' | '-' => c,
            '−' => '-',
            '×' | '·' | '⋅' | '∙' => '*',
            '÷' => '/',
            // `1920x1080`
            'x' | 'X' if self.peek_word(1).is_some_and(|n| n.is_ascii_digit() || n == '(' || n == '.') => '*',
            '%' if self.is_remainder() => '%',
            '%' => return self.postfix("percent", false),
            '°' => return self.postfix("radians", false),
            '!' => return self.postfix("fact", true),
            '⁰' | '¹' | '²' | '³' | '⁴'..='⁹' | '⁻' => return self.superscript(),
            ')' => {
                self.at += 1;
                return self.close();
            }
            ';' | ',' => {
                self.at += 1;
                // (a comma between arguments separated by semicolons is a slip)
                if c == ',' && self.semicolons {
                    return Err(Error::NotAnExpression);
                }
                self.end_powers();
                let arg = std::mem::take(&mut self.out);
                match self.open.last_mut() {
                    Some(Open { function: Some(_), args, .. }) => args.push(arg),
                    _ => return Err(Error::NotAnExpression),
                }
                self.ended = false;
                return Ok(());
            }
            _ if self.word().eq_ignore_ascii_case("mod") => {
                self.at += 2;
                '%'
            }
            // `2pi`, `2(3+4)`, `(1+2)(3+4)`: a multiplication nobody wrote. Not before a number
            // (`2 3` is a slip), nor `2e`, a number that breaks off.
            _ if matches!(c, '(' | '√') || (c.is_alphabetic() && !matches!(self.word().as_str(), "e" | "E")) => {
                self.end_powers();
                self.out.push('*');
                self.ended = false;
                self.calculates = true;
                return Ok(());
            }
            _ => return Err(Error::NotAnExpression),
        };
        self.at += 1;
        if op == '^' && self.rules.powers == PowerRules::Programming {
            // `-2^3^2` as `-(2^(3^(2)))`: up to the next operator that is not a power
            self.out.insert(self.operand, '(');
            self.out.push_str("^(");
            self.powers_open += 2;
        } else {
            if op != '^' {
                self.end_powers();
            }
            self.out.push(op);
        }
        self.ended = false;
        self.calculates = true;
        Ok(())
    }

    /// `17 % 5` is a remainder, `50%` a hundredth of it: the first has an operand after it. A sign
    /// after it can be either (`10%-3`, `17 % -3`): then a `%` right after its number belongs to it.
    fn is_remainder(&self) -> bool {
        match self.peek_word(1) {
            Some('-' | '−' | '+') => self.at > 0 && self.chars[self.at - 1].is_whitespace(),
            Some(c) => c.is_alphanumeric() || matches!(c, '(' | '.' | '√'),
            None => false,
        }
    }

    /// An operator after its operand (`5!`), as the function `name` of it.
    fn postfix(&mut self, name: &str, calculates: bool) -> Result<(), Error> {
        self.at += 1;
        self.out.insert_str(self.operand, &format!("{name}("));
        self.out.push(')');
        self.calculates |= calculates;
        Ok(())
    }

    /// `x²`, `10⁻³`.
    fn superscript(&mut self) -> Result<(), Error> {
        let base = self.operand;
        self.out.push('^');
        if self.peek(0) == Some('⁻') {
            self.at += 1;
            self.out.push('-');
        }
        let from = self.out.len();
        while let Some(digit) = self.peek(0).and_then(|c| "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|s| s == c)) {
            self.at += 1;
            self.out.push(char::from(b'0' + digit as u8));
        }
        if self.out.len() == from {
            return Err(Error::NotAnExpression);
        }
        self.operand = from;
        self.out.push(' ');
        if self.rules.powers == PowerRules::Programming {
            // (one operand with its base, so that `-5²` is -25 and `2^10²` is 2^100)
            self.out.insert(base, '(');
            self.out.push(')');
            self.operand = base;
        }
        self.calculates = true;
        Ok(())
    }

    fn push(&mut self, function: Option<Function>) {
        self.open.push(Open {
            function,
            args: Vec::new(),
            before: std::mem::take(&mut self.out),
            powers_open: std::mem::take(&mut self.powers_open),
        });
        self.ended = false;
    }

    fn close(&mut self) -> Result<(), Error> {
        if !self.ended {
            return Err(Error::NotAnExpression);
        }
        self.end_powers();
        let Some(Open { function, mut args, before, powers_open }) = self.open.pop() else { return Err(Error::NotAnExpression) };
        self.powers_open = powers_open;
        let inner = std::mem::replace(&mut self.out, before);
        self.operand = self.out.len();
        match function {
            None => {
                self.out.push('(');
                self.out.push_str(&inner);
                self.out.push(')');
            }
            Some(f) => {
                args.push(inner);
                self.out.push_str(&f.call(&args).ok_or(Error::NotAnExpression)?);
                self.calculates = true;
            }
        }
        Ok(())
    }

    /// The name that starts here (`log10` with its digits), "" when none does.
    fn word(&self) -> String {
        let is_first = self.peek(0).is_some_and(char::is_alphabetic);
        self.chars[self.at..].iter().take_while(|c| is_first && (c.is_alphanumeric() || **c == '_')).collect()
    }

    /// A function with its opening parenthesis, or a constant.
    fn name(&mut self) -> Result<(), Error> {
        let word = self.word();
        let name = word.to_lowercase();
        if word.is_empty() {
            return Err(Error::NotAnExpression);
        }
        let length = word.chars().count();
        if let Some(value) = constant(&name) {
            self.at += length;
            // (Excel's PI())
            if self.peek(0) == Some('(') && self.peek(1) == Some(')') {
                self.at += 2;
            }
            self.operand = self.out.len();
            self.out.push_str(value);
            self.ended = true;
            return Ok(());
        }
        let Some(f) = function(&name) else { return Err(Error::UnknownName(word)) };
        self.at += length;
        while self.peek(0).is_some_and(char::is_whitespace) {
            self.at += 1;
        }
        if self.peek(0) != Some('(') {
            return Err(Error::NotAnExpression);
        }
        self.at += 1;
        self.push(Some(f));
        Ok(())
    }

    /// Whether a comma between two digits belongs to the number: not where it separates arguments.
    fn comma_in_number(&self) -> bool {
        self.semicolons || self.open.last().and_then(|o| o.function).is_none_or(Function::takes_one)
    }

    /// Reads a number: digits with a decimal point or comma, thousands separators and an exponent,
    /// or a whole number in base 16, 2 or 8. Gives it as Rust writes it.
    fn number(&mut self) -> Result<String, Error> {
        if self.peek(0) == Some('0')
            && let Some(radix) = self.peek(1).and_then(|c| match c {
                'x' | 'X' => Some(16),
                'b' | 'B' => Some(2),
                'o' | 'O' => Some(8),
                _ => None,
            })
        {
            let digits: String = self.chars[self.at + 2..].iter().take_while(|c| c.is_alphanumeric() || **c == '_').collect();
            self.at += 2 + digits.len();
            let value = i128::from_str_radix(&digits.replace('_', ""), radix).map_err(|_| Error::NotAnExpression)?;
            return Ok(value.to_string());
        }
        // the groups of digits, and what stands between them
        let commas = self.comma_in_number();
        let mut groups = vec![String::new()];
        let mut between = Vec::new();
        while let Some(c) = self.peek(0) {
            let digits_after = self.chars[self.at + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            match c {
                '0'..='9' => groups.last_mut().unwrap().push(c),
                '_' if digits_after > 0 => {}
                '.' => {
                    between.push('.');
                    groups.push(String::new());
                }
                ',' if commas && digits_after > 0 => {
                    between.push(',');
                    groups.push(String::new());
                }
                // `1 000 000`, also with the spaces that do not break
                ' ' | '\u{a0}' | '\u{2009}' | '\u{202f}'
                    if digits_after == 3
                        && between.iter().all(|b| *b == ' ')
                        && (1..=3).contains(&groups.last().unwrap().len())
                        // (`1 000` but not `1 0x5`, `1 000e3`)
                        && !self.peek(4).is_some_and(|c| c.is_alphabetic() || c == '_') =>
                {
                    between.push(' ');
                    groups.push(String::new());
                }
                _ => break,
            }
            self.at += 1;
        }
        let mut number = self.resolve_separators(&groups, &between)?;
        // the exponent
        if matches!(self.peek(0), Some('e' | 'E')) {
            let sign = usize::from(matches!(self.peek(1), Some('+' | '-')));
            let digits = self.chars[self.at + 1 + sign..].iter().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 {
                let end = self.at + 1 + sign + digits;
                number.extend(&self.chars[self.at..end]);
                self.at = end;
            }
        }
        Ok(number)
    }

    /// Which separator is the decimal one and which the thousands'.
    fn resolve_separators(&mut self, groups: &[String], between: &[char]) -> Result<String, Error> {
        // the groups from the second to `end` have three digits, the first one to three
        let thousands = |end: usize| (1..=3).contains(&groups[0].len()) && groups[1..end].iter().all(|g| g.len() == 3);
        let whole = |end: usize| groups[..end].concat();
        let last = groups.len() - 1;
        let fraction = &groups[last];
        if groups.iter().all(String::is_empty) {
            return Err(Error::NotAnExpression);
        }
        let count = |c: char| between.iter().filter(|b| **b == c).count();
        let (dots, commas) = (count('.'), count(','));
        match between.last() {
            None => Ok(whole(1)),
            // (each checked while it was read)
            Some(' ') => Ok(whole(groups.len())),
            // 1.5, 1 234.5, 1,234.5
            Some('.') if dots == 1 && (last == 1 || thousands(last)) => Ok(format!("0{}.{fraction}0", whole(last))),
            Some(',') if dots == 0 && commas > 1 && thousands(groups.len()) => Ok(whole(groups.len())),
            // 1,5, 1 234,5, 1.234,5
            Some(',') if commas == 1 && (last == 1 || thousands(last)) => {
                if last == 1 && fraction.len() == 3 && (1..=3).contains(&groups[0].len()) && !groups[0].starts_with('0') {
                    // `1,500`: as the other numbers of the expression, else as the system writes them
                    if !self.decimal_comma_elsewhere().unwrap_or(self.rules.decimal_comma) {
                        return Ok(whole(groups.len()));
                    }
                }
                self.decimal_comma = true;
                Ok(format!("0{}.{fraction}", whole(last)))
            }
            _ => Err(Error::NotAnExpression),
        }
    }

    /// Whether the commas of the expression are decimal ones (`1,500 + 2,5`) or the thousands'
    /// (`1,500 * 2.5`), when one of its numbers can be read in one way only.
    fn decimal_comma_elsewhere(&self) -> Option<bool> {
        // (a comma in parentheses may stand between arguments)
        let commas_tell = self.semicolons || !self.source.contains('(');
        let mut thousands = None;
        for number in self.source.split(|c: char| !c.is_ascii_digit() && c != ',' && c != '.') {
            let dots = number.matches('.').count();
            let parts: Vec<&str> = number.split(',').collect();
            match (parts.len() - 1, dots) {
                (0, 1) if number.len() > 1 => thousands = Some(false),
                (_, 1..) | (0, _) => {}
                _ if !commas_tell || parts.iter().any(|p| p.is_empty()) => {}
                (1, _) if parts[1].len() != 3 || parts[0].len() > 3 || parts[0].starts_with('0') => return Some(true),
                (1, _) => {}
                _ => thousands = Some(false),
            }
        }
        thousands
    }
}

// ---------------------------------------------------------------- the numbers and what exmex does with them

/// A number: whole ones are exact, and what cannot be calculated stays an error to the end.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Num {
    Int(i128),
    Real(f64),
    Bad(Flaw),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flaw {
    DivisionByZero,
    Undefined,
    TooLarge,
}

use Num::{Bad, Int, Real};

impl Default for Num {
    fn default() -> Self {
        Int(0)
    }
}

impl FromStr for Num {
    type Err = std::num::ParseFloatError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.parse::<i128>() {
            Ok(i) => Ok(Int(i)),
            Err(_) => s.parse::<f64>().map(real),
        }
    }
}

fn real(v: f64) -> Num {
    if v.is_nan() {
        Bad(Flaw::Undefined)
    } else if v.is_infinite() {
        Bad(Flaw::TooLarge)
    } else {
        Real(v)
    }
}

/// `v` to 15 significant digits, as many as are right in every result (and as Excel shows).
fn tidy(v: f64) -> f64 {
    format!("{v:.14e}").parse().unwrap_or(v)
}

/// How far apart two results may be, of their size, to be the same but for rounding.
const NOISE: f64 = 4. * f64::EPSILON;

impl Num {
    fn value(self) -> f64 {
        match self {
            Int(i) => i as f64,
            Real(v) => v,
            Bad(_) => f64::NAN,
        }
    }

    /// The whole number this is, also when it was calculated with fractions (`2.5*2`).
    fn whole(self) -> Option<i128> {
        match self {
            Int(i) => Some(i),
            Real(v) if tidy(v).fract() == 0. && v.abs() < 1e15 => Some(tidy(v) as i128),
            _ => None,
        }
    }

    fn show(self) -> Result<String, Error> {
        match self {
            Int(i) => Ok(i.to_string()),
            Real(v) => {
                let v = tidy(v);
                let size = v.abs();
                // (+ 0 takes the sign off a zero)
                Ok(if size == 0. || (1e-7..1e15).contains(&size) { format!("{}", v + 0.) } else { format!("{v:e}") })
            }
            Bad(Flaw::DivisionByZero) => Err(Error::DivisionByZero),
            Bad(Flaw::Undefined) => Err(Error::Undefined),
            Bad(Flaw::TooLarge) => Err(Error::TooLarge),
        }
    }
}

/// A function of one number, unless that is an error already.
fn map(a: Num, f: impl Fn(f64) -> f64) -> Num {
    if let Bad(_) = a { a } else { real(f(a.value())) }
}

/// The same where an infinite result means that there is none (`ln(0)`).
fn map_finite(a: Num, f: impl Fn(f64) -> f64) -> Num {
    match map(a, f) {
        Bad(Flaw::TooLarge) if !matches!(a, Bad(_)) => Bad(Flaw::Undefined),
        r => r,
    }
}

/// `exact` for two whole numbers whose result is one that fits, else `f`.
fn combine(a: Num, b: Num, exact: impl Fn(i128, i128) -> Option<i128>, f: impl Fn(f64, f64) -> f64) -> Num {
    match (a, b) {
        (Bad(_), _) => a,
        (_, Bad(_)) => b,
        (Int(x), Int(y)) => exact(x, y).map_or_else(|| real(f(x as f64, y as f64)), Int),
        _ => real(f(a.value(), b.value())),
    }
}

/// A sum, or 0 when only the rounding errors of the two numbers are left (`0.1+0.2-0.3`). Half of the
/// last digit a number can have, so that a real difference stays (`1e15+0.5-1e15`).
fn sum(a: f64, b: f64) -> f64 {
    let sum = a + b;
    if sum.abs() <= f64::EPSILON * a.abs().max(b.abs()) { 0. } else { sum }
}

fn divide(a: Num, b: Num) -> Num {
    if b.value() == 0. && !matches!(a, Bad(_)) {
        return Bad(Flaw::DivisionByZero);
    }
    combine(a, b, |x, y| (x.checked_rem(y)? == 0).then(|| x / y), |x, y| x / y)
}

/// The remainder with the divisor's sign, as Excel's MOD.
fn remainder(a: Num, b: Num) -> Num {
    if b.value() == 0. && !matches!(a, Bad(_)) {
        return Bad(Flaw::DivisionByZero);
    }
    let exact = |x: i128, y: i128| {
        let r = x.checked_rem(y)?;
        if r != 0 && (r < 0) != (y < 0) { r.checked_add(y) } else { Some(r) }
    };
    combine(a, b, exact, |x, y| {
        // (0.3 is three times 0.1, but for the rounding)
        let times = x / y;
        if (times - times.round()).abs() <= NOISE * times.abs() { 0. } else { x - y * times.floor() }
    })
}

fn power(a: Num, b: Num) -> Num {
    if a.value() == 0. && b.value() < 0. {
        return Bad(Flaw::DivisionByZero);
    }
    combine(a, b, |x, y| x.checked_pow(u32::try_from(y).ok()?), f64::powf)
}

fn factorial(a: Num) -> Num {
    match a.whole() {
        _ if matches!(a, Bad(_)) => a,
        Some(n @ 0..=170) => (1..=n).map(Int).fold(Int(1), multiply),
        Some(171..) => Bad(Flaw::TooLarge),
        _ => Bad(Flaw::Undefined),
    }
}

fn multiply(a: Num, b: Num) -> Num {
    combine(a, b, i128::checked_mul, |x, y| x * y)
}

/// Rounds with `f` after taking off the rounding errors, so that `floor((0.1+0.7)*10)` is 8.
fn to_whole(a: Num, f: impl Fn(f64) -> f64) -> Num {
    if let Int(_) = a { a } else { map(a, |x| f(tidy(x))) }
}

fn round_to(a: Num, digits: Num) -> Num {
    match (a, digits.whole()) {
        (Bad(_), _) => a,
        _ if matches!(digits, Bad(_)) => digits,
        (_, Some(d @ -300..=300)) => {
            let scale = 10f64.powi(d.unsigned_abs() as i32);
            // (a number so large, or so many digits, that there is nothing to round)
            let scaled = if d < 0 { a.value() / scale } else { a.value() * scale };
            if d >= 0 && (matches!(a, Int(_)) || !scaled.is_finite()) {
                return a;
            }
            let rounded = tidy(scaled).round();
            real(if d < 0 { rounded * scale } else { rounded / scale })
        }
        _ => Bad(Flaw::Undefined),
    }
}

/// Whether `x` is a multiple of `unit` (not 0) but for the rounding of π: `sin` of it is 0 then, not
/// 1.2e-16. Not looked at in large numbers, whose rounding is larger than the difference it makes.
fn multiple_of(x: f64, unit: f64) -> Option<i64> {
    let times = (x / unit).round();
    (times != 0. && x.abs() < 1e6 && (x - times * unit).abs() <= NOISE * x.abs()).then_some(times as i64)
}

fn sine(x: f64) -> f64 {
    if multiple_of(x, std::f64::consts::PI).is_some() { 0. } else { x.sin() }
}

fn cosine(x: f64) -> f64 {
    let odd_quarter = multiple_of(x, std::f64::consts::FRAC_PI_2).is_some_and(|n| n % 2 != 0);
    if odd_quarter { 0. } else { x.cos() }
}

/// The literals `normalize` writes: up to the space after them.
#[derive(Clone, Debug)]
struct Literals;

impl MatchLiteral for Literals {
    fn is_literal(text: &str) -> Option<&str> {
        text.starts_with(|c: char| c.is_ascii_digit()).then(|| text.split(' ').next()).flatten()
    }
}

#[derive(Clone, Debug)]
struct Operators;

impl MakeOperators<Num> for Operators {
    fn make<'a>() -> Vec<Operator<'a, Num>> {
        // (one priority for `*`, `/` and `%`, and one for `+` and `-`: exmex's own have four, which
        // gives `7 * 5 % 3` another result)
        let bin = |apply: fn(Num, Num) -> Num, prio: i64| BinOp { apply, prio, is_commutative: false };
        vec![
            Operator::make_bin_unary("+", bin(|a, b| combine(a, b, i128::checked_add, sum), 1), |a| a),
            Operator::make_bin_unary("-", bin(|a, b| combine(a, b, i128::checked_sub, |x, y| sum(x, -y)), 1), |a| match a {
                Int(i) => i.checked_neg().map_or_else(|| real(-(i as f64)), Int),
                _ => map(a, |x| -x),
            }),
            Operator::make_bin("*", bin(multiply, 2)),
            Operator::make_bin("/", bin(divide, 2)),
            Operator::make_bin("%", bin(remainder, 2)),
            Operator::make_bin("^", bin(power, 3)),
            // (always written with parentheses around them, so their priority does not matter)
            Operator::make_bin("atan2", bin(|a, b| combine(a, b, |_, _| None, f64::atan2), 0)),
            Operator::make_bin("hypot", bin(|a, b| combine(a, b, |_, _| None, f64::hypot), 0)),
            Operator::make_bin("min", bin(|a, b| combine(a, b, |x, y| Some(x.min(y)), f64::min), 0)),
            Operator::make_bin("max", bin(|a, b| combine(a, b, |x, y| Some(x.max(y)), f64::max), 0)),
            Operator::make_bin("roundto", bin(round_to, 0)),
            Operator::make_bin("logbase", bin(|a, b| divide(map_finite(a, f64::ln), map_finite(b, f64::ln)), 0)),
            Operator::make_unary("abs", |a| if let Int(i) = a { i.checked_abs().map_or(a, Int) } else { map(a, f64::abs) }),
            Operator::make_unary("sign", |a| map(a, |x| if x == 0. { 0. } else { x.signum() })),
            Operator::make_unary("sqrt", |a| map(a, f64::sqrt)),
            Operator::make_unary("cbrt", |a| map(a, f64::cbrt)),
            Operator::make_unary("exp", |a| map(a, f64::exp)),
            Operator::make_unary("ln", |a| map_finite(a, f64::ln)),
            Operator::make_unary("log2", |a| map_finite(a, f64::log2)),
            Operator::make_unary("log10", |a| map_finite(a, f64::log10)),
            Operator::make_unary("sin", |a| map(a, sine)),
            Operator::make_unary("cos", |a| map(a, cosine)),
            Operator::make_unary("tan", |a| map_finite(a, |x| sine(x) / cosine(x))),
            Operator::make_unary("cot", |a| map_finite(a, |x| cosine(x) / sine(x))),
            Operator::make_unary("asin", |a| map(a, f64::asin)),
            Operator::make_unary("acos", |a| map(a, f64::acos)),
            Operator::make_unary("atan", |a| map(a, f64::atan)),
            Operator::make_unary("sinh", |a| map(a, f64::sinh)),
            Operator::make_unary("cosh", |a| map(a, f64::cosh)),
            Operator::make_unary("tanh", |a| map(a, f64::tanh)),
            Operator::make_unary("asinh", |a| map(a, f64::asinh)),
            Operator::make_unary("acosh", |a| map(a, f64::acosh)),
            Operator::make_unary("atanh", |a| map_finite(a, f64::atanh)),
            Operator::make_unary("floor", |a| to_whole(a, f64::floor)),
            Operator::make_unary("ceil", |a| to_whole(a, f64::ceil)),
            Operator::make_unary("trunc", |a| to_whole(a, f64::trunc)),
            Operator::make_unary("round", |a| to_whole(a, f64::round)),
            Operator::make_unary("fract", |a| map(a, |x| tidy(x).fract())),
            Operator::make_unary("fact", factorial),
            Operator::make_unary("percent", |a| divide(a, Int(100))),
            Operator::make_unary("radians", |a| map(a, f64::to_radians)),
            Operator::make_unary("degrees", |a| map(a, f64::to_degrees)),
            Operator::make_constant("PI", Real(std::f64::consts::PI)),
            Operator::make_constant("TAU", Real(std::f64::consts::TAU)),
            Operator::make_constant("E", Real(std::f64::consts::E)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXCEL: Rules = Rules { powers: PowerRules::Excel, decimal_comma: false };
    const PROGRAMMING: Rules = Rules { powers: PowerRules::Programming, ..EXCEL };
    const COMMA: Rules = Rules { decimal_comma: true, ..EXCEL };

    fn eval(text: &str) -> String {
        eval_by(text, EXCEL)
    }

    fn eval_by(text: &str, rules: Rules) -> String {
        match evaluate(text, rules) {
            Ok(o) => o.text,
            Err(e) => format!("{e:?}"),
        }
    }

    fn check(cases: &[(&str, &str)]) {
        for (text, result) in cases {
            assert_eq!(&eval(text), result, "{text}");
        }
    }

    const NOT: &str = "NotAnExpression";

    #[test]
    fn the_clipboard_is_taken_when_it_is_one_expression() {
        assert_eq!(only_line(" 2+2\r\n", EXCEL), Some("2+2"));
        assert_eq!(only_line("=sum(1; 2)", EXCEL), Some("=sum(1; 2)"));
        assert_eq!(only_line("42", EXCEL), Some("42"));
        for text in ["", "  \n", "2+2\n3+3", "2+2\r3", "hello", "2+", "1/0"] {
            assert_eq!(only_line(text, EXCEL), None, "{text:?}");
        }
    }

    #[test]
    fn arithmetic_in_excels_order() {
        check(&[
            ("2+2", "4"),
            ("=2+2", "4"),
            (" = 2 + 2 ", "4"),
            ("2+3*4", "14"),
            ("(2+3)*4", "20"),
            ("10-2-3", "5"),
            ("10-2+3", "11"),
            ("100/10/5", "2"),
            ("100/10*5", "50"),
            ("7*5%3", "2"),
            ("-2^2", "4"),
            ("5-2^2", "1"),
            ("2^3^2", "64"),
            ("2^-1", "0.5"),
            ("2*-3", "-6"),
            ("2--3", "5"),
            ("-(2+3)*2", "-10"),
            ("-sqrt(4)", "-2"),
            ("42", "42"),
        ]);
    }

    #[test]
    fn powers_by_the_rules_of_programming_languages() {
        for (text, excel, programming) in [
            ("-2^2", "4", "-4"),
            ("=-2^2", "4", "-4"),
            ("(-2)^2", "4", "4"),
            ("5-2^2", "1", "1"),
            ("5+-2^2", "9", "1"),
            ("2*-3^2+1", "19", "-17"),
            ("2^3^2", "64", "512"),
            ("(2^3)^2", "64", "64"),
            ("2**3**2", "64", "512"),
            ("2^3^2*2", "128", "1024"),
            ("2^2^3^1", "64", "256"),
            ("2^-1", "0.5", "0.5"),
            ("2^-2^2", "0.0625", "0.0625"),
            ("-2^-2", "0.25", "-0.25"),
            ("2^3!", "64", "64"),
            ("-3^2!", "9", "-9"),
            ("4^50%", "2", "2"),
            ("-5²", "25", "-25"),
            ("5²^2", "625", "625"),
            ("2^3²", "64", "512"),
            ("-10⁻²", "0.01", "-0.01"),
            ("-sqrt(4)^2", "4", "-4"),
            ("-(1+1)^2", "4", "-4"),
            ("-max(1; -2^2; 3^1)", "-4", "-3"),
            ("2pi^2/pi^2", "2", "2"),
            ("-2^2(3)", "12", "-12"),
            ("-√4^2", "4", "-4"),
            ("2^(3^2", "512", "512"),
            ("-power(2; 2)", "-4", "-4"),
            ("-8 mod 3^2", "1", "1"),
            ("-0,5^2", "0,25", "-0,25"),
        ] {
            assert_eq!(eval_by(text, EXCEL), excel, "{text}");
            assert_eq!(eval_by(text, PROGRAMMING), programming, "{text}");
        }
    }

    #[test]
    fn names_in_any_case_and_other_spellings() {
        check(&[
            ("sin(PI)^2", "0"),
            ("sin(pi)^2", "0"),
            ("Sin(Pi/2)", "1"),
            ("PI()", "3.14159265358979"),
            ("2*PI()", "6.28318530717959"),
            ("π", "3.14159265358979"),
            ("e", "2.71828182845905"),
            ("ln(e^2)", "2"),
            ("SQRT(16)", "4"),
            ("√16", "4"),
            ("√(9+16)", "5"),
            ("2√9", "6"),
            ("POWER(2, 10)", "1024"),
            ("2**10", "1024"),
            ("5²", "25"),
            ("10⁻³", "0.001"),
            ("2^10²", "1048576"),
            ("6 × 7", "42"),
            ("6 · 7", "42"),
            ("1 ÷ 4", "0.25"),
            ("5 − 7", "-2"),
            ("1920x1080", "2073600"),
            ("3 x 4", "12"),
            ("2pi", "6.28318530717959"),
            ("2(3+4)", "14"),
            ("(1+2)(3+4)", "21"),
            ("2sin(pi/2)", "2"),
            ("log(1000)", "3"),
            ("log(8, 2)", "3"),
            ("log2(8)", "3"),
            ("sin(30°)", "0.5"),
            ("degrees(pi)", "180"),
            ("min(3, 1, 2)", "1"),
            ("max(3)", "3"),
            ("max(1, 2)*2", "4"),
            ("SUM(1, 2, 3, 4)", "10"),
            ("average(1, 2, 6)", "3"),
            ("2*sum(1, 2)^2", "18"),
            ("hypot(3, 4)", "5"),
            ("atan2(1, 1)*4", "3.14159265358979"),
            ("max(min(4, 5), sqrt(9), -2)", "4"),
        ]);
    }

    #[test]
    fn percent_remainder_and_factorial() {
        check(&[
            ("50%", "0.5"),
            ("200*10%", "20"),
            ("10%-3", "-2.9"),
            ("10% + 1", "1.1"),
            ("(10%)", "0.1"),
            ("2^50%", "1.4142135623731"),
            ("17%5", "2"),
            ("17 % 5", "2"),
            ("17 mod 5", "2"),
            ("17 % -5", "-3"),
            ("-7 % 3", "2"),
            ("mod(-7, 3)", "2"),
            ("5.5 % 2", "1.5"),
            ("0.3 % 0.1", "0"),
            ("5!", "120"),
            ("-3!", "-6"),
            ("2^3!", "64"),
            ("(2+1)!", "6"),
            ("3!!", "720"),
            ("30!", "265252859812191058636308480000000"),
            ("0.5!", "Undefined"),
            ("171!", "TooLarge"),
        ]);
    }

    #[test]
    fn numbers_with_separators() {
        check(&[
            ("1e3+1", "1001"),
            ("1.5E-7*2", "0.0000003"),
            ("1.5E-8*2", "3e-8"),
            ("0xFF+1", "256"),
            ("0b1010", "10"),
            ("0o17", "15"),
            ("1_000_000/2", "500000"),
            (".5*2", "1"),
            ("2.+2", "4"),
            // decimal commas: the result has one too
            ("2,5+2,5", "5"),
            ("0,1+0,2", "0,3"),
            ("0,125*2", "0,25"),
            ("3,14159*2", "6,28318"),
            ("sqrt(6,25)", "2,5"),
            ("max(1,5; 2,5)", "2,5"),
            ("max(1; 2; 3)", "3"),
            ("max(1,5)", "5"),
            ("round(2,345; 2)", "2345"),
            ("round(2,345 + 0,5; 2)", "2,85"),
            // thousands
            ("1,234,567+1", "1234568"),
            ("1,234.5*2", "2469"),
            ("1.234,5*2", "2469"),
            ("1 000 000/4", "250000"),
            ("1 234,5*2", "2469"),
            ("1\u{a0}000*2", "2000"),
            // one or the other: another number tells, else the system
            ("1,500*2", "3000"),
            ("1,500*2.5", "3750"),
            ("1,500+2,5", "4"),
            ("1 2", NOT),
            ("10 20 30", NOT),
            ("12,34,5", NOT),
            ("192.168.0.1", NOT),
            ("192.168.100.200", NOT),
        ]);
    }

    #[test]
    fn a_comma_that_can_be_either_follows_the_system() {
        for (text, point, comma) in [
            ("1,500*2", "3000", "3"),
            ("1,234+1", "1235", "2,234"),
            ("-12,500/2", "-6250", "-6,25"),
            ("round(2,345; 2)", "2345", "2,35"),
            ("sqrt(6,250)", "79.0569415042095", "2,5"),
            ("1,500", "1500", "1,5"),
            // another number tells
            ("1,500+2,5", "4", "4"),
            ("1,500*2.5", "3750", "3750"),
            ("1,500+1,234,567", "1236067", "1236067"),
            ("0,500*2", "1", "1"),
            ("1234,567*2", "2469,134", "2469,134"),
            // nothing to decide
            ("1.500*2", "3", "3"),
            ("2.5*2", "5", "5"),
            ("10/4", "2.5", "2.5"),
            ("1,234,567*2", "2469134", "2469134"),
            ("1,234.5*2", "2469", "2469"),
            ("1.234,5*2", "2469", "2469"),
            ("max(1,500)", "500", "500"),
        ] {
            assert_eq!(eval_by(text, EXCEL), point, "{text}");
            assert_eq!(eval_by(text, COMMA), comma, "{text}, decimal comma");
        }
    }

    #[test]
    fn rounding_errors_do_not_show() {
        check(&[
            ("0.1+0.2", "0.3"),
            ("0.1+0.2-0.3", "0"),
            ("1.1*1.1", "1.21"),
            ("1.005*1000", "1005"),
            ("cos(pi/2)", "0"),
            ("cos(pi/3)", "0.5"),
            ("tan(pi/4)", "1"),
            ("sin(100*pi)", "0"),
            ("sin(1e-20)", "1e-20"),
            ("floor((0.1+0.7)*10)", "8"),
            ("round(1.005; 2)", "1.01"),
            ("round(2.5)", "3"),
            ("round(1234; -2)", "1200"),
            ("round(2/3; 4)", "0.6667"),
            ("1/3", "0.333333333333333"),
            ("1e15+0.5-1e15", "0.5"),
            ("0*-1.5", "0"),
        ]);
    }

    #[test]
    fn whole_numbers_are_exact() {
        check(&[
            ("2^64", "18446744073709551616"),
            ("3^40", "12157665459056928801"),
            ("9007199254740993+0", "9007199254740993"),
            ("12345678901234567890*10", "123456789012345678900"),
            ("2^200", "1.60693804425899e60"),
            ("10^38*10", "1e39"),
            ("(2^64)/2^32", "4294967296"),
        ]);
    }

    #[test]
    fn what_has_no_result() {
        check(&[
            ("1/0", "DivisionByZero"),
            ("0/0", "DivisionByZero"),
            ("5%0", "DivisionByZero"),
            ("0^-1", "DivisionByZero"),
            ("1/sin(pi)", "DivisionByZero"),
            ("sqrt(-1)", "Undefined"),
            ("ln(0)", "Undefined"),
            ("tan(pi/2)", "Undefined"),
            ("asin(2)", "Undefined"),
            ("1+sqrt(-1)*0", "Undefined"),
            ("10^400", "TooLarge"),
            ("1e400", "TooLarge"),
            ("x+1", "UnknownName(\"x\")"),
            ("2*foo", "UnknownName(\"foo\")"),
            ("sin", NOT),
            ("sin + 1", NOT),
            ("sin()", NOT),
            ("sqrt(1; 2)", NOT),
            ("pow(2)", NOT),
            ("2+", NOT),
            ("*2", NOT),
            ("2 */ 3", NOT),
            (")2(", NOT),
            ("2+2)", NOT),
            ("(1, 2)", NOT),
            ("()", NOT),
            ("", NOT),
            ("=", NOT),
            ("===", NOT),
            ("---", NOT),
            ("2+{", NOT),
            ("2e", NOT),
            ("5 != 3", NOT),
            ("a = 2", "UnknownName(\"a\")"),
            ("10:30", NOT),
            ("hello world", "UnknownName(\"hello\")"),
        ]);
        assert_eq!(eval(&"1+".repeat(MAX_BYTES)), NOT);
        // EXCEL closes what was left open
        assert_eq!(eval("2*(3+4"), "14");
        assert_eq!(eval("sqrt(max(4; 16"), "4");
    }

    #[test]
    fn offered_only_when_something_is_calculated() {
        let offered = |t: &str| evaluate(t, EXCEL).is_ok_and(|o| o.worth_offering);
        for t in ["2+2", "sin(pi)", "5!", "2pi", "10-12", "10/4", "3 x 4", "200*10%", "2026 - 12 - 28", "√2", "0,5*3"] {
            assert!(offered(t), "{t}");
        }
        for t in [
            "42",
            "-5",
            "3.14",
            "50%",
            "20°",
            "pi",
            "e",
            "(7)",
            "1 000",
            "2026-12-28",
            "28/12/2026",
            "28-12-2026",
            "00-950",
            "555-12-34",
            "22-345-67-89",
            "2*(3+4",
            "2+",
            "text",
        ] {
            assert!(!offered(t), "{t}");
        }
    }

    #[test]
    fn enter_resolves_a_line_that_starts_with_an_equals_sign() {
        let resolve_line = |line, caret| super::resolve_line(line, caret, EXCEL);
        assert_eq!(resolve_line("=2+2", 4).as_deref(), Some("4"));
        assert_eq!(resolve_line("  =2+2", 6).as_deref(), Some("4"));
        // (in the middle, as in a cell; the bracket the editor closed by itself is after the cursor)
        assert_eq!(resolve_line("=sqrt(16)", 8).as_deref(), Some("4"));
        assert_eq!(resolve_line("=2+2", 0), None);
        assert_eq!(resolve_line("  =2+2", 2), None);
        assert_eq!(resolve_line("2+2", 3), None);
        assert_eq!(resolve_line("=====", 5), None);
        assert_eq!(resolve_line("=1/0", 4), None);
        assert_eq!(resolve_line("= text", 6), None);
        assert_eq!(resolve_line("", 0), None);
    }

    #[test]
    fn the_command_takes_the_line_or_the_selection() {
        let evaluate_edit = |text, sel| super::evaluate_edit(text, sel, EXCEL);
        let (e, left) = evaluate_edit("a\n  2+2 \nb", 5..5).unwrap();
        assert_eq!((e.range, e.replacement.as_str(), e.selection, left), (2..8, "  4 ", 6..6, false));
        let (e, left) = evaluate_edit("sum: 2+3;", 5..8).unwrap();
        assert_eq!((e.range, e.replacement.as_str(), e.selection, left), (5..8, "5", 6..6, false));
        // line by line, what is not an expression stays
        let (e, left) = evaluate_edit("1+1\n\nx\n 2*3", 0..11).unwrap();
        assert_eq!((e.replacement.as_str(), e.selection, left), ("2\n\nx\n 6", 0..7, true));
        assert_eq!(evaluate_edit("x+1", 0..0), Err(Error::UnknownName("x".into())));
        assert_eq!(evaluate_edit("", 0..0), Err(Error::NotAnExpression));
    }

    /// A small generator of random numbers (xorshift), the same in every run.
    struct Random(u64);
    impl Random {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    /// An expression and its value worked out here, by the rules in this module's description.
    fn random_expression(r: &mut Random, depth: usize, rules: Rules) -> (String, f64, u8) {
        // (the last value: how tightly it binds, 3 for a sum up to 0 for a number)
        if depth == 0 || r.below(4) == 0 {
            let n = r.below(9) + 1;
            return (n.to_string(), n as f64, 0);
        }
        let paren = |(t, v, b): (String, f64, u8), max: u8| if b > max { (format!("({t})"), v) } else { (t, v) };
        let a = random_expression(r, depth - 1, rules);
        let b = random_expression(r, depth - 1, rules);
        match r.below(7) {
            0 => {
                let ((a, x), (b, y)) = (paren(a, 3), paren(b, 2));
                (format!("{a}+{b}"), x + y, 3)
            }
            1 => {
                let ((a, x), (b, y)) = (paren(a, 3), paren(b, 2));
                (format!("{a} - {b}"), x - y, 3)
            }
            2 => {
                let ((a, x), (b, y)) = (paren(a, 2), paren(b, 1));
                (format!("{a}*{b}"), x * y, 2)
            }
            3 => {
                let ((a, x), (b, y)) = (paren(a, 2), paren(b, 1));
                (format!("{a} / {b}"), x / y, 2)
            }
            4 => {
                // (a sign has the value 0 with Excel's rules, and 1 otherwise)
                let (a, x) = paren(a, u8::from(rules == EXCEL));
                let (n, m) = (r.below(3) + 1, r.below(2) + 1);
                let value = if rules == EXCEL { x.powi(n as i32).powi(m as i32) } else { x.powi(n.pow(m as u32) as i32) };
                (format!("{a}^{n}^{m}"), value, 1)
            }
            5 => {
                let (a, x) = paren(a, 0);
                (format!("-{a}"), -x, u8::from(rules == PROGRAMMING))
            }
            _ => (format!("max({}; {})", a.0, b.0), a.1.max(b.1), 0),
        }
    }

    #[test]
    fn random_expressions_come_out_right() {
        let mut r = Random(0x2545_f491_4f6c_dd1d);
        for n in 0..40_000 {
            let rules = if n % 2 == 0 { EXCEL } else { PROGRAMMING };
            let (text, value, _) = random_expression(&mut r, 5, rules);
            let Ok(o) = evaluate(&text, rules) else {
                // (a division by zero, or too long)
                assert!(!value.is_finite() || value.abs() > 1e300 || text.len() > MAX_BYTES || text.contains('/'), "{text} = {value}");
                continue;
            };
            let got: f64 = o.text.parse().unwrap();
            // (a difference of nearly equal numbers can lose more digits)
            assert!((got - value).abs() <= 1e-9 * value.abs().max(1.), "{text} ({rules:?}): {got}, not {value}");
        }
    }

    #[test]
    fn no_text_makes_it_panic() {
        const PIECES: [&str; 46] = [
            "1",
            "2.5",
            "0",
            ",",
            ";",
            ".",
            "(",
            ")",
            "(",
            ")",
            "+",
            "-",
            "*",
            "/",
            "^",
            "%",
            "!",
            " ",
            "e",
            "pi",
            "sin(",
            "max(",
            "round(",
            "²",
            "⁻",
            "√",
            "x",
            "mod",
            "=",
            "{",
            "}",
            "[",
            "0x",
            "1e5",
            "E-",
            "_",
            "°",
            "ł",
            "日",
            "\t",
            "\u{a0}",
            "1 000",
            "'",
            "log",
            "9999999999999",
            "fact(",
        ];
        let mut r = Random(0x9e37_79b9_7f4a_7c15);
        for _ in 0..200_000 {
            let n = r.below(12) + 1;
            let text: String = (0..n).map(|_| PIECES[r.below(PIECES.len())]).collect();
            let _ = (evaluate(&text, EXCEL), evaluate(&text, PROGRAMMING), evaluate(&text, COMMA));
        }
        for deep in [
            "(".repeat(999),
            "-".repeat(999),
            "-(".repeat(499) + "1",
            "2^".repeat(499) + "2",
            "sin(".repeat(249) + "1",
            "1".to_string() + &"!".repeat(900),
        ] {
            let _ = (evaluate(&deep, EXCEL), evaluate(&deep, PROGRAMMING));
        }
    }
}
