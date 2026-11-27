//! Prints the system's sleep and wake as lastwave sees them. Close the lid to try it:
//!
//! ```sh
//! cargo run -p lastwave-os --example sleep_wake
//! ```

fn main() {
    lastwave_os::run_main(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        let watching = lastwave_os::power::watch(move |event| {
            let _ = tx.send(event);
        });
        if !watching {
            eprintln!("This system doesn't report sleep and wake.");
            return;
        }
        println!("Watching for sleep and wake; Ctrl+C quits.");
        for event in rx {
            println!("{event:?}");
        }
    });
}
