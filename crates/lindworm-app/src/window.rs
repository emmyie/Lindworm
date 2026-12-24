use std::sync::Arc;
use std::time::Duration;

use web_time::Instant;
use winit::application::ApplicationHandler;
#[cfg(not(target_family = "wasm"))]
use winit::dpi::{LogicalSize, Size};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{DeviceEvent, DeviceId, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowAttributes, WindowId};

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

    /// How large the window is when it opens.
    fn window_size(&self) -> WindowSize {
        WindowSize::Normal([1280, 720])
    }

    /// Whether it fills the whole screen when it opens.
    fn opens_full_screen(&self) -> bool {
        false
    }

    /// Called once per screen refresh. `elapsed` is the time since the last
    /// call. Returns what to draw, from back to front.
    fn frame(&mut self, controls: &mut Controls, screen: Screen, elapsed: Duration) -> Vec<Layer>;

    /// The letters of the program itself that the layers use, if any.
    fn atlas(&mut self) -> Option<&mut Atlas> {
        None
    }

    /// The pictures that the layers use, if any.
    fn pictures(&mut self) -> Option<&mut Atlas> {
        None
    }

    /// The letters of a game that the layers use, if any.
    fn signs(&mut self) -> Option<&mut Atlas> {
        None
    }

    /// Called when the user wants to close the window. A program can refuse, for
    /// example to ask about unsaved work first, and set [`Controls::quit`] later.
    fn may_close(&mut self) -> bool {
        true
    }
}

