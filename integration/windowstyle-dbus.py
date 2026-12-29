#!/usr/bin/env python3
"""D-Bus glue that lets other applications use Windowstyle.

  org.freedesktop.FileManager1            "Show in folder" from browsers and other apps
  org.freedesktop.impl.portal.FileChooser Open / Save dialogs through xdg-desktop-portal

Needs PyGObject (python3-gi / python-gobject). Started on demand by D-Bus activation.
"""
import os
import subprocess
import sys
import tempfile

from gi.repository import Gio, GLib

BINARY = os.environ.get("WINDOWSTYLE_BIN") or os.path.expanduser(
    "~/.local/bin/windowstyle-file-manager")
FM_NAME = "org.freedesktop.FileManager1"
FM_PATH = "/org/freedesktop/FileManager1"
PORTAL_NAME = "org.freedesktop.impl.portal.desktop.windowstyle"
PORTAL_PATH = "/org/freedesktop/portal/desktop"

XML = """
<node>
  <interface name="org.freedesktop.FileManager1">
    <method name="ShowFolders"><arg type="as" direction="in"/><arg type="s" direction="in"/></method>
    <method name="ShowItems"><arg type="as" direction="in"/><arg type="s" direction="in"/></method>
    <method name="ShowItemProperties"><arg type="as" direction="in"/><arg type="s" direction="in"/></method>
  </interface>
  <interface name="org.freedesktop.impl.portal.FileChooser">
    <method name="OpenFile">
      <arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/>
      <arg type="s" direction="in"/><arg type="a{sv}" direction="in"/>
      <arg type="u" direction="out"/><arg type="a{sv}" direction="out"/>
    </method>
    <method name="SaveFile">
      <arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/>
      <arg type="s" direction="in"/><arg type="a{sv}" direction="in"/>
      <arg type="u" direction="out"/><arg type="a{sv}" direction="out"/>
    </method>
    <method name="SaveFiles">
      <arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/>
      <arg type="s" direction="in"/><arg type="a{sv}" direction="in"/>
      <arg type="u" direction="out"/><arg type="a{sv}" direction="out"/>
    </method>
  </interface>
  <interface name="org.freedesktop.impl.portal.Request">
    <method name="Close"/>
  </interface>
</node>
"""
NODE = Gio.DBusNodeInfo.new_for_xml(XML)


def launch(*args):
    """Start a window without waiting for it (a running instance takes it over)."""
    child = subprocess.Popen([BINARY, *args], start_new_session=True,
                             stdin=subprocess.DEVNULL)
    GLib.child_watch_add(GLib.PRIORITY_DEFAULT, child.pid, lambda *_: child.poll())


def file_manager_call(_conn, _sender, _path, _iface, method, params, invocation):
    uris, _startup_id = params.unpack()
    paths = [p for p in (Gio.File.new_for_uri(u).get_path() for u in uris) if p]
    try:
        if method == "ShowFolders":
            for path in paths:
                launch(path)
        elif method == "ShowItems":
            # One window per folder, with the first requested item selected.
            first = {}
            for path in paths:
                first.setdefault(os.path.dirname(path.rstrip("/")), path)
            for path in first.values():
                if os.path.isdir(path):
                    # A folder passed as an item is shown inside its parent.
                    launch(os.path.dirname(path.rstrip("/")) or "/")
                else:
                    launch(path)
        else:
            for path in paths:
                launch("--new-instance", "--properties", path)
    except OSError as error:
        invocation.return_dbus_error("org.freedesktop.DBus.Error.Failed", str(error))
        return
    invocation.return_value(None)


def decode_path(value):
    """'ay' options arrive as lists of byte values with a trailing NUL."""
    return os.fsdecode(bytes(value).rstrip(b"\0"))


def picker_args(method, title, options, parent=""):
    mode = "open"
    if method == "SaveFile":
        mode = "save"
    elif method == "SaveFiles" or options.get("directory"):
        mode = "folder"
    args = [f"--picker={mode}"]
    if parent:
        args.append(f"--parent-window={parent}")
    if title:
        args.append(f"--title={title}")
    if options.get("accept_label"):
        args.append(f"--accept-label={options['accept_label']}")
    if options.get("multiple") and method == "OpenFile":
        args.append("--multiple")

    folder = decode_path(options["current_folder"]) if "current_folder" in options else ""
    name = options.get("current_name", "")
    if method == "SaveFile" and "current_file" in options:
        current = decode_path(options["current_file"])
        folder, name = os.path.dirname(current), os.path.basename(current)
    if name:
        args.append(f"--current-name={name}")

    filters = list(options.get("filters", []))
    current = options.get("current_filter")
    if current:
        if current not in filters:
            filters.append(current)
        args.append(f"--filter-index={filters.index(current)}")
    for label, patterns in filters:
        joined = ";".join(pattern for _kind, pattern in patterns)
        args.append(f"--filter={label.replace('|', '/')}|{joined}")

    args.append(folder if os.path.isdir(folder) else os.path.expanduser("~"))
    return args


