//! A formula's value worked out as the workbook is written, and kept beside the formula. A program that works formulas
//! out shows its own; one that only shows the file shows what the file holds, and Quick Look (what an iPhone and a Mac
//! show a spreadsheet with) is one, so a total kept without its value shows there as an empty cell. Only what totals
//! and simple sums need is worked out: numbers, cells and ranges of the same sheet, + - * / and brackets, and SUM,
//! AVERAGE, MIN, MAX, COUNT and ROUND. Anything else is left to the program that opens the file.

use serde_json::Value;

/// How deep formulas may lean on formulas, and how many cells one range may hold.
const DEPTH: usize = 32;
/// The most brackets and signs one formula nests: each is a step down the stack, which a deep one would overflow.
const NEST: usize = 64;
const CELLS: usize = 100_000;

/// The cells a sheet's formulas may read in all, so that formulas leaning on many others end: those after it is
/// spent are left to the program.
pub struct Budget(std::cell::Cell<usize>);

impl Budget {
    pub fn new() -> Budget {
        Budget(std::cell::Cell::new(2_000_000))
    }

    fn spend(&self) -> Option<()> {
        let left = self.0.get().checked_sub(1)?;
        self.0.set(left);
        Some(())
    }
}

/// The value of `formula` (without its `=`) on `rows`, when it can be worked out here.
pub fn value(formula: &str, rows: &[Vec<Value>], budget: &Budget) -> Option<f64> {
    eval(formula, rows, 0, budget)
}

fn eval(formula: &str, rows: &[Vec<Value>], depth: usize, budget: &Budget) -> Option<f64> {
    if depth > DEPTH {
        return None;
    }
    budget.spend()?;
    let tokens = tokens(formula)?;
    let mut p = Parser { tokens, at: 0, rows, depth, budget, nest: 0 };
    let v = p.expr()?;
    (p.at == p.tokens.len() && v.is_finite()).then_some(v)
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    /// A cell: its column and row, from zero.
    Cell(usize, usize),
    Name(String),
    Op(char),
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let start = i;
            while chars.get(i).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                i += 1;
            }
            out.push(Token::Number(chars.get(start..i)?.iter().collect::<String>().parse().ok()?));
        } else if c.is_ascii_alphabetic() || c == '$' {
            let start = i;
            while chars.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == '$' || *c == '_' || *c == '.') {
                i += 1;
            }
            let word: String = chars.get(start..i)?.iter().collect();
            out.push(match cell(&word) {
                Some((c, r)) => Token::Cell(c, r),
                None if chars.get(i) == Some(&'(') => Token::Name(word.to_ascii_uppercase()),
                None => return None,
            });
        } else if "+-*/(),:".contains(c) {
            out.push(Token::Op(c));
            i += 1;
        } else {
            return None;
        }
    }
    Some(out)
}

