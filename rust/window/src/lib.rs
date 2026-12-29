//! The app in a window of its own. It shows the pages of the local Millroom server and nothing else: links to other
//! places go to the user's browser. No browser is packed with it: Windows has WebView2, macOS and Linux have WebKit.
use std::path::PathBuf;
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Icon, WindowBuilder};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

pub struct Options {
    /// Address of the local server.
    pub url: String,
    /// Folder where the web view keeps its own files.
    pub data: PathBuf,
    /// Shows an address in the user's browser.
    pub browse: fn(&str),
}

enum Ask {
    Front,
    Quit,
    Title(String),
}

/// Reaches the window from other threads.
#[derive(Clone)]
pub struct Handle(EventLoopProxy<Ask>);

impl Handle {
    pub fn front(&self) {
        let _ = self.0.send_event(Ask::Front);
    }
    pub fn quit(&self) {
        let _ = self.0.send_event(Ask::Quit);
    }
}

fn icon() -> Option<Icon> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(include_bytes!("../icon.png"))).read_info().ok()?;
    let mut raw = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut raw).ok()?;
    raw.truncate(info.buffer_size());
    Icon::from_rgba(raw, info.width, info.height).ok()
}

/// Shows the window on the main thread until it is closed, then runs `end` and leaves the process. Returns only when
/// there is no web view or no screen. `ready` gets the handle once the window is there.
pub fn run(options: Options, ready: impl FnOnce(Handle), end: impl FnOnce() + 'static) -> Result<(), String> {
    let events = EventLoopBuilder::<Ask>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Millroom")
        .with_inner_size(LogicalSize::new(1280.0, 860.0))
        .with_min_inner_size(LogicalSize::new(380.0, 480.0))
        .with_background_color((10, 18, 20, 255))
        .with_window_icon(icon())
        .build(&events)
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    let _menu = menu()?;
    let handle = Handle(events.create_proxy());
    let title = events.create_proxy();
    let browse = options.browse;
    let mut context = WebContext::new(Some(options.data));
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(&options.url)
        .with_background_color((10, 18, 20, 255))
        .with_clipboard(true)
        .with_hotkeys_zoom(true)
        .with_document_title_changed_handler(move |text| {
            let _ = title.send_event(Ask::Title(text));
        })
        .with_new_window_req_handler(move |url, _| {
            if url.starts_with("https://") || url.starts_with("http://") {
                browse(&url);
            }
            NewWindowResponse::Deny
        });
    #[cfg(target_os = "linux")]
    let view = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().ok_or("The window has no place for a web view")?)
    };
    #[cfg(not(target_os = "linux"))]
    let view = builder.build(&window);
    let view = view.map_err(|e| e.to_string())?;
    ready(handle);
    let mut end = Some(end);
    events.run(move |event, _, flow| {
        // The context and the view live as long as the loop.
        let _ = (&context, &view);
        *flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => window.set_focus(),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } | Event::UserEvent(Ask::Quit) => {
                *flow = ControlFlow::Exit
            }
            Event::UserEvent(Ask::Title(text)) => window.set_title(&text),
            Event::UserEvent(Ask::Front) => {
                window.set_minimized(false);
                window.set_visible(true);
                window.set_focus();
            }
            Event::LoopDestroyed => {
                if let Some(end) = end.take() {
                    end();
                }
            }
            _ => {}
        }
    })
}

/// On macOS copy, paste and quit work only through a menu.
#[cfg(target_os = "macos")]
fn menu() -> Result<muda::Menu, String> {
    use muda::{Menu, PredefinedMenuItem as Item, Submenu};
    let own = [&Item::about(None, None) as &dyn muda::IsMenuItem, &Item::separator(), &Item::hide(None), &Item::hide_others(None), &Item::separator(), &Item::quit(None)];
    let edit = [&Item::undo(None) as &dyn muda::IsMenuItem, &Item::redo(None), &Item::separator(), &Item::cut(None), &Item::copy(None), &Item::paste(None), &Item::select_all(None)];
    let view = [&Item::minimize(None) as &dyn muda::IsMenuItem, &Item::fullscreen(None)];
    let make = || -> muda::Result<Menu> {
        let menu = Menu::new();
        menu.append_items(&[
            &Submenu::with_items("Millroom", true, &own)?,
            &Submenu::with_items("Edit", true, &edit)?,
            &Submenu::with_items("Window", true, &view)?,
        ])?;
        Ok(menu)
    };
    let menu = make().map_err(|e| e.to_string())?;
    menu.init_for_nsapp();
    Ok(menu)
}
