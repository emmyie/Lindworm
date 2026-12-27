use std::sync::Arc;
use std::time::Duration;

use web_time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalPosition;
#[cfg(not(target_family = "wasm"))]
use winit::dpi::{LogicalSize, PhysicalSize, Size};
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
#[cfg(not(target_family = "wasm"))]
use winit::window::Fullscreen;
use winit::window::{CursorGrabMode, Window, WindowAttributes, WindowId};

use lindworm_draw::{Atlas, Canvas, PictureTextures};

#[cfg(target_os = "linux")]
use crate::drops::Drops;
use crate::fitting::Fitting;
use crate::pace::{Pace, Steady};
use crate::renderer::WindowRenderer;
use crate::rest::{LOOK_EVERY, Rest};
#[cfg(not(target_family = "wasm"))]
use crate::waiting::wait_for;
use crate::{Controls, FrameTimes};

/// How many frames a usual screen shows in a second.
const USUAL_SCREEN: u32 = 60;
/// How often to ask which screen the window is on, and how fast that is.
const LOOK_AT_SCREEN_EVERY: Duration = Duration::from_secs(2);

/// Something that fills a window, such as a game or a tool.
pub trait Program: 'static {
    /// Checked every frame, so it may change.
    fn title(&self) -> String;

    /// How large the window is when it opens.
    fn window_size(&self) -> WindowSize {
        WindowSize::Normal([1280, 720])
    }

    /// Whether the user can change the size of the window with the mouse.
    fn is_resizable(&self) -> bool {
        true
    }

    /// What the system shows for the window. Not every system asks a window for it.
    fn icon(&self) -> Option<Icon> {
        None
    }

    /// Whether it fills the whole screen when it opens.
    fn opens_full_screen(&self) -> bool {
        false
    }

    /// Called once per screen refresh. `elapsed` is the time since the last call, in even
    /// steps if those of the screen are. Fills `layers` with what to draw, from back to front.
    /// They held the last picture and may be filled again, so that a frame allocates only what
    /// grows; they are empty the first time.
    fn frame(
        &mut self,
        controls: &mut Controls,
        screen: Screen,
        elapsed: Duration,
        layers: &mut Vec<Layer>,
    );

    /// The letters of the program itself that the layers use, if any.
    fn atlas(&mut self) -> Option<&mut Atlas> {
        None
    }

    /// The pictures that the layers use, if any.
    fn pictures(&mut self) -> Option<&mut PictureTextures> {
        None
    }

    /// The small pictures of parts of maps that the layers use, if any.
    fn charts(&mut self) -> Option<&mut Atlas> {
        None
    }

    /// The letters of a game that the layers use, if any.
    fn signs(&mut self) -> Option<&mut Atlas> {
        None
    }

    /// Whether nothing happens now unless the user does something, or something outside of the
    /// program. The window is then only drawn when the picture changes, and the program is
    /// asked for one a few times a second. A game says no, and so does a tool that runs one.
    fn may_rest(&self) -> bool {
        false
    }

    /// Called when the user wants to close the window. A program can refuse, for
    /// example to ask about unsaved work first, and set [`Controls::quit`] later.
    fn may_close(&mut self) -> bool {
        true
    }
}

/// A square picture.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Icon {
    /// How many pixels are next to each other.
    pub side: u32,
    /// Red, green, blue and opacity of each pixel, row by row from the top.
    pub pixels: Vec<u8>,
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
#[derive(PartialEq)]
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
    crate::cores::use_real_cores();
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
        fitting: Fitting::new(is_full_screen),
        wants_mouse: false,
        gives_back: None,
        is_covered: false,
        last_frame: Instant::now(),
        has_shown: false,
        layers: Vec::new(),
        steady: Steady::default(),
        refresh: None,
        looked_at_screen: None,
        pace: Pace::new(Instant::now()),
        rest: Rest::default(),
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
    fitting: Fitting,
    /// The system was asked to give the mouse to this window alone.
    wants_mouse: bool,
    /// Where the arrow appears again when the system gets the mouse back.
    gives_back: Option<PhysicalPosition<f32>>,
    /// Nothing of the window can be seen. Only some systems tell.
    is_covered: bool,
    last_frame: Instant,
    /// The first picture takes long, because everything is made ready for it.
    has_shown: bool,
    /// What to draw, kept from one frame to the next so that the program can fill it again.
    layers: Vec<Layer>,
    steady: Steady,
    /// How long the screen shows a picture, if it says so.
    refresh: Option<Duration>,
    looked_at_screen: Option<Instant>,
    pace: Pace,
    rest: Rest,
    #[cfg(target_os = "linux")]
    drops: Option<Drops>,
    #[cfg(not(target_family = "wasm"))]
    failure: Option<String>,
}

