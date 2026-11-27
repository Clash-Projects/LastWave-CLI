//! Prints the system settings lastwave follows each time they change. Turn on Reduce Motion or
//! power saving to try it:
//!
//! ```sh
//! cargo run -p lastwave-os --example settings
//! ```

use std::{thread, time::Duration};

fn main() {
    lastwave_os::run_main(|| {
        println!("Watching the settings; Ctrl+C quits.");
        let mut shown = None;
        loop {
            let settings = lastwave_os::settings::current();
            if shown != Some(settings) {
                println!("{settings:?}");
                shown = Some(settings);
            }
            thread::sleep(Duration::from_millis(500));
        }
    });
}
