// No black window in Windows release builds: this is a GUI program, and a console alongside
// it is both ugly and takes the app down with it when closed.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `--export-bindings` writes app/src/client/generated/host/ and exits; this is what `npm run
    // bindings` runs for this crate.
    //
    // It has to be this binary rather than a `#[test]` or an example, which is how the
    // engine does it. On Windows a test binary for this lib dies at load time with
    // STATUS_ENTRYPOINT_NOT_FOUND — it sits in target/debug/deps/ beside the cdylib this
    // crate also produces, and resolves against that copy rather than linking the rlib.
    // It survives only for as long as the two happen to agree; adding a dependency was
    // enough to break it. The app binary has no such ambiguity.
    //
    // Debug builds only, so the shipped app carries no flag of its own.
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--export-bindings") {
        // On its own thread for the stack size: Windows gives the main thread 1MB, and
        // specta walks the command types recursively deeply enough to run out of it.
        std::thread::Builder::new()
            .stack_size(32 * 1024 * 1024)
            .spawn(|| gitdash_app_lib::export_bindings().expect("couldn't write commands.ts"))
            .expect("couldn't start the export thread")
            .join()
            .expect("the export thread panicked");
        println!("commands.ts written");
        return;
    }

    gitdash_app_lib::run()
}
