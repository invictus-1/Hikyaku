//! How the drives answer, and how much is asked of them at once.
//!
//! Some drives freeze for half a minute when many requests come together, USB
//! ones above all. A request that took many seconds is the sign: from then on
//! fewer go out at the same time, and more again when all goes well. Nothing
//! that is read, written or compared changes, only how much of it at once.
use super::*;

/// A request that takes longer than this came from a drive that stalled. Even a
/// slow stick writes a block in less.
const SLOW: Duration = Duration::from_secs(5);
/// So long all must go well before more is asked again. Doubles with every stall.
const CALM: Duration = Duration::from_secs(20);
const CALM_MOST: Duration = Duration::from_secs(300);

pub struct Gauge {
    now: Mutex<Now>,
    wake: Condvar,
    slow: Duration,
    /// A drive for tests. Gets how many requests it has at that moment.
    #[cfg(test)]
    pub(super) made_up: Option<Box<dyn Fn(usize) + Send + Sync>>,
}
struct Now {
    stopped: bool,
    /// Requests that may be out together. None: as many as there are threads.
    limit: Option<usize>,
    /// How many there were when the drive stalled for the first time.
    full: usize,
    /// Requests that are out, with their beginning. `ask` counts apart, as only it is limited.
    out: Vec<Option<Instant>>,
    asked: usize,
    answered: Option<Instant>,
    changed: Option<Instant>,
    /// When it was last made fewer.
    eased: Option<Instant>,
    calm: Duration,
}
impl Default for Gauge {
    fn default() -> Self {
        Self::with(SLOW, CALM)
    }
}
/// A request that is out. Ends in any case, also with an error or a panic.
struct Out<'a> {
    gauge: &'a Gauge,
    place: usize,
    start: Instant,
    limited: bool,
}
impl Drop for Out<'_> {
    fn drop(&mut self) {
        let mut now = self.gauge.now.lock().unwrap();
        let end = Instant::now();
        now.out[self.place] = None;
        now.answered = Some(end);
        if self.limited {
            now.judge(self.start, end, self.gauge.slow);
            now.asked -= 1;
        }
        drop(now);
        self.gauge.wake.notify_all();
    }
}
impl Now {
    fn judge(&mut self, start: Instant, end: Instant, slow: Duration) {
        if end - start >= slow {
            // Those that waited through the same stall count once. One that began
            // later says that it's still too many, also if others were out then.
            if self.eased.is_none_or(|c| start >= c) {
                self.full = self.full.max(self.asked);
                let fewer = (self.asked / 4).max(1);
                self.limit = Some(self.limit.map_or(fewer, |l| l.min(fewer)));
                self.eased = Some(end);
                self.calm = (self.calm * 2).min(CALM_MOST);
            }
            self.changed = Some(end);
        } else if let Some(limit) = self.limit
            && self.changed.is_none_or(|c| end - c >= self.calm)
        {
            self.limit = Some(limit * 2).filter(|l| *l < self.full);
            self.changed = Some(end);
        }
    }
}
impl Gauge {
    pub(super) fn with(slow: Duration, calm: Duration) -> Self {
        Self {
            now: Mutex::new(Now {
                stopped: false,
                limit: None,
                full: 0,
                out: vec![],
                asked: 0,
                answered: None,
                changed: None,
                eased: None,
                calm: calm / 2, // the first stall doubles it
            }),
            wake: Condvar::new(),
            slow,
            #[cfg(test)]
            made_up: None,
        }
    }
    fn begin(&self, mut now: std::sync::MutexGuard<Now>, limited: bool) -> Out<'_> {
        let start = Instant::now();
        let place = match now.out.iter().position(Option::is_none) {
            Some(free) => free,
            None => {
                now.out.push(None);
                now.out.len() - 1
            }
        };
        now.out[place] = Some(start);
        now.asked += usize::from(limited);
        Out {
            gauge: self,
            place,
            start,
            limited,
        }
    }
    /// One request to a drive, when it is its turn. Requests never wait for each
    /// other inside of one. After a stop nothing new goes out.
    pub(super) fn ask<T>(&self, work: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        let mut now = self.now.lock().unwrap();
        while !now.stopped && now.limit.is_some_and(|l| now.asked >= l) {
            now = self.wake.wait(now).unwrap();
        }
        if now.stopped {
            return Err(stopped());
        }
        let _out = self.begin(now, true);
        #[cfg(test)]
        if let Some(drive) = &self.made_up {
            let asked = self.now.lock().unwrap().asked;
            drive(asked);
        }
        work()
    }
    /// Only looks how long it takes. For emptying the drive's memory, which can
    /// take its time.
    pub(super) fn watch<T>(&self, work: impl FnOnce() -> T) -> T {
        let _out = self.begin(self.now.lock().unwrap(), false);
        work()
    }
    pub(super) fn stop(&self) {
        self.now.lock().unwrap().stopped = true;
        self.wake.notify_all();
    }
    /// For how long the drives have been asked without any answer.
    pub fn silence(&self) -> Duration {
        let now = self.now.lock().unwrap();
        let Some(first) = now.out.iter().flatten().min() else {
            return Duration::ZERO;
        };
        now.answered.map_or(*first, |a| a.max(*first)).elapsed()
    }
    /// How many requests may be out together, if that is fewer than usual.
    pub fn eased(&self) -> Option<usize> {
        self.now.lock().unwrap().limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drive that needs `took` seconds for a request that began at `at`.
    fn answer(g: &Gauge, zero: Instant, asked: usize, at: u64, took: u64) -> Option<usize> {
        let mut now = g.now.lock().unwrap();
        now.asked = asked;
        let start = zero + Duration::from_secs(at);
        now.judge(start, start + Duration::from_secs(took), g.slow);
        now.limit
    }
    #[test]
    fn a_stall_asks_for_less_and_calm_for_more_again() {
        let g = Gauge::default();
        let zero = Instant::now();
        assert_eq!(answer(&g, zero, 24, 0, 1), None);
        assert_eq!(answer(&g, zero, 24, 1, 30), Some(6));
        // The others that waited through the same stall change nothing.
        assert_eq!(answer(&g, zero, 23, 1, 31), Some(6));
        assert_eq!(answer(&g, zero, 6, 40, 1), Some(6), "not calm for long enough");
        assert_eq!(answer(&g, zero, 6, 52, 1), Some(12));
        assert_eq!(answer(&g, zero, 12, 60, 1), Some(12));
        assert_eq!(answer(&g, zero, 12, 75, 1), None, "as before the stall");
        // Again, and now it takes twice as long until more is asked.
        assert_eq!(answer(&g, zero, 24, 80, 20), Some(6));
        assert_eq!(answer(&g, zero, 6, 101, 25), Some(1));
        assert_eq!(answer(&g, zero, 1, 130, 7), Some(1), "never fewer than one");
        assert_eq!(answer(&g, zero, 1, 200, 1), Some(1));
        assert_eq!(answer(&g, zero, 1, 300, 1), Some(2));
    }
    #[test]
    fn stalls_that_overlap_all_count() {
        let g = Gauge::default();
        let zero = Instant::now();
        assert_eq!(answer(&g, zero, 16, 0, 10), Some(4));
        assert_eq!(answer(&g, zero, 15, 9, 10), Some(4), "began before");
        // The drive freezes at four, too, and never are all of them back at once.
        assert_eq!(answer(&g, zero, 4, 12, 10), Some(1));
        assert_eq!(answer(&g, zero, 15, 23, 10), Some(1), "never more after a stall");
    }
    #[test]
    fn silence_is_only_while_nothing_answers() {
        let g = Gauge::default();
        assert_eq!(g.silence(), Duration::ZERO);
        g.watch(|| {
            thread::sleep(Duration::from_millis(60));
            assert!(g.silence() >= Duration::from_millis(50));
            g.ask(|| Ok(())).unwrap();
            assert!(g.silence() < Duration::from_millis(50));
        });
        assert_eq!(g.silence(), Duration::ZERO);
    }
    #[test]
    fn after_a_stop_nothing_waits_and_nothing_goes_out() {
        let g = Gauge::default();
        answer(&g, Instant::now(), 1, 0, 30);
        g.now.lock().unwrap().asked = 0;
        thread::scope(|s| {
            let first = g.ask(|| {
                let second = s.spawn(|| g.ask(|| Ok(())));
                thread::sleep(Duration::from_millis(50));
                g.stop();
                Ok(second.join().unwrap())
            });
            assert!(first.unwrap().is_err());
        });
        assert!(g.ask(|| Ok(())).is_err());
    }
}
