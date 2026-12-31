use crate::{api, timeline::ReviewTimeline};
use leptos::{prelude::*, task::spawn_local};
use seamone_core::{
    error_marks::{
        ErrorMark, ErrorMarkBatch, Half, MIN_PREVIEW_SAMPLES, Narrowing, SpeakerLine,
        SpeakerRanges, candidate, overlaps,
    },
    ipc::{
        ControlPlaybackArgs, EmptyArgs, PreviewArgs, RecordingPlaybackArgs, SaveErrorMarksArgs,
        command,
    },
    playback::{
        Action as PlaybackAction, PreviewSpeed, State as PlaybackState, Status as PlaybackStatus,
    },
    review::{RecordingInfo, SAMPLE_RATE, SampleFraction, SampleRange, Segment},
};
use std::{collections::BTreeSet, time::Duration};

type Target = Option<SpeakerLine>;

const SCAN_CHUNK: u64 = 30 * SAMPLE_RATE;
const ALL_SPEAKERS: &str = "모든 화자";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Position(u64),
    Pause,
    Resume,
}

struct Observation {
    position: u64,
    finished: bool,
    scan: bool,
}

#[derive(Clone, Debug)]
struct Clip {
    id: u64,
    range: SampleRange,
    scan: bool,
    session: Option<String>,
    pending: Option<Pending>,
    wav: Option<Result<String, String>>,
}

impl Clip {
    fn observe(&self, status: &PlaybackStatus) -> Result<(u64, bool), String> {
        if self.session.is_none() || status.session != self.session {
            return Err("재생이 바뀌었습니다. 현재 구간을 다시 여세요.".into());
        }
        if status.state == PlaybackState::Failed {
            return Err(status
                .error
                .clone()
                .unwrap_or_else(|| "음성을 재생하지 못했습니다.".into()));
        }
        if status.state == PlaybackState::Idle
            || !(self.range.start..=self.range.end).contains(&status.position)
            || (status.state == PlaybackState::Finished && status.position != self.range.end)
        {
            return Err("재생 위치가 현재 구간과 맞지 않습니다.".into());
        }
        Ok((status.position, status.state == PlaybackState::Finished))
    }
}

/// 오류를 표시할 화자 줄, 다른 화자 줄에서 좁히던 상태, 응답을 받지 못해 같은 요청으로 다시 보낼 표시
#[derive(Clone, Default)]
struct Marking {
    target: Target,
    parked: Vec<(Target, Narrowing)>,
    attempt: Option<ErrorMarkBatch>,
}

impl Marking {
    const fn attempted(&self) -> bool {
        self.attempt.is_some()
    }
}

#[derive(Default)]
struct Requests {
    last: u64,
    analysis: u64,
}

#[derive(Clone, Copy)]
pub struct QuickReview {
    pub recording: RwSignal<Option<RecordingInfo>>,
    pub narrowing: RwSignal<Option<Narrowing>>,
    pub saving: RwSignal<bool>,
    cursor: RwSignal<u64>,
    speed: RwSignal<PreviewSpeed>,
    with_waveform: bool,
    marking: RwSignal<Marking>,
    pub analysis_wav: RwSignal<Option<Result<String, String>>>,
    pub preview_cursor: RwSignal<Option<u64>>,
    heard_from: RwSignal<u64>,
    requests: StoredValue<Requests>,
    clip: RwSignal<Option<Clip>>,
    last_scan: RwSignal<Option<Clip>>,
    preparing: RwSignal<bool>,
    error: RwSignal<String>,
    status: RwSignal<String>,
}

impl QuickReview {
    pub fn new(error: RwSignal<String>, status: RwSignal<String>) -> Self {
        Self {
            recording: RwSignal::new(None),
            cursor: RwSignal::new(0),
            speed: RwSignal::new(PreviewSpeed::Normal),
            with_waveform: true,
            narrowing: RwSignal::new(None),
            marking: RwSignal::new(Marking::default()),
            analysis_wav: RwSignal::new(None),
            preview_cursor: RwSignal::new(None),
            saving: RwSignal::new(false),
            heard_from: RwSignal::new(0),
            requests: StoredValue::new(Requests::default()),
            clip: RwSignal::new(None),
            last_scan: RwSignal::new(None),
            preparing: RwSignal::new(false),
            error,
            status,
        }
    }

    pub(super) fn is_current_recording(self, id: &str, revision: u64) -> bool {
        self.recording.with(|recording| {
            recording
                .as_ref()
                .is_some_and(|current| current.id == id && current.revision == revision)
        })
    }

    pub(super) fn is_current_line(self, line: &Segment) -> bool {
        line.range.start < line.range.end
            && self.is_current_recording(&line.recording_id, line.recording_revision)
    }

    pub fn for_dictation(error: RwSignal<String>, status: RwSignal<String>) -> Self {
        Self {
            with_waveform: false,
            ..Self::new(error, status)
        }
    }

    pub fn toggle_preview(
        self,
        mut recording: RecordingInfo,
        range: SampleRange,
        speed: PreviewSpeed,
    ) {
        if self.clip.with_untracked(Option::is_some) {
            self.stop_audio();
            return;
        }
        let previous = self.cursor.get_untracked();
        if self.recording.with_untracked(|item| {
            item.as_ref().is_none_or(|previous| {
                previous.id != recording.id || previous.revision != recording.revision
            })
        }) || !(range.start..range.end).contains(&previous)
        {
            self.cursor.set(range.start);
        }
        recording.samples = range.end;
        self.recording.set(Some(recording));
        self.speed.set(speed);
        self.resume();
    }

    pub fn preview_active(self) -> bool {
        self.clip.with(Option::is_some)
    }

    pub fn preview_position(self) -> Option<u64> {
        self.recording
            .with(|recording| recording.as_ref().map(|_| self.cursor.get()))
    }

    pub fn start(self, recording: RecordingInfo) {
        self.exit();
        self.speed.set(PreviewSpeed::Normal);
        self.recording.set(Some(recording));
        self.cursor.set(0);
        self.heard_from.set(0);
        self.status.set(String::new());
        self.resume();
    }

    pub fn exit(self) {
        self.stop_audio();
        self.clear_search();
        self.recording.set(None);
        self.last_scan.set(None);
    }

    fn stop_audio(self) {
        let previous = self.clip.try_update(Option::take).flatten();
        if let Some(clip) = &previous
            && let Some(session) = &clip.session
        {
            api::stop_playback(session.clone());
        }
        if let Some(scan) = previous.filter(|clip| {
            clip.scan
                && (clip.wav.as_ref().is_some_and(Result::is_ok)
                    || untrack(|| self.at_last_sample(clip)))
        }) {
            self.last_scan.set(Some(scan));
        }
        self.preview_cursor.set(None);
    }

    fn choose_speed(self, speed: PreviewSpeed) {
        if self.speed.get_untracked() == speed || self.narrowing.with_untracked(Option::is_some) {
            return;
        }
        self.speed.set(speed);
        self.resume();
    }

    fn resume(self) {
        let Some(recording) = self.recording.get_untracked() else {
            return;
        };
        let start = self.cursor.get_untracked();
        if start < recording.samples {
            self.play(
                SampleRange {
                    start,
                    end: (start + SCAN_CHUNK).min(recording.samples),
                },
                true,
            );
        }
    }

    fn play(self, range: SampleRange, scan: bool) {
        if self.recording.with_untracked(Option::is_none) {
            return;
        }
        self.stop_audio();
        self.error.set(String::new());
        let id = self.next_sequence();
        if !scan {
            self.preview_cursor.set(Some(range.start));
        }
        self.clip.set(Some(Clip {
            id,
            range,
            scan,
            session: None,
            pending: None,
            wav: None,
        }));
        self.prepare_current();
    }

    fn prepare_current(self) {
        if self.preparing.get_untracked() {
            return;
        }
        let Some(recording) = self.recording.get_untracked() else {
            return;
        };
        let Some(clip) = self
            .clip
            .get_untracked()
            .filter(|clip| clip.session.is_none())
        else {
            return;
        };
        self.preparing.set(true);
        let speed = if clip.scan {
            self.speed.get_untracked()
        } else {
            PreviewSpeed::Normal
        };
        spawn_local(async move {
            let result = api::call_typed::<command::PlayRecording>(PreviewArgs {
                speed,
                recording_id: recording.id.clone(),
                revision: recording.revision,
                range: clip.range,
            })
            .await;
            if !self.is_current(clip.id) {
                if let Ok(status) = result
                    && let Some(session) = status.session
                {
                    let _ = api::call_typed::<command::ControlPlayback>(ControlPlaybackArgs {
                        session,
                        action: PlaybackAction::Stop,
                    })
                    .await;
                }
                self.preparing.set(false);
                self.prepare_current();
                return;
            }
            self.preparing.set(false);
            match result {
                Ok(status) => {
                    let mut ready = clip.clone();
                    ready.session.clone_from(&status.session);
                    match ready.observe(&status) {
                        Ok(_) => {
                            self.clip.set(Some(ready));
                            if clip.scan && self.with_waveform {
                                self.load_scan_wav(clip.id, recording, clip.range);
                            }
                        }
                        Err(error) => {
                            if let Some(session) = ready.session {
                                api::stop_playback(session);
                            }
                            self.failed(clip.id, error);
                        }
                    }
                }
                Err(error) => self.failed(clip.id, error),
            }
        });
    }

    fn load_scan_wav(self, id: u64, recording: RecordingInfo, range: SampleRange) {
        spawn_local(async move {
            let result = api::call_typed::<command::GetRecordingPlayback>(RecordingPlaybackArgs {
                recording_id: recording.id,
                revision: recording.revision,
                range,
            })
            .await;
            self.receive_scan_wav(id, result);
        });
    }

