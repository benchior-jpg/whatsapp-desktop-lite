// Oculta o console no build release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod tray;
mod webview;

use tauri::{Manager, WindowEvent};

pub const MAIN_LABEL: &str = "main";
pub const WHATSAPP_URL: &str = "https://web.whatsapp.com/";

fn main() {
    tauri::Builder::default()
        // Single-instance precisa ser o primeiro plugin registrado:
        // uma segunda execução apenas traz a janela existente para frente.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .setup(|app| {
            webview::create_main_window(app.handle())?;
            tray::create(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != MAIN_LABEL {
                return;
            }
            match event {
                // "X" da janela: em vez de encerrar, esconde para a bandeja.
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    hide_main(window.app_handle());
                }
                // Minimizada conta como segundo plano (economia de memória/GPU).
                WindowEvent::Resized(_) => {
                    if let Some(w) = window.app_handle().get_webview_window(MAIN_LABEL) {
                        let minimized = w.is_minimized().unwrap_or(false);
                        let visible = w.is_visible().unwrap_or(false);
                        webview::set_low_memory(&w, minimized || !visible);
                    }
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o WhatsApp Desktop Lite");
}

/// Restaura, mostra e foca a janela principal.
pub fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN_LABEL) {
        webview::set_low_memory(&w, false);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Esconde a janela principal (processo continua em segundo plano).
pub fn hide_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN_LABEL) {
        let _ = w.hide();
        webview::set_low_memory(&w, true);
    }
}

/// Alterna entre visível/oculta (clique no ícone da bandeja).
pub fn toggle_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN_LABEL) {
        let visible = w.is_visible().unwrap_or(false);
        let minimized = w.is_minimized().unwrap_or(false);
        if visible && !minimized {
            hide_main(app);
        } else {
            show_main(app);
        }
    }
}
