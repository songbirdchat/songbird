//! Choosing any colour, for the maker's text: a saturation × brightness square, a hue bar and
//! a hex field. Arrows move in the square and along the bar (Shift for bigger steps). The last
//! colour chosen here is kept on this computer and offered beside the swatches next time.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle, Global, Hsla,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Role, Window, canvas,
    div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};

use super::text::Rgb;
use crate::design::{Look, c, field, look, ring};

/// The square's side and the bar's height.
const SQUARE: f32 = 168.;
const BAR: f32 = 14.;
/// Arrow steps: small, and with Shift.
const STEP: f32 = 0.02;
const BIG_STEP: f32 = 0.1;
/// Where the last custom colour is kept.
const FILE: &str = "maker-colour";

/// The last colour chosen in the picker, on this computer.
#[derive(Default)]
struct Last(Option<Rgb>);

impl Global for Last {}

/// The last custom colour, if one was ever chosen.
pub fn last(cx: &mut App) -> Option<Rgb> {
    if !cx.has_global::<Last>() {
        let kept = std::fs::read_to_string(crate::core::config::data_dir().join(FILE))
            .ok()
            .and_then(|t| Rgb::parse(&t));
        cx.set_global(Last(kept));
    }
    cx.global::<Last>().0
}

/// Keeps `colour` as the last custom colour.
pub fn remember(colour: Rgb, cx: &mut App) {
    cx.set_global(Last(Some(colour)));
    // Only a colour: losing it costs nothing, so a failed write is let go.
    let _kept = std::fs::write(crate::core::config::data_dir().join(FILE), colour.hex());
}

/// A colour was chosen.
pub struct Picked(pub Rgb);

/// Which part a drag moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Square,
    Hue,
}

pub struct ColourPicker {
    hue: f32,
    sat: f32,
    val: f32,
    hex: Entity<InputState>,
    square: FocusHandle,
    bar: FocusHandle,
    square_at: Rc<Cell<Bounds<Pixels>>>,
    bar_at: Rc<Cell<Bounds<Pixels>>>,
    dragging: Option<Part>,
    /// The hex field is being written into: its words aren't replaced under the caret.
    typing: bool,
}

impl EventEmitter<Picked> for ColourPicker {}

impl ColourPicker {
    pub fn new(start: Rgb, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (hue, sat, val) = start.hsv();
        let hex = cx.new(|cx| InputState::new(window, cx).placeholder("#RRGGBB"));
        hex.update(cx, |s, cx| s.set_value(start.hex(), window, cx));
        cx.subscribe(&hex, |this: &mut Self, hex, event: &InputEvent, cx| {
            if let InputEvent::Change = event
                && let Some(rgb) = Rgb::parse(&hex.read(cx).value())
                && rgb != this.colour()
            {
                (this.hue, this.sat, this.val) = rgb.hsv();
                this.typing = true;
                cx.emit(Picked(rgb));
                cx.notify();
            }
        })
        .detach();
        Self {
            hue,
            sat,
            val,
            hex,
            square: cx.focus_handle(),
            bar: cx.focus_handle(),
            square_at: Rc::new(Cell::new(Bounds::default())),
            bar_at: Rc::new(Cell::new(Bounds::default())),
            dragging: None,
            typing: false,
        }
    }

    fn colour(&self) -> Rgb {
        Rgb::from_hsv(self.hue, self.sat, self.val)
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rgb = self.colour();
        self.typing = false;
        self.hex
            .update(cx, |s, cx| s.set_value(rgb.hex(), window, cx));
        cx.emit(Picked(rgb));
        cx.notify();
    }

    fn point_at(
        &mut self,
        part: Part,
        p: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let b = match part {
            Part::Square => self.square_at.get(),
            Part::Hue => self.bar_at.get(),
        };
        let w = f32::from(b.size.width).max(1.);
        let h = f32::from(b.size.height).max(1.);
        let x = (f32::from(p.x - b.origin.x) / w).clamp(0., 1.);
        let y = (f32::from(p.y - b.origin.y) / h).clamp(0., 1.);
        match part {
            Part::Square => {
                self.sat = x;
                self.val = 1. - y;
            }
            Part::Hue => self.hue = x * 360.,
        }
        self.changed(window, cx);
    }

    fn key(
        &mut self,
        part: Part,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step = if event.keystroke.modifiers.shift {
            BIG_STEP
        } else {
            STEP
        };
        let moved = match (part, event.keystroke.key.as_str()) {
            (Part::Square, "left") => {
                self.sat = (self.sat - step).max(0.);
                true
            }
            (Part::Square, "right") => {
                self.sat = (self.sat + step).min(1.);
                true
            }
            (Part::Square, "up") => {
                self.val = (self.val + step).min(1.);
                true
            }
            (Part::Square, "down") => {
                self.val = (self.val - step).max(0.);
                true
            }
            (Part::Hue, "left") => {
                self.hue = (self.hue - step * 360.).rem_euclid(360.);
                true
            }
            (Part::Hue, "right") => {
                self.hue = (self.hue + step * 360.).rem_euclid(360.);
                true
            }
            _ => false,
        };
        if moved {
            cx.stop_propagation();
            self.changed(window, cx);
        }
    }
}

