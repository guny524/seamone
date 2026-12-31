//! 미리듣기에서만 시간축을 줄인다. 출력 장치의 시계와 검수용 원본은 그대로 둔다.
use seamone_core::{playback::PreviewSpeed, review::SampleRange};

pub(crate) struct Clock {
    range: SampleRange,
    frames: u64,
}

impl Clock {
    pub(crate) fn source_position(&self, at: u64) -> u64 {
        let frame = at.saturating_sub(self.range.start).min(self.frames);
        self.range.start + frame * (self.range.end - self.range.start) / self.frames
    }

    pub(crate) fn output_position(&self, at: u64) -> Result<u64, String> {
        if !(self.range.start..=self.range.end).contains(&at) {
            return Err("미리듣기 구간 밖으로 이동할 수 없습니다.".into());
        }
        let sample = at - self.range.start;
        Ok(self.range.start + sample * self.frames / (self.range.end - self.range.start))
    }
}

pub(super) fn time_stretch(
    samples: Vec<f32>,
    range: SampleRange,
    speed: PreviewSpeed,
) -> Result<(Vec<f32>, Clock), String> {
    let count = u64::try_from(samples.len()).map_err(|error| error.to_string())?;
    if range.end.checked_sub(range.start) != Some(count) || count == 0 {
        return Err("미리듣기 구간과 실제 음성 길이가 다릅니다.".into());
    }
    let (numerator, denominator) = match speed {
        PreviewSpeed::Normal => {
            return Ok((
                samples,
                Clock {
                    range,
                    frames: count,
                },
            ));
        }
        PreviewSpeed::OnePointTwo => (6, 5),
        PreviewSpeed::OnePointFive => (3, 2),
    };
    let frames = (count * denominator).div_ceil(numerator);
    let target = usize::try_from(frames).map_err(|error| error.to_string())?;
    Ok((overlap_add(&samples, target), Clock { range, frames }))
}

const HOP: usize = 160;
const SEARCH: usize = HOP / 2;

fn overlap_add(input: &[f32], target: usize) -> Vec<f32> {
    let stride = f32::from(u16::try_from(HOP).unwrap_or(1));
    let mut output = Vec::with_capacity(target);
    if target <= HOP {
        output.extend((0..target).map(|i| input[i * input.len() / target]));
        return output;
    }
    output.extend_from_slice(&input[..HOP]);
    while output.len() < target {
        let offset = output.len() - HOP;
        let width = (target - output.len()).min(HOP);
        let last = input.len() - HOP - width;
        let start = if output.len() + width == target {
            last
        } else if offset == 0 {
            0
        } else {
            let ideal =
                usize::try_from((offset as u128) * (input.len() as u128) / (target as u128))
                    .unwrap_or(last)
                    .min(last);
            best_match(input, &output[offset..], ideal, last)
        };
        let window = &input[start..start + HOP + width];
        for (index, (left, right)) in output[offset..].iter_mut().zip(window).enumerate() {
            let weight = f32::from(u16::try_from(index).unwrap_or_default()) / stride;
            *left += (*right - *left) * weight;
        }
        output.extend_from_slice(&window[HOP..]);
    }
    output
}

fn best_match(input: &[f32], tail: &[f32], ideal: usize, last: usize) -> usize {
    let score = |at: usize| {
        tail.iter()
            .zip(&input[at..])
            .step_by(4)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>()
    };
    let mut best = ideal;
    let mut cost = score(ideal);
    for at in ideal.saturating_sub(SEARCH)..=(ideal + SEARCH).min(last) {
        if cost == 0.0 {
            break;
        }
        let candidate = score(at);
        if candidate < cost {
            best = at;
            cost = candidate;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_stays_on_the_original_clock_and_keeps_a_periodic_tone() {
        for (speed, frames) in [
            (PreviewSpeed::Normal, 24_000),
            (PreviewSpeed::OnePointTwo, 20_000),
            (PreviewSpeed::OnePointFive, 16_000),
        ] {
            let source: Vec<f32> = (0..24_000)
                .map(|n| if n % 80 < 40 { 0.75 } else { -0.75 })
                .collect();
            let range = SampleRange {
                start: 4_800,
                end: 28_800,
            };
            let (data, clock) = time_stretch(source, range, speed).unwrap();
            assert_eq!(data.len(), frames);
            let cycles = data
                .windows(2)
                .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
                .count();
            assert!(cycles.abs_diff(frames / 80) <= 2);
            assert_eq!(clock.source_position(4_800 + clock.frames / 2), 16_800);
            assert_eq!(clock.source_position(4_800 + clock.frames), 28_800);
            assert_eq!(
                clock.output_position(16_800).unwrap(),
                4_800 + clock.frames / 2
            );
            assert!(clock.output_position(4_799).is_err());
            assert!(clock.output_position(28_801).is_err());
        }
    }

    #[test]
    fn small_and_uneven_clips_preserve_the_exact_end() {
        for count in [1, 2, 159, 160, 161, 240, 241, 319, 320, 321, 481, 1001] {
            let range = SampleRange {
                start: 10,
                end: 10 + count,
            };
            let (data, clock) = time_stretch(
                vec![0.25; usize::try_from(count).unwrap()],
                range,
                PreviewSpeed::OnePointFive,
            )
            .unwrap();
            assert_eq!(
                data,
                vec![0.25; usize::try_from((count * 2).div_ceil(3)).unwrap()]
            );
            assert_eq!(clock.source_position(10 + clock.frames), range.end);
            assert_eq!(clock.output_position(range.end).unwrap(), 10 + clock.frames);
        }
    }
}
