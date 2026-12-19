//! Drive a real Xen window on the benchmark's private display. Only the event-loop thread
//! touches the application. Resolve input against the live scene; never fabricate a canvas
//! or publish an owner command on behalf of a press.
use std::{path::PathBuf, sync::mpsc, time::Duration};
use xen::{Drag, DragPhase, Event, Rect, Redraw, Render, Scene, WindowCommand};

pub(super) type Point = (f32, f32);

pub(super) fn centre(r: Rect) -> Point {
    (r.x + r.w / 2., r.y + r.h / 2.)
}

pub(super) fn button<A: Copy>(scene: &Scene<A>, name: &str) -> Option<Point> {
    scene.described().iter().find_map(|region| {
        (!region.blocked && region.target.is_some() && scene.name(region) == name)
            .then(|| centre(region.bounds))
    })
}

enum Input {
    Click(Point),
    Wheel(Point, f32, bool),
    Drag(Point, Point),
    Close,
}

pub(super) struct Window {
    tx: mpsc::Sender<Input>,
    redraw: Redraw,
    pub driver: String,
    pub size: (u32, u32),
    pub scale: f32,
}

impl Window {
    fn send(&self, input: Input) {
        if self.tx.send(input).is_ok() {
            self.redraw.request();
        }
    }
    pub fn click(&self, point: Point) {
        self.send(Input::Click(point));
    }
    pub fn wheel(&self, point: Point, dy: f32, precise: bool) {
        self.send(Input::Wheel(point, dy, precise));
    }
    pub fn drag(&self, from: Point, to: Point) {
        self.send(Input::Drag(from, to));
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.send(Input::Close);
    }
}

pub(super) trait Probe {
    fn frame_started(&mut self) {}
    fn observe<A: Copy>(&mut self, scene: &Scene<A>, size: (u32, u32));
    fn frame_finished(&mut self);
    fn input(&mut self, _start: bool) {}
}

struct Measured<T, P> {
    app: T,
    probe: P,
    ready: Option<mpsc::Sender<Window>>,
    redraw: Option<Redraw>,
    driver: Option<xen::Backend>,
    input: Option<mpsc::Receiver<Input>>,
    closing: bool,
}

pub(super) fn run(
    socket: PathBuf,
    ready: mpsc::Sender<Window>,
    probe: impl Probe + 'static,
) -> Result<(), String> {
    let app = peersus_ui::native::guest_window(socket)?;
    let options = peersus_ui::native::window_options(peersus_core::config::Renderer::Software);
    xen::run_with_options(
        options,
        Measured {
            app,
            probe,
            ready: Some(ready),
            redraw: None,
            driver: None,
            input: None,
            closing: false,
        },
    )
}

impl<T: Render, P: Probe> Render for Measured<T, P> {
    type Action = T::Action;

    fn mounted(&mut self, redraw: Redraw) {
        self.redraw = Some(redraw.clone());
        self.app.mounted(redraw);
    }
    fn renderer_changed(&mut self, status: xen::RendererStatus) {
        self.driver = Some(status.active);
        self.app.renderer_changed(status);
    }
    fn ui_scale(&self, w: f32, h: f32) -> f32 {
        self.app.ui_scale(w, h)
    }
    fn window_changed(&mut self, state: &xen::WindowState) -> bool {
        self.app.window_changed(state)
    }
    fn focus_changed(&mut self, focused: bool) -> bool {
        self.app.focus_changed(focused)
    }
    fn event(&mut self, target: Self::Action, event: Event) -> bool {
        self.app.event(target, event)
    }
    fn take_window_command(&mut self) -> Option<WindowCommand> {
        if std::mem::take(&mut self.closing) {
            Some(WindowCommand::Close)
        } else {
            self.app.take_window_command()
        }
    }
    fn frame_started(&mut self) {
        self.probe.frame_started();
        self.app.frame_started();
    }
    fn frame_finished(&mut self) {
        self.app.frame_finished();
        self.probe.frame_finished();
    }
    fn render(&mut self, scene: &mut Scene<T::Action>, bounds: Rect) -> Option<Duration> {
        let delay = self.app.render(scene, bounds);
        let scale = scene.system_scale * scene.ui_scale;
        let size = (
            (bounds.w * scale).round() as u32,
            (bounds.h * scale).round() as u32,
        );
        self.probe.observe(scene, size);
        if let (Some(driver), Some(redraw)) = (self.driver, self.redraw.as_ref())
            && let Some(ready) = self.ready.take()
        {
            let (tx, rx) = mpsc::channel();
            self.input = Some(rx);
            self.closing = ready
                .send(Window {
                    tx,
                    redraw: redraw.clone(),
                    driver: format!("{driver:?}"),
                    size,
                    scale: scene.system_scale,
                })
                .is_err();
        }
        if let Some(rx) = &self.input {
            for input in rx.try_iter() {
                self.probe.input(true);
                match input {
                    Input::Close => self.closing = true,
                    Input::Click((x, y)) => {
                        if let Some(action) = scene.target(x, y) {
                            self.app.event(action, Event::Press);
                        }
                    }
                    Input::Wheel(point, dy, precise) => {
                        if let Some(action) = scene.wheel_target(point.0, point.1) {
                            self.app.event(
                                action,
                                Event::Wheel {
                                    point,
                                    delta: (0., dy),
                                    precise,
                                    modifiers: Default::default(),
                                },
                            );
                        }
                    }
                    Input::Drag(from, to) => {
                        if let Some((action, r)) = scene.target_with_bounds(from.0, from.1) {
                            let zoom = scene.ui_scale;
                            let rect = Rect::new(r.x * zoom, r.y * zoom, r.w * zoom, r.h * zoom);
                            for (phase, (x, y)) in [
                                (DragPhase::Start, from),
                                (DragPhase::Move, to),
                                (DragPhase::End, to),
                            ] {
                                let drag = Drag::new(phase, (x * zoom, y * zoom), rect);
                                if !self.app.event(action, Event::Drag(drag)) {
                                    break;
                                }
                            }
                        }
                    }
                }
                self.probe.input(false);
                scene.request_frame_in(Duration::ZERO);
            }
        }
        delay
    }
}
