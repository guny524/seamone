export const installReviewFixture = ({
  wav, infoSeen, invalidFirst, quick, long, branch, overlap, microphone, keyboard,
  firstTranscription, emptyLibrary, inferenceAvailable = false, failInitialLibrary, holdInitialLibrary, model,
  language = {kind:'fixed',language:'ko'}, setup, permissions, failInitialSetup, failInitialPermissions, readOnly = false,
}) => {
    const modelBytes = 487601967;
    const recording = { id: 'r', name: '시험 녹음.wav', samples: long ? 512000 : quick ? 102400 : 19200, revision: 1, engine: 'test', model: 'fixture' };
    const pending = '아직 받아쓰지 않음';
    if (firstTranscription) Object.assign(recording, {engine: pending, model: ''});
    const transcribed = item => ['첫 번째 자동 전사문', '두 번째 자동 전사문', '세 번째 자동 전사문'].map((text, i) => ({
      id: `${item.id === 'r' ? '' : item.id + '-'}s${i + 1}`, recording_id: item.id, recording_revision: item.revision,
      revision: 1, range: { start: i * 6400, end: (i + 1) * 6400 },
      machine_text: text, text, verdict: null, needs_correction: false, verified: null,
    }));
    const storage = firstTranscription && window.sessionStorage;
    const restored = storage && JSON.parse(storage.getItem('first-transcription'));
    const recordings = restored ? restored.recordings : emptyLibrary ? [] : [recording];
    const segments = restored ? restored.segments : firstTranscription || emptyLibrary ? [] : transcribed(recording);
    const summaries = {};
    const cleanup = {};
    if (keyboard) {
      Object.assign(recording, {language:'ko',name:'받아쓰기 10시 24분', samples:keyboard === 'multiple' ? 19200 : 6400});
      const raw = '어 내일 회의는 세 시 아니 네 시에 시작해요';
      const cleaned = '내일 회의는 네 시에 시작해요.';
      if (keyboard !== 'multiple') {
        segments.splice(1);
        Object.assign(segments[0], {machine_text:raw,text:raw});
      }
      const file = {...recording, id:'file', name:'발표.m4a', samples:307200};
      const memo = {...recording, id:'memo', name:'주간 회의 녹음', samples:11592000};
      recordings.push(memo,file);
      Object.assign(summaries, {
        r:{kind:'dictation', saved_at:'2026-12-17 10:24', target_app:keyboard === 'multiple' ? null : '메일', preview:cleaned, original:'unlabeled', cleanup:'unlabeled'},
        file:{kind:'file', saved_at:'2026-12-16 09:45', original:'draft'},
        memo:{kind:'recording', saved_at:'2026-12-17 10:15', original:'confirmed'},
      });
      cleanup.r = { transcript:{raw:keyboard === 'multiple' ? segments.map(s=>s.text).join(' ') : raw, cleaned, outcome:'cleaned'},
        delivery:keyboard === 'multiple' ? 'no_field' : 'inserted', field_draft:null, edited:null, revision:0, confirmed:false, stale:false };
    }
    if (invalidFirst) segments[0].range.end = 0;
    if (quick) {
      segments[0].range = {start:0,end:24000};
      segments[0].text = '첫 번째 최신전사문';
      segments[0].needs_correction = true;
      segments[1].range = {start:27200,end:52800};
      segments[2].range = long ? {start:473600,end:505600} : {start:64000,end:80000};
    }
    if (overlap) {
      Object.assign(segments[0], {speaker:'A',range:{start:0,end:24000}});
      Object.assign(segments[1], {speaker:'B',range:{start:8000,end:32000}});
      segments[2].range = {start:16000,end:40000};
    }
    if (branch) {
      // The latest line starts 20000 samples in, so the 1-second lookback starts at 4000.
      segments[1].range.start = 20000;
      segments[1].machine_timing = [
        { text:'두 번째 ', range:{start:20000,end:22400} },
        { text:'자동 전사문', range:{start:22400,end:52800} },
      ];
      // The edited first line must never use the machine's token locations.
      segments[0].machine_timing = [
        { text:segments[0].machine_text, range:{start:1600,end:23000} },
      ];
    }
    const proofs = new Map(); const events = new Map(); const batches = new Map();
    const state = { segments, recordings, summaries, cleanup, copied:[], cleanupSaves:[], saves: 0, holdNextSave: false, failNextSave: false, infoSeen, exports: 0,
      microphone: { state: microphone ? 'idle' : 'unavailable' }, finishCalls: [], failMicSave: false, nextImport: null,
      inferenceAvailable, transcribeCalls: [], modelControls: [],
      download: restored?.download ?? (!inferenceAvailable ? {state:'unavailable'}
        : !model || model === 'ready' ? {state:'ready'} : {state:model, received:0, total:modelBytes}),
      failLibrary: failInitialLibrary ? '보관함 초기 조회 실패' : null, holdLibrary: holdInitialLibrary,
      marks: restored?.marks ?? [], markCalls: [], rangeCalls: [], playCalls: [], speeds: [], controlCalls: [], reviewCalls: 0, reviewPlaybackCalls: 0, endedCalls: 0, holdNextPlayback: false, holdNextStop: false, failNextMark: false, failMarkSpeaker: null, lostMarkReply: false };
    const storedLanguage = window.sessionStorage?.getItem('seamone-language');
    Object.assign(state, {
      setup: window.sessionStorage?.getItem('seamone-setup') ?? setup,
      options: JSON.parse(window.sessionStorage?.getItem('seamone-options') ?? '{"verbatim":false,"collect_edits":false}'),
      setupCalls: [], failSetup: failInitialSetup, failPermissions: failInitialPermissions,
      permissions: permissions ?? {microphone:'unsupported',accessibility:'unsupported'},
    });
    Object.assign(state, { language: storedLanguage ? JSON.parse(storedLanguage) : language, languageCalls: [], failNextLanguage: null, dictation: {phase:'idle'}, invoked: [] });
    const persist = () => {
      if (storage) storage.setItem('first-transcription', JSON.stringify({
        recordings, segments, marks: state.marks, download: state.download,
      }));
    };
    state.setDownload = download => { state.download = download; state.pendingModelControl = null; persist(); };
    const applyModelControl = () => {
      const pending = state.pendingModelControl;
      if (!pending) return;
      const current = state.download;
      const progress = {received: current.received ?? 0, total: current.total ?? modelBytes};
      if (pending === 'cancel') state.setDownload({state:'missing', received:0, total:progress.total});
      else if (pending === 'pause') state.setDownload({state:'paused', ...progress});
      else if (current.state === 'waiting_for_network') state.setDownload({state:'downloading', ...progress});
      state.pendingModelControl = null;
    };
    Object.assign(state,{desktops:[],findCalls:0,handoffCalls:[],handoff:null,receiveCalls:[],receiving:null,savedOnStop:null});
    const phoneOnly = ['find_desktops','start_handoff','confirm_handoff','cancel_handoff','get_handoff_status'];
    const desktopOnly = ['start_receiving','stop_receiving','get_receive_status','answer_handoff'];
    state.output = {session:null, state:'idle', position:0, heard:false, error:null};
    state.autoOutput = true;
    state.statusPolls = 0;
    state.holdControl = false;
    state.holdPlayReply = false;
    state.holdStatusReply = false;
    state.holdNextWave = false;
    state.holdNextReviewPlayback = false;
    state.outputCommands = [];
    state.processOutput = () => {
      for (const action of state.outputCommands.splice(0)) {
        const proof = proofs.get(state.output.session);
        if (!proof || state.output.state === 'failed') continue;
        if (action.kind === 'play') {
          if (state.output.position === proof.end) state.output.position = proof.start;
          state.output.state = 'playing';
        } else if (action.kind === 'pause') state.output.state = 'paused';
        else if (action.kind === 'seek') {
          state.output.position = action.at;
          if (state.output.state === 'finished') state.output.state = 'paused';
        }
      }
    };
    state.advanceOutput = frames => {
      state.processOutput();
      const output = state.output, proof = proofs.get(output.session);
      if (output.state !== 'playing' || !proof) return;
      const start = output.position, end = Math.min(proof.end,start + frames);
      proof.ranges.push([start,end]);
      const merged = [];
      for (const range of proof.ranges.toSorted((a,b) => a[0]-b[0])) {
        const last = merged.at(-1);
        if (last && range[0] <= last[1]) last[1] = Math.max(last[1],range[1]);
        else merged.push([...range]);
      }
      proof.ranges = merged;
      proof.complete = merged.length === 1 && merged[0][0] === proof.start && merged[0][1] === proof.end;
      output.position = end; output.heard = proof.complete;
      if (end === proof.end) output.state = 'finished';
    };
    const prepareOutput = (id,revision,range) => {
      proofs.clear();
      state.outputCommands.length = 0;
      const session = crypto.randomUUID();
      proofs.set(session,{id,revision,start:range.start,end:range.end,ranges:[],complete:false});
      state.outputRange = {...range};
      state.output = {session,state:'ready',position:range.start,heard:false,error:null};
      return session;
    };
    window.__REVIEW_TEST__ = state;
    const copy = value => JSON.parse(JSON.stringify(value));
    const addRecording = (prefix, name) => {
      let id = prefix;
      for (let n = 2; recordings.some(item => item.id === id); n++) id = `${prefix}-${n}`;
      const saved = {...recording, id, name, engine:pending, model:''};
      recordings.unshift(saved);
      persist();
      return copy(saved);
    };
    const failOnce = key => {
      const error = state[key];
      state[key] = null;
      if (error) throw error;
    };
    const rangeWav = range => {
      const wave = new Uint8Array(44 + (range.end - range.start) * 2);
      wave.set(Uint8Array.from(atob(wav.slice(0,60)).slice(0,44), char => char.charCodeAt(0)));
      const header = new DataView(wave.buffer);
      header.setUint32(4, wave.length - 8, true); header.setUint32(40, wave.length - 44, true);
      if (branch) {
        const pattern = [0, 24000, 0, -24000]; // Tone only in unit 4, 4 kHz at 16 kHz.
        for (let i = Math.max(range.start,20000); i < Math.min(range.end,24000); i++) {
          header.setInt16(44 + (i-range.start)*2,pattern[i%4],true);
        }
      }
      let binary = '';
      for (let i = 0; i < wave.length; i += 8192) binary += String.fromCharCode(...wave.subarray(i,i+8192));
      return btoa(binary);
    };
    window.__TAURI__ = { core: { invoke: async (command, args) => {
      if (args instanceof Map) throw 'IPC arguments must be plain JSON objects';
      state.invoked.push(command);
      if (command === 'get_dictation') return copy(state.dictation);
      if (command === 'get_dictation_options') {
        failOnce('failReadOptions');
        return copy(state.options);
      }
      if (command === 'set_dictation_options') {
        if (typeof args.verbatim !== 'boolean' || typeof args.collect_edits !== 'boolean'
            || Object.keys(args).length !== 2) throw '입력 동작 설정이 잘못됐습니다';
        failOnce('failSaveOptions');
        state.options = copy(args);
        window.sessionStorage?.setItem('seamone-options', JSON.stringify(args));
        return;
      }
      if (command === 'open_dictation') {
        if (state.dictation.phase !== 'done' || args.token !== state.dictation.token ||
            typeof args.token !== 'number' || Object.keys(args).length !== 1) throw '현재 결과가 아닙니다';
        failOnce('failOpenDictation');
        (state.openedDictations ??= []).push(copy(args));
        state.dictation = {phase:'idle'};
        return;
      }
      if (command === 'copy_dictation') {
        failOnce('failCopyDictation');
        state.dictationCopies = (state.dictationCopies ?? 0) + 1;
        return;
      }
      if (command === 'close_dictation') {
        failOnce('failCloseDictation');
        state.dictation = {phase:'idle'};
        return;
      }
      if (command === 'resolve_dictation') {
        if (args.token !== state.dictation.token || state.dictation.phase !== 'save_pending'
            || typeof args.save !== 'boolean' || Object.keys(args).length !== 2) throw '저장 요청이 아닙니다';
        (state.resolutions ??= []).push(copy(args));
        state.dictation = args.save ? {phase:'transcribing'} : {phase:'cancelled'};
        return;
      }
      if (command === 'open_settings') {
        failOnce('failSettings');
        (state.settingsCalls ??= []).push(copy(args));
        return;
      }
      if (command === 'get_setup') {
        failOnce('failSetup');
        if (!state.language) return 'language';
        return state.setup === 'language' ? 'model' : state.setup ?? 'done';
      }
      if (command === 'set_setup') {
        if (!['language','model','permissions','practice','done'].includes(args.step)) throw '잘못된 첫 실행 단계';
        state.setupCalls.push(args.step);
        failOnce('failSetup');
        state.setup = args.step;
        window.sessionStorage?.setItem('seamone-setup', args.step);
        return;
      }
      if (command === 'get_permissions') {
        if (!microphone) throw '이 기기에서는 권한을 조회할 수 없습니다';
        failOnce('failPermissions');
        return copy(state.permissions);
      }
      if (command === 'get_library') {
        const page = { recordings: copy(recordings), summaries:copy(summaries), info_seen: state.infoSeen, pending_training: segments.filter(s => s.verified).length, retry_training:0, inference_available: state.inferenceAvailable };
        if (state.holdLibrary) await new Promise(resolve => { state.releaseLibrary = resolve; });
        failOnce('failLibrary');
        return page;
      }
      if (command === 'get_segments') {
        failOnce('failSegments');
        return { segments: copy(segments.filter(s => s.recording_id === args.recordingId)), next_offset: null };
      }
      if (command === 'get_capture_status') return copy(state.microphone);
      if (command === 'can_edit_review') return !readOnly;
      if (readOnly && ['save_error_mark', 'save_error_marks', 'save_review'].includes(command)) throw '이 기기에서는 검수를 편집할 수 없습니다.';
      if (phoneOnly.includes(command) && !readOnly) throw `desktop UI sent ${command}`;
      if (desktopOnly.includes(command) && readOnly) throw `Command ${command} not found`;
      if (command === 'find_desktops') { state.findCalls++; return copy(state.desktops); }
      if (command === 'get_handoff_status') return copy(state.handoff);
      if (command === 'start_handoff') {
        state.handoffCalls.push([command,copy(args)]);
        if (!state.desktops.some(desktop => desktop.id === args.desktopId)) throw '찾은 목록에 없는 데스크톱입니다.';
        state.handoff = {session:'handoff-1',step:{state:'connecting'}};
        return copy(state.handoff);
      }
      if (command === 'confirm_handoff' || command === 'cancel_handoff') {
        state.handoffCalls.push([command,copy(args)]);
        if (args.session !== state.handoff?.session) throw '이미 다른 전송으로 바뀌었습니다.';
        state.handoff.step = command === 'cancel_handoff' ? {state:'cancelled'} : {state:'waiting',code:state.handoff.step.code};
        return;
      }
      if (command === 'get_receive_status') return copy(state.receiving);
      if (command === 'start_receiving') { state.receiving = {name:'서재 맥',visit:null}; return copy(state.receiving); }
      if (command === 'stop_receiving') {
        const last = state.receiving;
        state.receiving = null;
        if (state.savedOnStop) {
          state.recordings.unshift(state.savedOnStop);
          last.visit.step = {state:'saved',recording:state.savedOnStop};
        }
        return copy(last);
      }
      if (command === 'answer_handoff') {
        state.receiveCalls.push(copy(args));
        if (args.session !== state.receiving?.visit?.session) throw '이미 다른 전송으로 바뀌었습니다.';
        state.receiving.visit.step = args.accept ? {state:'receiving',received:0,total:200} : {state:'declined'};
        return;
      }
      if (command === 'start_recording') {
        if (Object.keys(args).length) throw 'start takes no arguments';
        state.microphone = { state: 'starting', session_id: 'microphone-session' };
        return copy(state.microphone);
      }
      if (command === 'pause_recording') {
        if (args.sessionId !== state.microphone.session_id || !['recording','paused'].includes(state.microphone.state)) throw 'stale microphone session';
        failOnce('failPause');
        state.microphone.state = args.paused ? 'paused' : 'recording';
        state.microphone.tenth ??= 0;
        return copy(state.microphone);
      }
      if (command === 'finish_recording') {
        if (args.sessionId !== state.microphone.session_id) throw 'stale microphone session';
        state.finishCalls.push(copy(args));
        await new Promise(resolve => { state.releaseMicFinish = resolve; });
        if (state.failMicSave) {
          state.failMicSave = false;
          state.microphone = { state: 'interrupted', session_id: args.sessionId, elapsed_seconds: 12, reason: '시험 저장 실패' };
          throw '시험 저장 실패';
        }
        state.microphone = { state: 'idle' };
        if (!args.save) return null;
        return addRecording('captured', '마이크 녹음.wav');
      }
      if (command === 'import_audio') {
        if (Object.keys(args).length) throw 'import takes no path or audio payload';
        failOnce('failImport');
        const filename = state.nextImport;
        state.nextImport = null;
        if (!filename) return null;
        return addRecording('imported', filename);
      }
      if (command === 'get_model_download') {
        if (Object.keys(args).length) throw 'model download status takes no arguments';
        applyModelControl();
        return copy(state.download);
      }
      if (command === 'control_model_download') {
        if (Object.keys(args).join() !== 'action' || !['start','pause','cancel'].includes(args.action)) throw 'model download control takes only an action';
        state.modelControls.push(args.action);
        const current = state.download;
        if (['unavailable','ready','verifying'].includes(current.state)) return copy(current);
        if (['downloading','waiting_for_network'].includes(current.state)) {
          if (state.pendingModelControl !== 'cancel') state.pendingModelControl = args.action;
          return copy(current);
        }
        const progress = {received: current.received ?? 0, total: current.total ?? modelBytes};
        if (args.action === 'cancel') state.setDownload({state:'missing', received:0, total:progress.total});
        else if (args.action === 'start') state.setDownload({state:'downloading', ...progress});
        return copy(state.download);
      }
      if (command === 'get_transcription_progress') {
        const rows = (state.completedLines?.[args.recordingId] ?? []).slice(args.offset, args.offset + 64);
        if (state.holdProgress) await new Promise(resolve => { state.releaseProgress = resolve; });
        return copy(rows);
      }
      if (command === 'transcribe_recording') {
        state.transcribeCalls.push(copy(args));
        if (!state.inferenceAvailable) throw '이 설치본에는 Whisper 엔진이 없습니다.';
        if (state.download.state !== 'ready') throw '음성 인식 모델을 아직 받지 못했습니다. 모델 내려받기가 끝난 뒤 다시 받아쓰세요. 저장한 녹음은 그대로 있습니다.';
        const selected = recordings.find(r => r.id === args.recordingId);
        if (!selected || selected.engine !== pending) throw '이미 받아쓴 녹음입니다. 기존 수정본을 그대로 사용하세요.';
        if (state.holdTranscription) await new Promise(resolve => { state.releaseTranscription = resolve; });
        failOnce('failTranscription');
        if (selected.engine !== pending) throw '다른 요청이 이 녹음을 이미 받아썼습니다.';
        const result = state.emptyTranscription ? [] : transcribed(selected);
        segments.push(...result);
        selected.engine = 'whisper-rs 0.16 + Silero VAD 5.1.2';
        selected.model = 'fixture';
        persist();
        return copy(result);
      }
      if (command === 'get_error_marks') {
        failOnce('failMarks');
        return { marks: copy(state.marks.filter(m => m.recording_id === args.recordingId)), next_offset: null };
      }
      if (command === 'get_recording_playback') {
        state.rangeCalls.push(copy(args.range));
        if (state.holdNextWave) {
          state.holdNextWave = false;
          await new Promise(resolve => { state.releaseWave = resolve; });
        }
        return rangeWav(args.range);
      }
      if (command === 'save_error_marks') {
        const batch = copy(args.batch);
        state.markCalls.push(batch);
        if (batches.has(batch.id)) {
          if (JSON.stringify(batch) !== batches.get(batch.id)) throw '충돌';
          return;
        }
        if (state.failNextMark) { state.failNextMark = false; throw '시험 오류 구간 저장 실패'; }
        const targets = [{speaker:batch.speaker,ranges:batch.ranges}, ...(batch.others ?? [])];
        if (state.failMarkSpeaker && targets.some(({speaker}) => speaker?.named === state.failMarkSpeaker)) {
          state.failMarkSpeaker = null;
          throw '시험 화자 오류 저장 실패';
        }
        batches.set(batch.id, JSON.stringify(batch));
        targets.flatMap(({speaker,ranges}) => ranges.toSorted((a,b) => a.start-b.start).map(range => ({speaker,range})))
          .forEach(({speaker,range}, i) => state.marks.push({
            id:`${batch.id}-${i}`, range, recording_id:batch.recording_id,
            recording_revision:batch.recording_revision,
            ...(speaker ? {speaker} : {}),
          }));
        const chosen = (s, {speaker,ranges}) => (!speaker || (speaker === 'unknown' ? !s.speaker : s.speaker === speaker.named))
          && ranges.some(range => s.range.start < range.end && range.start < s.range.end);
        for (const s of segments.filter(s => s.recording_id === batch.recording_id && s.recording_revision === batch.recording_revision
            && targets.some(target => chosen(s,target)))) {
          s.error_marked_text = s.text; s.verified = null; s.revision++;
        }
        persist();
        if (state.lostMarkReply) { state.lostMarkReply = false; throw '시험 응답 유실'; }
        return;
      }
      if (command === 'dismiss_info') { state.infoSeen = true; return; }
      if (command === 'get_language') return copy(state.language);
      if (command === 'set_language') {
        state.languageCalls.push(copy(args.choice));
        const fail = state.failNextLanguage;
        state.failNextLanguage = null;
        if (fail) throw fail;
        state.language = copy(args.choice);
        window.sessionStorage?.setItem('seamone-language', JSON.stringify(state.language));
        return;
      }
      if (command === 'export_text') { state.exports++; return segments.filter(s => s.recording_id === args.recordingId).map(s => s.text).join('\n'); }
      if (command === 'save_text_file') {
        state.exports++;
        if (state.holdTextFile) {
          state.holdTextFile = false;
          await new Promise(resolve => { state.releaseTextFile = resolve; });
        }
        const result = state.nextTextFile;
        state.nextTextFile = null;
        if (result === 'error') throw '텍스트 파일을 저장하지 못했습니다.';
        return result !== 'cancel';
      }
      if (command === 'copy_dictation_text') {
        const article = cleanup[args.recordingId]?.transcript;
        if (!article || !['original','cleaned','inserted'].includes(args.part)) throw '받아쓴 글이 없습니다.';
        failOnce('failCopyRecord');
        state.copied.push(args.part === 'original' ? article.raw : article.cleaned ?? article.raw);
        return;
      }
      if (command === 'get_cleanup_label') {
        failOnce('failLabel');
        const item = cleanup[args.recordingId];
        if (!item) throw '받아쓰기 기록이 없습니다.';
        return copy(item);
      }
      if (command === 'save_cleanup') {
        state.cleanupSaves.push(copy(args));
        const item = cleanup[args.recording_id];
        const sources = segments.filter(s=>s.recording_id === args.recording_id);
        if (!item || args.expected_revision !== item.revision || !args.edited.trim() ||
            sources.length !== args.sources.length || sources.some((s,index)=>
              s.recording_revision !== args.recording_revision || s.revision !== args.sources[index].revision || s.id !== args.sources[index].id)) throw '다른 수정본이 저장됐습니다';
        if (args.confirm && sources.some(s=> s.verified?.revision !== s.revision)) throw '원문부터 확정하세요.';
        failOnce('failCleanupSave');
        Object.assign(item,{edited:args.edited, revision:item.revision+1, confirmed:args.confirm, stale:false});
        summaries[args.recording_id].cleanup = args.confirm ? 'confirmed' : 'draft';
        return copy(item);
      }
      if (command === 'copy_saved_text') { state.exports++; return; }
      if (command === 'get_playback') {
        state.reviewPlaybackCalls++;
        const s = segments.find(s => s.id === args.segmentId);
        if (s.revision !== args.revision) throw '다른 수정본이 저장됐습니다';
        if (s.range.start >= s.range.end) throw '재생 구간이 비었습니다';
        const session = prepareOutput(s.id,s.revision,s.range);
        const prepared = { segment_id:s.id, revision:s.revision, wav_base64:rangeWav(s.range), session };
        if (state.holdNextReviewPlayback) {
          state.holdNextReviewPlayback = false;
          await new Promise(resolve => { state.releaseReviewPlayback = resolve; });
        }
        return prepared;
      }
      if (command === 'play_recording') {
        state.playCalls.push(copy(args.range));
        state.speeds.push(args.speed ?? '1');
        prepareOutput(null,args.revision,args.range);
        state.outputCommands.push({kind:'play'});
        const prepared = copy(state.output);
        if (state.holdNextPlayback) {
          state.holdNextPlayback = false;
          await new Promise(resolve => { state.releasePlayback = resolve; });
          state.delayedPlaybackReturned = true;
        }
        return prepared;
      }
      if (command === 'control_playback') {
        state.controlCalls.push(copy(args));
        if (state.holdControl === true || state.holdControl === args.action.kind) {
          state.holdControl = false;
          await new Promise(resolve => { state.releaseControl = resolve; });
        }
        if (args.session !== state.output.session) throw 'stale playback session';
        const proof = proofs.get(args.session), action = args.action;
        if (action.kind === 'stop') {
          state.outputCommands.length = 0;
          if (state.output.state !== 'failed') state.output.state = 'paused';
          const stopped = copy(state.output);
          if (state.holdNextStop) {
            state.holdNextStop = false;
            await new Promise(resolve => { state.releaseStop = resolve; });
          }
          return stopped;
        } else {
          if (state.output.state === 'failed') throw state.output.error;
          if (!['play','pause','seek'].includes(action.kind)) throw 'unknown playback control';
          if (action.kind === 'seek' && (action.at < proof.start || action.at > proof.end)) throw 'outside playback range';
          state.outputCommands.push(copy(action));
        }
        const accepted = copy(state.output);
        if (action.kind === 'play' && state.holdPlayReply) {
          state.holdPlayReply = false;
          await new Promise(resolve => { state.releasePlayReply = resolve; });
        }
        return accepted;
      }
      if (command === 'get_playback_status') {
        state.statusPolls++;
        state.advanceOutput(state.autoOutput ? 640 : 0);
        const observed = copy(state.output);
        if (state.holdStatusReply) {
          state.holdStatusReply = false;
          await new Promise(resolve => { state.releaseStatusReply = resolve; });
        }
        return observed;
      }
      if (command === 'save_review') {
        state.reviewCalls++;
        const req = args.request;
        const canonical = JSON.stringify(req);
        if (events.has(req.event_id)) {
          const old = events.get(req.event_id); if (old.canonical !== canonical) throw '충돌'; return copy(old.saved);
        }
        const fail = state.failNextSave;
        state.failNextSave = false;
        if (state.holdNextSave) {
          state.holdNextSave = false;
          await new Promise(resolve => { state.releaseReviewSave = resolve; });
        }
        if (fail) throw '시험 저장 실패';
        const s = segments.find(s => s.id === req.segment_id);
        if (s.revision !== req.expected_revision) throw '다른 수정본이 저장됐습니다';
        if (['judge','confirm_correction','correct_and_confirm'].includes(req.action.kind)) {
          const p = proofs.get(args.proof);
          if (!p?.complete || p.id !== s.id || p.revision !== s.revision) throw '끝까지 들으세요';
        }
        const confirming=['confirm_correction','correct_and_confirm'].includes(req.action.kind);
        const corrected=req.action.kind==='correct_and_confirm' ? req.action.text : s.text;
        if (confirming && s.verdict==='no' && corrected.trim()===s.machine_text.trim()) throw '처음 판정을 취소하고 다시 검수하세요';
        if (confirming && s.error_marked_text?.trim()===corrected.trim()) throw '오류를 표시할 때 저장된 글과 같습니다';
        if (req.action.kind === 'save_draft' && req.action.text === s.text) return copy(s);
        s.revision++; s.verified = null;
        if (req.action.kind === 'judge') {
          s.verdict = req.action.verdict; s.needs_correction = s.verdict === 'no';
          if (s.verdict === 'yes') s.verified = { revision:s.revision,text:s.text,source:'accepted' };
        } else if (req.action.kind === 'save_draft') { s.text = req.action.text; s.needs_correction = true; }
        else if (req.action.kind === 'correct_and_confirm') { s.text=req.action.text; s.needs_correction = true; s.verified={ revision:s.revision,text:s.text,source:'corrected' }; }
        else if (req.action.kind === 'confirm_correction') s.verified = { revision:s.revision,text:s.text,source:'corrected' };
        else if (req.action.kind === 'dismiss_error_mark') delete s.error_marked_text;
        else if (req.action.kind === 'invalidate') { const unchanged=s.verdict==='no' && s.text.trim()===s.machine_text.trim(); s.verdict=null; if (unchanged) { s.text=s.machine_text; s.needs_correction=false; } else s.needs_correction ||= s.text !== s.machine_text; }
        if (cleanup[s.recording_id]) {
          const item = cleanup[s.recording_id], summary = summaries[s.recording_id];
          summary.original = segments.filter(t=>t.recording_id === s.recording_id).every(t=>t.verified) ? 'confirmed' : 'draft';
          if (item.revision > 0) {
            Object.assign(item,{confirmed:false,stale:true});
            summary.cleanup = 'draft';
          }
        }
        persist(); state.saves++; events.set(req.event_id,{ canonical,saved:copy(s) }); return copy(s);
      }
      throw `Unexpected test command: ${command}`;
    } } };
  };
