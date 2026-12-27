# Writing your own widget

Most interfaces only need to combine existing views in functions that return `El<S>`.
Write a widget when you need custom drawing, layout or input. The built-in components
use the API described here, and in places something that only they can reach.
`widgets/button.rs` and `widgets/scroll.rs` are good examples to read.

## The life of a widget

The view function runs again whenever the state may have changed, and creates new
widget values every time. So a widget value is a cheap *description*. Whatever must
last, such as animations, a scroll offset or a text cursor, belongs in `Widget::State`.
It stays with the element as long as an element of the same type exists at the same
place, or with the same `.key(..)`, in the tree.

```rust
use liquid_rust::*;

/// A dot that fills when clicked.
pub struct Dot<S: 'static> {
    on: Binding<S, bool>,
    label: String,
}

pub fn dot<S: 'static>(label: impl Into<String>, on: impl Into<Binding<S, bool>>) -> Dot<S> {
    Dot { on: on.into(), label: label.into() }
}
impl_view!(Dot<S>);

#[derive(Default)]
pub struct DotState {
    fill: Animated<f32>,
}

impl<S: 'static> Widget<S> for Dot<S> {
    type State = DotState;

    fn layout(&mut self, _: &mut DotState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.clamp(Size::square(cx.env().size.height()))
    }

    fn paint(&mut self, st: &mut DotState, cx: &mut PaintCx<S>) {
        let on = cx.animate(&mut st.fill, if self.on.value { 1.0 } else { 0.0 }, Spring::SNAPPY);
        let (r, tint) = (cx.bounds(), cx.env().tint);
        cx.scene.stroke(r, Corners::CAPSULE, 2.0, tint);
        cx.scene.fill(r.expand(r.w / 2.0 * (on - 1.0)), Corners::CAPSULE, tint);
        cx.focus_ring(r, r.h / 2.0);
    }

    fn event(&mut self, _: &mut DotState, cx: &mut EventCx<S>, e: &Event) {
        let toggle = match e {
            Event::PointerDown(p) => p.button == PointerButton::Primary,
            Event::KeyDown(k) => k.is_activation(),
            Event::Activate => true, // from a screen reader
            _ => false,
        };
        if toggle && !cx.is_disabled() {
            cx.stop(); // parents do not see the event
            if let Some(set) = &self.on.set {
                cx.change(set, !self.on.value);
            }
        }
    }

    fn access(&self, _: &DotState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::CheckBox, self.label.clone());
        n.set_toggled(self.on.value.into());
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool { true }
    fn focusable(&self) -> bool { true }
}
```

## The methods, in the order they run

| Method | Purpose |
|---|---|
| `env` | Change the environment for descendants: tint, font, control size, disabled, on glass. |
| `build` | After each run of the view function. Push `cx.children`, show overlays with `cx.overlay(..)`, register `cx.shortcut(..)`. |
| `layout` | Measure and place children, return your size. Always `c.clamp(..)` it. Maximums can be infinite (inside scroll views). |
| `paint` | Draw into `cx.scene`, advance animations, call `cx.paint_children()`. Runs for every frame, so keep it cheap. |
| `event` | React to input. Events go to the deepest hit element, then to its ancestors until one calls `cx.stop()`. |
| `access` | Describe the element to screen readers and to tests. Return `None` for purely visual elements. `cx.child(..)` adds parts that are drawn but are not elements, such as the bars of a chart. |

`hit_test` says whether the element receives pointer events, `focusable` whether Tab
reaches it, `focusable_alone` whether it does so if there is nothing inside to stop at,
`clips` whether children outside the bounds can be hit, `inert` whether the
pointer passes through it with everything inside, and `cursor` which cursor to show.
`adapts` says that the element is small glass, which turns light or dark with what is beneath
it: `cx.env().theme` in `paint` is then the theme for the side it is on.

## Rules that keep an interface fast and steady

- **Nothing runs while nothing changes.** `cx.animate(..)` asks for the next frame by
  itself for as long as it moves. Never call `request_frame` unconditionally in `paint`.
  What moves without end, such as a spinner, asks with `request_endless_frame`, so that
  tests do not wait for it.
- **Animate with springs**, with `Animated<T>` in the state. Interrupting one keeps its
  velocity. With *reduce motion* on, `cx.animate` jumps to the target. Use `cx.fade` for
  the opacity of something that comes or goes: it goes on fading then, but briefly.
  Things of the same kind move alike, so take one of the springs that the kit uses itself:

  | Spring | For | Overshoot |
  |---|---|---|
  | `INTERACTIVE` | What follows a finger | hardly any |
  | `QUICK` | Hover and press feedback | none |
  | `FADE` | What comes, goes or changes its colour in place | none |
  | `SNAPPY` | Parts of controls, and menus | slight |
  | `SMOOTH` | Content and selections that move or change their size | none |
  | `PAGE` | Pages, sheets, sidebars and toolbars | none |
  | `BOUNCY` | Small glass that has been let go | visible |
