import assert from 'node:assert/strict';
import {test} from 'node:test';
import {installReviewFixture} from './fixture.mjs';

function fixture(options = {}, sessionStorage) {
  globalThis.window = {sessionStorage};
  installReviewFixture({wav:Buffer.alloc(44).toString('base64'),infoSeen:true,...options});
  const invoke = window.__TAURI__.core.invoke;
  return {state:window.__REVIEW_TEST__,invoke};
}
const args = {recordingId:'r',revision:1,range:{start:0,end:6400}};

test('a held review is not visible to readers until it is saved and a failed write does not advance its revision', async () => {
  const {state,invoke} = fixture();
  const read = async () => (await invoke('get_segments',{recordingId:'r'})).segments[0];
  const original = await read();
  const draft = text => invoke('save_review',{request:{
    segment_id:original.id, expected_revision:original.revision, event_id:text,
    action:{kind:'save_draft',text},
  }});
  state.holdNextSave = true;
  state.failNextSave = true;
  const failed = draft('저장 실패');
  assert.deepEqual(await read(),original);
  state.releaseReviewSave();
  await assert.rejects(failed,/시험 저장 실패/);
  assert.deepEqual(await read(),original);
  state.holdNextSave = true;
  const write = draft('저장한 회의');
  assert.deepEqual(await read(),original);
  state.releaseReviewSave();
  const saved = await write;
  assert.equal(saved.text,'저장한 회의');
  assert.equal(saved.revision,original.revision+1);
  assert.equal(saved.verified,null);
  assert.deepEqual(await read(),saved);
  assert.equal(state.saves,1);
});

test('a failed transcription keeps the original and an unrelated corrected recording on reload', async () => {
  const cache = new Map();
  const storage = {getItem:key => cache.get(key) ?? null, setItem:(key,value) => cache.set(key,value)};
  const options = {firstTranscription:true, inferenceAvailable:true, model:'downloading'};
  const {state,invoke} = fixture(options,storage);
  const original = {recordingId:'r'};
  await assert.rejects(invoke('transcribe_recording',original), /모델을 아직 받지 못했습니다/);
  assert.deepEqual(await invoke('control_model_download',{action:'pause'}),{state:'downloading',received:0,total:487601967});
  assert.deepEqual(await invoke('get_model_download',{}),{state:'paused',received:0,total:487601967});
  assert.deepEqual(await invoke('control_model_download',{action:'start'}),{state:'downloading',received:0,total:487601967});
  await invoke('control_model_download',{action:'cancel'});
  await invoke('control_model_download',{action:'pause'});
  await invoke('control_model_download',{action:'start'});
  assert.deepEqual(await invoke('get_model_download',{}),{state:'missing',received:0,total:487601967});
  await assert.rejects(invoke('control_model_download',{action:'start',path:'/tmp/model'}), /only an action/);
  await assert.rejects(invoke('get_model_download',{url:'https://example.com'}), /no arguments/);
  state.setDownload({state:'failed',received:0,total:487601967,reason:'SHA-256 불일치'});
  assert.equal((await invoke('control_model_download',{action:'start'})).state,'downloading');
  state.setDownload({state:'ready'});
  assert.deepEqual(await invoke('control_model_download',{action:'cancel'}),{state:'ready'});
  assert.deepEqual(state.modelControls,['pause','start','cancel','pause','start','start','cancel']);
  const [first] = await invoke('transcribe_recording',original);
  const draft = await invoke('save_review',{request:{
    segment_id:first.id, expected_revision:first.revision, event_id:'first-draft',
    action:{kind:'save_draft',text:'수정한 첫 회의'},
  }});
  state.nextImport = '두 번째 회의.m4a';
  const imported = await invoke('import_audio',{});
  const second = {recordingId:imported.id};
  state.failTranscription = '전사 실패';
  await assert.rejects(invoke('transcribe_recording',second), /전사 실패/);
  assert.deepEqual((await invoke('get_library',{})).recordings[0],imported);
  assert.deepEqual((await invoke('get_segments',second)).segments,[]);
  assert.deepEqual((await invoke('get_segments',original)).segments[0],draft);
  const result = await invoke('transcribe_recording',second);
  assert.equal(result.length,3);
  assert.notEqual(result[0].id,first.id);
  const reopened = fixture(options,storage);
  assert.deepEqual((await reopened.invoke('get_segments',second)).segments,result);
  const [saved] = (await reopened.invoke('get_segments',original)).segments;
  assert.equal(saved.machine_text,'첫 번째 자동 전사문');
  assert.equal(saved.text,'수정한 첫 회의');
  assert.equal(saved.verified,null);
  await assert.rejects(reopened.invoke('transcribe_recording',original), /이미 받아쓴 녹음/);
});

