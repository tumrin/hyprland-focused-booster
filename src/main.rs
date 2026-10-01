use std::process;

use hyprland::{data::Client, event_listener, shared::HyprDataActiveOptional};
use systemd::sd_journal_log;

use crate::boost::{Op, PREVIOUS_PID, write_cgroup};
#[cfg(debug_assertions)]
use crate::config::CONFIG;

struct ValueString {
    boost: Vec<String>,
    revert: Vec<String>,
}

const SLEEP_DURATION: Duration = Duration::from_millis(500);
const RETRY_COUNT: i32 = 5;

const VRAM_CGROUP_NAMES: [&str; 2] = ["vram", "vidmem"];

static PREVIOUS: LazyLock<Mutex<Option<i32>>> = LazyLock::new(|| Mutex::new(None));
static VALUES: LazyLock<ValueString> = LazyLock::new(|| {
    let (boost, revert): (Vec<String>, Vec<String>) =
        fs::read_to_string("/sys/fs/cgroup/dmem.capacity")
            .expect("Could not read GPU devices")
            .lines()
            .filter_map(|line| {
                if !VRAM_CGROUP_NAMES
                    .into_iter()
                    .any(|name| line.contains(name))
                {
                    return None;
                }

                let [gpu, capacity] = line.split_whitespace().collect::<Vec<&str>>()[..] else {
                    return None;
                };
                let capacity = capacity.parse::<u64>();
                if let Ok(capacity) = capacity {
                    Some((format!("{gpu} {capacity}\n"), format!("{gpu} 0\n")))
                } else {
                    sd_journal_log!(4, "Failed to get capacity for device: {gpu}").unwrap_or(());
                    None
                }
            })
            .collect();

    if boost.is_empty() || revert.is_empty() {
        sd_journal_log!(3, "Could not find any GPUs").unwrap_or(());
        process::exit(1);
    }
    ValueString { boost, revert }
});
mod boost;
mod config;
#[cfg(debug_assertions)]
mod debug;

fn main() {
    #[cfg(debug_assertions)]
    dbg!(&CONFIG);

    ctrlc::set_handler(move || {
        if let Ok(prev_lock) = PREVIOUS_PID.lock() {
            if let Some(previous) = *prev_lock {
                write_cgroup(previous, Op::Revert);
            } else {
                sd_journal_log!(3, "Failed to revert previous PID dmem.low value").unwrap_or(());
            }
            process::exit(0);
        }
    })
    .inspect_err(|e| {
        sd_journal_log!(3, "{e}").unwrap_or(());
    })
    .expect("Failed to register interrupt handler");

    let mut el = event_listener::EventListener::new();
    el.add_active_window_changed_handler(move |_w| {
        if let Ok(mut prev_lock) = PREVIOUS.lock() {
            match Client::get_active() {
                Ok(current) => match (*prev_lock, current) {
                    (None, None) => (),
                    (None, Some(client)) => {
                        write_cgroup_dmem(client.pid, OP::Boost);
                        *prev_lock = Some(client.pid)
                    }
                    (Some(previous), None) => {
                        write_cgroup_dmem(previous, OP::Revert);
                        *prev_lock = None
                    }
                    (Some(previous), Some(client)) => {
                        if previous != client.pid {
                            write_cgroup_dmem(previous, OP::Revert);
                            write_cgroup_dmem(client.pid, OP::Boost);
                            *prev_lock = Some(client.pid)
                        }
                    }
                },
                Err(err) => {
                    if let Some(previous) = *prev_lock {
                        write_cgroup_dmem(previous, OP::Revert);
                        *prev_lock = None
                    }
                    sd_journal_log!(4, "Failed to get active window: {err}").unwrap_or(());
                }
            }
        } else {
            sd_journal_log!(4, "Failed to acquire lock on previous boosted pid").unwrap_or(());
        }
    });
    el.start_listener()
        .inspect_err(|e| {
            sd_journal_log!(3, "{e}").unwrap_or(());
        })
        .expect("Failed to start event listener");

    if let Ok(Some(prev)) = PREVIOUS_PID.lock().map(|p| *p) {
        write_cgroup(prev, Op::Revert);
        process::exit(0);
    }
}
