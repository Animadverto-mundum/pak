//! Progress bars (overall + current file) and Ctrl-C interruption handling.

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use indicatif::{MultiProgress, ProgressBar, ProgressState, ProgressStyle};

/// Set to `true` by the Ctrl-C handler. Long running loops and the streaming
/// reader/writer wrappers poll this and abort cleanly when it flips.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Returns `true` once the user has pressed Ctrl-C.
pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

/// Installs the process-wide Ctrl-C handler. Safe to call once at startup.
pub fn install_interrupt_handler() {
    let _ = ctrlc::set_handler(|| {
        INTERRUPTED.store(true, Ordering::SeqCst);
    });
}

/// Returns an error if the operation was cancelled. We deliberately avoid
/// [`io::ErrorKind::Interrupted`] because `io::copy` silently retries on it.
fn bail_if_interrupted() -> io::Result<()> {
    if interrupted() {
        Err(io::Error::new(io::ErrorKind::Other, "cancelled by user"))
    } else {
        Ok(())
    }
}

// `smoothed_eta` and `smoothed_rate` are custom keys (see `Progress::new`) that
// derive the ETA and throughput from a 5-second sliding window rather than from
// the whole-run average, so they react quickly when the speed changes.
const OVERALL_TEMPLATE: &str =
    "{prefix:<8} {bar:30.green/dim} {percent:>3}% {bytes}/{total_bytes} [{elapsed_precise}<{smoothed_eta}, {smoothed_rate}]";
const FILE_TEMPLATE: &str =
    "{prefix:<8} {bar:30.cyan/dim} {percent:>3}% {bytes}/{total_bytes} {wide_msg}";

/// Length of the moving-average window used for the displayed speed and ETA.
const RATE_WINDOW: Duration = Duration::from_secs(5);

/// A pair of progress bars: one tracking the whole job, one tracking the file
/// currently being processed.
pub struct Progress {
    multi: MultiProgress,
    overall: ProgressBar,
    file: ProgressBar,
}

impl Progress {
    /// Creates the bars. `total` is the best known size of the whole job.
    pub fn new(total: u64) -> Self {
        let multi = MultiProgress::new();

        // One estimator shared by both custom keys. It samples the overall
        // position each time the bar is rendered (~10x/second via the steady
        // tick) and keeps only the last `RATE_WINDOW` of samples.
        let estimator = Arc::new(Mutex::new(RateEstimator::new(RATE_WINDOW)));
        let est_for_rate = Arc::clone(&estimator);
        let est_for_eta = Arc::clone(&estimator);

        let overall = multi.add(ProgressBar::new(total));
        overall.set_style(
            ProgressStyle::with_template(OVERALL_TEMPLATE)
                .unwrap()
                .progress_chars("=> ")
                .with_key(
                    "smoothed_rate",
                    move |state: &ProgressState, w: &mut dyn fmt::Write| {
                        let mut est = est_for_rate.lock().unwrap();
                        est.observe(state.pos(), Instant::now());
                        let _ = write!(w, "{}", format_rate(est.rate()));
                    },
                )
                .with_key(
                    "smoothed_eta",
                    move |state: &ProgressState, w: &mut dyn fmt::Write| {
                        let mut est = est_for_eta.lock().unwrap();
                        est.observe(state.pos(), Instant::now());
                        let eta = est.eta(state.pos(), state.len().unwrap_or(0));
                        let _ = write!(w, "{}", format_eta(eta));
                    },
                ),
        );
        overall.set_prefix("Overall");

        let file = multi.add(ProgressBar::new(0));
        file.set_style(
            ProgressStyle::with_template(FILE_TEMPLATE)
                .unwrap()
                .progress_chars("=> "),
        );
        file.set_prefix("File");

        overall.enable_steady_tick(Duration::from_millis(100));
        file.enable_steady_tick(Duration::from_millis(100));

        Self {
            multi,
            overall,
            file,
        }
    }

    /// Adjusts the overall total once it becomes known (e.g. after reading an
    /// archive's central directory).
    pub fn set_overall_total(&self, total: u64) {
        self.overall.set_length(total);
    }

    /// Begins tracking a new file: resets the file bar and shows its name.
    pub fn start_file(&self, name: &str, size: u64) {
        self.file.set_length(size);
        self.file.set_position(0);
        self.file.set_message(name.to_string());
    }

    /// A clone of the overall bar (cheap; bars are reference counted).
    pub fn overall_bar(&self) -> ProgressBar {
        self.overall.clone()
    }

    /// A clone of the current-file bar.
    pub fn file_bar(&self) -> ProgressBar {
        self.file.clone()
    }

    /// Prints a line above the bars without corrupting them.
    pub fn println(&self, msg: impl AsRef<str>) {
        let _ = self.multi.println(msg.as_ref());
    }

    /// Clears both bars from the terminal.
    pub fn finish_and_clear(&self) {
        self.file.finish_and_clear();
        self.overall.finish_and_clear();
    }
}

/// Wraps a reader, advancing one or more progress bars as bytes flow through
/// and aborting promptly on Ctrl-C.
pub struct CountingReader<R> {
    inner: R,
    bars: Vec<ProgressBar>,
}

impl<R: Read> CountingReader<R> {
    pub fn new(inner: R, bars: Vec<ProgressBar>) -> Self {
        Self { inner, bars }
    }
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        bail_if_interrupted()?;
        let n = self.inner.read(buf)?;
        for bar in &self.bars {
            bar.inc(n as u64);
        }
        Ok(n)
    }
}

