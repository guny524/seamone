//! Review navigation is independent of async playback and persistence callbacks.
use crate::review::Segment;
#[cfg(test)]
use crate::review::Verdict;

use alloc::{string::String, vec::Vec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewMode {
    Browse,
    Binary,
    Correction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub id: String,
    pub revision: u64,
}

impl From<&Segment> for Frame {
    fn from(value: &Segment) -> Self {
        Self {
            id: value.id.clone(),
            revision: value.revision,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    pub frame: Frame,
    pub generation: u64,
    pub sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Ready,
    Loading(Ticket),
    Playing(Ticket),
    Listened(Ticket),
    Saving(Ticket),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewFlow {
    mode: ReviewMode,
    frames: Vec<Frame>,
    selected: usize,
    generation: u64,
    sequence: u64,
    phase: Phase,
}

impl Default for ReviewFlow {
    fn default() -> Self {
        Self {
            mode: ReviewMode::Browse,
            frames: Vec::new(),
            selected: 0,
            generation: 0,
            sequence: 0,
            phase: Phase::Ready,
        }
    }
}

impl ReviewFlow {
    pub fn start(&mut self, mode: ReviewMode, segments: &[Segment]) {
        self.exit();
        self.mode = mode;
        self.frames = segments
            .iter()
            .filter(|s| match mode {
                ReviewMode::Binary => {
                    s.verdict.is_none() && !s.needs_review() && s.text == s.machine_text
                }
                ReviewMode::Correction => s.awaits_correction(),
                ReviewMode::Browse => true,
            })
            .map(Frame::from)
            .collect();
    }

    fn focus(&mut self, index: usize) {
        self.selected = index;
        self.generation = self.generation.wrapping_add(1);
        self.phase = Phase::Ready;
    }

    #[must_use]
    pub fn can_select_correction(&self) -> bool {
        self.mode == ReviewMode::Correction
            && self.frames.len() > 1
            && !matches!(self.phase, Phase::Loading(_) | Phase::Saving(_))
    }

    /// Keep pending lines in recording order, even when their time spans coincide.
    pub fn select_correction(&mut self, target: &Frame) -> bool {
        if !self.can_select_correction() || self.frame() == Some(target) {
            return false;
        }
        let Some(index) = self.frames.iter().position(|frame| frame == target) else {
            return false;
        };
        self.focus(index);
        true
    }

    pub fn skip(&mut self) -> bool {
        if matches!(self.phase, Phase::Saving(_)) || self.frames.is_empty() {
            return false;
        }
        self.frames.remove(self.selected);
        self.focus(0);
        true
    }

    pub fn exit(&mut self) {
        self.mode = ReviewMode::Browse;
        self.frames.clear();
        self.focus(0);
    }

    #[must_use]
    pub fn mode(&self) -> ReviewMode {
        self.mode
    }
    #[must_use]
    pub fn frame(&self) -> Option<&Frame> {
        self.frames.get(self.selected)
    }
    #[must_use]
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.frames.len()
    }
    #[must_use]
    pub fn busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Loading(_) | Phase::Playing(_) | Phase::Saving(_)
        )
    }
    #[must_use]
    pub fn listened(&self) -> bool {
        matches!(self.phase, Phase::Listened(_))
    }

    fn ticket(&mut self) -> Option<Ticket> {
        self.sequence = self.sequence.wrapping_add(1);
        Some(Ticket {
            frame: self.frame()?.clone(),
            generation: self.generation,
            sequence: self.sequence,
        })
    }

    pub fn play(&mut self) -> Option<Ticket> {
        if self.busy() {
            return None;
        }
        let ticket = self.ticket()?;
        self.phase = Phase::Loading(ticket.clone());
        Some(ticket)
    }

    #[must_use]
    pub fn loading(&self, ticket: &Ticket) -> bool {
        matches!(&self.phase, Phase::Loading(active) if active == ticket)
    }

    pub fn loaded(&mut self, ticket: &Ticket) -> bool {
        if !self.loading(ticket) {
            return false;
        }
        self.phase = Phase::Playing(ticket.clone());
        true
    }

    pub fn ended(&mut self, ticket: &Ticket) -> bool {
        if !self.playing(ticket) {
            return false;
        }
        self.phase = Phase::Listened(ticket.clone());
        true
    }

    #[must_use]
    pub fn playing(&self, ticket: &Ticket) -> bool {
        matches!(&self.phase, Phase::Playing(active) if active == ticket)
    }

    pub fn playback_failed(&mut self, ticket: &Ticket) -> bool {
        if !self.loading(ticket)
            && !self.playing(ticket)
            && self.phase != Phase::Listened(ticket.clone())
        {
            return false;
        }
        self.phase = Phase::Ready;
        true
    }

    pub fn submit(&mut self, requires_listening: bool) -> Option<Ticket> {
        if self.busy() || (requires_listening && !self.listened()) {
            return None;
        }
        let ticket = self.ticket()?;
        self.phase = Phase::Saving(ticket.clone());
        Some(ticket)
    }

    /// Successful persistence is the only operation that advances the binary pass.
    pub fn saved(&mut self, ticket: &Ticket, saved: &Segment, advance: bool) -> bool {
        if self.phase != Phase::Saving(ticket.clone())
            || saved.id != ticket.frame.id
            || saved.revision < ticket.frame.revision
        {
            return false;
        }
        if advance {
            self.frames.remove(self.selected);
            self.focus(0);
        } else {
            self.frames[self.selected] = Frame::from(saved);
            self.phase = Phase::Ready;
        }
        true
    }

    pub fn save_failed(&mut self, ticket: &Ticket) -> bool {
        if self.phase != Phase::Saving(ticket.clone()) {
            return false;
        }
        self.phase = Phase::Ready;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{Action, Request, SampleRange};
    fn segment(id: &str) -> Segment {
        Segment {
            id: id.into(),
            recording_id: "r".into(),
            recording_revision: 1,
            revision: 1,
            range: SampleRange {
                start: 0,
                end: 16_000,
            },
            machine_text: "네".into(),
            machine_timing: None,
            text: "네".into(),
            verdict: None,
            needs_correction: false,
            error_marked_text: None,
            verified: None,
            speaker: None,
        }
    }
    #[test]
    fn only_same_frame_ended_unlocks_verdict_and_successful_write_advances() {
        let s = segment("s");
        let other = segment("other");
        let mut flow = ReviewFlow::default();
        flow.start(ReviewMode::Binary, &[s.clone(), other]);
        assert!(flow.submit(true).is_none());
        let play = flow.play().unwrap();
        assert!(!flow.ended(&play));
        assert!(flow.loaded(&play));
        assert!(flow.submit(true).is_none());
        assert!(flow.ended(&play));
        let write = flow.submit(true).unwrap();
        assert!(flow.submit(true).is_none());
        assert_eq!(flow.frame().unwrap().id, "s");
        assert!(flow.save_failed(&write));
        assert_eq!(flow.frame().unwrap().id, "s");
        let replay = flow.play().unwrap();
        flow.loaded(&replay);
        flow.ended(&replay);
        let write = flow.submit(true).unwrap();
        let saved = s
            .apply(
                &Request {
                    event_id: "e".into(),
                    segment_id: "s".into(),
                    expected_revision: 1,
                    action: Action::Judge {
                        verdict: Verdict::Yes,
                    },
                },
                16_000,
            )
            .unwrap();
        assert!(flow.saved(&write, &saved, true));
        assert_eq!(flow.frame().unwrap().id, "other");
        assert!(!flow.ended(&replay));
        assert!(flow.submit(true).is_none());
    }
    #[test]
    fn retrying_the_same_line_only_accepts_the_latest_play_request() {
        let mut flow = ReviewFlow::default();
        flow.start(ReviewMode::Binary, &[segment("s")]);
        let old = flow.play().unwrap();
        assert!(flow.playback_failed(&old));
        let retry = flow.play().unwrap();
        assert_eq!(old.frame, retry.frame);
        assert_eq!(old.generation, retry.generation);
        assert!(!flow.loading(&old));
        assert!(!flow.loaded(&old));
        assert!(!flow.playback_failed(&old));
        assert!(flow.loading(&retry));
        assert!(flow.loaded(&retry));
        assert!(!flow.loading(&retry));
    }
    #[test]
    fn exit_and_new_session_discard_late_callbacks() {
        let s = segment("s");
        let mut flow = ReviewFlow::default();
        flow.start(ReviewMode::Binary, std::slice::from_ref(&s));
        let old = flow.play().unwrap();
        flow.loaded(&old);
        flow.exit();
        flow.start(ReviewMode::Binary, &[s]);
        let new = flow.play().unwrap();
        assert!(!flow.loading(&old));
        assert!(flow.loading(&new));
        flow.loaded(&new);
        assert!(!flow.ended(&old));
        assert!(flow.ended(&new));
        assert!(!flow.ended(&old));
    }
    #[test]
    fn correction_draft_requires_listening_to_its_new_revision() {
        let mut s = segment("s");
        s.verdict = Some(Verdict::No);
        s.needs_correction = true;
        let mut flow = ReviewFlow::default();
        flow.start(ReviewMode::Correction, std::slice::from_ref(&s));
        let play = flow.play().unwrap();
        flow.loaded(&play);
        flow.ended(&play);
        let write = flow.submit(false).unwrap();
        let saved = s
            .apply(
                &Request {
                    event_id: "e".into(),
                    segment_id: "s".into(),
                    expected_revision: 1,
                    action: Action::SaveDraft { text: "예".into() },
                },
                16_000,
            )
            .unwrap();
        assert!(flow.saved(&write, &saved, false));
        assert!(flow.submit(true).is_none());
        assert!(!flow.ended(&play));
        let play = flow.play().unwrap();
        flow.loaded(&play);
        flow.ended(&play);
        assert!(flow.submit(true).is_some());
    }

    #[test]
    fn selecting_a_correction_preserves_order_and_only_advances_the_selected_revision() {
        let lines = ["a", "b", "c"].map(|id| Segment {
            needs_correction: true,
            ..segment(id)
        });
        let [a, b, c] = lines.each_ref().map(Frame::from);
        let mut flow = ReviewFlow::default();
        flow.start(ReviewMode::Correction, &lines);
        let loading = flow.play().unwrap();
        assert!(!flow.select_correction(&b));
        assert!(flow.loaded(&loading));
        assert!(flow.select_correction(&b));
        assert!(!flow.ended(&loading));
        let write = flow.submit(false).unwrap();
        assert_eq!(write.frame, b);
        assert!(!flow.select_correction(&a));
        let draft = lines[1]
            .apply(
                &Request {
                    event_id: "draft".into(),
                    segment_id: b.id.clone(),
                    expected_revision: b.revision,
                    action: Action::SaveDraft { text: "예".into() },
                },
                16_000,
            )
            .unwrap();
        assert!(flow.saved(&write, &draft, false));
        let updated = Frame::from(&draft);
        assert_eq!(flow.frame(), Some(&updated));
        assert_eq!(flow.frames(), &[a.clone(), updated.clone(), c.clone()]);
        assert!(flow.select_correction(&c));
        assert!(!flow.select_correction(&b));
        assert!(flow.skip());
        assert_eq!(flow.frames(), &[a.clone(), updated.clone()]);
        assert!(flow.select_correction(&updated));
        let play = flow.play().unwrap();
        assert!(flow.loaded(&play));
        assert!(flow.ended(&play));
        assert!(!flow.select_correction(&updated));
        let confirmation = flow.submit(true).unwrap();
        let confirmed = draft
            .apply(
                &Request {
                    event_id: "confirm".into(),
                    segment_id: updated.id,
                    expected_revision: updated.revision,
                    action: Action::ConfirmCorrection,
                },
                16_000,
            )
            .unwrap();
        assert!(flow.saved(&confirmation, &confirmed, true));
        assert_eq!(flow.frame(), Some(&a));
        assert_eq!(flow.remaining(), 1);
        assert!(!flow.listened());
    }

    #[test]
    fn only_the_correction_list_allows_direct_selection() {
        let lines = [segment("a"), segment("b")];
        let mut flow = ReviewFlow::default();
        for mode in [ReviewMode::Binary, ReviewMode::Browse] {
            flow.start(mode, &lines);
            assert!(!flow.select_correction(&Frame::from(&lines[1])));
            assert_eq!(flow.frame(), Some(&Frame::from(&lines[0])));
        }
    }

    #[test]
    fn a_device_error_revokes_only_the_matching_completed_playback() {
        let mut flow = ReviewFlow::default();
        flow.start(ReviewMode::Binary, &[segment("s")]);
        let first = flow.play().unwrap();
        assert!(flow.loaded(&first));
        assert!(flow.ended(&first));
        assert!(flow.playback_failed(&first));
        assert!(!flow.listened());
        assert!(flow.submit(true).is_none());
        let second = flow.play().unwrap();
        assert!(flow.loaded(&second));
        assert!(flow.ended(&second));
        assert!(!flow.playback_failed(&first));
        assert!(flow.listened());
    }

    #[test]
    fn failed_or_invalid_playback_can_advance_without_a_verdict() {
        let mut bad = segment("bad");
        bad.range.end = bad.range.start;
        let good = segment("good");
        let mut flow = ReviewFlow::default();
        flow.start(ReviewMode::Binary, &[bad.clone(), good]);
        let failed = flow.play().unwrap();
        flow.playback_failed(&failed);
        assert!(flow.skip());
        assert_eq!(flow.frame().unwrap().id, "good");
        assert!(!flow.ended(&failed));
        assert!(flow.submit(true).is_none());
        assert!(bad.verified.is_none());
        assert!(bad.verdict.is_none());
    }
}