    fn receive_scan_wav(self, id: u64, result: Result<String, String>) {
        let target = if self.is_current(id) {
            self.clip
        } else if self.last_scan.with_untracked(|scan| {
            scan.as_ref()
                .is_some_and(|clip| clip.id == id && untrack(|| self.at_last_sample(clip)))
        }) {
            self.last_scan
        } else {
            return;
        };
        target.update(|clip| {
            if let Some(clip) = clip {
                clip.wav = Some(result);
            }
        });
    }

    fn next_sequence(self) -> u64 {
        self.requests
            .update_value(|requests| requests.last = requests.last.wrapping_add(1));
        self.requests.with_value(|requests| requests.last)
    }

    fn is_current(self, id: u64) -> bool {
        self.clip
            .with_untracked(|clip| clip.as_ref().is_some_and(|clip| clip.id == id))
    }

    pub fn preparation_pending(self) -> bool {
        self.preparing.get()
    }

    fn heard_end(self, position: u64) -> bool {
        self.heard_from.get() < position
            && self.recording.with(|info| {
                info.as_ref()
                    .is_some_and(|recording| recording.samples == position)
            })
    }

    fn at_last_sample(self, clip: &Clip) -> bool {
        self.cursor.get() == clip.range.end && self.heard_end(clip.range.end)
    }

    fn scan_range(self) -> Option<SampleRange> {
        let at = self.cursor.get();
        self.last_scan
            .with(|clip| {
                clip.as_ref()
                    .filter(|clip| {
                        (clip.range.start..clip.range.end).contains(&at)
                            || self.at_last_sample(clip)
                    })
                    .map(|clip| clip.range)
            })
            .or_else(|| {
                self.clip.with(|clip| {
                    clip.as_ref()
                        .filter(|clip| clip.scan)
                        .map(|clip| clip.range)
                })
            })
    }

    pub fn flag(self, segments: RwSignal<Vec<Segment>>) {
        if self.narrowing.with_untracked(Option::is_some) {
            return;
        }
        let (id, session) = {
            let mut current = self.clip.write_untracked();
            let Some(clip) = current.as_mut() else {
                drop(current);
                let position = self.cursor.get_untracked();
                if untrack(|| self.heard_end(position)) {
                    self.flag_at(segments, position);
                } else {
                    self.resume();
                }
                return;
            };
            if matches!(clip.pending, Some(Pending::Pause | Pending::Resume)) {
                return;
            }
            let Some(session) = clip.session.clone() else {
                drop(current);
                self.flag_at(segments, self.cursor.get_untracked());
                return;
            };
            clip.pending = Some(Pending::Pause);
            (clip.id, session)
        };
        spawn_local(async move {
            let result = api::call_typed::<command::ControlPlayback>(ControlPlaybackArgs {
                session,
                action: PlaybackAction::Pause,
            })
            .await;
            self.receive_pause(id, segments, result);
        });
    }

    fn receive_pause(
        self,
        id: u64,
        segments: RwSignal<Vec<Segment>>,
        result: Result<PlaybackStatus, String>,
    ) {
        if let Some(observed) = self.complete_request(id, Pending::Pause, result) {
            self.flag_at(segments, observed.position);
        }
    }

    fn flag_at(self, segments: RwSignal<Vec<Segment>>, playhead: u64) {
        let latest_line_start = segments.with_untracked(|segments| {
            segments
                .iter()
                .filter(|line| {
                    line.range.start < playhead && untrack(|| self.is_current_line(line))
                })
                .map(|line| line.range.start)
                .max()
        });
        if let Some(range) = candidate(self.heard_from.get_untracked(), playhead, latest_line_start)
        {
            self.cursor.set(playhead);
            self.stop_audio();
            self.error.set(String::new());
            self.status.set(String::new());
            self.narrowing.set(Some(Narrowing::new(range)));
            self.load_analysis_audio(range);
        } else {
            self.resume_empty_pause();
        }
    }

    fn resume_empty_pause(self) {
        let (id, session) = {
            let mut current = self.clip.write_untracked();
            let Some(clip) = current.as_mut() else {
                return;
            };
            let Some(session) = clip.session.clone() else {
                return;
            };
            clip.pending = Some(Pending::Resume);
            (clip.id, session)
        };
        spawn_local(async move {
            if !self.is_current(id) {
                return;
            }
            let result = api::call_typed::<command::ControlPlayback>(ControlPlaybackArgs {
                session: session.clone(),
                action: PlaybackAction::Play,
            })
            .await;
            self.receive_resume(id, session, result, api::stop_playback);
        });
    }

    fn receive_resume(
        self,
        id: u64,
        session: String,
        result: Result<PlaybackStatus, String>,
        stop: impl FnOnce(String),
    ) {
        if self.is_current(id) {
            self.complete_request(id, Pending::Resume, result);
        } else {
            stop(session);
        }
    }

    fn load_analysis_audio(self, range: SampleRange) {
        let Some(recording) = self.recording.get_untracked() else {
            return;
        };
        self.analysis_wav.set(None);
        let guard = self.next_sequence();

        self.requests
            .update_value(|requests| requests.analysis = guard);
        spawn_local(async move {
            let wav = api::call_typed::<command::GetRecordingPlayback>(RecordingPlaybackArgs {
                recording_id: recording.id,
                revision: recording.revision,
                range,
            })
            .await;
            if self.requests.with_value(|requests| requests.analysis) == guard
                && self.narrowing.with_untracked(Option::is_some)
            {
                self.analysis_wav.set(Some(wav));
            }
        });
    }

    pub fn skip(self, segments: RwSignal<Vec<Segment>>) {
        if self.saving.get_untracked() {
            return;
        }
        if self.narrowing.with_untracked(Option::is_some) {
            return;
        }
        let playhead = self.cursor.get_untracked();
        let next = segments.with_untracked(|segments| {
            segments
                .iter()
                .filter(|line| line.range.end > playhead && untrack(|| self.is_current_line(line)))
                .flat_map(|line| [line.range.start, line.range.end])
                .filter(|at| *at > playhead)
                .min()
        });
        if let Some(recording) = self.recording.get_untracked() {
            let next = next.unwrap_or(recording.samples);
            self.restart_from(next);
        }
    }

    fn restart_from(self, position: u64) {
        self.stop_audio();
        self.cursor.set(position);
        self.heard_from.set(position);
        self.error.set(String::new());
        self.resume();
    }

    fn clear_search(self) {
        self.narrowing.set(None);
        self.marking.set(Marking::default());
        self.analysis_wav.set(None);
    }

    fn targets(self, segments: RwSignal<Vec<Segment>>) -> Vec<Target> {
        let Some(range) = self
            .narrowing
            .with(|search| search.as_ref().map(|search| search.path()[0]))
        else {
            return Vec::new();
        };
        let speakers = segments.with(|lines| {
            lines
                .iter()
                .filter(|line| overlaps(line.range, range) && self.is_current_line(line))
                .map(SpeakerLine::of)
                .collect::<BTreeSet<_>>()
        });
        if speakers.len() < 2 {
            return Vec::new();
        }
        std::iter::once(None)
            .chain(speakers.into_iter().map(Some))
            .collect()
    }

    pub fn choose_target_at(self, segments: RwSignal<Vec<Segment>>, index: usize) {
        if let Some(target) = untrack(|| self.targets(segments)).into_iter().nth(index) {
            self.choose_target(target);
        }
    }

    fn choose_target(self, target: Target) {
        if self
            .marking
            .with_untracked(|marking| marking.attempted() || marking.target == target)
        {
            return;
        }
        let Some(current) = self.narrowing.get_untracked() else {
            return;
        };
        let root = current.path()[0];
        let Marking {
            target: previous,
            mut parked,
            attempt,
        } = self.marking.get_untracked();
        parked.push((previous, current));
        let next = parked
            .iter()
            .position(|(speaker, _)| *speaker == target)
            .map_or_else(|| Narrowing::new(root), |index| parked.remove(index).1);
        self.marking.set(Marking {
            target,
            parked,
            attempt,
        });
        self.narrowing.set(Some(next));
        self.stop_audio();
        self.error.set(String::new());
    }

    fn marked(self) -> Vec<(Target, Vec<SampleRange>)> {
        let current = self
            .narrowing
            .with(|search| search.as_ref().map(Narrowing::final_ranges));
        self.marking.with(|marking| {
            marking
                .parked
                .iter()
                .map(|(target, search)| (target.clone(), search.final_ranges()))
                .chain(current.map(|ranges| (marking.target.clone(), ranges)))
                .filter(|(_, ranges)| !ranges.is_empty())
                .collect()
        })
    }

    /// 지금 좁히는 구간이 누구의 줄에 표시되는지 보인다
    pub(super) fn target_label(self) -> String {
        self.marking.with(|marking| {
            marking
                .target
                .as_ref()
                .map_or_else(|| ALL_SPEAKERS.into(), speaker_label)
        })
    }

    pub(super) fn parked_marks(self) -> Vec<ErrorMark> {
        self.recording.with(|recording| {
            let Some(recording) = recording else {
                return Vec::new();
            };
            self.marking.with(|marking| {
                marking
                    .parked
                    .iter()
                    .flat_map(|(speaker, search)| {
                        search.final_ranges().into_iter().map(|range| ErrorMark {
                            id: String::new(),
                            recording_id: recording.id.clone(),
                            recording_revision: recording.revision,
                            range,
                            speaker: speaker.clone(),
                        })
                    })
                    .collect()
            })
        })
    }

    fn cancel_search(self) {
        self.clear_search();
        let position = self.cursor.get_untracked();
        if untrack(|| self.heard_end(position)) {
            self.stop_audio();
            self.error.set(String::new());
        } else {
            self.restart_from(position);
        }
    }

    pub fn choose(self, half: Half) {
        self.change_selection(|search| search.choose(half));
    }

