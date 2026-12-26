//! In a browser: whether the game wants the mouse, told to the page (`bytefieldMouse.wanted`, web/mouse.js), which asks
//! the browser for it at the next click or key; the request made at a spawn is refused when the player's last click is
//! seconds old, and the view then turned only until the hidden pointer met the screen's edge. When the browser takes the
//! mouse back (Esc, which it keeps to itself, or the window left), the page says so (`lost`) and it is an Esc here.

use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use wasm_bindgen::JsValue;

pub struct PageMousePlugin;

impl Plugin for PageMousePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, lost.after(InputSystems)).add_systems(PostUpdate, wanted);
    }
}

fn page() -> Option<JsValue> {
    js_sys::Reflect::get(&js_sys::global(), &"bytefieldMouse".into()).ok().filter(|m| m.is_object())
}

/// (before the window's own request or release, in `Last`)
fn wanted(cursor: Query<&CursorOptions>, mut told: Local<Option<bool>>) {
    let w = cursor.single().is_ok_and(|c| c.grab_mode != CursorGrabMode::None);
    if *told != Some(w)
        && let Some(m) = page()
    {
        let _ = js_sys::Reflect::set(&m, &"wanted".into(), &w.into());
        *told = Some(w);
    }
}

fn lost(mut keys: ResMut<ButtonInput<KeyCode>>, mut pressed: Local<bool>) {
    if std::mem::take(&mut *pressed) {
        keys.release(KeyCode::Escape);
    }
    let Some(m) = page() else { return };
    if js_sys::Reflect::get(&m, &"lost".into()).is_ok_and(|l| l.is_truthy()) {
        let _ = js_sys::Reflect::set(&m, &"lost".into(), &false.into());
        keys.press(KeyCode::Escape);
        *pressed = true;
    }
}
