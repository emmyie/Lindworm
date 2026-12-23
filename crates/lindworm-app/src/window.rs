use std::sync::Arc;
use std::time::Duration;

use web_time::Instant;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

use crate::renderer::WindowRenderer;
use crate::{Canvas, Controls};

/// Something that fills a window, such as a game or a tool.
pub trait Program: 'static {
    fn title(&self) -> String;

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

    /// Called when the user closes the window.
    fn closing(&mut self) {}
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
/// an error. In a browser this returns at once, and later problems go to the
/// console.
pub fn open_window<P: Program>(program: P) -> Result<(), String> {
    let event_loop = EventLoop::with_user_event()
        .build()
        .map_err(|error| format!("cannot open a window: {error}"))?;
    let app = App {
        program,
        controls: Controls::default(),
        renderer: None,
        renderer_ready: event_loop.create_proxy(),
        last_frame: Instant::now(),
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
    last_frame: Instant,
    failure: Option<String>,
}

impl<P: Program> App<P> {
    fn frame(&mut self) -> Result<(), String> {
        let Some(renderer) = &mut self.renderer else { return Ok(()) };
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_frame);
        self.last_frame = now;
        let layers = self.program.frame(&mut self.controls, renderer.screen(), elapsed)?;
        self.controls.end_frame();
        renderer.draw(&layers);
        renderer.window.request_redraw();
        Ok(())
    }

    fn stop(&mut self, event_loop: &ActiveEventLoop, failure: String) {
        self.failure = Some(failure);
        event_loop.exit();
    }
}

impl<P: Program> ApplicationHandler<RendererResult> for App<P> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_some() {
            return;
        }
        let window = match event_loop.create_window(window_attributes(&self.program.title())) {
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
        let _ = ready.send_event(pollster::block_on(renderer));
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
            WindowEvent::CloseRequested => {
                self.program.closing();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(failure) = self.frame() {
                    self.stop(event_loop, failure);
                }
            }
            _ => {}
        }
    }
}

fn window_attributes(title: &str) -> winit::window::WindowAttributes {
    let attributes = Window::default_attributes().with_title(title);
    #[cfg(target_family = "wasm")]
    {
        use winit::platform::web::WindowAttributesExtWebSys;
        attributes.with_append(true)
    }
    #[cfg(not(target_family = "wasm"))]
    attributes.with_inner_size(winit::dpi::LogicalSize::new(1280, 720))
}