    pub fn descend(self) {
        self.change_selection(Narrowing::descend);
    }

    pub fn up(self) {
        self.change_selection(Narrowing::up);
    }

    pub fn cancel_step(self) {
        if self.saving.get_untracked() {
            return;
        }
        self.marking.update(|marking| marking.attempt = None);
        self.change_selection(Narrowing::cancel_step);
        if self.narrowing.with_untracked(|search| {
            search
                .as_ref()
                .is_some_and(|search| search.selection().is_none() && search.retained().is_empty())
        }) && untrack(|| self.marked()).is_empty()
        {
            self.cancel_search();
        }
    }

    fn change_selection(self, change: impl FnOnce(&mut Narrowing)) {
        if self.marking.with_untracked(Marking::attempted) {
            return;
        }
        self.narrowing.update(|search| {
            if let Some(search) = search {
                change(search);
            }
        });
        self.stop_audio();
        self.error.set(String::new());
    }

    fn preview(self, half: Option<Half>) {
        if self.saving.get_untracked() {
            return;
        }
        let range = self.narrowing.with_untracked(|search| {
            let search = search.as_ref()?;
            match half {
                Some(half) => search.half(half),
                None => search.selection(),
            }
        });
        if let Some(range) = range {
            self.play(range, false);
        }
    }

    /// 화자마다 좁힌 구간을 한 요청에 모은다, 표시한 구간이 없으면 `None`이다
    fn batch(
        self,
        recording: &RecordingInfo,
        new_id: impl FnOnce() -> String,
    ) -> Option<ErrorMarkBatch> {
        let mut marked = untrack(|| self.marked()).into_iter();
        let (speaker, ranges) = marked.next()?;
        Some(ErrorMarkBatch {
            id: new_id(),
            recording_id: recording.id.clone(),
            recording_revision: recording.revision,
            ranges,
            speaker,
            others: marked
                .map(|(speaker, ranges)| SpeakerRanges { ranges, speaker })
                .collect(),
        })
    }

    pub fn confirm(self, on_saved: Callback<()>) {
        if self.saving.get_untracked() {
            return;
        }
        let Some(recording) = self.recording.get_untracked() else {
            return;
        };
        let Some(batch) = self
            .marking
            .with_untracked(|marking| marking.attempt.clone())
            .or_else(|| self.batch(&recording, api::event_id))
        else {
            self.cancel_search();
            return;
        };

        self.marking
            .update(|marking| marking.attempt = Some(batch.clone()));
        self.saving.set(true);
        self.stop_audio();
        self.error.set(String::new());
        spawn_local(async move {
            let result =
                api::call_typed::<command::SaveErrorMarks>(SaveErrorMarksArgs { batch }).await;
            self.receive_save(result, on_saved);
        });
    }

    fn receive_save(self, result: Result<(), String>, on_saved: Callback<()>) {
        self.saving.set(false);
        match result {
            Ok(()) => {
                self.clear_search();
                self.restart_from(self.cursor.get_untracked());
                self.status.set("오류 구간을 기기에 저장했습니다.".into());
                on_saved.run(());
            }
            Err(error) => self.error.set(error),
        }
    }

    fn begin_poll(self) -> Option<(u64, u64)> {
        let mut current = self.clip.write_untracked();
        let clip = current.as_mut()?;
        if clip.session.is_none() || clip.pending.is_some() {
            return None;
        }
        let request = self.next_sequence();
        clip.pending = Some(Pending::Position(request));
        Some((clip.id, request))
    }

    fn complete_request(
        self,
        id: u64,
        expected: Pending,
        result: Result<PlaybackStatus, String>,
    ) -> Option<Observation> {
        let observed = {
            let mut current = self.clip.write_untracked();
            let clip = current.as_mut()?;
            if clip.id != id || clip.pending != Some(expected) {
                return None;
            }
            clip.pending = None;
            result
                .and_then(|status| clip.observe(&status))
                .map(|(position, finished)| Observation {
                    position,
                    finished,
                    scan: clip.scan,
                })
        };
        match observed {
            Ok(observed) => Some(observed),
            Err(error) => {
                self.failed(id, error);
                None
            }
        }
    }

    fn receive_position(self, id: u64, request: u64, result: Result<PlaybackStatus, String>) {
        let Some(observed) = self.complete_request(id, Pending::Position(request), result) else {
            return;
        };
        if observed.scan {
            self.cursor.set(observed.position);
        } else {
            self.preview_cursor.set(Some(observed.position));
        }
        if observed.finished {
            self.stop_audio();
            if observed.scan {
                self.resume();
            }
        }
    }

    fn failed(self, id: u64, message: String) {
        if self.is_current(id) {
            self.stop_audio();
            self.error.set(message);
        }
    }
}

/// Range ends use exact sample times, as the timed text file does, so an error that overlaps a line by less than a millisecond is not shown as merely touching it.
pub fn range_label(range: SampleRange) -> String {
    let time = |sample: u64| {
        let seconds = sample / SAMPLE_RATE;
        format!(
            "{}:{:02}.{}",
            seconds / 60,
            seconds % 60,
            SampleFraction(sample)
        )
    };
    format!("{} ~ {}", time(range.start), time(range.end))
}

pub fn speaker_label(speaker: &SpeakerLine) -> String {
    match speaker {
        SpeakerLine::Named(name) => format!("화자 {name}"),
        SpeakerLine::Unknown => "화자 미확정".into(),
    }
}

pub fn names_speakers(segments: &[Segment]) -> bool {
    segments.iter().any(|line| line.speaker.is_some())
}

pub fn line_label(line: &Segment, named: bool) -> String {
    labelled_range(named.then(|| SpeakerLine::of(line)).as_ref(), line.range)
}

pub fn mark_label(mark: &ErrorMark) -> String {
    labelled_range(mark.speaker.as_ref(), mark.range)
}

fn labelled_range(speaker: Option<&SpeakerLine>, range: SampleRange) -> String {
    speaker.map_or_else(
        || range_label(range),
        |speaker| format!("{} · {}", speaker_label(speaker), range_label(range)),
    )
}

pub fn position_label(sample: u64) -> String {
    let seconds = sample / SAMPLE_RATE;
    let millis = sample % SAMPLE_RATE * 1000 / SAMPLE_RATE;
    format!("{}:{:02}.{millis:03}", seconds / 60, seconds % 60)
}

#[component]
pub(crate) fn SpeedButtons(
    speed: RwSignal<PreviewSpeed>,
    choose: Callback<PreviewSpeed>,
    #[prop(optional)] disabled: Signal<bool>,
) -> impl IntoView {
    let choices = [
        (PreviewSpeed::Normal, "1배속"),
        (PreviewSpeed::OnePointTwo, "1.2배속"),
        (PreviewSpeed::OnePointFive, "1.5배속"),
    ];
    view! {
        <div class="speed-controls" role="group" aria-label="재생 속도">
            {choices.into_iter().map(|(value,label)|view! {
                <button type="button" disabled=move || disabled.get() aria-pressed=move || (speed.get()==value).to_string()
                    on:click=move |_| choose.run(value)>{label}</button>
            }).collect_view()}
        </div>
    }
}

#[component]
pub fn QuickReviewPanel(
    quick: QuickReview,
    segments: RwSignal<Vec<Segment>>,
    marks: RwSignal<Vec<ErrorMark>>,
    editable: Signal<bool>,
    on_confirm: Callback<()>,
    on_exit: Callback<()>,
) -> impl IntoView {
    view! {
        <section class="quick-review" aria-labelledby="quick-review-heading">
            <div class="review-header">
                <div>
                    <p class="review-mode" id="quick-review-heading">{move || if editable.get() {
                        "빠른 검수"
                    } else if segments.with(Vec::is_empty) {
                        "음성 듣기"
                    } else {
                        "전사 듣기"
                    }}</p>
                    <h2>{move || quick.recording.with(|r| r.as_ref().map(|r| r.name.clone()))}</h2>
                </div>
                <div class="review-header-actions">
                    <p class="review-notice" role="status">{move || quick.status.get()}</p>
                    <button disabled=move || quick.saving.get() on:click=move |_| on_exit.run(())>{move || if editable.get() { "검수 나가기" } else { "듣기 나가기" }}</button>
                </div>
            </div>
            <QuickOutput quick/>
            <Show when=move || editable.get() && quick.narrowing.with(Option::is_some)
                fallback=move || view! { <ScanPanel quick segments marks editable/> }>
                <NarrowingPanel quick segments marks on_confirm/>
            </Show>
        </section>
    }
}

#[component]
fn ScanPanel(
    quick: QuickReview,
    segments: RwSignal<Vec<Segment>>,
    marks: RwSignal<Vec<ErrorMark>>,
    editable: Signal<bool>,
) -> impl IntoView {
    let scan_range = Memo::new(move |_| quick.scan_range());
    let scan_wav = Signal::derive(move || {
        let range = scan_range.get()?;
        quick
            .clip
            .with(|clip| scan_audio(clip.as_ref(), range))
            .or_else(|| {
                quick
                    .last_scan
                    .with(|clip| scan_audio(clip.as_ref(), range))
            })
    });
    let scan_cursor = Signal::derive(move || Some(quick.cursor.get()));
    let no_marks = RwSignal::new(Vec::<ErrorMark>::new());
    view! {
        <div class="review-state">
            <h3>"이어듣기"</h3>
            <SpeedButtons speed=quick.speed choose=Callback::new(move |speed|quick.choose_speed(speed))/>
            <span class="position">{move || quick.recording.with(|r| r.as_ref().map(|r|
                format!("{} / {}", position_label(quick.cursor.get()), position_label(r.samples))))}</span>
        </div>
        {move || scan_range.get().map(|range| {
            let visible_marks = if editable.get() { marks } else { no_marks };
            view! { <ReviewTimeline quick segments marks=visible_marks range wav=scan_wav cursor=scan_cursor searching=false/> }
        })}
        <TranscriptContext quick segments/>
        <Show when=move || quick.recording.with(|r| r.as_ref().is_some_and(|r| quick.cursor.get() == r.samples))>
            <p role="status">"녹음 끝"</p>
        </Show>
        <div class="toolbar review-controls scan-controls">
            <Show when=move || editable.get()>
                <button class="primary" on:click=move |_| quick.flag(segments)>"오류 표시"<span class="desktop-shortcut">" (Space)"</span></button>
            </Show>
            <button on:click=move |_| quick.skip(segments)>"다음 조각"<Show when=move || editable.get()><span class="desktop-shortcut">" (N)"</span></Show></button>
            <Show when=move || quick.clip.with(Option::is_none) && quick.recording.with(|r| r.as_ref().is_some_and(|r| quick.cursor.get() < r.samples))>
                <button on:click=move |_| quick.resume()>"재생 다시 시도"</button>
            </Show>
        </div>
    }
}