/// `B12` or `$B$12` as its column and row, from zero.
fn cell(word: &str) -> Option<(usize, usize)> {
    let word = word.replace('$', "");
    let split = word.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = word.split_at(split);
    if letters.is_empty() || letters.len() > 3 || !letters.chars().all(|c| c.is_ascii_alphabetic()) || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let col = letters.chars().try_fold(0usize, |n, c| Some(n * 26 + usize::from(u8::try_from(c.to_ascii_uppercase()).ok()? - b'A' + 1)))? - 1;
    let row: usize = digits.parse().ok()?;
    Some((col, row.checked_sub(1)?))
}

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    rows: &'a [Vec<Value>],
    depth: usize,
    budget: &'a Budget,
    nest: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn eat(&mut self, op: char) -> bool {
        if self.peek() == Some(&Token::Op(op)) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        loop {
            if self.eat('+') {
                v += self.term()?;
            } else if self.eat('-') {
                v -= self.term()?;
            } else {
                return Some(v);
            }
        }
    }

    fn term(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        loop {
            if self.eat('*') {
                v *= self.unary()?;
            } else if self.eat('/') {
                let d = self.unary()?;
                if d == 0.0 {
                    return None;
                }
                v /= d;
            } else {
                return Some(v);
            }
        }
    }

    fn unary(&mut self) -> Option<f64> {
        self.nest += 1;
        let v = if self.nest > NEST { None } else { self.operand() };
        self.nest -= 1;
        v
    }

    fn operand(&mut self) -> Option<f64> {
        if self.eat('-') {
            return Some(-self.unary()?);
        }
        if self.eat('+') {
            return self.unary();
        }
        match self.peek()?.clone() {
            Token::Number(n) => {
                self.at += 1;
                Some(n)
            }
            Token::Cell(c, r) => {
                self.at += 1;
                self.number(c, r)
            }
            Token::Op('(') => {
                self.at += 1;
                let v = self.expr()?;
                self.eat(')').then_some(v)
            }
            Token::Name(name) => {
                self.at += 2;
                self.function(&name)
            }
            Token::Op(_) => None,
        }
    }

    /// A cell's value as a number: a number, a formula worked out, or nothing for an empty cell.
    fn cell_value(&self, c: usize, r: usize) -> Option<Option<f64>> {
        self.budget.spend()?;
        match self.rows.get(r).and_then(|row| row.get(c)) {
            None | Some(Value::Null) => Some(None),
            Some(Value::Number(n)) => Some(n.as_f64()),
            Some(Value::String(s)) if s.starts_with('=') => eval(s.get(1..)?, self.rows, self.depth + 1, self.budget).map(Some),
            Some(_) => Some(None),
        }
    }

    /// A cell in arithmetic: empty counts as nothing, text cannot be counted.
    fn number(&self, c: usize, r: usize) -> Option<f64> {
        match self.rows.get(r).and_then(|row| row.get(c)) {
            Some(Value::String(s)) if !s.starts_with('=') => None,
            Some(Value::Bool(b)) => Some(f64::from(u8::from(*b))),
            _ => Some(self.cell_value(c, r)?.unwrap_or(0.0)),
        }
    }

    /// The numbers an argument gives: a range's numbers, or one expression's value.
    fn argument(&mut self) -> Option<Vec<f64>> {
        if let (Some(Token::Cell(c1, r1)), Some(Token::Op(':')), Some(Token::Cell(c2, r2))) = (self.tokens.get(self.at), self.tokens.get(self.at + 1), self.tokens.get(self.at + 2)) {
            let (c1, r1, c2, r2) = (*c1.min(c2), *r1.min(r2), *c1.max(c2), *r1.max(r2));
            self.at += 3;
            if (c2 - c1 + 1).saturating_mul(r2 - r1 + 1) > CELLS {
                return None;
            }
            let mut out = vec![];
            for r in r1..=r2.min(self.rows.len().saturating_sub(1)) {
                for c in c1..=c2 {
                    if let Some(v) = self.cell_value(c, r)? {
                        out.push(v);
                    }
                }
            }
            return Some(out);
        }
        if let Some(Token::Cell(c, r)) = self.tokens.get(self.at).cloned()
            && matches!(self.tokens.get(self.at + 1), Some(Token::Op(',' | ')')))
        {
            self.at += 1;
            return Some(self.cell_value(c, r)?.into_iter().collect());
        }
        Some(vec![self.expr()?])
    }

    fn function(&mut self, name: &str) -> Option<f64> {
        let mut values: Vec<Vec<f64>> = vec![];
        if !self.eat(')') {
            loop {
                values.push(self.argument()?);
                if self.eat(')') {
                    break;
                }
                if !self.eat(',') {
                    return None;
                }
            }
        }
        let all: Vec<f64> = values.iter().flatten().copied().collect();
        match name {
            "SUM" => Some(all.iter().sum()),
            "AVERAGE" if !all.is_empty() => Some(all.iter().sum::<f64>() / all.len() as f64),
            "MIN" => Some(all.iter().copied().reduce(f64::min).unwrap_or(0.0)),
            "MAX" => Some(all.iter().copied().reduce(f64::max).unwrap_or(0.0)),
            "COUNT" => Some(all.len() as f64),
            "ROUND" => match (values.first().map(Vec::as_slice), values.get(1).map(Vec::as_slice), values.len()) {
                (Some([x]), Some([digits]), 2) => {
                    let scale = 10f64.powi(digits.round() as i32);
                    Some((x * scale).round() / scale)
                }
                _ => None,
            },
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rows() -> Vec<Vec<Value>> {
        serde_json::from_value(json!([
            ["Ay", "Tutar", "Adet"],
            ["Ocak", 1200.5, 3],
            ["Şubat", 800, null],
            ["Mart", "yok", 2],
            ["Toplam", "=SUM(B2:B4)", "=SUM(C2:C4)"],
            ["Ortalama", "=ROUND(AVERAGE(B2:B3), 1)", "=B5/C5"]
        ]))
        .unwrap()
    }

    fn value(formula: &str, rows: &[Vec<Value>]) -> Option<f64> {
        super::value(formula, rows, &Budget::new())
    }

    #[test]
    fn totals_and_simple_sums_are_worked_out() {
        let rows = rows();
        assert_eq!(value("SUM(B2:B4)", &rows), Some(2000.5));
        assert_eq!(value("ROUND(AVERAGE(B2:B3), 1)", &rows), Some(1000.3));
        assert_eq!(value("B5/C5", &rows), Some(400.1), "formulas on formulas");
        assert_eq!(value("-(B2 + 2) * 2 - $C$2", &rows), Some(-2408.0));
        assert_eq!(value("MAX(B2:B3, 5000) + MIN(C2:C4) + COUNT(A1:C4)", &rows), Some(5006.0));
        assert_eq!(value("sum(B2,B3)", &rows), Some(2000.5));
    }

    #[test]
    fn what_cannot_be_worked_out_here_is_left_to_the_program() {
        let rows = rows();
        for f in ["VLOOKUP(A2, A1:B4, 2)", "B4 + 1", "B2/0", "Sheet2!A1", "A1 & B1", "SUM(B2:B4", "B2 B3"] {
            assert_eq!(value(f, &rows), None, "{f}");
        }
        let looping: Vec<Vec<Value>> = serde_json::from_value(json!([["=A2"], ["=A1"]])).unwrap();
        assert_eq!(value("A1", &looping), None, "a loop ends");
        let spent = Budget(std::cell::Cell::new(3));
        assert_eq!(super::value("SUM(B2:B4)", &rows, &spent), None, "a spent budget works nothing more out");
    }

    #[test]
    fn a_formula_nested_deeper_than_the_stack_takes_is_left_to_the_program() {
        let deep = format!("{}1{}", "(".repeat(200_000), ")".repeat(200_000));
        assert_eq!(value(&deep, &rows()), None);
        assert_eq!(value(&format!("{}1", "-".repeat(200_000)), &rows()), None);
        assert_eq!(value("((-1))", &rows()), Some(-1.0));
    }
}
