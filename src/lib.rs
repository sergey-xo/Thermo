#![cfg_attr(not(windows), allow(dead_code))]
#[cfg(any(windows, test))]
mod dialog;
#[cfg(any(windows, test))]
mod menu;
mod model;
mod monitor;
mod paint;
mod view;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub fn run() {
    win::run()
}
#[cfg(not(windows))]
pub fn run() {
    let fonts = paint::Fonts::load();
    let mut app = view::State::demo();
    app.status = view::Status::Live;
    app.draw(&fonts, 2., None)
        .pixels
        .save_png("widget.png")
        .unwrap();
    app.act(view::Action::Open(1));
    app.draw(&fonts, 1.5, None)
        .pixels
        .save_png("panel.png")
        .unwrap();
    app.act(view::Action::Done);
    app.cfg.names = false;
    app.load(model::example()[..4].to_vec());
    app.draw(&fonts, 1., None)
        .pixels
        .save_png("compact.png")
        .unwrap();
    let mut icon = paint::Canvas::new(88., 88., 256. / 88., &fonts);
    icon.surface(88., 88., true);
    icon.gauge(44., 44., model::Zone::Cool, 0.78, model::Kind::Cpu);
    icon.pm.save_png("icon.png").unwrap();
}