- **Moving something in `paint`** is much cheaper than running layout again: use
  `cx.place_child` or `cx.scene.push_transform`. If size changes over time, use
  `LayoutCx::animate`, which keeps layout running until it settles.
- **What cannot be seen is not painted** while content scrolls or something else moves: an
  element that is scrolled out of sight is left out as long as it asked for nothing the last
  time, such as another frame. It is painted again after each rebuild, layout or key press.
- **Text** comes from `cx.text(..)`, which caches. Use the same options in `layout` and
  `paint` to hit the cache.
- **Colours** come from `cx.theme().colors`, and `cx.env().label()` for the main text
  colour, so that light, dark and tinted places all work. Do not hard-code them.
  `cx.theme().text_color(..)` and `fill_color(..)` keep text in any accent colour legible.
- **Glass on glass looks muddy.** Check `cx.env().on_glass` and use a plain fill there.
- **Glass that comes or goes** belongs between `cx.scene.push_appearance(..)` and
  `pop_opacity`. Unlike `push_opacity`, it shows what is on the glass only while the glass
  hides what is beneath, so that no text ever lies on other text.
- Glass elements that can be drawn from the same captured backdrop are nearly free;
  each layer of glass *above other glass* costs another capture.
- **Only what looks different is drawn again**, so something small may move all the time.
  Glass keeps its backdrop while nothing beneath it changes. Animating a background behind
  glass is the most expensive thing to do.
- Use `Shortcut`/`KeyEvent` helpers: `cmd` means Command on macOS and Ctrl elsewhere.

## Right to left

Widgets are mirrored without doing anything. In a right-to-left interface `x` counts from
the right edge of the window to the left, in `cx.bounds()`, in `place_child`, in the
positions of events, in `cx.scene` and in the bounds of nodes for `AccessCx::child`. So a
widget that draws its icon at `r.x` and the text after it has the icon at the right.
`ArrowRight` is what the left arrow key sends, since it stands for "onwards". Three things
are worth knowing:

- **Text, images and paths** are moved but not turned round. Icons are turned round if
  `Icon::is_directional` says so. Arcs, gradients and corners are mirrored.
- **`cx.real_key(k)`** gives the key that was really pressed. Use it for shortcuts and for
  moving through text. `cx.shortcut(..)` and `.shortcut(..)` do so already.
- **What looks the same everywhere**, such as a clock or media controls, sets the direction
  for itself and everything inside:

```rust
use liquid_rust::*;

struct Clock;

impl<S: 'static> Widget<S> for Clock {
    type State = ();
    fn env(&self, env: &mut Env) {
        env.direction = LayoutDirection::LeftToRight;
    }
}
```

`cx.env().direction` tells which way it goes, for the rare case that something else depends
on it. To test a widget, give the `Harness` `Settings { direction: Some(direction), ..Default::default() }`.
`Found::rect`, clicks and screenshots are always in real window coordinates.

## Overlays

Anything that floats above the interface, such as a menu or a sheet, is an overlay owned
by a widget. It exists as long as the widget declares it in `build`, and animates in and
out by itself.

```rust
use liquid_rust::*;

/// A line of text that explains itself when clicked.
struct Explained;
impl_view!(Explained);

impl<S: 'static> Widget<S> for Explained {
    type State = bool; // whether the explanation is open

    fn build(&mut self, open: &mut bool, cx: &mut BuildCx<S>) {
        cx.children.push(text("What is this?").el());
        if *open {
            cx.overlay(
                Overlay::new(text("A widget with an overlay.").padding(12.0).glass(14.0))
                    .placement(Placement::Anchored { side: Edge::Bottom, align: AnchorAlign::Start, gap: 6.0 })
                    .menu(),
            );
        }
    }
    fn event(&mut self, open: &mut bool, cx: &mut EventCx<S>, e: &Event) {
        *open = match e {
            Event::PointerDown(_) => true,
            // Sent for a click outside, Escape or cx.dismiss_overlay() from inside.
            Event::OverlayDismissed(_) => false,
            _ => return,
        };
        cx.request_rebuild();
    }
    fn hit_test(&self) -> bool { true }
}
```

## Testing

`Harness` runs an interface without a window. Time only moves when told to, and elements
are found by what a screen reader would say, which also proves that they are accessible.

```rust,no_run
use liquid_rust::*;

let mut h = Harness::with_size(false, 200.0, 100.0, |on: &bool, _| {
    checkbox("Power", *on).on_change(|s, v, _| *s = v).el()
});
h.click_label("Power");
assert!(h.state);
h.scale(2.0).dark().screenshot("power"); // out/power.png
```
