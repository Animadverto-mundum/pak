//! Progress bars (overall + current file) and Ctrl-C interruption handling.

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use indicatif::{MultiProgress, ProgressBar, ProgressStyle};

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

const OVERALL_TEMPLATE: &str =
    "{prefix:<8} {bar:30.green/dim} {percent:>3}% {bytes}/{total_bytes} [{elapsed_precise}<{eta_precise}, {binary_bytes_per_sec}]";
const FILE_TEMPLATE: &str =
    "{prefix:<8} {bar:30.cyan/dim} {percent:>3}% {bytes}/{total_bytes} {wide_msg}";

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

        let overall = multi.add(ProgressBar::new(total));
        overall.set_style(
            ProgressStyle::with_template(OVERALL_TEMPLATE)
                .unwrap()
                .progress_chars("=> "),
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
