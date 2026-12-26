//! Reads the path syntax of SVG.

use swash::zeno::{Angle, ArcSize, ArcSweep, Command, PathBuilder, Vector};

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}
impl Reader<'_> {
    fn skip(&mut self) {
        while self.b.get(self.i).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
            self.i += 1;
        }
    }
    /// The next command letter, if there is one before the next number.
    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.b.get(self.i)?;
        c.is_ascii_alphabetic().then(|| {
            self.i += 1;
            c
        })
    }
    fn number(&mut self) -> Option<f32> {
        self.skip();
        let start = self.i;
        let at = |i: usize| self.b.get(i).copied().unwrap_or(0);
        let mut i = start;
        if matches!(at(i), b'+' | b'-') {
            i += 1;
        }
        let mut dot = false;
        while at(i).is_ascii_digit() || (at(i) == b'.' && !dot) {
            dot |= at(i) == b'.';
            i += 1;
        }
        if matches!(at(i), b'e' | b'E') {
            let digits = i + 1 + matches!(at(i + 1), b'+' | b'-') as usize;
            if at(digits).is_ascii_digit() {
                i = digits;
                while at(i).is_ascii_digit() {
                    i += 1;
                }
            }
        }
        let n = std::str::from_utf8(&self.b[start..i]).ok()?.parse::<f32>().ok()?;
        self.i = i;
        // Larger ones would overflow while drawing.
        (n.abs() <= 1.0e9).then_some(n)
    }
    /// Arc flags are single digits that may run into the next number.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let c = *self.b.get(self.i)?;
        matches!(c, b'0' | b'1').then(|| {
            self.i += 1;
            c == b'1'
        })
    }
    fn point(&mut self, base: Vector) -> Option<Vector> {
        Some(Vector::new(base.x + self.number()?, base.y + self.number()?))
    }
}

/// Parses path data. Like browsers do, it keeps everything before the first mistake.
pub(crate) fn parse(d: &str) -> Vec<Command> {
    let mut out = Vec::new();
    segments(&mut Reader { b: d.as_bytes(), i: 0 }, &mut out);
    dots(&mut out);
    out
}

fn segments(r: &mut Reader, out: &mut Vec<Command>) -> Option<()> {
    let (mut at, mut start) = (Vector::ZERO, Vector::ZERO);
    let mut cmd = 0u8;
    // The control point that a smooth curve continues, and its kind of curve.
    let mut control: Option<(u8, Vector)> = None;
    let mut closed = false;
    loop {
        match r.command() {
            Some(c) => cmd = c,
            // Numbers right after a move are lines.
            None if cmd == b'M' => cmd = b'L',
            None if cmd == b'm' => cmd = b'l',
            None if matches!(cmd, 0 | b'z' | b'Z') => return None,
            None => {}
        }
        let upper = cmd.to_ascii_uppercase();
        if out.is_empty() && upper != b'M' {
            return None;
        }
        if closed && !matches!(upper, b'M' | b'Z') {
            out.move_to(start);
        }
        closed = false;
        let base = if cmd.is_ascii_lowercase() { at } else { Vector::ZERO };
        let reflect = |kind: u8| match control {
            Some((k, c)) if k == kind => Vector::new(2.0 * at.x - c.x, 2.0 * at.y - c.y),
            _ => at,
        };
        let mut next = None;
        match upper {
            b'M' => {
                at = r.point(base)?;
                start = at;
                out.move_to(at);
            }
            b'L' => {
                at = r.point(base)?;
                out.line_to(at);
            }
            b'H' => {
                at.x = base.x + r.number()?;
                out.line_to(at);
            }
            b'V' => {
                at.y = base.y + r.number()?;
                out.line_to(at);
            }
            b'C' | b'S' => {
                let c1 = if upper == b'C' { r.point(base)? } else { reflect(b'C') };
                let (c2, to) = (r.point(base)?, r.point(base)?);
                out.curve_to(c1, c2, to);
                next = Some((b'C', c2));
                at = to;
            }
            b'Q' | b'T' => {
                let c = if upper == b'Q' { r.point(base)? } else { reflect(b'Q') };
                at = r.point(base)?;
                out.quad_to(c, at);
                next = Some((b'Q', c));
            }
            b'A' => {
                let (rx, ry, turn) = (r.number()?.abs(), r.number()?.abs(), r.number()?);
                let size = if r.flag()? { ArcSize::Large } else { ArcSize::Small };
                let sweep = if r.flag()? { ArcSweep::Positive } else { ArcSweep::Negative };
                let to = r.point(base)?;
                if rx == 0.0 || ry == 0.0 {
                    out.line_to(to);
                } else if to != at {
                    out.arc_to(rx, ry, Angle::from_degrees(turn), size, sweep, to);
                }
                at = to;
            }
            b'Z' => {
                out.close();
                at = start;
                closed = true;
            }
            _ => return None,
        }
        control = next;
    }
}

/// Lengthens lines that are only there for their round caps, because the stroker
/// leaves out what is almost a point.
fn dots(cmds: &mut [Command]) {
    const MIN: f32 = 0.1;
    for i in 1..cmds.len() {
        let ends = matches!(cmds.get(i + 1), None | Some(Command::MoveTo(_)));
        if let (Command::MoveTo(a), Command::LineTo(b)) = (cmds[i - 1], cmds[i])
            && ends
            && (b - a).length() < MIN
        {
            let mid = (a.x + b.x) / 2.0;
            cmds[i - 1] = Command::MoveTo(Vector::new(mid - MIN / 2.0, a.y));
            cmds[i] = Command::LineTo(Vector::new(mid + MIN / 2.0, a.y));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Command::*;

    fn v(x: f32, y: f32) -> Vector {
        Vector::new(x, y)
    }

    #[test]
    fn compact_syntax() {
        assert_eq!(parse("m1 2 3-4.5.5"), [MoveTo(v(1.0, 2.0)), LineTo(v(4.0, -2.5))]);
        assert_eq!(parse("M0 0H1e1v-.5z"), [MoveTo(v(0.0, 0.0)), LineTo(v(10.0, 0.0)), LineTo(v(10.0, -0.5)), Close]);
        // After closing, drawing goes on from the start of the shape.
        assert_eq!(parse("M1 1h2zl1 1")[3..], [MoveTo(v(1.0, 1.0)), LineTo(v(2.0, 2.0))]);
        // Flags without separators.
        assert!(parse("M0 0a1 1 0 012 0").len() > 1);
    }

    #[test]
    fn smooth_curves_only_continue_curves_of_their_kind() {
        let c = |d: &str| match parse(d).last() {
            Some(CurveTo(c1, ..)) => *c1,
            o => panic!("{o:?}"),
        };
        assert_eq!(c("M0 0h3s1 1 2 2"), v(3.0, 0.0));
        assert_eq!(c("M0 0c1 1 2 2 3 1s1 1 2 2"), v(4.0, 0.0));
        assert_eq!(c("M0 0q1 1 2 2s1 1 2 2"), v(2.0, 2.0));
    }

    #[test]
    fn mistakes_end_the_path() {
        for d in ["", "x", "10 10", "M", "M1", "Mé", "M0 0L", "M0 0a1 1 0 2 0 1 1", "M0 0z5 5", "M1e999 0", "M0 0H1e30"]
        {
            assert!(parse(d).len() <= 2, "{d}");
        }
        assert_eq!(parse("M0 0L1 1L2").len(), 2);
    }
}
