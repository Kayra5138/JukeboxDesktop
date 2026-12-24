//! What the Discover page shows, worked out apart from the drawing of it (the phone's
//! components/discover/show.ts). The view says everything about a song as data and as one ready
//! sentence; a row has room for neither, being two lines and a mark the height of a row of the
//! Library. So which of the things known about a song goes on its second line, which becomes a
//! mark at its end and which is left for the menu is decided here, and the page only draws it.

use std::sync::Arc;

use serde::Deserialize;

use super::core::NEEDS_BUILD;
use super::core::Stage;
use super::view::{EntryState, EntryView, ProblemView, Status, WaitingReason};
use super::why::{WhyKind, nearness_word};
use crate::words::counted::Counted;

/// The mark at the end of a row, in place of a sentence about its state (RowMark).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    Queued,
    Working,
    Progress,
    Ready,
    Playing,
    Alert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Accent,
    Muted,
    Danger,
}

/// What a row shows (RowShows).
#[derive(Clone, Debug, PartialEq)]
pub struct RowShows {
    pub line: String,
    pub tone: Tone,
    pub mark: Mark,
    pub progress: f64,
    /// Under the mark: the percentage while there is one, and otherwise how long the song is.
    pub caption: String,
    pub chosen: bool,
    pub preview: bool,
    pub keeping: bool,
    pub gone: bool,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RowWords {
    pub keep: String,
    pub exclude: String,
    pub will_play: String,
    pub preview: String,
    pub preview_stop: String,
    pub will_keep: String,
    pub keeping: String,
    pub failed: String,
    pub needs_build: String,
    pub waiting_wifi: String,
    pub getting_ready: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MenuLine {
    pub label: String,
    pub hint: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MenuWords {
    pub play: MenuLine,
    pub keep: MenuLine,
    pub exclude: MenuLine,
    pub never_artist: MenuLine,
    pub why: String,
    pub seeds: String,
    pub tags: String,
    pub fresh_artist: String,
}

#[derive(Deserialize, Default, Clone)]
pub struct Words {
    pub row: RowWords,
    pub menu: MenuWords,
}

pub fn words() -> Arc<Words> {
    crate::words::part("discover")
}

/// `3:07`, or nothing for a length nobody knows (durationLabel).
pub fn duration_label(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds.filter(|s| *s > 0.) else { return String::new() };
    let total = crate::text::js_round(seconds) as i64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// A failure as a few words (failureLine): which failure it was hardly matters on a row; what a
/// row can usefully say is that it failed and that a click tries again. The one a click cannot
/// mend says what would.
fn failure_line(entry: &EntryView, said: &RowWords) -> String {
    if entry.state == EntryState::WaitingWifi {
        return said.waiting_wifi.clone();
    }
    if entry.failure.as_ref().is_some_and(|f| f.code == NEEDS_BUILD) { said.needs_build.clone() } else { said.failed.clone() }
}

fn busy(state: EntryState) -> bool {
    matches!(state, EntryState::Waiting | EntryState::Finding | EntryState::Fetching)
}

pub fn row_shows(entry: &EntryView, words: &Words) -> RowShows {
    let said = &words.row;
    let about = |note: &str| [entry.artist.as_str(), note].iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(" · ");
    let mut shows = RowShows {
        line: about(&entry.why.text),
        tone: Tone::Plain,
        mark: Mark::None,
        progress: 0.,
        caption: duration_label(entry.duration_sec),
        chosen: entry.will_play && busy(entry.state),
        preview: entry.previewing && busy(entry.state),
        keeping: entry.keeping,
        gone: !entry.can_play,
    };
    match entry.state {
        EntryState::Idle => {}
        EntryState::Waiting => shows.mark = Mark::Queued,
        EntryState::Finding => shows.mark = Mark::Working,
        EntryState::Fetching => {
            if entry.stage == Some(Stage::Downloading) {
                shows.mark = Mark::Progress;
                shows.progress = crate::text::js_round(entry.progress.unwrap_or(0.)).clamp(0., 100.);
                shows.caption = crate::words::format::percent(shows.progress);
            } else {
                shows.mark = Mark::Working;
            }
        }
        EntryState::Ready => shows.mark = if entry.is_playing { Mark::Playing } else { Mark::Ready },
        EntryState::WaitingWifi => {
            shows.mark = Mark::Queued;
            shows.line = failure_line(entry, said);
            shows.tone = Tone::Muted;
        }
        EntryState::Failed => {
            shows.mark = Mark::Alert;
            shows.line = failure_line(entry, said);
            shows.tone = Tone::Danger;
        }
    }
    // What was asked of the song is said in place of why it is here, which whoever asked has
    // already read. A failure is not written over: it is the answer to what was asked.
    if shows.tone == Tone::Plain {
        if entry.keeping {
            shows.line = about(if entry.state == EntryState::Ready { &said.keeping } else { &said.will_keep });
            shows.tone = Tone::Accent;
        } else if shows.preview {
            // Said plainly, and first: what is coming out of the speaker is not the song yet.
            shows.line = said.preview.clone();
            shows.tone = Tone::Accent;
        } else if shows.chosen {
            shows.line = about(&said.will_play);
            shows.tone = Tone::Accent;
        }
    }
    shows
}

/// The state as a screen reader is told it (stateSaid): the view's own sentence, without the
/// percentage that changes each second.
fn state_said(entry: &EntryView, said: &RowWords) -> String {
    if let Some(failure) = &entry.failure {
        return failure.text.clone();
    }
    if busy(entry.state) {
        if entry.previewing && !entry.keeping {
            return [said.preview.as_str(), said.preview_stop.as_str()].join(". ");
        }
        let doing = if entry.keeping { said.will_keep.as_str() } else if entry.will_play { said.will_play.as_str() } else { "" };
        return [said.getting_ready.as_str(), doing].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(". ");
    }
    entry.said.clone()
}

/// A row as one thing said: the song, whose it is, why it is here and what state it is in
/// (rowLabel).
pub fn row_label(entry: &EntryView, words: &Words) -> String {
    [entry.title.clone(), entry.artist.clone(), entry.why.text.clone(), state_said(entry, &words.row)]
        .iter()
        .map(|part| part.trim().trim_end_matches(['.', '…']).to_string())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(". ")
}

/// Why the song is here, at length, for its menu (whyLines): the row's line, then whatever more
/// the catalogue kept of it, each a line of its own.
pub fn why_lines(entry: &EntryView, words: &Words) -> Vec<String> {
    let said = &words.menu;
    let mut lines = vec![entry.why.text.clone()];
    let detail = entry.why.detail.as_ref();
    if entry.why.seeds.len() > 2 {
        lines.push(crate::words::put(&said.seeds, &[("artists", &entry.why.seeds.join(", "))]));
    }
    if let Some(near) = detail.filter(|d| d.kind == WhyKind::Near).and_then(|d| nearness_word(d.similarity)) {
        lines.push(near);
    }
    let tags = entry.why.tags.clone().unwrap_or_default();
    if !tags.is_empty() {
        lines.push(crate::words::put(&said.tags, &[("tags", &tags.iter().take(4).cloned().collect::<Vec<_>>().join(", "))]));
    }
    if detail.is_some_and(|d| d.fresh) {
        lines.push(said.fresh_artist.clone());
    }
    lines
}

/// What the line over the list is saying, by what matters most (StatusLine).
#[derive(Clone, Debug, PartialEq)]
pub enum StatusLine {
    None,
    Problem { text: String, action: Option<Action> },
    Building { text: String, fraction: Option<f64> },
    Preparing { text: String, fraction: f64 },
    Waiting { text: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Refresh,
    FindMore,
}

/// The problems that pressing a button would only be told again (NOTHING_TO_PRESS).
const NOTHING_TO_PRESS: &[&str] = &["noLibrary", "noTaste", "exhausted", "throttled", "slowDown"];

/// What can be done about a problem from where it is said (problemAction).
pub fn problem_action(problem: &ProblemView, status: &Status) -> Option<Action> {
    let code = serde_json::to_value(problem.code).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    if NOTHING_TO_PRESS.contains(&code.as_str()) {
        return None;
    }
    let shown = status.count - status.vacancies;
    Some(if shown > 0 && status.vacancies > 0 { Action::FindMore } else { Action::Refresh })
}

/// One thing at a time, the one that most needs saying (statusLine). With no list there is
/// nothing for a problem to stand over: it is said where the list would be instead.
pub fn status_line(status: &Status) -> StatusLine {
    if let Some(problem) = status.problem.as_ref().filter(|_| status.shown > 0) {
        return StatusLine::Problem { text: problem.text.clone(), action: problem_action(problem, status) };
    }
    if let Some(building) = &status.building {
        let fraction = building.total.filter(|t| *t > 0).map(|total| (building.done as f64 / total as f64).min(1.));
        return StatusLine::Building { text: building.text.clone(), fraction };
    }
    if let Some(preparing) = &status.preparing {
        let fraction = if preparing.target > 0 { (preparing.ready as f64 / preparing.target as f64).min(1.) } else { 0. };
        return StatusLine::Preparing { text: preparing.text.clone(), fraction };
    }
    // The list filling in, song by song as each is confirmed: the same line a build has.
    if let Some(filling) = &status.filling {
        let fraction = (filling.total > 0).then(|| (filling.known as f64 / filling.total as f64).min(1.));
        return StatusLine::Building { text: filling.text.clone(), fraction };
    }
    if let Some(waiting) = &status.waiting {
        return StatusLine::Waiting { text: waiting.text.clone() };
    }
    StatusLine::None
}

/// What stands at the foot of a list that has songs on it (listFoot).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListFoot {
    None,
    Finding,
    FindMore,
}

pub fn list_foot(status: &Status, shown: usize) -> ListFoot {
    if shown == 0 || status.vacancies <= 0 {
        return ListFoot::None;
    }
    if status.building.is_some() || status.filling.is_some() { ListFoot::Finding } else { ListFoot::FindMore }
}

/// What is drawn where the list would be, when it has no songs (emptyShows).
#[derive(Clone, Debug, PartialEq)]
pub enum EmptyShows {
    Skeleton,
    Problem { text: String, action: Option<Action> },
    None,
}

pub fn empty_shows(status: &Status) -> EmptyShows {
    // Songs chosen and being confirmed, none yet: a list on its way, drawn as one.
    if status.filling.is_some() {
        return EmptyShows::Skeleton;
    }
    if let Some(problem) = &status.problem {
        return EmptyShows::Problem { text: problem.text.clone(), action: problem_action(problem, status) };
    }
    if status.building.is_some() || status.preparing.is_some() {
        return EmptyShows::Skeleton;
    }
    if status.unconfirmed > 0
        && let Some(waiting) = status.waiting.as_ref().filter(|w| w.reason != WaitingReason::Wifi)
    {
        return EmptyShows::Problem {
            text: waiting.text.clone(),
            action: (waiting.reason == WaitingReason::Later).then_some(Action::FindMore),
        };
    }
    EmptyShows::None
}

/// How many places of a short list are empty, as the foot says it (empty.short).
pub fn short_said(missing: i64) -> String {
    #[derive(Deserialize, Default, Clone)]
    struct Empty {
        short: Counted,
    }
    #[derive(Deserialize, Default, Clone)]
    struct Said {
        empty: Empty,
    }
    crate::words::part::<Said>("discover").empty.short.say(missing)
}

#[cfg(test)]
mod tests {
    //! The cases of the phone's show.test.ts, read against its own words.
    use super::*;

    #[test]
    fn a_length_is_minutes_and_seconds() {
        assert_eq!(duration_label(Some(187.4)), "3:07");
        assert_eq!(duration_label(Some(0.)), "");
        assert_eq!(duration_label(None), "");
        assert_eq!(duration_label(Some(59.5)), "1:00");
    }
}
