"""Tab switch: two tabs (the test page, then the second page, which is active). The document
on the bus must be the active tab's; clicking the other tab (an AT-SPI action on the tab
bar's tab) must swap it."""
import sys
import time

import gi
gi.require_version('Atspi', '2.0')
from gi.repository import Atspi


def walk(node, out):
    try:
        count = node.get_child_count()
        out.append(node)
    except Exception:
        return out
    for i in range(count):
        try:
            walk(node.get_child_at_index(i), out)
        except Exception:
            pass
    return out


def app():
    desktop = Atspi.get_desktop(0)
    for i in range(desktop.get_child_count()):
        a = desktop.get_child_at_index(i)
        if a is not None and (a.get_name() or '').lower() == 'axion':
            return a
    return None


def docs():
    a = app()
    if a is None:
        return []
    out = []
    for n in walk(a, []):
        try:
            if n.get_role() == Atspi.Role.DOCUMENT_WEB:
                out.append(n.get_name())
        except Exception:
            pass
    return out


def wait(pred, timeout):
    deadline = time.time() + timeout
    while time.time() < deadline:
        v = pred()
        if v:
            return v
        time.sleep(0.5)
    return pred()


first = wait(lambda: docs() == ['A11y Test Page', 'Frame'] and docs(), 40)
print('PASS' if first == ['A11y Test Page', 'Frame'] else 'FAIL', 'only the active tab is read:', docs())
tab = None
for n in walk(app(), []):
    try:
        if n.get_role_name() == 'page tab' and n.get_name() == 'Second Page':
            tab = n
            break
    except Exception:
        pass
print('tab found:', tab is not None)
if tab is not None:
    tab.get_action_iface().do_action(0)
second = wait(lambda: docs() == ['Second Page'] and docs(), 15)
print('PASS' if second == ['Second Page'] else 'FAIL', 'after the tab switch:', docs())
print('RESULT', 'ok' if first == ['A11y Test Page', 'Frame'] and second == ['Second Page'] else 'failed')
