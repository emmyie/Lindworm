use std::sync::Arc;
use std::time::Duration;

use lindworm_run::{Crash, Replay, step_or_crash};
use lindworm_sim::{Game, Sim};
use web_time::{Instant, SystemTime};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

use crate::renderer::WindowRenderer;
use crate::{Canvas, Controls};

/// After a pause longer than this, the game slows down instead of racing to
/// catch up.
const LONGEST_CATCH_UP: Duration = Duration::from_millis(100);

/// How one game is played and shown.
pub trait View: 'static {
    type Game: Game;

    const TITLE: &'static str;
    const TICKS_PER_SECOND: u32;
    /// Half the visible width and height in world units.
    const VIEW_HALF: [f32; 2];

    /// Turns the controls into one input per player.
    fn inputs(
        &mut self,
        game: &Self::Game,
        controls: &Controls,
    ) -> Vec<<Self::Game as Game>::Input>;

    /// Draws the moment `blend` of the way from `before` to `after`, which are
    /// one tick apart.
    fn draw(&self, before: &Self::Game, after: &Self::Game, blend: f32, canvas: &mut Canvas);

    /// Called after every tick, for effects that are not part of the rules.
    fn after_tick(&mut self, _before: &Self::Game, _after: &Self::Game) {}

    /// Whether to throw this game away and start a new one.
    fn wants_restart(&self, _game: &Self::Game, _controls: &Controls) -> bool {
        false
    }

    /// Called with the full recording when a game ends or crashes.
    fn ended(&mut self, _replay: &Replay, _crash: Option<&Crash>) {}
}

/// Opens a window, or fills the browser page, and plays until it is closed.
///
/// # Errors
///
/// If the window or graphics card cannot be used, or if a rule panics. In a
/// browser this returns at once, and later problems go to the console.
pub fn run<V: View>(view: V) -> Result<(), String> {
    report_crashes();
    let event_loop = EventLoop::with_user_event()
        .build()
        .map_err(|error| format!("cannot open a window: {error}"))?;
    let app = App::new(view, event_loop.create_proxy());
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

/// Adds the tick and system to panic messages in the browser console. On
/// desktop, `step_or_crash` reports them.
fn report_crashes() {
    #[cfg(target_family = "wasm")]
    std::panic::set_hook(Box::new(|info| {
        if let Some((tick, system)) = lindworm_run::running_system() {
            let place = format!("the rules stopped at tick {tick} in system `{system}`");
            web_sys::console::error_1(&place.into());
        }
        console_error_panic_hook::hook(info);
    }));
}

type RendererResult = Result<WindowRenderer, String>;

struct App<V: View> {
    view: V,
    session: Session<V::Game>,
    controls: Controls,
    renderer: Option<WindowRenderer>,
    renderer_ready: EventLoopProxy<RendererResult>,
    last_frame: Instant,
    /// Time that has passed but has not been simulated yet.
    unspent: Duration,
    failure: Option<String>,
}

/// One game from start to finish, with its recording.
struct Session<G: Game> {
    before: Sim<G>,
    after: Sim<G>,
    replay: Replay,
}

impl<G: Game> Session<G> {
    fn new() -> Session<G> {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let seed = now.as_micros() as u64;
        let sim = Sim::new(seed);
        Session { before: sim.clone(), after: sim, replay: Replay::new::<G>(seed) }
    }
}

impl<V: View> App<V> {
    fn new(view: V, renderer_ready: EventLoopProxy<RendererResult>) -> App<V> {
        App {
            view,
            session: Session::new(),
            controls: Controls::default(),
            renderer: None,
            renderer_ready,
            last_frame: Instant::now(),
            unspent: Duration::ZERO,
            failure: None,
        }
    }

    fn frame(&mut self) -> Result<(), Crash> {
        let Some(renderer) = &self.renderer else { return Ok(()) };
        self.controls.locate_mouse(renderer.viewport(V::VIEW_HALF), V::VIEW_HALF);

        if self.view.wants_restart(self.session.after.game(), &self.controls) {
            self.view.ended(&self.session.replay, None);
            self.session = Session::new();
        }
        self.catch_up()?;

        let tick_length = Duration::from_secs(1) / V::TICKS_PER_SECOND;
        let blend = self.unspent.as_secs_f32() / tick_length.as_secs_f32();
        let mut canvas = Canvas::new(V::VIEW_HALF);
        let Session { before, after, .. } = &self.session;
        self.view.draw(before.game(), after.game(), blend, &mut canvas);
        if let Some(renderer) = &mut self.renderer {
            renderer.draw(&canvas);
        }
        Ok(())
    }

    /// Runs as many ticks as real time calls for.
    fn catch_up(&mut self) -> Result<(), Crash> {
        let tick_length = Duration::from_secs(1) / V::TICKS_PER_SECOND;
        let now = Instant::now();
        self.unspent += now.duration_since(self.last_frame).min(LONGEST_CATCH_UP);
        self.last_frame = now;
        while self.unspent >= tick_length {
            self.unspent -= tick_length;
            let Session { before, after, replay } = &mut self.session;
            let inputs = self.view.inputs(after.game(), &self.controls);
            replay.push(&inputs);
            before.clone_from(after);
            step_or_crash(after, &inputs)?;
            self.view.after_tick(before.game(), after.game());
        }
        Ok(())
    }

    fn stop(&mut self, event_loop: &ActiveEventLoop, failure: String) {
        self.failure = Some(failure);
        event_loop.exit();
    }
}

impl<V: View> ApplicationHandler<RendererResult> for App<V> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_some() {
            return;
        }
        let window = match event_loop.create_window(window_attributes(V::TITLE)) {
            Ok(window) => Arc::new(window),
            Err(error) => return self.stop(event_loop, format!("cannot open a window: {error}")),
        };
        let display = Box::new(event_loop.owned_display_handle());
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(display));
        let renderer = WindowRenderer::new(instance, window);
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
                self.view.ended(&self.session.replay, None);
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(crash) = self.frame() {
                    self.view.ended(&self.session.replay, Some(&crash));
                    return self.stop(event_loop, crash.to_string());
                }
                if let Some(renderer) = &self.renderer {
                    renderer.window.request_redraw();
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
