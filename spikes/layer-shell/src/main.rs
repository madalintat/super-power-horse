use gtk::prelude::*;
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::RefCell;
use tauri::Manager;

thread_local! { static PANEL: RefCell<Option<gtk::Window>> = RefCell::new(None); }

fn set_open(open: bool) {
    PANEL.with(|p| if let Some(w) = p.borrow().as_ref() {
        if open { w.show_all(); w.present(); } else { w.hide(); }
    });
}

fn toggle() {
    eprintln!("toggle called, visible={:?}", PANEL.with(|p| p.borrow().as_ref().map(|w| (w.is_visible(), w.is_mapped()))));
    let open = PANEL.with(|p| p.borrow().as_ref().map(|w| w.is_visible()).unwrap_or(false));
    set_open(!open);
}

#[tauri::command]
fn hide_panel() { set_open(false); }

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| { let _ = app.run_on_main_thread(toggle); }))
        .invoke_handler(tauri::generate_handler![hide_panel])
        .setup(|app| {
            let tw = app.get_webview_window("panel").unwrap();
            // Tauri's window is realized before setup runs, and a realized window can't become
            // a layer surface, so its contents move into a window that is a layer from the start.
            let vbox = tw.default_vbox()?;
            tw.gtk_window()?.remove(&vbox);
            let gw = gtk::Window::new(gtk::WindowType::Toplevel);
            if let Some(v) = gtk::prelude::GtkWindowExt::screen(&gw).and_then(|s| s.rgba_visual()) { gw.set_visual(Some(&v)); }
            gw.set_app_paintable(true);
            gw.init_layer_shell();
            gw.set_namespace("dropdown-spike");
            gw.set_layer(Layer::Overlay);
            // Full screen and see-through: the card is drawn top right, a click elsewhere closes it.
            for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] { gw.set_anchor(e, true); }
            gw.set_exclusive_zone(-1);
            // Hyprland moves on-demand focus with the pointer, so hold the keyboard while open.
            gw.set_keyboard_mode(KeyboardMode::Exclusive);
            gw.add(&vbox);
            if std::env::var("SELFTEST").is_ok() { let _ = tw.eval("window.__SELFTEST__=1; setTimeout(()=>window.__TAURI_INTERNALS__.invoke('hide_panel'),2000)"); }
            gw.show_all();
            PANEL.with(|p| *p.borrow_mut() = Some(gw));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("spike failed");
}
