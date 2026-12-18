//! Interactive terminal presentation: table, prompt, progress, and summary rendering.
//!
//! The workflow that decides what to scan and execute lives in
//! `application::use_cases::interactive`. This module only presents its state and reads the
//! user's selection.

mod select;
mod table;

use super::console::{self, Style};
use super::layout;
use crate::application::request::Invocation;
use crate::domain::operation::{OpResult, Tone};
use crate::domain::repository::Repo;
use crate::support::log::Log;
use crate::support::time;
use select::Cancel;
use std::io::{BufRead, IsTerminal, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub(crate) struct Session<'a> {
    opts: &'a Invocation,
    log: &'a Log,
    style: Style,
}

impl<'a> Session<'a> {
    pub(crate) fn new(opts: &'a Invocation, log: &'a Log) -> Self {
        Self {
            opts,
            log,
            style: Style::detect(),
        }
    }

    pub(crate) fn intro(&self) {
        let stamp = time::format(time::now());
        self.say(String::new(), "");
        self.say(
            format!(
                "{}=== GitDash {stamp} ==={}",
                self.style.bold, self.style.reset
            ),
            &format!("=== GitDash {stamp} ==="),
        );
        let heading = format!(
            "Scanning: {}  (depth {})",
            self.opts.roots_display(),
            self.opts.max_depth
        );
        self.say(heading.clone(), &heading);
        self.say(String::new(), "");
    }

    /// Render the repository table and return the repository indices that may be selected.
    pub(crate) fn listing(&self, repos: &[Repo]) -> Vec<usize> {
        if repos.is_empty() {
            self.say(
                "No git repositories found.".into(),
                "No git repositories found.",
            );
            return Vec::new();
        }

        let header = table::header();
        self.say(
            format!("{}{header}{}", self.style.bold, self.style.reset),
            &header,
        );

        let mut selectable = Vec::new();
        for (index, repo) in repos.iter().enumerate() {
            let number = if repo.can_update() {
                selectable.push(index);
                selectable.len().to_string()
            } else {
                "-".to_string()
            };
            let line = table::row(&number, repo);
            let color = if !repo.can_update() {
                self.style.dim
            } else if repo.behind > 0 {
                self.style.yellow
            } else {
                self.style.cyan
            };
            self.say(format!("{color}{line}{}", self.style.reset), &line);
        }

        self.say(String::new(), "");
        let tally = format!(
            "{} repositories, {} of them updatable. (* = uncommitted changes, +n = to push, -n = to pull)",
            repos.len(),
            selectable.len()
        );
        self.say(tally.clone(), &tally);
        selectable
    }

    pub(crate) fn dry_run(&self) {
        self.say(
            "(--dry-run: nothing was changed)".into(),
            "(--dry-run: nothing was changed)",
        );
    }

    pub(crate) fn nothing_to_update(&self) {
        self.say("Nothing to update.".into(), "Nothing to update.");
    }

    pub(crate) fn nothing_selected(&self) {
        self.say(
            "Nothing selected, quitting.".into(),
            "Nothing selected, quitting.",
        );
    }

    /// Ask which displayed repositories should be acted on. Returned values index `repos`.
    pub(crate) fn choose(&self, selectable: &[usize], repos: &[Repo]) -> Result<Vec<usize>, i32> {
        if self.opts.assume_yes {
            let line = format!("(-y: updating all {})", selectable.len());
            self.say(line.clone(), &line);
            return Ok(selectable.to_vec());
        }

        if !std::io::stdin().is_terminal() {
            eprintln!("This needs an interactive confirmation but stdin is not a terminal. Add -y or --dry-run.");
            return Err(2);
        }
        print!(
            "{}Update which?{} [Enter=all / numbers like 1,3 5-7 / dirty / behind / ahead / n=quit]: ",
            self.style.bold, self.style.reset
        );
        let _ = std::io::stdout().flush();

        let mut answer = String::new();
        match std::io::stdin().lock().read_line(&mut answer) {
            Ok(0) | Err(_) => {
                self.say(String::new(), "");
                let message = "Input ended unexpectedly. Cancelled, nothing was changed.";
                self.say(message.into(), message);
                return Err(0);
            }
            Ok(_) => {}
        }
        let answer = answer.trim().to_string();
        self.log.write(&format!(
            "Input: {}",
            if answer.is_empty() {
                "<Enter=all>"
            } else {
                &answer
            }
        ));

        match select::parse(&answer, selectable, repos) {
            Ok(selected) => Ok(selected),
            Err(Cancel::Quit) => {
                self.say(
                    "Cancelled, nothing was changed.".into(),
                    "Cancelled, nothing was changed.",
                );
                Err(0)
            }
            Err(Cancel::Bad(message)) => {
                eprintln!("{message}");
                Err(2)
            }
        }
    }

    pub(crate) fn begin(&self, verb: &str, total: usize, jobs: usize) {
        self.say(String::new(), "");
        let banner = format!(
            "{verb} {total} repositories… ({} at a time)",
            jobs.min(total)
        );
        self.say(
            format!("{}{banner}{}", self.style.bold, self.style.reset),
            &banner,
        );
    }

    pub(crate) fn progress(&self, total: usize) -> Progress<'_> {
        Progress {
            session: self,
            total,
            done: AtomicUsize::new(0),
            tally: Mutex::new([0; 4]),
        }
    }

    pub(crate) fn summary(&self, tally: [usize; 4]) {
        self.say(String::new(), "");
        let summary = format!(
            "Summary: changed {} · up to date {} · needs you {} · failed {}",
            tally[0], tally[1], tally[2], tally[3]
        );
        self.say(
            format!(
                "{}Summary:{} {}",
                self.style.bold,
                self.style.reset,
                &summary[9..]
            ),
            &summary,
        );
        let log = format!("Log: {}", self.log.display());
        self.say(log.clone(), &log);
    }

    fn say(&self, screen: String, plain: &str) {
        if !self.opts.quiet {
            println!("{screen}");
        }
        self.log.write(plain);
    }
}

pub(crate) struct Progress<'a> {
    session: &'a Session<'a>,
    total: usize,
    done: AtomicUsize,
    tally: Mutex<[usize; 4]>,
}

impl Progress<'_> {
    pub(crate) fn push(&self, result: &OpResult) {
        let number = self.done.fetch_add(1, Ordering::Relaxed) + 1;
        let tone = result.status.tone();
        let color = match tone {
            Tone::Ok | Tone::Neutral => self.session.style.green,
            Tone::Warning => self.session.style.yellow,
            Tone::Failed => self.session.style.red,
        };
        if let Ok(mut tally) = self.tally.lock() {
            tally[console::tone_bucket(tone)] += 1;
            let plain = format!(
                "  [{number:>3}/{}] {} {}  {}",
                self.total,
                console::glyph(result),
                layout::pad(&result.rel, layout::widths().repo),
                result.message
            );
            if !self.session.opts.quiet {
                println!(
                    "  [{number:>3}/{}] {color}{}{} {}  {}{}{}",
                    self.total,
                    console::glyph(result),
                    self.session.style.reset,
                    layout::pad(&result.rel, layout::widths().repo),
                    self.session.style.dim,
                    result.message,
                    self.session.style.reset
                );
                let _ = std::io::stdout().flush();
            }
            self.session.log.write(&plain);
        }
    }

    pub(crate) fn tally(&self) -> [usize; 4] {
        self.tally.lock().map(|tally| *tally).unwrap_or([0; 4])
    }
}
