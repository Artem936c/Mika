// Same entry point as the desktop app, for the offline integration tests.
fn main() {
    std::process::exit(mika_tools::project_inspect::worker_exit().unwrap_or(2));
}