test('model download, microphone save and delayed library replies are independent', async () => {
  const {state,invoke} = fixture({firstTranscription:true,inferenceAvailable:true,microphone:true,model:'downloading'});
  state.holdLibrary = true;
  const old = invoke('get_library',{});
  state.holdLibrary = false;
  const {session_id:sessionId} = await invoke('start_recording',{});
  const finish = invoke('finish_recording',{sessionId,save:true});
  state.setDownload({state:'downloading',received:200,total:487601967});
  state.releaseMicFinish();
  const stored = await finish;
  assert.deepEqual(await invoke('get_model_download',{}),{state:'downloading',received:200,total:487601967});
  state.setDownload({state:'ready'});
  state.emptyTranscription = true;
  assert.deepEqual(await invoke('transcribe_recording',{recordingId:'r'}),[]);
  state.failLibrary = '보관함 조회 실패';
  await assert.rejects(invoke('get_library',{}), /보관함 조회 실패/);
  const recent = await invoke('get_library',{});
  assert.deepEqual(recent.recordings[0],stored);
  assert.match(recent.recordings[1].engine,/whisper-rs/);
  state.releaseLibrary();
  assert.equal((await old).recordings.length,1);
  await assert.rejects(invoke('transcribe_recording',{recordingId:'r'}), /이미 받아쓴 녹음/);
  assert.equal(state.finishCalls.length,1);
});

test('play and pause replies precede callback processing and preserve confirmed positions',async () => {
  const {state,invoke} = fixture();
  const prepared = await invoke('play_recording',args);
  assert.equal(prepared.state,'ready');
  assert.equal(prepared.position,0);
  const playing = await invoke('get_playback_status',{});
  assert.equal(playing.state,'playing');
  assert.equal(playing.position,640);
  const paused = await invoke('control_playback',{session:prepared.session,action:{kind:'pause'}});
  assert.equal(paused.state,'playing');
  assert.equal(paused.position,640);
  const after = await invoke('get_playback_status',{});
  assert.equal(after.state,'paused');
  assert.equal(after.position,640);
  assert.equal(state.outputCommands.length,0);
});

test('seek is queued and stop cancels queued output without a future callback',async () => {
  const {invoke} = fixture();
  const {session} = await invoke('play_recording',args);
  await invoke('get_playback_status',{});
  const pending = await invoke('control_playback',{session,action:{kind:'seek',at:3200}});
  assert.equal(pending.position,640);
  await invoke('control_playback',{session,action:{kind:'pause'}});
  assert.equal((await invoke('get_playback_status',{})).position,3200);
  await invoke('control_playback',{session,action:{kind:'play'}});
  await invoke('control_playback',{session,action:{kind:'stop'}});
  const stopped = await invoke('get_playback_status',{});
  assert.equal(stopped.state,'paused');
  assert.equal(stopped.position,3200);
});

test('a delayed review preparation stays silent and its stop cannot affect a replay of the same line',async () => {
  const {state,invoke} = fixture({quick:true});
  const line = {segmentId:'s1',revision:1};
  state.holdNextReviewPlayback = true;
  const late = invoke('get_playback',line);
  const {session} = state.output;
  const stop = {session,action:{kind:'stop'}};
  assert.equal((await invoke('get_playback_status',{})).state,'ready');
  state.releaseReviewPlayback();
  assert.equal((await late).session,session);
  await invoke('control_playback',stop);
  assert.equal((await invoke('get_playback_status',{})).heard,false);
  const next = await invoke('get_playback',line);
  assert.notEqual(next.session,session);
  await invoke('control_playback',{session:next.session,action:{kind:'play'}});
  await assert.rejects(invoke('control_playback',stop),/stale playback session/);
  assert.equal((await invoke('get_playback_status',{})).state,'playing');
});

