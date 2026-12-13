//! Tracks source samples as the device requests output frames.

use num_traits::ToPrimitive;
use seamone_core::{
    playback::{Action, State},
    review::SAMPLE_RATE,
};

pub(super) struct Cursor {
    source: Vec<i16>,
    rate: u32,
    channels: usize,
    offset: u64,
    state: State,
}

impl Cursor {
    pub(super) fn new(source: Vec<i16>, rate: u32, channels: u16) -> Result<Self, String> {
        if source.is_empty() || rate == 0 || channels == 0 {
            return Err("음성 재생 범위나 출력 장치 형식이 잘못됐습니다.".into());
        }
        Ok(Self {
            source,
            rate,
            channels: usize::from(channels),
            offset: 0,
            state: State::Playing,
        })
    }

    fn end(&self) -> u64 {
        self.source.len() as u64 * u64::from(self.rate)
    }

    pub(super) fn apply(&mut self, action: Action) {
        match action {
            Action::Play => {
                if self.offset == self.end() {
                    self.offset = 0;
                }
                self.state = State::Playing;
            }
            Action::Pause | Action::Stop => self.state = State::Paused,
            Action::Seek { at } => {
                self.offset = (at * u64::from(self.rate)).min(self.end());
                if self.state == State::Finished {
                    self.state = State::Paused;
                }
            }
        }
    }

    pub(super) fn fill_output<T: Copy>(
        &mut self,
        output: &mut [T],
        convert: impl Fn(f32) -> T,
    ) -> (u64, State) {
        output.fill(convert(0.0));
        if self.state == State::Playing && self.offset == self.end() {
            self.state = State::Finished;
        }
        let position = self.offset / u64::from(self.rate);
        if self.state == State::Playing {
            for frame in output.chunks_exact_mut(self.channels) {
                let index = self.offset / u64::from(self.rate);
                let Ok(index) = usize::try_from(index) else {
                    break;
                };
                let Some(first) = self.source.get(index).copied() else {
                    break;
                };
                let second = self.source.get(index + 1).copied().unwrap_or(first);
                let fraction = (self.offset % u64::from(self.rate)).to_f32().unwrap_or(0.0)
                    / self.rate.to_f32().unwrap_or(1.0);
                let sample = (f32::from(first) + (f32::from(second) - f32::from(first)) * fraction)
                    / 32_768.0;
                frame.fill(convert(sample));
                self.offset = (self.offset + SAMPLE_RATE).min(self.end());
            }
        }
        (position, self.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plays_and_resamples_mono_on_the_original_timeline() {
        let mut cursor = Cursor::new(vec![0, 16_384, -16_384], 32_000, 2).unwrap();
        let mut output = [f32::NAN; 8];
        assert_eq!(
            cursor.fill_output(&mut output, |sample| sample),
            (0, State::Playing)
        );
        assert_eq!(output, [0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.0, 0.0]);
        assert_eq!(
            cursor.fill_output(&mut output, |sample| sample),
            (2, State::Playing)
        );
        assert_eq!(output, [-0.5, -0.5, -0.5, -0.5, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(
            cursor.fill_output(&mut output, |sample| sample),
            (3, State::Finished)
        );
        assert_eq!(output, [0.0; 8]);
    }

    #[test]
    fn pause_seek_and_replay_use_source_sample_positions() {
        let mut cursor = Cursor::new(vec![0, 16_384, -16_384], 16_000, 1).unwrap();
        let mut output = [0.0; 2];
        cursor.apply(Action::Pause);
        cursor.apply(Action::Seek { at: 1 });
        assert_eq!(
            cursor.fill_output(&mut output, |sample| sample),
            (1, State::Paused)
        );
        assert_eq!(output, [0.0; 2]);
        cursor.apply(Action::Play);
        assert_eq!(
            cursor.fill_output(&mut output, |sample| sample),
            (1, State::Playing)
        );
        assert_eq!(output, [0.5, -0.5]);
        cursor.apply(Action::Play);
        assert_eq!(
            cursor.fill_output(&mut output, |sample| sample),
            (0, State::Playing)
        );
    }

    #[test]
    fn invalid_source_and_output_configuration_are_rejected() {
        assert!(Cursor::new(vec![], 16_000, 1).is_err());
        assert!(Cursor::new(vec![1], 0, 1).is_err());
        assert!(Cursor::new(vec![1], 16_000, 0).is_err());
    }
}
