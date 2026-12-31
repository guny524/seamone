//! 보관함의 출처와 두 가지 라벨의 진행 상태. 음성 전사의 승인과 학습 대기열은 기존 검수 경로가 맡는다.
use super::{Store, decode};
use rusqlite::{Row, params};
use seamone_core::speech::Language;
use seamone_core::{
    dictation::{CleanupLabel, SaveCleanup, Source, Transcript, joined_text},
    insert::Delivery,
    review::{
        EligibleExample, LabelState, RecordingInfo, RecordingKind, RecordingSummary, Segment,
        validate_text,
    },
};
use std::collections::BTreeMap;

const STALE: &str = "원문이나 정리본이 바뀌었습니다. 보관함에서 다시 열어 확인하세요.";
const UNVERIFIED: &str = "원문을 모두 1배속으로 듣고 확정한 뒤 정리본을 확정하세요.";

#[derive(serde::Deserialize)]
struct SavedDictation {
    #[serde(flatten)]
    transcript: Transcript,
    delivery: Option<Delivery>,
}

impl Store {
    pub(crate) fn cleanup_label(&self, id: &str) -> Result<CleanupLabel, String> {
        let (transcript, mut label) = self.db.query_row(
            "SELECT c.transcript, c.field_draft, l.edited, coalesce(l.revision,0), coalesce(l.confirmed,0),
                    l.revision IS NOT NULL AND (
                         r.revision != l.recording_revision
                         OR EXISTS (
                           SELECT 1 FROM segments s LEFT JOIN cleanup_sources src
                           ON src.recording_id=s.recording_id AND src.segment_id=s.id
                           WHERE s.recording_id=r.id AND (src.revision IS NULL OR src.revision!=s.revision)
                         )
                         OR (SELECT count(*) FROM segments WHERE recording_id=r.id)
                             != (SELECT count(*) FROM cleanup_sources WHERE recording_id=r.id)
                    )
             FROM recording_context c JOIN recordings r ON r.id=c.recording_id
             LEFT JOIN cleanup_labels l ON l.recording_id=r.id
             WHERE c.recording_id=?1 AND c.kind='dictation'",
            [id],
            |row| Ok((row.get::<_, Option<String>>(0)?, CleanupLabel {
                transcript: None, delivery: None, field_draft: row.get(1)?, edited: row.get(2)?,
                revision: row.get(3)?, confirmed: row.get(4)?, stale: row.get(5)?,
            })),
        ).map_err(|error| format!("받아쓰기 키보드 기록을 읽을 수 없습니다. {error}"))?;
        if let Some(text) = transcript {
            let saved: SavedDictation = decode(&text)?;
            label.transcript = Some(saved.transcript);
            label.delivery = saved.delivery;
        } else {
            let lines = self.segments(id)?;
            if !lines.is_empty() {
                let info = self.recording(id)?;
                label.transcript = Some(Transcript {
                    raw: joined_text(
                        lines.iter().map(|line| line.machine_text.as_str()),
                        info.language.as_ref(),
                    ),
                    cleaned: None,
                    outcome: seamone_core::cleanup::Outcome::Unavailable,
                });
            }
        }
        label.confirmed &= !label.stale;
        Ok(label)
    }

    pub(crate) fn save_cleanup(&self, request: &SaveCleanup) -> Result<CleanupLabel, String> {
        validate_text(&request.edited).map_err(|error| error.to_string())?;
        let id = &request.recording_id;
        let tx = self
            .db
            .unchecked_transaction()
            .map_err(|error| error.to_string())?;
        let info = self.recording(id)?;
        let label = self.cleanup_label(id)?;
        let lines = self.segments(id)?;
        if info.revision != request.recording_revision
            || label.revision != request.expected_revision
            || lines.is_empty()
            || lines
                .iter()
                .map(Source::from)
                .ne(request.sources.iter().cloned())
            || lines
                .iter()
                .any(|line| line.recording_revision != info.revision)
        {
            return Err(STALE.into());
        }
        if request.confirm {
            self.verify_dictation(&info, &lines)?;
        }
        let original = original(&info, &lines);
        tx.execute(
            "INSERT INTO cleanup_labels(recording_id,recording_revision,revision,original,edited,confirmed)
                VALUES (?1,?2,1,?3,?4,?5)
            ON CONFLICT(recording_id) DO UPDATE SET recording_revision=excluded.recording_revision,
                revision=cleanup_labels.revision+1,original=excluded.original,
                edited=excluded.edited,confirmed=excluded.confirmed",
            params![id, info.revision, original, request.edited, request.confirm],
        ).map_err(|error| error.to_string())?;
        tx.execute("DELETE FROM cleanup_sources WHERE recording_id=?1", [id])
            .map_err(|error| error.to_string())?;
        for line in lines {
            tx.execute(
                "INSERT INTO cleanup_sources(recording_id,segment_id,revision) VALUES (?1,?2,?3)",
                params![id, line.id, line.revision],
            )
            .map_err(|error| error.to_string())?;
        }
        let saved = self.cleanup_label(id)?;
        tx.commit().map_err(|error| error.to_string())?;
        Ok(saved)
    }

