//! Console probe: do wheel and pedal axes keep reading while another app has focus?
//!
//! `cargo run -p rso-input --bin input-probe -- [--seconds N]`
//!
//! Prints each device, samples every 10 ms, and ends with a summary grouped by the title of the
//! foreground window. The window title is the only thing recorded about other processes.

use std::collections::BTreeMap;
use std::io::{IsTerminal, Write};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use rso_core::{DeviceId, DeviceInfo, RawSnapshot, Reading};
use rso_input::{DirectInputBackend, InputBackend};

const SAMPLE_EVERY: Duration = Duration::from_millis(10);
const REDRAW_EVERY: Duration = Duration::from_millis(100);
const DEFAULT_SECONDS: u64 = 30;
const LIVE_LINE_WIDTH: usize = 110;

/// One poll of every device, with the foreground window at that moment.
struct Sample {
    title: String,
    snapshot: RawSnapshot,
}

#[derive(Debug, PartialEq, Eq)]
struct TitleSummary {
    title: String,
    samples: usize,
    /// Device reads that came back `Unavailable`, one per device per sample.
    failed_reads: usize,
    /// Distinct failure details with how often each happened.
    failures: BTreeMap<String, usize>,
    /// Per device and axis label, in the order first seen.
    axes: Vec<AxisRange>,
}

#[derive(Debug, PartialEq, Eq)]
struct AxisRange {
    device: DeviceId,
    axis: &'static str,
    lowest: i32,
    highest: i32,
}

impl AxisRange {
    fn moved(&self) -> bool {
        self.lowest != self.highest
    }
}

/// Groups samples by foreground title, in the order each title first appeared.
fn summarize(samples: &[Sample]) -> Vec<TitleSummary> {
    let mut out: Vec<TitleSummary> = Vec::new();
    for sample in samples {
        let at = match out.iter().position(|s| s.title == sample.title) {
            Some(at) => at,
            None => {
                out.push(TitleSummary {
                    title: sample.title.clone(),
                    samples: 0,
                    failed_reads: 0,
                    failures: BTreeMap::new(),
                    axes: Vec::new(),
                });
                out.len() - 1
            }
        };
        let summary = &mut out[at];
        summary.samples += 1;
        for device in &sample.snapshot.devices {
            match &device.reading {
                Reading::Unavailable { detail } => {
                    summary.failed_reads += 1;
                    *summary.failures.entry(detail.clone()).or_insert(0) += 1;
                }
                Reading::Live(values) => {
                    for value in values {
                        let label = value.axis.label();
                        match summary
                            .axes
                            .iter_mut()
                            .find(|a| a.device == device.device && a.axis == label)
                        {
                            Some(range) => {
                                range.lowest = range.lowest.min(value.raw);
                                range.highest = range.highest.max(value.raw);
                            }
                            None => summary.axes.push(AxisRange {
                                device: device.device.clone(),
                                axis: label,
                                lowest: value.raw,
                                highest: value.raw,
                            }),
                        }
                    }
                }
            }
        }
    }
    out
}

fn print_summary(summaries: &[TitleSummary], devices: &[DeviceInfo]) {
    println!("\nSummary by foreground window");
    println!("============================");
    for summary in summaries {
        println!("\nForeground: {}", summary.title);
        println!(
            "  samples: {}   failed reads: {}",
            summary.samples, summary.failed_reads
        );
        for (detail, count) in &summary.failures {
            println!("    {count} x {detail}");
        }
        for device in devices {
            let ranges: Vec<&AxisRange> = summary
                .axes
                .iter()
                .filter(|a| a.device == device.id)
                .collect();
            if ranges.is_empty() {
                continue;
            }
            println!("  {}", device.name);
            for range in ranges {
                println!(
                    "    {:<8} lowest {:>7}  highest {:>7}  {}",
                    range.axis,
                    range.lowest,
                    range.highest,
                    if range.moved() { "moved" } else { "constant" }
                );
            }
        }
    }
}

