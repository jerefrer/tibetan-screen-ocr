//! When to stop waiting for a snip on Windows. The snipping overlay gives no answer to the app that opened
//! it: the selection simply lands on the clipboard. So the app watches the clipboard's sequence number for a
//! new image, and the overlay's process for its end (the user pressed Esc or clicked away).

use std::time::Duration;

/// How long to wait in all: a selection never takes this long, and a cancel the app could not see ends here.
pub const TIMEOUT: Duration = Duration::from_secs(120);
/// How long the clipboard may lag behind the overlay closing before the snip counts as cancelled.
pub const GRACE: Duration = Duration::from_millis(1500);

/// What one look at the system found.
#[derive(Debug, Clone, Copy)]
pub struct Observation {
    /// The clipboard changed since the overlay was opened, and now holds an image.
    pub new_image: bool,
    /// An overlay process the app started is running.
    pub overlay_running: bool,
    /// Time since the overlay was opened.
    pub elapsed: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Wait,
    TakeImage,
    Cancelled,
    TimedOut,
}

/// Decides, look after look, whether the snip has ended.
#[derive(Debug, Default)]
pub struct SnipWatch {
    overlay_seen: bool,
    /// When the overlay was last seen gone after having run.
    gone_since: Option<Duration>,
}

impl SnipWatch {
    pub fn next(&mut self, seen: Observation) -> Next {
        if seen.new_image {
            return Next::TakeImage;
        }
        if seen.overlay_running {
            self.overlay_seen = true;
            self.gone_since = None;
        } else if self.overlay_seen {
            let since = *self.gone_since.get_or_insert(seen.elapsed);
            if seen.elapsed - since >= GRACE {
                return Next::Cancelled;
            }
        }
        if seen.elapsed >= TIMEOUT {
            Next::TimedOut
        } else {
            Next::Wait
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(new_image: bool, overlay_running: bool, millis: u64) -> Observation {
        Observation {
            new_image,
            overlay_running,
            elapsed: Duration::from_millis(millis),
        }
    }

    #[test]
    fn should_take_the_image_when_a_new_one_reaches_the_clipboard() {
        let mut watch = SnipWatch::default();
        assert_eq!(watch.next(look(false, true, 100)), Next::Wait);
        assert_eq!(watch.next(look(true, true, 200)), Next::TakeImage);
    }

    #[test]
    fn should_take_the_image_when_it_arrives_just_after_the_overlay_closes() {
        let mut watch = SnipWatch::default();
        watch.next(look(false, true, 100));
        assert_eq!(watch.next(look(false, false, 200)), Next::Wait);
        assert_eq!(watch.next(look(true, false, 900)), Next::TakeImage);
    }

    #[test]
    fn should_report_cancelled_when_overlay_closed_without_an_image() {
        let mut watch = SnipWatch::default();
        watch.next(look(false, true, 100));
        assert_eq!(watch.next(look(false, false, 200)), Next::Wait);
        assert_eq!(watch.next(look(false, false, 1600)), Next::Wait);
        assert_eq!(watch.next(look(false, false, 1700)), Next::Cancelled);
    }

    #[test]
    fn should_keep_waiting_when_overlay_comes_back_within_the_grace() {
        let mut watch = SnipWatch::default();
        watch.next(look(false, true, 100));
        watch.next(look(false, false, 200));
        watch.next(look(false, true, 1000));
        assert_eq!(watch.next(look(false, false, 2000)), Next::Wait);
        assert_eq!(watch.next(look(false, false, 3400)), Next::Wait);
        assert_eq!(watch.next(look(false, false, 3500)), Next::Cancelled);
    }

    #[test]
    fn should_wait_until_the_timeout_when_overlay_is_never_seen() {
        let mut watch = SnipWatch::default();
        assert_eq!(watch.next(look(false, false, 5_000)), Next::Wait);
        assert_eq!(watch.next(look(false, false, 119_900)), Next::Wait);
        assert_eq!(watch.next(look(false, false, 120_000)), Next::TimedOut);
    }
}
