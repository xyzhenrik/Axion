"""Scroll check: the scroll.html page scrolls itself to y=600 after 3 s; the extents of its
"Middle heading" must follow (page y 1099.8 - 600). Then scroll_to on "Top heading" brings
the top back (its extents return near the page top)."""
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


def find(name, timeout=40):
    deadline = time.time() + timeout
    while time.time() < deadline:
        desktop = Atspi.get_desktop(0)
        for i in range(desktop.get_child_count()):
            app = desktop.get_child_at_index(i)
            if app is None or (app.get_name() or '').lower() != 'axion':
                continue
            for n in walk(app, []):
                try:
                    if n.get_role_name() == 'heading' and n.get_name() == name:
                        return n
                except Exception:
                    pass
        time.sleep(0.5)
    return None


def y_of(node):
    e = node.get_component_iface().get_extents(Atspi.CoordType.WINDOW)
    return e.y


mid = find('Middle heading')
if mid is None:
    print('FAIL no heading')
    sys.exit(2)
print('before scroll: middle heading y =', y_of(mid))
time.sleep(5)
after = y_of(find('Middle heading'))
print('after the page scrolled: middle heading y =', after)
ok1 = abs(after - (60 + 1099.8 - 600)) < 4
print('PASS' if ok1 else 'FAIL', 'extents follow the page scroll')
top = find('Top heading')
print('scroll_to:', top.get_component_iface().scroll_to(Atspi.ScrollType.TOP_EDGE))
time.sleep(2)
y_top = y_of(find('Top heading'))
print('top heading y after scroll_to =', y_top)
ok2 = y_top < 200
print('PASS' if ok2 else 'FAIL', 'scroll_to brought the heading into view')
print('RESULT', 'ok' if ok1 and ok2 else 'failed')
