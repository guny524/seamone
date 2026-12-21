//! One local text-cleanup batch. Audio examples alone cannot label an edit.
//!
//! The store supplies a fresh, consistent snapshot for each attempt, including
//! the complete ordered transcript, the saved source revisions and the actual
//! recording language. It owns playback, file integrity and confirmation.
//! This check neither grants storage authority nor authorizes a later upload.

use crate::review::{EligibleExample, MAX_RECORDING_TEXT_BYTES, RecordingInfo, validate_text};
use alloc::{collections::BTreeSet, vec::Vec};

#[cfg(test)]
mod tests;

/// Implemented on the store's validated language type. Reuse the same
/// spacing rule that produced the saved original.
pub trait RecordingLanguage: Eq {
    fn separates_words(&self) -> bool;
}

/// A queue entry identifies the confirmed edit, never the text of a draft.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Request<'a> {
    pub recording_id: &'a str,
    pub edit_revision: u64,
}

/// The saved label and its complete source manifest in transcript order.
pub struct Edit<'a> {
    pub key: Request<'a>,
    pub recording_revision: u64,
    pub confirmed: bool,
    pub sources: &'a [(&'a str, u64)],
    pub original: &'a str,
    pub edited: &'a str,
}

/// The live recording and the label returned for one request in this read.
/// Count all segments independently, including drafts and unverified segments.
pub struct Snapshot<'a, L> {
    pub recording: &'a RecordingInfo,
    pub language: &'a L,
    pub segment_count: usize,
    pub verified: &'a [EligibleExample],
    pub edit: Edit<'a>,
}

/// Contains no training text, identifiers or storage errors.
#[derive(Debug, PartialEq, Eq)]
pub enum Rejection {
    Empty,
    DuplicateRecording,
    Language,
    Unconfirmed,
    Stale,
    InvalidText,
}

/// Only the checked text pairs and their shared language reach a trainer.
///
/// ```compile_fail
/// use seamone_core::{cleanup_training::Batch, review::EligibleExample};
/// fn train<L>(_: &Batch<'_, L>) {}
/// fn wrong(example: &EligibleExample) { train(example); }
/// ```
pub struct Batch<'a, L> {
    language: &'a L,
    pairs: Vec<(&'a str, &'a str)>,
}

impl<L> Batch<'_, L> {
    #[must_use]
    pub fn language(&self) -> &L {
        self.language
    }

    #[must_use]
    pub fn pairs(&self) -> &[(&str, &str)] {
        &self.pairs
    }
}

/// Load every requested recording from one store snapshot before training.
/// A missing or invalid row rejects the entire batch, including earlier rows.
///
/// ```compile_fail
/// use seamone_core::cleanup_training::with_batch;
/// let _ = with_batch(&"yue", &[], |_| None, |_| ());
/// ```
///
/// # Errors
/// Rejects empty, repeated, unconfirmed, stale or mixed-language input.
pub fn with_batch<'a, L: RecordingLanguage, T>(
    language: &'a L,
    requests: &[Request<'_>],
    mut load: impl FnMut(Request<'_>) -> Option<Snapshot<'a, L>>,
    train: impl FnOnce(&Batch<'_, L>) -> T,
) -> Result<T, Rejection> {
    if requests.is_empty() {
        return Err(Rejection::Empty);
    }
    let mut seen = BTreeSet::new();
    let mut pairs = Vec::with_capacity(requests.len());
    for &request in requests {
        if !seen.insert(request.recording_id) {
            return Err(Rejection::DuplicateRecording);
        }
        let row = load(request).ok_or(Rejection::Stale)?;
        if row.language != language {
            return Err(Rejection::Language);
        }
        row.check(request)?;
        pairs.push((row.edit.original, row.edit.edited));
    }
    Ok(train(&Batch { language, pairs }))
}

impl<L: RecordingLanguage> Snapshot<'_, L> {
    fn check(&self, request: Request<'_>) -> Result<(), Rejection> {
        let edit = &self.edit;
        if !edit.confirmed {
            return Err(Rejection::Unconfirmed);
        }
        if edit.key != request
            || request.edit_revision == 0
            || request.recording_id.trim().is_empty()
            || request.recording_id != self.recording.id
            || edit.recording_revision == 0
            || edit.recording_revision != self.recording.revision
            || self.segment_count == 0
            || self.segment_count != self.verified.len()
            || self.segment_count != edit.sources.len()
        {
            return Err(Rejection::Stale);
        }
        validate_text(edit.edited).map_err(|_| Rejection::InvalidText)?;
        let separator = if self.language.separates_words() {
            " "
        } else {
            ""
        };
        let mut remaining = edit.original;
        let mut ids = BTreeSet::new();
        let mut budget = MAX_RECORDING_TEXT_BYTES;
        let mut previous_start = 0;
        for (index, (example, &(id, revision))) in
            self.verified.iter().zip(edit.sources).enumerate()
        {
            let line = example.segment();
            if line.recording_id != self.recording.id
                || line.recording_revision != self.recording.revision
                || line.range.validate(self.recording.samples).is_err()
                || line.range.start < previous_start
                || id.trim().is_empty()
                || !ids.insert(id)
                || id != line.id
                || revision == 0
                || revision != line.revision
            {
                return Err(Rejection::Stale);
            }
            previous_start = line.range.start;
            budget = budget
                .checked_sub(line.text.len())
                .ok_or(Rejection::InvalidText)?;
            if index != 0 {
                remaining = remaining.strip_prefix(separator).ok_or(Rejection::Stale)?;
            }
            remaining = remaining
                .strip_prefix(line.text.trim())
                .ok_or(Rejection::Stale)?;
        }
        if remaining.is_empty() {
            Ok(())
        } else {
            Err(Rejection::Stale)
        }
    }
}
