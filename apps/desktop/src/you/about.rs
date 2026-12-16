//! About (PL-12): the version, the service's status page, the welcome again, and the
//! open-source licences of everything the app links (D-0234), each with its full text.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FontWeight, ListAlignment, ListState, Role,
    SharedString, Subscription, UniformListScrollHandle, Window, div, list, prelude::*, px,
    uniform_list,
};
use songbird_design_tokens as dt;

use crate::design::overlay;
use crate::design::parts::Spoken as _;
use crate::design::{
    CONTENT_MAX_W, INSET_TILE, Icon, Look, body, c, empty_state, footnote, group, hero_icon, icon,
    icon_tile, look, muted, row, search_field, text, title, wash,
};
use crate::shell::nav;
use crate::shell::page::{header, page};

/// Where the service says how it is doing.
const STATUS_PAGE: &str = "https://status.songbird.chat";

/// The licences, as `scripts/gen-licences.py` writes them.
const LICENCES: &str = include_str!("licences.txt");

/// Something the app links.
struct Component {
    name: &'static str,
    version: &'static str,
    licence: &'static str,
    /// Its licence texts, in full.
    texts: Vec<&'static str>,
}

/// Every component, by name.
fn components() -> &'static [Component] {
    static PARSED: OnceLock<Vec<Component>> = OnceLock::new();
    PARSED.get_or_init(|| {
        let (head, tail) = LICENCES.split_once("\n\u{1e}\n").unwrap_or((LICENCES, ""));
        let texts: HashMap<&str, &str> = tail
            .split('\u{1d}')
            .filter_map(|part| part.split_once('\n'))
            .map(|(key, text)| (key, text.trim_end()))
            .collect();
        head.lines()
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let (name, version, licence, keys) = (
                    fields.next()?,
                    fields.next()?,
                    fields.next()?,
                    fields.next()?,
                );
                Some(Component {
                    name,
                    version,
                    licence,
                    texts: keys
                        .split(',')
                        .filter_map(|key| texts.get(key).copied())
                        .collect(),
                })
            })
            .collect()
    })
}

/// The About page.
struct About;

/// The About page, new.
pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| About).into()
}

impl Render for About {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let version = env!("CARGO_PKG_VERSION");
        let intro = div()
            .pt_6()
            .px_6()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(hero_icon(Icon::Feather, l))
            .child(title("Songbird", l).mt_1())
            .child(muted(format!("Version {version}"), l));
        let rows = group(
            [
                row("about-status", "Service status")
                    .tile(Icon::Globe)
                    .subtitle("status.songbird.chat, in your browser")
                    .chevron()
                    .on_click(|_, _, cx| cx.open_url(STATUS_PAGE))
                    .into_any_element(),
                row("about-welcome", "Replay welcome")
                    .tile(Icon::Sparkles)
                    .subtitle("See the first-run tour again. Your chats stay as they are.")
                    .on_click(|_, window, cx| welcome(window, cx))
                    .into_any_element(),
                row("about-licences", "Open-source licences")
                    .tile(Icon::File)
                    .value(components().len().to_string())
                    .on_click(|_, window, cx| licences(window, cx))
                    .into_any_element(),
            ],
            INSET_TILE,
            l,
        );
        let page_body = div()
            .flex()
            .flex_col()
            .child(intro)
            .child(div().h_6())
            .child(rows)
            .child(footnote(format!("Songbird {version} · Made in the EU"), l).text_center());
        page("About", "About", Vec::new(), page_body, window, cx)
    }
}

// --- The welcome again ---

/// The first run's promises (the words of the welcome in `onboarding/flow.rs`).
const PROMISES: [(Icon, &str, &str); 3] = [
    (
        Icon::Chats,
        "Talk freely.",
        "Messages, voice and video calls with the people who matter to you.",
    ),
    (
        Icon::Lock,
        "Only you and the people you talk to can read your messages.",
        "Not Songbird, not anyone else.",
    ),
    (
        Icon::Heart,
        "Free. No ads. No tracking.",
        "Made in Europe, and paid for by people who choose Plus, never by your data.",
    ),
];

struct Welcome;

impl Render for Welcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_5()
            .children(PROMISES.iter().map(|(glyph, heading, sentence)| {
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(icon_tile(*glyph, l))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(body(*heading, l).font_weight(FontWeight::SEMIBOLD))
                            .child(muted(*sentence, l)),
                    )
            }))
    }
}

fn welcome(window: &mut Window, cx: &mut App) {
    let view = cx.new(|_| Welcome);
    overlay::sheet("Welcome to Songbird", view.into(), window, cx);
}

// --- The licences ---

/// How high a component's row is.
const ROW_H: f32 = 52.;

/// The list of everything the app links.
struct Licences {
    search: Entity<InputState>,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

fn licences(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search licences"));
        let subscriptions =
            vec![
                cx.subscribe(&search, |_: &mut Licences, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                }),
            ];
        Licences {
            search,
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    });
    nav::push("Open-source licences", view, cx);
}

/// The components `query` finds, by name or licence.
fn matching(query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    components()
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            query.is_empty()
                || c.name.to_lowercase().contains(&query)
                || c.licence.to_lowercase().contains(&query)
        })
        .map(|(i, _)| i)
        .collect()
}

