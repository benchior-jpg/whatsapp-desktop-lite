use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{webview::{DownloadEvent, NewWindowResponse}, AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::{MAIN_LABEL, WHATSAPP_URL};

/// Recursos do Edge/Chromium desligados por não serem usados aqui. Os 3 primeiros são os
/// padrões do wry; `SpareRendererForSitePerProcess` evita um processo renderer reserva.
const DISABLED_FEATURES: &str = "msWebOOUI,msPdfOOUI,msSmartScreenProtection,Translate,\
SpareRendererForSitePerProcess,OptimizationHints,AutofillServerCommunication,MediaRouter,\
InterestFeedContentSuggestions";

/// Ganho medido pequeno (dentro do ruído na abertura); mantidos por cortarem serviços inúteis.
/// - `--js-flags=--optimize-for-size`: V8 prioriza memória (GC mais agressivo).
/// - `--disk-cache-size`: limita o cache HTTP em disco a 32 MB.
/// - demais: cortam tráfego/serviços de fundo do navegador que o WhatsApp não usa.
fn default_browser_args() -> String {
    format!(
        "--disable-features={DISABLED_FEATURES} --no-first-run --disk-cache-size=33554432 \
         --disable-background-networking --disable-domain-reliability --no-pings \
         --js-flags=--optimize-for-size"
    )
}

/// `WPP_BROWSER_ARGS` substitui os argumentos padrão (diagnóstico/benchmark).
fn browser_args() -> String {
    std::env::var("WPP_BROWSER_ARGS")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(default_browser_args)
}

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

/// Abre no aplicativo padrão do sistema (sem plugin: ShellExecuteW direto).
/// Só esquemas seguros são aceitos.
fn open_external(url: &Url) {
    if !matches!(url.scheme(), "http" | "https" | "mailto" | "tel") {
        return;
    }
    #[cfg(windows)]
    unsafe {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let target = HSTRING::from(url.as_str());
        ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL);
    }
}

/// JS que baixa uma URL blob:/data: da própria página clicando num <a download>.
/// Isso dispara o evento de download do WebView2, tratado por `on_download`.
fn force_download_js(url: &str) -> String {
    let url = serde_json::to_string(url).unwrap_or_else(|_| "\"\"".into());
    format!(
        "(()=>{{const a=document.createElement('a');a.href={url};a.download='';\
         a.style.display='none';document.body.appendChild(a);a.click();a.remove();}})()"
    )
}

/// JS de um aviso flutuante no canto inferior esquerdo, que some sozinho em ~3,5 s.
/// Fica num Shadow DOM, isolado do CSS do WhatsApp; vários avisos se empilham.
fn toast_js(title: &str, detail: &str, ok: bool) -> String {
    let title = serde_json::to_string(title).unwrap_or_default();
    let detail = serde_json::to_string(detail).unwrap_or_default();
    let accent = if ok { "#25d366" } else { "#f15c6d" };
    let icon = if ok { "✓" } else { "!" };
    format!(
        r#"(()=>{{
let host=document.getElementById('__wpp_toasts');
if(!host){{host=document.createElement('div');host.id='__wpp_toasts';
host.style.cssText='position:fixed;left:20px;bottom:20px;z-index:2147483647;display:flex;flex-direction:column;gap:8px;pointer-events:none';
const sr=host.attachShadow({{mode:'open'}});
sr.innerHTML='<style>.t{{display:flex;align-items:center;gap:12px;min-width:min(240px,calc(100vw - 40px));max-width:min(380px,calc(100vw - 40px));box-sizing:border-box;padding:12px 16px;border-radius:10px;background:#233138;color:#e9edef;font:14px/1.35 "Segoe UI",system-ui,sans-serif;box-shadow:0 6px 24px rgba(0,0,0,.35);pointer-events:auto;cursor:pointer;opacity:0;transform:translateY(12px);transition:opacity .2s,transform .2s}}.t.on{{opacity:1;transform:none}}.i{{flex:none;width:26px;height:26px;border-radius:50%;display:grid;place-items:center;color:#111b21;font-weight:700}}.b{{min-width:0}}.h{{font-weight:600}}.d{{color:#aebac1;font-size:12.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}}</style><div class="s" style="display:flex;flex-direction:column;gap:8px"></div>';
document.documentElement.appendChild(host);}}
const stack=host.shadowRoot.querySelector('.s');
const t=document.createElement('div');t.className='t';
t.innerHTML='<div class="i" style="background:{accent}">{icon}</div><div class="b"><div class="h"></div><div class="d"></div></div>';
t.querySelector('.h').textContent={title};t.querySelector('.d').textContent={detail};
t.title={detail};
const close=()=>{{t.classList.remove('on');setTimeout(()=>t.remove(),250);}};
t.onclick=close;stack.appendChild(t);
requestAnimationFrame(()=>t.classList.add('on'));setTimeout(close,3500);
}})()"#
    )
}

