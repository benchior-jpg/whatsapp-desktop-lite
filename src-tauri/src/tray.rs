use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle,
};

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Abrir / Mostrar WhatsApp", true, None::<&str>)?;
    let hide = MenuItem::with_id(app, "hide", "Ocultar para bandeja", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &hide, &sep, &quit])?;

    let icon = app
        .default_window_icon()
        .cloned()
        .expect("ícone padrão ausente (src-tauri/icons/icon.ico)");

    TrayIconBuilder::with_id("main-tray")
        .icon(icon)
        .tooltip("WhatsApp")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => crate::show_main(app),
            "hide" => crate::hide_main(app),
            // Encerra de fato: sai do event loop e finaliza o WebView2.
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::toggle_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}