/// One component's row: its name and version over its licence.
fn component_row(index: usize, place: usize, count: usize, l: Look) -> AnyElement {
    let component = &components()[index];
    let name = if component.version.is_empty() {
        component.name.to_owned()
    } else {
        format!("{} {}", component.name, component.version)
    };
    let line = div()
        .id(("licence", index))
        .role(Role::Button)
        .aria_label(SharedString::from(format!("{name}, {}", component.licence)))
        .aria_position_in_set(place + 1)
        .aria_size_of_set(count)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .h(px(ROW_H))
        .w_full()
        .px_3()
        .flex()
        .items_center()
        .gap_3()
        .rounded(px(l.r.control))
        .hover(move |s| s.bg(wash(l.p.foreground, 0.05)))
        .focus_visible(move |s| s.bg(c(l.p.accent)))
        .on_click(move |_, _, cx| licence_text(index, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(text(name, dt::font::BODY_DESKTOP, 20., l.p.foreground).truncate())
                .child(
                    text(
                        component.licence,
                        dt::font::SMALL,
                        18.,
                        l.p.muted_foreground,
                    )
                    .truncate(),
                ),
        )
        .child(icon(Icon::ChevronRight, 16., l.p.muted_foreground));
    div().w_full().px_4().child(line).into_any_element()
}

/// A licence text as a person reads it: the Markdown fences and heading marks some notices
/// carry (libwebrtc's) and their HTML escapes taken out.
fn readable(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with("```"))
        .map(|line| line.strip_prefix("# ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

impl Render for Licences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let found = matching(self.search.read(cx).value().as_ref());
        let count = found.len();
        let rows: AnyElement = if found.is_empty() {
            empty_state(
                Icon::Search,
                "Nothing by that name",
                "Try a shorter word.",
                None,
                l,
            )
            .into_any_element()
        } else {
            div()
                .id("licences")
                .role(Role::List)
                .aria_label("Open-source licences")
                .size_full()
                .child(
                    uniform_list("licence-rows", count, move |range: Range<usize>, _, _| {
                        range
                            .map(|place| component_row(found[place], place, count, l))
                            .collect::<Vec<_>>()
                    })
                    .track_scroll(&self.scroll)
                    .size_full(),
                )
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(c(l.p.pane))
            .child(header("Open-source licences", "Open-source licences", Vec::new(), window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .max_w(px(CONTENT_MAX_W))
                    .mx_auto()
                    .flex()
                    .flex_col()
                    .child(
                        div().px_4().pb_1().child(muted(
                            format!(
                                "Songbird is built on {} open-source components. Thank you to everyone who made them.",
                                components().len()
                            ),
                            l,
                        )),
                    )
                    .child(div().px_4().py_2().flex().child(search_field(&self.search, "Search licences", l)))
                    .child(div().flex_1().min_h_0().child(rows)),
            )
    }
}

/// One component's licence, in full.
struct LicenceText {
    name: SharedString,
    licence: &'static str,
    paragraphs: Vec<SharedString>,
    state: ListState,
}

fn licence_text(index: usize, cx: &mut App) {
    let component = &components()[index];
    let name: SharedString = if component.version.is_empty() {
        component.name.into()
    } else {
        format!("{} {}", component.name, component.version).into()
    };
    // Paragraph by paragraph, so a long notice (libwebrtc's) is laid out only where it shows.
    let paragraphs: Vec<SharedString> = component
        .texts
        .iter()
        .map(|text| readable(text))
        .flat_map(|text| {
            text.split("\n\n")
                .map(|paragraph| paragraph.trim_end().to_owned())
                .chain(["· · ·".to_owned()])
                .collect::<Vec<_>>()
        })
        .filter(|paragraph| !paragraph.trim().is_empty())
        .map(SharedString::from)
        .collect();
    let state = ListState::new(paragraphs.len(), ListAlignment::Top, px(600.));
    let key = SharedString::from(format!("licence:{name}"));
    let view = cx.new(|_| LicenceText {
        name,
        licence: component.licence,
        paragraphs,
        state,
    });
    nav::push(key, view, cx);
}

impl Render for LicenceText {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let paragraphs = self.paragraphs.clone();
        let key = SharedString::from(format!("licence:{}", self.name));
        let text = list(self.state.clone(), move |index, _, _| {
            let paragraph = paragraphs.get(index).cloned().unwrap_or_default();
            div()
                .id(("licence-paragraph", index))
                .spoken(paragraph.clone())
                .px_4()
                .pb_3()
                .text_size(px(dt::font::SMALL))
                .line_height(px(18.))
                .text_color(c(l.p.foreground))
                .child(paragraph)
                .into_any_element()
        })
        .size_full();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(c(l.p.pane))
            .child(header(key, self.name.clone(), Vec::new(), window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .max_w(px(CONTENT_MAX_W))
                    .mx_auto()
                    .flex()
                    .flex_col()
                    .child(div().px_4().pb_3().child(muted(self.licence, l)))
                    .child(div().flex_1().min_h_0().child(text)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_component_has_a_licence_and_its_text() {
        let all = components();
        assert!(all.len() > 300, "{}", all.len());
        for component in all {
            assert!(!component.name.is_empty());
            assert!(!component.licence.is_empty(), "{}", component.name);
            assert!(!component.texts.is_empty(), "{}", component.name);
            assert!(
                component.texts.iter().all(|t| t.len() > 100),
                "{}",
                component.name
            );
        }
        assert!(all.iter().any(|c| c.name == "WebRTC"));
        assert!(all.iter().any(|c| c.name == "Lucide icons"));
    }

    #[test]
    fn the_search_finds_by_name_and_by_licence() {
        assert!(
            matching("webrtc")
                .iter()
                .any(|i| components()[*i].name == "WebRTC")
        );
        assert!(
            matching("ISC")
                .iter()
                .any(|i| components()[*i].name == "Lucide icons")
        );
        assert!(matching("no such crate at all").is_empty());
    }
}
