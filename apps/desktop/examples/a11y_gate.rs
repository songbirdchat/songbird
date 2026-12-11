//! The M0 accessibility gate (PHX-plan.md, "Gates inside the plan"): the chat list and a
//! conversation with a fixed set of chats, for VoiceOver, NVDA and Orca to read and drive.
//! The data is the gate's test fixture, not app content: the app's own entry point comes with
//! the core (M1) and the desktop milestone (M5).
//!
//!   cargo run --example a11y_gate
//!
//! On macOS, `SONGBIRD_AX_CHECK=1` makes the gate check itself: it walks the NSAccessibility
//! tree that VoiceOver reads (the objects AccessKit hands to AppKit), prints it, presses a
//! chat through accessibility, prints the tree again, and exits non-zero if anything the gate
//! needs is missing.

use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::{
    AppContext as _, Bounds, SharedString, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use songbird_desktop::gate::{ChatRow, ChatsView, Message, bind_keys};

fn row(id: u64, title: &str, preview: &str, unread: u32, time: &str) -> ChatRow {
    ChatRow {
        id,
        title: title.to_owned().into(),
        preview: preview.to_owned().into(),
        unread,
        time: time.to_owned().into(),
    }
}

fn msg(mine: bool, author: &str, text: &str, time: &str) -> Message {
    Message {
        mine,
        author: author.to_owned().into(),
        text: text.to_owned().into(),
        time: time.to_owned().into(),
    }
}

/// The time in UTC as HH:MM, for messages sent from the composer.
fn now() -> SharedString {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{:02}:{:02}", (secs / 3600) % 24, (secs / 60) % 60).into()
}

fn main() {
    let chats = vec![
        row(1, "Ana Popescu", "See you at six", 2, "18:02"),
        row(
            2,
            "Climbing group",
            "Mihai: the wall opens at 10",
            0,
            "17:40",
        ),
        row(3, "Elena", "Thanks for the photos!", 0, "Yesterday"),
    ];
    let conversations = vec![
        vec![
            msg(
                false,
                "Ana Popescu",
                "Are we still on for tonight?",
                "17:58",
            ),
            msg(true, "You", "Yes, I'll bring the cake", "18:00"),
            msg(false, "Ana Popescu", "See you at six", "18:02"),
        ],
        vec![
            msg(false, "Mihai", "Saturday morning?", "17:35"),
            msg(false, "Mihai", "the wall opens at 10", "17:40"),
        ],
        vec![msg(false, "Elena", "Thanks for the photos!", "Yesterday")],
    ];
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(900.), px(600.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Songbird accessibility gate".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| ChatsView::new(chats, conversations, now, window, cx))
        });
        if let Err(e) = opened {
            eprintln!("the window: {e}");
            cx.quit();
            return;
        }
        cx.activate(true);
        #[cfg(target_os = "macos")]
        if std::env::var_os("SONGBIRD_AX_CHECK").is_some() {
            cx.spawn(async move |cx| ax::check(cx).await).detach();
        }
    });
}

/// The gate's self-check: what VoiceOver gets, read the way VoiceOver reads it.
#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "AppKit's accessibility getters are Objective-C messages; objc2 marks every send unsafe"
)]
mod ax {
    use std::time::Duration;