    fn verify_dictation(&self, info: &RecordingInfo, lines: &[Segment]) -> Result<(), String> {
        let hash: String = self
            .db
            .query_row(
                "SELECT sha256 FROM recordings WHERE id=?1",
                [&info.id],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?;
        let current_audio = self.audio.matches(&info.id, &hash);
        if lines.is_empty() || !current_audio {
            return Err("학습에 쓸 녹음 원본을 확인하지 못했습니다.".into());
        }
        for line in lines {
            if line.recording_revision != info.revision || line.recording_id != info.id {
                return Err(STALE.into());
            }
            EligibleExample::check(line, info.samples, current_audio, info.language.as_ref())
                .map_err(|_| UNVERIFIED.to_owned())?;
        }
        Ok(())
    }

    pub(crate) fn eligible_cleanup(
        &self,
        id: &str,
        revision: u64,
    ) -> Result<(String, String, Language), String> {
        let tx = self
            .db
            .unchecked_transaction()
            .map_err(|error| error.to_string())?;
        let label = self.cleanup_label(id)?;
        if !label.confirmed || label.revision != revision {
            return Err("현재 원문과 짝을 이루는 확정 정리본이 없습니다.".into());
        }
        let info = self.recording(id)?;
        let lines = self.segments(id)?;
        self.verify_dictation(&info, &lines)?;
        let source: String = tx.query_row(
            "SELECT original FROM cleanup_labels WHERE recording_id=?1 AND revision=?2 AND confirmed=1",
            params![id, revision], |row| row.get(0)
        ).map_err(|error| error.to_string())?;
        if source != original(&info, &lines) {
            return Err(STALE.into());
        }
        let edited = label.edited.ok_or(STALE)?;
        validate_text(&edited).map_err(|error| error.to_string())?;
        tx.commit().map_err(|error| error.to_string())?;
        Ok((source, edited, info.language.ok_or(UNVERIFIED)?))
    }

    pub(super) fn summaries(&self) -> Result<BTreeMap<String, RecordingSummary>, String> {
        let mut statement = self
            .db
            .prepare(
                "WITH recent AS (
                SELECT id, revision FROM recordings ORDER BY rowid DESC LIMIT 200
            )
            SELECT r.id, c.kind, strftime('%Y-%m-%d %H:%M',c.saved_at,'unixepoch','localtime'),
                c.target_app, substr(coalesce(json_extract(c.transcript,'$.cleaned'),
                    json_extract(c.transcript,'$.raw'),
                    CASE WHEN c.kind='dictation' THEN (
                        SELECT json_extract(first.body,'$.machine_text')
                        FROM segments first WHERE first.recording_id=r.id ORDER BY first.rowid LIMIT 1
                    ) END),1,140),
                count(s.id), sum(CASE WHEN s.revision>1 THEN 1 ELSE 0 END),
                sum(CASE WHEN json_extract(s.body,'$.verified.revision')=s.revision
                    AND json_extract(s.body,'$.verified.text')=json_extract(s.body,'$.text')
                    AND json_extract(s.body,'$.recording_revision')=r.revision THEN 1 ELSE 0 END),
                l.confirmed, l.recording_revision=r.revision,
                sum(CASE WHEN src.revision=s.revision THEN 1 ELSE 0 END),
                (SELECT count(*) FROM cleanup_sources WHERE recording_id=r.id),
                c.field_draft IS NOT NULL
            FROM recent r
            LEFT JOIN recording_context c ON c.recording_id=r.id
            LEFT JOIN segments s ON s.recording_id=r.id
            LEFT JOIN cleanup_labels l ON l.recording_id=r.id
            LEFT JOIN cleanup_sources src ON src.recording_id=r.id AND src.segment_id=s.id
            GROUP BY r.id",
            )
            .map_err(|error| error.to_string())?;
        statement
            .query_map([], summary)
            .map_err(|error| error.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|error| error.to_string())
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub(crate) fn save_dictation(&self, id: &str, transcript: &Transcript) -> Result<(), String> {
        let changed = self
            .db
            .execute(
                "UPDATE recording_context SET transcript=?2
             WHERE recording_id=?1 AND kind='dictation' AND transcript IS NULL",
                params![id, super::encode(transcript)?],
            )
            .map_err(|error| error.to_string())?;
        if changed != 1 {
            return Err("현재 받아쓰기 기록에 정리 결과를 저장하지 못했습니다.".into());
        }
        Ok(())
    }

    #[cfg(any(
        target_os = "macos",
        all(test, any(target_os = "linux", target_os = "windows"))
    ))]
    pub(crate) fn save_field_draft(&self, id: &str, draft: Option<&str>) -> Result<(), String> {
        if let Some(text) = draft {
            validate_text(text).map_err(|error| error.to_string())?;
        }
        let changed = self.db.execute(
            "UPDATE recording_context SET field_draft=?2
             WHERE recording_id=?1 AND kind='dictation' AND transcript IS NOT NULL
             AND (SELECT json_extract(value, '$.collect_edits') FROM settings WHERE key='dictation_options')=1
             AND NOT EXISTS(SELECT 1 FROM cleanup_labels WHERE recording_id=?1)",
            params![id, draft],
        ).map_err(|error| error.to_string())?;
        if changed != 1 {
            return Err("현재 받아쓰기의 입력칸 초안을 저장할 수 없습니다.".into());
        }
        Ok(())
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub(crate) fn save_delivery(
        &self,
        id: &str,
        delivery: Delivery,
        app: Option<&str>,
    ) -> Result<(), String> {
        let app = match delivery {
            Delivery::Inserted | Delivery::Pasted => app,
            _ => None,
        };
        let changed = self
            .db
            .execute(
                "UPDATE recording_context
             SET target_app=?2, transcript=json_insert(transcript,'$.delivery',json(?3))
             WHERE recording_id=?1 AND kind='dictation' AND transcript IS NOT NULL
             AND json_type(transcript,'$.delivery') IS NULL",
                params![id, app, super::encode(&delivery)?],
            )
            .map_err(|error| error.to_string())?;
        if changed != 1 {
            return Err("입력 결과를 기록할 받아쓰기가 없습니다.".into());
        }
        Ok(())
    }
}