#[component]
fn NarrowingPanel(
    quick: QuickReview,
    segments: RwSignal<Vec<Segment>>,
    marks: RwSignal<Vec<ErrorMark>>,
    on_confirm: Callback<()>,
) -> impl IntoView {
    let candidate_range = Memo::new(move |_| {
        quick
            .narrowing
            .with(|search| search.as_ref().map(|search| search.path()[0]))
    });
    let preview_cursor = Signal::derive(move || quick.preview_cursor.get());
    let preview_wav = Signal::derive(move || quick.analysis_wav.get());
    view! {
        <div class="review-state">
            <h3>"오류 위치 좁히기"</h3>
            <p class="position" aria-live="polite">{move || quick.narrowing.with(|search| search.as_ref().map(|search| {
            search.selection().map_or_else(
                || "보관한 오류만 저장할 수 있습니다.".into(),
                |range| {
                    let caption = if search.confirmed_leaf() { "선택한 범위" } else { "회색 후보" };
                    format!("{caption} {}", range_label(range))
                },
            )
            }))}</p>
        </div>
        <TargetButtons quick segments/>
        {move || candidate_range.get().map(|range| view! {
            <ReviewTimeline quick segments marks range wav=preview_wav cursor=preview_cursor searching=true/>
        })}
        <Show when=move || quick.narrowing.with(|search| search.as_ref().and_then(|s| s.half(Half::Front)).is_some())
            fallback=move || view! {
                <Show when=move || quick.narrowing.with(|s| s.as_ref().and_then(Narrowing::selection).is_some())>
                    <p>{move || if quick.narrowing.with(|s| s.as_ref().is_some_and(Narrowing::confirmed_leaf)) {
                        "이 범위를 저장할 수 있습니다.".into()
                    } else {
                        format!("각 절반을 최소 {}ms로 나눌 수 없어 현재 범위가 마지막 후보입니다.",
                            MIN_PREVIEW_SAMPLES * 1000 / SAMPLE_RATE)
                    }}</p>
                    <button disabled=move || quick.saving.get() on:click=move |_| quick.preview(None)>"이 범위 듣기"</button>
                </Show>
            }>
            <div class="error-halves">
                <ErrorHalf quick half=Half::Front/>
                <ErrorHalf quick half=Half::Back/>
            </div>
        </Show>
        <Show when=move || quick.marking.with(Marking::attempted) && !quick.saving.get()
            fallback=|| view! {
                <div class="review-controls key-guide">
                    <span><kbd>"←"</kbd> <kbd>"→"</kbd>" 후보 선택"</span>
                    <span><kbd>"Enter"</kbd>" 좁히기"</span>
                    <span><kbd>"↑"</kbd>" 보관 후 올라가기"</span>
                    <span><kbd>"Backspace"</kbd>" 선택 취소"</span>
                    <span><kbd>"Esc"</kbd>" 저장 후 이어듣기"</span>
                </div>
            }>
            <p>"저장을 다시 시도하거나 현재 선택을 취소할 수 있습니다."</p>
        </Show>
        <TouchNarrowingActions quick on_confirm/>
    }
}

#[component]
fn TargetButtons(quick: QuickReview, segments: RwSignal<Vec<Segment>>) -> impl IntoView {
    let targets = Memo::new(move |_| quick.targets(segments));
    view! {
        <Show when=move || targets.with(|targets| !targets.is_empty())>
            <div class="speed-controls target-controls" role="group" aria-label="오류를 표시할 화자">
                {move || targets.get().into_iter().enumerate().map(|(index, target)| {
                    let label = target.as_ref().map_or_else(|| ALL_SPEAKERS.into(), speaker_label);
                    let selected = target.clone();
                    view! {
                        <button type="button" disabled=move || quick.marking.with(Marking::attempted)
                            aria-pressed=move || quick.marking.with(|marking| marking.target == selected).to_string()
                            on:click=move |_| quick.choose_target(target.clone())>
                            {label}{(index < 10).then(|| view! {
                                <span class="desktop-shortcut">{format!(" ({index})")}</span>
                            })}
                        </button>
                    }
                }).collect_view()}
            </div>
        </Show>
    }
}

#[component]
fn TouchNarrowingActions(quick: QuickReview, on_confirm: Callback<()>) -> impl IntoView {
    let can_descend = move || {
        !quick.marking.with(Marking::attempted)
            && quick.narrowing.with(|search| {
                search
                    .as_ref()
                    .is_some_and(|s| s.selection().is_some() && !s.confirmed_leaf())
            })
    };
    view! {
        <div class="touch-narrowing" role="group" aria-label="오류 탐색 조작">
            <button disabled=move || !can_descend() on:click=move |_| quick.descend()>
                {move || if quick.narrowing.with(|search| search.as_ref().is_some_and(|s| s.half(Half::Front).is_none())) {
                    "이 범위 선택"
                } else {
                    "더 좁히기"
                }}
            </button>
            <button disabled=move || quick.marking.with(Marking::attempted) ||
                quick.narrowing.with(|search| search.as_ref().is_none_or(|s| s.path().len() < 2))
                on:click=move |_| quick.up()>"보관 후 올라가기"</button>
            <button disabled=move || quick.saving.get() on:click=move |_| quick.cancel_step()>"선택 취소"</button>
            <button class="primary" disabled=move || quick.saving.get() on:click=move |_| on_confirm.run(())>
                {move || if quick.saving.get() {
                    "저장 중"
                } else if quick.marking.with(Marking::attempted) {
                    "저장 다시 시도"
                } else if !quick.marked().is_empty() {
                    "저장 후 이어듣기"
                } else {
                    "이어듣기"
                }}
            </button>
        </div>
    }
}

fn context_rows(quick: QuickReview, lines: &[Segment]) -> Vec<usize> {
    let at = quick.cursor.get();
    let from = at
        .saturating_sub(2 * SAMPLE_RATE)
        .max(quick.heard_from.get());
    let mut selected = Vec::new();
    let mut finished = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if line.range.start > at || line.range.end <= from || !quick.is_current_line(line) {
            continue;
        }
        if line.range.end > at {
            selected.push(index);
        } else {
            finished.push(index);
        }
    }
    if selected.len() < 2 {
        finished.sort_by_key(|&index| (lines[index].range.end, lines[index].range.start));
        selected.extend(finished.into_iter().rev().take(2 - selected.len()));
    }
    selected.sort_unstable_by_key(|&index| (lines[index].range.start, index));
    selected
}

#[component]
fn TranscriptContext(quick: QuickReview, segments: RwSignal<Vec<Segment>>) -> impl IntoView {
    let rows = Memo::new(move |_| segments.with(|lines| context_rows(quick, lines)));
    let named = Memo::new(move |_| segments.with(|lines| names_speakers(lines)));
    let visible = move || {
        rows.with(|rows| {
            segments.with(|lines| {
                rows.iter()
                    .map(|&index| lines[index].clone())
                    .collect::<Vec<_>>()
            })
        })
    };
    view! {
        <div class="transcript-context">
            <For each=visible key=|line| (line.id.clone(), line.revision)
                children=move |line| view! {
                    <div class:playing-line=move || (line.range.start..line.range.end).contains(&quick.cursor.get())>
                        <small>{line_label(&line, named.get_untracked())}</small>
                        <p class="transcript">{line.text}</p>
                    </div>
                }/>
        </div>
    }
}

fn scan_audio(clip: Option<&Clip>, range: SampleRange) -> Option<Result<String, String>> {
    let clip = clip.filter(|clip| clip.scan && clip.range == range)?;
    clip.wav.clone()
}

#[component]
fn ErrorHalf(quick: QuickReview, half: Half) -> impl IntoView {
    let (select, shortcut, listen) = match half {
        Half::Front => ("앞 절반 선택", " (←)", "앞 절반 듣기"),
        Half::Back => ("뒤 절반 선택", " (→)", "뒤 절반 듣기"),
    };
    view! {
        <div class="error-half">
            <p>{move || quick.narrowing.with(|s| s.as_ref().and_then(|s| s.half(half)).map(range_label))}</p>
            <button aria-pressed=move || quick.narrowing.with(|s| s.as_ref().is_some_and(|s| s.selection().is_some()
                    && s.selection() == s.half(half))).to_string()
                disabled=move || quick.marking.with(Marking::attempted) on:click=move |_| quick.choose(half)>
                {select}<span class="desktop-shortcut">{shortcut}</span>
            </button>
            <button disabled=move || quick.saving.get() on:click=move |_| quick.preview(Some(half))>{listen}</button>
        </div>
    }
}

