//! Game controllers: turns buttons and sticks into moves on the screen.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::XboxController::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    Play,
    Previous,
    Next,
}

pub struct Pad {
    pub presses: Receiver<Press>,
    #[cfg(feature = "shots")]
    pub fake: Sender<Press>,
    /// -100 to 100: how hard the right stick is pushed up or down.
    pub scroll: Arc<AtomicI32>,
    pub connected: Arc<AtomicBool>,
    /// Only while OneLobby is in front, so a game's buttons don't click things here.
    pub awake: Arc<AtomicBool>,
}

const FIRST: Duration = Duration::from_millis(380);
const AGAIN: Duration = Duration::from_millis(110);

/// What is being held down, to notice new presses and repeat the directions.
#[derive(Default)]
struct Held {
    buttons: u16,
    way: Option<(Press, Instant)>,
}

impl Held {
    fn step(&mut self, buttons: u16, x: i16, y: i16, now: Instant) -> Vec<Press> {
        let mut out = Vec::new();
        let new = buttons & !self.buttons;
        self.buttons = buttons;
        for (flag, press) in [
            (XINPUT_GAMEPAD_A, Press::Select), (XINPUT_GAMEPAD_B, Press::Back), (XINPUT_GAMEPAD_START, Press::Play),
            (XINPUT_GAMEPAD_LEFT_SHOULDER, Press::Previous), (XINPUT_GAMEPAD_RIGHT_SHOULDER, Press::Next),
        ] {
            if new & flag != 0 {
                out.push(press);
            }
        }
        let on = |f: u16| buttons & f != 0;
        // More than halfway, so a worn stick doesn't wander.
        let (sx, sy) = (x as i32, y as i32);
        let far = |v: i32| v.abs() > 18_000;
        let way = if on(XINPUT_GAMEPAD_DPAD_UP) || (sy > 0 && far(sy) && sy.abs() >= sx.abs()) {
            Some(Press::Up)
        } else if on(XINPUT_GAMEPAD_DPAD_DOWN) || (sy < 0 && far(sy) && sy.abs() >= sx.abs()) {
            Some(Press::Down)
        } else if on(XINPUT_GAMEPAD_DPAD_LEFT) || (sx < 0 && far(sx)) {
            Some(Press::Left)
        } else if on(XINPUT_GAMEPAD_DPAD_RIGHT) || (sx > 0 && far(sx)) {
            Some(Press::Right)
        } else {
            None
        };
        self.way = match (way, self.way) {
            (None, _) => None,
            (Some(w), Some((old, next))) if w == old => {
                if now >= next {
                    out.push(w);
                    Some((w, now + AGAIN))
                } else {
                    Some((w, next))
                }
            }
            (Some(w), _) => {
                out.push(w);
                Some((w, now + FIRST))
            }
        };
        out
    }
}

pub fn start(wake: impl Fn() + Send + 'static) -> Pad {
    let (send, presses) = channel();
    let pad = Pad {
        presses,
        #[cfg(feature = "shots")]
        fake: send.clone(),
        scroll: Default::default(),
        connected: Default::default(),
        awake: Default::default(),
    };
    let (scroll, connected, awake) = (pad.scroll.clone(), pad.connected.clone(), pad.awake.clone());
    std::thread::spawn(move || watch(send, scroll, connected, awake, wake));
    pad
}

fn read(slot: u32) -> Option<XINPUT_GAMEPAD> {
    // SAFETY: Windows fills in the whole struct when it answers 0, and zeros are valid before that.
    unsafe {
        let mut s: XINPUT_STATE = std::mem::zeroed();
        (XInputGetState(slot, &mut s) == 0).then_some(s.Gamepad)
    }
}

/// What the first controller holds right now, for playing a game inside OneLobby.
pub fn held() -> Option<crate::maker::Moves> {
    let p = (0..4).find_map(read)?;
    let on = |f: u16| p.wButtons & f != 0;
    let way = |stick: i16, less: u16, more: u16| match (on(less), on(more)) {
        (true, false) => -1.0,
        (false, true) => 1.0,
        _ if stick.unsigned_abs() > 9_000 => stick as f32 / 32_768.0,
        _ => 0.0,
    };
    Some(crate::maker::Moves {
        x: way(p.sThumbLX, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT),
        // A stick counts up as more, the screen counts down as more.
        y: -way(p.sThumbLY, XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_UP),
        jump: on(XINPUT_GAMEPAD_A),
    })
}

fn watch(send: Sender<Press>, scroll: Arc<AtomicI32>, connected: Arc<AtomicBool>, awake: Arc<AtomicBool>, wake: impl Fn()) {
    let mut held = Held::default();
    let mut slot = None;
    loop {
        if !awake.load(Ordering::Relaxed) {
            scroll.store(0, Ordering::Relaxed);
            // Whatever is held when OneLobby comes back in front doesn't count.
            held.buttons = u16::MAX;
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        let Some((n, p)) = slot.and_then(|n| Some((n, read(n)?))).or_else(|| (0..4).find_map(|n| Some((n, read(n)?)))) else {
            slot = None;
            if connected.swap(false, Ordering::Relaxed) {
                scroll.store(0, Ordering::Relaxed);
                wake();
            }
            // Asking for controllers that aren't there is slow, so do it rarely.
            std::thread::sleep(Duration::from_millis(1500));
            continue;
        };
        slot = Some(n);
        if !connected.swap(true, Ordering::Relaxed) {
            wake();
        }
        let y = p.sThumbRY as i32;
        let strength = if y.abs() > XINPUT_GAMEPAD_RIGHT_THUMB_DEADZONE as i32 { y * 100 / 32_767 } else { 0 };
        if scroll.swap(strength, Ordering::Relaxed) != strength || strength != 0 {
            wake();
        }
        for press in held.step(p.wButtons, p.sThumbLX, p.sThumbLY, Instant::now()) {
            if send.send(press).is_err() {
                return;
            }
            wake();
        }
        std::thread::sleep(Duration::from_millis(12));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_count_once_and_directions_repeat() {
        let (mut h, t) = (Held::default(), Instant::now());
        let at = |ms: u64| t + Duration::from_millis(ms);
        assert_eq!(h.step(XINPUT_GAMEPAD_A, 0, 0, at(0)), [Press::Select]);
        assert_eq!(h.step(XINPUT_GAMEPAD_A, 0, 0, at(500)), []);
        assert_eq!(h.step(XINPUT_GAMEPAD_DPAD_DOWN, 0, 0, at(600)), [Press::Down]);
        assert_eq!(h.step(XINPUT_GAMEPAD_DPAD_DOWN, 0, 0, at(700)), []);
        assert_eq!(h.step(XINPUT_GAMEPAD_DPAD_DOWN, 0, 0, at(1000)), [Press::Down]);
        assert_eq!(h.step(XINPUT_GAMEPAD_DPAD_DOWN, 0, 0, at(1050)), []);
        assert_eq!(h.step(0, 0, 0, at(1060)), []);
        assert_eq!(h.step(0, 30_000, 5_000, at(1070)), [Press::Right]);
        assert_eq!(h.step(0, 0, i16::MIN, at(1080)), [Press::Down], "the stick's furthest point");
        assert_eq!(h.step(0, 9_000, -9_000, at(1090)), [], "a worn stick doesn't wander");
    }

    #[test]
    fn asking_windows_for_controllers_works() {
        let _ = (0..4).filter_map(read).count();
    }
}
