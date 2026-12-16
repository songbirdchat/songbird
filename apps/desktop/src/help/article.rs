//! One help article (PL-9): its summary and paragraphs, from the core, then "Was this
//! helpful?", with No offering Contact us. Articles ship in the app, so reading one asks no
//! server, and the answer stays on this computer.

use gpui_kit::{App, Context, FontWeight, Window, div, prelude::*};
use songbird_design_tokens as dt;
use songbird_session::{Article, help_article};

use crate::design::{Icon, body, button, empty_state, hairline, look, muted, said, small};
use crate::shell::nav;
use crate::shell::page::page;

struct ArticlePage {
    id: &'static str,
    article: Option<&'static Article>,
    helpful: Option<bool>,
}

/// Opens the article `id`. One the app doesn't ship says so.
pub fn open(id: &str, _window: &mut Window, cx: &mut App) {
    let article = help_article(id);
    let key = format!("help-article-{id}");
    let view = cx.new(|_| ArticlePage {
        id: article.map_or("", |a| a.id),
        article,
        helpful: None,
    });
    nav::push(key, view, cx);
}

impl Render for ArticlePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let key = format!("help-article-{}", self.id);
        let Some(article) = self.article else {
            let missing = empty_state(
                Icon::HelpCircle,
                "Article not found",
                "This help article isn't in this version of Songbird.",
                None,
                l,
            );
            return page(key, "Help", Vec::new(), missing, window, cx);
        };
        let mut column = div()
            .px_5()
            .pt_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(muted(article.summary, l))
            .children(article.body.iter().map(|paragraph| body(*paragraph, l)))
            .child(div().py_1().child(hairline(l)))
            .child(
                said(
                    "Was this helpful?",
                    dt::font::BODY_DESKTOP,
                    20.,
                    l.p.foreground,
                )
                .font_weight(FontWeight::SEMIBOLD),
            );
        column = match self.helpful {
            None => column.child(
                div()
                    .flex()
                    .gap_2()
                    .child(button("helpful-yes", "Yes").small().on_click(cx.listener(
                        |this, _, _, cx| {
                            this.helpful = Some(true);
                            cx.notify();
                        },
                    )))
                    .child(button("helpful-no", "No").small().on_click(cx.listener(
                        |this, _, _, cx| {
                            this.helpful = Some(false);
                            cx.notify();
                        },
                    ))),
            ),
            Some(true) => column.child(small("Glad it helped.", l)),
            Some(false) => column
                .child(small("Sorry about that. A person can help.", l))
                .child(
                    div().flex().child(
                        button("helpful-contact", "Contact us…")
                            .on_click(|_, window, cx| super::contact::open(window, cx)),
                    ),
                ),
        };
        page(key, article.title, Vec::new(), column, window, cx)
    }
}
