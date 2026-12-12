//! Expressions on an item's animated properties: a short formula that
//! changes the keyed value over time, such as `wiggle(2, 0.03)` to shake a
//! position or `value * (1 + 0.1 * sin(time * 6))` to make it breathe.
//!
//! A small language of our own (numbers, pairs `[x, y]`, `+ - * / % ^`,
//! `time`, `value`, `duration`, `pi` and the functions in [`FUNCTIONS`]),
//! never a script engine: it cannot loop, read files or run for long. The
//! smooth noise behind `wiggle` and `noise` is adapted from EffectCraft
//! (MIT, commit 92b6014, `crates/expr/src/noise.rs`); the meaning of
//! `wiggle`, `linear` and `ease` follows its expression prelude.

/// Longest expression accepted, in characters.
pub const MAX_LEN: usize = 1000;
/// Deepest nesting of brackets and calls.
const MAX_DEPTH: usize = 48;

/// A number or a pair, as properties are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Val {
    N(f64),
    P([f64; 2]),
}

impl Val {
    fn map(self, f: impl Fn(f64) -> f64) -> Val {
        match self {
            Val::N(a) => Val::N(f(a)),
            Val::P(p) => Val::P(p.map(f)),
        }
    }
    fn zip(self, o: Val, f: impl Fn(f64, f64) -> f64) -> Val {
        match (self, o) {
            (Val::N(a), Val::N(b)) => Val::N(f(a, b)),
            (Val::P(a), Val::N(b)) => Val::P(a.map(|x| f(x, b))),
            (Val::N(a), Val::P(b)) => Val::P(b.map(|y| f(a, y))),
            (Val::P(a), Val::P(b)) => Val::P([f(a[0], b[0]), f(a[1], b[1])]),
        }
    }
    fn num(self) -> Result<f64, String> {
        match self {
            Val::N(a) => Ok(a),
            Val::P(_) => Err("se esperaba un número y hay un par".into()),
        }
    }
    pub fn finite(self) -> bool {
        match self {
            Val::N(a) => a.is_finite(),
            Val::P(p) => p.iter().all(|v| v.is_finite()),
        }
    }
    /// As a property value: a number fills both sides of a pair.
    pub fn to_pair(self, pair: bool) -> [f64; 2] {
        match (self, pair) {
            (Val::N(a), true) => [a, a],
            (Val::N(a), false) => [a, 0.0],
            (Val::P(p), true) => p,
            (Val::P(p), false) => [p[0], 0.0],
        }
    }
}

