//! The attach menu and sending files.

use std::path::PathBuf;

use gpui_kit::{App, Pixels, Point, Window};

pub fn menu(_chat: [u8; 16], _at: Point<Pixels>, _window: &mut Window, _cx: &mut App) {}

pub fn send_files(_chat: [u8; 16], _paths: Vec<PathBuf>, _window: &mut Window, _cx: &mut App) {}