fn hsla(rgb: Rgb) -> Hsla {
    rgb.gpui().into()
}

/// A knob: a ring of white round the colour.
fn knob(at: Point<Pixels>, colour: Rgb) -> impl IntoElement {
    div()
        .absolute()
        .left(at.x - px(8.))
        .top(at.y - px(8.))
        .size(px(16.))
        .rounded_full()
        .border_2()
        .border_color(gpui_kit::white())
        .shadow_sm()
        .bg(colour.gpui())
}

impl Render for ColourPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l: Look = look(window, cx);
        let pure = Rgb::from_hsv(self.hue, 1., 1.);
        let now = self.colour();
        let square_at = Rc::clone(&self.square_at);
        let bar_at = Rc::clone(&self.bar_at);
        let square_focused = self.square.is_focused(window);
        let bar_focused = self.bar.is_focused(window);

        let square = div()
            .id("colour-square")
            .role(Role::Slider)
            .aria_label(format!(
                "Saturation {:.0}%, brightness {:.0}%",
                self.sat * 100.,
                self.val * 100.
            ))
            .track_focus(&self.square)
            .relative()
            .size(px(SQUARE))
            .rounded(px(l.r.small))
            .cursor_crosshair()
            .bg(hsla(pure))
            .when(square_focused, |el| el.shadow(ring(l)))
            .on_key_down(cx.listener(|this, e, w, cx| this.key(Part::Square, e, w, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    window.focus(&this.square, cx);
                    this.dragging = Some(Part::Square);
                    this.point_at(Part::Square, e.position, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| {
                if this.dragging == Some(Part::Square)
                    && e.pressed_button == Some(MouseButton::Left)
                {
                    this.point_at(Part::Square, e.position, window, cx);
                }
            }))
            .child(
                canvas(move |b, _, _| square_at.set(b), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded(px(l.r.small))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(gpui_kit::white(), 0.),
                        linear_color_stop(gpui_kit::white().opacity(0.), 1.),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded(px(l.r.small))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(gpui_kit::black().opacity(0.), 0.),
                        linear_color_stop(gpui_kit::black(), 1.),
                    )),
            )
            .child(knob(
                point(px(self.sat * SQUARE), px((1. - self.val) * SQUARE)),
                now,
            ));

        let hue_now = self.hue;
        let bar = div()
            .id("colour-hue")
            .role(Role::Slider)
            .aria_label(format!("Hue {:.0} degrees", self.hue))
            .track_focus(&self.bar)
            .relative()
            .w(px(SQUARE))
            .h(px(BAR))
            .rounded_full()
            .cursor_pointer()
            .when(bar_focused, |el| el.shadow(ring(l)))
            .on_key_down(cx.listener(|this, e, w, cx| this.key(Part::Hue, e, w, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    window.focus(&this.bar, cx);
                    this.dragging = Some(Part::Hue);
                    this.point_at(Part::Hue, e.position, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| {
                if this.dragging == Some(Part::Hue) && e.pressed_button == Some(MouseButton::Left) {
                    this.point_at(Part::Hue, e.position, window, cx);
                }
            }))
            .child(
                canvas(
                    move |b, _, _| bar_at.set(b),
                    |b, (), window, _| {
                        // The hue bar: thin slices round the wheel.
                        let slices = 72_u8;
                        let w = f32::from(b.size.width) / f32::from(slices);
                        for i in 0..slices {
                            let hue = f32::from(i) / f32::from(slices) * 360.;
                            let at = Bounds::new(
                                point(b.origin.x + px(f32::from(i) * w), b.origin.y),
                                size(px(w + 0.5), b.size.height),
                            );
                            window.paint_quad(fill(at, hsla(Rgb::from_hsv(hue, 1., 1.))));
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(knob(point(px(hue_now / 360. * SQUARE), px(BAR / 2.)), pure));

        div()
            .id("colour-picker")
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = None),
            )
            .flex()
            .flex_col()
            .gap_3()
            .child(square)
            .child(bar)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .size(px(24.))
                            .flex_none()
                            .rounded_full()
                            .border_1()
                            .border_color(c(l.p.border))
                            .bg(now.gpui()),
                    )
                    .child(field(&self.hex, "#RRGGBB", l).w(px(SQUARE - 32.))),
            )
    }
}
