//! Broken-pipe-safe stdout/stderr writers routed through `anstream`.

pub(crate) fn write_out(text: &str) {
    if let Err(err) = core_io::write_stdout(text) {
        eprintln!("unsloppy: stdout write failed: {err}");
    }
}

pub(crate) fn write_err(text: &str) {
    if core_io::write_stderr(text).is_err() {
        std::process::exit(1);
    }
}
