//! Which graphics card a Windows computer reached over Remote Desktop draws with.
//!
//! The window is drawn by the card that drives the main display. In a remote session no card drives one, and the choice
//! then falls to the card that uses the least power: beside a graphics card of its own, the one built into the
//! processor. On a computer with an AMD one that no screen uses, its driver hung seconds after the window opened and
//! took Windows down with it (#144). So a remote session draws with the faster card, which is the one its screens are
//! plugged into. A computer with one card has nothing to choose, and `WGPU_ADAPTER_NAME` and `WGPU_POWER_PREF` still
//! come first.

use rune::App;
use rune::wgpu::PowerPreference;

/// Makes the choice for `app`, and again whenever the computer is locked or unlocked: a session goes from the desk to
/// Remote Desktop and back while the app waits in the tray, and a window opened after that picks its card anew.
pub fn install<S: 'static>(app: App<S>) -> App<S> {
    if !cfg!(windows) {
        return app;
    }
    choose();
    app.on_power(|_, _, _| choose())
}

fn choose() {
    rune::set_gpu_power_preference(preference(imp::remote()));
}

/// At the desk nothing is asked for: the card that drives the display draws, and a laptop's second one stays asleep.
fn preference(remote: bool) -> PowerPreference {
    if remote { PowerPreference::HighPerformance } else { PowerPreference::None }
}

#[cfg(windows)]
mod imp {
    const SM_REMOTESESSION: i32 = 0x1000;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetSystemMetrics(index: i32) -> i32;
    }

    pub fn remote() -> bool {
        // SAFETY: takes a number and gives one.
        unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn remote() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_remote_session_asks_for_the_faster_card() {
        assert_eq!(preference(true), PowerPreference::HighPerformance);
        assert_eq!(preference(false), PowerPreference::None, "the card that drives the display draws");
    }
}
