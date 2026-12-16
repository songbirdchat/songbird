//! The accessibility gate on Windows: what NVDA and Narrator get, read the way they read it
//! (UI Automation, from another process). Start `cargo run --example a11y_gate`, then:
//!
//!   cargo run --example uia_check
//!
//! It prints the gate window's UIA tree, opens the "Climbing group" chat as a screen reader
//! does, prints the tree again and exits non-zero if anything the gate needs is missing,
//! headings' levels included. A selectable list item offers UIA's SelectionItem pattern, not
//! Invoke (AccessKit follows the UIA mapping of `aria-selected`), so the row is opened with
//! `Select`, which AccessKit turns into the row's click. The macOS counterpart is `SONGBIRD_AX_CHECK=1` on the
//! gate itself; the Linux one is `tools/atspi_check.py`.

#[cfg(not(windows))]
fn main() {
    eprintln!("uia_check reads UI Automation, which only Windows has");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    std::process::exit(uia::run());
}

#[cfg(windows)]
mod uia {
    use std::time::{Duration, Instant};

    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
        IUIAutomationSelectionItemPattern, IUIAutomationTreeWalker, TreeScope_Children,
        UIA_HeadingLevelPropertyId, UIA_InvokePatternId, UIA_IsInvokePatternAvailablePropertyId,
        UIA_NamePropertyId, UIA_SelectionItemIsSelectedPropertyId, UIA_SelectionItemPatternId,
    };

    const WINDOW: &str = "Songbird accessibility gate";
    /// UIA's `HeadingLevel_None`; `HeadingLevel1` is one more.
    const HEADING_LEVEL_NONE: i32 = 80050;

    struct Node {
        depth: usize,
        kind: String,
        name: String,
        heading: Option<i32>,
        selected: bool,
        focusable: bool,
        invoke: bool,
        element: IUIAutomationElement,
    }

    impl Node {
        fn line(&self) -> String {
            let mut line = format!("{}{}", "  ".repeat(self.depth), self.kind);
            if !self.name.is_empty() {
                line.push_str(&format!(" name={:?}", self.name));
            }
            if let Some(level) = self.heading {
                line.push_str(&format!(" headingLevel={level}"));
            }
            if self.selected {
                line.push_str(" selected");
            }
            if self.focusable {
                line.push_str(" focusable");
            }
            if self.invoke {
                line.push_str(" invoke");
            }
            line
        }
    }

    fn walk(
        walker: &IUIAutomationTreeWalker,
        element: IUIAutomationElement,
        depth: usize,
        out: &mut Vec<Node>,
    ) {
        // SAFETY: COM calls on live UIA interfaces from this thread's multithreaded apartment.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let int =
                |v: windows::core::Result<VARIANT>| v.ok().and_then(|v| i32::try_from(&v).ok());
            let flag = |v: windows::core::Result<VARIANT>| {
                v.ok()
                    .and_then(|v| bool::try_from(&v).ok())
                    .unwrap_or(false)
            };
            let heading = int(element.GetCurrentPropertyValue(UIA_HeadingLevelPropertyId))
                .filter(|l| *l > HEADING_LEVEL_NONE)
                .map(|l| l - HEADING_LEVEL_NONE);
            out.push(Node {
                depth,
                kind: element
                    .CurrentLocalizedControlType()
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
                name: element
                    .CurrentName()
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
                heading,
                selected: flag(
                    element.GetCurrentPropertyValue(UIA_SelectionItemIsSelectedPropertyId),
                ),
                focusable: element
                    .CurrentIsKeyboardFocusable()
                    .map(|b| b.as_bool())
                    .unwrap_or(false),
                invoke: flag(
                    element.GetCurrentPropertyValue(UIA_IsInvokePatternAvailablePropertyId),
                ),
                element: element.clone(),
            });
            let mut child = walker.GetFirstChildElement(&element).ok();
            while let Some(c) = child {
                child = walker.GetNextSiblingElement(&c).ok();
                walk(walker, c, depth + 1, out);
            }
        }
    }

    fn show(heading: &str, nodes: &[Node]) {
        println!("== {heading} ({} elements)", nodes.len());
        for node in nodes {
            println!("{}", node.line());
        }
    }

    fn find<'a>(nodes: &'a [Node], kind: &str, name_starts: &str) -> Option<&'a Node> {
        nodes
            .iter()
            .find(|n| n.kind == kind && n.name.starts_with(name_starts))
    }

    pub fn run() -> i32 {
        // SAFETY: COM set up once on this thread, then UIA calls through its interfaces.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                println!("== UIA CHECK FAILED: COM");
                return 1;
            }
            let Ok(uia) =
                CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            else {
                println!("== UIA CHECK FAILED: no UI Automation");
                return 1;
            };
            let (Ok(root), Ok(walker)) = (uia.GetRootElement(), uia.RawViewWalker()) else {
                println!("== UIA CHECK FAILED: no desktop element");
                return 1;
            };
            let Ok(by_name) =
                uia.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(WINDOW))
            else {
                println!("== UIA CHECK FAILED: condition");
                return 1;
            };
            let deadline = Instant::now() + Duration::from_secs(20);
            let window = loop {
                if let Ok(window) = root.FindFirst(TreeScope_Children, &by_name) {
                    break window;
                }
                if Instant::now() > deadline {
                    println!("== UIA CHECK FAILED: no window named {WINDOW:?}");
                    return 1;
                }
                std::thread::sleep(Duration::from_millis(500));
            };
            let tree = |out: &mut Vec<Node>| walk(&walker, window.clone(), 0, out);
            // The first read activates AccessKit; GPUI builds the tree on its next frame.
            tree(&mut Vec::new());
            std::thread::sleep(Duration::from_millis(1500));
            let mut nodes = Vec::new();
            tree(&mut nodes);
            show("tree", &nodes);
            let mut failures = Vec::new();
            if find(&nodes, "list", "Chats").is_none() {
                failures.push("no list named \"Chats\"".to_owned());
            }
            match find(&nodes, "list item", "Climbing group") {
                Some(row) => {
                    let (how, pressed) = if row.invoke {
                        let done = row
                            .element
                            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                            .and_then(|p| p.Invoke());
                        ("Invoke", done)
                    } else {
                        let done = row
                            .element
                            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                                UIA_SelectionItemPatternId,
                            )
                            .and_then(|p| p.Select());
                        ("SelectionItem.Select", done)
                    };
                    println!(
                        "== opened {:?} through UIA {how}: {}",
                        row.name,
                        pressed.is_ok()
                    );
                    if pressed.is_err() {
                        failures.push(format!("{how} on the chat row failed: {pressed:?}"));
                    }
                }
                None => failures.push("no list item named \"Climbing group…\"".to_owned()),
            }
            std::thread::sleep(Duration::from_millis(1500));
            let mut nodes = Vec::new();
            tree(&mut nodes);
            show("after opening the chat", &nodes);
            if !nodes
                .iter()
                .any(|n| n.name.starts_with("Climbing group") && n.selected)
            {
                failures.push("the opened chat is not selected".to_owned());
            }
            if !nodes
                .iter()
                .any(|n| n.name == "Climbing group" && n.heading == Some(1))
            {
                failures.push("no level-1 heading for the opened chat".to_owned());
            }
            for (kind, name) in [
                ("list", "Messages"),
                ("list item", "Mihai, 17:40: the wall opens at 10"),
                ("edit", "Message"),
                ("button", "Send"),
            ] {
                if find(&nodes, kind, name).is_none() {
                    failures.push(format!("no {kind} named {name:?}"));
                }
            }
            for f in &failures {
                println!("== UIA CHECK FAILED: {f}");
            }
            if failures.is_empty() {
                println!("== UIA CHECK PASSED");
                0
            } else {
                1
            }
        }
    }
}
