//! The downloads panel's arithmetic: speed and time left from SteamCMD's progress lines, the network's own rate
//! from /proc/net/dev, and the words for them. No terminal here (tui.rs draws), so all of it is tested.

use std::collections::VecDeque;
use std::fs;
use std::time::{Duration, Instant};

/// Seconds of progress the speed is averaged over: SteamCMD prints in bursts, a shorter window jumps.
const WINDOW: Duration = Duration::from_secs(6);
/// Seconds of speed kept for the little graph.
const HISTORY: usize = 60;

/// The speed of one download: bytes done over a sliding window, and a per-second history for the graph.
#[derive(Debug, Default)]
pub struct Speed {
    samples: VecDeque<(Instant, u64)>,
    history: VecDeque<u64>,
    last_second: Option<Instant>,
    peak: u64,
}

impl Speed {
    /// A progress line said `done` bytes of this phase. A phase starting over (verifying after downloading) has
    /// fewer bytes done than before: the window restarts rather than showing a negative speed.
    pub fn sample(&mut self, now: Instant, done: u64) {
        if self.samples.back().is_some_and(|&(_, d)| done < d) {
            self.samples.clear();
        }
        self.samples.push_back((now, done));
        while self.samples.len() > 2 && self.samples.front().is_some_and(|&(t, _)| now.duration_since(t) > WINDOW) {
            self.samples.pop_front();
        }
    }

    /// Another phase than the download: the window is emptied, the speed reads 0.
    pub fn reset(&mut self) {
        self.samples.clear();
    }

    /// Bytes per second over the window; 0 until two samples are apart.
    #[must_use]
    pub fn rate(&self, now: Instant) -> u64 {
        let (Some(&(t0, d0)), Some(&(t1, d1))) = (self.samples.front(), self.samples.back()) else { return 0 };
        // a download that stopped ages out: nothing new for the whole window is 0, not the old speed
        if now.duration_since(t1) > WINDOW {
            return 0;
        }
        let dt = t1.duration_since(t0).as_secs_f64();
        if dt < 0.5 {
            return 0;
        }
        (d1.saturating_sub(d0) as f64 / dt) as u64
    }

    /// Once a second, called by the screen's tick: the graph gets a point.
    pub fn tick(&mut self, now: Instant) {
        if self.last_second.is_some_and(|t| now.duration_since(t) < Duration::from_secs(1)) {
            return;
        }
        self.last_second = Some(now);
        let r = self.rate(now);
        self.peak = self.peak.max(r);
        self.history.push_back(r);
        while self.history.len() > HISTORY {
            self.history.pop_front();
        }
    }

    #[must_use]
    pub fn peak(&self) -> u64 {
        self.peak
    }

    #[must_use]
    pub fn history(&self) -> Vec<u64> {
        self.history.iter().copied().collect()
    }
}

/// Seconds left at `rate`, or None when the speed or the total is unknown.
#[must_use]
pub fn eta(done: u64, total: u64, rate: u64) -> Option<u64> {
    (rate > 0 && total > done).then(|| (total - done) / rate)
}

#[must_use]
pub fn human_rate(bytes_per_second: u64) -> String {
    format!("{}/s", crate::install::human(bytes_per_second))
}

/// 75 -> "1m15s", 3700 -> "1h01m", 12 -> "12s".
#[must_use]
pub fn human_duration(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m{:02}s", seconds / 60, seconds % 60),
        _ => format!("{}h{:02}m", seconds / 3600, seconds % 3600 / 60),
    }
}

/// A row of block characters, one per value, scaled to the largest (or to `floor` when everything is small).
#[must_use]
pub fn sparkline(values: &[u64], width: usize, floor: u64) -> String {
    const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let tail = &values[values.len().saturating_sub(width)..];
    let top = tail.iter().copied().max().unwrap_or(0).max(floor).max(1);
    let mut s: String = std::iter::repeat_n(' ', width - tail.len()).collect();
    for &v in tail {
        let i = usize::try_from(v.saturating_mul(7) / top).unwrap_or(7).min(7);
        s.push(if v == 0 { ' ' } else { BLOCKS[i] });
    }
    s
}

/// A bar `width` cells wide, `percent` full.
#[must_use]
pub fn bar(percent: f32, width: usize) -> String {
    let full = ((percent.clamp(0.0, 100.0) / 100.0) * width as f32).round() as usize;
    format!("{}{}", "█".repeat(full.min(width)), "░".repeat(width - full.min(width)))
}

