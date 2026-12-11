//! A trace of what the program does, written to the console (stderr) of a debug build, or of any
//! build started with the environment variable `TELCO_LOG` set. It never contains passwords.

use std::fmt::Arguments;
use std::sync::OnceLock;
use std::time::Instant;

static START: OnceLock<Instant> = OnceLock::new();
static ENABLED: OnceLock<bool> = OnceLock::new();

fn enabled() -> bool {
    *ENABLED.get_or_init(|| cfg!(debug_assertions) || std::env::var_os("TELCO_LOG").is_some())
}

/// Writes one line, prefixed with the seconds since the first line.
pub fn write(line: Arguments) {
    if enabled() {
        let seconds = START.get_or_init(Instant::now).elapsed().as_secs_f32();
        eprintln!("[{seconds:8.3}s] {line}");
    }
}

/// `trace!("ping {ip}")`: a line in the console trace.
#[macro_export]
macro_rules! trace {
    ($($arg:tt)*) => {
        $crate::log::write(format_args!($($arg)*))
    };
}
