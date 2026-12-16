#!/usr/bin/env python3
"""The accessibility gate on Linux: what Orca gets, read the way Orca reads it (AT-SPI).

Run the gate (`cargo run --example a11y_gate`) in a desktop session with a screen reader or
`toolkit-accessibility` on, then:

    python3 tools/atspi_check.py

It prints the gate window's AT-SPI tree, presses the "Climbing group" chat through AT-SPI's
action interface (as Orca does), prints the tree again and exits non-zero if anything the gate
needs is missing. The macOS counterpart is `SONGBIRD_AX_CHECK=1` on the example itself.
"""

import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

APP = "a11y_gate"


def find_app(timeout=20.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        desktop = Atspi.get_desktop(0)
        for i in range(desktop.get_child_count()):
            app = desktop.get_child_at_index(i)
            if app is not None and APP in (app.get_name() or ""):
                return app
        time.sleep(0.5)
    return None


def actions(node):
    try:
        action = node.get_action_iface()
    except Exception:
        return []
    if action is None:
        return []
    # get_action_name is what the recorded run used (newer AT-SPI also has get_name).
    return [action.get_action_name(i) for i in range(action.get_n_actions())]


def walk(node, depth=0, out=None):
    if out is None:
        out = []
    states = node.get_state_set()
    entry = {
        "depth": depth,
        "node": node,
        "role": node.get_role_name(),
        "name": node.get_name() or "",
        "selected": states.contains(Atspi.StateType.SELECTED),
        "focusable": states.contains(Atspi.StateType.FOCUSABLE),
        "attributes": node.get_attributes() or {},
        "actions": actions(node),
    }
    out.append(entry)
    for i in range(node.get_child_count()):
        child = node.get_child_at_index(i)
        if child is not None:
            walk(child, depth + 1, out)
    return out


def show(heading, nodes):
    print(f"== {heading} ({len(nodes)} elements)")
    for n in nodes:
        line = "  " * n["depth"] + n["role"]
        if n["name"]:
            line += f" name={n['name']!r}"
        level = n["attributes"].get("level")
        if level:
            line += f" level={level}"
        if n["selected"]:
            line += " selected"
        if n["focusable"]:
            line += " focusable"
        if n["actions"]:
            line += " actions=" + ",".join(n["actions"])
        print(line)


# AT-SPI's role names vary a little between versions and toolkits.
ROLES = {
    # The chat list is a single-choice list box (D-0192); its options are list items.
    "list": ("list", "list box"),
    "button": ("button", "push button"),
    "entry": ("entry", "text", "password text"),
}


def find(nodes, role, name_starts):
    roles = ROLES.get(role, (role,))
    return next(
        (n for n in nodes if n["role"] in roles and n["name"].startswith(name_starts)), None
    )


def main():
    app = find_app()
    if app is None:
        print(f"== AT-SPI CHECK FAILED: no application named {APP!r} on the AT-SPI bus")
        return 1
    failures = []
    time.sleep(1.5)
    nodes = walk(app)
    show("tree", nodes)
    if find(nodes, "list", "Chats") is None:
        failures.append('no list named "Chats"')
    row = find(nodes, "list item", "Climbing group")
    if row is None:
        failures.append('no list item named "Climbing group…"')
    else:
        names = row["actions"]
        index = names.index("click") if "click" in names else 0
        pressed = row["node"].get_action_iface().do_action(index)
        print(f"== pressed {row['name']!r} through AT-SPI ({names[index] if names else '?'}): {pressed}")
    time.sleep(1.5)
    nodes = walk(app)
    show("after the press", nodes)
    if not any(n["name"].startswith("Climbing group") and n["selected"] for n in nodes):
        failures.append("the pressed chat is not selected")
    heading = find(nodes, "heading", "Climbing group")
    if heading is None:
        failures.append("no heading for the opened chat")
    for role, name in [
        ("list", "Messages"),
        ("list item", "Mihai, 17:40: the wall opens at 10"),
        ("entry", "Message"),
        ("button", "Send"),
    ]:
        if find(nodes, role, name) is None:
            failures.append(f"no {role} named {name!r}")
    for f in failures:
        print(f"== AT-SPI CHECK FAILED: {f}")
    if failures:
        return 1
    print("== AT-SPI CHECK PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
