//! The on/off switch of a thread that only has work while something is turned on.
//! Off, the thread sleeps until someone turns it on, instead of waking up every
//! so often to look.

use std::sync::{Arc, Condvar, Mutex, PoisonError};

#[derive(Clone, Default)]
pub struct Switch(Arc<(Mutex<bool>, Condvar)>);

impl Switch {
    pub fn set(&self, on: bool) {
        let (state, changed) = &*self.0;
        let before = std::mem::replace(&mut *state.lock().unwrap_or_else(PoisonError::into_inner), on);
        if before != on {
            changed.notify_all();
        }
    }

    pub fn is_on(&self) -> bool {
        *self.0 .0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sleeps until it is on (or off, with `false`).
    pub fn wait_until(&self, on: bool) {
        let (state, changed) = &*self.0;
        let state = state.lock().unwrap_or_else(PoisonError::into_inner);
        drop(changed.wait_while(state, |now| *now != on));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn a_thread_sleeps_until_it_is_turned_on() {
        let switch = Switch::default();
        let (tx, rx) = mpsc::channel();
        let inside = switch.clone();
        let thread = std::thread::spawn(move || {
            inside.wait_until(true);
            tx.send("on").unwrap();
            inside.wait_until(false);
            tx.send("off").unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err(), "off: it waits");
        switch.set(true);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok("on"));
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        switch.set(false);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok("off"));
        thread.join().unwrap();
        // Already in that state: it doesn't wait.
        switch.wait_until(false);
        assert!(!switch.is_on());
    }
}