/// Names the language knows, with their Spanish description for the inspector.
pub const FUNCTIONS: &[(&str, &str)] = &[
    ("wiggle(frecuencia, cantidad)", "tiembla alrededor del valor, tantas veces por segundo"),
    ("linear(t, t0, t1, a, b)", "pasa de a a b mientras t va de t0 a t1"),
    ("ease(t, t0, t1, a, b)", "igual, con arranque y llegada suaves"),
    ("noise(x)", "ruido suave entre -1 y 1"),
    ("random(a, b)", "un número al azar entre a y b, distinto en cada instante"),
    ("valueAt(t)", "el valor con claves en el segundo t"),
    ("sin, cos, tan, asin, acos, atan, atan2", "trigonometría en radianes"),
    ("abs, sqrt, exp, ln, pow, floor, ceil, round, sign", "cálculo"),
    ("min, max, clamp(x, a, b), length(p)", "límites y longitud de un par"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
}

#[derive(Clone, Debug)]
enum Node {
    Num(f64),
    Var(&'static str),
    Neg(Box<Node>),
    Bin(Op, Box<Node>, Box<Node>),
    Index(Box<Node>, Box<Node>),
    Pair(Box<Node>, Box<Node>),
    Call(&'static str, Vec<Node>),
}

/// A parsed expression, ready to run at any time.
#[derive(Clone, Debug)]
pub struct Expr(Node);

/// What an expression can see.
pub struct Ctx<'a> {
    /// Seconds from the start of the item.
    pub time: f64,
    /// The keyed value at this time.
    pub value: Val,
    /// Seconds the item lasts.
    pub duration: f64,
    /// Makes `wiggle`, `noise` and `random` differ between items.
    pub seed: u64,
    /// The keyed value at another time (seconds from the start of the item).
    pub at: &'a dyn Fn(f64) -> Val,
}

const VARS: &[&str] = &["time", "value", "duration", "pi"];
/// Functions and how many arguments they take (least, most).
const CALLS: &[(&str, usize, usize)] = &[
    ("sin", 1, 1),
    ("cos", 1, 1),
    ("tan", 1, 1),
    ("asin", 1, 1),
    ("acos", 1, 1),
    ("atan", 1, 1),
    ("atan2", 2, 2),
    ("abs", 1, 1),
    ("sqrt", 1, 1),
    ("exp", 1, 1),
    ("ln", 1, 1),
    ("pow", 2, 2),
    ("floor", 1, 1),
    ("ceil", 1, 1),
    ("round", 1, 1),
    ("sign", 1, 1),
    ("min", 2, 2),
    ("max", 2, 2),
    ("clamp", 3, 3),
    ("length", 1, 1),
    ("noise", 1, 1),
    ("random", 0, 2),
    ("wiggle", 2, 4),
    ("linear", 3, 5),
    ("ease", 3, 5),
    ("valueAt", 1, 1),
];

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Sym(char),
}

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let start = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            if i < c.len() && (c[i] == 'e' || c[i] == 'E') && c.get(i + 1).is_some_and(|d| d.is_ascii_digit() || *d == '-' || *d == '+') {
                i += 2;
                while i < c.len() && c[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let t: String = c[start..i].iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| format!("«{t}» no es un número"))?));
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Tok::Name(c[start..i].iter().collect()));
        } else if "+-*/%^()[],".contains(ch) {
            out.push(Tok::Sym(ch));
            i += 1;
        } else {
            return Err(format!("no se entiende «{ch}»"));
        }
    }
    Ok(out)
}

struct Parser {
    t: Vec<Tok>,
    i: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn eat(&mut self, ch: char) -> bool {
        if self.peek() == Some(&Tok::Sym(ch)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, ch: char) -> Result<(), String> {
        if self.eat(ch) {
            Ok(())
        } else {
            Err(format!("falta «{ch}»"))
        }
    }
    fn deeper(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("la expresión anida demasiado".into());
        }
        Ok(())
    }
    fn expr(&mut self) -> Result<Node, String> {
        self.deeper()?;
        let mut a = self.term()?;
        loop {
            let op = if self.eat('+') {
                Op::Add
            } else if self.eat('-') {
                Op::Sub
            } else {
                break;
            };
            a = Node::Bin(op, Box::new(a), Box::new(self.term()?));
        }
        self.depth -= 1;
        Ok(a)
    }
    fn term(&mut self) -> Result<Node, String> {
        let mut a = self.unary()?;
        loop {
            let op = if self.eat('*') {
                Op::Mul
            } else if self.eat('/') {
                Op::Div
            } else if self.eat('%') {
                Op::Rem
            } else {
                break;
            };
            a = Node::Bin(op, Box::new(a), Box::new(self.unary()?));
        }
        Ok(a)
    }
    fn unary(&mut self) -> Result<Node, String> {
        if self.eat('-') {
            self.deeper()?;
            let n = Node::Neg(Box::new(self.unary()?));
            self.depth -= 1;
            return Ok(n);
        }
        if self.eat('+') {
            return self.unary();
        }
        let base = self.postfix()?;
        if self.eat('^') {
            // Right associative, and above the sign: -2^2 is -4.
            self.deeper()?;
            let e = self.unary()?;
            self.depth -= 1;
            return Ok(Node::Bin(Op::Pow, Box::new(base), Box::new(e)));
        }
        Ok(base)
    }
    fn postfix(&mut self) -> Result<Node, String> {
        let mut a = self.primary()?;
        while self.eat('[') {
            let i = self.expr()?;
            self.expect(']')?;
            a = Node::Index(Box::new(a), Box::new(i));
        }
        Ok(a)
    }
    fn primary(&mut self) -> Result<Node, String> {
        match self.t.get(self.i).cloned() {
            Some(Tok::Num(n)) => {
                self.i += 1;
                Ok(Node::Num(n))
            }
            Some(Tok::Sym('(')) => {
                self.i += 1;
                let e = self.expr()?;
                self.expect(')')?;
                Ok(e)
            }
            Some(Tok::Sym('[')) => {
                self.i += 1;
                let a = self.expr()?;
                self.expect(',')?;
                let b = self.expr()?;
                self.expect(']')?;
                Ok(Node::Pair(Box::new(a), Box::new(b)))
            }
            Some(Tok::Name(name)) => {
                self.i += 1;
                if self.eat('(') {
                    let &(f, lo, hi) = CALLS.iter().find(|c| c.0 == name).ok_or_else(|| format!("la función «{name}» no existe"))?;
                    let mut args = Vec::new();
                    if !self.eat(')') {
                        loop {
                            args.push(self.expr()?);
                            if self.eat(')') {
                                break;
                            }
                            self.expect(',')?;
                        }
                    }
                    if args.len() < lo || args.len() > hi {
                        return Err(if lo == hi { format!("«{f}» lleva {lo} datos") } else { format!("«{f}» lleva de {lo} a {hi} datos") });
                    }
                    Ok(Node::Call(f, args))
                } else {
                    let v = VARS.iter().find(|v| **v == name).ok_or_else(|| format!("«{name}» no existe; se puede usar time, value, duration y pi"))?;
                    Ok(Node::Var(v))
                }
            }
            Some(Tok::Sym(c)) => Err(format!("sobra «{c}»")),
            None => Err("la expresión está incompleta".into()),
        }
    }
}