fn original(info: &RecordingInfo, lines: &[Segment]) -> String {
    joined_text(
        lines.iter().map(|line| line.text.as_str()),
        info.language.as_ref(),
    )
}

fn summary(row: &Row<'_>) -> rusqlite::Result<(String, RecordingSummary)> {
    let kind = match row.get::<_, Option<String>>(1)?.as_deref() {
        Some("file") => RecordingKind::File,
        Some("recording") => RecordingKind::Recording,
        Some("dictation") => RecordingKind::Dictation,
        _ => RecordingKind::Existing,
    };
    let count = row.get::<_, u32>(5)?;
    let original = if count > 0 && row.get::<_, u32>(7)? == count {
        LabelState::Confirmed
    } else if row.get::<_, u32>(6)? > 0 {
        LabelState::Draft
    } else {
        LabelState::Unlabeled
    };
    let cleanup = if kind == RecordingKind::Dictation {
        Some(match row.get::<_, Option<bool>>(8)? {
            Some(true)
                if original == LabelState::Confirmed
                    && row.get::<_, bool>(9)?
                    && row.get::<_, u32>(10)? == count
                    && row.get::<_, u32>(11)? == count =>
            {
                LabelState::Confirmed
            }
            Some(_) => LabelState::Draft,
            None if row.get::<_, bool>(12)? => LabelState::Draft,
            None => LabelState::Unlabeled,
        })
    } else {
        None
    };
    Ok((
        row.get(0)?,
        RecordingSummary {
            kind,
            saved_at: row.get(2)?,
            target_app: row.get(3)?,
            preview: row.get(4)?,
            original,
            cleanup,
        },
    ))
}
