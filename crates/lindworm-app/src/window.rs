use std::sync::Arc;
use std::time::Duration;

use web_time::Instant;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Fullscreen, Window, WindowId};

use lindworm_draw::{Atlas, Canvas};

use crate::Controls;
#[cfg(target_os = "linux")]
use crate::drops::Drops;
use crate::renderer::WindowRenderer;
#[cfg(not(target_family = "wasm"))]
use crate::waiting::wait_for;

/// Something that fills a window, such as a game or a tool.
pub trait Program: 'static {
    /// Checked every frame, so it may change.
    fn title(&self) -> String;

    /// The width and height of the window when it opens.
    fn window_size(&self) -> [u32; 2] {
        [1280, 720]
    }

    /// Called once per screen refresh. `elapsed` is the time since the last
    /// call. Returns what to draw, from back to front.
    ///
    /// # Errors
    ///
    /// An error closes the window and is returned by [`open_window`].
    fn frame(
        &mut self,
        controls: &mut Controls,
        screen: Screen,
        elapsed: Duration,
    ) -> Result<Vec<Layer>, String>;

    /// The letters that the layers use, if any.
    fn atlas(&mut self) -> Option<&mut Atlas> {
        None
    }

    /// The pictures that the layers use, if any.
    fn pictures(&mut self) -> Option<&mut Atlas> {
        None
    }

    /// Called when the user wants to close the window. A program can refuse, for
    /// example to ask about unsaved work first, and set [`Controls::quit`] later.
    fn may_close(&mut self) -> bool {
        true
    }
}

/// The inside of the window.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    /// Width and height in pixels.
    pub size: [f32; 2],
    /// How much larger than normal the user wants things to be.
    pub scale: f32,
}

/// A canvas and the part of the window it fills.
pub struct Layer {
    /// Left, top, width and height in pixels.
    pub viewport: [f32; 4],
    pub canvas: Canvas,
}

/// Opens a window, or fills the browser page, until it is closed.
///
/// # Errors
///
/// If the window or graphics card cannot be used, or if the program stops with
/// an error. In a browser this returns at once, and later problems are thrown as
/// exceptions.
pub fn open_window<P: Program>(program: P) -> Result<(), String> {
    let event_loop = EventLoop::with_user_event()
        .build()
        .map_err(|error| format!("cannot open a window: {error}"))?;
    let app = App {
        program,
        controls: Controls::default(),
        renderer: None,
        renderer_ready: event_loop.create_proxy(),
        title: String::new(),
        is_full_screen: false,
        is_covered: false,
        last_frame: Instant::now(),
        #[cfg(target_os = "linux")]
        drops: Drops::watch(event_loop.owned_display_handle()),
        #[cfg(not(target_family = "wasm"))]
        failure: None,
    };
    #[cfg(target_family = "wasm")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        event_loop.spawn_app(app);
        Ok(())
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let mut app = app;
        event_loop.run_app(&mut app).map_err(|error| error.to_string())?;
        app.failure.map_or(Ok(()), Err)
    }
}

type RendererResult = Result<WindowRenderer, String>;

struct App<P> {
    program: P,
    controls: Controls,
    renderer: Option<WindowRenderer>,
    renderer_ready: EventLoopProxy<RendererResult>,
    title: String,
    is_full_screen: bool,
    /// Nothing of the window can be seen. Only some systems tell.
    is_covered: bool,
    last_frame: Instant,
    #[cfg(target_os = "linux")]
    drops: Option<Drops>,
    #[cfg(not(target_family = "wasm"))]
    failure: Option<String>,
}