/// Caminho em `dir` com o nome sugerido pelo download; se já existir um arquivo com
/// esse nome, usa "nome (1).ext", "nome (2).ext"... (como o navegador faz).
fn unique_path(dir: &Path, suggested: &Path) -> PathBuf {
    let name = suggested
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "download".into());
    let candidate = dir.join(&name);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(&name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..)
        .map(|i| dir.join(format!("{stem} ({i}){ext}")))
        .find(|c| !c.exists())
        .expect("sempre há um nome livre")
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
    // Pasta Downloads real do usuário (respeita se ela foi movida para outro disco).
    let downloads_dir = app.path().download_dir().ok();
    let popup_handle = app.clone();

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
    .additional_browser_args(&browser_args())
    .on_navigation(|url| {
        if is_internal(url) {
            true
        } else {
            open_external(url);
            false
        }
    })
    // Nova janela: blob:/data: (arquivo gerado pelo WhatsApp, ex. documento/PDF) vira
    // download; links web vão para o navegador padrão. Nenhuma janela extra é aberta.
    .on_new_window(move |url, _features| {
        if matches!(url.scheme(), "blob" | "data") {
            if let Some(w) = popup_handle.get_webview_window(MAIN_LABEL) {
                let _ = w.eval(force_download_js(url.as_str()));
            }
        } else {
            open_external(&url);
        }
        NewWindowResponse::Deny
    })
    // Todo download vai direto para a pasta Downloads do usuário, sem diálogo.
    .on_download(move |webview, event| {
        match event {
            DownloadEvent::Requested { destination, .. } => {
                if let Some(dir) = downloads_dir.as_ref() {
                    *destination = unique_path(dir, destination);
                }
            }
            // Aviso rápido no canto inferior esquerdo da janela.
            DownloadEvent::Finished { path, success, .. } => {
                let name = path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned());
                let (title, detail) = match (success, name) {
                    (true, Some(n)) => ("Download concluído".to_owned(), format!("{n} · salvo em Downloads")),
                    (true, None) => ("Download concluído".to_owned(), "Salvo em Downloads".to_owned()),
                    (false, _) => ("Falha no download".to_owned(), "O arquivo não foi salvo".to_owned()),
                };
                let _ = webview.eval(toast_js(&title, &detail, success));
            }
            _ => {}
        }
        true
    })
    .build()?;

    #[cfg(windows)]
    grant_permissions(&window);

    spawn_background_trimmer(app.clone());

    // Só em build de depuração: executa um JS de teste após o carregamento.
    #[cfg(debug_assertions)]
    if let Ok(js) = std::env::var("WPP_SELFTEST_JS") {
        let w = window.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(25));
            let _ = w.eval(js);
        });
    }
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
                    // Sem isso o 2º download seguido é bloqueado em silêncio.
                    COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS,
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

/// Estado atual do modo segundo plano (janela oculta ou minimizada).
static BACKGROUND: AtomicBool = AtomicBool::new(false);

/// Modo segundo plano: para a renderização (IsVisible=false libera GPU/CPU) e pede ao
/// WebView2 para reduzir memória. A página não é suspensa, então a conexão do WhatsApp
/// e as notificações continuam funcionando.
pub fn set_low_memory(window: &WebviewWindow, low: bool) {
    if BACKGROUND.swap(low, Ordering::SeqCst) == low {
        return; // já está nesse estado
    }
    apply_memory_level(window, low, true);
}

#[cfg_attr(not(windows), allow(unused_variables))]
fn apply_memory_level(window: &WebviewWindow, low: bool, set_visibility: bool) {
    #[cfg(windows)]
    let _ = window.with_webview(move |wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        use windows_core::Interface;

        let controller = wv.controller();
        if set_visibility {
            let _ = controller.SetIsVisible(!low);
        }
        if let Ok(core19) = controller.CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()) {
            let level = if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            let _ = core19.SetMemoryUsageTargetLevel(level);
        }
    });
}

/// O WhatsApp Web cresce em memória com horas de uso (medido: ~445 MB ao abrir,
/// ~1,4 GB depois de horas). Enquanto o app está em segundo plano, a cada 10 min
/// reaplica o nível LOW (NORMAL→LOW), o que força o WebView2 a liberar memória de novo.
fn spawn_background_trimmer(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(600));
        if !BACKGROUND.load(Ordering::SeqCst) {
            continue;
        }
        if let Some(w) = app.get_webview_window(MAIN_LABEL) {
            apply_memory_level(&w, false, false);
            apply_memory_level(&w, true, false);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_path_adds_suffix() {
        let dir = std::env::temp_dir().join("wpp_unique_test");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("a.txt"), "x");
        let _ = std::fs::remove_file(dir.join("a (1).txt"));
        assert_eq!(unique_path(&dir, Path::new("C:/x/a.txt")), dir.join("a (1).txt"));
        assert_eq!(unique_path(&dir, Path::new("C:/x/b.txt")), dir.join("b.txt"));
    }

    /// Gera uma página de pré-visualização do aviso (WPP_TOAST_PREVIEW=<arquivo.html>).
    #[test]
    fn toast_preview() {
        let ok = toast_js("Download concluído", "Pedido \"teste\" <b>.pdf · salvo em Downloads", true);
        let err = toast_js("Falha no download", "O arquivo não foi salvo", false);
        assert!(ok.contains("textContent"));
        if let Ok(out) = std::env::var("WPP_TOAST_PREVIEW") {
            let html = format!(
                "<!doctype html><meta charset=utf-8><title>preview</title>\
                 <body style='margin:0;height:100vh;background:#0b141a'>\
                 <script>{ok};setTimeout(()=>{{{err}}},400);</script>"
            );
            std::fs::write(out, html).unwrap();
        }
    }
}
