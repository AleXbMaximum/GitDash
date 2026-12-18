//! Parse the line typed at the confirmation prompt into "which repositories to act on".

use crate::domain::repository::Repo;

pub enum Cancel {
    /// The user chose to abandon it
    Quit,
    /// The input could not be understood, with a line of explanation for the user
    Bad(String),
}

/// `selectable[k]` = the index in `repos` of the repository numbered k+1.
/// What comes back are indices into `repos` as well.
pub fn parse(answer: &str, selectable: &[usize], repos: &[Repo]) -> Result<Vec<usize>, Cancel> {
    let a = answer.trim().to_lowercase();
    match a.as_str() {
        "" | "y" | "yes" | "a" | "all" => return Ok(selectable.to_vec()),
        "n" | "no" | "q" | "quit" => return Err(Cancel::Quit),
        // These three keywords are new. They are in fact the intents most often meant during
        // a bulk update, which previously required scanning the listing by eye and copying
        // the numbers out by hand
        "dirty" => return Ok(pick(selectable, repos, |r| r.dirty())),
        "behind" => return Ok(pick(selectable, repos, |r| r.behind > 0)),
        "ahead" => return Ok(pick(selectable, repos, |r| r.can_push())),
        _ => {}
    }

    let mut nums: Vec<usize> = Vec::new();
    for token in a
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
    {
        if let Some((lo, hi)) = token.split_once('-') {
            let (lo, hi) = (num(lo, token)?, num(hi, token)?);
            let (lo, hi) = if lo > hi { (hi, lo) } else { (lo, hi) };
            // Validate before materialising: a slip of the fingers producing
            // "7-70000000000" should get an error message, not an allocation of tens of
            // billions of elements that drags the process down
            if lo < 1 || hi > selectable.len() {
                return Err(Cancel::Bad(format!(
                    "Range {token} is out of range (1-{}).",
                    selectable.len()
                )));
            }
            nums.extend(lo..=hi);
        } else {
            nums.push(num(token, token)?);
        }
    }
    nums.sort_unstable();
    nums.dedup();

    let mut out = Vec::with_capacity(nums.len());
    for n in nums {
        if n < 1 || n > selectable.len() {
            return Err(Cancel::Bad(format!(
                "Number {n} is out of range (1-{}).",
                selectable.len()
            )));
        }
        out.push(selectable[n - 1]);
    }
    Ok(out)
}

fn pick(selectable: &[usize], repos: &[Repo], f: impl Fn(&Repo) -> bool) -> Vec<usize> {
    selectable
        .iter()
        .copied()
        .filter(|i| f(&repos[*i]))
        .collect()
}

fn num(s: &str, token: &str) -> Result<usize, Cancel> {
    s.trim()
        .parse()
        .map_err(|_| Cancel::Bad(format!("Unrecognized input: {token}")))
}