/// The bytes received on every real network interface, from /proc/net/dev's text (loopback, containers' veths,
/// bridges and docker are not the line to the Steam servers).
#[must_use]
pub fn rx_bytes(proc_net_dev: &str) -> u64 {
    proc_net_dev
        .lines()
        .skip(2)
        .filter_map(|l| {
            let (name, rest) = l.split_once(':')?;
            let name = name.trim();
            if name == "lo" || ["veth", "br-", "docker", "virbr", "tun", "tap"].iter().any(|p| name.starts_with(p)) {
                return None;
            }
            rest.split_whitespace().next()?.parse::<u64>().ok()
        })
        .sum()
}

/// The network's receive rate, sampled by the screen's tick.
#[derive(Debug, Default)]
pub struct Net {
    last: Option<(Instant, u64)>,
    rate: u64,
}

impl Net {
    /// Reads /proc/net/dev at most once a second; the rate since the last reading.
    pub fn tick(&mut self, now: Instant) {
        if self.last.is_some_and(|(t, _)| now.duration_since(t) < Duration::from_secs(1)) {
            return;
        }
        let Ok(text) = fs::read_to_string("/proc/net/dev") else { return };
        let bytes = rx_bytes(&text);
        if let Some((t, b)) = self.last {
            let dt = now.duration_since(t).as_secs_f64();
            if dt > 0.0 {
                self.rate = (bytes.saturating_sub(b) as f64 / dt) as u64;
            }
        }
        self.last = Some((now, bytes));
    }

    #[must_use]
    pub fn rate(&self) -> u64 {
        self.rate
    }
}

/// A download that ended in this session.
#[derive(Debug, Clone)]
pub struct Record {
    pub name: String,
    pub outcome: Result<(), String>,
    pub bytes: u64,
    pub elapsed: Duration,
}

impl Record {
    #[must_use]
    pub fn average(&self) -> u64 {
        self.bytes.checked_div(self.elapsed.as_secs()).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_is_bytes_over_the_window() {
        let t0 = Instant::now();
        let mut s = Speed::default();
        s.sample(t0, 0);
        s.sample(t0 + Duration::from_secs(2), 20_000_000);
        assert_eq!(s.rate(t0 + Duration::from_secs(2)), 10_000_000);
        // a phase starting over does not go negative
        s.sample(t0 + Duration::from_secs(3), 1_000);
        assert_eq!(s.rate(t0 + Duration::from_secs(3)), 0);
        // a download that stopped reads 0
        assert_eq!(s.rate(t0 + Duration::from_secs(30)), 0);
    }

    #[test]
    fn old_samples_leave_the_window() {
        let t0 = Instant::now();
        let mut s = Speed::default();
        s.sample(t0, 0);
        s.sample(t0 + Duration::from_secs(1), 1_000_000_000);
        for i in 2..=20 {
            s.sample(t0 + Duration::from_secs(i), 1_000_000_000 + i * 1_000_000);
        }
        let r = s.rate(t0 + Duration::from_secs(20));
        assert!((900_000..=1_100_000).contains(&r), "{r}");
    }

    #[test]
    fn eta_needs_a_speed() {
        assert_eq!(eta(0, 100, 10), Some(10));
        assert_eq!(eta(0, 100, 0), None);
        assert_eq!(eta(100, 100, 10), None);
    }

    #[test]
    fn words() {
        assert_eq!(human_duration(12), "12s");
        assert_eq!(human_duration(75), "1m15s");
        assert_eq!(human_duration(3700), "1h01m");
        assert_eq!(bar(50.0, 10), "█████░░░░░");
        assert_eq!(bar(150.0, 4), "████");
        assert_eq!(sparkline(&[0, 5, 10], 5, 0).chars().count(), 5);
        assert_eq!(sparkline(&[10], 3, 0), "  █");
    }

    #[test]
    fn network_bytes_skip_loopback_and_containers() {
        let text = "Inter-|   Receive\n face |bytes packets\n    lo: 999 1 0 0 0 0 0 0 0\n wlp2s0: 1000 5 0 0 0 0 0 0 0\n veth1: 777 1 0 0 0 0 0 0 0\n  eth0: 24 1 0 0 0 0 0 0 0\n";
        assert_eq!(rx_bytes(text), 1024);
    }

    #[test]
    fn record_average() {
        let r = Record { name: "x".into(), outcome: Ok(()), bytes: 1000, elapsed: Duration::from_secs(10) };
        assert_eq!(r.average(), 100);
    }
}
