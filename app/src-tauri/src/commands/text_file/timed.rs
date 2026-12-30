use seamone_core::review::{SAMPLE_RATE, SampleFraction, SampleRange, Segment, SegmentPage};
use std::fmt::{self, Write};

struct Line {
    id: String,
    range: SampleRange,
    speaker: Option<String>,
    text: String,
}

impl From<Segment> for Line {
    fn from(segment: Segment) -> Self {
        Self {
            id: segment.id,
            range: segment.range,
            speaker: segment.speaker,
            text: segment.text,
        }
    }
}

impl Line {
    fn order(&self) -> (u64, bool, Option<&str>, &str) {
        (
            self.range.start,
            self.speaker.is_none(),
            self.speaker.as_deref(),
            &self.id,
        )
    }
}

struct Time(u64);

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.0 / SAMPLE_RATE;
        write!(
            f,
            "{:02}:{:02}:{:02}.",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )?;
        write!(f, "{}", SampleFraction(self.0))
    }
}

fn single_line(text: &str) -> String {
    text.replace("\r\n", "\n").replace(
        [
            '\r', '\n', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
        ],
        " ",
    )
}

fn render(mut lines: Vec<Line>) -> String {
    lines.sort_unstable_by(|a, b| a.order().cmp(&b.order()));
    let mut output = String::new();
    for line in lines {
        if !output.is_empty() {
            output.push('\n');
        }
        let speaker = line.speaker.as_deref().unwrap_or("미확정");
        write!(
            output,
            "[{}–{}] [화자 {}] {}",
            Time(line.range.start),
            Time(line.range.end),
            single_line(speaker),
            single_line(&line.text)
        )
        .expect("문자열에 전사 한 줄을 쓴다");
    }
    output
}

