//! The panel under the bar: a Wayland layer surface that holds Tauri's web view.
//! Three rules learned in spikes/layer-shell:
//! 1. Tauri's window is realized before setup runs and cannot become a layer,
//!    so its contents move into a fresh GTK window that is a layer from the start.
//! 2. Hyprland moves keyboard focus with the pointer, so the panel covers the
//!    output, holds the keyboard, and the page closes it on Esc or a click
//!    outside the card.
//! 3. GTK is touched only on the main thread.
use gtk::prelude::*;
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::RefCell;

thread_local! { static PANEL: RefCell<Option<gtk::Window>> = const { RefCell::new(None) }; }

pub fn install(tw: &tauri::WebviewWindow) -> tauri::Result<()> {
    let vbox = tw.default_vbox()?;
    tw.gtk_window()?.remove(&vbox);
    let gw = gtk::Window::new(gtk::WindowType::Toplevel);
    if let Some(v) = GtkWindowExt::screen(&gw).and_then(|s| s.rgba_visual()) {
        gw.set_visual(Some(&v));
    }
    gw.set_app_paintable(true);
    gw.init_layer_shell();
    gw.set_namespace("super-power-horse");
    gw.set_layer(Layer::Overlay);
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        gw.set_anchor(e, true);
    }
    gw.set_exclusive_zone(-1);
    gw.set_keyboard_mode(KeyboardMode::Exclusive);
    gw.add(&vbox);
    PANEL.with(|p| *p.borrow_mut() = Some(gw));
    Ok(())
}

pub fn set_open(open: bool) {
    PANEL.with(|p| {
        if let Some(w) = p.borrow().as_ref() {
            if open {
                w.show_all();
                w.present();
            } else {
                w.hide();
            }
        }
    });
}

pub fn is_open() -> bool {
    PANEL.with(|p| p.borrow().as_ref().is_some_and(|w| w.is_visible()))
}

pub fn toggle() {
    set_open(!is_open());
}
