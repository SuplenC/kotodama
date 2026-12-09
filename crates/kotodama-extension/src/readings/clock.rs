//! The time [`HOLD`](super::HOLD) is measured in: time since boot, suspend
//! included, and an alarm on it.
//!
//! `Instant` and a condvar's timeout follow `CLOCK_MONOTONIC`, which stops
//! while the machine is suspended: a result kept five minutes before an
//! eight-hour suspend would still be held for five minutes after it.
//! `CLOCK_BOOTTIME` runs on through a suspend, and a timer on it that came due
//! during one rings as the machine resumes.
//!
//! # Owns
//!
//! - [`Clock`] and [`Alarm`], and [`Boottime`], which reads `CLOCK_BOOTTIME` and rings a timerfd on
//!   it. Other targets have no such clock and measure in `Instant`'s time.
//!
//! # Not here
//!
//! - What is held and when it is forgotten: [`Kept`](super::Kept).

use std::io;
use std::time::Duration;

/// Tells the time the Outcomes are held in.
pub(super) trait Clock: Send + Sync {
    /// The time since an arbitrary start that stays put for the process's
    /// life.
    fn now(&self) -> Duration;

    /// An alarm on this clock, for the thread that forgets the Outcomes.
    fn alarm(&self) -> io::Result<Box<dyn Alarm>>;
}

/// Wakes a thread at a time on its [`Clock`].
pub(super) trait Alarm: Send + Sync {
    /// Rings at `at`, or never with `None`, in place of what was set before.
    /// A time already passed rings at once.
    fn set(&self, at: Option<Duration>);

    /// Blocks until the alarm rings, which spends it.
    ///
    /// # Errors
    ///
    /// The alarm can't be waited on.
    fn sleep(&self) -> io::Result<()>;
}

/// The time since boot, suspend included.
#[derive(Debug, Default)]
pub(super) struct Boottime {
    #[cfg(not(target_os = "linux"))]
    fallback: fallback::Clock,
}

#[cfg(target_os = "linux")]
impl Clock for Boottime {
    fn now(&self) -> Duration {
        let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `now` is a timespec the call may write.
        let read = unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &raw mut now) };
        if read != 0 {
            // Linux has had `CLOCK_BOOTTIME` since 2.6.39. Were it unreadable, the
            // latest time there is makes every Outcome due, which forgets them
            // rather than holding them for longer than they may be.
            return Duration::MAX;
        }
        duration(now).unwrap_or(Duration::MAX)
    }

    fn alarm(&self) -> io::Result<Box<dyn Alarm>> {
        Ok(Box::new(linux::Timer::new()?))
    }
}

#[cfg(not(target_os = "linux"))]
impl Clock for Boottime {
    fn now(&self) -> Duration {
        self.fallback.now()
    }

    fn alarm(&self) -> io::Result<Box<dyn Alarm>> {
        Ok(Box::new(self.fallback.alarm()))
    }
}

#[cfg(target_os = "linux")]
fn duration(time: libc::timespec) -> Option<Duration> {
    Some(Duration::new(
        u64::try_from(time.tv_sec).ok()?,
        u32::try_from(time.tv_nsec).ok()?,
    ))
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::os::fd::AsRawFd;
    use std::os::fd::FromRawFd;
    use std::os::fd::OwnedFd;
    use std::time::Duration;

    use super::Alarm;

    /// A timerfd on `CLOCK_BOOTTIME`, set to absolute times.
    #[derive(Debug)]
    pub(super) struct Timer(OwnedFd);

    impl Timer {
        pub(super) fn new() -> io::Result<Self> {
            // SAFETY: the call takes no pointers.
            let fd = unsafe { libc::timerfd_create(libc::CLOCK_BOOTTIME, libc::TFD_CLOEXEC) };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `fd` was just opened and nothing else owns it.
            Ok(Timer(unsafe { OwnedFd::from_raw_fd(fd) }))
        }
    }

    impl Alarm for Timer {
        fn set(&self, at: Option<Duration>) {
            // A zero time disarms a timerfd, so a time already passed rings
            // at the first nanosecond after boot instead.
            let at = at.map_or(Duration::ZERO, |at| at.max(Duration::from_nanos(1)));
            let value = libc::timespec {
                tv_sec: libc::time_t::try_from(at.as_secs()).unwrap_or(libc::time_t::MAX),
                tv_nsec: libc::c_long::from(at.subsec_nanos().cast_signed()),
            };
            let setting = libc::itimerspec {
                it_interval: libc::timespec { tv_sec: 0, tv_nsec: 0 },
                it_value: value,
            };
            // SAFETY: `setting` is a valid itimerspec, and a null old value
            // is allowed.
            let set = unsafe {
                libc::timerfd_settime(
                    self.0.as_raw_fd(),
                    libc::TFD_TIMER_ABSTIME,
                    &raw const setting,
                    std::ptr::null_mut(),
                )
            };
            if set != 0 {
                crate::log!(
                    "couldn't set the alarm that forgets kept Outcomes: {}",
                    io::Error::last_os_error()
                );
            }
        }

        fn sleep(&self) -> io::Result<()> {
            let mut rang = [0_u8; 8];
            loop {
                // SAFETY: `rang` is writable for its whole length.
                let read = unsafe { libc::read(self.0.as_raw_fd(), rang.as_mut_ptr().cast(), rang.len()) };
                if read >= 0 {
                    return Ok(());
                }
                let err = io::Error::last_os_error();
                if err.kind() != io::ErrorKind::Interrupted {
                    return Err(err);
                }
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod fallback {
    use std::io;
    use std::sync::Arc;
    use std::sync::Condvar;
    use std::sync::Mutex;
    use std::time::Duration;
    use std::time::Instant;

    use super::Alarm;

    /// `Instant`'s time since the clock was made.
    #[derive(Debug)]
    pub(super) struct Clock {
        start: Instant,
    }

    impl Default for Clock {
        fn default() -> Self {
            Clock { start: Instant::now() }
        }
    }

    impl Clock {
        pub(super) fn now(&self) -> Duration {
            self.start.elapsed()
        }

        pub(super) fn alarm(&self) -> Timer {
            Timer {
                start: self.start,
                at: Arc::default(),
            }
        }
    }

    /// An alarm a condvar's timeout rings.
    #[derive(Debug)]
    pub(super) struct Timer {
        start: Instant,
        at: Arc<(Mutex<Option<Duration>>, Condvar)>,
    }

    impl Alarm for Timer {
        fn set(&self, at: Option<Duration>) {
            let (lock, rung) = &*self.at;
            *lock.lock().expect("alarm mutex poisoned") = at;
            rung.notify_all();
        }

        fn sleep(&self) -> io::Result<()> {
            let (lock, rung) = &*self.at;
            let mut at = lock.lock().expect("alarm mutex poisoned");
            loop {
                let now = self.start.elapsed();
                let due = *at;
                at = match due {
                    Some(due) if now >= due => break,
                    Some(due) => rung.wait_timeout(at, due - now).expect("alarm mutex poisoned").0,
                    None => rung.wait(at).expect("alarm mutex poisoned"),
                };
            }
            *at = None;
            Ok(())
        }
    }
}
