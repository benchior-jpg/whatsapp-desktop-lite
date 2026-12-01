use tauri::{webview::NewWindowResponse, AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;

use crate::{MAIN_LABEL, WHATSAPP_URL};

/// Domínios que podem navegar dentro da janela; o resto abre no navegador padrão.
fn is_internal(url: &Url) -> bool {
    match url.scheme() {
        "about" | "blob" | "data" => true,
        "https" | "wss" => url.host_str().is_some_and(|h| {
            h == "whatsapp.com"
                || h.ends_with(".whatsapp.com")
                || h == "whatsapp.net"
                || h.ends_with(".whatsapp.net")
        }),
        _ => false,
    }
}

/// User-Agent de Edge desktop alinhado à versão real do runtime WebView2 instalado.
fn user_agent() -> String {
    let major = tauri::webview_version()
        .ok()
        .and_then(|v| v.split('.').next().map(str::to_owned))
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| "142".into());
    format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
         Chrome/{major}.0.0.0 Safari/537.36 Edg/{major}.0.0.0"
    )
}

pub fn create_main_window(app: &AppHandle) -> tauri::Result<()> {
    // Perfil persistente: cookies, IndexedDB, LocalStorage e cache ficam aqui,
    // então o QR Code só é pedido de novo se o usuário desconectar.
    let data_dir = app.path().app_local_data_dir()?.join("WebView2");

    let open_handle = app.clone();
    let nav_handle = app.clone();

    let window = WebviewWindowBuilder::new(
        app,
        MAIN_LABEL,
        WebviewUrl::External(WHATSAPP_URL.parse().expect("URL válida")),
    )
    .title("WhatsApp")
    .inner_size(1200.0, 800.0)
    .min_inner_size(400.0, 500.0)
    .center()
    .user_agent(&user_agent())
    .data_directory(data_dir)
    // Mantém os defaults do wry e desliga recursos de navegador não usados.
    .additional_browser_args(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,Translate --no-first-run",
    )
    .on_navigation(move |url| {
        if is_internal(url) {
            true
        } else {
            let _ = nav_handle.opener().open_url(url.as_str(), None::<&str>);
            false
        }
    })
    // Links com target=_blank vão para o navegador padrão, sem abrir novas janelas.
    .on_new_window(move |url, _features| {
        if matches!(url.scheme(), "http" | "https" | "mailto" | "tel") {
            let _ = open_handle.opener().open_url(url.as_str(), None::<&str>);
        }
        NewWindowResponse::Deny
    })
    .build()?;

    #[cfg(windows)]
    grant_permissions(&window);

    Ok(())
}

/// Concede automaticamente as permissões que o WhatsApp Web precisa
/// (notificações, microfone/câmera para áudio e chamadas, área de transferência).
#[cfg(windows)]
fn grant_permissions(window: &WebviewWindow) {
    let _ = window.with_webview(|wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        use webview2_com::PermissionRequestedEventHandler;

        let Ok(core) = wv.controller().CoreWebView2() else { return };
        let mut token = 0i64;
        let _ = core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                args.PermissionKind(&mut kind)?;
                let allowed = [
                    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS,
                    COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
                    COREWEBVIEW2_PERMISSION_KIND_CAMERA,
                    COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
                    COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY,
                ];
                if allowed.contains(&kind) {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
                }
                Ok(())
            })),
            &mut token,
        );
    });
}

/// Pede ao WebView2 para reduzir o uso de memória enquanto a janela está oculta
/// (sem suspender a página, para que notificações continuem chegando).
pub fn set_low_memory(window: &WebviewWindow, low: bool) {
    #[cfg(windows)]
    let _ = window.with_webview(move |wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        use windows_core::Interface;

        if let Ok(core) = wv.controller().CoreWebView2() {
            if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
                let level = if low {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                };
                let _ = core19.SetMemoryUsageTargetLevel(level);
            }
        }
    });
    #[cfg(not(windows))]
    let _ = (window, low);
}
