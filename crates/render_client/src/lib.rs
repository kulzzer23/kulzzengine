//! Render client library for 4X Sandbox.

pub mod app;
pub mod army_arrows;
pub mod borders;
pub mod camera;
#[cfg(feature = "editor")]
pub mod editor_state;
pub mod height;
#[cfg(feature = "editor")]
pub mod hot_reload;
pub mod map_gpu;
#[cfg(feature = "editor")]
pub mod map_painter;
pub mod map_props;
pub mod scene_anchors;
pub mod session;
pub mod svg_cache;
pub mod terrain_textures;
pub mod time_clock;
pub mod ui_gpu;

use std::path::PathBuf;
use winit::event_loop::EventLoop;

pub fn run(project_dir: PathBuf) -> Result<(), String> {
    run_with_options(project_dir, false)
}

pub fn run_with_options(project_dir: PathBuf, start_in_player_mode: bool) -> Result<(), String> {
    let session = session::EngineSession::load_from_project_dir(&project_dir).map_err(|rep| {
        let mut msg = String::from("Failed to load project:\n");
        for d in &rep.items {
            msg.push_str(&format!("  {d}\n"));
        }
        msg
    })?;

    let event_loop = EventLoop::new().map_err(|e| format!("EventLoop::new failed: {e}"))?;
    let mut app = app::App::new_with_options(session, start_in_player_mode);
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("EventLoop::run_app failed: {e}"))
}

mod table_scene;
pub mod gltf_loader;
