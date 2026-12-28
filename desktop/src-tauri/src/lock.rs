//! Whether an admin has unlocked the app window. Anyone at this computer can open the window,
//! so everything that changes something asks here first (see `guard` in main.rs).

use std::time::{Duration, Instant, SystemTime};

/// Without use for this long, the window locks itself.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// Wrong passwords or codes before each further one costs a wait.
const FREE_TRIES: u32 = 5;
const LONGEST_WAIT: u64 = 15 * 60;

/// Both clocks: the first may stand still while the computer sleeps, the second can be set back.
#[derive(Clone, Copy)]
pub struct Now(Instant, SystemTime);

impl Now {
    pub fn read() -> Self {
        Now(Instant::now(), SystemTime::now())
    }
}

#[derive(Default)]
pub struct Lock {
    /// Whether there is an admin at all. Before the first one, nobody could unlock, so nothing is locked.
    pub has_admin: Option<bool>,
    open: Option<(String, Now)>,
    wrong: u32,
    wait_until: Option<Instant>,
}

impl Lock {
    /// The admin who unlocked the window, unless that was too long ago.
    pub fn admin(&self, now: Now) -> Option<&str> {
        let (name, used) = self.open.as_ref()?;
        let idle = now.0.duration_since(used.0).max(now.1.duration_since(used.1).unwrap_or_default());
        (idle < IDLE).then_some(name.as_str())
    }

    pub fn unlock(&mut self, name: &str, now: Now) {
        self.open = Some((name.to_owned(), now));
        self.wrong = 0;
        self.wait_until = None;
    }

    pub fn lock(&mut self) {
        self.open = None;
    }

    /// Someone is using the window. That can't open it again once the time is over.
    pub fn touch(&mut self, now: Now) {
        if self.admin(now).is_none() {
            self.open = None;
        } else if let Some((_, used)) = self.open.as_mut() {
            *used = now;
        }
    }

    /// Count a wrong password or code.
    pub fn failed(&mut self, now: Now) {
        self.wrong += 1;
        if self.wrong >= FREE_TRIES {
            let seconds = 30u64.saturating_mul(1 << (self.wrong - FREE_TRIES).min(10)).min(LONGEST_WAIT);
            self.wait_until = Some(now.0 + Duration::from_secs(seconds));
        }
    }

    /// Seconds until the next try is allowed.
    pub fn wait(&self, now: Now) -> Option<u64> {
        let left = self.wait_until?.checked_duration_since(now.0)?;
        (!left.is_zero()).then_some(left.as_secs() + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn later(now: Now, seconds: u64) -> Now {
        Now(now.0 + Duration::from_secs(seconds), now.1 + Duration::from_secs(seconds))
    }

    #[test]
    fn locks_after_ten_idle_minutes() {
        let (mut lock, now) = (Lock::default(), Now::read());
        assert_eq!(lock.admin(now), None);
        lock.unlock("owner", now);
        assert_eq!(lock.admin(later(now, 599)), Some("owner"));
        assert_eq!(lock.admin(later(now, 600)), None);
        lock.touch(later(now, 500));
        assert_eq!(lock.admin(later(now, 1099)), Some("owner"));
        lock.touch(later(now, 1200)); // too late
        assert_eq!(lock.admin(later(now, 1200)), None);
        assert_eq!(lock.admin(now), None);
    }

    #[test]
    fn locks_after_sleep_and_by_hand() {
        let (mut lock, now) = (Lock::default(), Now::read());
        lock.unlock("owner", now);
        assert_eq!(lock.admin(Now(now.0, now.1 + Duration::from_secs(3600))), None);
        assert_eq!(lock.admin(Now(now.0 + Duration::from_secs(3600), now.1 - Duration::from_secs(60))), None);
        lock.lock();
        assert_eq!(lock.admin(now), None);
    }

    #[test]
    fn wrong_tries_cost_time() {
        let (mut lock, now) = (Lock::default(), Now::read());
        (0..4).for_each(|_| lock.failed(now));
        assert_eq!(lock.wait(now), None);
        lock.failed(now);
        assert_eq!(lock.wait(now), Some(31));
        assert_eq!(lock.wait(later(now, 30)), None);
        (0..100).for_each(|_| lock.failed(now));
        assert_eq!(lock.wait(now), Some(LONGEST_WAIT + 1));
        lock.unlock("owner", now);
        assert_eq!(lock.wait(now), None);
    }
}