/// Read an expression; the error says what is wrong, in Spanish.
pub fn parse(s: &str) -> Result<Expr, String> {
    if s.chars().count() > MAX_LEN {
        return Err(format!("la expresión pasa de {MAX_LEN} caracteres"));
    }
    let mut p = Parser { t: lex(s)?, i: 0, depth: 0 };
    if p.t.is_empty() {
        return Err("la expresión está vacía".into());
    }
    let e = p.expr()?;
    if let Some(t) = p.peek() {
        return Err(match t {
            Tok::Sym(c) => format!("sobra «{c}»"),
            Tok::Num(n) => format!("sobra «{n}»"),
            Tok::Name(n) => format!("sobra «{n}»"),
        });
    }
    Ok(Expr(e))
}

// Smooth noise, adapted from EffectCraft's `noise.rs`.

/// SplitMix64 finaliser: a good 64-bit mixing function.
pub fn hash64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn mix(parts: &[u64]) -> u64 {
    parts.iter().fold(0x2545_f491_4f6c_dd1d, |h, p| hash64(h ^ hash64(*p)))
}

/// Uniform in `[0, 1)`.
fn unit(seed: u64) -> f64 {
    (hash64(seed) >> 11) as f64 / (1u64 << 53) as f64
}

fn lattice(seed: u64, i: i64) -> f64 {
    unit(seed ^ hash64(i as u64)) * 2.0 - 1.0
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Smooth 1D value noise in `[-1, 1]`.
pub fn noise1(seed: u64, x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    let i = x.floor();
    let u = fade(x - i);
    let i = i as i64;
    let (a, b) = (lattice(seed, i), lattice(seed, i.wrapping_add(1)));
    a + (b - a) * u
}

/// Per-dimension wiggle offsets: `Σ amp·mult^k · noise(freq·2^k·t)`; with one
/// octave each lies in `[-amp, amp]`.
fn wiggle(seed: u64, dim: usize, freq: f64, amp: f64, octaves: f64, amp_mult: f64, t: f64) -> f64 {
    let octaves = if octaves.is_finite() { octaves.clamp(1.0, 16.0) as usize } else { 1 };
    let (mut a, mut f, mut sum) = (amp, freq, 0.0);
    for k in 0..octaves {
        let s = mix(&[seed, dim as u64, k as u64]);
        // Each octave's phase apart, so octaves don't share lattice points.
        sum += a * noise1(s, f * t + unit(s) * 1000.0);
        a *= amp_mult;
        f *= 2.0;
    }
    sum
}

impl Expr {
    pub fn eval(&self, c: &Ctx) -> Result<Val, String> {
        let v = eval(&self.0, c)?;
        if !v.finite() {
            return Err("el resultado no es un número válido".into());
        }
        Ok(v)
    }
}

fn eval(n: &Node, c: &Ctx) -> Result<Val, String> {
    Ok(match n {
        Node::Num(x) => Val::N(*x),
        Node::Var(v) => match *v {
            "time" => Val::N(c.time),
            "value" => c.value,
            "duration" => Val::N(c.duration),
            _ => Val::N(std::f64::consts::PI),
        },
        Node::Neg(a) => eval(a, c)?.map(|x| -x),
        Node::Bin(op, a, b) => {
            let (a, b) = (eval(a, c)?, eval(b, c)?);
            match op {
                Op::Add => a.zip(b, |x, y| x + y),
                Op::Sub => a.zip(b, |x, y| x - y),
                Op::Mul => a.zip(b, |x, y| x * y),
                Op::Div => a.zip(b, |x, y| x / y),
                Op::Rem => a.zip(b, |x, y| x.rem_euclid(y)),
                Op::Pow => a.zip(b, f64::powf),
            }
        }
        Node::Index(a, i) => {
            let i = eval(i, c)?.num()?;
            match eval(a, c)? {
                Val::P(p) if i == 0.0 || i == 1.0 => Val::N(p[i as usize]),
                Val::P(_) => return Err("un par solo tiene [0] y [1]".into()),
                Val::N(_) => return Err("solo un par tiene [0] y [1]".into()),
            }
        }
        Node::Pair(a, b) => Val::P([eval(a, c)?.num()?, eval(b, c)?.num()?]),
        Node::Call(f, args) => {
            let v: Vec<Val> = args.iter().map(|a| eval(a, c)).collect::<Result<_, _>>()?;
            let n = |i: usize| v[i].num();
            match *f {
                "sin" => v[0].map(f64::sin),
                "cos" => v[0].map(f64::cos),
                "tan" => v[0].map(f64::tan),
                "asin" => v[0].map(f64::asin),
                "acos" => v[0].map(f64::acos),
                "atan" => v[0].map(f64::atan),
                "atan2" => v[0].zip(v[1], f64::atan2),
                "abs" => v[0].map(f64::abs),
                "sqrt" => v[0].map(f64::sqrt),
                "exp" => v[0].map(f64::exp),
                "ln" => v[0].map(f64::ln),
                "pow" => v[0].zip(v[1], f64::powf),
                "floor" => v[0].map(f64::floor),
                "ceil" => v[0].map(f64::ceil),
                "round" => v[0].map(f64::round),
                "sign" => v[0].map(|x| if x == 0.0 { 0.0 } else { x.signum() }),
                "min" => v[0].zip(v[1], f64::min),
                "max" => v[0].zip(v[1], f64::max),
                "clamp" => v[0].zip(v[1], f64::max).zip(v[2], f64::min),
                "length" => match v[0] {
                    Val::P(p) => Val::N(p[0].hypot(p[1])),
                    Val::N(x) => Val::N(x.abs()),
                },
                "noise" => v[0].map(|x| noise1(c.seed, x)),
                "random" => {
                    let u = unit(mix(&[c.seed, c.time.to_bits(), 7]));
                    match v.len() {
                        0 => Val::N(u),
                        1 => v[0].map(|b| u * b),
                        _ => v[0].zip(v[1], |a, b| a + (b - a) * u),
                    }
                }
                "wiggle" => {
                    let (freq, amp) = (n(0)?, n(1)?);
                    let oct = if v.len() > 2 { n(2)? } else { 1.0 };
                    let mult = if v.len() > 3 { n(3)? } else { 0.5 };
                    let w = |d| wiggle(c.seed, d, freq, amp, oct, mult, c.time);
                    match c.value {
                        Val::N(x) => Val::N(x + w(0)),
                        Val::P(p) => Val::P([p[0] + w(0), p[1] + w(1)]),
                    }
                }
                "linear" | "ease" => {
                    // linear(t, a, b) runs over 0..1; the long form gives the range.
                    let (t, t0, t1, a, b) = if v.len() == 3 { (n(0)?, 0.0, 1.0, v[1], v[2]) } else if v.len() == 5 { (n(0)?, n(1)?, n(2)?, v[3], v[4]) } else { return Err(format!("«{f}» lleva 3 o 5 datos")) };
                    let mut u = if t1 == t0 { if t >= t1 { 1.0 } else { 0.0 } } else { ((t - t0) / (t1 - t0)).clamp(0.0, 1.0) };
                    if *f == "ease" {
                        u = u * u * (3.0 - 2.0 * u);
                    }
                    a.zip(b, |x, y| x + (y - x) * u)
                }
                "valueAt" => (c.at)(n(0)?),
                _ => return Err(format!("la función «{f}» no existe")),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &str, time: f64, value: Val) -> Result<Val, String> {
        let at = |t: f64| Val::N(t * 10.0);
        parse(s)?.eval(&Ctx { time, value, duration: 4.0, seed: 9, at: &at })
    }

    #[test]
    fn arithmetic_pairs_and_functions_work_like_a_calculator() {
        assert_eq!(run("1 + 2 * 3 - 4 / 2", 0.0, Val::N(0.0)), Ok(Val::N(5.0)));
        assert_eq!(run("-2^2", 0.0, Val::N(0.0)), Ok(Val::N(-4.0)));
        assert_eq!(run("value * 2 + [1, 0]", 0.0, Val::P([0.5, 0.25])), Ok(Val::P([2.0, 0.5])));
        assert_eq!(run("value[1]", 0.0, Val::P([0.5, 0.25])), Ok(Val::N(0.25)));
        assert_eq!(run("clamp(time * 100, 0, 30)", 2.0, Val::N(0.0)), Ok(Val::N(30.0)));
        assert_eq!(run("linear(time, 0, 2, 0, 100)", 1.0, Val::N(0.0)), Ok(Val::N(50.0)));
        assert_eq!(run("ease(time, 0, 2, 0, 100)", 1.0, Val::N(0.0)), Ok(Val::N(50.0)));
        assert!(matches!(run("ease(time, 0, 2, 0, 100)", 0.5, Val::N(0.0)), Ok(Val::N(x)) if x < 25.0));
        assert_eq!(run("valueAt(time - 1)", 3.0, Val::N(0.0)), Ok(Val::N(20.0)));
        assert_eq!(run("length([3, 4]) + duration", 0.0, Val::N(0.0)), Ok(Val::N(9.0)));
    }

    #[test]
    fn wiggle_shakes_around_the_value_smoothly_and_the_same_each_time() {
        let base = Val::P([0.5, 0.5]);
        let mut prev = None;
        for i in 0..300 {
            let t = i as f64 / 60.0;
            let Ok(Val::P(p)) = run("wiggle(2, 0.1)", t, base) else { panic!() };
            assert!(p.iter().all(|v| (v - 0.5).abs() <= 0.1 + 1e-12));
            if let Some(q) = prev {
                let q: [f64; 2] = q;
                assert!((p[0] - q[0]).abs() < 0.02, "smooth at {t}");
            }
            prev = Some(p);
        }
        assert_eq!(run("wiggle(2, 0.1)", 1.3, base), run("wiggle(2, 0.1)", 1.3, base));
        // Both sides move, each its own way.
        let Ok(Val::P(p)) = run("wiggle(2, 0.1)", 1.3, base) else { panic!() };
        assert_ne!(p[0], p[1]);
        let r = run("random(5, 6)", 0.7, base).unwrap();
        assert!(matches!(r, Val::N(x) if (5.0..6.0).contains(&x)));
    }

    #[test]
    fn mistakes_and_hostile_input_are_explained_not_run() {
        for (bad, says) in [("", "vacía"), ("1 +", "incompleta"), ("foo", "no existe"), ("bar(1)", "no existe"), ("sin(1, 2)", "lleva"), ("(1", "falta"), ("1 2", "sobra"), ("2 $ 3", "no se entiende"), ("value[2]", "par")] {
            let e = run(bad, 0.0, Val::P([0.0, 0.0])).unwrap_err();
            assert!(e.contains(says), "{bad}: {e}");
        }
        assert!(run("1 / 0", 0.0, Val::N(0.0)).unwrap_err().contains("válido"));
        assert!(parse(&"(".repeat(200)).unwrap_err().contains("anida"));
        assert!(parse(&"-".repeat(200)).is_err());
        assert!(parse(&"1+".repeat(600)).unwrap_err().contains("caracteres"));
    }
}
