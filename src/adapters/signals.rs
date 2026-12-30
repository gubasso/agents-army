//! The signals that this process ignores since its own start.
//!
//! A program inherits each ignored signal, and no caught one. So a signal that the
//! service catches has its default action again in each program that it starts.

use std::fs;
use std::io;

use tokio::signal::unix::{SignalKind, signal};

/// The standard library gives this one its default action in each program.
const PIPE: i32 = 13;

/// A process cannot catch the first two. The other three tell a fault of the program
/// itself, and only a signal of another process makes them wait for a handler.
const NEVER: [i32; 5] = [9, 19, 4, 8, 11];

/// Catch each signal that this process ignores, and do nothing with it. It needs a
/// runtime.
pub fn catch_the_ignored() -> io::Result<()> {
    for number in ignored(&fs::read_to_string("/proc/self/status")?) {
        if number != PIPE && !NEVER.contains(&number) {
            // The handler stays also after the end of its listener.
            drop(signal(SignalKind::from_raw(number))?);
        }
    }
    Ok(())
}

/// The numbers in the line `SigIgn`, which has one bit for each signal.
fn ignored(status: &str) -> Vec<i32> {
    let bits = status.lines().find_map(|line| line.strip_prefix("SigIgn:"));
    let bits = bits.and_then(|bits| u64::from_str_radix(bits.trim(), 16).ok());
    let bits = bits.unwrap_or(0);
    (1..=64)
        .filter(|number| bits >> (number - 1) & 1 == 1)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES scripts:script-environment-is-stated
    #[test]
    fn each_bit_is_one_signal() {
        let status = "SigBlk:\t0000000000000001\nSigIgn:\t8000000000001007\n";
        assert_eq!(ignored(status), [1, 2, 3, 13, 64]);
        assert_eq!(ignored("SigIgn:\t0000000000000000\n"), [] as [i32; 0]);
        assert_eq!(ignored(""), [] as [i32; 0]);
    }
}