pub(super) fn transcript(
    mut page: impl FnMut(u32) -> Result<SegmentPage, String>,
) -> Result<String, String> {
    let mut lines = Vec::new();
    let mut offset = 0;
    loop {
        let batch = page(offset)?;
        lines.extend(batch.segments.into_iter().map(Line::from));
        let Some(next) = batch.next_offset else {
            return Ok(render(lines));
        };
        offset = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str, start: u64, end: u64, speaker: Option<&str>, text: &str) -> Line {
        Line {
            id: id.into(),
            range: SampleRange { start, end },
            speaker: speaker.map(str::to_owned),
            text: text.into(),
        }
    }

    #[test]
    fn overlapping_speakers_keep_their_own_start_and_end() {
        let a = line(
            "a",
            192_000,
            220_800,
            Some("A"),
            "다음 회의는 금요일입니다.",
        );
        let b = line("b", 198_400, 225_600, Some("B"), "잠깐만요, 목요일이요.");
        assert_eq!(
            render(vec![b, a]),
            "[00:00:12.000–00:00:13.800] [화자 A] 다음 회의는 금요일입니다.\n\
             [00:00:12.400–00:00:14.100] [화자 B] 잠깐만요, 목요일이요."
        );
    }

    #[test]
    fn same_start_orders_speakers_then_ids_without_inventing_an_unknown_speaker() {
        let lines = vec![
            line("a", 0, 32, None, "둘 다?"),
            line("b", 0, 48, Some("B"), "세 번째"),
            line("d", 0, 16, Some("A"), "두 번째"),
            line("c", 0, 64, Some("A"), "첫 번째"),
        ];
        assert_eq!(
            render(lines),
            "[00:00:00.000–00:00:00.004] [화자 A] 첫 번째\n\
             [00:00:00.000–00:00:00.001] [화자 A] 두 번째\n\
             [00:00:00.000–00:00:00.003] [화자 B] 세 번째\n\
             [00:00:00.000–00:00:00.002] [화자 미확정] 둘 다?"
        );
    }

    #[test]
    fn adjacent_samples_remain_distinct_after_a_long_meeting() {
        let hour = 3600 * SAMPLE_RATE;
        let start = 25 * hour - 1;
        assert_eq!(
            render(vec![
                line("a", start, start + 1, None, "끝"),
                line("b", start + 1, start + 2, None, "시작"),
            ]),
            "[24:59:59.9999375–25:00:00.000] [화자 미확정] 끝\n\
             [25:00:00.000–25:00:00.0000625] [화자 미확정] 시작"
        );
    }

    #[test]
    fn a_multiline_correction_cannot_create_a_second_record() {
        let text = "네\r\n아니요\r셋\n넷\u{2028}다섯\u{2029}여섯\u{85}7\u{b}8\u{c}9  끝";
        assert_eq!(
            render(vec![line("x", 0, 16_000, None, text)]),
            "[00:00:00.000–00:00:01.000] [화자 미확정] 네 아니요 셋 넷 다섯 여섯 7 8 9  끝"
        );
        assert_eq!(render(Vec::new()), "");
    }

    fn segment(index: u32) -> Segment {
        let start = u64::from(index) * SAMPLE_RATE;
        Segment {
            id: index.to_string(),
            recording_id: "meeting".into(),
            recording_revision: 1,
            revision: 2,
            range: SampleRange {
                start,
                end: start + SAMPLE_RATE,
            },
            machine_text: "원문".into(),
            machine_timing: None,
            text: format!("교정 {index}"),
            verdict: None,
            needs_correction: true,
            error_marked_text: None,
            verified: None,
            speaker: None,
        }
    }

    #[test]
    fn overlapping_saved_segments_keep_their_times_without_guessing_speakers() {
        let text = transcript(|offset| {
            let mut saved = segment(offset);
            let (start, end, text) = match offset {
                0 => (198_400, 225_600, "잠깐만요,\r\n목요일이요."),
                1 => (192_000, 220_800, "다음 회의는 금요일입니다."),
                _ => panic!("마지막 조각 뒤에 다음 페이지를 요청했습니다."),
            };
            saved.range = SampleRange { start, end };
            saved.text = text.into();
            Ok(SegmentPage {
                segments: vec![saved],
                next_offset: (offset == 0).then_some(1),
            })
        })
        .unwrap();
        assert_eq!(
            text,
            "[00:00:12.000–00:00:13.800] [화자 미확정] 다음 회의는 금요일입니다.\n\
             [00:00:12.400–00:00:14.100] [화자 미확정] 잠깐만요, 목요일이요."
        );
    }

    #[test]
    fn corrections_with_identical_times_keep_their_text_and_segment_order() {
        use seamone_core::review::{Action, Request};

        let range = SampleRange {
            start: 3_200,
            end: 12_800,
        };
        let first = Segment {
            range,
            text: "금요일입니다.".into(),
            ..segment(0)
        };
        let second = Segment {
            range,
            text: "묘요일이요.".into(),
            ..segment(1)
        };
        let correction = Request {
            event_id: "second".into(),
            segment_id: second.id.clone(),
            expected_revision: second.revision,
            action: Action::CorrectAndConfirm {
                text: "목요일이요.".into(),
            },
        };
        let confirmed = second.apply(&correction, SAMPLE_RATE).unwrap();
        let text = transcript(|_| {
            Ok(SegmentPage {
                segments: vec![confirmed.clone(), first.clone()],
                next_offset: None,
            })
        })
        .unwrap();
        assert_eq!(
            text,
            "[00:00:00.200–00:00:00.800] [화자 미확정] 금요일입니다.\n\
             [00:00:00.200–00:00:00.800] [화자 미확정] 목요일이요."
        );
    }

    #[test]
    fn all_pages_export_saved_text_once_and_fail_as_a_whole() {
        let mut offsets = Vec::new();
        let text = transcript(|offset| {
            offsets.push(offset);
            let end = (offset + 32).min(65);
            Ok(SegmentPage {
                segments: (offset..end).map(segment).collect(),
                next_offset: (end < 65).then_some(end),
            })
        })
        .unwrap();
        assert_eq!(offsets, [0, 32, 64]);
        assert_eq!(text.lines().count(), 65);
        for (index, line) in text.lines().enumerate() {
            assert!(line.ends_with(&format!("[화자 미확정] 교정 {index}")));
        }
        let error = transcript(|offset| {
            if offset > 0 {
                return Err("둘째 페이지를 읽지 못했습니다.".into());
            }
            Ok(SegmentPage {
                segments: vec![segment(0)],
                next_offset: Some(1),
            })
        });
        assert_eq!(error.unwrap_err(), "둘째 페이지를 읽지 못했습니다.");
    }
}
