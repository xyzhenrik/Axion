"""Walks the page content of the application `axion` on the current AT-SPI bus and checks it:
roles and names of the test page's elements, a set_text_contents on the text field, a click on
the button (the live status says "clicked"), grab_focus on the link, and a click on the link
(the page navigates). Prints PASS/FAIL lines."""
import os
import sys
import time

import gi
gi.require_version('Atspi', '2.0')
from gi.repository import Atspi

results = []


def check(name, ok, detail=''):
    results.append(ok)
    print('%s %s %s' % ('PASS' if ok else 'FAIL', name, detail), flush=True)


def find_app(timeout):
    deadline = time.time() + timeout
    while time.time() < deadline:
        desktop = Atspi.get_desktop(0)
        for i in range(desktop.get_child_count()):
            a = desktop.get_child_at_index(i)
            if a is not None and (a.get_name() or '').lower() == 'axion' and a.get_child_count() > 0:
                return a
        time.sleep(0.5)
    return None


def walk(node, depth=0, out=None, limit=40):
    if out is None:
        out = []
    if node is None or depth > limit:
        return out
    try:
        node.get_role()
        count = node.get_child_count()
    except Exception:
        # Gone while walking (the page navigated).
        return out
    out.append((depth, node))
    for i in range(count):
        try:
            child = node.get_child_at_index(i)
        except Exception:
            continue
        walk(child, depth + 1, out, limit)
    return out


def text_of(node):
    try:
        t = node.get_text_iface()
        if t is not None:
            return Atspi.Text.get_text(node, 0, -1)
    except Exception:
        pass
    return None


def describe(node):
    states = node.get_state_set()
    flags = [s for s in ('focused', 'focusable', 'checked', 'editable', 'expanded', 'collapsed')
             if states.contains(getattr(Atspi.StateType, s.upper()))]
    t = text_of(node)
    return '%s %r [%s]%s' % (node.get_role_name(), node.get_name(), ','.join(flags),
                             '' if t is None else ' text=%r' % t)


def document(app, title, timeout):
    deadline = time.time() + timeout
    while time.time() < deadline:
        for _, n in walk(app):
            try:
                if n.get_role() == Atspi.Role.DOCUMENT_WEB and (title is None or n.get_name() == title):
                    return n
            except Exception:
                pass
        time.sleep(0.5)
    return None


def by(doc, role, name):
    for _, n in walk(doc):
        try:
            if n.get_role_name() == role and n.get_name() == name:
                return n
        except Exception:
            pass
    return None


def wait_for(fn, timeout):
    deadline = time.time() + timeout
    while time.time() < deadline:
        v = fn()
        if v:
            return v
        time.sleep(0.3)
    return fn()


app = find_app(40)
if app is None:
    print('FAIL no axion application on the a11y bus')
    sys.exit(2)
doc = document(app, 'A11y Test Page', 30)
check('document web for the page', doc is not None)
if doc is None:
    for d, n in walk(app, limit=6):
        print('  ' * d + describe(n))
    sys.exit(1)
for d, n in walk(doc):
    print('  ' * d + describe(n))

expect = [
    ('heading', 'Main Heading'),
    ('heading', 'Form section'),
    ('link', 'Second page'),
    ('entry', 'Your name'),
    ('check box', 'I agree'),
    ('button', 'Press me'),
    ('image', 'A tiny picture'),
    ('list', ''),
    ('landmark', 'Main'),
    ('button', 'Frame button'),
]
roles = {(n.get_role_name(), n.get_name()) for _, n in walk(doc)}
for role, name in expect:
    ok = (role, name) in roles or any(r == role and (name == '' or nm == name) for r, nm in roles)
    check('%s %r' % (role, name), ok)
check_box = by(doc, 'check box', 'I agree')
check('check box is checked', check_box is not None and check_box.get_state_set().contains(Atspi.StateType.CHECKED))
labels = [n.get_name() for _, n in walk(doc) if n.get_role_name() == 'label']
check('paragraph text is readable', 'Some paragraph text for reading.' in labels, str(labels[:6]))

# Text field: new text through EditableText.
field = by(doc, 'entry', 'Your name')
if field is not None:
    edit = field.get_editable_text_iface()
    ok = edit is not None and Atspi.EditableText.set_text_contents(field, 'Hello AT')
    check('set_text_contents accepted', bool(ok))
    got = wait_for(lambda: text_of(by(doc, 'entry', 'Your name')) == 'Hello AT', 10)
    check('the field shows the new text', got, repr(text_of(by(doc, 'entry', 'Your name'))))

# Button: a click runs the page's handler (the live status says "clicked").
button = by(doc, 'button', 'Press me')
if button is not None:
    action = button.get_action_iface()
    check('button has an action', action is not None and action.get_n_actions() > 0)
    if action is not None:
        action.do_action(0)

    def clicked():
        return any(n.get_role_name() == 'label' and n.get_name() == 'clicked' for _, n in walk(doc))
    check('button click reached the page', wait_for(clicked, 10))

# Focus: grab_focus on the link (the dump marks the page's focus).
link = by(doc, 'link', 'Second page')
if link is not None:
    comp = link.get_component_iface()
    check('grab_focus on the link', comp is not None and comp.grab_focus())
    ext = comp.get_extents(Atspi.CoordType.WINDOW) if comp is not None else None
    if ext is not None:
        print('link extents (window):', ext.x, ext.y, ext.width, ext.height)
    time.sleep(float(os.environ.get('FOCUS_WAIT', '2')))

# Link: a click navigates.
link = by(doc, 'link', 'Second page')
if link is not None:
    link.get_action_iface().do_action(0)
    second = document(app, 'Second Page', 15)
    check('link click navigated', second is not None)
    if second is not None:
        for d, n in walk(second):
            print('  ' * d + describe(n))
        check('second page heading', by(second, 'heading', 'Second heading') is not None)

print('RESULT', 'ok' if all(results) else 'failed', '%d/%d' % (sum(results), len(results)))