/// Wraps a writer, advancing one or more progress bars as bytes are written and
/// aborting promptly on Ctrl-C.
pub struct CountingWriter<W> {
    inner: W,
    bars: Vec<ProgressBar>,
}

impl<W: Write> CountingWriter<W> {
    pub fn new(inner: W, bars: Vec<ProgressBar>) -> Self {
        Self { inner, bars }
    }
}

impl<W: Write> Write for CountingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        bail_if_interrupted()?;
        let n = self.inner.write(buf)?;
        for bar in &self.bars {
            bar.inc(n as u64);
        }
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// A throughput estimator over a fixed time window.
///
/// It keeps `(timestamp, position)` samples for the last `window` and reports
/// the rate as `(latest_pos - oldest_pos) / (latest_time - oldest_time)`. The
/// ETA is then simply `remaining / rate`, so both numbers reflect the recent
/// speed instead of the whole-run average.
struct RateEstimator {
    samples: VecDeque<(Instant, u64)>,
    window: Duration,
}

impl RateEstimator {
    fn new(window: Duration) -> Self {
        Self {
            samples: VecDeque::new(),
            window,
        }
    }

    /// Records the current position. Calls within the same render frame (under
    /// 1ms apart) are coalesced so two template keys can both observe cheaply.
    fn observe(&mut self, pos: u64, now: Instant) {
        if let Some(&(last, _)) = self.samples.back() {
            if now.duration_since(last) < Duration::from_millis(1) {
                return;
            }
        }
        self.samples.push_back((now, pos));
        while self.samples.len() > 1 {
            let (oldest, _) = self.samples[0];
            if now.duration_since(oldest) > self.window {
                self.samples.pop_front();
            } else {
                break;
            }
        }
    }

    /// Bytes per second across the retained window (0 until two samples exist).
    fn rate(&self) -> f64 {
        if self.samples.len() < 2 {
            return 0.0;
        }
        let (t0, p0) = *self.samples.front().unwrap();
        let (t1, p1) = *self.samples.back().unwrap();
        let dt = t1.duration_since(t0).as_secs_f64();
        if dt <= 0.0 {
            0.0
        } else {
            p1.saturating_sub(p0) as f64 / dt
        }
    }

    /// Estimated time to completion from the windowed rate.
    fn eta(&self, pos: u64, len: u64) -> Option<Duration> {
        if len == 0 {
            return None;
        }
        if pos >= len {
            return Some(Duration::ZERO);
        }
        let rate = self.rate();
        if rate <= 0.0 {
            return None;
        }
        Some(Duration::from_secs_f64((len - pos) as f64 / rate))
    }
}

/// Formats a byte/second rate using binary units, e.g. `24.08 MiB/s`.
fn format_rate(bytes_per_sec: f64) -> String {
    const UNITS: &[&str] = &["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes_per_sec <= 0.0 {
        return "0 B/s".to_string();
    }
    let mut value = bytes_per_sec;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value:.0} {}/s", UNITS[unit])
    } else {
        format!("{value:.2} {}/s", UNITS[unit])
    }
}

/// Formats an ETA as `HH:MM:SS`, or `--:--:--` when it is not yet known.
fn format_eta(eta: Option<Duration>) -> String {
    match eta {
        Some(d) => {
            let secs = d.as_secs();
            format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
        }
        None => "--:--:--".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_uses_only_the_recent_window() {
        let base = Instant::now();
        let mut est = RateEstimator::new(Duration::from_secs(5));

        // 100 B/s for the first few seconds.
        est.observe(0, base);
        est.observe(100, base + Duration::from_secs(1));
        est.observe(200, base + Duration::from_secs(2));
        est.observe(300, base + Duration::from_secs(3));
        assert!((est.rate() - 100.0).abs() < 1.0, "rate was {}", est.rate());

        // Jump ahead: at t=8s only the samples from t>=3s remain in the 5s
        // window, so the rate reflects the recent burst, not the slow start.
        est.observe(1000, base + Duration::from_secs(8));
        // window now holds (t=3s, 300) .. (t=8s, 1000) -> 700 over 5s = 140 B/s
        assert!((est.rate() - 140.0).abs() < 1.0, "rate was {}", est.rate());
    }

    #[test]
    fn eta_divides_remaining_by_windowed_rate() {
        let base = Instant::now();
        let mut est = RateEstimator::new(Duration::from_secs(5));
        est.observe(0, base);
        est.observe(100, base + Duration::from_secs(1));
        // 100 B/s, 900 bytes left -> ~9 seconds.
        let eta = est.eta(100, 1000).unwrap();
        assert!((eta.as_secs_f64() - 9.0).abs() < 0.2, "eta was {eta:?}");
    }

    #[test]
    fn eta_unknown_before_two_samples() {
        let est = RateEstimator::new(Duration::from_secs(5));
        assert!(est.eta(0, 1000).is_none());
        assert_eq!(format_eta(None), "--:--:--");
    }

    #[test]
    fn rate_formatting() {
        assert_eq!(format_rate(0.0), "0 B/s");
        assert_eq!(format_rate(512.0), "512 B/s");
        assert_eq!(format_rate(1024.0), "1.00 KiB/s");
        assert_eq!(format_rate(25_245_516.8), "24.08 MiB/s");
    }
}
