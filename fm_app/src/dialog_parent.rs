//! Attach a file dialog to the window that asked for it, as the GTK and Qt dialogs do.
//!
//! The portal names that window as `wayland:<xdg-foreign handle>` or `x11:<hex id>`.
//! Everything here is best effort: on any failure the dialog stays a normal window.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use std::ffi::c_void;
use std::ptr::NonNull;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_surface::WlSurface};
use wayland_client::backend::ObjectId;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::xdg::dialog::v1::client::{
    xdg_dialog_v1::XdgDialogV1, xdg_wm_dialog_v1::XdgWmDialogV1,
};
use wayland_protocols::xdg::foreign::zv2::client::{
    zxdg_imported_v2::ZxdgImportedV2, zxdg_importer_v2::ZxdgImporterV2,
};
use winit::platform::wayland::WindowExtWayland as _;
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
use x11rb::wrapper::ConnectionExt as _;

pub fn attach(parent: &str, cc: &eframe::CreationContext<'_>) {
    let (Ok(window), Ok(display)) = (cc.window_handle(), cc.display_handle()) else {
        return;
    };
    let (window, display) = (window.as_raw(), display.as_raw());
    let toplevel = cc.winit_window().and_then(|w| w.xdg_toplevel());
    let result = if let Some(handle) = parent.strip_prefix("wayland:") {
        attach_wayland(handle, window, display, toplevel)
    } else if let Some(id) = parent.strip_prefix("x11:") {
        attach_x11(id, window)
    } else {
        Ok(())
    };
    if let Err(error) = result {
        eprintln!("Could not attach the dialog to its caller: {error}");
    }
}

struct State;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ZxdgImporterV2);
delegate_noop!(State: XdgWmDialogV1);
delegate_noop!(State: XdgDialogV1);
delegate_noop!(State: ignore ZxdgImportedV2);

fn attach_wayland(
    handle: &str,
    window: RawWindowHandle,
    display: RawDisplayHandle,
    toplevel: Option<NonNull<c_void>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let (RawWindowHandle::Wayland(window), RawDisplayHandle::Wayland(display)) = (window, display)
    else {
        return Ok(());
    };
    // SAFETY: both pointers come from the live eframe window, which outlives the dialog's
    // connection use; the foreign backend does not close the display.
    let (connection, surface) = unsafe {
        let backend = wayland_backend::client::Backend::from_foreign_display(
            display.display.as_ptr().cast(),
        );
        let connection = Connection::from_backend(backend);
        let id = ObjectId::from_ptr(
            WlSurface::interface(),
            window.surface.as_ptr().cast(),
        )?;
        let surface = WlSurface::from_id(&connection, id)?;
        (connection, surface)
    };
    let (globals, queue) = registry_queue_init::<State>(&connection)?;
    let handle_queue = queue.handle();
    let importer: ZxdgImporterV2 = globals.bind(&handle_queue, 1..=1, ())?;
    let imported = importer.import_toplevel(handle.to_owned(), &handle_queue, ());
    imported.set_parent_of(&surface);
    // Modal tells the compositor to keep input away from the parent. Not every
    // compositor offers this, so its absence is not an error.
    let mut dialog = None;
    if let Some(toplevel) = toplevel
        && let Ok(wm) = globals.bind::<XdgWmDialogV1, _, _>(&handle_queue, 1..=1, ())
    {
        // SAFETY: the pointer is this window's live xdg_toplevel, on the same display.
        let toplevel = unsafe {
            let id = ObjectId::from_ptr(XdgToplevel::interface(), toplevel.as_ptr().cast())?;
            XdgToplevel::from_id(&connection, id)?
        };
        let object = wm.get_xdg_dialog(&toplevel, &handle_queue, ());
        object.set_modal();
        dialog = Some(object);
    } else {
        eprintln!("This compositor cannot make the dialog modal.");
    }
    connection.flush()?;
    // The link lasts only while these objects do, and the dialog needs it until exit.
    std::mem::forget((queue, imported, dialog));
    Ok(())
}

fn attach_x11(id: &str, window: RawWindowHandle) -> Result<(), Box<dyn std::error::Error>> {
    let child = match window {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window)?,
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        _ => return Ok(()),
    };
    let parent = u32::from_str_radix(id.trim_start_matches("0x"), 16)?;
    let (connection, _) = x11rb::connect(None)?;
    let atom = |name: &[u8]| -> Result<u32, Box<dyn std::error::Error>> {
        Ok(connection.intern_atom(false, name)?.reply()?.atom)
    };
    connection.change_property32(
        PropMode::REPLACE,
        child,
        AtomEnum::WM_TRANSIENT_FOR,
        AtomEnum::WINDOW,
        &[parent],
    )?;
    connection.change_property32(
        PropMode::APPEND,
        child,
        atom(b"_NET_WM_STATE")?,
        AtomEnum::ATOM,
        &[atom(b"_NET_WM_STATE_MODAL")?],
    )?;
    connection.flush()?;
    Ok(())
}
