//! Render client library for Iron Ruins.

pub mod app;
pub mod camera;
pub mod map_gpu;
pub mod session;

use std::path::PathBuf;
use winit::event_loop::EventLoop;

pub fn run(project_dir: PathBuf) -> Result<(), String> {
    let session = session::EngineSession::load_from_project_dir(&project_dir).map_err(|rep| {
        let mut msg = String::from("Failed to load project:\n");
        for d in &rep.items {
            msg.push_str(&format!("  {d}\n"));
        }
        msg
    })?;

    let event_loop = EventLoop::new().map_err(|e| format!("EventLoop::new failed: {e}"))?;
    let mut app = app::App::new(session);
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("EventLoop::run_app failed: {e}"))
}