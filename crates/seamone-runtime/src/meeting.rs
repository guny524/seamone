use hound::WavReader;
use seamone_asr::Transcriber;
use seamone_core::{
    TranscriptSegment,
    review::{SAMPLE_RATE, SampleRange},
    valid_alignment,
};
use std::io::{Read, Seek};

mod seam;
use seam::Candidate;

const SAMPLES_PER_MS: u64 = SAMPLE_RATE / 1_000;
const WINDOW: u64 = 60 * SAMPLE_RATE;
const CONTEXT: u64 = 2 * SAMPLE_RATE;
const OWNED: u64 = WINDOW - 2 * CONTEXT;

pub fn transcribe(
    engine: &mut dyn Transcriber,
    mut source: WavReader<impl Read + Seek>,
    total: u64,
) -> Result<Vec<TranscriptSegment>, String> {
    let mut audio = Vec::new();
    let mut read = |from: u64, to: u64| {
        let start = u32::try_from(from).map_err(|e| e.to_string())?;
        let len = usize::try_from(to - from).map_err(|e| e.to_string())?;
        source.seek(start).map_err(|e| e.to_string())?;
        audio.clear();
        for sample in source.samples::<i16>().take(len) {
            audio.push(f32::from(sample.map_err(|e| e.to_string())?) / 32_768.0);
        }
        if audio.len() != len {
            return Err("녹음이 중간에서 잘렸습니다.".to_owned());
        }
        engine
            .transcribe(&audio, Some("ko"))
            .map_err(|e| e.to_string())
    };
    if total <= WINDOW {
        return read(0, total);
    }
    let mut result = Vec::new();
    let mut previous = Vec::new();
    let mut owned_start = 0;
    while owned_start < total {
        let owned_end = owned_start.saturating_add(OWNED).min(total);
        let start = owned_start.saturating_sub(CONTEXT);
        let end = owned_end.saturating_add(CONTEXT).min(total);
        let mut current = read(start, end)?
            .into_iter()
            .map(|segment| normalize(segment, start, end, owned_start..owned_end))
            .collect::<Result<Vec<_>, _>>()?;
        seam::reconcile(&mut previous, &mut current, owned_start, total);
        result.extend(previous.into_iter().filter_map(Candidate::accepted));
        previous = current;
        owned_start = owned_end;
    }
    result.extend(previous.into_iter().filter_map(Candidate::accepted));
    result.sort_by_key(|s| s.start_ms);
    Ok(result)
}