fn print_devices(devices: &[DeviceInfo]) {
    println!("Found {} game controller(s):", devices.len());
    for (n, device) in devices.iter().enumerate() {
        println!("  [{}] {}", n + 1, device.name);
        println!("      id: {}", device.id.as_str());
        if device.axes.is_empty() {
            println!("      axes: none");
        }
        for axis in &device.axes {
            println!(
                "      {:<8} \"{}\"  range {}..{}",
                axis.axis.label(),
                axis.name,
                axis.min,
                axis.max
            );
        }
    }
}

/// One line for the live view: device name, then each axis as label and percent.
fn live_line(device: &DeviceInfo, reading: &Reading) -> String {
    let name: String = device.name.chars().take(24).collect();
    let body = match reading {
        Reading::Unavailable { detail } => format!("UNAVAILABLE {detail}"),
        Reading::Live(values) => values
            .iter()
            .map(|v| {
                let percent = device
                    .axes
                    .iter()
                    .find(|a| a.axis == v.axis)
                    .map_or(0.0, |a| a.fraction(v.raw).get() * 100.0);
                format!("{} {:>3.0}%", v.axis.label(), percent)
            })
            .collect::<Vec<_>>()
            .join("  "),
    };
    let line = format!("{name:<24}  {body}");
    line.chars().take(LIVE_LINE_WIDTH).collect()
}

/// Every line is cut to `width`, because a line that wraps breaks the cursor-up redraw.
fn draw_live(out: &mut impl Write, redraw: bool, width: usize, title: &str, lines: &[String]) {
    let height = lines.len() + 1;
    if redraw {
        let _ = write!(out, "\x1b[{height}A");
    }
    let title_line = format!("Foreground: {title}");
    for line in std::iter::once(&title_line).chain(lines) {
        let fitted: String = line.chars().take(width).collect();
        let _ = writeln!(out, "\x1b[2K{fitted}");
    }
    let _ = out.flush();
}

fn parse_seconds(args: &[String]) -> Result<u64, String> {
    let mut seconds = DEFAULT_SECONDS;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let value = if arg == "--seconds" {
            args.next()
                .ok_or_else(|| "--seconds needs a number".to_string())?
                .as_str()
        } else if let Some(value) = arg.strip_prefix("--seconds=") {
            value
        } else {
            return Err(format!("unknown argument {arg}"));
        };
        seconds = value
            .parse()
            .map_err(|_| format!("--seconds expects a whole number, got {value}"))?;
    }
    Ok(seconds)
}

/// Probe-only Win32: the console's escape-code support and the foreground window title.
mod win {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Console::{
        GetConsoleMode, GetConsoleScreenBufferInfo, GetStdHandle, SetConsoleMode,
        CONSOLE_SCREEN_BUFFER_INFO, ENABLE_VIRTUAL_TERMINAL_PROCESSING, STD_OUTPUT_HANDLE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};

