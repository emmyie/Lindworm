use lindworm_app::{Controls, KeyCode, MouseButton};
use lindworm_world::Button;

/// The buttons that the player holds down.
pub fn held_buttons(controls: &Controls) -> impl Iterator<Item = Button> {
    let is_held = |button: &Button| match button {
        Button::MouseLeft => controls.button(MouseButton::Left),
        Button::MouseRight => controls.button(MouseButton::Right),
        Button::MouseMiddle => controls.button(MouseButton::Middle),
        button => key_codes(*button).iter().any(|code| controls.key(*code)),
    };
    Button::ALL.iter().copied().filter(is_held)
}

fn key_codes(button: Button) -> &'static [KeyCode] {
    match button {
        Button::Left => &[KeyCode::ArrowLeft],
        Button::Right => &[KeyCode::ArrowRight],
        Button::Up => &[KeyCode::ArrowUp],
        Button::Down => &[KeyCode::ArrowDown],
        Button::W => &[KeyCode::KeyW],
        Button::A => &[KeyCode::KeyA],
        Button::S => &[KeyCode::KeyS],
        Button::D => &[KeyCode::KeyD],
        Button::Q => &[KeyCode::KeyQ],
        Button::E => &[KeyCode::KeyE],
        Button::R => &[KeyCode::KeyR],
        Button::F => &[KeyCode::KeyF],
        Button::G => &[KeyCode::KeyG],
        Button::T => &[KeyCode::KeyT],
        Button::Z => &[KeyCode::KeyZ],
        Button::X => &[KeyCode::KeyX],
        Button::C => &[KeyCode::KeyC],
        Button::V => &[KeyCode::KeyV],
        Button::Space => &[KeyCode::Space],
        Button::Enter => &[KeyCode::Enter, KeyCode::NumpadEnter],
        Button::Shift => &[KeyCode::ShiftLeft, KeyCode::ShiftRight],
        Button::Control => &[KeyCode::ControlLeft, KeyCode::ControlRight],
        Button::Tab => &[KeyCode::Tab],
        Button::Escape => &[KeyCode::Escape],
        Button::Digit1 => &[KeyCode::Digit1],
        Button::Digit2 => &[KeyCode::Digit2],
        Button::Digit3 => &[KeyCode::Digit3],
        Button::Digit4 => &[KeyCode::Digit4],
        Button::Digit5 => &[KeyCode::Digit5],
        Button::MouseLeft | Button::MouseRight | Button::MouseMiddle => &[],
    }
}
