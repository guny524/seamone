//! 동의한 사용자가 같은 입력칸에서 바꾼 받아쓰기 범위만 정리본 초안 후보로 보관한다.
use crate::{LibraryService, store::Store};
use seamone_core::{
    insert::Delivery,
    review::{MAX_TEXT_BYTES, validate_text},
};
use std::{
    ops::Range,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

pub(super) trait Field {
    type Id: Eq;
    fn current(&mut self) -> Option<Self::Id>;
    fn selection(&self) -> Option<(usize, Range<usize>)>;
    fn text(&self, range: Range<usize>) -> Option<String>;
}

pub(super) struct Watch {
    generation: Weak<AtomicU64>,
    version: u64,
    store: Weak<Mutex<Store>>,
    recording: String,
}

impl Watch {
    pub(super) fn new(service: &LibraryService, recording: &str) -> Self {
        let generation = &service.keyboard.generation;
        Self {
            generation: Arc::downgrade(generation),
            version: generation.load(Ordering::Acquire),
            store: Arc::downgrade(&service.store),
            recording: recording.to_owned(),
        }
    }

    fn active(&self) -> bool {
        self.generation
            .upgrade()
            .is_some_and(|generation| generation.load(Ordering::Acquire) == self.version)
    }

    pub(super) fn before<F: Field>(
        self,
        field: &mut F,
        original: F::Id,
        inserted: &str,
    ) -> Option<Observation<F::Id>> {
        if !self.active() || validate_text(inserted).is_err() || field.current()? != original {
            return None;
        }
        let (length, selection) = field.selection()?;
        let suffix = length.checked_sub(selection.end)?;
        if selection.start > selection.end {
            return None;
        }
        Some(Observation {
            watch: self,
            original,
            start: selection.start,
            suffix,
            inserted: inserted.to_owned(),
            previous: None,
        })
    }

    fn save(&self, text: Option<&str>) -> bool {
        let Some(store) = self.store.upgrade() else {
            return false;
        };
        let Ok(store) = store.lock() else {
            return false;
        };
        self.active() && store.save_field_draft(&self.recording, text).is_ok()
    }
}

pub(super) struct Observation<I> {
    watch: Watch,
    original: I,
    start: usize,
    suffix: usize,
    inserted: String,
    previous: Option<Sample>,
}

struct Sample {
    text: String,
    selected_all: bool,
    tail_units: usize,
}

impl Sample {
    fn continues(&self, previous: &Self) -> bool {
        let current = self.text.trim();
        let old = previous.text.trim();
        if previous.selected_all
            || current.starts_with(old)
            || old.starts_with(current)
            || current.split_whitespace().next() == old.split_whitespace().next()
        {
            return true;
        }
        self.tail_units > 0
            && self
                .text
                .chars()
                .rev()
                .zip(previous.text.chars().rev())
                .take_while(|(new, old)| new == old)
                .map(|(character, _)| character.len_utf16())
                .sum::<usize>()
                >= self.tail_units
    }
}

impl<I: Eq> Observation<I> {
    fn read(&self, field: &mut impl Field<Id = I>) -> Option<Sample> {
        if !self.watch.active() || field.current()? != self.original {
            return None;
        }
        let (length, selection) = field.selection()?;
        let end = length.checked_sub(self.suffix)?;
        let units = end.checked_sub(self.start)?;
        if units == 0
            || units > MAX_TEXT_BYTES
            || selection.start < self.start
            || selection.end > end
            || selection.start > selection.end
            || self.previous.is_none()
                && (units != self.inserted.encode_utf16().count() || selection != (end..end))
            || !self.watch.active()
        {
            return None;
        }
        let text = field.text(self.start..end)?;
        if text.encode_utf16().count() != units
            || validate_text(&text).is_err()
            || !self.watch.active()
            || field.current()? != self.original
            || field.selection()? != (length, selection.clone())
        {
            return None;
        }
        Some(Sample {
            text,
            selected_all: selection == (self.start..end),
            tail_units: end - selection.end,
        })
    }

    pub(super) fn sample(&mut self, field: &mut impl Field<Id = I>, delivery: Delivery) -> bool {
        if !matches!(delivery, Delivery::Inserted | Delivery::Pasted) {
            return false;
        }
        let Some(sample) = self.read(field) else {
            return false;
        };
        let accepted = match self.previous.as_ref() {
            None => sample.text == self.inserted,
            Some(previous) => {
                sample.text == previous.text
                    || sample.continues(previous)
                        && self
                            .watch
                            .save((sample.text != self.inserted).then_some(&sample.text))
            }
        };
        if accepted {
            self.previous = Some(sample);
        }
        accepted
    }
}

#[cfg(target_os = "macos")]
impl Field for crate::insert::macos::Mac {
    type Id = <Self as seamone_core::insert::Target>::Identity;

    fn current(&mut self) -> Option<Self::Id> {
        use seamone_core::insert::{Focus, Target};
        if !self.trusted() || self.focus() == Focus::None {
            return None;
        }
        self.identity()
    }

    fn selection(&self) -> Option<(usize, Range<usize>)> {
        self.selected_range()
    }

    fn text(&self, range: Range<usize>) -> Option<String> {
        self.range_text(range)
    }
}
