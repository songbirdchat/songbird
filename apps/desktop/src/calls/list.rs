//! The Calls destination's list.

use gpui_kit::{AnyView, App, Context, Window, div, prelude::*};

use crate::design::look;
use crate::shell::page::list_header;

struct List;

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        div().size_full().flex().flex_col().child(list_header("Calls", Vec::new(), l))
    }
}

pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| List).into()
}