/// Width and height of a window.
#[derive(Clone, Copy, Debug)]
pub enum WindowSize {
    /// Larger if the user wants things to be larger.
    Normal([u32; 2]),
    Pixels([u32; 2]),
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
/// If the window or graphics card cannot be used. In a browser this returns at
/// once, and later problems are thrown as exceptions.
pub fn open_window<P: Program>(program: P) -> Result<(), String> {
    let event_loop = EventLoop::with_user_event()
        .build()
        .map_err(|error| format!("cannot open a window: {error}"))?;
    // A page only gets the whole screen after a click or a key.
    let is_full_screen = program.opens_full_screen() && !cfg!(target_family = "wasm");
    let mut controls = Controls::default();
    controls.full_screen = is_full_screen;
    let app = App {
        program,
        controls,
        renderer: None,
        renderer_ready: event_loop.create_proxy(),
        title: String::new(),
        is_full_screen,
        fills_screen: false,
        left_full_screen: None,
        next_size: None,
        wants_mouse: false,
        gives_back: None,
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
    /// What the system was asked for.
    is_full_screen: bool,
    /// Whether it did that.
    fills_screen: bool,
    /// When the window should have become a window again. Until then, systems ignore
    /// what size it should have.
    left_full_screen: Option<Instant>,
    next_size: Option<[u32; 2]>,
    /// The system was asked to give the mouse to this window alone.
    wants_mouse: bool,
    /// Where the arrow appears again when the system gets the mouse back.
    gives_back: Option<PhysicalPosition<f32>>,
    /// Nothing of the window can be seen. Only some systems tell.
    is_covered: bool,
    last_frame: Instant,
    #[cfg(target_os = "linux")]
    drops: Option<Drops>,
    #[cfg(not(target_family = "wasm"))]
    failure: Option<String>,
}

impl<P: Program> App<P> {
    fn frame(&mut self) {
        let Some(renderer) = &mut self.renderer else { return };
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_frame);
        self.last_frame = now;
        #[cfg(target_os = "linux")]
        if let Some(drops) = &mut self.drops {
            self.controls.dropped_files.extend(drops.take());
        }
        // Escape in a browser leaves the full screen without asking the program.
        let filled_screen = self.fills_screen;
        self.fills_screen = renderer.window.fullscreen().is_some();
        if self.is_full_screen && filled_screen && !self.fills_screen {
            self.is_full_screen = false;
            self.controls.full_screen = false;
        }
        let shrink = renderer.shrink();
        self.controls.begin_frame(shrink);
        let layers = self.program.frame(&mut self.controls, renderer.screen(), elapsed);
        renderer.window.set_cursor(self.controls.cursor);
        self.controls.end_frame(shrink);
        self.fit_window();
        self.give_mouse();
        let Some(renderer) = &mut self.renderer else { return };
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
        if let Some(signs) = self.program.signs() {
            renderer.load_signs(signs);
        }
        let has_drawn = renderer.draw(&layers);
        // The layers were still made for what was there before.
        renderer.set_quality(self.controls.rows, self.controls.is_unsynced);
        // The screen sets the pace of frames that it shows. Without one, they would
        // follow each other as fast as they can, and keep a processor core busy.
        let is_seen = !self.is_covered && renderer.window.is_minimized() != Some(true);
        if !(has_drawn && is_seen) {
            pause_before_the_next_frame(now);
        }
        renderer.window.request_redraw();
    }

    /// Fills the screen or not, and gives the window the size that the program wants.
    fn fit_window(&mut self) {
        const LONGEST_WAY_BACK: Duration = Duration::from_millis(500);

        let Some(renderer) = &self.renderer else { return };
        let window = &renderer.window;
        if self.controls.full_screen != self.is_full_screen {
            self.is_full_screen = self.controls.full_screen;
            let full = self.is_full_screen.then_some(Fullscreen::Borderless(None));
            window.set_fullscreen(full);
            self.left_full_screen = (!self.is_full_screen).then(Instant::now);
        }
        self.next_size = self.controls.wanted_size.take().or(self.next_size);
        let is_on_the_way = self.left_full_screen.is_some_and(|at| at.elapsed() < LONGEST_WAY_BACK);
        if self.is_full_screen || is_on_the_way {
            return;
        }
        // The page decides how large a game in it is.
        if let Some(mut size) = self.next_size.take().filter(|_| !cfg!(target_family = "wasm")) {
            if let Some(monitor) = window.current_monitor() {
                let most = monitor.size();
                size = [size[0].min(most.width), size[1].min(most.height)];
            }
            let _ = window.request_inner_size(PhysicalSize::new(size[0], size[1]));
        }
    }

    /// Takes the mouse for this window alone, or gives it back.
    fn give_mouse(&mut self) {
        let Some(renderer) = &self.renderer else { return };
        let window = &renderer.window;
        // A browser lets go of it whenever it wants, and does not tell.
        if cfg!(target_family = "wasm") {
            window.set_cursor_visible(!self.controls.takes_mouse);
            return;
        }
        if let Some(place) = self.gives_back.take() {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            // Wayland already knows it. The others move the arrow only when it is free.
            let _ = window.set_cursor_position(place);
            window.set_cursor_visible(true);
        }
        let wants_mouse = self.controls.may_take_mouse();
        if wants_mouse == self.wants_mouse {
            return;
        }
        self.wants_mouse = wants_mouse;
        if wants_mouse {
            // X11 cannot hold it in place, but keeps it inside.
            let is_locked = window.set_cursor_grab(CursorGrabMode::Locked).is_ok();
            let is_confined =
                !is_locked && window.set_cursor_grab(CursorGrabMode::Confined).is_ok();
            self.controls.has_mouse = is_locked || is_confined;
            self.controls.hears_twice = is_confined;
            window.set_cursor_visible(false);
        } else {
            // Wayland takes over this place with the next picture, and only while the
            // mouse is still held. So it is let go of one frame later.
            let [x, y] = self.controls.pointer();
            let place = PhysicalPosition::new(x, y);
            let _ = window.set_cursor_position(place);
            self.gives_back = Some(place);
            self.controls.has_mouse = false;
        }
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
        let attributes = window_attributes(&self.program);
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
                self.left_full_screen = None;
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size.width, size.height);
                }
            }
            WindowEvent::Occluded(is_covered) => self.is_covered = is_covered,
            WindowEvent::RedrawRequested => {
                self.frame();
                if self.controls.quit {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let (DeviceEvent::MouseMotion { delta: (x, y) }, Some(renderer)) =
            (event, &self.renderer)
        {
            self.controls.move_mouse([x, y], renderer.window.scale_factor());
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

fn window_attributes(program: &impl Program) -> WindowAttributes {
    let attributes = Window::default_attributes().with_title(program.title());
    #[cfg(target_family = "wasm")]
    {
        use winit::platform::web::WindowAttributesExtWebSys;
        attributes.with_append(true)
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let size: Size = match program.window_size() {
            WindowSize::Normal([width, height]) => LogicalSize::new(width, height).into(),
            WindowSize::Pixels([width, height]) => PhysicalSize::new(width, height).into(),
        };
        let full = program.opens_full_screen().then_some(Fullscreen::Borderless(None));
        attributes.with_inner_size(size).with_fullscreen(full)
    }
}