test('late preview response can be stopped by its exact session before another starts',async () => {
  const {state,invoke} = fixture();
  state.holdNextPlayback = true;
  const late = invoke('play_recording',args);
  const oldSession = state.output.session;
  state.releasePlayback();
  assert.equal((await late).session,oldSession);
  state.holdNextStop = true;
  const stopping = invoke('control_playback',{session:oldSession,action:{kind:'stop'}});
  assert.equal(typeof state.releaseStop,'function');
  state.releaseStop();
  await stopping;
  assert.ok(state.controlCalls.some(call => call.session===oldSession && call.action.kind==='stop'));
  const next = await invoke('play_recording',args);
  await assert.rejects(invoke('control_playback',{session:oldSession,action:{kind:'stop'}}));
  assert.equal((await invoke('get_playback_status',{})).session,next.session);
});

test('a fully output preview remains unable to authorize review',async () => {
  const {state,invoke} = fixture();
  const preview = await invoke('play_recording',args);
  state.advanceOutput(6400);
  assert.equal(state.output.heard,true);
  await assert.rejects(invoke('save_review',{proof:preview.session,request:{event_id:'attempt',
    segment_id:'s1',expected_revision:1,action:{kind:'judge',verdict:'yes'}}}));
});

test('held control replies record session and intent while status queries keep running',async () => {
  const {state,invoke} = fixture();
  const {session} = await invoke('play_recording',args);
  await invoke('get_playback_status',{});
  state.controlCalls = [];
  state.holdControl = true;
  let answered = false;
  const delayed = invoke('control_playback',{session,action:{kind:'pause'}}).then(reply => {
    answered = true;
    return reply;
  });
  assert.deepEqual(state.controlCalls,[{session,action:{kind:'pause'}}]);
  const polls = state.statusPolls;
  assert.equal((await invoke('get_playback_status',{})).state,'playing');
  assert.equal(state.statusPolls,polls+1);
  assert.equal(answered,false);
  state.releaseControl();
  assert.equal((await delayed).state,'playing');
  assert.equal((await invoke('get_playback_status',{})).state,'paused');
});

test('an accepted first play can advance and stop before its reply arrives',async () => {
  const {state,invoke} = fixture();
  const {session} = await invoke('get_playback',{segmentId:'s1',revision:1});
  state.holdPlayReply = true;
  const pending = invoke('control_playback',{session,action:{kind:'play'}});
  assert.equal(typeof state.releasePlayReply,'function');
  state.advanceOutput(640);
  assert.equal(state.output.state,'playing');
  assert.equal(state.output.position,640);
  await invoke('control_playback',{session,action:{kind:'stop'}});
  state.advanceOutput(640);
  assert.equal(state.output.state,'paused');
  assert.equal(state.output.position,640);
  state.releasePlayReply();
  assert.equal((await pending).session,session);
  state.advanceOutput(640);
  assert.equal(state.output.position,640);
  assert.equal(state.output.heard,false);
});

test('only a delayed play can restart a stopped review session',async () => {
  for (const action of [{kind:'pause'},{kind:'seek',at:3200},{kind:'play'}]) {
    const {state,invoke} = fixture();
    const {session} = await invoke('get_playback',{segmentId:'s1',revision:1});
    const send = action => invoke('control_playback',{session,action});
    await send({kind:'play'});
    state.advanceOutput(640);
    if (action.kind === 'play') {
      await send({kind:'pause'});
      state.processOutput();
    }
    state.holdControl = true;
    const pending = send(action);
    await send({kind:'stop'});
    state.advanceOutput(640);
    assert.equal(state.output.state,'paused');
    assert.equal(state.output.position,640);
    state.releaseControl();
    await pending;
    state.processOutput();
    assert.equal(state.output.state,action.kind === 'play' ? 'playing' : 'paused');
    if (action.kind === 'play') await send({kind:'stop'});
    state.advanceOutput(6400);
    assert.equal(state.output.state,'paused');
    assert.equal(state.output.heard,false);
  }
});

