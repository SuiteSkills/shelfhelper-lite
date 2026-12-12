// Hides the extra console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // `--run-queue`: the headless job runner (Task Scheduler / "Run now").
    if args.iter().any(|a| a == "--run-queue") {
        std::process::exit(shelfhelper_lib::run_queue_cli(&args));
    }
    shelfhelper_lib::run()
}