#[component]
pub fn QuickOutput(quick: QuickReview) -> impl IntoView {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let alive = Arc::new(AtomicBool::new(true));
    let active = Arc::clone(&alive);
    let poll = move || {
        if !active.load(Ordering::Relaxed) {
            return;
        }
        let Some((id, request)) = quick.begin_poll() else {
            return;
        };
        let active = Arc::clone(&active);
        spawn_local(async move {
            let status = api::call_typed::<command::GetPlaybackStatus>(EmptyArgs {}).await;
            if active.load(Ordering::Relaxed) {
                quick.receive_position(id, request, status);
            }
        });
    };
    let timer = set_interval_with_handle(poll, Duration::from_millis(40)).ok();
    on_cleanup(move || {
        alive.store(false, Ordering::Relaxed);
        if let Some(timer) = timer {
            timer.clear();
        }
        quick.stop_audio();
    });
    view! { <span hidden aria-hidden="true" data-runtime-quick-output/> }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_view::owner;
    use serde_json::json;

    fn segment() -> Segment {
        serde_json::from_value(json!({
            "id":"s","recording_id":"r","recording_revision":1,"revision":1,
            "range":{"start":473_600,"end":505_600},"machine_text":"글","text":"글",
            "verdict":null,"needs_correction":false,"verified":null
        }))
        .unwrap()
    }

    fn recording() -> RecordingInfo {
        RecordingInfo {
            id: "r".into(),
            name: "회의".into(),
            samples: 960_000,
            revision: 1,
            engine: "test".into(),
            model: "test".into(),
            language: None,
        }
    }

    fn scanning() -> QuickReview {
        let quick = QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
        quick.start(recording());
        quick
    }

    fn ready_scan(quick: QuickReview, session: &str) -> u64 {
        quick.preparing.set(false);
        quick
            .clip
            .try_update(|clip| {
                let clip = clip.as_mut().unwrap();
                assert!(clip.scan && clip.session.is_none());
                clip.session = Some(session.into());
                clip.id
            })
            .unwrap()
    }

    fn leave_during_pause(reopen: bool) {
        owner().with(|| {
            let quick = scanning();
            let segments = RwSignal::new(vec![segment()]);

            let old = ready_scan(quick, "old");
            quick.flag(segments);
            if reopen {
                quick.exit();
                quick.start(recording());
            } else {
                quick.skip(segments);
            }
            let current = ready_scan(quick, "preview");
            assert_ne!(old, current);
            let start = quick.cursor.get_untracked();
            let position = start + 8_000;
            let (id, request) = quick.begin_poll().unwrap();
            assert_eq!(id, current);
            quick.receive_position(id, request, Ok(status(position, PlaybackState::Playing)));
            assert_eq!(quick.cursor.get_untracked(), position);
            quick.flag(segments);
            let delayed = if reopen {
                Err("이전 요청 실패".into())
            } else {
                let mut paused = status(4_000, PlaybackState::Paused);
                paused.session = Some("old".into());
                Ok(paused)
            };
            quick.receive_pause(old, segments, delayed);
            assert!(quick.is_current(current));
            assert_eq!(quick.error.get_untracked(), "");
            assert!(quick.begin_poll().is_none());
            assert!(quick.narrowing.with_untracked(Option::is_none));
            assert_eq!(quick.cursor.get_untracked(), position);
            let end = position + 1_600;
            quick.receive_pause(current, segments, Ok(status(end, PlaybackState::Paused)));
            assert_eq!(
                quick.narrowing.get_untracked().unwrap().path()[0],
                SampleRange { start, end }
            );
        });
    }

    #[test]
    fn reopening_during_a_pause_keeps_the_new_playhead_moving() {
        leave_during_pause(true);
    }

    #[test]
    fn skipping_during_a_pause_keeps_the_new_playhead_moving() {
        leave_during_pause(false);
    }

    #[test]
    fn space_before_the_first_sample_keeps_the_requested_scan() {
        owner().with(|| {
            let quick = scanning();

            let id = quick.clip.get_untracked().unwrap().id;
            quick.flag(RwSignal::new(vec![segment()]));
            assert!(quick.is_current(id));
            assert!(quick.preparation_pending());
            assert!(quick.narrowing.with_untracked(Option::is_none));
        });
    }

    #[test]
    fn a_late_position_cannot_release_a_new_poll_after_a_skip() {
        owner().with(|| {
            let quick = scanning();
            ready_scan(quick, "old");
            let (old, request) = quick.begin_poll().unwrap();
            assert!(quick.begin_poll().is_none());
            quick.skip(RwSignal::new(vec![segment()]));
            ready_scan(quick, "preview");
            let (current, next) = quick.begin_poll().unwrap();
            let mut delayed = status(480_000, PlaybackState::Finished);
            delayed.session = Some("old".into());
            quick.receive_position(old, request, Ok(delayed));
            assert_eq!(quick.cursor.get_untracked(), 473_600);
            assert!(quick.is_current(current));
            assert_eq!(quick.error.get_untracked(), "");
            assert!(quick.begin_poll().is_none());
            quick.receive_position(current, next, Ok(status(481_600, PlaybackState::Playing)));
            assert_eq!(quick.cursor.get_untracked(), 481_600);
        });
    }

    #[test]
    fn pause_takes_priority_over_a_pending_position_and_its_error() {
        owner().with(|| {
            let quick = scanning();
            let segments = RwSignal::new(vec![segment()]);
            ready_scan(quick, "preview");
            let (id, request) = quick.begin_poll().unwrap();
            quick.flag(segments);
            quick.receive_position(id, request, Err("조회 실패".into()));
            assert!(quick.is_current(id));
            assert_eq!(quick.error.get_untracked(), "");
            assert!(quick.begin_poll().is_none());
            quick.receive_pause(id, segments, Ok(status(8_000, PlaybackState::Playing)));
            assert_eq!(
                quick.narrowing.get_untracked().unwrap().path()[0].end,
                8_000
            );
        });
    }

    #[test]
    fn position_from_before_an_empty_pause_cannot_override_the_resumed_scan() {
        owner().with(|| {
            let quick = scanning();
            let segments = RwSignal::new(vec![segment()]);
            ready_scan(quick, "preview");
            let (id, previous) = quick.begin_poll().unwrap();
            quick.flag(segments);
            quick.receive_pause(id, segments, Ok(status(0, PlaybackState::Ready)));
            assert!(quick.narrowing.with_untracked(Option::is_none));
            quick.flag(segments);
            assert!(quick.begin_poll().is_none());
            quick.receive_resume(
                id,
                "preview".into(),
                Ok(status(0, PlaybackState::Paused)),
                |_| panic!(),
            );
            let (_, next) = quick.begin_poll().unwrap();
            quick.receive_position(id, previous, Err("지난 조회 실패".into()));
            assert!(quick.is_current(id));
            assert_eq!(quick.error.get_untracked(), "");
            assert!(quick.begin_poll().is_none());
            quick.receive_position(id, next, Ok(status(8_000, PlaybackState::Playing)));
            assert_eq!(quick.cursor.get_untracked(), 8_000);
        });
    }

    #[test]
    fn a_late_resume_after_an_empty_pause_stops_only_the_abandoned_session() {
        owner().with(|| {
            let segments = RwSignal::new(vec![segment()]);
            for reply in [
                Ok(status(0, PlaybackState::Playing)),
                Err("이전 재생 오류".into()),
            ] {
                let quick = scanning();
                let id = ready_scan(quick, "preview");
                quick.flag(segments);
                quick.receive_pause(id, segments, Ok(status(0, PlaybackState::Ready)));
                quick.skip(segments);
                let new = ready_scan(quick, "next");
                let mut stopped = None;
                quick.receive_resume(id, "preview".into(), reply, |session| {
                    stopped = Some(session);
                });
                assert_eq!(stopped.as_deref(), Some("preview"));
                assert!(quick.is_current(new));
                assert_eq!(quick.cursor.get_untracked(), 473_600);
                assert_eq!(quick.error.get_untracked(), "");
                assert!(quick.begin_poll().is_some());
            }
        });
    }

    #[test]
    fn current_control_failures_allow_retry_from_the_last_confirmed_position() {
        owner().with(|| {
            let segments = RwSignal::new(vec![segment()]);
            for during_resume in [false, true] {
                let quick = scanning();
                ready_scan(quick, "preview");
                let (id, request) = quick.begin_poll().unwrap();
                let position = if during_resume { 0 } else { 8_000 };
                quick.receive_position(id, request, Ok(status(position, PlaybackState::Playing)));
                quick.flag(segments);
                if during_resume {
                    quick.receive_pause(id, segments, Ok(status(position, PlaybackState::Paused)));
                    quick.receive_resume(
                        id,
                        "preview".into(),
                        Err("장치 오류".into()),
                        |_| panic!(),
                    );
                } else {
                    quick.receive_pause(id, segments, Err("장치 오류".into()));
                }
                assert!(quick.clip.with_untracked(Option::is_none));
                assert_eq!(quick.error.get_untracked(), "장치 오류");
                assert!(quick.narrowing.with_untracked(Option::is_none));
                quick.resume();
                assert_eq!(quick.clip.get_untracked().unwrap().range.start, position);
                assert_eq!(quick.error.get_untracked(), "");
            }
        });
    }

    fn finish_recording(quick: QuickReview, wav: Option<&str>) -> u64 {
        let mut info = recording();
        info.samples = segment().range.end;
        quick.start(info);
        ready_scan(quick, "first");
        let (first, request) = quick.begin_poll().unwrap();
        let mut boundary = status(SCAN_CHUNK, PlaybackState::Finished);
        boundary.session = Some("first".into());
        quick.receive_position(first, request, Ok(boundary));
        assert_eq!(quick.cursor.get_untracked(), SCAN_CHUNK);
        ready_scan(quick, "preview");
        quick
            .clip
            .update(|clip| clip.as_mut().unwrap().wav = wav.map(|wav| Ok(wav.to_owned())));
        let (last, request) = quick.begin_poll().unwrap();
        quick.receive_position(
            last,
            request,
            Ok(status(segment().range.end, PlaybackState::Finished)),
        );
        assert!(quick.clip.with_untracked(Option::is_none));
        assert_eq!(quick.cursor.get_untracked(), segment().range.end);
        last
    }

    #[test]
    fn the_last_timeline_survives_when_its_waveform_is_still_loading() {
        owner().with(|| {
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            let last = finish_recording(quick, None);
            let tail = SampleRange {
                start: SCAN_CHUNK,
                end: 505_600,
            };
            assert_eq!(untrack(|| quick.scan_range()), Some(tail));
            assert_eq!(quick.last_scan.get_untracked().unwrap().id, last);
            quick.receive_scan_wav(last, Ok("last waveform".into()));
            assert_eq!(
                scan_audio(quick.last_scan.get_untracked().as_ref(), tail),
                Some(Ok("last waveform".into()))
            );
            assert!(quick.clip.with_untracked(Option::is_none));
        });
    }

    #[test]
    fn a_delayed_waveform_does_not_change_the_error_selection_or_reopened_recording() {
        owner().with(|| {
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            let last = finish_recording(quick, None);
            quick.flag(RwSignal::new(vec![segment()]));
            quick.receive_scan_wav(last, Err("지난 구간 실패".into()));
            assert!(quick.narrowing.with_untracked(Option::is_some));
            assert_eq!(quick.error.get_untracked(), "");
            let next = finish_recording(quick, None);
            quick.receive_scan_wav(last, Ok("old".into()));
            let visible = quick.last_scan.get_untracked().unwrap();
            assert_eq!(visible.id, next);
            assert!(visible.wav.is_none());
            quick.receive_scan_wav(next, Err("마지막 구간 실패".into()));
            assert_eq!(untrack(|| quick.scan_range()), Some(visible.range));
            assert_eq!(
                scan_audio(quick.last_scan.get_untracked().as_ref(), visible.range),
                Some(Err("마지막 구간 실패".into()))
            );
            assert_eq!(quick.error.get_untracked(), "");
        });
    }

    #[test]
    fn space_after_the_last_sample_marks_the_heard_tail_across_the_chunk_boundary() {
        owner().with(|| {
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            finish_recording(quick, Some("last wave"));
            assert_eq!(
                untrack(|| quick.scan_range()),
                Some(SampleRange {
                    start: SCAN_CHUNK,
                    end: 505_600,
                })
            );
            quick.flag(RwSignal::new(vec![segment()]));
            assert_eq!(
                quick.narrowing.get_untracked().unwrap().path()[0],
                SampleRange {
                    start: 457_600,
                    end: 505_600,
                }
            );
            assert!(quick.clip.with_untracked(Option::is_none));
        });
    }

    #[test]
    fn skipping_to_the_end_or_leaving_review_never_marks_unheard_audio() {
        owner().with(|| {
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            let tail = SampleRange {
                start: 0,
                end: 32_000,
            };
            let mut line = segment();
            line.range = tail;
            let segments = RwSignal::new(vec![line]);
            quick.start(RecordingInfo {
                samples: tail.end,
                ..recording()
            });
            let id = ready_scan(quick, "preview");
            quick.receive_scan_wav(id, Ok("unheard waveform".into()));
            assert_eq!(untrack(|| quick.scan_range()), Some(tail));
            quick.skip(segments);
            assert_eq!(quick.cursor.get_untracked(), tail.end);
            assert!(untrack(|| quick.scan_range()).is_none());
            quick.flag(segments);
            assert!(quick.narrowing.with_untracked(Option::is_none));
            assert!(quick.clip.with_untracked(Option::is_none));
            finish_recording(quick, Some("last wave"));
            quick.exit();
            quick.flag(segments);
            assert!(quick.narrowing.with_untracked(Option::is_none));
        });
    }

    #[test]
    fn cancelling_at_the_end_keeps_the_last_heard_candidate_without_replaying() {
        owner().with(|| {
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            let segments = RwSignal::new(vec![segment()]);
            finish_recording(quick, Some("tail"));
            let tail = untrack(|| quick.scan_range()).unwrap();
            quick.flag(segments);
            let original = quick.narrowing.get_untracked().unwrap().path()[0];
            quick.choose(Half::Back);
            quick.cancel_step();
            assert!(quick.narrowing.with_untracked(Option::is_none));
            assert!(quick.clip.with_untracked(Option::is_none));
            assert_eq!(untrack(|| quick.scan_range()), Some(tail));
            quick.flag(segments);
            let search = quick.narrowing.get_untracked().unwrap();
            assert_eq!(search.path(), &[original]);
            assert_eq!(search.final_ranges(), []);
        });
    }

    #[test]
    fn leaving_the_untouched_default_at_the_end_does_not_consume_the_last_word() {
        owner().with(|| {
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            let segments = RwSignal::new(vec![segment()]);
            let last = finish_recording(quick, None);
            quick.flag(segments);
            quick.receive_scan_wav(last, Ok("tail".into()));
            assert!(quick.analysis_wav.with_untracked(Option::is_none));
            quick.preview(Some(Half::Back));
            quick.confirm(Callback::new(|()| panic!("unexpected save")));
            assert!(quick.narrowing.with_untracked(Option::is_none));
            assert!(quick.clip.with_untracked(Option::is_none));
            assert!(quick.preview_cursor.with_untracked(Option::is_none));
            assert!(!quick.saving.get_untracked());
            let tail = untrack(|| quick.scan_range()).unwrap();
            assert_eq!(
                scan_audio(quick.last_scan.get_untracked().as_ref(), tail),
                Some(Ok("tail".into()))
            );
            quick.flag(segments);
            assert_eq!(
                quick.narrowing.get_untracked().unwrap().path()[0].start,
                457_600
            );
        });
    }

    #[test]
    fn a_pause_that_reaches_the_end_keeps_the_scan_for_cancellation() {
        owner().with(|| {
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            let segments = RwSignal::new(Vec::new());
            quick.start(RecordingInfo {
                samples: 32_000,
                ..recording()
            });
            let id = ready_scan(quick, "preview");
            quick.flag(segments);
            quick.receive_pause(id, segments, Ok(status(32_000, PlaybackState::Finished)));
            quick.cancel_step();
            quick.receive_scan_wav(id, Ok("complete".into()));
            let range = SampleRange {
                start: 0,
                end: 32_000,
            };
            assert_eq!(untrack(|| quick.scan_range()), Some(range));
            assert_eq!(
                scan_audio(quick.last_scan.get_untracked().as_ref(), range),
                Some(Ok("complete".into()))
            );
            quick.flag(segments);
            assert_eq!(quick.narrowing.get_untracked().unwrap().path(), &[range]);
        });
    }

    #[test]
    fn cancelling_mid_recording_resumes_at_the_pause_and_excludes_earlier_audio() {
        owner().with(|| {
            let quick = scanning();
            let segments = RwSignal::new(Vec::new());
            let id = ready_scan(quick, "preview");
            quick.flag(segments);
            quick.receive_pause(id, segments, Ok(status(16_000, PlaybackState::Paused)));
            quick.cancel_step();
            assert_eq!(quick.clip.get_untracked().unwrap().range.start, 16_000);
            let next = ready_scan(quick, "preview");
            quick.flag(segments);
            quick.receive_pause(next, segments, Ok(status(24_000, PlaybackState::Paused)));
            assert_eq!(
                quick.narrowing.get_untracked().unwrap().path()[0],
                SampleRange {
                    start: 16_000,
                    end: 24_000,
                }
            );
        });
    }

    #[test]
    fn a_saved_mark_consumes_the_heard_tail_but_a_failed_save_does_not() {
        owner().with(|| {
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            let segments = RwSignal::new(vec![segment()]);
            finish_recording(quick, Some("tail"));
            let saves = RwSignal::new(0);
            let on_saved = Callback::new(move |()| saves.update(|n| *n += 1));
            for result in [Err("저장 실패".into()), Ok(())] {
                quick.flag(segments);
                quick.choose(Half::Back);
                let ranges = quick.narrowing.get_untracked().unwrap().final_ranges();
                assert_eq!(ranges.len(), 1);
                let attempt = ErrorMarkBatch {
                    id: "attempt".into(),
                    recording_id: "r".into(),
                    recording_revision: 1,
                    ranges,
                    speaker: None,
                    others: Vec::new(),
                };
                quick
                    .marking
                    .update(|marking| marking.attempt = Some(attempt));
                quick.saving.set(true);
                quick.cancel_step();
                assert!(quick.marking.with_untracked(Marking::attempted));
                quick.receive_save(result, on_saved);
                if saves.get_untracked() == 0 {
                    assert_eq!(quick.error.get_untracked(), "저장 실패");
                    assert!(quick.marking.with_untracked(Marking::attempted));
                    quick.cancel_step();
                    assert_eq!(quick.error.get_untracked(), "");
                }
                assert!(!quick.marking.with_untracked(Marking::attempted));
                assert!(quick.narrowing.with_untracked(Option::is_none));
                assert!(quick.clip.with_untracked(Option::is_none));
            }
            assert_eq!(saves.get_untracked(), 1);
            quick.flag(segments);
            assert!(quick.narrowing.with_untracked(Option::is_none));
        });
    }

    #[test]
    fn a_waveform_failure_during_search_belongs_only_to_the_original_timeline() {
        owner().with(|| {
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            let segments = RwSignal::new(vec![segment()]);
            let last = finish_recording(quick, None);
            quick.flag(segments);
            quick.analysis_wav.set(Some(Ok("candidate".into())));
            quick.receive_scan_wav(last, Err("마지막 음성 읽기 실패".into()));
            assert_eq!(quick.error.get_untracked(), "");
            assert_eq!(
                quick.analysis_wav.get_untracked(),
                Some(Ok("candidate".into()))
            );
            quick.cancel_step();
            let tail = untrack(|| quick.scan_range()).unwrap();
            assert_eq!(
                scan_audio(quick.last_scan.get_untracked().as_ref(), tail),
                Some(Err("마지막 음성 읽기 실패".into()))
            );
            quick.flag(segments);
            assert!(quick.narrowing.with_untracked(Option::is_some));
        });
    }

    #[test]
    fn a_failed_scan_does_not_hide_the_waveform_when_playback_resumes() {
        owner().with(|| {
            let quick = scanning();
            let segments = RwSignal::new(Vec::new());
            let id = ready_scan(quick, "preview");
            quick.receive_scan_wav(id, Err("이전 음성 읽기 실패".into()));
            quick.flag(segments);
            quick.receive_pause(id, segments, Ok(status(16_000, PlaybackState::Paused)));
            quick.cancel_step();
            let next = ready_scan(quick, "next");
            quick.receive_scan_wav(next, Ok("resumed".into()));
            let range = untrack(|| quick.scan_range()).unwrap();
            assert_eq!(range.start, 16_000);
            assert_eq!(
                scan_audio(quick.clip.get_untracked().as_ref(), range),
                Some(Ok("resumed".into()))
            );
        });
    }

    fn line(text: &str, start: u64, end: u64) -> Segment {
        Segment {
            id: text.into(),
            text: text.into(),
            range: SampleRange { start, end },
            ..segment()
        }
    }

    #[test]
    fn skipping_stops_at_each_overlapping_boundary_regardless_of_storage_order() {
        owner().with(|| {
            let first = line("회의", 192_000, 220_800);
            let second = line("잠깐만요", 198_400, 225_600);
            for lines in [
                vec![first.clone(), second.clone()],
                vec![second.clone(), first.clone()],
            ] {
                let quick = scanning();
                let segments = RwSignal::new(lines);
                for at in [192_000, 198_400, 220_800, 225_600] {
                    quick.skip(segments);
                    assert_eq!(quick.cursor.get_untracked(), at);
                    assert_eq!(quick.heard_from.get_untracked(), at);
                    assert_eq!(quick.clip.get_untracked().unwrap().range.start, at);
                }
                quick.skip(segments);
                assert_eq!(quick.cursor.get_untracked(), recording().samples);
                assert!(quick.clip.with_untracked(Option::is_none));
            }
        });
    }

    #[test]
    fn coincident_edges_and_nested_lines_advance_once_and_exclude_skipped_audio() {
        owner().with(|| {
            let quick = scanning();
            let segments = RwSignal::new(vec![
                line("전체", 0, 64_000),
                line("시작", 0, 16_000),
                line("끼어든 말", 16_000, 24_000),
                line("빈 줄", 17_000, 17_000),
                line("이어서", 24_000, 64_000),
            ]);
            quick.skip(segments);
            assert_eq!(quick.cursor.get_untracked(), 16_000);
            quick.skip(segments);
            assert_eq!(quick.cursor.get_untracked(), 24_000);
            let id = ready_scan(quick, "preview");
            quick.flag(segments);
            quick.receive_pause(id, segments, Ok(status(32_000, PlaybackState::Paused)));
            assert_eq!(
                quick.narrowing.get_untracked().unwrap().path()[0],
                SampleRange {
                    start: 24_000,
                    end: 32_000
                }
            );
        });
    }

    #[test]
    fn error_candidates_follow_the_latest_audible_start_not_the_last_stored_line() {
        owner().with(|| {
            let segments = RwSignal::new(vec![
                line("잠깐만요", 198_400, 225_600),
                line("회의", 192_000, 220_800),
            ]);
            for (end, start) in [(198_400, 176_000), (198_401, 182_400)] {
                let quick = scanning();
                let id = ready_scan(quick, "preview");
                quick.flag(segments);
                quick.receive_pause(id, segments, Ok(status(end, PlaybackState::Paused)));
                assert_eq!(
                    quick.narrowing.get_untracked().unwrap().path()[0],
                    SampleRange { start, end }
                );
            }
        });
    }

    fn speaking(speaker: Option<&str>, start: u64, end: u64) -> Segment {
        Segment {
            speaker: speaker.map(str::to_owned),
            ..line(speaker.unwrap_or("모름"), start, end)
        }
    }

    fn searching_overlap(lines: Vec<Segment>) -> (QuickReview, RwSignal<Vec<Segment>>) {
        let quick = scanning();
        let segments = RwSignal::new(lines);
        let id = ready_scan(quick, "preview");
        quick.flag(segments);
        quick.receive_pause(id, segments, Ok(status(32_000, PlaybackState::Paused)));
        assert_eq!(
            quick.narrowing.get_untracked().unwrap().path(),
            &[SampleRange {
                start: 0,
                end: 32_000
            }]
        );
        (quick, segments)
    }

    #[test]
    fn overlapping_speakers_keep_separate_searches_and_are_saved_together() {
        owner().with(|| {
            let (quick, segments) = searching_overlap(vec![
                speaking(Some("B"), 8_000, 40_000),
                speaking(None, 16_000, 40_000),
                speaking(Some("A"), 0, 32_000),
                speaking(Some("C"), 32_000, 64_000),
            ]);
            let a = Some(SpeakerLine::Named("A".into()));
            let b = Some(SpeakerLine::Named("B".into()));
            assert_eq!(
                untrack(|| quick.targets(segments)),
                [None, a.clone(), b.clone(), Some(SpeakerLine::Unknown)]
            );
            let front = SampleRange {
                start: 0,
                end: 16_000,
            };
            let back = SampleRange {
                start: 16_000,
                end: 32_000,
            };
            quick.choose_target_at(segments, 1);
            quick.choose(Half::Back);
            quick.choose_target_at(segments, 2);
            assert_eq!(quick.narrowing.get_untracked().unwrap().final_ranges(), []);
            quick.choose(Half::Front);
            quick.choose_target_at(segments, 1);
            assert_eq!(
                quick.narrowing.get_untracked().unwrap().final_ranges(),
                [back]
            );
            quick.choose_target_at(segments, 9);
            assert_eq!(quick.marking.get_untracked().target, a);
            quick.choose_target_at(segments, 3);
            quick.cancel_step();
            assert!(quick.narrowing.with_untracked(Option::is_some));

            let recording = quick.recording.get_untracked().unwrap();
            let attempt = quick.batch(&recording, || "both".into()).unwrap();
            assert_eq!(
                attempt,
                ErrorMarkBatch {
                    id: "both".into(),
                    recording_id: "r".into(),
                    recording_revision: 1,
                    ranges: vec![front],
                    speaker: b,
                    others: vec![SpeakerRanges {
                        ranges: vec![back],
                        speaker: a,
                    }],
                }
            );
            quick
                .marking
                .update(|marking| marking.attempt = Some(attempt.clone()));
            quick.saving.set(true);
            quick.receive_save(Err("저장 실패".into()), Callback::new(|()| {}));
            quick.choose_target_at(segments, 0);
            assert_eq!(
                quick.marking.get_untracked().target,
                Some(SpeakerLine::Unknown)
            );
            assert_eq!(quick.marking.get_untracked().attempt, Some(attempt));
            quick.receive_save(Ok(()), Callback::new(|()| {}));
            assert_eq!(quick.marking.get_untracked().target, None);
            assert_eq!(untrack(|| quick.marked()), []);
        });
    }

    #[test]
    fn speaker_choices_appear_only_when_two_speakers_share_the_candidate() {
        owner().with(|| {
            for (lines, shown) in [
                (
                    vec![speaking(None, 0, 32_000), speaking(None, 8_000, 32_000)],
                    false,
                ),
                (
                    vec![
                        speaking(Some("A"), 0, 32_000),
                        speaking(Some("B"), 32_000, 64_000),
                    ],
                    false,
                ),
                (
                    vec![
                        speaking(Some("A"), 0, 32_000),
                        speaking(None, 8_000, 32_000),
                    ],
                    true,
                ),
            ] {
                let (quick, segments) = searching_overlap(lines);
                let marks = RwSignal::new(Vec::new());
                let on_confirm = Callback::new(|()| {});
                quick.choose_target_at(segments, 1);
                assert_eq!(quick.marking.get_untracked().target.is_some(), shown);
                let html = untrack(|| {
                    view! { <NarrowingPanel quick segments marks on_confirm/> }.to_html()
                });
                assert_eq!(html.contains("오류를 표시할 화자"), shown);
                assert_eq!(html.contains("화자 미확정"), shown);
            }
        });
    }

    fn scan_context(quick: QuickReview, lines: Vec<Segment>) -> String {
        let segments = RwSignal::new(lines);
        let marks = RwSignal::new(Vec::new());
        let html = untrack(|| {
            view! { <ScanPanel quick segments marks editable=Signal::stored(true)/> }.to_html()
        });
        let (_, context) = html.split_once("class=\"transcript-context\"").unwrap();
        context.into()
    }

    #[test]
    fn scan_context_matches_the_timeline_even_when_storage_order_is_reversed() {
        owner().with(|| {
            let quick = scanning();
            quick.cursor.set(200_000);
            let context = scan_context(
                quick,
                vec![
                    line("잠깐만요", 198_400, 225_600),
                    line("회의", 192_000, 220_800),
                    line("지난 말", 164_000, 184_000),
                ],
            );
            assert!(!context.contains("지난 말"));
            assert!(context.find("회의").unwrap() < context.find("잠깐만요").unwrap());
        });
    }

    #[test]
    fn recent_interjections_do_not_hide_the_line_still_playing() {
        owner().with(|| {
            let quick = scanning();
            quick.cursor.set(200_000);
            let context = scan_context(
                quick,
                vec![
                    line("회의", 160_000, 220_800),
                    line("첫째", 172_000, 180_000),
                    line("둘째", 185_000, 200_000),
                ],
            );
            assert!(context.find("회의").unwrap() < context.find("둘째").unwrap());
            assert!(!context.contains("첫째"));
            assert_eq!(context.matches("playing-line").count(), 1);
            let (highlight, _) = context.split_once("둘째").unwrap();
            assert!(highlight.find("playing-line").unwrap() < highlight.find("회의").unwrap());
        });
    }

    #[test]
    fn simultaneous_lines_stay_visible_until_their_own_end() {
        owner().with(|| {
            let quick = scanning();
            let lines = vec![
                line("회의", 160_000, 220_800),
                line("첫째", 190_000, 205_000),
                line("둘째", 195_000, 210_000),
            ];
            quick.cursor.set(200_000);
            let together = scan_context(quick, lines.clone());
            assert!(together.find("회의").unwrap() < together.find("첫째").unwrap());
            assert!(together.find("첫째").unwrap() < together.find("둘째").unwrap());
            assert_eq!(together.matches("playing-line").count(), 3);

            quick.cursor.set(205_000);
            let after = scan_context(quick, lines);
            assert!(!after.contains("첫째"));
            assert!(after.find("회의").unwrap() < after.find("둘째").unwrap());
            assert_eq!(after.matches("playing-line").count(), 2);
        });
    }

    #[test]
    fn context_excludes_other_recordings_versions_and_unheard_history() {
        owner().with(|| {
            let quick = scanning();
            quick.heard_from.set(180_000);
            quick.cursor.set(200_000);
            let lines = vec![
                line("건너뛴 말", 161_000, 180_000),
                line("방금 들은 말", 180_000, 192_000),
                Segment {
                    recording_id: "other".into(),
                    ..line("다른 녹음", 198_000, 214_000)
                },
                Segment {
                    recording_revision: 2,
                    ..line("다른 버전", 199_000, 214_000)
                },
                line("빈 줄", 199_000, 199_000),
                line("이후 발화", 200_001, 220_000),
            ];
            let context = scan_context(quick, lines.clone());
            assert!(context.contains("방금 들은 말"));
            assert_eq!(context.matches("class=\"transcript\"").count(), 1);
            assert!(!context.contains("playing-line"));
            quick.cursor.set(224_000);
            let after = scan_context(quick, lines);
            assert!(!after.contains("방금 들은 말"));
            assert!(after.contains("이후 발화"));
        });
    }

    #[test]
    fn context_fills_a_spare_row_with_the_later_start_when_end_times_match() {
        owner().with(|| {
            let quick = scanning();
            let long = line("긴 발화", 150_000, 190_000);
            let short = line("짧은 말", 182_000, 190_000);
            let last = line("마지막", 185_000, 220_800);
            for lines in [
                vec![long.clone(), short.clone(), last.clone()],
                vec![last, short, long],
            ] {
                for (at, active) in [(200_000, 1), (220_800, 0)] {
                    quick.cursor.set(at);
                    let context = scan_context(quick, lines.clone());
                    assert!(!context.contains("긴 발화"));
                    assert!(context.find("짧은 말").unwrap() < context.find("마지막").unwrap());
                    assert_eq!(context.matches("playing-line").count(), active);
                }
            }
        });
    }

    #[test]
    fn skipping_reaches_both_edges_of_a_silent_gap() {
        owner().with(|| {
            let quick = scanning();
            quick.cursor.set(5_000);
            let segments = RwSignal::new(vec![line("앞", 0, 16_000), line("뒤", 160_000, 176_000)]);
            quick.skip(segments);
            assert_eq!(quick.cursor.get_untracked(), 16_000);
            quick.skip(segments);
            assert_eq!(quick.cursor.get_untracked(), 160_000);
        });
    }

    #[test]
    fn navigation_and_error_selection_use_only_the_current_recording_revision() {
        owner().with(|| {
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            quick.recording.set(Some(recording()));
            let mut foreign = segment();
            foreign.id = "foreign".into();
            foreign.recording_id = "other".into();
            foreign.range.start = 470_000;
            let mut stale = segment();
            stale.id = "stale".into();
            stale.recording_revision = 2;
            stale.range.start = 479_200;
            let segments = RwSignal::new(vec![foreign, segment(), stale]);
            quick.skip(segments);
            assert_eq!(quick.cursor.get_untracked(), 473_600);
            quick.heard_from.set(400_000);
            quick.cursor.set(480_000);
            quick.flag(segments);
            assert_eq!(
                quick.narrowing.get_untracked().unwrap().path()[0],
                SampleRange {
                    start: 457_600,
                    end: 480_000
                }
            );
        });
    }

    #[test]
    fn space_during_next_chunk_preparation_marks_the_last_confirmed_position() {
        owner().with(|| {
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            quick.recording.set(Some(recording()));
            quick.cursor.set(480_000);
            quick.preparing.set(true);
            quick.clip.set(Some(Clip {
                id: 2,
                range: SampleRange {
                    start: 480_000,
                    end: 960_000,
                },
                scan: true,
                session: None,
                pending: None,
                wav: None,
            }));
            let segments = RwSignal::new(vec![segment()]);
            quick.flag(segments);
            assert!(quick.narrowing.with_untracked(Option::is_some));
            assert_eq!(
                quick.narrowing.get_untracked().unwrap().path()[0],
                SampleRange {
                    start: 457_600,
                    end: 480_000
                }
            );
            assert!(quick.clip.with_untracked(Option::is_none));
            assert!(!quick.is_current(2));
            assert_eq!(quick.cursor.get_untracked(), 480_000);
            assert!(quick.preparation_pending());
        });
    }

    #[test]
    fn leaving_quick_review_blocks_other_playback_until_preparation_cleanup_finishes() {
        owner().with(|| {
            let workspace = crate::workspace::Workspace::editing();
            workspace.flow.update(|flow| {
                flow.start(seamone_core::review_flow::ReviewMode::Binary, &[segment()]);
            });
            workspace.quick.preparing.set(true);
            workspace.quick.exit();
            assert!(workspace.quick.preparation_pending());
            workspace.play();
            assert!(!workspace.flow.get_untracked().busy());
            assert!(workspace.playback.with_untracked(Option::is_none));
            workspace.quick.preparing.set(false);
            assert!(!workspace.quick.preparation_pending());
        });
    }

    fn clip() -> Clip {
        Clip {
            id: 7,
            range: SampleRange {
                start: 32_000,
                end: 48_000,
            },
            scan: true,
            session: Some("preview".into()),
            pending: None,
            wav: None,
        }
    }

    fn status(position: u64, state: PlaybackState) -> PlaybackStatus {
        PlaybackStatus {
            session: Some("preview".into()),
            position,
            state,
            heard: false,
            error: None,
        }
    }

    #[test]
    fn positions_are_absolute_source_samples_and_only_runtime_finish_advances() {
        let clip = clip();
        assert_eq!(
            clip.observe(&status(36_000, PlaybackState::Playing))
                .unwrap(),
            (36_000, false)
        );
        assert_eq!(
            clip.observe(&status(48_000, PlaybackState::Paused))
                .unwrap(),
            (48_000, false)
        );
        assert_eq!(
            clip.observe(&status(48_000, PlaybackState::Finished))
                .unwrap(),
            (48_000, true)
        );
    }

    #[test]
    fn stale_sessions_errors_and_positions_outside_the_clip_are_rejected() {
        let mut clip = clip();
        let mut stale = status(36_000, PlaybackState::Playing);
        stale.session = Some("old".into());
        let mut failed = status(36_000, PlaybackState::Failed);
        failed.error = Some("device disconnected".into());
        for wrong in [
            stale,
            status(31_999, PlaybackState::Playing),
            status(48_001, PlaybackState::Playing),
            status(40_000, PlaybackState::Finished),
            status(32_000, PlaybackState::Idle),
            failed,
        ] {
            assert!(clip.observe(&wrong).is_err());
        }
        clip.session = None;
        let mut missing = status(32_000, PlaybackState::Ready);
        missing.session = None;
        assert!(clip.observe(&missing).is_err());
    }

    #[test]
    fn a_failed_preview_keeps_the_last_position_without_republishing_it() {
        owner().with(|| {
            use std::sync::{
                Arc,
                atomic::{AtomicUsize, Ordering},
            };
            let quick =
                QuickReview::new(RwSignal::new(String::new()), RwSignal::new(String::new()));
            quick.cursor.set(36_000);
            quick.clip.set(Some(clip()));
            let reads = Arc::new(AtomicUsize::new(0));
            let observed = Arc::clone(&reads);
            let position = Memo::new(move |_| {
                observed.fetch_add(1, Ordering::Relaxed);
                quick.cursor.get()
            });
            assert_eq!(position.get(), 36_000);
            quick.failed(7, "device disconnected".into());
            assert_eq!(position.get(), 36_000);
            assert_eq!(reads.load(Ordering::Relaxed), 1);
            assert!(quick.clip.with_untracked(Option::is_none));
            assert_eq!(quick.error.get_untracked(), "device disconnected");
        });
    }

    #[test]
    fn waveform_data_does_not_change_the_session_or_its_position() {
        let mut clip = clip();
        let recording_range = clip.range;
        let paused = status(36_000, PlaybackState::Paused);
        let before = clip.observe(&paused).unwrap();
        clip.wav = Some(Ok("waveform".into()));
        assert_eq!(
            scan_audio(Some(&clip), recording_range),
            Some(Ok("waveform".into()))
        );
        assert_eq!(clip.observe(&paused).unwrap(), before);
        assert_eq!(clip.session.as_deref(), Some("preview"));
        assert!(
            scan_audio(
                Some(&clip),
                SampleRange {
                    start: 0,
                    end: 16_000
                }
            )
            .is_none()
        );
        clip.scan = false;
        assert!(scan_audio(Some(&clip), recording_range).is_none());
    }
}
