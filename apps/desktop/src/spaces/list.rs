//! The Spaces destination's list.

use gpui_kit::{AnyView, App, Context, Window, div, prelude::*};

use crate::design::look;
use crate::shell::page::list_header;

struct List;

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        div().size_full().flex().flex_col().child(list_header("Spaces", Vec::new(), l))
    }
}

pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| List).into()
}

pub fn new_space(_window: &mut Window, _cx: &mut App) {}

pub fn open(_space: [u8; 16], _window: &mut Window, _cx: &mut App) {}

pub fn find_channels(_window: &mut Window, _cx: &mut App) {}
