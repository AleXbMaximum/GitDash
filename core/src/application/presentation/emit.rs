//! Emitting as the work runs.
//!
//! The GUI slices the stream on top-level JSON objects and refreshes its progress bar as
//! each one arrives, so every object **must be flushed** once printed — stdout is block
//! buffered when piped, and without a flush everything piles up and lands at the end,
//! rendering the progress bar useless.

use super::console;
use super::layout;
use crate::application::request::Invocation;
use crate::domain::operation::{OpResult, Tone};
use std::io::Write;
use std::sync::Mutex;

pub struct Emitter<'a> {
    opts: &'a Invocation,
    /// Whether the first object has been printed (decides whether a comma is needed first).
    /// It doubles as the output lock: parallel lines must not interleave into each other.
    first_done: Mutex<bool>,
}

impl<'a> Emitter<'a> {
    pub fn new(opts: &'a Invocation) -> Self {
        if opts.json {
            print!("[");
            let _ = std::io::stdout().flush();
        }
        Emitter {
            opts,
            first_done: Mutex::new(false),
        }
    }

    pub fn push(&self, r: &OpResult) {
        let Ok(mut first_done) = self.first_done.lock() else {
            return;
        };
        if self.opts.json {
            if *first_done {
                print!(",");
            }
            print!("{}", r.to_json());
        } else if !self.opts.quiet {
            // pad, not `{:<40}`: the format width counts *characters*, so a CJK repository
            // name (two cells per character) pushes the message column right by its own
            // length again, and an NFD name — which is what macOS hands back — pads too far
            // by one cell per accent. This is also the same width the listing table uses,
            // so the two line up.
            println!(
                "  {} {}  {}",
                console::glyph(r),
                layout::pad(&r.rel, layout::widths().repo),
                r.message
            );
            advice_line(r);
        }
        *first_done = true;
        let _ = std::io::stdout().flush();
    }

    pub fn finish(&self) {
        if self.opts.json {
            println!("]");
            let _ = std::io::stdout().flush();
        }
    }
}

/// A single result, without the enclosing array
pub fn single(opts: &Invocation, r: &OpResult) {
    if opts.json {
        println!("{}", r.to_json());
    } else if !opts.quiet {
        println!("  {} {}  {}", console::glyph(r), r.rel, r.message);
        advice_line(r);
    }
}

/// One dim continuation line under a row that needs a decision or failed.
///
/// Only those two tones: a listing of three hundred repositories must not double in height,
/// and a success has nothing to advise. The transcript is never printed here at all — the
/// CLI's doors to it are the run log and `--json`, which carries every field.
fn advice_line(r: &OpResult) {
    let Some(advice) = &r.advice else { return };
    if !matches!(r.status.tone(), Tone::Warning | Tone::Failed) {
        return;
    }
    let style = console::Style::detect();
    println!("    {}↳ {advice}{}", style.dim, style.reset);
}
