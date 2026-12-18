//! PTY creation, child ownership, and output streaming.

use super::input::Input;
use super::session::{publish, Output, Session, SessionKind};
use gitdash_client::ports::terminal::{NativeCliSeat, TerminalOutputSink};
use portable_pty::{CommandBuilder, NativePtySystem, PtySize, PtySystem};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub(super) fn spawn(
    kind: SessionKind,
    command: CommandBuilder,
    cols: u16,
    rows: u16,
    sink: Box<dyn TerminalOutputSink>,
    native_cli_seat: Option<Arc<dyn NativeCliSeat>>,
) -> Result<Session, String> {
    let pair = NativePtySystem::default()
        .openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|error| format!("Couldn't open a terminal: {error}"))?;

    let writer = pair
        .master
        .take_writer()
        .map_err(|error| format!("The terminal has no input: {error}"))?;
    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|error| format!("The terminal has no output: {error}"))?;
    let start_name = kind.start_name().to_owned();
    let child = pair
        .slave
        .spawn_command(command)
        .map_err(|error| format!("Couldn't start {start_name}: {error}"))?;
    // Before the reader can see the process end: from here on, letting go of the seat frees the
    // repository instead of handing it back to the session this one replaces.
    if let Some(seat) = &native_cli_seat {
        seat.started();
    }

    let output = Arc::new(Mutex::new(Output {
        sink: Some(sink),
        replay: String::new(),
    }));
    let reader_closed = Arc::new(AtomicBool::new(false));
    let thread_output = Arc::clone(&output);
    let thread_closed = Arc::clone(&reader_closed);
    let thread_seat = native_cli_seat.clone();

    std::thread::spawn(move || {
        let mut carry = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(count) => {
                    let (text, rest) = decode_output(&carry, &chunk[..count]);
                    carry = rest;
                    // The pane reads an empty send as the session's exit.
                    if !text.is_empty() {
                        publish(&thread_output, text);
                    }
                }
                Err(_) => break,
            }
        }
        thread_closed.store(true, Ordering::Release);
        if let Some(seat) = thread_seat {
            seat.release();
        }
        if let Ok(output) = thread_output.lock() {
            if let Some(sink) = output.sink.as_ref() {
                sink.send(String::new());
            }
        }
    });

    Ok(Session {
        id: super::session::next_id(),
        generation: None,
        kind,
        input: Input::start(writer, Arc::clone(&output)),
        master: pair.master,
        child,
        output,
        reader_closed,
        native_cli_seat,
    })
}

/// Splits the carried bytes and a new read into the text to show now and the bytes to carry.
/// Only an incomplete character at the very end waits for the next read, so at most three bytes
/// are ever carried; an invalid sequence anywhere else is shown at once as U+FFFD.
pub(super) fn decode_output(carry: &[u8], chunk: &[u8]) -> (String, Vec<u8>) {
    let mut bytes = [carry, chunk].concat();
    let mut start = 0;
    let complete = loop {
        match std::str::from_utf8(&bytes[start..]) {
            Ok(_) => break bytes.len(),
            Err(error) => match error.error_len() {
                None => break start + error.valid_up_to(),
                Some(invalid) => start += error.valid_up_to() + invalid,
            },
        }
    };
    let incomplete = bytes.split_off(complete);
    (String::from_utf8_lossy(&bytes).into_owned(), incomplete)
}
