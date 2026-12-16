// Runs the same file-picker call the plugin uses, so failures are visible.
fn main() {
    let h = std::thread::spawn(|| {
        rfd::FileDialog::new().set_title("Load sample (test)").add_filter("WAV audio", &["wav"]).pick_file()
    });
    match h.join() {
        Ok(f) => println!("RESULT: dialog worked, picked {f:?}"),
        Err(_) => println!("RESULT: dialog thread PANICKED"),
    }
}
