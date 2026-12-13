use seamone_core::{
    TimedText, TranscriptSegment,
    review::{MAX_TEXT_BYTES, SampleRange},
    valid_alignment,
};

const MAX_ANCHOR_UNITS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Admission {
    Unowned,
    Kept,
    ReconciledAway,
}

pub(super) struct Candidate {
    segment: TranscriptSegment,
    range: SampleRange,
    admission: Admission,
}

impl Candidate {
    pub(super) const fn new(segment: TranscriptSegment, range: SampleRange, keep: bool) -> Self {
        Self {
            segment,
            range,
            admission: if keep {
                Admission::Kept
            } else {
                Admission::Unowned
            },
        }
    }

    pub(super) fn accepted(self) -> Option<TranscriptSegment> {
        (self.admission == Admission::Kept).then_some(self.segment)
    }

    fn crosses(&self, seam: u64) -> bool {
        self.admission != Admission::ReconciledAway
            && self.range.start < seam
            && seam < self.range.end
    }
}

pub(super) fn reconcile(
    previous: &mut [Candidate],
    current: &mut [Candidate],
    seam: u64,
    total: u64,
) {
    let (Some(left), Some(right)) = (
        unique_crossing(previous, seam),
        unique_crossing(current, seam),
    ) else {
        return;
    };
    if left.segment.speaker != right.segment.speaker {
        return;
    }
    if same_utterance(left, right) {
        keep_one(left, right);
    } else if left.admission == Admission::Kept && right.admission == Admission::Kept {
        join_at_timed_word(left, right, total);
    }
}

fn unique_crossing(candidates: &mut [Candidate], seam: u64) -> Option<&mut Candidate> {
    let mut crossing = candidates.iter_mut().filter(|c| c.crosses(seam));
    let first = crossing.next()?;
    crossing.next().is_none().then_some(first)
}

fn same_utterance(left: &Candidate, right: &Candidate) -> bool {
    if left.segment.text != right.segment.text || left.segment.text.trim().is_empty() {
        return false;
    }
    match (&left.segment.timing, &right.segment.timing) {
        (Some(a), Some(b)) => same_units(a, b),
        _ if left.admission == Admission::Unowned && right.admission == Admission::Unowned => {
            overlap(left.range, right.range) >= min_length(left.range, right.range).div_ceil(3)
        }
        _ => false,
    }
}

fn keep_one(left: &mut Candidate, right: &mut Candidate) {
    let prefer_right = if left.admission == right.admission {
        left.segment.timing.is_none() && right.segment.timing.is_some()
    } else {
        right.admission == Admission::Kept
    };
    (left.admission, right.admission) = if prefer_right {
        (Admission::ReconciledAway, Admission::Kept)
    } else {
        (Admission::Kept, Admission::ReconciledAway)
    };
}

fn same_units(left: &[TimedText], right: &[TimedText]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(a, b)| {
            a.text == b.text
                && overlap(a.range, b.range) >= min_length(a.range, b.range).div_ceil(2)
        })
}

fn same_time(left: &TimedText, right: &TimedText) -> bool {
    overlap(left.range, right.range) >= min_length(left.range, right.range).div_ceil(2)
}

fn overlap(a: SampleRange, b: SampleRange) -> u64 {
    a.end.min(b.end).saturating_sub(a.start.max(b.start))
}

fn min_length(a: SampleRange, b: SampleRange) -> u64 {
    (a.end - a.start).min(b.end - b.start)
}

fn join_at_timed_word(left: &mut Candidate, right: &mut Candidate, total: u64) {
    let (Some(a), Some(b)) = (&mut left.segment.timing, &right.segment.timing) else {
        return;
    };
    let Some(shared) = unique_timed_anchor(a, b) else {
        return;
    };
    let range = SampleRange {
        start: left.range.start,
        end: left.range.end.max(right.range.end),
    };
    if range.validate(total).is_err() {
        return;
    }
    let tail = &b[shared..];
    let mut text = left.segment.text.clone();
    text.extend(tail.iter().map(|unit| unit.text.as_str()));
    if text.len() > MAX_TEXT_BYTES {
        return;
    }
    let old_count = a.len();
    a.extend_from_slice(tail);
    if !valid_alignment(a, &text, range) {
        a.truncate(old_count);
        return;
    }
    left.segment.text = text;
    left.segment.end_ms = left.segment.end_ms.max(right.segment.end_ms);
    left.range = range;
    right.admission = Admission::ReconciledAway;
}

fn unique_timed_anchor(left: &[TimedText], right: &[TimedText]) -> Option<usize> {
    let limit = left
        .len()
        .min(right.len())
        .saturating_sub(1)
        .min(MAX_ANCHOR_UNITS);
    let mut valid = (1..=limit).filter(|&size| {
        let left_start = left.len() - size;
        let first_left = &left[left_start];
        let first_right = &right[0];
        let word = first_left.text.trim_start();
        !word.is_empty()
            && (first_left.text.starts_with(char::is_whitespace)
                || left[left_start - 1].text.ends_with(char::is_whitespace))
            && right[size].text.starts_with(char::is_whitespace)
            && word == first_right.text.trim_start()
            && same_time(first_left, first_right)
            && same_units(&left[left_start + 1..], &right[1..size])
    });
    let first = valid.next()?;
    valid.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(start: u64, end: u64, keep: bool) -> Candidate {
        let range = SampleRange { start, end };
        let mut segment = TranscriptSegment::new(start, end, "배포");
        segment.timing = Some(vec![TimedText {
            range,
            text: "배포".to_owned(),
        }]);
        Candidate::new(segment, range, keep)
    }

    #[test]
    fn a_discarded_candidate_cannot_reappear_at_a_second_seam() {
        let mut left = [candidate(10, 90, true)];
        let mut middle = [candidate(40, 150, false)];
        let mut right = [candidate(90, 160, false)];
        reconcile(&mut left, &mut middle, 50, 200);
        reconcile(&mut middle, &mut right, 100, 200);
        assert!(left.into_iter().next().unwrap().accepted().is_some());
        assert!(middle.into_iter().next().unwrap().accepted().is_none());
        assert!(right.into_iter().next().unwrap().accepted().is_none());
    }
}