fn normalize(
    mut segment: TranscriptSegment,
    start: u64,
    end: u64,
    owned: std::ops::Range<u64>,
) -> Result<Candidate, String> {
    if segment.start_ms > segment.end_ms {
        return Err("받아쓰기 엔진이 잘못된 조각을 돌려줬습니다.".into());
    }
    let local = SampleRange::from_millis(segment.start_ms, segment.end_ms, end - start)
        .map_err(|e| e.to_string())?;
    let range = SampleRange {
        start: start + local.start,
        end: start + local.end,
    };
    let center = range.start + (range.end - range.start) / 2;
    segment.start_ms = range.start / SAMPLES_PER_MS;
    segment.end_ms = range.end.div_ceil(SAMPLES_PER_MS);
    segment.timing = segment.timing.take().and_then(|mut timing| {
        if !valid_alignment(&timing, &segment.text, local) {
            return None;
        }
        for span in &mut timing {
            span.range.start += start;
            span.range.end += start;
        }
        Some(timing)
    });
    Ok(Candidate::new(segment, range, owned.contains(&center)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use seamone_asr::TranscribeError;
    use seamone_core::TimedText;
    use std::{fs::File, io::Write, path::Path};

    fn sparse_wav(path: &Path, samples: u64) {
        let mut file = File::create(path).unwrap();
        hound::WavWriter::new(&mut file, crate::audio::canonical_spec())
            .unwrap()
            .finalize()
            .unwrap();
        let bytes = u32::try_from(samples * 2).unwrap();
        file.seek(std::io::SeekFrom::Start(4)).unwrap();
        file.write_all(&(36 + bytes).to_le_bytes()).unwrap();
        file.seek(std::io::SeekFrom::Start(40)).unwrap();
        file.write_all(&bytes.to_le_bytes()).unwrap();
        file.set_len(u64::from(bytes) + 44).unwrap();
        let marker = 7_200_020 * SAMPLES_PER_MS;
        if marker < samples {
            file.seek(std::io::SeekFrom::Start(44 + 2 * marker))
                .unwrap();
            file.write_all(&i16::MAX.to_le_bytes()).unwrap();
        }
    }

    struct Probe {
        calls: usize,
        largest: usize,
    }

    impl Transcriber for Probe {
        fn transcribe(
            &mut self,
            audio: &[f32],
            _: Option<&str>,
        ) -> Result<Vec<TranscriptSegment>, TranscribeError> {
            let at = match self.calls {
                0 => 55_900,
                1 => 1_900,
                128 => 34_020,
                _ => 20,
            };
            self.calls += 1;
            self.largest = self.largest.max(audio.len());
            let end = at + 200;
            let mut s = TranscriptSegment::new(at, end, "회의");
            s.timing = Some(vec![TimedText {
                range: SampleRange::from_millis(at, end, u64::MAX).unwrap(),
                text: s.text.clone(),
            }]);
            Ok(vec![s])
        }
    }

    struct FailSecond {
        calls: usize,
    }

    impl Transcriber for FailSecond {
        fn transcribe(
            &mut self,
            _: &[f32],
            _: Option<&str>,
        ) -> Result<Vec<TranscriptSegment>, TranscribeError> {
            self.calls += 1;
            if self.calls == 2 {
                return Err(TranscribeError::Failed("둘째 구간 실패".into()));
            }
            Ok(vec![TranscriptSegment::new(0, 500, "시작")])
        }
    }

    #[test]
    fn a_later_engine_error_does_not_save_a_partial_transcript() {
        let root = crate::audio_input_tests::fixture();
        let path = root.path().join("retry.wav");
        sparse_wav(&path, WINDOW + SAMPLE_RATE);
        let mut store = crate::store::Store::open(&root.path().join("library")).unwrap();
        let info = store.import(&path).unwrap();
        let mut engine = FailSecond { calls: 0 };
        let error = store
            .transcribe(&info.id, &mut engine, "test", "synthetic")
            .unwrap_err();
        assert!(error.contains("둘째 구간 실패"));
        assert_eq!(store.segments(&info.id).unwrap(), []);
        assert!(store.transcription_source(&info.id).is_ok());
        let retry = store
            .transcribe(&info.id, &mut engine, "test", "synthetic")
            .unwrap();
        assert_eq!(retry.len(), 1);
    }

    #[test]
    fn reads_more_than_two_hours_in_bounded_windows_and_keeps_sample_positions() {
        let total = (2 * 3_600 + 17) * SAMPLE_RATE;
        let mut engine = Probe {
            calls: 0,
            largest: 0,
        };
        let root = crate::audio_input_tests::fixture();
        let path = root.path().join("synthetic-meeting.wav");
        sparse_wav(&path, total);
        let db = root.path().join("library");
        let mut store = crate::store::Store::open(&db).unwrap();
        let info = store.import(&path).unwrap();
        assert_eq!(info.samples, total);
        let segments = store
            .transcribe(&info.id, &mut engine, "test", "synthetic")
            .unwrap();
        drop(store);
        let reopened = crate::store::Store::open(&db).unwrap();
        assert_eq!(reopened.segments(&info.id).unwrap(), segments);
        let bytes = reopened
            .audio
            .range_wav(&info.id, segments[1].range, total)
            .unwrap();
        let mut preview = WavReader::new(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(preview.samples::<i16>().next().unwrap().unwrap(), i16::MAX);
        assert_eq!(engine.calls as u64, total.div_ceil(OWNED));
        assert_eq!(engine.largest as u64, WINDOW);
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[1].range.start, 7_200_020 * SAMPLES_PER_MS);
        assert_eq!(
            segments[1].machine_timing.as_ref().unwrap()[0].range.start,
            7_200_020 * SAMPLES_PER_MS
        );
        assert_eq!(
            segments[0].range,
            SampleRange {
                start: 55_900 * SAMPLES_PER_MS,
                end: 56_100 * SAMPLES_PER_MS
            }
        );
        assert_eq!(
            segments[0].machine_timing.as_ref().unwrap()[0].range.start,
            55_900 * SAMPLES_PER_MS
        );
    }
}

#[cfg(test)]
mod seam_tests {
    use super::*;
    use seamone_asr::TranscribeError;
    use seamone_core::TimedText;

    struct TwoChunks(std::vec::IntoIter<TranscriptSegment>);

    impl Transcriber for TwoChunks {
        fn transcribe(
            &mut self,
            _: &[f32],
            _: Option<&str>,
        ) -> Result<Vec<TranscriptSegment>, TranscribeError> {
            Ok(self.0.next().into_iter().collect())
        }
    }

    fn saved(
        first: TranscriptSegment,
        second: TranscriptSegment,
    ) -> Vec<seamone_core::review::Segment> {
        let root = crate::audio_input_tests::fixture();
        let path = root.path().join("fixture.wav");
        let library = root.path().join("library");
        let mut wave = hound::WavWriter::create(&path, crate::audio::canonical_spec()).unwrap();
        for _ in 0..WINDOW + 16 {
            wave.write_sample(0_i16).unwrap();
        }
        wave.finalize().unwrap();
        let mut store = crate::store::Store::open(&library).unwrap();
        let info = store.import(&path).unwrap();
        let mut engine = TwoChunks(vec![first, second].into_iter());
        store
            .transcribe(&info.id, &mut engine, "fixture", "synthetic")
            .unwrap();
        drop(store);
        crate::store::Store::open(&library)
            .unwrap()
            .segments(&info.id)
            .unwrap()
    }

    fn words(segments: Vec<seamone_core::review::Segment>) -> String {
        segments
            .into_iter()
            .map(|segment| segment.machine_text)
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn timed(start: u64, end: u64, units: &[(u64, u64, &str)]) -> TranscriptSegment {
        let mut segment =
            TranscriptSegment::new(start, end, units.iter().map(|x| x.2).collect::<String>());
        segment.timing = Some(
            units
                .iter()
                .map(|&(a, b, text)| TimedText {
                    text: text.to_owned(),
                    range: SampleRange::from_millis(a, b, u64::MAX).unwrap(),
                })
                .collect(),
        );
        segment
    }

    #[test]
    fn shared_phrase_is_retained_once_when_both_midpoints_claim_it() {
        assert_eq!(
            words(saved(
                timed(55_620, 56_300, &[(55_960, 56_140, "배포")]),
                timed(1_950, 2_650, &[(1_980, 2_160, "배포")]),
            )),
            "배포"
        );
    }

    #[test]
    fn keeps_overlapping_segments_when_repeated_words_align_to_different_audio() {
        assert_eq!(
            words(saved(
                timed(55_620, 56_300, &[(55_650, 55_850, "배포")]),
                timed(1_950, 2_650, &[(2_350, 2_550, "배포")]),
            )),
            "배포 배포"
        );
    }

    #[test]
    fn keeps_same_text_without_word_timing_when_both_midpoints_own_it() {
        assert_eq!(
            words(saved(
                TranscriptSegment::new(55_620, 56_300, "배포"),
                TranscriptSegment::new(1_950, 2_650, "배포"),
            )),
            "배포 배포"
        );
    }

    #[test]
    fn does_not_guess_a_shared_word_without_word_timing() {
        assert_eq!(
            words(saved(
                TranscriptSegment::new(55_620, 56_300, "판교 배포"),
                TranscriptSegment::new(1_950, 2_650, "배포 확인"),
            )),
            "판교 배포 배포 확인"
        );
    }

    #[test]
    fn unequal_seam_should_not_duplicate_the_same_word() {
        let joined = saved(
            timed(
                55_620,
                56_300,
                &[(55_630, 55_850, "판교"), (55_980, 56_160, " 배포")],
            ),
            timed(
                1_950,
                2_650,
                &[(1_990, 2_170, "배포"), (2_300, 2_600, " 확인")],
            ),
        );
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].machine_text, "판교 배포 확인");
        let timing = joined[0].machine_timing.as_ref().unwrap();
        assert_eq!(timing.len(), 3);
        assert_eq!(timing[2].range.start, 900_800);
    }

    #[test]
    fn unequal_seam_should_not_drop_the_only_word() {
        assert_eq!(
            words(saved(
                TranscriptSegment::new(55_900, 56_600, "배포"),
                TranscriptSegment::new(1_600, 2_100, "배포"),
            )),
            "배포"
        );
    }

    #[test]
    fn preserves_distinct_repeats_and_persists_absolute_token_timing() {
        let mut second = TranscriptSegment::new(2_010, 2_300, "배포");
        second.timing = Some(vec![TimedText {
            text: "배포".to_owned(),
            range: SampleRange::from_millis(2_020, 2_200, u64::MAX).unwrap(),
        }]);
        let got = saved(TranscriptSegment::new(55_700, 55_920, "배포"), second);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].machine_text, "배포");
        assert_eq!(got[1].machine_text, "배포");
        assert_eq!(
            got[1].machine_timing.as_ref().unwrap()[0].range.start,
            896_320
        );
    }

    #[test]
    fn preserves_distinct_numbers() {
        assert_eq!(
            words(saved(
                TranscriptSegment::new(55_700, 55_920, "15"),
                TranscriptSegment::new(2_060, 2_200, "50"),
            )),
            "15 50"
        );
    }
}