impl<P: Program> App<P> {
    fn frame(&mut self) {
        let Some(renderer) = &mut self.renderer else { return };
        let now = Instant::now();
        // A page must not be kept waiting, so it leaves out some of the frames.
        if cfg!(target_family = "wasm") && self.pace.is_too_early(now) {
            return renderer.window.request_redraw();
        }
        let frame = now.duration_since(self.last_frame);
        self.last_frame = now;
        if self.looked_at_screen.is_none_or(|at| now.duration_since(at) > LOOK_AT_SCREEN_EVERY) {
            self.looked_at_screen = Some(now);
            self.refresh = refresh_of(&renderer.window);
        }
        // Pictures that wait for nothing come at any time.
        let refresh = self.refresh.filter(|_| !self.controls.quality.is_unsynced);
        let elapsed = self.steady.smooth(frame, refresh);
        #[cfg(target_os = "linux")]
        if let Some(drops) = &mut self.drops {
            self.controls.dropped_files.extend(drops.take());
        }
        self.fitting.notice_escape(&mut self.controls, &*renderer.window);
        let fill = renderer.fill();
        self.controls.begin_frame(fill);
        self.controls.largest_picture = renderer.largest_picture();
        self.program.frame(&mut self.controls, renderer.screen(), elapsed, &mut self.layers);
        renderer.window.set_cursor(self.controls.cursor);
        self.controls.end_frame(fill);
        self.give_mouse();
        let Some(renderer) = &mut self.renderer else { return };
        let title = self.program.title();
        if title != self.title {
            renderer.window.set_title(&title);
            self.title = title;
        }
        let mut is_new = false;
        if let Some(letters) = self.program.atlas() {
            is_new |= letters.is_changed();
            renderer.load_letters(letters);
        }
        if let Some(pictures) = self.program.pictures() {
            is_new |= pictures.is_changed();
            renderer.load_pictures(pictures);
        }
        if let Some(signs) = self.program.signs() {
            is_new |= signs.is_changed();
            renderer.load_signs(signs);
        }
        if let Some(charts) = self.program.charts() {
            is_new |= charts.is_changed();
            renderer.load_charts(charts);
        }
        // Whoever holds something down may wait for what comes of it.
        let may_rest = self.program.may_rest() && !self.controls.is_holding();
        if !self.rest.note(now, &self.layers, may_rest, is_new) {
            return;
        }
        let program = now.elapsed();
        // Without vsync, frames follow each other as fast as they can be made. A window that
        // is not in front still waits for its screen, which never asks while it is hidden.
        renderer.waits_for_screen = !self.controls.quality.is_unsynced || self.controls.is_away();
        let drawn = renderer.draw(&self.layers, self.controls.wants_times);
        let waiting = self.controls.times.waiting;
        self.controls.times = FrameTimes {
            waiting,
            frame,
            refresh: self.refresh,
            program,
            drawing: drawn.unwrap_or_default(),
            graphics: renderer.graphics_time(),
        };
        // The layers were still made for what was there before.
        renderer.set_quality(self.controls.quality);
        if let Some(size) = self.fitting.fit(&mut self.controls, &*renderer.window) {
            resize(renderer, &mut self.controls, size);
        }
        if self.rest.is_resting() {
            return;
        }
        // The screen sets the pace of frames that it shows. Without one, they would
        // follow each other as fast as they can, and keep a processor core busy.
        let is_seen = !self.is_covered && renderer.window.is_minimized() != Some(true);
        let cap = match self.controls.current_cap() {
            cap if drawn.is_some() && is_seen => cap,
            0 => USUAL_SCREEN,
            cap => cap.min(USUAL_SCREEN),
        };
        self.pace.plan(now, cap);
        // Rules run as often as time has passed, so they go on as before.
        #[cfg(not(target_family = "wasm"))]
        {
            let began = Instant::now();
            std::thread::sleep(self.pace.rest(began));
            // What the player does while this waits for the screen still gets into the next
            // picture, and the time is measured after it.
            if drawn.is_some() && is_seen {
                renderer.wait();
            }
            self.controls.times.waiting = began.elapsed();
        }
        // Nobody could see or do anything before the first picture.
        if drawn.is_some() && !std::mem::replace(&mut self.has_shown, true) {
            self.last_frame = Instant::now();
        }
        renderer.window.request_redraw();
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

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        let is_time = matches!(cause, StartCause::ResumeTimeReached { .. });
        if let (true, true, Some(renderer)) = (is_time, self.rest.is_resting(), &self.renderer) {
            event_loop.set_control_flow(ControlFlow::Wait);
            self.rest.look();
            renderer.window.request_redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        self.controls.handle(&event);
        if !matches!(event, WindowEvent::RedrawRequested) {
            if let (true, Some(renderer)) = (self.rest.is_resting(), &self.renderer) {
                renderer.window.request_redraw();
            }
            self.rest.wake();
        }
        match event {
            WindowEvent::CloseRequested if self.program.may_close() => event_loop.exit(),
            WindowEvent::Resized(size) => {
                self.fitting.notice_size();
                if let Some(renderer) = &mut self.renderer {
                    resize(renderer, &mut self.controls, size.into());
                }
            }
            WindowEvent::Occluded(is_covered) => self.is_covered = is_covered,
            WindowEvent::RedrawRequested => {
                self.frame();
                if self.controls.quit {
                    event_loop.exit();
                }
                event_loop.set_control_flow(match self.rest.is_resting() {
                    true => ControlFlow::WaitUntil(Instant::now() + LOOK_EVERY),
                    false => ControlFlow::Wait,
                });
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

/// How long the screen of this window shows a picture. Browsers do not say it.
fn refresh_of(window: &Window) -> Option<Duration> {
    let rate = window.current_monitor()?.refresh_rate_millihertz()?;
    Duration::from_secs(1000).checked_div(rate)
}

/// The window has this width and height now. The picture and the mouse must follow
/// together, or the mouse points at something else than its arrow.
fn resize(renderer: &mut WindowRenderer, controls: &mut Controls, [width, height]: [u32; 2]) {
    let before = renderer.window_size();
    renderer.resize(width, height);
    // Only Wayland never tells where a window is, and so not that it moved either. KDE lets
    // it grow around its middle.
    let is_place_lost = renderer.window.inner_position().is_err();
    controls.resize(before, renderer.window_size(), is_place_lost);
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
        let icon = program.icon();
        let icon = icon.and_then(|icon| {
            winit::window::Icon::from_rgba(icon.pixels, icon.side, icon.side).ok()
        });
        // The other one is only for the title of the window.
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes.with_taskbar_icon(icon.clone())
        };
        attributes
            .with_inner_size(size)
            .with_fullscreen(full)
            .with_resizable(program.is_resizable())
            .with_window_icon(icon)
    }
}