def chooser_call(conn, _sender, _path, _iface, method, params, invocation):
    handle, _app_id, parent, title, options = params.unpack()
    state = {"cancelled": False, "registration": 0}
    print(f"windowstyle-dbus: {method} {handle}", flush=True)

    def reply(code, uris=()):
        results = {}
        if code == 0:
            results["uris"] = GLib.Variant("as", list(uris))
            # The GTK backend returns these too.
            results["writable"] = GLib.Variant("b", True)
            filters = options.get("filters", [])
            if len(filters) == 1:
                results["current_filter"] = GLib.Variant("(sa(us))", filters[0])
            if options.get("choices"):
                # The picker shows no extra choices, so answer with their defaults.
                results["choices"] = GLib.Variant("a(ss)", [
                    (ident, selected or (items[0][0] if items else "false"))
                    for ident, _label, items, selected in options["choices"]])
        if state["registration"]:
            conn.unregister_object(state["registration"])
            state["registration"] = 0
        invocation.return_value(GLib.Variant("(ua{sv})", (code, results)))
        print(f"windowstyle-dbus: replied {code} to {handle}", flush=True)

    # The result goes to a file, not a pipe: a pipe only ends once every process holding
    # it has exited, and until then the caller would believe the dialog is still open.
    try:
        output = tempfile.TemporaryFile()
        process = subprocess.Popen(
            [BINARY, *picker_args(method, title, options, parent)],
            stdin=subprocess.DEVNULL, stdout=output)
    except (OSError, ValueError) as error:
        print(f"windowstyle-dbus: {error}", flush=True)
        reply(2)
        return

    def request_call(_c, _s, _p, _i, _m, _params, request_invocation):
        state["cancelled"] = True
        process.kill()
        request_invocation.return_value(None)

    def result(status):
        output.seek(0)
        paths = [os.fsdecode(p) for p in output.read().split(b"\0") if p]
        if state["cancelled"] or status == 1:
            return 1, []
        # A complete result counts even if the picker failed while shutting down.
        if not paths:
            return 2, []
        if method == "SaveFiles":
            folder = paths[0]
            paths = [free_name(os.path.join(folder, os.path.basename(decode_path(f))))
                     for f in options.get("files", [])]
        return 0, [Gio.File.new_for_path(p).get_uri() for p in paths]

    def finished(_pid, wait_status):
        process.returncode = os.waitstatus_to_exitcode(wait_status)
        print(f"windowstyle-dbus: picker exited {process.returncode}", flush=True)
        # The caller must always get an answer, or it stays stuck on "dialog open".
        try:
            code, uris = result(process.returncode)
        except Exception as error:
            print(f"windowstyle-dbus: {error}", flush=True)
            code, uris = 2, []
        finally:
            output.close()
        reply(code, uris)

    GLib.child_watch_add(GLib.PRIORITY_DEFAULT, process.pid, finished)

    try:
        state["registration"] = conn.register_object(
            handle, NODE.lookup_interface("org.freedesktop.impl.portal.Request"),
            request_call, None, None)
    except GLib.Error as error:
        print(f"windowstyle-dbus: {error.message}", flush=True)


def free_name(path):
    """SaveFiles gets no per-file confirmation, so never point at an existing file."""
    stem, extension = os.path.splitext(path)
    number = 2
    while os.path.lexists(path):
        path = f"{stem} ({number}){extension}"
        number += 1
    return path


def main():
    # Each activation file asks for one feature, so only that name is claimed.
    loop = GLib.MainLoop()
    conn = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    if "--file-manager" in sys.argv:
        conn.register_object(FM_PATH, NODE.lookup_interface(FM_NAME),
                             file_manager_call, None, None)
        # Another file manager may already own the name; take it over when allowed.
        Gio.bus_own_name_on_connection(conn, FM_NAME, Gio.BusNameOwnerFlags.REPLACE,
                                       None, None)
    if "--portal" in sys.argv:
        conn.register_object(
            PORTAL_PATH, NODE.lookup_interface("org.freedesktop.impl.portal.FileChooser"),
            chooser_call, None, None)
        Gio.bus_own_name_on_connection(conn, PORTAL_NAME, Gio.BusNameOwnerFlags.NONE,
                                       None, None)
    conn.connect("closed", lambda *_: loop.quit())
    loop.run()


if __name__ == "__main__":
    main()