test('text export distinguishes cancellation, error and success without editing saved lines', async () => {
  const {state,invoke} = fixture();
  const saved = structuredClone(state.segments);
  const request = {recordingId:'r'};
  state.holdTextFile = true;
  state.nextTextFile = 'cancel';
  const pending = invoke('save_text_file',request);
  assert.equal(state.exports,1);
  state.releaseTextFile();
  assert.equal(await pending,false);
  state.nextTextFile = 'error';
  await assert.rejects(invoke('save_text_file',request),/텍스트 파일을 저장하지 못했습니다/);
  assert.equal(await invoke('save_text_file',request),true);
  assert.deepEqual(state.segments,saved);
  assert.equal(state.saves,0);
});

test('a delayed position is the old snapshot and does not block a new preview',async () => {
  const {state,invoke} = fixture({quick:true});
  const old = await invoke('play_recording',args);
  state.holdStatusReply = true;
  const pending = invoke('get_playback_status',{});
  assert.equal(typeof state.releaseStatusReply,'function');
  const next = await invoke('play_recording',{...args,range:{start:24000,end:52800}});
  const fresh = await invoke('get_playback_status',{});
  assert.equal(fresh.session,next.session);
  assert.equal(fresh.position,24640);
  state.releaseStatusReply();
  const delayed = await pending;
  assert.equal(delayed.session,old.session);
  assert.equal(delayed.position,640);
  assert.deepEqual(state.output,fresh);
  assert.equal(state.statusPolls,2);
});

test('a late resume can reopen stopped output while the waveform is still loading',async () => {
  const {state,invoke} = fixture({quick:true});
  const {session} = await invoke('play_recording',args);
  const control = kind => invoke('control_playback',{session,action:{kind}});
  state.holdNextWave = true;
  let loaded = false;
  const wave = invoke('get_recording_playback',args).then(value => {
    loaded = true;
    return value;
  });
  assert.equal(typeof state.releaseWave,'function');
  state.holdControl = 'play';
  await control('pause');
  const play = control('play');
  assert.equal(typeof state.releaseControl,'function');
  await control('stop');
  assert.equal(state.output.state,'paused');
  state.releaseControl();
  await play;
  state.advanceOutput(640);
  assert.equal(state.output.state,'playing');
  assert.equal(state.output.position,640);
  await control('stop');
  assert.equal(loaded,false);
  state.releaseWave();
  assert.equal(Buffer.from(await wave,'base64').length,44 + 6400 * 2);
  state.advanceOutput(640);
  assert.equal(state.output.state,'paused');
  assert.equal(state.output.position,640);
  assert.equal(state.output.heard,false);
});

test('an error mark request for several speakers saves every speaker or none and replays with the same id', async () => {
  const {state,invoke} = fixture({quick:true,overlap:true});
  const batch = {
    id:'both',recording_id:'r',recording_revision:1,
    ranges:[{start:12000,end:16000}],speaker:{named:'B'},
    others:[{ranges:[{start:4000,end:6000},{start:0,end:2000}],speaker:{named:'A'}}],
  };
  const flagged = () => state.segments.map(s => Boolean(s.error_marked_text));
  state.failMarkSpeaker = 'A';
  await assert.rejects(invoke('save_error_marks',{batch}), /시험 화자 오류 저장 실패/);
  assert.deepEqual(state.marks,[]);
  assert.deepEqual(flagged(),[false,false,false]);
  await invoke('save_error_marks',{batch});
  await invoke('save_error_marks',{batch});
  await assert.rejects(invoke('save_error_marks',{batch:{...batch,others:[]}}), /충돌/);
  assert.deepEqual(state.marks.map(({speaker,range}) => [speaker.named,range.start]),[['B',12000],['A',0],['A',4000]]);
  assert.deepEqual(flagged(),[true,true,false]);
});
