use liquid_rust::*;

/// Every icon must draw something, and stay inside its box.
#[test]
fn icons_stay_in_their_box() {
    const COLS: usize = 48;
    let cell = 24.0;
    let rows = icons::ALL.len().div_ceil(COLS);
    let mut h = Harness::with_size((), COLS as f32 * cell, rows as f32 * cell, |_, _| Sheet.el());
    let img = h.screenshot("icons");
    let bg = img.get(0, 0);
    let mut bad = Vec::new();
    for (i, icon) in icons::ALL.iter().enumerate() {
        let (x0, y0) = ((i % COLS) as u32 * 24, (i / COLS) as u32 * 24);
        let ink = |x: u32, y: u32| img.get(x0 + x, y0 + y) != bg;
        let drawn = (0..24).any(|y| (0..24).any(|x| ink(x, y)));
        let edge = (0..24).any(|k| ink(k, 0) || ink(k, 23) || ink(0, k) || ink(23, k));
        if !drawn || edge {
            bad.push(icon.name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

struct Sheet;
impl_view!(Sheet);
impl<S: 'static> Widget<S> for Sheet {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        for (i, icon) in icons::ALL.iter().enumerate() {
            let r = rect((i % 48) as f32 * 24.0 + 3.0, (i / 48) as f32 * 24.0 + 3.0, 18.0, 18.0);
            cx.scene.icon(*icon, r, 2.0, Color::BLACK);
        }
    }
}