impl<P: Program> App<P> {
    fn frame(&mut self) -> Result<(), String> {
        let Some(renderer) = &mut self.renderer else { return Ok(()) };
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_frame);
        self.last_frame = now;
        #[cfg(target_os = "linux")]
        if let Some(drops) = &mut self.drops {
            self.controls.dropped_files.extend(drops.take());
        }
        let layers = self.program.frame(&mut self.controls, renderer.screen(), elapsed)?;
        renderer.window.set_cursor(self.controls.cursor);
        if self.controls.full_screen != self.is_full_screen {
            self.is_full_screen = self.controls.full_screen;
            let full = self.is_full_screen.then_some(Fullscreen::Borderless(None));
            renderer.window.set_fullscreen(full);
        }
        self.controls.end_frame();
        let title = self.program.title();
        if title != self.title {
            renderer.window.set_title(&title);
            self.title = title;
        }
        if let Some(letters) = self.program.atlas() {
            renderer.load_letters(letters);
        }
        if let Some(pictures) = self.program.pictures() {
            renderer.load_pictures(pictures);
        }
        let has_drawn = renderer.draw(&layers);
        // The screen sets the pace of frames that it shows. Without one, they would
        // follow each other as fast as they can, and keep a processor core busy.
        let is_seen = !self.is_covered && renderer.window.is_minimized() != Some(true);
        if !(has_drawn && is_seen) {
            pause_before_the_next_frame(now);
        }
        renderer.window.request_redraw();
        Ok(())
    }

    fn stop(&mut self, event_loop: &ActiveEventLoop, failure: String) {
        event_loop.exit();
        // Nobody waits for a result there, but the page can show the error.
        #[cfg(target_family = "wasm")]
        wasm_bindgen::throw_str(&failure);
        #[cfg(not(target_family = "wasm"))]
        {
            self.failure = Some(failure);
        }
    }
}

impl<P: Program> ApplicationHandler<RendererResult> for App<P> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_some() {
            return;
        }
        let attributes = window_attributes(&self.program.title(), self.program.window_size());
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => return self.stop(event_loop, format!("cannot open a window: {error}")),
        };
        let renderer = WindowRenderer::open(event_loop.owned_display_handle(), window);
        let ready = self.renderer_ready.clone();
        // Browsers only hand out a graphics device later, so both platforms
        // receive it as an event. Sending fails only after the loop has ended.
        #[cfg(target_family = "wasm")]
        wasm_bindgen_futures::spawn_local(async move {
            let _ = ready.send_event(renderer.await);
        });
        #[cfg(not(target_family = "wasm"))]
        let _ = ready.send_event(wait_for(renderer));
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, renderer: RendererResult) {
        match renderer {
            Ok(mut renderer) => {
                let size = renderer.window.inner_size();
                renderer.resize(size.width, size.height);
                renderer.window.request_redraw();
                self.renderer = Some(renderer);
                self.last_frame = Instant::now();
            }
            Err(failure) => self.stop(event_loop, failure),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        self.controls.handle(&event);
        match event {
            WindowEvent::CloseRequested if self.program.may_close() => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size.width, size.height);
                }
            }
            WindowEvent::Occluded(is_covered) => self.is_covered = is_covered,
            WindowEvent::RedrawRequested => {
                if let Err(failure) = self.frame() {
                    self.stop(event_loop, failure);
                } else if self.controls.quit {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }
}

/// Waits until a usual screen would ask again, counted from the last frame. Rules
/// run as often as time has passed, so they go on as before.
fn pause_before_the_next_frame(last_frame: Instant) {
    // A browser paces the frames of a hidden page itself, and must not be kept waiting.
    #[cfg(not(target_family = "wasm"))]
    std::thread::sleep((Duration::from_secs(1) / 60).saturating_sub(last_frame.elapsed()));
    #[cfg(target_family = "wasm")]
    let _ = last_frame;
}

fn window_attributes(title: &str, size: [u32; 2]) -> winit::window::WindowAttributes {
    let attributes = Window::default_attributes().with_title(title);
    #[cfg(target_family = "wasm")]
    {
        use winit::platform::web::WindowAttributesExtWebSys;
        let _ = size;
        attributes.with_append(true)
    }
    #[cfg(not(target_family = "wasm"))]
    attributes.with_inner_size(winit::dpi::LogicalSize::new(size[0], size[1]))
}
