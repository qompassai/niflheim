//! Terminal front end entry: a thin shim over the library's TUI runner.
#![forbid(unsafe_code)]

fn main() {
    niflheim::tui::run_app();
}