    /// Returns false if the console cannot interpret cursor movement codes.
    pub fn enable_ansi() -> bool {
        unsafe {
            let Ok(handle) = GetStdHandle(STD_OUTPUT_HANDLE) else {
                return false;
            };
            let mut mode = Default::default();
            if GetConsoleMode(handle, &mut mode).is_err() {
                return false;
            }
            SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING).is_ok()
        }
    }

    /// Visible columns of the console window, if stdout is a console.
    pub fn console_width() -> Option<usize> {
        let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
        unsafe {
            let handle = GetStdHandle(STD_OUTPUT_HANDLE).ok()?;
            GetConsoleScreenBufferInfo(handle, &mut info).ok()?;
        }
        usize::try_from(info.srWindow.Right - info.srWindow.Left + 1).ok()
    }

    pub fn foreground_title() -> String {
        let hwnd: HWND = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return "(no foreground window)".to_string();
        }
        let mut buffer = [0u16; 256];
        let len = unsafe { GetWindowTextW(hwnd, &mut buffer) };
        let len = usize::try_from(len).unwrap_or(0).min(buffer.len());
        if len == 0 {
            "(untitled window)".to_string()
        } else {
            String::from_utf16_lossy(&buffer[..len])
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let seconds = match parse_seconds(&args) {
        Ok(seconds) => seconds,
        Err(message) => {
            eprintln!("{message}\nusage: input-probe [--seconds N]");
            return ExitCode::from(2);
        }
    };

    let mut backend = match DirectInputBackend::open() {
        Ok(backend) => backend,
        Err(e) => {
            eprintln!("Could not open DirectInput: {e}");
            return ExitCode::FAILURE;
        }
    };
    let devices = backend.devices();
    print_devices(&devices);
    if devices.is_empty() {
        println!("\nNo game controllers are attached, so there is nothing to sample.");
        return ExitCode::SUCCESS;
    }

    let live = std::io::stdout().is_terminal() && win::enable_ansi();
    println!(
        "\nSampling every {} ms for {seconds} s. Click into the game and move the pedals.\n",
        SAMPLE_EVERY.as_millis()
    );

    let mut samples: Vec<Sample> = Vec::new();
    let started = Instant::now();
    let deadline = started + Duration::from_secs(seconds);
    let mut next_sample = started;
    let mut next_redraw = started;
    let mut drawn = false;
    let mut stdout = std::io::stdout();
    while Instant::now() < deadline {
        let snapshot = backend.poll();
        let title = win::foreground_title();
        if live && Instant::now() >= next_redraw {
            let lines: Vec<String> = devices
                .iter()
                .zip(&snapshot.devices)
                .map(|(info, snap)| live_line(info, &snap.reading))
                .collect();
            let width = win::console_width().map_or(LIVE_LINE_WIDTH, |w| w.saturating_sub(1));
            draw_live(&mut stdout, drawn, width.min(LIVE_LINE_WIDTH), &title, &lines);
            drawn = true;
            next_redraw += REDRAW_EVERY;
        }
        samples.push(Sample { title, snapshot });
        next_sample += SAMPLE_EVERY;
        if let Some(wait) = next_sample.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }

    let elapsed = started.elapsed().as_secs_f64();
    println!(
        "\n{} samples in {elapsed:.1} s ({:.0} per second)",
        samples.len(),
        samples.len() as f64 / elapsed
    );
    print_summary(&summarize(&samples), &devices);
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use rso_core::{Axis, AxisInfo, AxisValue, DeviceSnapshot};

    fn live_sample(title: &str, device: &str, values: &[(Axis, i32)]) -> Sample {
        Sample {
            title: title.to_string(),
            snapshot: RawSnapshot {
                devices: vec![DeviceSnapshot {
                    device: DeviceId::new(device.to_string()),
                    reading: Reading::Live(
                        values
                            .iter()
                            .map(|&(axis, raw)| AxisValue { axis, raw })
                            .collect(),
                    ),
                }],
            },
        }
    }

    fn failed_sample(title: &str, device: &str, detail: &str) -> Sample {
        Sample {
            title: title.to_string(),
            snapshot: RawSnapshot {
                devices: vec![DeviceSnapshot {
                    device: DeviceId::new(device.to_string()),
                    reading: Reading::Unavailable {
                        detail: detail.to_string(),
                    },
                }],
            },
        }
    }

    #[test]
    fn summary_tracks_lowest_and_highest_per_axis() {
        let samples = [
            live_sample("Game", "d1", &[(Axis::Y, 500), (Axis::Rz, 10)]),
            live_sample("Game", "d1", &[(Axis::Y, 20), (Axis::Rz, 10)]),
            live_sample("Game", "d1", &[(Axis::Y, 900), (Axis::Rz, 10)]),
        ];
        let summary = summarize(&samples);
        assert_eq!(summary.len(), 1);
        let y = &summary[0].axes[0];
        assert_eq!((y.axis, y.lowest, y.highest), ("Y", 20, 900));
        assert!(y.moved());
        let rz = &summary[0].axes[1];
        assert_eq!((rz.axis, rz.lowest, rz.highest), ("Rz", 10, 10));
        assert!(!rz.moved());
    }

    #[test]
    fn summary_keeps_each_foreground_title_separate_in_first_seen_order() {
        let samples = [
            live_sample("Terminal", "d1", &[(Axis::X, 1)]),
            live_sample("Le Mans Ultimate", "d1", &[(Axis::X, 5)]),
            live_sample("Terminal", "d1", &[(Axis::X, 3)]),
            live_sample("Le Mans Ultimate", "d1", &[(Axis::X, 50)]),
        ];
        let summary = summarize(&samples);
        let titles: Vec<_> = summary.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Terminal", "Le Mans Ultimate"]);
        assert_eq!(summary[0].samples, 2);
        assert_eq!(
            (summary[0].axes[0].lowest, summary[0].axes[0].highest),
            (1, 3)
        );
        assert_eq!(
            (summary[1].axes[0].lowest, summary[1].axes[0].highest),
            (5, 50)
        );
    }

    #[test]
    fn summary_counts_failed_reads_and_never_folds_them_into_axis_ranges() {
        let samples = [
            live_sample("Game", "d1", &[(Axis::Y, 100)]),
            failed_sample("Game", "d1", "read: HRESULT 0x8007001E"),
            failed_sample("Game", "d1", "read: HRESULT 0x8007001E"),
            failed_sample("Game", "d1", "Acquire: other app has priority"),
        ];
        let game = &summarize(&samples)[0];
        assert_eq!(game.samples, 4);
        assert_eq!(game.failed_reads, 3);
        assert_eq!(game.failures["read: HRESULT 0x8007001E"], 2);
        assert_eq!(game.axes.len(), 1);
        assert_eq!((game.axes[0].lowest, game.axes[0].highest), (100, 100));
    }

    #[test]
    fn summary_keeps_devices_apart_when_they_share_an_axis() {
        let samples = [
            live_sample("Game", "wheel", &[(Axis::X, 10)]),
            live_sample("Game", "pedals", &[(Axis::X, 99)]),
        ];
        let game = &summarize(&samples)[0];
        assert_eq!(game.axes.len(), 2);
    }

    #[test]
    fn summary_of_nothing_is_empty() {
        assert!(summarize(&[]).is_empty());
    }

    #[test]
    fn seconds_defaults_to_thirty_and_accepts_both_spellings() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(parse_seconds(&args(&[])), Ok(30));
        assert_eq!(parse_seconds(&args(&["--seconds", "5"])), Ok(5));
        assert_eq!(parse_seconds(&args(&["--seconds=7"])), Ok(7));
        assert!(parse_seconds(&args(&["--seconds"])).is_err());
        assert!(parse_seconds(&args(&["--seconds", "x"])).is_err());
        assert!(parse_seconds(&args(&["--nope"])).is_err());
    }

    #[test]
    fn live_line_shows_each_axis_as_a_percent_of_its_range() {
        let device = DeviceInfo {
            id: DeviceId::new("d1".into()),
            name: "Pedals".into(),
            axes: vec![AxisInfo {
                axis: Axis::Y,
                name: "Y Axis".into(),
                min: 0,
                max: 1000,
            }],
        };
        let reading = Reading::Live(vec![AxisValue {
            axis: Axis::Y,
            raw: 250,
        }]);
        assert!(live_line(&device, &reading).contains("Y  25%"));
        let down = Reading::Unavailable {
            detail: "gone".into(),
        };
        assert!(live_line(&device, &down).contains("UNAVAILABLE gone"));
    }
}
