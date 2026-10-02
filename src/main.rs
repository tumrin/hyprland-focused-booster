use std::{process, sync::LazyLock};

use hyprland::{data::Client, event_listener, shared::HyprDataActiveOptional};
use systemd::sd_journal_log;

use crate::boost::{Op, PREVIOUS_PID, WRITE_OPERATIONS, write_cgroup};
#[cfg(debug_assertions)]
use crate::config::CONFIG;

mod boost;
mod config;

fn main() {
    LazyLock::force(&CONFIG);
    sd_journal_log!(5, "Using config:\n{}", (*CONFIG)).unwrap_or(());

    #[cfg(debug_assertions)]
    {
        LazyLock::force(&CONFIG);
        dbg!(&CONFIG);
    }

    // Initialize enabled write operations and enabled booster values with it
    LazyLock::force(&WRITE_OPERATIONS);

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
        if let Ok(mut prev_lock) = PREVIOUS_PID.lock() {
            match Client::get_active() {
                Ok(current) => match (*prev_lock, current) {
                    (None, None) => (),
                    (None, Some(client)) => {
                        write_cgroup(client.pid, Op::Boost);
                        *prev_lock = Some(client.pid)
                    }
                    (Some(previous), None) => {
                        write_cgroup(previous, Op::Revert);
                        *prev_lock = None
                    }
                    (Some(previous), Some(client)) => {
                        if previous != client.pid {
                            write_cgroup(previous, Op::Revert);
                            write_cgroup(client.pid, Op::Boost);
                            *prev_lock = Some(client.pid)
                        }
                    }
                },
                Err(err) => {
                    if let Some(previous) = *prev_lock {
                        write_cgroup(previous, Op::Revert);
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
