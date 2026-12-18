//! Single-instance lock.
//!
//! What it protects is **batches of network operations** (two full fetch rounds
//! colliding fight each other), not writes in general — commit / stash / checkout and
//! other local, instantaneous operations do not take the lock; what stops concurrent
//! edits from corrupting the same repo is git's own index.lock. See
//! application::request::Invocation::requires_network_round_lock
//! for which commands take it. The deliberate difference from the bash version lies on
//! the same line: pure reads such as --detail always pass straight through.
//!
//! Two hard rules in the implementation:
//!   · Claiming a stale lock must be atomic (rename); a two-step remove+create lets
//!     both processes end up holding the lock
//!   · The lock is released by Drop — the scope holding it in main must end before
//!     process::exit

use std::fs;
use std::path::{Path, PathBuf};
use std::process;

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

pub struct Lock {
    dir: PathBuf,
    #[cfg(windows)]
    heartbeat_stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for Lock {
    fn drop(&mut self) {
        #[cfg(windows)]
        self.heartbeat_stop
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Lock {
    fn new(dir: PathBuf) -> Lock {
        // When tasklist is unavailable, the Windows liveness check falls back to "how
        // long since the heartbeat file moved", and both batch pulls and interactive
        // confirmation can stall for tens of minutes — so while the lock is held we
        // rewrite the pid file every minute to refresh its mtime. The thread dies with
        // the process; Drop only signals it to stop and does not join.
        #[cfg(windows)]
        let heartbeat_stop = {
            use std::sync::atomic::{AtomicBool, Ordering};
            use std::sync::Arc;
            let stop = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&stop);
            let pid_file = dir.join("pid");
            std::thread::spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_secs(60));
                    if flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let _ = fs::write(&pid_file, process::id().to_string());
                }
            });
            stop
        };
        Lock {
            dir,
            #[cfg(windows)]
            heartbeat_stop,
        }
    }
}

/// Take the lock. The Err carries a reason meant for the user.
pub fn acquire() -> Result<Lock, String> {
    let dir = std::env::temp_dir().join("gitdash.lock");

    // A bounded number of retries: each failure is either a genuine holder (return
    // immediately) or someone rebuilding the lock right after we claimed a stale one.
    // Pathological cases should not spin forever.
    for _ in 0..5 {
        // mkdir is atomic: either it succeeds (we hold the lock) or it already exists
        // (someone else holds it, or it is leftover)
        if fs::create_dir(&dir).is_ok() {
            let _ = fs::write(dir.join("pid"), process::id().to_string());
            return Ok(Lock::new(dir));
        }

        let holder: i32 = fs::read_to_string(dir.join("pid"))
            .unwrap_or_default()
            .trim()
            .parse()
            .unwrap_or(0);

        if holder == 0 {
            // No readable pid: either the holder has just called create_dir and has not
            // written the pid yet, or it happened to die between those two steps. Tell
            // them apart by the directory's age — anything a few seconds old counts as a
            // live instance still starting up. Otherwise the old approach would clear a
            // process that had only just taken the lock as if it were a corpse.
            // Both messages name the directory. It is the only thing that makes a lock that
            // has genuinely gone stale removable by hand, and on macOS it is not somewhere
            // anybody would guess: each application gets its own private $TMPDIR under
            // /var/folders/… with a randomised name.
            if matches!(age_secs(&dir), Some(a) if a < 10) {
                return Err(format!(
                    "another gitdash is starting up (lock: {})",
                    dir.display()
                ));
            }
        } else if alive(&dir, holder) {
            return Err(format!(
                "another gitdash (pid {holder}) is still running (lock: {})",
                dir.display()
            ));
        }

        // Stale lock: first rename the whole directory to a name only we own, and delete
        // it only once the claim succeeds. rename is atomic — when two processes reach
        // this point together only one wins, and the loser gets NotFound and retries from
        // the top of the loop. With the old two-step remove+create, the loser would
        // delete the winner's freshly built lock along with its pid, and both would end
        // up holding it.
        let claim = std::env::temp_dir().join(format!("gitdash.lock.stale.{}", process::id()));
        if fs::rename(&dir, &claim).is_ok() {
            // rename itself is atomic, but the gap between "judged stale" and "renamed"
            // is not: another process may already have claimed it, cleared it, rebuilt it
            // and written its own pid, in which case what we just moved away is a **live
            // lock**. So check the contents once more after taking it — only if the pid
            // inside is still the one we judged dead is it actually safe to delete.
            let got: i32 = fs::read_to_string(claim.join("pid"))
                .unwrap_or_default()
                .trim()
                .parse()
                .unwrap_or(0);
            if got == holder {
                let _ = fs::remove_dir_all(&claim);
            } else {
                // We grabbed the wrong one; put it back as it was. If it cannot go back
                // (a third party has already built a new lock) all we can do is discard
                // this copy — the victim's cleanup on exit will fail silently, but two
                // instances will never both believe they hold the lock.
                if fs::rename(&claim, &dir).is_err() {
                    let _ = fs::remove_dir_all(&claim);
                }
            }
        }
    }
    Err("couldn't take the lock after several attempts".into())
}

fn age_secs(p: &Path) -> Option<u64> {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()?
        .elapsed()
        .ok()
        .map(|d| d.as_secs())
}

#[cfg(unix)]
fn alive(dir: &Path, pid: i32) -> bool {
    // kill(pid, 0) sends no signal; it only asks "does this pid exist, and may I signal it"
    if unsafe { kill(pid, 0) } != 0 {
        return false;
    }

    // Existing is not the same as being *us*. A force-quit leaves the lock behind, the
    // kernel recycles the pid onto something unrelated, and from then on every bulk pull,
    // push and sync yields to a process that has nothing to do with gitdash — permanently,
    // because the pid never stops existing. The Windows arm has always asked this question
    // via tasklist; ps is the same question here.
    if let Ok(out) = std::process::Command::new("ps")
        .args(["-o", "comm=", "-p", &pid.to_string()])
        .output()
    {
        let comm = String::from_utf8_lossy(&out.stdout).to_lowercase();
        if !comm.trim().is_empty() {
            return comm.contains("gitdash");
        }
    }

    // ps unavailable or silent: fall back to the heartbeat, as Windows does. The holder
    // rewrites the pid file every minute, so three minutes of silence counts as dead.
    matches!(age_secs(&dir.join("pid")), Some(a) if a < 180)
}

#[cfg(windows)]
fn alive(dir: &Path, pid: i32) -> bool {
    // tasklist can genuinely answer "is this pid alive, and is it still gitdash" — when
    // the pid has been recycled by another program we should not keep yielding the lock
    // to it. Headerless CSV output looks like "gitdash.exe","1234",...; when nothing is
    // found it is a line of prose, which satisfies neither condition.
    if let Ok(o) = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
    {
        let text = String::from_utf8_lossy(&o.stdout).to_lowercase();
        return text.contains(&format!("\"{pid}\"")) && text.contains("gitdash");
    }
    // tasklist unavailable (disabled by group policy, say): fall back to the heartbeat.
    // The holder rewrites the pid file every minute, so three minutes of silence counts
    // as dead. The old rule — "directory mtime < 30 minutes means alive" — amounted to
    // throttling batch operations to once every 30 minutes whenever stale locks became
    // the norm.
    matches!(age_secs(&dir.join("pid")), Some(a) if a < 180)
}