    use gpui_kit::AsyncApp;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, msg_send};
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{NSArray, NSString};

    /// One element of the platform tree.
    struct Node {
        depth: usize,
        role: String,
        role_description: String,
        label: String,
        title: String,
        value: String,
        selected: bool,
        actions: Vec<String>,
        object: Retained<AnyObject>,
    }

    impl Node {
        fn line(&self) -> String {
            let mut line = format!("{}{}", "  ".repeat(self.depth), self.role);
            for (key, value) in [
                ("roleDescription", &self.role_description),
                ("label", &self.label),
                ("title", &self.title),
                ("value", &self.value),
            ] {
                if !value.is_empty() {
                    line.push_str(&format!(" {key}={value:?}"));
                }
            }
            if self.selected {
                line.push_str(" selected");
            }
            if !self.actions.is_empty() {
                line.push_str(&format!(" actions={}", self.actions.join(",")));
            }
            line
        }
    }

    fn text(s: Option<Retained<NSString>>) -> String {
        s.map(|s| s.to_string()).unwrap_or_default()
    }

    fn walk(object: Retained<AnyObject>, depth: usize, out: &mut Vec<Node>) {
        let o: &AnyObject = &object;
        // SAFETY: every receiver is an NSView or an NSAccessibilityElement, which answer
        // these NSAccessibility getters (nil or NO where an element has none).
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let (role, role_description, label, title, value, selected, actions, children) = unsafe {
            let value: Option<Retained<AnyObject>> = msg_send![o, accessibilityValue];
            let value = value.map(|v| {
                let d: Retained<NSString> = msg_send![&*v, description];
                d.to_string()
            });
            let allowed =
                |selector| -> bool { msg_send![o, isAccessibilitySelectorAllowed: selector] };
            let actions: Vec<String> = [
                (objc2::sel!(accessibilityPerformPress), "press"),
                (objc2::sel!(setAccessibilityFocused:), "focus"),
                (objc2::sel!(setAccessibilitySelected:), "select"),
            ]
            .into_iter()
            .filter(|(selector, _)| allowed(*selector))
            .map(|(_, name)| name.to_owned())
            .collect();
            let children: Option<Retained<NSArray<AnyObject>>> =
                msg_send![o, accessibilityChildren];
            (
                text(msg_send![o, accessibilityRole]),
                text(msg_send![o, accessibilityRoleDescription]),
                text(msg_send![o, accessibilityLabel]),
                text(msg_send![o, accessibilityTitle]),
                value.unwrap_or_default(),
                msg_send![o, isAccessibilitySelected],
                actions,
                children,
            )
        };
        out.push(Node {
            depth,
            role,
            role_description,
            label,
            title,
            value,
            selected,
            actions,
            object,
        });
        if let Some(children) = children {
            for child in children.iter() {
                walk(child, depth + 1, out);
            }
        }
    }

    /// The tree under the gate's window content view.
    fn tree() -> Vec<Node> {
        let mut out = Vec::new();
        let Some(mtm) = MainThreadMarker::new() else {
            return out;
        };
        let app = NSApplication::sharedApplication(mtm);
        for window in app.windows().iter() {
            if let Some(view) = window.contentView() {
                walk(
                    Retained::into_super(Retained::into_super(view)).into(),
                    0,
                    &mut out,
                );
            }
        }
        out
    }

    fn print(heading: &str, nodes: &[Node]) {
        println!("== {heading} ({} elements)", nodes.len());
        for node in nodes {
            println!("{}", node.line());
        }
    }

    impl Node {
        /// What VoiceOver speaks as the name: AccessKit puts it in the title, the label, or,
        /// for a list box option, the value.
        fn name(&self) -> &str {
            [&self.title, &self.label, &self.value]
                .into_iter()
                .find(|s| !s.is_empty())
                .map_or("", String::as_str)
        }
    }

    fn find<'a>(nodes: &'a [Node], role: &str, name_starts: &str) -> Option<&'a Node> {
        nodes
            .iter()
            .find(|n| n.role == role && n.name().starts_with(name_starts))
    }

    pub async fn check(cx: &mut AsyncApp) {
        let wait = |ms| cx.background_executor().timer(Duration::from_millis(ms));
        wait(1500).await;
        // The first read activates AccessKit; GPUI then builds the tree on its next frame.
        cx.update(|_| print("first read (activates the adapter)", &tree()));
        wait(1500).await;
        let mut failures = Vec::new();
        cx.update(|_| {
            let nodes = tree();
            print("tree", &nodes);
            if find(&nodes, "AXList", "Chats").is_none() {
                failures.push("no list named \"Chats\"".to_owned());
            }
            match nodes
                .iter()
                .find(|n| n.name().starts_with("Climbing group"))
            {
                Some(row) => {
                    // SAFETY: an AccessKit element; AXPress maps to GPUI's Click action.
                    let pressed: bool =
                        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                        unsafe { msg_send![&*row.object, accessibilityPerformPress] };
                    println!(
                        "== pressed {:?} through accessibility: {pressed}",
                        row.name()
                    );
                }
                None => failures.push("no chat row named \"Climbing group…\"".to_owned()),
            }
        });
        wait(1000).await;
        cx.update(|cx| {
            let nodes = tree();
            print("after the press", &nodes);
            if !nodes
                .iter()
                .any(|n| n.name().starts_with("Climbing group") && n.selected)
            {
                failures.push("the pressed chat is not selected".to_owned());
            }
            if !nodes
                .iter()
                .any(|n| n.role == "AXHeading" && n.name() == "Climbing group")
            {
                failures.push("no heading for the opened chat".to_owned());
            }
            for (role, name) in [
                ("AXList", "Messages"),
                ("AXGroup", "Mihai, 17:40: the wall opens at 10"),
                ("AXTextField", "Message"),
                ("AXButton", "Send"),
            ] {
                if find(&nodes, role, name).is_none() {
                    failures.push(format!("no {role} named {name:?}"));
                }
            }
            for f in &failures {
                println!("== AX CHECK FAILED: {f}");
            }
            if failures.is_empty() {
                println!("== AX CHECK PASSED");
                cx.quit();
            } else {
                std::process::exit(1);
            }
        });
    }
}
