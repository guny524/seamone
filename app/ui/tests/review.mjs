import { installReviewFixture } from './fixture.mjs';
import { chromium, expect } from '@playwright/test';
import { createServer } from 'node:http';
import { createHash } from 'node:crypto';
import { readFile, stat } from 'node:fs/promises';
import { resolve, extname } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(fileURLToPath(new URL('../dist/', import.meta.url)));
const siteRoot = resolve(fileURLToPath(new URL('../../../site/', import.meta.url)));
const config = JSON.parse(await readFile(new URL('../../src-tauri/tauri.conf.json',import.meta.url),'utf8'));
const index = await readFile(resolve(root,'index.html'),'utf8');
// Tauri adds hashes for bundled inline bootstrap scripts when it serves the app assets.
const hashes = [...index.matchAll(/<script\b[^>]*>([\s\S]*?)<\/script>/gi)]
  .filter(match => match[1].trim()).map(match => "'sha256-"+createHash('sha256').update(match[1]).digest('base64')+"'");
const productionCsp = config.app.security.csp.replace("script-src 'self'","script-src 'self' "+hashes.join(' '));
const server = createServer(async (request, response) => {
  const pathname = new URL(request.url, 'http://localhost').pathname;
  if (pathname === '/favicon.ico') { response.writeHead(204).end(); return; }
  const isSite = pathname.startsWith('/download/');
  const source = isSite ? siteRoot : root;
  const suffix = isSite ? pathname.slice('/download'.length) : pathname;
  const path = resolve(source, '.' + suffix);
  if (path !== source && !path.startsWith(source + '/')) { response.writeHead(403).end(); return; }
  try {
    const file = (await stat(path)).isDirectory() ? resolve(path, 'index.html') : path;
    const types = { '.html': 'text/html', '.js': 'application/javascript', '.wasm': 'application/wasm', '.css': 'text/css', '.webp': 'image/webp' };
    response.setHeader('Content-Type', types[extname(file)] || 'application/octet-stream');
    if (extname(file) === '.html' && !isSite) response.setHeader('Content-Security-Policy',productionCsp);
    response.end(await readFile(file));
  } catch { response.writeHead(404).end(); }
});
await new Promise(done => server.listen(0, '127.0.0.1', done));
const url = `http://127.0.0.1:${server.address().port}`;
const wav = Buffer.alloc(44 + 6400 * 2);
wav.write('RIFF'); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8);
wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22);
wav.writeUInt32LE(16000, 24); wav.writeUInt32LE(32000, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34);
wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40);
const browser = await chromium.launch({
  ...(process.env.SEAMONE_CHROME ? { executablePath: process.env.SEAMONE_CHROME } : {}),
  args: ['--autoplay-policy=no-user-gesture-required', '--mute-audio'],
});
let completed = 0;
async function captureReview(page, state) {
  if (process.env.SEAMONE_UI_SCREENSHOTS) {
    await page.screenshot({ path:resolve(process.env.SEAMONE_UI_SCREENSHOTS,`seamone-${state}.png`) });
  }
}
async function fixture({ infoSeen = true, invalidFirst = false, quick = false, long = false, branch = false, overlap = false, microphone = false, keyboard = false, phone = false, readOnly = phone, openRecording = true, firstTranscription = false, emptyLibrary = false, inferenceAvailable = false, failInitialLibrary = false, holdInitialLibrary = false, model, language, setup, permissions, failInitialSetup, failInitialPermissions, locale, hash = '' } = {}) {
  const page = await browser.newPage({...(phone ? {viewport:{width:390,height:844},hasTouch:true,isMobile:true} : firstTranscription ? {viewport:{width:800,height:600}} : {}), ...(locale ? {locale} : {})});
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', message => { if (message.type()==='error') errors.push(message.text()); });
  await page.addInitScript(installReviewFixture, { wav: wav.toString('base64'), infoSeen, invalidFirst, quick, long, branch, overlap, microphone, keyboard, firstTranscription, emptyLibrary, inferenceAvailable, failInitialLibrary, holdInitialLibrary, model, language, setup, permissions, failInitialSetup, failInitialPermissions, readOnly });
  await page.goto(url + hash);
  if (!openRecording) return { page, errors };
  try { await page.getByRole('button', { name: '시험 녹음.wav', exact: true }).click({timeout:10000}); }
  catch (error) { throw new Error([...errors,String(error)].join('\n')); }
  await expect(page.getByText(quick ? '첫 번째 최신전사문' : '첫 번째 자동 전사문', { exact: true })).toBeVisible();
  return { page, errors };
}
async function finish(page, errors, name) {
  expect(errors, name).toEqual([]); await page.close(); completed++; console.log(`PASS ${name}`);
}
async function startBinary(page) {
  await page.getByText('조각별 검증', {exact:true}).click();
  await page.getByRole('button',{ name:'자동 전사문 Yes/No 검증',exact:true }).click();
}

const startQuick = page => page.getByRole('button',{ name:'빠른 검수 시작',exact:true }).click();
const bar = (page, kind, start, end) => page.locator(
  `.timeline-bar.${kind}[data-start="${start}"][data-end="${end}"]`);
const clipRanges = (page, kind) => page.locator(`.timeline-bar.${kind}`).evaluateAll(nodes =>
  nodes.map(node => [Number(node.dataset.start), Number(node.dataset.end)]));
const readState = (page, key) => page.evaluate(key => window.__REVIEW_TEST__[key],key);
async function releasePending(page, key) {
  await expect.poll(() => page.evaluate(key => typeof window.__REVIEW_TEST__[key], key)).toBe('function');
  await page.evaluate(key => {
    const state = window.__REVIEW_TEST__;
    const resume = state[key];
    delete state[key];
    resume();
  }, key);
}
async function seekAndPause(page, seconds) {
  await expect.poll(async () => (await readState(page,'playCalls')).length).toBeGreaterThan(0);
  const at = await page.evaluate(async seconds => {
    const state = window.__REVIEW_TEST__, session = state.output.session;
    const at = state.outputRange.start + Math.floor(seconds * 16000);
    await window.__TAURI__.core.invoke('control_playback',{session,action:{kind:'seek',at}});
    await window.__TAURI__.core.invoke('control_playback',{session,action:{kind:'pause'}});
    await window.__TAURI__.core.invoke('get_playback_status',{});
    return at;
  },seconds);
  await expect(page.locator('.timeline-playhead')).toHaveAttribute('data-sample',String(at));
}
try {
  {
    const {page,errors} = await fixture({openRecording:false, keyboard:true, microphone:true});
    const rows = page.locator('.recording-row');
    const button = name => page.getByRole('button',{name,exact:true});
    await expect(rows).toHaveCount(3);
    await expect(rows.first()).toContainText('메일');
    await expect(rows.first()).toContainText('한국어');
    await expect(rows.first().locator('.label-badge')).toHaveText(['라벨 안 함','라벨 안 함']);
    await expect(rows.nth(1)).toContainText('12:04.5');
    await expect(rows.last()).toContainText('0:19.2');
    await expect(page.locator('.library-day')).toHaveText(['2026-12-17','2026-12-16']);
    await captureReview(page,'12-library');
    await button('긴 녹음만').click();
    await expect(rows).toHaveCount(1);
    await expect(rows).toContainText('주간 회의 녹음');
    for (const filter of ['라벨 안 함만','받아쓰기만']) {
      await button(filter).click();
      await expect(rows).toHaveCount(1);
      await expect(rows).toContainText('내일 회의는 네 시에 시작해요.');
    }
    await page.evaluate(()=>window.__REVIEW_TEST__.failCopyRecord='복사 실패');
    await button('내일 회의는 네 시에 시작해요. 복사').click();
    await expect(page.getByText('복사 실패',{exact:true})).toBeVisible();
    await button('내일 회의는 네 시에 시작해요. 복사').click();
    await expect.poll(()=>readState(page,'copied')).toEqual(['내일 회의는 네 시에 시작해요.']);
    await button('전체').click();
    await expect(rows).toHaveCount(3);
    await page.setViewportSize({width:390,height:844});
    await expect.poll(()=>page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await captureReview(page,'12-library-mobile');
    await finish(page,errors,'출처와 두 라벨 상태, 날짜, 소수 한 자리 길이, 필터와 저장한 받아쓰기 복사');
  }
  {
    const {page,errors} = await fixture({openRecording:false,keyboard:true,microphone:true});
    const button = name=>page.getByRole('button',{name,exact:true});
    const fromField = '내일 회의는 오후 네 시에 시작합니다.';
    await page.getByText('보관함 설정',{exact:true}).click();
    const edits = page.getByRole('switch',{name:'입력칸에서 고친 글을 라벨 초안으로 가져오기'});
    await edits.click();
    await expect(edits).toBeChecked();
    await page.getByText('보관함 설정',{exact:true}).click();
    await page.evaluate(text => {
      const state = window.__REVIEW_TEST__;
      state.cleanup.r.field_draft = text;
      state.summaries.r.cleanup = 'draft';
      window.dispatchEvent(new Event('focus'));
    }, fromField);
    await expect(page.locator('.recording-row').first().locator('.label-badge')).toHaveText(['라벨 안 함','초안']);
    await button('내일 회의는 네 시에 시작해요.').click();
    await button('라벨링 시작').click();
    const take = button('정리본 초안으로 가져오기');
    await expect(take).toHaveCount(0);
    await button('정리본').click();
    const edit = page.getByLabel('정리본 편집',{exact:true});
    await expect(edit).toHaveValue('내일 회의는 네 시에 시작해요.');
    await take.click();
    await expect(edit).toHaveValue(fromField);
    await expect(button('정리본 확정')).toBeDisabled();
    await expect(take).toBeDisabled();
    await page.evaluate(() => window.dispatchEvent(new Event('focus')));
    await expect(edit).toHaveValue(fromField);
    expect(await readState(page,'cleanupSaves')).toEqual([]);
    await captureReview(page,'18-field-draft');
    await button('초안 저장').click();
    await expect(page.getByText('정리본 초안을 저장했습니다.')).toBeVisible();
    expect((await readState(page,'cleanupSaves')).at(-1)).toMatchObject({edited:fromField,confirm:false});
    expect(await readState(page,'saves')).toBe(0);
    await finish(page,errors,'입력칸에서 고친 부분만 정리본 후보로 제시하고 가져와도 원문이나 확정 상태가 바뀌지 않는다');
  }
  {
    const {page,errors} = await fixture({openRecording:false,keyboard:true,microphone:true});
    const button = name=>page.getByRole('button',{name,exact:true});
    await expect(button('내일 회의는 네 시에 시작해요.')).toBeVisible();
    const raw = await page.evaluate(()=>{
      const state = window.__REVIEW_TEST__;
      const item = state.cleanup.r;
      Object.assign(item.transcript,{cleaned:null,outcome:'unavailable'});
      item.delivery = null;
      Object.assign(state.summaries.r,{preview:item.transcript.raw,target_app:null});
      window.dispatchEvent(new Event('focus'));
      return item.transcript.raw;
    });
    await button(raw).click();
    await expect(page.locator('.dictation-copy').first()).toHaveText(raw);
    await expect(page.locator('.delivery-receipt')).toHaveCount(0);
    await expect(button('정리본 복사')).toHaveCount(0);
    await button('원문 복사').click();
    await expect.poll(()=>readState(page,'copied')).toEqual([raw]);
    await button('라벨링 시작').click();
    await button('정리본').click();
    await expect(page.getByLabel('정리본 편집',{exact:true})).toHaveValue(raw);
    await expect(page.locator('.cleanup-changes')).toHaveCount(0);
    await expect(button('정리본 확정')).toBeDisabled();
    await finish(page,errors,'보관함에서 다시 받아쓴 글에는 입력 기록과 자동 정리 내역을 추측하지 않는다');
  }
  {
    const {page,errors} = await fixture({openRecording:false,keyboard:true,microphone:true});
    const button = name=>page.getByRole('button',{name,exact:true});
    const raw = '어 내일 회의는 세 시 아니 네 시에 시작해요';
    const result = '내일 회의는 네 시에 시작해요.';
    const original = page.getByLabel('원문 편집',{exact:true});
    const cleaned = page.getByLabel('정리본 편집',{exact:true});
    await page.evaluate(()=>window.__REVIEW_TEST__.failLabel='받아쓰기 읽기 실패');
    await button(result).click();
    await expect(page.getByText('받아쓰기 읽기 실패')).toBeVisible();
    await button('받아쓰기 상세 다시 불러오기').click();
    await expect(page.locator('.dictation-copy')).toHaveText([raw,result]);
    await expect(page.locator('.delivery-receipt')).toHaveText('입력칸에 넣었습니다.');
    await captureReview(page,'14-dictation');
    await button('원문 복사').click();
    await button('정리본 복사').click();
    await expect.poll(()=>readState(page,'copied')).toEqual([raw,result]);
    await button('라벨링 시작').click();
    await expect(original).toHaveValue(raw);
    await expect(button('이대로 확정')).toBeDisabled();
    await button('정리본').click();
    await expect(button('정리본 확정')).toBeDisabled();
    await expect(button('정리본 초안으로 가져오기')).toHaveCount(0);
    const changes = page.getByRole('region',{name:'자동 정리에서 달라진 부분'});
    await expect(changes.locator('del')).toHaveText(['어','세 시 아니']);
    await expect(changes.locator('ins')).toHaveText('.');
    await cleaned.fill('내일 회의는 오후 네 시에 시작해요.');
    await expect(changes).not.toContainText('오후');
    await expect(button('원문')).toBeDisabled();
    await button('초안 저장').click();
    await expect(page.getByText('정리본 초안을 저장했습니다.')).toBeVisible();
    await button('원문').click();
    for (const speed of ['1.2','1.5']) {
      await button(speed+'배속').click();
      await button('재생').click();
      await expect.poll(async()=>(await readState(page,'speeds')).at(-1)).toBe(speed);
      await expect.poll(async()=>(await readState(page,'output')).position).toBe(6400);
      await expect(button('이대로 확정')).toBeDisabled();
    }
    expect(await readState(page,'reviewPlaybackCalls')).toBe(0);
    await button('1배속').click();
    await original.fill(raw+', 맞아요.');
    await expect(button('이대로 확정')).toBeDisabled();
    await button('초안 저장').click();
    await expect.poll(()=>readState(page,'saves')).toBe(1);
    await expect(button('이대로 확정')).toBeDisabled();
    await captureReview(page,'16-original');
    await page.evaluate(()=>{ window.__REVIEW_TEST__.autoOutput = false; document.activeElement.blur(); });
    await page.keyboard.press('Space');
    await expect(button('일시 정지')).toBeVisible();
    await expect.poll(async()=>(await readState(page,'output')).state).toBe('playing');
    await page.keyboard.press('Space');
    await expect(button('이어 재생')).toBeVisible();
    await expect(button('이대로 확정')).toBeDisabled();
    await page.keyboard.press('Space');
    await expect.poll(async()=>(await readState(page,'output')).state).toBe('playing');
    await page.evaluate(()=>{ window.__REVIEW_TEST__.autoOutput = true; });
    await expect(button('이대로 확정')).toBeEnabled();
    await captureReview(page,'17-original-heard');
    await original.focus();
    await page.keyboard.press('Control+Enter');
    await expect(cleaned).toHaveValue('내일 회의는 오후 네 시에 시작해요.');
    await expect(page.locator('.readonly-label')).toHaveText(raw+', 맞아요.');
    await expect(page.getByText(/원문이 바뀌어/)).toBeVisible();
    await page.evaluate(()=>window.__REVIEW_TEST__.failCleanupSave='정리본 저장 실패');
    await button('정리본 확정').click();
    await expect(page.getByText('정리본 저장 실패')).toBeVisible();
    await expect(cleaned).toHaveValue('내일 회의는 오후 네 시에 시작해요.');
    await captureReview(page,'18-cleanup-retry');
    await button('정리본 확정').click();
    await expect(page.getByText('정리본을 확정했습니다.')).toBeVisible();
    await expect(button('정리본 확정')).toBeDisabled();
    await captureReview(page,'18-cleanup');
    expect((await readState(page,'cleanupSaves')).at(-1).sources).toEqual([{id:'s1',revision:3}]);
    await button('상세로 돌아가기').click();
    await expect(page.locator('.dictation-copy')).toHaveText([raw,result]);
    await expect(page.locator('.saved-label')).toContainText('내일 회의는 오후 네 시에 시작해요.');
    await page.getByRole('button',{name:'보관함',exact:true}).click();
    await expect(page.locator('.recording-row').first().locator('.label-badge')).toHaveText(['확정','확정']);
    await finish(page,errors,'짧은 받아쓰기에서 배속과 1배속 구분, 원문 교정 후 정리본 재확인과 저장 실패 복구');
  }
  {
    const {page,errors} = await fixture({openRecording:false,keyboard:'multiple',phone:true,readOnly:false});
    const button=name=>page.getByRole('button',{name,exact:true});
    await button('내일 회의는 네 시에 시작해요.').click();
    await expect(page.locator('.delivery-receipt')).toContainText('입력칸에 넣지 못해 복사 팝업을 표시했습니다.');
    await button('라벨링 시작').click();
    for (const n of [1,2,3]) {
      await expect(page.getByLabel('원문 편집',{exact:true})).toHaveValue(['첫 번째 자동 전사문','두 번째 자동 전사문','세 번째 자동 전사문'][n-1]);
      await expect(button('이대로 확정')).toBeDisabled();
      await button('재생').click();
      await expect(button('이대로 확정')).toBeEnabled();
      await button('이대로 확정').click();
    }
    await expect(button('정리본 확정')).toBeEnabled();
    await expect(page.locator('.readonly-label')).toHaveText('첫 번째 자동 전사문 두 번째 자동 전사문 세 번째 자동 전사문');
    await button('정리본 확정').click();
    await expect(page.getByText('정리본을 확정했습니다.')).toBeVisible();
    await expect.poll(()=>page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await captureReview(page,'18-cleanup-mobile');
    await page.getByRole('button',{name:/원문.*확정됨/}).click();
    await button('원문 확정 취소').click();
    await expect.poll(()=>readState(page,'saves')).toBe(4);
    await button('정리본').click();
    await expect(button('정리본 확정')).toBeDisabled();
    await expect(page.getByText(/원문이 바뀌어/)).toBeVisible();
    await finish(page,errors,'여러 조각을 각각 듣고 원문 확정, 한 조각의 확정 취소로 정리본이 초안으로 돌아감');
  }
  {
    const {page, errors} = await fixture({openRecording:false, hash:'#status', language:{kind:'fixed',language:'ja'}});
    const bar = page.getByRole('status',{name:'받아쓰기 상태',exact:true});
    const set = phase => page.evaluate(phase => { window.__REVIEW_TEST__.dictation = phase; }, phase);
    await expect(bar).toContainText('받아쓰기 대기');
    await expect(page.getByRole('main')).toHaveCount(0);
    await set({phase:'listening',elapsed_seconds:65});
    await expect(bar).toContainText('듣는 중');
    await expect(bar.getByLabel('녹음 시간',{exact:true})).toHaveText('1:05');
    await expect(bar.getByLabel('받아쓰기 언어',{exact:true})).toHaveText('日本語 (일본어)');
    const mac = await page.evaluate(() => navigator.userAgent.includes('Mac'));
    const windows = await page.evaluate(() => navigator.userAgent.includes('Windows'));
    const keys = mac ? ['Option+Space','Ctrl+Command+V'] : ['Alt+Space', windows ? 'Ctrl+Win+V' : 'Ctrl+Super+V'];
    await expect(bar).toContainText(`${keys[0]} 다시 누르면 끝 · 누른 채 말하면 뗄 때 끝 · Esc 취소`);
    await page.setViewportSize({width:460, height:92});
    await set({phase:'listening',elapsed_seconds:65,tenth:3,level:43});
    await expect(bar.getByLabel('녹음 시간',{exact:true})).toHaveText('1:05.3');
    await expect(bar.getByLabel('마이크 음량',{exact:true})).toHaveAttribute('value','43');
    await captureReview(page, 'status-listening');
    await set({phase:'listening',elapsed_seconds:65,tenth:5,level:0,cancel_error:'등록 충돌'});
    await expect(bar.getByLabel('마이크 음량',{exact:true})).toHaveAttribute('value','0');
    await expect(bar.getByRole('alert')).toContainText('Esc 취소 키를 등록하지 못했습니다');
    await expect(bar.getByRole('alert')).toContainText(keys[0]);
    await set({phase:'transcribing'});
    await expect(bar).toContainText('받아쓰는 중');
    await set({phase:'transcribing',latest:'회의는 오후 두 시에 시작합니다.'});
    await expect(bar).toContainText('회의는 오후 두 시에 시작합니다.');
    await captureReview(page,'02-transcribing');
    await set({phase:'cleaning'});
    await expect(bar).toContainText('정리하는 중');
    await expect(bar).not.toContainText('회의는 오후 두 시에 시작합니다.');
    await captureReview(page,'03-cleaning');
    await set({phase:'done',text:'',delivery:'empty'});
    await expect(bar).toContainText('들린 말이 없습니다');
    await set({phase:'done',text:'こんにちは、元気です',delivery:'inserted'});
    await expect(bar).toContainText('입력칸에 넣었습니다');
    await expect(bar).toContainText('こんにちは、元気です');
    await expect(bar.getByRole('button')).toHaveCount(0);
    await page.setViewportSize({width:500,height:124});
    for (const outcome of ['unavailable','failed','truncated','rejected','timed_out','verbatim']) {
      await set({phase:'done',text:outcome,delivery:'inserted',token:22,outcome});
      await expect(bar).toContainText(outcome);
      await expect(bar).toContainText('받아쓴 그대로 넣었습니다');
      await expect(bar.getByRole('button',{name:'원문 보기'})).toHaveCount(0);
    }
    await set({phase:'done',text:'회의를 시작합니다.',original:'어 회의를 시작합니다',delivery:'inserted',token:23,outcome:'cleaned'});
    const openInLibrary = bar.getByRole('button',{name:'보관함에서 보기'});
    await expect(openInLibrary).toBeVisible();
    await bar.getByRole('button',{name:'원문 보기'}).click();
    await expect(bar).toContainText('어 회의를 시작합니다');
    await bar.getByRole('button',{name:'정리본 보기'}).click();
    await expect(bar).toContainText('회의를 시작합니다.');
    await captureReview(page,'04-inserted');
    await openInLibrary.click();
    await expect(bar).toContainText('받아쓰기 대기');
    expect(await readState(page,'openedDictations')).toEqual([{token:23}]);
    await set({phase:'done',text:'資料を送ります',delivery:'no_permission'});
    const popup = bar.getByRole('region',{name:'넣지 못한 받아쓰기',exact:true});
    await expect(popup).toContainText('손쉬운 사용 권한이 없어 넣지 못했습니다');
    await expect(popup).toContainText('資料を送ります');
    await expect(popup).toContainText(`${keys[1]} 로 마지막 받아쓰기를 붙여 넣을 수 있습니다`);
    await page.setViewportSize({width:440, height:196});
    await captureReview(page, 'status-copy-popup');
    const requestError = bar.getByRole('alert',{name:'요청 오류'});
    const actionError = async (button, field) => {
      await page.evaluate(field => { window.__REVIEW_TEST__[field] = '단추 요청 실패'; },field);
      await button.click();
      await expect(requestError).toHaveText('단추 요청 실패');
      const count = () => page.evaluate(() => window.__REVIEW_TEST__.invoked.filter(c => c === 'get_dictation').length);
      const start = await count();
      await expect.poll(count).toBeGreaterThan(start + 1);
      await expect(requestError).toHaveText('단추 요청 실패');
    };
    await actionError(popup.getByRole('button',{name:'시스템 설정 열기'}),'failSettings');
    await popup.getByRole('button',{name:'시스템 설정 열기',exact:true}).click();
    await expect(requestError).toHaveCount(0);
    await expect.poll(() => page.evaluate(() => window.__REVIEW_TEST__.settingsCalls)).toEqual([{permission:'accessibility'}]);
    await actionError(popup.getByRole('button',{name:'복사',exact:true}),'failCopyDictation');
    await popup.getByRole('button',{name:'복사',exact:true}).click();
    await expect(popup.getByRole('button',{name:'복사했습니다',exact:true})).toBeVisible();
    expect(await page.evaluate(() => window.__REVIEW_TEST__.dictationCopies)).toBe(1);
    await set({phase:'done',text:'資料を送ります',delivery:'no_field'});
    await expect(popup).toContainText('글을 넣을 입력칸이 없습니다');
    await expect(popup.getByRole('button',{name:'시스템 설정 열기',exact:true})).toHaveCount(0);
    await expect(popup.getByRole('button',{name:'복사',exact:true})).toBeVisible();
    await actionError(popup.getByRole('button',{name:'닫기',exact:true}),'failCloseDictation');
    await popup.getByRole('button',{name:'닫기',exact:true}).click();
    await expect(bar).toContainText('받아쓰기 대기');
    await set({phase:'cancelled'});
    await expect(bar).toContainText('받아쓰기를 취소했습니다, 저장하지 않았습니다');
    await set({phase:'preparing'});
    await expect(bar).toContainText('마이크 준비 중');
    await expect(bar).not.toContainText('듣는 중');
    await set({phase:'stopping'});
    await expect(bar).toContainText('녹음을 마무리하는 중');
    await set({phase:'save_pending',token:17,message:'녹음 저장에 실패했습니다'});
    await expect(bar.getByRole('alert')).toContainText('녹음 저장에 실패했습니다');
    await expect(bar.getByRole('button',{name:'닫기'})).toHaveCount(0);
    await bar.getByRole('button',{name:'다시 저장'}).click();
    await expect(bar).toContainText('받아쓰는 중');
    await set({phase:'save_pending',token:18,message:'녹음 저장에 실패했습니다'});
    await bar.getByRole('button',{name:'녹음 취소'}).click();
    await expect(bar).toContainText('받아쓰기를 취소했습니다');
    expect(await readState(page,'resolutions')).toEqual([{token:17,save:true},{token:18,save:false}]);
    await set({phase:'microphone_denied'});
    await bar.getByRole('button',{name:'시스템 설정 열기'}).click();
    await expect.poll(() => readState(page,'settingsCalls')).toEqual([{permission:'accessibility'},{permission:'microphone'}]);
    await set({phase:'model_pending',download:{state:'downloading',received:63,total:100}});
    await expect(bar).toContainText('받아쓰기 모델을 받는 중입니다(63%)');
    await page.setViewportSize({width:460,height:100});
    await captureReview(page,'06-model-pending');
    await page.evaluate(() => { window.__REVIEW_TEST__.language = {kind:'auto'}; });
    await set({phase:'listening',elapsed_seconds:0});
    await expect(bar.getByLabel('받아쓰기 언어',{exact:true})).toHaveText('자동으로 알아내기');
    await expect(bar.getByLabel('녹음 시간',{exact:true})).toHaveText('0:00');
    await set({phase:'failed',message:'마이크를 열지 못했습니다.'});
    await expect(bar.getByRole('alert')).toHaveText('마이크를 열지 못했습니다.');
    await page.setViewportSize({width:460, height:84});
    const invoked = new Set(await page.evaluate(() => window.__REVIEW_TEST__.invoked));
    expect([...invoked].sort()).toEqual(['close_dictation','copy_dictation','get_dictation','get_language','open_dictation','open_settings','resolve_dictation']);
    await captureReview(page, 'status-bar');
    await finish(page, errors, 'the status window keeps action errors across polls and resolves only the displayed save request');
  }
  {
    const {page, errors} = await fixture({openRecording:false, language:null, locale:'ja-JP', microphone:true,
      permissions:{microphone:'not_asked',accessibility:'denied'}, inferenceAvailable:true});
    await page.setViewportSize({width:1440,height:900});
    const step = page.getByRole('main',{name:'첫 실행 설정',exact:true});
    const progress = page.getByRole('progressbar',{name:'첫 실행 진행'});
    const next = step.getByRole('button',{name:'다음',exact:true});
    await expect(progress).toHaveAttribute('aria-valuemax','4');
    await expect(progress).toHaveAttribute('aria-valuenow','1');
    await expect(step.getByRole('heading',{name:'주로 어떤 언어로 말하나요?',exact:true})).toBeVisible();
    const japanese = step.getByRole('button',{name:'日本語 (일본어)',exact:true});
    await expect(japanese).toHaveAttribute('aria-pressed','true');
    await expect(step.getByText('이 컴퓨터의 언어',{exact:true})).toBeVisible();
    await expect(page.getByRole('button',{name:'시험 녹음.wav',exact:true})).toHaveCount(0);
    await expect(page.getByRole('navigation',{name:'경로',exact:true})).toContainText('언어 고르기');
    await page.getByRole('button',{name:'개인정보와 학습 안내',exact:true}).click();
    const privacy = page.getByRole('region',{name:'기기에 남는 음성과 글',exact:true});
    await expect(privacy).toBeVisible();
    await expect(step).toBeVisible();
    await privacy.getByRole('button',{name:'안내 닫기',exact:true}).click();
    await expect(privacy).toHaveCount(0);
    await captureReview(page,'07-language');
    const search = step.getByRole('searchbox',{name:'언어 검색',exact:true});
    await search.fill('스와');
    await step.getByRole('button',{name:'Kiswahili (스와힐리어)',exact:true}).click();
    await expect(step.getByRole('button',{name:'Kiswahili (스와힐리어)',exact:true})).toHaveAttribute('aria-pressed','true');
    await search.fill('');
    await japanese.click();
    await expect(japanese).toHaveAttribute('aria-pressed','true');
    expect(await page.evaluate(() => window.__REVIEW_TEST__.languageCalls)).toEqual([]);
    await page.evaluate(() => { window.__REVIEW_TEST__.failSetup = '시험 단계 저장 실패'; });
    await next.click();
    await expect(step.getByRole('alert',{name:'첫 실행 오류'})).toContainText('시험 단계 저장 실패');
    expect(await page.evaluate(() => window.__REVIEW_TEST__.languageCalls)).toEqual([]);
    await page.evaluate(() => { window.__REVIEW_TEST__.failNextLanguage = '시험 언어 저장 실패'; });
    await step.getByRole('button',{name:'다음',exact:true}).click();
    await expect(page.getByRole('alert',{name:'언어 저장 오류',exact:true})).toContainText('시험 언어 저장 실패');
    await expect(step).toBeVisible();
    await expect(japanese).toHaveAttribute('aria-pressed','true');
    await next.click();
    await expect(step.getByRole('heading',{name:'받아쓰기 준비 완료'})).toBeVisible();
    expect(await page.evaluate(() => window.__REVIEW_TEST__.languageCalls)).toEqual([{kind:'fixed',language:'ja'},{kind:'fixed',language:'ja'}]);
    await page.reload();
    await expect(progress).toHaveAttribute('aria-valuenow','2');
    await expect(step.getByRole('heading',{name:'로컬 모델 내려받기'})).toBeVisible();
    await captureReview(page,'09-ready');
    await next.click();
    await expect(progress).toHaveAttribute('aria-valuenow','3');
    await page.reload();
    const mic = step.getByRole('group',{name:'마이크 권한'});
    const access = step.getByRole('group',{name:'손쉬운 사용 권한'});
    await expect(mic).toContainText('처음 녹음할 때 묻습니다');
    await expect(mic.getByRole('button')).toHaveCount(0);
    await expect(access).toContainText('아직 허용되지 않음');
    await captureReview(page,'10-permissions');
    await page.evaluate(() => { window.__REVIEW_TEST__.failSettings = '설정 열기 실패'; });
    await access.getByRole('button',{name:'시스템 설정 열기'}).click();
    await expect(step.getByRole('alert')).toContainText('설정 열기 실패');
    await access.getByRole('button',{name:'시스템 설정 열기'}).click();
    await expect(step.getByRole('alert')).toHaveCount(0);
    expect(await readState(page,'settingsCalls')).toEqual([{permission:'accessibility'}]);
    await page.evaluate(() => { window.__REVIEW_TEST__.permissions = {microphone:'denied',accessibility:'granted'}; });
    await expect(access).toContainText('허용됨');
    await expect(access.getByRole('button')).toHaveCount(0);
    await mic.getByRole('button',{name:'시스템 설정 열기'}).click();
    expect(await readState(page,'settingsCalls')).toEqual([{permission:'accessibility'},{permission:'microphone'}]);
    await next.click();
    await expect(progress).toHaveAttribute('aria-valuenow','4');
    await page.reload();
    const practice = step.getByRole('textbox',{name:'연습 칸'});
    await expect(practice).toBeVisible();
    await expect(step.locator('kbd').first()).toHaveText(/Option|Alt/);
    await captureReview(page,'11-practice');
    await practice.fill('연습 문장');
    await expect(step.getByRole('status')).toContainText('연습 칸에 글이 입력되었습니다');
    await page.evaluate(() => { window.__REVIEW_TEST__.failSetup = '마무리 실패'; });
    const finishSetup = step.getByRole('button',{name:'시작하기'});
    await finishSetup.click();
    await expect(step.getByRole('alert')).toContainText('마무리 실패');
    await expect(practice).toHaveValue('연습 문장');
    await finishSetup.click();
    await expect(step).toHaveCount(0);
    await expect(page.getByRole('button',{name:'시험 녹음.wav',exact:true})).toBeVisible();
    await page.reload();
    await expect(page.getByRole('button',{name:'시험 녹음.wav',exact:true})).toBeVisible();
    await expect(page.getByRole('main',{name:'첫 실행 설정',exact:true})).toHaveCount(0);
    await page.getByText('보관함 설정',{exact:true}).click();
    await expect(page.getByRole('group',{name:'손쉬운 사용 권한'})).toBeVisible();
    const row = page.getByRole('region',{name:'받아쓰기 언어',exact:true});
    await expect(row.getByLabel('지금 받아쓰기 언어',{exact:true})).toHaveText('日本語 (일본어)');
    await row.getByRole('button',{name:'바꾸기',exact:true}).click();
    await row.getByRole('button',{name:'자동으로 알아내기',exact:true}).click();
    await expect(row.getByLabel('지금 받아쓰기 언어',{exact:true})).toHaveText('자동으로 알아내기');
    await expect(row.getByRole('button',{name:'자동으로 알아내기',exact:true})).toHaveAttribute('aria-pressed','true');
    expect(await page.evaluate(() => window.__REVIEW_TEST__.languageCalls)).toEqual([{kind:'auto'}]);
    await finish(page, errors, 'first run asks for the system language once and settings change it for the next transcription');
  }
  {
    const {page,errors} = await fixture({openRecording:false,microphone:true});
    const settings = page.getByText('보관함 설정',{exact:true});
    const verbatim = page.getByRole('switch',{name:'받아쓴 그대로 넣기'});
    const edits = page.getByRole('switch',{name:'입력칸에서 고친 글을 라벨 초안으로 가져오기'});
    await page.evaluate(() => { window.__REVIEW_TEST__.failReadOptions = '입력 설정 읽기 실패'; });
    await settings.click();
    await expect(verbatim).toBeDisabled();
    await page.getByRole('button',{name:'설정 다시 읽기'}).click();
    await expect(verbatim).toBeEnabled();
    await expect(verbatim).not.toBeChecked();
    await expect(edits).not.toBeChecked();
    await page.evaluate(() => { window.__REVIEW_TEST__.failSaveOptions = '입력 설정 저장 실패'; });
    await edits.click();
    await expect(page.getByText('입력 설정 저장 실패',{exact:true})).toBeVisible();
    await expect(edits).not.toBeChecked();
    await verbatim.click();
    await expect(verbatim).toBeChecked();
    await edits.click();
    await expect(edits).toBeChecked();
    await page.reload();
    await settings.click();
    await expect(verbatim).toBeChecked();
    await expect(edits).toBeChecked();
    await edits.click();
    await expect(edits).not.toBeChecked();
    await expect(verbatim).toBeChecked();
    await finish(page,errors,'input options default off, reject failed saves, persist independently and can be disabled');
  }
  {
    const {page, errors} = await fixture({openRecording:false,microphone:true});
    const item = page.getByRole('button',{name:'시험 녹음.wav',exact:true});
    await expect(item).toBeVisible();
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.recordings[0].name = '단축키 녹음.wav';
      state.dictation = {phase:'idle',library:{revision:1,open:null}};
    });
    await expect(page.getByRole('button',{name:'단축키 녹음.wav',exact:true})).toBeVisible();
    const line = page.getByText('첫 번째 자동 전사문',{exact:true});
    await expect(line).toHaveCount(0);
    await page.evaluate(() => { window.__REVIEW_TEST__.dictation.library = {revision:2,open:'r'}; });
    await expect(line).toBeVisible();
    await startBinary(page);
    await page.evaluate(() => { window.__REVIEW_TEST__.dictation.library = {revision:3,open:'r'}; });
    await expect.poll(() => page.evaluate(() => window.__REVIEW_TEST__.invoked.filter(name => name === 'get_library').length)).toBeGreaterThanOrEqual(4);
    await expect(page.getByRole('heading',{name:'자동 전사문 검증',exact:true})).toBeVisible();
    await finish(page, errors, 'keyboard results refresh the library, open only on request and preserve an active review');
  }
  {
    const {page, errors} = await fixture({openRecording:false, language:null, locale:'yue-HK', phone:true});
    const step = page.getByRole('main',{name:'첫 실행 설정',exact:true});
    await expect(step.getByRole('button',{name:'자동으로 알아내기',exact:true})).toHaveAttribute('aria-pressed','true');
    await expect(step.getByText('이 컴퓨터의 언어',{exact:true})).toHaveCount(0);
    await expect(page.getByRole('progressbar',{name:'첫 실행 진행'})).toHaveAttribute('aria-valuemax','2');
    expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth)).toBe(true);
    await captureReview(page,'07-phone');
    await step.getByRole('button',{name:'다음',exact:true}).click();
    await expect(step.getByRole('heading',{name:'이 빌드에서는 새로 받아쓸 수 없습니다'})).toBeVisible();
    await step.getByRole('button',{name:'다음',exact:true}).click();
    await expect(step).toHaveCount(0);
    expect(await readState(page,'invoked')).not.toContain('get_permissions');
    expect(await readState(page,'setupCalls')).toEqual(['model','done']);
    expect(await page.evaluate(() => window.__REVIEW_TEST__.languageCalls)).toEqual([{kind:'auto'}]);
    await finish(page, errors, 'an unsupported system language suggests automatic detection');
  }
  {
    const {page, errors} = await fixture({infoSeen:false,firstTranscription:true,emptyLibrary:true,inferenceAvailable:true,openRecording:false,model:'downloading',language:null,locale:'ko-KR'});
    const privacy = page.getByRole('region',{name:'기기에 남는 음성과 글',exact:true});
    const step = page.getByRole('main',{name:'첫 실행 설정',exact:true});
    const crumbs = page.getByRole('navigation',{name:'경로',exact:true});
    await expect(privacy).toBeVisible();
    await expect(step.getByRole('button',{name:'한국어',exact:true})).toHaveAttribute('aria-pressed','true');
    await expect(crumbs).toContainText('언어 고르기');
    await expect(page.getByRole('button',{name:'첫 음성 파일 가져오기',exact:true})).toHaveCount(0);
    await expect(page.getByRole('main',{name:'첫 실행',exact:true})).toHaveCount(0);
    await step.getByRole('button',{name:'다음',exact:true}).click();
    await expect(step.getByRole('heading',{name:'로컬 모델 내려받기'})).toBeVisible();
    await expect(crumbs).toContainText('모델 받기');
    await expect(page.getByRole('button',{name:'첫 음성 파일 가져오기',exact:true})).toHaveCount(0);
    await step.getByRole('button',{name:'다음',exact:true}).click();
    await expect(step).toHaveCount(0);
    await expect(page.getByRole('button',{name:'첫 음성 파일 가져오기',exact:true})).toBeVisible();
    expect(await page.evaluate(() => window.__REVIEW_TEST__.languageCalls)).toEqual([{kind:'fixed',language:'ko'}]);
    await finish(page, errors, 'a fresh install shows privacy with language, then the model download with the first import');
  }
  {
    const {page,errors} = await fixture({openRecording:false, microphone:true, setup:'permissions',
      failInitialSetup:'단계 조회 실패',failInitialPermissions:'권한 조회 실패'});
    const setup = page.getByRole('main',{name:'첫 실행 설정'});
    await expect(setup.getByRole('alert')).toContainText('단계 조회 실패');
    await setup.getByRole('button',{name:'다시 확인'}).click();
    await expect(page.getByRole('progressbar',{name:'첫 실행 진행'})).toHaveAttribute('aria-valuemax','3');
    await expect(setup.getByRole('textbox',{name:'연습 칸'})).toBeVisible();
    await setup.getByRole('button',{name:'시작하기'}).click();
    await expect(page.getByRole('region',{name:'녹음 보관함'})).toBeVisible();
    expect(await readState(page,'setupCalls')).toEqual(['done']);
    await finish(page,errors,'desktop setup retries failed reads and skips only unsupported system permissions');
  }
  {
    const {page,errors} = await fixture({openRecording:false, microphone:true, setup:'permissions',
      failInitialPermissions:'권한 조회 실패', permissions:{microphone:'granted',accessibility:'unsupported'}});
    const setup = page.getByRole('main',{name:'첫 실행 설정'});
    await expect(setup.getByRole('alert')).toContainText('권한 조회 실패');
    await setup.getByRole('button',{name:'다시 확인'}).click();
    await expect(setup.getByRole('group',{name:'마이크 권한'})).toContainText('허용됨');
    await expect(setup.getByRole('group',{name:'손쉬운 사용 권한'})).toHaveCount(0);
    await finish(page,errors,'a transient desktop permission error does not turn this install into a mobile one');
  }
  for (const inferenceAvailable of [true,false]) {
    const {page, errors} = await fixture({firstTranscription:true,emptyLibrary:true,openRecording:false,inferenceAvailable,failInitialLibrary:true,holdInitialLibrary:true});
    await expect(page.getByRole('heading',{name:'보관함을 불러오는 중입니다.',exact:true})).toBeVisible();
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releaseLibrary)).toBe('function');
    await page.evaluate(() => { const s=window.__REVIEW_TEST__; s.holdLibrary=false; s.releaseLibrary(); });
    await expect(page.getByRole('heading',{name:'보관함을 불러오지 못했습니다',exact:true})).toBeVisible();
    const libraryError=page.getByRole('alert',{name:'보관함 조회 오류',exact:true});
    await expect(libraryError).toContainText('보관함 초기 조회 실패');
    await page.getByRole('button',{name:'개인정보와 학습 안내',exact:true}).click();
    await expect(page.getByText(/보관함 정보를 확인한 뒤 이 기기의 받아쓰기 지원 여부/)).toBeVisible();
    await expect(page.getByText(/새 받아쓰기는 Whisper 엔진이 포함된 데스크톱/)).toHaveCount(0);
    await page.getByRole('button',{name:'안내 닫기',exact:true}).click();
    await page.evaluate(() => { const s=window.__REVIEW_TEST__; s.nextImport='초기 조회 뒤 가져온 음성.wav'; s.failLibrary='가져온 뒤 보관함 조회 실패'; });
    await page.getByRole('button',{name:'음성 파일 가져오기',exact:true}).click();
    await expect(libraryError).toContainText('가져온 뒤 보관함 조회 실패');
    const prepare=page.getByRole('region',{name:'받아쓰기 준비',exact:true});
    await expect(prepare.getByText(/엔진 지원 여부를 확인하지 못했습니다/)).toBeVisible();
    await expect(page.getByText(/새 받아쓰기는 Whisper 엔진이 포함된 데스크톱/)).toHaveCount(0);
    await expect(page.getByRole('heading',{level:1,name:'초기 조회 뒤 가져온 음성.wav',exact:true})).toBeVisible();
    await expect(page.getByRole('status',{name:'녹음 저장 안내',exact:true})).toHaveText('초기 조회 뒤 가져온 음성.wav · 녹음 보관함에 저장했습니다.');
    await expect(page.getByRole('button',{name:'저장한 녹음 열기',exact:true})).toHaveCount(0);
    await expect(page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true})).toBeDisabled();
    await page.evaluate(() => { window.__REVIEW_TEST__.holdLibrary=true; });
    await page.getByRole('button',{name:'보관함 다시 불러오기',exact:true}).click();
    await expect(page.getByRole('status',{name:'보관함 조회 안내',exact:true})).toContainText('불러오는 중');
    await expect(libraryError).toHaveCount(0);
    await expect(prepare.getByText(/보관함을 불러온 뒤 엔진 지원 여부/)).toBeVisible();
    await page.evaluate(() => { const s=window.__REVIEW_TEST__; s.holdLibrary=false; s.releaseLibrary(); });
    await expect(page.getByRole('status',{name:'보관함 조회 안내',exact:true})).toHaveCount(0);
    await expect(page.getByRole('button',{name:'초기 조회 뒤 가져온 음성.wav',exact:true})).toHaveAttribute('aria-pressed','true');
    if (inferenceAvailable) {
      await expect(page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true})).toBeEnabled();
      await expect(prepare.getByText(/Whisper small 모델로 이 컴퓨터 안에서 받아씁니다/)).toBeVisible();
      await expect(page.getByText(/새 받아쓰기는 Whisper 엔진이 포함된 데스크톱/)).toHaveCount(0);
    } else {
      await expect(page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true})).toBeDisabled();
      await expect(prepare.getByText(/새 받아쓰기는 Whisper 엔진이 포함된 데스크톱 설치본/)).toBeVisible();
    }
    await finish(page,errors,`initial library failure, import with unknown capability and explicit recovery: engine=${inferenceAvailable}`);
  }
  for (const failure of ['failSegments','failMarks']) {
    const {page, errors} = await fixture({openRecording:false,inferenceAvailable:true});
    await page.evaluate(key => { window.__REVIEW_TEST__[key] = '저장한 전사를 불러오지 못했습니다.'; },failure);
    await page.getByRole('button',{name:'시험 녹음.wav',exact:true}).click();
    await expect(page.getByRole('alert')).toHaveText('저장한 전사를 불러오지 못했습니다.');
    await expect(page.getByText('받아쓰기를 마쳤지만 인식된 글이 없습니다.',{exact:true})).toHaveCount(0);
    await expect(page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true})).toBeDisabled();
    await page.getByRole('button',{name:'수정본 새로 불러오기',exact:true}).click();
    await expect(page.getByText('첫 번째 자동 전사문',{exact:true})).toBeVisible();
    await expect(page.getByRole('alert')).toBeEmpty();
    await finish(page,errors,`saved transcript load failure recovers without presenting an empty result: ${failure}`);
  }
  for (const failed of [false,true]) {
    const {page, errors} = await fixture({firstTranscription:true,inferenceAvailable:true,microphone:true,openRecording:false});
    await page.getByRole('button',{name:'시험 녹음.wav',exact:true}).click();
    await page.getByRole('button',{name:'녹음 시작',exact:true}).click();
    await page.evaluate(failed => { const s=window.__REVIEW_TEST__; s.microphone={state:'recording',session_id:'microphone-session',elapsed_seconds:1}; s.holdTranscription=true; if (failed) s.failTranscription='시험 전사 실패'; },failed);
    await page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true}).click();
    await page.getByRole('button',{name:'멈추고 저장',exact:true}).click();
    await releasePending(page, 'releaseMicFinish');
    await expect(page.getByRole('status',{name:'작업 안내',exact:true})).toContainText('기기 안에서 받아쓰는 중');
    await expect(page.getByRole('status',{name:'녹음 저장 안내',exact:true})).toContainText('마이크 녹음.wav · 녹음 보관함에 저장했습니다.');
    await expect(page.getByRole('button',{name:'시험 녹음.wav',exact:true})).toHaveAttribute('aria-pressed','true');
    await expect(page.getByRole('button',{name:'마이크 녹음.wav',exact:true})).toHaveAttribute('aria-pressed','false');
    await releasePending(page, 'releaseTranscription');
    if (failed) {
      await expect(page.getByRole('alert')).toHaveText('시험 전사 실패');
      await expect(page.getByRole('status',{name:'작업 안내',exact:true})).toContainText('오류 안내를 확인하세요');
    } else {
      await expect(page.getByText('첫 번째 자동 전사문',{exact:true})).toBeVisible();
      await expect(page.getByRole('status',{name:'작업 안내',exact:true})).toContainText('받아쓰기를 마쳤습니다.');
    }
    await expect(page.getByRole('status').filter({hasText:'마이크 녹음.wav · 녹음 보관함에 저장했습니다.'})).toBeVisible();
    await page.getByRole('button',{name:'저장한 녹음 열기',exact:true}).click();
    await expect(page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true})).toBeEnabled();
    await finish(page,errors,`saved microphone notice survives the transcription result and opens the saved recording: failed=${failed}`);
  }
  {
    const {page, errors} = await fixture({firstTranscription:true,inferenceAvailable:true,microphone:true,openRecording:false});
    const selected = page.getByRole('button',{name:'시험 녹음.wav',exact:true});
    await selected.click();
    await page.getByRole('button',{name:'녹음 시작',exact:true}).click();
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone = {state:'recording',session_id:'microphone-session',elapsed_seconds:1}; });
    await page.getByRole('button',{name:'멈추고 저장',exact:true}).click();
    await expect.poll(async () => (await readState(page,'finishCalls')).length).toBe(1);
    await page.evaluate(() => { window.__REVIEW_TEST__.failTranscription = '엔진이 받아쓰기를 마치지 못했습니다.'; });
    await page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true}).click();
    const error = page.getByRole('main').getByRole('alert');
    await expect(error).toContainText('엔진이 받아쓰기를 마치지 못했습니다.');
    await releasePending(page, 'releaseMicFinish');
    await expect(page.getByRole('status',{name:'녹음 저장 안내',exact:true})).toContainText('마이크 녹음.wav');
    await expect(error).toContainText('엔진이 받아쓰기를 마치지 못했습니다.');
    await expect(selected).toHaveAttribute('aria-pressed','true');
    await expect(page.getByRole('button',{name:'같은 녹음 다시 받아쓰기',exact:true})).toBeEnabled();
    await finish(page,errors,'a late microphone reply does not clear an earlier recording’s retry action');
  }
  for (const outcome of ['ready','failed']) {
    const {page, errors} = await fixture({firstTranscription:true,inferenceAvailable:true,microphone:true,openRecording:false,model:'downloading'});
    await page.getByRole('button',{name:'시험 녹음.wav',exact:true}).click();
    const prepare=page.getByRole('region',{name:'받아쓰기 준비',exact:true});
    await expect(prepare.getByRole('heading',{name:'받아쓰기를 준비하고 있어요',exact:true})).toBeVisible();
    await expect(prepare.getByRole('progressbar',{name:'모델 내려받기 진행률',exact:true})).toHaveAttribute('aria-valuenow','0');
    await expect(page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true})).toBeDisabled();
    await page.getByRole('button',{name:'녹음 시작',exact:true}).click();
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone={state:'recording',session_id:'microphone-session',elapsed_seconds:1}; });
    await page.getByRole('button',{name:'멈추고 저장',exact:true}).click();
    await page.evaluate(() => window.__REVIEW_TEST__.setDownload({state:'downloading',received:243801000,total:487601967}));
    await expect(prepare.getByRole('progressbar',{name:'모델 내려받기 진행률',exact:true})).toHaveAttribute('aria-valuenow','50');
    await expect(prepare.getByText('244 MB / 488 MB',{exact:true})).toBeVisible();
    await releasePending(page, 'releaseMicFinish');
    const saved=page.getByRole('status',{name:'녹음 저장 안내',exact:true});
    await expect(saved).toContainText('마이크 녹음.wav · 녹음 보관함에 저장했습니다.');
    const openSaved=page.getByRole('button',{name:'저장한 녹음 열기',exact:true});
    await expect(page.getByRole('button',{name:'마이크 녹음.wav',exact:true})).toHaveAttribute('aria-pressed','true');
    await expect(prepare.getByRole('progressbar',{name:'모델 내려받기 진행률',exact:true})).toHaveAttribute('aria-valuenow','50');
    if (outcome==='ready') {
      await page.evaluate(() => window.__REVIEW_TEST__.setDownload({state:'ready'}));
      await expect(page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true})).toBeEnabled();
      await expect(prepare.getByRole('progressbar')).toHaveCount(0);
    } else {
      await page.evaluate(() => window.__REVIEW_TEST__.setDownload({state:'failed',received:0,total:487601967,reason:'받은 Whisper small 모델의 SHA-256이 고정한 값과 다릅니다.'}));
      await expect(prepare.getByText(/SHA-256이 고정한 값과 다릅니다/)).toBeVisible();
      await expect(page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true})).toBeDisabled();
      await prepare.getByRole('button',{name:'다시 시도',exact:true}).click();
      await expect.poll(() => readState(page,'modelControls')).toEqual(['start']);
      await expect(prepare.getByRole('button',{name:'일시 정지',exact:true})).toBeEnabled();
    }
    await expect(page.getByRole('button',{name:'마이크 녹음.wav',exact:true})).toHaveAttribute('aria-pressed','true');
    await expect(saved).toHaveText('마이크 녹음.wav · 녹음 보관함에 저장했습니다.');
    await expect(openSaved).toHaveCount(0);
    await page.getByRole('button',{name:'시험 녹음.wav',exact:true}).click();
    await expect(openSaved).toBeEnabled();
    await expect(saved).toContainText('저장한 녹음 열기로 확인하세요.');
    await page.getByRole('button',{name:'저장 안내 닫기',exact:true}).click();
    await expect(saved).toHaveCount(0);
    await finish(page,errors,`saved microphone notice survives a model download change: ${outcome}`);
  }
  for (const emptyResult of [false,true]) {
    const {page, errors} = await fixture({firstTranscription:true,inferenceAvailable:true,openRecording:false});
    await page.evaluate(empty => { window.__REVIEW_TEST__.emptyTranscription=empty; window.__REVIEW_TEST__.nextImport='목록 갱신 시험.wav'; },emptyResult);
    await page.getByRole('button',{name:'음성 파일 가져오기',exact:true}).click();
    const imported=page.getByRole('button',{name:'목록 갱신 시험.wav',exact:true});
    await expect(imported).toHaveAttribute('aria-pressed','true');
    await page.evaluate(() => { window.__REVIEW_TEST__.failLibrary='보관함 목록을 불러오지 못했습니다.'; });
    await page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true}).click();
    await expect(page.getByRole('alert',{name:'보관함 조회 오류',exact:true})).toHaveText('보관함 목록을 불러오지 못했습니다.');
    await expect(page.getByText('기존 보관함 목록은 그대로 표시합니다.',{exact:true})).toBeVisible();
    await expect(imported).toHaveAttribute('aria-pressed','true');
    await page.getByRole('button',{name:'시험 녹음.wav',exact:true}).click();
    await expect(page.getByRole('region',{name:'받아쓰기 준비',exact:true}).getByText(/Whisper small 모델로 이 컴퓨터 안에서 받아씁니다/)).toBeVisible();
    await imported.click();
    await expect(page.getByText(emptyResult ? '받아쓰기를 마쳤지만 인식된 글이 없습니다.' : '첫 번째 자동 전사문',{exact:true})).toBeVisible();
    await expect(page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true})).toBeDisabled();
    if (emptyResult) await expect(page.getByRole('button',{name:'빠른 검수 시작',exact:true})).toBeDisabled();
    else await expect(page.getByRole('button',{name:'빠른 검수 시작',exact:true})).toBeEnabled();
    await finish(page,errors,`completed recording survives a failed library refresh and navigating away: empty=${emptyResult}`);
  }
  {
    const {page, errors} = await fixture({infoSeen:false,firstTranscription:true,emptyLibrary:true,inferenceAvailable:true,openRecording:false,model:'downloading'});
    const firstRun = page.getByRole('main',{name:'첫 실행 설정',exact:true});
    await expect(page.getByRole('region',{name:'녹음 보관함',exact:true})).toBeVisible();
    await expect(firstRun).toHaveCount(0);
    await page.evaluate(() => { window.__REVIEW_TEST__.failImport = '음성 파일을 읽지 못했습니다.'; });
    await page.getByRole('button',{name:'첫 음성 파일 가져오기',exact:true}).click();
    await expect(page.getByRole('main').getByRole('alert')).toHaveText('음성 파일을 읽지 못했습니다.');
    await expect(firstRun).toHaveCount(0);
    await expect(page.getByRole('region',{name:'녹음 보관함',exact:true}).getByRole('progressbar',{name:'모델 내려받기 진행률',exact:true})).toBeVisible();
    await finish(page,errors,'a failed import from the first-run intro shows its error beside the library');
  }
  {
    const {page, errors} = await fixture({firstTranscription:true,emptyLibrary:true,inferenceAvailable:true,openRecording:false,model:'downloading',setup:'model'});
    const firstRun = page.getByRole('main',{name:'첫 실행 설정',exact:true});
    await expect(firstRun.getByRole('heading',{name:'받아쓰기를 준비하고 있어요',exact:true})).toBeVisible();
    await expect(firstRun.getByText('음성과 글은 이 컴퓨터 밖으로 나가지 않습니다.',{exact:true})).toBeVisible();
    await expect(page.getByRole('navigation',{name:'경로',exact:true})).toContainText('모델 받기');
    await firstRun.getByRole('button',{name:'일시 정지',exact:true}).click();
    await expect(firstRun.getByRole('heading',{name:'내려받기를 잠시 멈췄습니다',exact:true})).toBeVisible();
    await firstRun.getByRole('button',{name:'이어 받기',exact:true}).click();
    await expect(firstRun.getByRole('button',{name:'일시 정지',exact:true})).toBeEnabled();
    expect(await readState(page,'modelControls')).toEqual(['pause','start']);
    await captureReview(page,'first-run-model-download');
    await firstRun.getByRole('button',{name:'다음',exact:true}).click();
    await expect(page.getByRole('heading',{name:'첫 녹음을 추가하세요',exact:true})).toBeVisible();
    await expect(page.getByText('녹음과 전사는 이 기기에 저장합니다.',{exact:true})).toBeVisible();
    await expect(page.getByRole('region',{name:'녹음 보관함',exact:true}).getByRole('progressbar',{name:'모델 내려받기 진행률',exact:true})).toBeVisible();
    const importAudio = page.getByRole('button',{name:'음성 파일 가져오기',exact:true});
    await page.evaluate(() => { window.__REVIEW_TEST__.failImport = '음성 파일을 읽지 못했습니다.'; });
    await importAudio.click();
    await expect(page.getByRole('main').getByRole('alert')).toHaveText('음성 파일을 읽지 못했습니다.');
    await expect(page.getByText(/WAV, MP3, AAC-LC M4A 파일을 다시 선택/)).toBeVisible();
    await importAudio.click();
    await expect(page.getByRole('heading',{name:'첫 녹음을 추가하세요',exact:true})).toBeVisible();
    await page.evaluate(() => { window.__REVIEW_TEST__.nextImport = '첫 파일.wav'; });
    await importAudio.click();
    const recording = page.getByRole('button',{name:'첫 파일.wav',exact:true});
    await expect(recording).toHaveAttribute('aria-pressed','true');
    const prepare = page.getByRole('region',{name:'받아쓰기 준비',exact:true});
    await expect(prepare.getByRole('heading',{name:'받아쓰기를 준비하고 있어요',exact:true})).toBeVisible();
    const transcribe = page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true});
    await expect(transcribe).toBeDisabled();
    await transcribe.dispatchEvent('click');
    expect(await readState(page,'transcribeCalls')).toEqual([]);
    await page.evaluate(() => window.__REVIEW_TEST__.setDownload({state:'waiting_for_network',received:120000000,total:487601967}));
    await expect(prepare.getByText('오프라인 상태',{exact:true})).toBeVisible();
    await expect(prepare.getByText('연결 대기 중',{exact:true})).toBeVisible();
    await expect(prepare.getByText('120 MB / 488 MB',{exact:true})).toBeVisible();
    await page.evaluate(() => window.__REVIEW_TEST__.setDownload({state:'verifying'}));
    await expect(prepare.getByRole('heading',{name:'모델 파일을 확인하고 있습니다',exact:true})).toBeVisible();
    await expect(transcribe).toBeDisabled();
    await page.evaluate(() => window.__REVIEW_TEST__.setDownload({state:'ready'}));
    await expect(transcribe).toBeEnabled();
    await expect(prepare.getByText(/Whisper small 모델로 이 컴퓨터 안에서 받아씁니다/)).toBeVisible();
    await expect(recording).toHaveAttribute('aria-pressed','true');
    await page.evaluate(() => { window.__REVIEW_TEST__.holdTranscription = true; });
    await transcribe.click();
    const pending = page.getByRole('button',{name:'기기 안에서 받아쓰는 중',exact:true});
    await expect(pending).toBeDisabled();
    await expect(page.getByRole('region',{name:'저장한 글',exact:true})).toHaveAttribute('aria-busy','true');
    await expect(page.getByRole('status',{name:'작업 안내',exact:true})).toContainText('기기 안에서 받아쓰는 중');
    await expect(page.getByRole('status',{name:'작업 안내',exact:true})).not.toContainText('%');
    await expect(recording).toBeDisabled();
    await pending.dispatchEvent('click'); await pending.dispatchEvent('click');
    expect(await readState(page,'transcribeCalls')).toEqual([{recordingId:'imported'}]);
    const completed = page.getByRole('region',{name:'인식이 끝난 줄'});
    await page.evaluate(() => { window.__REVIEW_TEST__.completedLines = {imported:['인식한 첫 줄']}; });
    await expect(completed.getByRole('listitem')).toHaveText(['인식한 첫 줄']);
    await page.evaluate(() => { window.__REVIEW_TEST__.completedLines.imported.push('인식한 둘째 줄'); });
    await expect(completed.getByRole('listitem')).toHaveText(['인식한 첫 줄','인식한 둘째 줄']);
    await expect(prepare).toHaveCount(0);
    await expect(page.getByRole('button',{name:'저장한 글 복사',exact:true})).toBeDisabled();
    await expect(page.getByRole('button',{name:'빠른 검수 시작',exact:true})).toBeDisabled();
    await captureReview(page,'first-transcription-pending');
    await releasePending(page, 'releaseTranscription');
    await expect(page.getByText('첫 번째 자동 전사문',{exact:true})).toBeVisible();
    await expect(completed).toHaveCount(0);
    await expect(page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true})).toBeDisabled();
    await expect(page.getByRole('button',{name:'빠른 검수 시작',exact:true})).toBeEnabled();
    await expect(page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true})).toBeEnabled();
    await expect(recording.getByText(/whisper-rs 0.16/)).toBeVisible();
    await captureReview(page,'first-transcription-result');
    await page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true}).dispatchEvent('click');
    expect(await readState(page,'transcribeCalls')).toEqual([{recordingId:'imported'}]);
    await startQuick(page);
    await expect.poll(async () => (await readState(page,'playCalls')).length).toBeGreaterThan(0);
    await page.keyboard.press('Escape');
    await expect(page.getByText('첫 번째 자동 전사문',{exact:true})).toBeVisible();
    await page.getByRole('button',{name:'텍스트 파일로 저장',exact:true}).click();
    await expect.poll(() => readState(page,'exports')).toBe(1);
    await expect(page.getByRole('status',{name:'작업 안내'})).toHaveText('텍스트 파일을 저장했습니다.');
    await page.getByRole('button',{name:'이 조각 재생, 편집',exact:true}).first().click();
    await page.getByRole('button',{name:'구간 재생 (Space)',exact:true}).click();
    await expect(page.getByText('이 수정본의 음성을 끝까지 들었습니다.',{exact:true})).toBeVisible();
    await page.getByLabel('수정 초안').fill('첫 전사를 고친 초안');
    await page.evaluate(() => { const s=window.__REVIEW_TEST__; s.holdLibrary=true; s.releaseLibrary=null; });
    await page.getByRole('button',{name:'초안 저장',exact:true}).click();
    await expect.poll(async () => (await readState(page,'segments'))[0].text).toBe('첫 전사를 고친 초안');
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releaseLibrary)).toBe('function');
    await expect(page.getByRole('status',{name:'보관함 조회 안내',exact:true})).toHaveCount(0);
    await expect(recording).toBeVisible();
    await expect(page.getByLabel('수정 초안')).toHaveValue('첫 전사를 고친 초안');
    await page.evaluate(() => { const s=window.__REVIEW_TEST__; s.holdLibrary=false; s.releaseLibrary(); });
    expect((await readState(page,'segments'))[0].verified).toBeNull();
    await page.reload();
    await page.getByRole('button',{name:'첫 파일.wav',exact:true}).click();
    await expect(page.getByText('첫 전사를 고친 초안',{exact:true})).toBeVisible();
    await page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true}).click();
    await expect(page.getByRole('region',{name:'자동 전사 원문'})).toContainText('첫 번째 자동 전사문');
    await expect(page.getByLabel('수정 초안')).toHaveValue('첫 전사를 고친 초안');
    expect((await readState(page,'segments'))[0].verified).toBeNull();
    await finish(page,errors,'first run download pause, resume, offline and verification, import, duplicate guard, result and reopened draft');
  }
  {
    const {page, errors} = await fixture({firstTranscription:true,emptyLibrary:true,inferenceAvailable:true,microphone:true,openRecording:false});
    await page.getByRole('button',{name:'녹음 시작',exact:true}).click();
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone = {state:'recording',session_id:'microphone-session',elapsed_seconds:1}; });
    await page.getByRole('button',{name:'멈추고 저장',exact:true}).click();
    await releasePending(page, 'releaseMicFinish');
    const saved = page.getByRole('button',{name:'마이크 녹음.wav',exact:true});
    await expect(saved).toHaveAttribute('aria-pressed','true');
    await page.evaluate(() => { const s = window.__REVIEW_TEST__; s.holdTranscription = true; s.failTranscription = '엔진이 받아쓰기를 마치지 못했습니다.'; });
    await page.evaluate(() => { window.__REVIEW_TEST__.completedLines = {captured:['저장 전 첫 줄']}; });
    await page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true}).click();
    await expect(page.getByRole('button',{name:'기기 안에서 받아쓰는 중',exact:true})).toBeDisabled();
    await expect(page.getByText('저장 전 첫 줄')).toBeVisible();
    await page.evaluate(() => { const s = window.__REVIEW_TEST__; s.completedLines.captured.push('늦게 도착한 줄'); s.holdProgress = true; });
    await page.waitForFunction(() => !!window.__REVIEW_TEST__.releaseProgress);
    await releasePending(page, 'releaseTranscription');
    await expect(page.getByRole('alert')).toHaveText('엔진이 받아쓰기를 마치지 못했습니다.');
    await expect(saved).toHaveAttribute('aria-pressed','true');
    await expect(page.getByText('저장 전 첫 줄')).toHaveCount(0);
    await releasePending(page, 'releaseProgress');
    await page.evaluate(() => { window.__REVIEW_TEST__.holdTranscription = false; });
    await page.getByRole('button',{name:'같은 녹음 다시 받아쓰기',exact:true}).click();
    await expect(page.getByRole('alert')).toBeEmpty();
    await expect(page.getByText('첫 번째 자동 전사문',{exact:true})).toBeVisible();
    expect(await readState(page,'transcribeCalls')).toEqual([{recordingId:'captured'},{recordingId:'captured'}]);
    await expect(page.getByText('늦게 도착한 줄')).toHaveCount(0);
    expect(await readState(page,'finishCalls')).toEqual([{sessionId:'microphone-session',save:true}]);
    await finish(page,errors,'saved microphone recording survives engine failure and retries without recording again');
  }
  {
    const {page, errors} = await fixture({firstTranscription:true,inferenceAvailable:true,openRecording:false});
    await page.getByRole('button',{name:'시험 녹음.wav',exact:true}).click();
    await page.evaluate(() => { window.__REVIEW_TEST__.emptyTranscription=true; });
    await page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true}).click();
    await expect(page.getByText('받아쓰기를 마쳤지만 인식된 글이 없습니다.',{exact:true})).toBeVisible();
    await expect(page.getByRole('button',{name:'기기 안에서 받아쓰기',exact:true})).toBeDisabled();
    await expect(page.getByRole('button',{name:'빠른 검수 시작',exact:true})).toBeDisabled();
    await page.reload();
    await page.getByRole('button',{name:'시험 녹음.wav',exact:true}).click();
    await expect(page.getByText('받아쓰기를 마쳤지만 인식된 글이 없습니다.',{exact:true})).toBeVisible();
    await finish(page,errors,'completed empty transcription stays distinct from a recording waiting for its first transcription');
  }
  {
    const {page,errors} = await fixture();
    await startBinary(page);
    await page.evaluate(() => { window.__REVIEW_TEST__.autoOutput = false; });
    await page.getByRole('button',{name:'구간 재생 (Space)',exact:true}).click();
    const slider = page.getByRole('slider',{name:'현재 조각 재생 위치',exact:true});
    await expect(slider).toBeVisible();
    await page.evaluate(() => { window.__REVIEW_TEST__.controlCalls = []; });
    const pollingBeforeDrag = await readState(page,'statusPolls');
    await slider.evaluate(node => {
      node.value = '3200'; node.dispatchEvent(new Event('input',{bubbles:true}));
    });
    await expect.poll(() => slider.inputValue()).toBe('3200');
    await expect.poll(() => page.evaluate(() => window.__REVIEW_TEST__.controlCalls.length)).toBe(0);
    await expect.poll(() => readState(page,'statusPolls')).toBeGreaterThan(pollingBeforeDrag + 1);
    await expect(slider).toHaveValue('3200');
    await slider.evaluate(node => node.dispatchEvent(new Event('change',{bubbles:true})));
    await expect.poll(async () => (await readState(page,'controlCalls')).map(call => call.action)).toEqual([{kind:'seek',at:3200}]);
    await expect.poll(() => readState(page,'output')).toMatchObject({position:3200});
    await slider.evaluate(node => {
      node.dispatchEvent(new PointerEvent('pointerdown',{bubbles:true}));
      node.dispatchEvent(new PointerEvent('pointerup',{bubbles:true}));
      window.__REVIEW_TEST__.output.position = 4000;
    });
    await expect(slider).toHaveValue('4000');
    await page.evaluate(() => {
      window.__REVIEW_TEST__.controlCalls = [];
      window.__REVIEW_TEST__.holdControl = true;
    });
    const toggle = page.locator('.runtime-playback button').first();
    await toggle.click();
    await expect.poll(async () => (await readState(page,'controlCalls')).map(call => call.action)).toEqual([{kind:'pause'}]);
    await toggle.click();
    await page.getByRole('button',{name:'재생 멈추기',exact:true}).click();
    expect((await readState(page,'controlCalls')).map(call => call.action)).toEqual([{kind:'pause'}]);
    await page.evaluate(() => window.__REVIEW_TEST__.releaseControl());
    await expect.poll(async () => (await readState(page,'controlCalls')).map(call => call.action)).toEqual([{kind:'pause'},{kind:'play'},{kind:'stop'}]);
    await expect.poll(() => readState(page,'output')).toMatchObject({state:'paused'});
    await finish(page,errors,'slider commits once and controls remain ordered while an IPC reply is pending');
  }
  {
    const {page, errors} = await fixture({microphone: true});
    const start = page.getByRole('button', {name:'녹음 시작', exact:true});
    const stop = page.getByRole('button', {name:'멈추고 저장', exact:true});
    const cancel = page.getByRole('button', {name:'녹음 취소', exact:true});
    await start.click();
    await expect(stop).toBeDisabled();
    await expect(page.getByText('녹음 중', {exact:true})).toHaveCount(0);
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone = {state:'failed', message:'마이크 접근이 허용되지 않았습니다.'}; });
    await expect(page.getByText('마이크 접근이 허용되지 않았습니다.', {exact:true})).toBeVisible();
    await expect(page.getByText(/마이크 권한과 연결을 확인한 뒤 녹음 시작/)).toBeVisible();

    await start.click();
    await cancel.click();
    await expect(page.getByText('녹음을 취소하는 중입니다.')).toBeVisible();
    await releasePending(page, 'releaseMicFinish');
    await expect(page.getByText('녹음을 취소했습니다.')).toBeVisible();
    await expect(page.getByRole('button', {name:'마이크 녹음.wav'})).toHaveCount(0);

    await start.click();
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone = {state:'recording', session_id:'microphone-session', elapsed_seconds:12}; });
    await expect(page.getByText('녹음 중 00:12', {exact:true})).toBeVisible();
    const liveBadge = page.getByText('녹음 중', {exact:true});
    await expect(liveBadge).toBeVisible();
    const pause = page.getByRole('button',{name:'일시 정지',exact:true});
    await page.evaluate(() => {
      Object.assign(window.__REVIEW_TEST__.microphone,{tenth:4,level:58});
      window.__REVIEW_TEST__.failPause='시험 일시 정지 실패';
    });
    await expect(page.locator('.recording-timer')).toHaveText('00:12.4');
    await expect(page.getByRole('meter')).toHaveAttribute('value','58');
    await pause.click();
    await expect(page.getByText('시험 일시 정지 실패')).toBeVisible();
    await expect(liveBadge).toBeVisible();
    await pause.click();
    await expect(liveBadge).toHaveCount(0);
    await expect(page.getByText('일시 정지 중 00:12')).toBeVisible();
    await expect(page.locator('.recording-timer')).toHaveText('00:12.4');
    await expect(page.getByRole('meter')).toHaveAttribute('value','0');
    await expect(stop).toBeEnabled();
    await captureReview(page,'19-paused');
    await page.getByRole('button',{name:'다시 시작',exact:true}).click();
    await expect(liveBadge).toBeVisible();
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone = {state:'recording', session_id:'microphone-session', elapsed_seconds:7217}; });
    await expect(page.getByText('녹음 중 02:00:17', {exact:true})).toBeVisible();
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone = {state:'interrupted', session_id:'microphone-session', elapsed_seconds:7217, reason:'마이크 연결이 끊겼습니다.'}; });
    await expect(page.getByText(/마이크 연결이 끊겼습니다.*02:00:17.*저장하거나 취소한 뒤 창을 닫을 수 있습니다/)).toBeVisible();
    await expect(liveBadge).toHaveCount(0);
    await page.evaluate(() => { window.__REVIEW_TEST__.failMicSave = true; });
    await stop.click();
    await expect(page.getByText('녹음을 저장하는 중입니다.')).toBeVisible();
    await expect(cancel).toBeDisabled();
    await releasePending(page, 'releaseMicFinish');
    await expect(page.getByRole('alert').filter({hasText:'시험 저장 실패'})).toBeVisible();
    await stop.click();
    await expect(page.getByText('녹음을 저장하는 중입니다.')).toBeVisible();
    await releasePending(page, 'releaseMicFinish');
    await expect(page.getByRole('button', {name:'마이크 녹음.wav'})).toHaveAttribute('aria-pressed','true');

    await start.click();
    await expect(cancel).toBeEnabled();
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone = {state:'limit_reached', session_id:'microphone-session'}; });
    await expect(page.getByText(/WAV 파일의 용량 한도에 도달했습니다/)).toBeVisible();
    await expect(liveBadge).toHaveCount(0);
    await expect(page.locator('.recording-timer')).toHaveCount(0);
    await cancel.click();
    await expect(page.getByText('녹음을 취소하는 중입니다.')).toBeVisible();
    await releasePending(page, 'releaseMicFinish');
    await expect(start).toBeEnabled();
    expect(await page.evaluate(() => window.__REVIEW_TEST__.finishCalls.map(c => c.save))).toEqual([false,true,true,false]);
    await finish(page,errors,'desktop microphone controls, interruption, retry and WAV capacity');
  }
  {
    const {page, errors} = await fixture({microphone: true, quick: true});
    await page.getByRole('button', {name:'녹음 시작', exact:true}).click();
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone = {state:'recording',session_id:'microphone-session',elapsed_seconds:7217}; });
    await expect(page.getByText('녹음 중 02:00:17', {exact:true})).toBeVisible();
    await startQuick(page);
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone = {state:'failed',message:'녹음 파일에 쓰지 못했습니다.'}; });
    await expect(page.getByRole('alert').filter({hasText:'녹음 파일에 쓰지 못했습니다.'})).toBeVisible();
    await expect(page.getByRole('button',{name:'녹음 시작',exact:true})).toHaveCount(0);
    await finish(page,errors,'a recording failure stays visible during quick review');
  }
  {
    const {page, errors} = await fixture({microphone: true});
    await page.getByRole('button', {name:'녹음 시작', exact:true}).click();
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone = {state:'recording', session_id:'microphone-session', elapsed_seconds:12}; });
    const stop = page.getByRole('button', {name:'멈추고 저장', exact:true});
    await expect(stop).toBeEnabled();
    await page.getByRole('button', {name:'이 조각 재생, 편집'}).first().click();
    const draft = page.getByLabel('수정 초안');
    await draft.fill('아직 저장하지 않은 편집');
    await stop.click();
    await expect(page.getByText('녹음을 저장하는 중입니다.')).toBeVisible();
    await releasePending(page, 'releaseMicFinish');
    await expect(page.getByRole('status').filter({hasText:'녹음 보관함에 저장했습니다.'})).toBeVisible();
    await expect(draft).toHaveValue('아직 저장하지 않은 편집');
    await draft.press('Escape');
    await expect(page.getByRole('button', {name:'마이크 녹음.wav'})).toBeVisible();
    await finish(page,errors,'saving a recording leaves the open transcript draft in place');
  }
  {
    const {page, errors} = await fixture({microphone:true});
    await page.getByRole('button',{name:'녹음 시작',exact:true}).click();
    await page.evaluate(() => { window.__REVIEW_TEST__.microphone = {state:'recording',session_id:'microphone-session',elapsed_seconds:12}; });
    await page.getByRole('button',{name:'멈추고 저장',exact:true}).click();
    await expect.poll(async () => (await readState(page,'finishCalls')).length).toBe(1);
    await startBinary(page);
    await expect(page.getByRole('heading',{name:'자동 전사문 검증',exact:true})).toBeVisible();
    await page.keyboard.press('n');
    const notice = page.getByRole('status',{name:'작업 안내',exact:true});
    await expect(notice).toContainText('판정하지 않고 남겼습니다');
    await page.keyboard.press('Escape');
    await expect(page.getByRole('heading',{name:'저장한 글',exact:true})).toBeVisible();
    await releasePending(page, 'releaseMicFinish');
    await expect(page.getByRole('button',{name:'저장한 녹음 열기',exact:true})).toBeEnabled();
    await expect(page.getByRole('button',{name:'시험 녹음.wav',exact:true})).toHaveAttribute('aria-pressed','true');
    await expect(notice).toContainText('판정하지 않고 남겼습니다');
    await finish(page,errors,'closing review before a microphone save completes keeps the selection and review notice');
  }
  {
    const {page, errors} = await fixture();
    await expect(page.getByRole('heading', {name:'마이크 녹음'})).toHaveCount(0);
    const importButton = page.getByRole('button', {name:'음성 파일 가져오기'});
    await page.evaluate(() => { window.__REVIEW_TEST__.failImport = '음성 파일을 읽지 못했습니다.'; });
    await importButton.click();
    await expect(page.getByRole('alert')).toHaveText('음성 파일을 읽지 못했습니다.');
    await expect(page.getByText('첫 번째 자동 전사문',{exact:true})).toBeVisible();
    await importButton.click();
    await expect(importButton).toBeEnabled();
    await page.evaluate(() => { window.__REVIEW_TEST__.nextImport = '선택한 음성.m4a'; });
    await importButton.click();
    await expect(page.getByRole('button', {name:'선택한 음성.m4a'})).toHaveAttribute('aria-pressed','true');
    await expect(page.getByRole('button', {name:'기기 안에서 받아쓰기',exact:true})).toBeDisabled();
    await expect(page.getByText(/새 받아쓰기는 Whisper 엔진이 포함된 데스크톱 설치본/)).toBeVisible();
    await expect(page.getByRole('button', {name:'빠른 검수 시작'})).toBeDisabled();
    await finish(page,errors,'file picker cancellation and successful import with microphone unavailable');
  }
  {
    const { page, errors } = await fixture({ infoSeen:false });
    await expect(page.getByRole('heading', { name:'기기에 남는 음성과 글' })).toBeVisible();
    const save = page.getByRole('button',{ name:'텍스트 파일로 저장',exact:true });
    const copy = page.getByRole('button',{ name:'저장한 글 복사',exact:true });
    const status = page.getByRole('status',{name:'작업 안내'});
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.holdTextFile = true;
      state.nextTextFile = 'cancel';
    });
    await save.click();
    await expect(save).toBeDisabled();
    await expect(copy).toBeDisabled();
    await save.dispatchEvent('click');
    await releasePending(page,'releaseTextFile');
    await expect(status).toHaveText('텍스트 파일 저장을 취소했습니다.');
    expect(await readState(page,'exports')).toBe(1);
    await page.evaluate(() => { window.__REVIEW_TEST__.nextTextFile = 'error'; });
    await save.click();
    const error = page.getByRole('main').getByRole('alert');
    await expect(error).toHaveText('텍스트 파일을 저장하지 못했습니다.');
    await copy.click();
    await expect(status).toHaveText('저장한 글을 복사했습니다.');
    await expect(error).toBeEmpty();
    expect(await readState(page,'exports')).toBe(3);
    await page.getByRole('button',{ name:'안내 닫기',exact:true }).click();
    await page.getByRole('button',{ name:'개인정보와 학습 안내',exact:true }).click();
    await expect(page.getByRole('heading',{ name:'기기에 남는 음성과 글' })).toBeVisible();
    await finish(page,errors,'first-launch information is revisitable and does not gate export');
  }
  {
    const { page, errors } = await fixture({infoSeen:false,microphone:true,openRecording:false});
    const intro = page.getByRole('region',{name:'기기에 남는 음성과 글'});
    await expect(intro.getByRole('listitem')).toHaveCount(3);
    await expect(intro.getByText(/Whisper small 모델이 준비되면/)).toBeVisible();
    await expect(intro.getByText('이 버전은 모델 변경분을 서버에 보내지 않습니다.')).toBeVisible();
    await captureReview(page,'onboarding');
    await intro.getByRole('button',{name:'첫 녹음 시작'}).click();
    await expect(intro).toHaveCount(0);
    await expect.poll(async () => (await readState(page,'microphone')).state).toBe('starting');
    await expect.poll(() => readState(page,'infoSeen')).toBe(true);
    await finish(page,errors,'onboarding opens the native microphone and keeps privacy information accessible');
  }
  {
    const { page, errors } = await fixture({infoSeen:false,openRecording:false,phone:true});
    const intro = page.getByRole('region',{name:'기기에 남는 음성과 글'});
    await expect(intro.getByRole('button',{name:'첫 녹음 시작'})).toHaveCount(0);
    await page.evaluate(() => {window.__REVIEW_TEST__.nextImport = '첫 음성.wav';});
    await intro.getByRole('button',{name:'첫 음성 파일 가져오기'}).tap();
    await expect(page.getByRole('button',{name:'첫 음성.wav',exact:true})).toHaveAttribute('aria-pressed','true');
    await expect(intro).toHaveCount(0);
    await expect.poll(() => readState(page,'infoSeen')).toBe(true);
    await finish(page,errors,'mobile onboarding imports from the file picker without offering an unavailable microphone');
  }
  {
    const { page, errors } = await fixture();
    await startBinary(page);
    await expect(page.locator('textarea')).toHaveCount(0);
    const yes = page.getByRole('button',{ name:'Yes, 그대로 맞음 (1)',exact:true });
    await expect(yes).toBeDisabled(); await page.keyboard.press('1');
    expect(await page.evaluate(() => window.__REVIEW_TEST__.saves)).toBe(0);
    await page.keyboard.press('Space'); await expect(yes).toBeEnabled();
    await page.keyboard.down('1'); await page.keyboard.down('1'); await page.keyboard.up('1');
    await expect(page.getByText('두 번째 자동 전사문',{ exact:true })).toBeVisible();
    await expect(yes).toBeDisabled(); expect(await page.evaluate(() => window.__REVIEW_TEST__.saves)).toBe(1);
    await page.keyboard.press('Space'); await expect(yes).toBeEnabled(); await page.getByRole('button',{ name:'No, 다름',exact:true }).click();
    await expect(page.getByText('세 번째 자동 전사문',{ exact:true })).toBeVisible();
    await page.keyboard.press('Escape');
    const saved = await page.evaluate(() => window.__REVIEW_TEST__.segments);
    expect(saved[0].verified.source).toBe('accepted'); expect(saved[1].verdict).toBe('no'); expect(saved[1].verified).toBeNull(); expect(saved[2].verdict).toBeNull();
    await page.getByRole('button',{ name:'오류와 수정본 교정 목록',exact:true }).click();
    await expect(page.getByRole('region',{name:'자동 전사 원문'})).toContainText('두 번째 자동 전사문');
    await page.getByLabel('수정 초안').fill('사람이 들은 그대로의 수정본');
    await page.getByRole('button',{ name:'초안 저장',exact:true }).click();
    const confirm = page.getByRole('button',{ name:'이대로 교정 확정 (Ctrl/Command+Enter)',exact:true });
    await expect(confirm).toBeDisabled();
    expect((await page.evaluate(() => window.__REVIEW_TEST__.segments))[1].verified).toBeNull();
    await page.evaluate(() => { window.__REVIEW_TEST__.autoOutput = false; });
    await page.getByRole('button',{ name:'구간 재생 (Space)',exact:true }).click();
    const panel = page.locator('.correction-timeline');
    await expect(panel.locator('.timeline-playhead')).toHaveAttribute('data-sample','6400');
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(3200));
    await expect(panel.locator('.timeline-playhead')).toHaveAttribute('data-sample','9600');
    const fraction = await panel.evaluate(node => {
      const box = node.querySelector('canvas').getBoundingClientRect();
      return (node.querySelector('.timeline-playhead').getBoundingClientRect().left - box.left) / box.width;
    });
    expect(fraction).toBeCloseTo(0.5,3);
    await expect(panel.locator('.active-token')).toHaveText('사람이 들은 그대로의 수정본');
    await expect(confirm).toBeDisabled();
    await page.evaluate(() => { window.__REVIEW_TEST__.autoOutput = true; });
    await expect(confirm).toBeEnabled();
    await page.keyboard.press('Control+Enter'); await expect(page.getByText('이 목록에 남은 조각이 없습니다. 나가서 저장한 글을 사용할 수 있습니다.')).toBeVisible();
    expect((await page.evaluate(() => window.__REVIEW_TEST__.segments))[1].verified.source).toBe('corrected');
    await finish(page,errors,'explicit Yes/No, held-key guard, separate draft and exact-revision correction confirmation');
  }
  {
    const { page, errors } = await fixture();
    await startBinary(page);
    const yes = page.getByRole('button',{ name:'Yes, 그대로 맞음 (1)',exact:true });
    await page.keyboard.press('Space'); await expect(yes).toBeEnabled();
    await page.evaluate(() => { window.__REVIEW_TEST__.failNextSave = true; }); await yes.click();
    await expect(page.getByRole('alert')).toHaveText('시험 저장 실패');
    await expect(page.getByText('첫 번째 자동 전사문',{exact:true})).toBeVisible();
    await page.keyboard.press('Space'); await expect(yes).toBeEnabled();
    await page.evaluate(() => { window.__REVIEW_TEST__.holdNextSave = true; }); await yes.click();
    await page.keyboard.press('Escape');
    await expect(page.getByRole('region',{name:'저장한 글',exact:true})).toHaveAttribute('aria-busy','true');
    await expect(page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true})).toBeDisabled();
    await releasePending(page,'releaseReviewSave');
    await expect.poll(() => page.evaluate(() => window.__REVIEW_TEST__.saves)).toBe(1);
    await expect(page.getByRole('heading',{name:'녹음 보관함'})).toBeVisible();
    await startBinary(page);
    await expect(page.getByText('두 번째 자동 전사문',{exact:true})).toBeVisible();
    await expect(yes).toBeDisabled();
    await finish(page,errors,'failed write stays on frame; late success persists without reopening the exited pass');
  }
  {
    const {page,errors} = await fixture({quick:true});
    const edit = page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true});
    const draft = page.getByLabel('수정 초안');
    const saved = page.getByRole('region',{name:'저장한 글',exact:true});
    const reload = page.getByRole('button',{name:'수정본 새로 불러오기',exact:true});
    const open = page.getByRole('button',{name:'시험 녹음.wav',exact:true});
    const importAudio = page.getByRole('button',{name:'음성 파일 가져오기',exact:true});
    for (const fail of [true,false]) {
      await edit.click();
      await expect(draft).toHaveValue('첫 번째 최신전사문');
      await draft.fill('저장한 새 초안');
      await page.evaluate(fail => {
        const state = window.__REVIEW_TEST__;
        state.holdNextSave = true;
        state.failNextSave = fail;
      },fail);
      await page.getByRole('button',{name:'초안 저장',exact:true}).click();
      await page.keyboard.press('Escape');
      await expect(saved).toHaveAttribute('aria-busy','true');
      await expect(saved).toContainText('검수 내용을 저장하고 있습니다.');
      await expect(open).toHaveAttribute('aria-description','검수 내용 저장 중');
      for (const button of [edit,open,reload,
        page.getByRole('button',{name:'빠른 검수 시작',exact:true}),
        page.getByRole('button',{name:'저장한 글 복사',exact:true}),
        page.getByRole('button',{name:'텍스트 파일로 저장',exact:true}),
        page.getByRole('button',{name:'이 조각 재생, 편집',exact:true}).first(),
      ]) await expect(button).toBeDisabled();
      await expect(importAudio).toBeEnabled();
      if (fail) {
        await importAudio.click();
        await expect(importAudio).toBeEnabled();
        await expect(open).toHaveAttribute('aria-pressed','true');
        await expect(edit).toBeDisabled();
      }
      expect((await readState(page,'segments'))[0].text).toBe('첫 번째 최신전사문');
      await releasePending(page,'releaseReviewSave');
      await expect(saved).toHaveAttribute('aria-busy','false');
      await expect(open).toBeEnabled();
      await expect(reload).toBeEnabled();
      await expect(edit).toBeEnabled();
      if (fail) {
        await expect(page.getByRole('main').getByRole('alert')).toContainText('시험 저장 실패');
        await expect(open).toHaveAttribute('aria-description','검수 내용 저장 실패');
        await expect(open).toContainText('검수 내용 저장 실패');
      } else {
        await expect(open).not.toContainText('검수 내용 저장 실패');
      }
    }
    await edit.click();
    await expect(draft).toHaveValue('저장한 새 초안');
    await expect(page.getByRole('button',{name:/이대로 교정 확정/})).toBeDisabled();
    expect((await readState(page,'segments'))[0].verified).toBeNull();
    expect(await readState(page,'saves')).toBe(1);
    await finish(page,errors,'exiting a draft write waits for its result before reloading, exporting or reviewing the same recording');
  }
  {
    const { page, errors } = await fixture({ invalidFirst:true });
    await startBinary(page);
    await page.keyboard.press('Space');
    await expect(page.getByRole('alert')).toHaveText('재생 구간이 비었습니다');
    await page.keyboard.press('n');
    await expect(page.getByText('두 번째 자동 전사문',{exact:true})).toBeVisible();
    const yes = page.getByRole('button',{ name:'Yes, 그대로 맞음 (1)',exact:true });
    await page.keyboard.press('Space'); await expect(yes).toBeEnabled(); await page.keyboard.press('1');
    const saved = await page.evaluate(() => window.__REVIEW_TEST__.segments);
    expect(saved[0].verdict).toBeNull(); expect(saved[0].verified).toBeNull(); expect(saved[1].verified.source).toBe('accepted');
    await page.keyboard.press('Escape');
    await page.getByRole('button',{ name:'텍스트 파일로 저장',exact:true }).click();
    expect(await page.evaluate(() => window.__REVIEW_TEST__.exports)).toBe(1);
    await finish(page,errors,'invalid first audio can be skipped by keyboard without a verdict and later audio remains reachable');
  }
  {
    const { page, errors } = await fixture();
    await startBinary(page);
    await page.keyboard.press('Space');
    await expect(page.getByRole('button',{name:'No, 다름',exact:true})).toBeEnabled();
    await page.getByRole('button',{ name:'No, 다름',exact:true }).click(); await page.keyboard.press('Escape');
    await page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true}).click();
    const confirm=page.getByRole('button',{name:'이대로 교정 확정 (Ctrl/Command+Enter)',exact:true});
    await page.getByRole('button',{name:'구간 재생 (Space)',exact:true}).click();
    await expect(confirm).toBeDisabled();
    await page.getByLabel('수정 초안').fill('한 번 듣고 고친 말 그대로');
    await expect(confirm).toBeEnabled();
    await confirm.click();
    await expect(page.getByText('이 목록에 남은 조각이 없습니다. 나가서 저장한 글을 사용할 수 있습니다.')).toBeVisible();
    const saved=await page.evaluate(() => window.__REVIEW_TEST__.segments.find(s=>s.id==='s1'));
    expect(saved.text).toBe('한 번 듣고 고친 말 그대로'); expect(saved.verified.source).toBe('corrected'); expect(saved.verified.revision).toBe(saved.revision);
    await page.keyboard.press('Escape'); await expect(page.getByRole('heading',{name:'녹음 보관함'})).toBeVisible();
    await finish(page,errors,'one completed playback permits an atomic edited-text confirmation and completed pass exits with Escape');
  }
  {
    const { page, errors } = await fixture();
    await startBinary(page);
    await page.keyboard.press('Space');
    await page.getByRole('button',{name:'No, 다름',exact:true}).click();
    await expect(page.getByText('두 번째 자동 전사문',{exact:true})).toBeVisible();
    await page.keyboard.press('Escape');
    await page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true}).click();
    const draft = page.getByLabel('수정 초안');
    const save = page.getByRole('button',{name:'초안 저장',exact:true});
    const confirm = page.getByRole('button',{name:'이대로 교정 확정 (Ctrl/Command+Enter)',exact:true});
    const limit = '가'.repeat(10922) + 'ab';
    expect(new TextEncoder().encode(limit).length).toBe(32768);
    await expect(save).toBeDisabled();
    await draft.fill(limit);
    await expect(save).toBeEnabled();
    await expect(confirm).toBeDisabled();
    await page.getByRole('button',{name:'구간 재생 (Space)',exact:true}).click();
    await expect(confirm).toBeEnabled();
    const before = await readState(page,'reviewCalls');
    for (const input of [' \t\u3000',limit+'c','a'.repeat(32769)]) {
      await draft.fill(input);
      await expect(draft).toHaveValue(input);
      await expect(draft).toHaveAttribute('aria-invalid','true');
      await expect(page.locator('#draft-feedback')).toContainText('32,768바이트');
      await expect(save).toBeDisabled();
      await expect(confirm).toBeDisabled();
      await draft.press('Control+Enter');
      await draft.press('Meta+Enter');
      await expect(draft).toHaveValue(input);
      await page.locator('#draft-feedback').click();
      await page.keyboard.press('Control+Enter');
      expect(await readState(page,'reviewCalls')).toBe(before);
    }
    await draft.fill(limit);
    await expect(draft).toHaveAttribute('aria-invalid','false');
    await expect(confirm).toBeEnabled();
    await draft.press('Control+Enter');
    await expect.poll(() => readState(page,'reviewCalls')).toBe(before+1);
    await expect.poll(async () => (await readState(page,'segments'))[0].verified?.text).toBe(limit);
    await finish(page,errors,'draft controls and shortcuts enforce the UTF-8 byte limit without truncating the draft');
  }
  {
    const { page,errors }=await fixture();
    await startBinary(page);
    await page.keyboard.press('Space'); await expect(page.getByRole('button',{name:'No, 다름',exact:true})).toBeEnabled();
    await page.getByRole('button',{ name:'No, 다름',exact:true }).click(); await page.keyboard.press('Escape');
    await page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true}).click();
    const confirm=page.getByRole('button',{name:'이대로 교정 확정 (Ctrl/Command+Enter)',exact:true});
    await page.getByRole('button',{name:'구간 재생 (Space)',exact:true}).click();
    await expect(page.getByText('이 수정본의 음성을 끝까지 들었습니다.',{exact:true})).toBeVisible();
    await expect(confirm).toBeDisabled();
    await page.keyboard.press('1'); await page.keyboard.press('Control+Enter');
    expect(await page.evaluate(()=>window.__REVIEW_TEST__.segments.find(s=>s.id==='s1').verified)).toBeNull();
    await page.getByLabel('수정 초안').fill('  첫 번째 자동 전사문  ');
    await expect(confirm).toBeDisabled();
    await page.getByRole('button',{name:'처음 판정 취소하고 다시 검수',exact:true}).click();
    await expect(page.getByRole('heading',{name:'자동 전사문 검증',exact:true})).toBeVisible();
    const reset=await page.evaluate(()=>window.__REVIEW_TEST__.segments.find(s=>s.id==='s1'));
    expect(reset.verdict).toBeNull(); expect(reset.verified).toBeNull(); expect(reset.needs_correction).toBe(false);
    const yes=page.getByRole('button',{name:'Yes, 그대로 맞음 (1)',exact:true});
    await expect(yes).toBeDisabled(); await page.keyboard.press('Space'); await expect(yes).toBeEnabled(); await page.keyboard.press('1');
    await expect.poll(()=>page.evaluate(()=>window.__REVIEW_TEST__.segments.find(s=>s.id==='s1').verified?.source)).toBe('accepted');
    await finish(page,errors,'unchanged or whitespace-only No cannot confirm; explicit reset requires a new binary playback and Yes');
  }
  for (const {phone,readOnly} of [{phone:false,readOnly:false},{phone:true,readOnly:false},{phone:true,readOnly:true}]) {
    const { page, errors } = await fixture({ quick:true, overlap:true, phone, readOnly });
    await expect(page.locator('.segments .line-time')).toHaveText([
      '화자 A · 0:00.000 ~ 0:01.500','화자 B · 0:00.500 ~ 0:02.000','화자 미확정 · 0:01.000 ~ 0:02.500',
    ]);
    if (readOnly) await page.getByRole('button',{name:'전사 듣기',exact:true}).tap();
    else await startQuick(page);
    await seekAndPause(page,1.5);
    await expect(page.locator('.scan-timeline .timeline-speaker')).toHaveText(['화자 A','화자 B','화자 미확정']);
    expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(phone ? 390 : 1280);
    await captureReview(page,readOnly ? 'speakers-phone' : phone ? 'speakers-mobile' : 'speakers-listen');
    if (readOnly) {
      await expect(page.getByRole('button',{name:/^오류 표시/})).toHaveCount(0);
      await finish(page,errors,'휴대폰에서는 겹친 세 화자의 전사를 나눠 읽기만 한다');
      continue;
    }
    await page.getByRole('button',{name:phone ? '오류 표시' : '오류 표시 (Space)',exact:true}).click();
    await expect(page.locator('.candidate-timeline .timeline-speaker')).toHaveText(['화자 A','화자 B','화자 미확정']);
    const targets = page.getByRole('group',{name:'오류를 표시할 화자',exact:true});
    if (phone) {
      await expect(targets).toHaveCount(0);
      await page.getByRole('button',{name:'이어듣기',exact:true}).click();
      expect(await readState(page,'markCalls')).toEqual([]);
      await finish(page,errors,'좁은 화면에서는 겹친 세 화자의 전사를 나눠 읽고 화자별 오류 선택은 보이지 않는다');
      continue;
    }
    await expect(targets.getByRole('button')).toHaveCount(4);
    await expect(targets.getByRole('button',{name:/^모든 화자/})).toHaveAttribute('aria-pressed','true');
    const select = async (name, key) => {
      await page.keyboard.press(key);
      await expect(targets.getByRole('button',{name})).toHaveAttribute('aria-pressed','true');
    };
    const target = page.locator('.candidate-timeline .timeline-target');
    await expect(target).toHaveText('모든 화자 · 좁히는 구간');
    await select(/^화자 B/,'2');
    await expect(target).toHaveText('화자 B · 좁히는 구간');
    await page.keyboard.press('ArrowRight');
    await expect(bar(page,'candidate',12000,24000)).toBeVisible();
    await select(/^화자 A/,'1');
    await expect(target).toHaveText('화자 A · 좁히는 구간');
    await expect(bar(page,'candidate',0,12000)).toBeVisible();
    await expect(bar(page,'retained',12000,24000)).toHaveAttribute('aria-label','화자 B의 보관한 오류 0:00.750 ~ 0:01.500');
    await page.keyboard.press('ArrowLeft');
    await captureReview(page,'speakers-narrow');
    await page.evaluate(() => { window.__REVIEW_TEST__.failMarkSpeaker = 'A'; });
    await page.keyboard.press('Escape');
    await expect(page.getByRole('alert')).toHaveText('시험 화자 오류 저장 실패');
    expect(await readState(page,'markCalls')).toHaveLength(1);
    expect(await readState(page,'marks')).toEqual([]);
    expect((await readState(page,'segments')).map(s=>Boolean(s.error_marked_text))).toEqual([false,false,false]);
    await expect(page.locator('.correction-marks li')).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(page.locator('.correction-marks li')).toHaveText([
      '화자 B · 0:00.750 ~ 0:01.500','화자 A · 0:00.000 ~ 0:00.750',
    ]);
    const speakerCalls = await readState(page,'markCalls');
    expect(speakerCalls).toHaveLength(2);
    expect(speakerCalls[0]).toEqual(speakerCalls[1]);
    expect(speakerCalls.map(({speaker,ranges,others})=>[{speaker,ranges},...others])[1]).toEqual([
      {speaker:{named:'B'},ranges:[{start:12000,end:24000}]},
      {speaker:{named:'A'},ranges:[{start:0,end:12000}]},
    ]);
    expect((await readState(page,'marks')).map(({speaker,range})=>({speaker,range}))).toEqual([
      {speaker:{named:'B'},range:{start:12000,end:24000}},
      {speaker:{named:'A'},range:{start:0,end:12000}},
    ]);
    expect((await readState(page,'segments')).map(s=>Boolean(s.error_marked_text))).toEqual([true,true,false]);
    await page.getByRole('button',{name:'교정 목록 열기',exact:true}).click();
    await expect(page.locator('.correction-choices small')).toHaveText([
      '1번 · 화자 A · 0:00.000 ~ 0:01.500','2번 · 화자 B · 0:00.500 ~ 0:02.000',
    ]);
    await expect(page.getByRole('group',{name:'화자 A · 교정할 전사',exact:true})).toContainText('첫 번째 최신전사문');
    await expect(page.getByLabel('화자 A의 저장한 오류 구간',{exact:true}).locator('.timeline-bar')).toHaveCount(1);
    await expect(page.getByText('표시한 오류 구간 0:00.000 ~ 0:00.750',{exact:true})).toBeVisible();
    await finish(page,errors,'겹친 세 화자 가운데 고른 두 화자의 오류를 한 요청으로 저장하고, 실패하면 하나도 남기지 않은 뒤 같은 요청으로 다시 저장해 교정한다');
  }
  {
    const { page, errors } = await fixture({ quick:true, branch:true });
    await startQuick(page);
    await seekAndPause(page,1.6);
    const context = page.locator('.transcript-context');
    await expect(context.getByText('첫 번째 최신전사문',{exact:true})).toBeVisible();
    await expect(context.getByText('0:00.000 ~ 0:01.500',{exact:true})).toBeVisible();
    await expect(page.locator('.scan-timeline .active-token')).toHaveText('자동 전사문');
    await expect(page.locator('.scan-timeline .timeline-playhead')).toHaveAttribute('data-sample','25600');
    await expect(page.locator('.scan-timeline .timeline-line')).toHaveCount(2);
    await expect(page.locator('.scan-timeline .timeline-tick').nth(1)).toHaveText('0:03.200');
    const scanTop = (await page.locator('.scan-timeline').boundingBox()).y;
    await expect(page.getByRole('heading',{name:'교정 대기',exact:true})).toBeVisible();
    await captureReview(page,'listen');
    await seekAndPause(page,2.25);
    const flag = page.getByRole('button',{name:'오류 표시 (Space)',exact:true});
    await flag.focus();
    await page.keyboard.down('Space'); await page.keyboard.down('Space'); await page.keyboard.up('Space');
    const timeline = page.locator('.sample-timeline');
    await expect(timeline).toHaveAttribute('data-start','4000');
    await expect(timeline).toHaveAttribute('data-end','36000');
    await expect(bar(page,'candidate',4000,20000)).toBeVisible();
    const fallback = timeline.locator('.line-time');
    await expect(fallback).toHaveText('첫 번째 최신전사문');
    await expect(fallback).toHaveAttribute('data-start','0');
    const timed = timeline.locator('.token-time');
    await expect(timed).toHaveCount(2);
    await expect(timed.filter({hasText:'두 번째'})).toHaveAttribute('data-start','20000');
    await expect(timed.filter({hasText:'자동 전사문'})).toHaveAttribute('data-start','22400');
    for (const width of [1280, 560]) {
      await page.setViewportSize({width,height:900});
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
      const coordinates = await timeline.evaluate(node => {
        const area = node.getBoundingClientRect();
        const box = selector => node.querySelector(selector).getBoundingClientRect();
        return [
          (box('.token-time[data-start="20000"]').left-area.left)/area.width,
          (box('.token-time[data-start="22400"]').left-area.left)/area.width,
          (box('.timeline-bar.candidate').right-area.left)/area.width,
          box('canvas').width/area.width,
        ];
      });
      [0.5,0.575,0.5,1].forEach((expected,i) => expect(coordinates[i]).toBeCloseTo(expected,3));
    }
    await page.setViewportSize({width:1280,height:900});
    await expect(page.locator('.timeline-context').getByText('두 번째 자동 전사문')).toBeVisible();

    const canvas = timeline.getByRole('img',{name:/원본 음성 스펙트로그램/});
    await expect.poll(() => canvas.evaluate(node => {
      const context = node.getContext('2d');
      const pixel = (time, lowToHighBin) => context.getImageData(Math.floor(node.width*time),node.height-1-lowToHighBin,1,1).data[0];
      return [pixel(0.2,128), pixel(0.55,128)>200, pixel(0.55,32)];
    })).toEqual([18,true,18]);
    await captureReview(page,'narrow');
    await page.getByRole('button',{name:'뒤 절반 듣기',exact:true}).click();
    await expect.poll(async () => (await readState(page,'playCalls')).at(-1)).toEqual({start:20000,end:36000});
    await seekAndPause(page,0.125);
    await expect(timeline.locator('.timeline-playhead')).toHaveAttribute('data-sample','22000');
    await expect(page.locator('audio,video')).toHaveCount(0);
    expect((await readState(page,'output')).position).toBe(22000);

    const chooseRight = page.getByRole('button',{name:'뒤 절반 선택 (→)',exact:true});
    await chooseRight.click();
    await expect(bar(page,'candidate',20000,36000)).toBeVisible();
    expect(await clipRanges(page,'locked')).toEqual([]);
    await chooseRight.focus();
    await page.keyboard.down('Enter'); await page.keyboard.down('Enter'); await page.keyboard.up('Enter');
    await expect(bar(page,'locked',20000,36000)).toBeVisible();
    await expect(bar(page,'candidate',20000,28000)).toBeVisible();
    await page.keyboard.press('Enter');
    await expect(bar(page,'locked',20000,28000)).toBeVisible();
    await expect(bar(page,'candidate',20000,24000)).toBeVisible();
    await page.keyboard.press('ArrowUp'); await page.keyboard.press('ArrowUp');
    expect(await clipRanges(page,'retained')).toEqual([[20000,24000]]);
    expect(await clipRanges(page,'locked')).toEqual([[20000,36000],[20000,28000]]);
    await expect(bar(page,'candidate',4000,20000)).toBeVisible();
    await page.keyboard.press('Enter');
    await expect(bar(page,'candidate',4000,12000)).toBeVisible();
    expect(await readState(page,'markCalls')).toEqual([]);
    expect(await readState(page,'endedCalls')).toBe(0);
    expect(await readState(page,'reviewPlaybackCalls')).toBe(0);

    await page.evaluate(() => { window.__REVIEW_TEST__.lostMarkReply = true; });
    await page.keyboard.down('Escape'); await page.keyboard.down('Escape'); await page.keyboard.up('Escape');
    await expect(page.getByRole('alert')).toHaveText('시험 응답 유실');
    expect(await readState(page,'markCalls')).toHaveLength(1);
    await expect(chooseRight).toBeDisabled();
    expect(await clipRanges(page,'retained')).toEqual([[20000,24000]]);
    await expect(bar(page,'candidate',4000,12000)).toBeVisible();
    await page.keyboard.press('Escape');
    await expect.poll(async () => (await readState(page,'playCalls')).at(-1)?.start).toBe(36000);
    const attempts = await readState(page,'markCalls');
    expect(attempts).toHaveLength(2); expect(attempts[0]).toEqual(attempts[1]);
    expect(attempts[0].ranges).toEqual([{start:20000,end:24000},{start:4000,end:12000}]);
    expect(await readState(page,'marks')).toHaveLength(2);
    const marked = await readState(page,'segments');
    expect(marked.map(s => [s.error_marked_text,s.verified,s.verdict])).toEqual([['첫 번째 최신전사문',null,null],['두 번째 자동 전사문',null,null],[undefined,null,null]]);

    const queue = page.getByRole('complementary',{name:'교정 대기'});
    await expect(queue.getByRole('listitem')).toHaveCount(2);
    await expect(page.locator('.scan-timeline .timeline-bar.retained')).toHaveCount(2);
    expect((await page.locator('.scan-timeline').boundingBox()).y).toBeCloseTo(scanTop, 0);
    const openQueue = queue.getByRole('button',{name:'교정 목록 열기'});
    await expect(openQueue).toBeEnabled();
    await captureReview(page,'pending');
    await openQueue.focus();
    await page.keyboard.press('Enter');
    await expect(page.getByRole('heading',{name:'수정본 그대로 확인',exact:true})).toBeVisible();
    const correction = page.locator('.correction-timeline');
    const target = correction.getByRole('group',{name:'교정할 전사',exact:true});
    const other = correction.getByRole('group',{name:'같은 시간대의 전사',exact:true});
    await expect(correction).toHaveAttribute('data-start','0');
    await expect(correction).toHaveAttribute('data-end','24000');
    await expect(correction.locator('.retained')).toHaveCount(2);
    await expect(target.locator('.line-time')).toHaveText('첫 번째 최신전사문');
    await expect(target.locator('.token-time')).toHaveCount(0);
    await expect(other.locator('.token-time')).toHaveText(['두 번째','자동 전사문']);
    const lastWordWidth = await correction.evaluate(node => {
      const width = node.style.width;
      try {
        node.style.width = '72px';
        return node.querySelector('.token-time[data-start="22400"]').getBoundingClientRect().width;
      } finally {
        node.style.width = width;
      }
    });
    expect(lastWordWidth).toBeCloseTo(72 * (24000-22400) / 24000,1);
    await expect(page.getByRole('region',{name:'자동 전사 원문'})).toHaveText(/첫 번째 자동 전사문/);
    await expect(page.getByLabel('수정 초안')).toHaveValue('첫 번째 최신전사문');
    await captureReview(page,'correction-ready');
    await page.keyboard.press('Escape');
    await expect(page.getByRole('heading',{name:'표시한 오류 구간',exact:true})).toBeVisible();
    await page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true}).click();
    await expect(page.getByText('표시한 오류 구간 0:00.250 ~ 0:00.750, 0:01.250 ~ 0:01.500',{exact:true})).toBeVisible();
    const confirm = page.getByRole('button',{name:'이대로 교정 확정 (Ctrl/Command+Enter)',exact:true});
    await page.evaluate(() => { window.__REVIEW_TEST__.autoOutput = false; });
    await page.getByRole('button',{name:'구간 재생 (Space)',exact:true}).click();
    await expect(page.locator('audio[aria-label="현재 조각의 음성"]')).toHaveCount(0);
    await expect(page.getByText('이 수정본의 음성을 끝까지 들었습니다.',{exact:true})).toHaveCount(0);
    await expect(confirm).toBeDisabled();
    await expect.poll(async () => (await readState(page,'output')).state).toBe('playing');
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(20800));
    await expect(correction.locator('.timeline-playhead')).toHaveAttribute('data-sample','20800');
    await expect(target.locator('.active-token')).toHaveText('첫 번째 최신전사문');
    await expect(other.locator('.active-token')).toHaveText('두 번째');
    const aligned = await correction.evaluate(node => {
      const left = selector => node.querySelector(selector).getBoundingClientRect().left;
      const box = node.querySelector('canvas').getBoundingClientRect();
      return [
        (left('.timeline-playhead') - box.left) / box.width,
        left('.token-time.active-token') - left('.retained[data-start="20000"]'),
      ];
    });
    expect(aligned[0]).toBeCloseTo(20800/24000,3);
    expect(aligned[1]).toBeCloseTo(0,1);
    await expect(confirm).toBeDisabled();
    const checkRightEdge = async sample => {
      await expect(correction.locator('.timeline-playhead')).toHaveAttribute('data-sample',String(sample));
      const position = await correction.evaluate(node => {
        const head = node.querySelector('.timeline-playhead').getBoundingClientRect();
        return [head.width, node.getBoundingClientRect().right - head.right];
      });
      expect(position[0]).toBeGreaterThan(0);
      expect(position[1]).toBeCloseTo(0,1);
    };
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(3199));
    await checkRightEdge(23999);
    await expect(correction.locator('.active-token')).toHaveCount(2);
    await expect(confirm).toBeDisabled();
    await page.evaluate(() => {
      window.__REVIEW_TEST__.advanceOutput(1);
      window.__REVIEW_TEST__.autoOutput = true;
    });
    await expect(page.getByText('이 수정본의 음성을 끝까지 들었습니다.',{exact:true})).toBeVisible();
    await expect(correction.locator('.active-token')).toHaveCount(0);
    await checkRightEdge(24000);
    await expect(confirm).toBeDisabled();
    await page.getByLabel('수정 초안').fill('  첫 번째 최신전사문  ');
    await expect(confirm).toBeDisabled();
    await page.keyboard.press('Control+Enter');
    expect(await readState(page,'reviewCalls')).toBe(0);
    await page.getByRole('button',{name:'초안 저장',exact:true}).click();
    await expect.poll(() => readState(page,'saves')).toBe(1);
    await page.keyboard.press('Escape');
    await page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true}).click();
    await page.getByRole('button',{name:'구간 재생 (Space)',exact:true}).click();
    await expect(page.getByText('이 수정본의 음성을 끝까지 들었습니다.',{exact:true})).toBeVisible();
    await expect(confirm).toBeDisabled();
    await page.keyboard.press('Control+Enter');
    expect(await readState(page,'reviewCalls')).toBe(1);
    await page.getByLabel('수정 초안').fill('첫 번째 최신 전사문');
    await captureReview(page,'correction-edit');
    await expect(confirm).toBeEnabled(); await confirm.click();
    await expect.poll(async () => (await readState(page,'segments'))[0].verified?.text).toBe('첫 번째 최신 전사문');
    await expect(page.getByRole('region',{name:'자동 전사 원문'})).toContainText('두 번째 자동 전사문');
    await expect(target.locator('.token-time')).toHaveText(['두 번째','자동 전사문']);
    await expect(other.locator('.line-time')).toHaveText('첫 번째 최신 전사문');
    await expect(correction.locator('.timeline-playhead')).toHaveCount(0);
    await expect(page.getByText('표시한 오류 구간 0:01.250 ~ 0:01.500',{exact:true})).toBeVisible();
    await expect(confirm).toBeDisabled();
    await expect(page.getByText('교정을 확정했습니다.',{exact:true})).toBeVisible();
    await expect(page.getByRole('complementary',{name:'교정할 조각'}).getByRole('listitem')).toHaveCount(1);
    await captureReview(page,'correction-next');
    await page.getByRole('button',{name:'이 조각의 오류 판정 해제',exact:true}).click();
    await expect(page.getByText(/이 목록에 남은 조각이 없습니다/)).toBeVisible();
    const dismissed = (await readState(page,'segments'))[1];
    expect(dismissed.error_marked_text).toBeUndefined();
    expect(dismissed.text).toBe('두 번째 자동 전사문');
    expect(dismissed.verified).toBeNull();
    expect(await readState(page,'marks')).toHaveLength(2);
    await finish(page,errors,'PCM time axis, keyboard selection of 0–1 and 4, retained ancestors, idempotent batch and separate full correction');
  }
  {
    const {page, errors} = await fixture({quick:true,branch:true,openRecording:false});
    await page.evaluate(async () => {
      window.__REVIEW_TEST__.autoOutput = false;
      await window.__TAURI__.core.invoke('save_error_marks',{batch:{
        id:'overlap',recording_id:'r',recording_revision:1,ranges:[{start:20000,end:24000}],
      }});
    });
    await page.getByRole('button',{name:'시험 녹음.wav',exact:true}).click();
    await page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true}).click();
    const list = page.getByRole('complementary',{name:'교정할 조각',exact:true});
    const first = list.getByRole('button',{name:/첫 번째 최신전사문/});
    const second = list.getByRole('button',{name:/두 번째 자동 전사문/});
    const draft = page.getByLabel('수정 초안');
    const panel = page.locator('.correction-timeline');
    const play = page.getByRole('button',{name:'구간 재생 (Space)',exact:true});
    const confirm = page.getByRole('button',{name:/이대로 교정 확정/});
    await expect(first).toBeDisabled();
    await draft.fill('작성 중인 글');
    await expect(second).toBeDisabled();
    await draft.fill('첫 번째 최신전사문');
    await play.click();
    await expect.poll(async () => (await readState(page,'output')).state).toBe('playing');
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(24000));
    await expect(panel.locator('.timeline-playhead')).toHaveAttribute('data-sample','24000');
    await second.press('Space');
    await expect(panel).toHaveAttribute('data-start','20000');
    await expect(panel.locator('.timeline-playhead')).toHaveCount(0);
    await expect(draft).toHaveValue('두 번째 자동 전사문');
    await expect(first).toBeEnabled();
    await expect(second).toBeDisabled();
    expect(await readState(page,'reviewPlaybackCalls')).toBe(1);
    await draft.fill('두 번째 수정한 말');
    await expect(confirm).toBeDisabled();
    await play.click();
    await expect.poll(async () => (await readState(page,'output')).state).toBe('playing');
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(32800));
    await expect(confirm).toBeEnabled();
    await confirm.click();
    await expect(draft).toHaveValue('첫 번째 최신전사문');
    await expect(panel).toHaveAttribute('data-start','0');
    await expect(list.getByRole('listitem')).toHaveCount(1);
    await expect(confirm).toBeDisabled();
    const lines = await readState(page,'segments');
    expect(lines[0].verified).toBeNull();
    expect(lines[1].verified.text).toBe('두 번째 수정한 말');
    await finish(page,errors,'select an overlapping correction without losing a pending draft or reusing playback');
  }
  {
    const {page,errors} = await fixture({quick:true});
    await page.evaluate(()=>window.__REVIEW_TEST__.autoOutput=false);
    await startQuick(page);
    await expect.poll(()=>readState(page,'speeds')).toEqual(['1']);
    for (const speed of ['1.2','1.5']) {
      await page.evaluate(()=>window.__REVIEW_TEST__.advanceOutput(1600));
      const cursor = (await readState(page,'output')).position;
      await expect(page.locator('.timeline-playhead')).toHaveAttribute('data-sample',String(cursor));
      const choose = page.getByRole('button',{name:speed+'배속',exact:true});
      await choose.click();
      await expect(choose).toHaveAttribute('aria-pressed','true');
      await expect.poll(async()=>(await readState(page,'speeds')).at(-1)).toBe(speed);
      await expect.poll(async()=>(await readState(page,'playCalls')).at(-1).start).toBe(cursor);
    }
    await captureReview(page,'21-faster');
    expect(await readState(page,'reviewPlaybackCalls')).toBe(0);
    expect(await readState(page,'reviewCalls')).toBe(0);
    await finish(page,errors,'빠른 검수의 속도 변경은 원래 위치에서 미리듣기만 다시 시작');
  }
  {
    const { page, errors } = await fixture({ quick:true, long:true });
    await startQuick(page);
    await expect.poll(async () => (await readState(page,'playCalls')).length).toBe(1);
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.advanceOutput(state.outputRange.end-state.output.position);
    });
    await expect.poll(async () => (await readState(page,'playCalls')).at(-1)).toEqual({start:480000,end:512000});
    await seekAndPause(page,0.2);
    await page.keyboard.press('Space');
    await expect(page.locator('.sample-timeline')).toHaveAttribute('data-start','457600');
    await expect(page.locator('.timeline-line .line-time')).toHaveText('세 번째 자동 전사문');
    await page.evaluate(() => { window.__REVIEW_TEST__.holdNextPlayback = true; });
    await page.getByRole('button',{name:'앞 절반 듣기',exact:true}).click();
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releasePlayback)).toBe('function');
    const pendingRange = (await readState(page,'playCalls')).at(-1);
    const staleSession = (await readState(page,'output')).session;
    await page.keyboard.press('Backspace');
    expect((await readState(page,'playCalls')).at(-1)).toEqual(pendingRange);
    await page.evaluate(() => window.__REVIEW_TEST__.releasePlayback());
    await expect.poll(() => readState(page,'delayedPlaybackReturned')).toBe(true);
    await expect.poll(async () => (await readState(page,'controlCalls')).some(call =>
      call.session === staleSession && call.action.kind === 'stop')).toBe(true);
    await expect.poll(async () => (await readState(page,'playCalls')).at(-1)?.start).toBe(483200);
    await seekAndPause(page,0.25);
    await page.keyboard.press('Space');
    await expect(bar(page,'candidate',483200,487200)).toBeVisible();
    await expect(page.getByText(/현재 범위가 마지막 후보입니다/)).toBeVisible();
    expect(await readState(page,'markCalls')).toEqual([]);
    await page.keyboard.press('Enter');
    await expect(bar(page,'locked',483200,487200)).toBeVisible();
    expect(await readState(page,'markCalls')).toEqual([]);
    await page.keyboard.press('Escape');
    await expect.poll(async () => (await readState(page,'playCalls')).at(-1)?.start).toBe(487200);
    expect((await readState(page,'markCalls'))[0].ranges).toEqual([{start:483200,end:487200}]);
    await seekAndPause(page,0.2);
    await page.keyboard.press('n');
    await expect.poll(async () => (await readState(page,'playCalls')).at(-1)).toEqual({start:505600,end:512000});
    await expect(page.getByText('녹음 끝',{exact:true})).toBeVisible();
    expect(await readState(page,'endedCalls')).toBe(0);
    expect(await readState(page,'reviewPlaybackCalls')).toBe(0);
    expect(await readState(page,'markCalls')).toHaveLength(1);
    expect((await readState(page,'segments')).every(s => !s.verified && !s.verdict)).toBe(true);
    await finish(page,errors,'chunk transition, stale preview cancellation and explicit selection at minimum size');
  }
  {
    const {page,errors} = await fixture({quick:true,long:true});
    await startQuick(page);
    await expect.poll(async () => (await readState(page,'playCalls')).length).toBe(1);
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.holdNextPlayback = true;
      state.advanceOutput(state.outputRange.end-state.output.position);
    });
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releasePlayback)).toBe('function');
    const stale = (await readState(page,'output')).session;
    await page.keyboard.press('Space');
    await expect(page.locator('.sample-timeline')).toHaveAttribute('data-start','457600');
    await expect(page.locator('.sample-timeline')).toHaveAttribute('data-end','480000');
    await page.evaluate(() => window.__REVIEW_TEST__.releasePlayback());
    await expect.poll(async () => (await readState(page,'controlCalls')).some(call =>
      call.session === stale && call.action.kind === 'stop')).toBe(true);
    expect((await readState(page,'playCalls')).length).toBe(2);
    await finish(page,errors,'Space during preparation marks the confirmed chunk end and stops the late preview');
  }
  {
    const {page,errors} = await fixture({quick:true});
    await page.evaluate(() => { window.__REVIEW_TEST__.holdNextPlayback = true; });
    await startQuick(page);
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releasePlayback)).toBe('function');
    const stale = (await readState(page,'output')).session;
    await page.getByRole('button',{name:'검수 나가기',exact:true}).click();
    await startBinary(page);
    const play = page.getByRole('button',{name:'구간 재생 (Space)',exact:true});
    await expect(play).toBeDisabled();
    await page.keyboard.press('Space');
    expect(await readState(page,'reviewPlaybackCalls')).toBe(0);
    await page.evaluate(() => {
      window.__REVIEW_TEST__.holdNextStop = true;
      window.__REVIEW_TEST__.releasePlayback();
    });
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releaseStop)).toBe('function');
    await expect(play).toBeDisabled();
    await page.keyboard.press('Space');
    expect(await readState(page,'reviewPlaybackCalls')).toBe(0);
    await page.evaluate(() => window.__REVIEW_TEST__.releaseStop());
    await expect.poll(async () => (await readState(page,'controlCalls')).some(call =>
      call.session === stale && call.action.kind === 'stop')).toBe(true);
    await expect(play).toBeEnabled();
    await page.keyboard.press('Space');
    await expect.poll(() => readState(page,'reviewPlaybackCalls')).toBe(1);
    await expect(page.getByRole('button',{name:'Yes, 그대로 맞음 (1)',exact:true})).toBeEnabled();
    expect((await readState(page,'playCalls')).length).toBe(1);
    await finish(page,errors,'other-screen playback waits for the late preview and its stop to finish');
  }
  for (const phase of ['preparation','play','play reply']) {
    const {page,errors} = await fixture({quick:true});
    const edit = page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true});
    const play = page.getByRole('button',{name:'구간 재생 (Space)',exact:true});
    const confirm = page.getByRole('button',{name:'이대로 교정 확정 (Ctrl/Command+Enter)',exact:true});
    await edit.click();
    const release = {preparation:'releaseReviewPlayback',play:'releaseControl','play reply':'releasePlayReply'}[phase];
    await page.evaluate(phase => {
      const state = window.__REVIEW_TEST__;
      state.holdNextReviewPlayback = phase === 'preparation';
      state.holdControl = phase === 'play';
      state.holdPlayReply = phase === 'play reply';
      state.holdNextStop = true;
      state.autoOutput = false;
    },phase);
    await play.click();
    await expect.poll(() => page.evaluate(key => typeof window.__REVIEW_TEST__[key],release)).toBe('function');
    const stale = (await readState(page,'output')).session;
    if (phase === 'play reply') {
      await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(640));
      expect(await readState(page,'output')).toMatchObject({session:stale,state:'playing',position:640});
    }
    await page.keyboard.press('Escape');
    if (phase !== 'preparation') {
      await releasePending(page,'releaseStop');
      await page.evaluate(() => {
        const state = window.__REVIEW_TEST__;
        state.holdNextStop = true;
        state.advanceOutput(640);
      });
      expect(await readState(page,'output')).toMatchObject({
        session:stale,state:'paused',position:phase === 'play reply' ? 640 : 0,heard:false
      });
    }
    await expect(page.getByRole('button',{name:'빠른 검수 시작',exact:true})).toBeDisabled();
    await expect(page.getByRole('button',{name:'저장한 글 복사',exact:true})).toBeEnabled();
    await edit.click();
    await expect(play).toBeDisabled();
    await page.keyboard.press('Space');
    await releasePending(page,release);
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releaseStop)).toBe('function');
    await expect(play).toBeDisabled();
    await page.keyboard.press('Space');
    const commands = phase === 'preparation' ? ['stop'] : ['play','stop','stop'];
    expect(await readState(page,'controlCalls')).toEqual(commands.map(kind => ({session:stale,action:{kind}})));
    expect(await readState(page,'reviewPlaybackCalls')).toBe(1);
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(640));
    expect(await readState(page,'output')).toMatchObject({session:stale,state:'paused',heard:false});
    await releasePending(page,'releaseStop');
    await expect(play).toBeEnabled();
    await expect(confirm).toBeDisabled();
    await play.click();
    await expect.poll(async () => (await readState(page,'output')).session).not.toBe(stale);
    await expect.poll(async () => (await readState(page,'controlCalls')).at(-1).action.kind).toBe('play');
    await expect(confirm).toBeDisabled();
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.advanceOutput(state.outputRange.end - state.output.position);
    });
    await expect(confirm).toBeEnabled();
    await finish(page,errors,`reopening a correction during ${phase} waits for stop and requires fresh playback`);
  }
  for (const kind of ['pause','seek','play']) {
    const {page,errors} = await fixture({quick:true});
    const edit = page.getByRole('button',{name:'오류와 수정본 교정 목록',exact:true});
    const play = page.getByRole('button',{name:'구간 재생 (Space)',exact:true});
    const toggle = page.locator('.runtime-playback button').first();
    await page.evaluate(() => { window.__REVIEW_TEST__.autoOutput = false; });
    await edit.click();
    await play.click();
    await expect.poll(async () => (await readState(page,'output')).state).toBe('playing');
    const stale = (await readState(page,'output')).session;
    if (kind === 'play') {
      await toggle.click();
      await expect(toggle).toHaveText('이어 재생');
    }
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.controlCalls = [];
      state.holdControl = true;
    });
    if (kind === 'seek') {
      await page.getByRole('slider',{name:'현재 조각 재생 위치'}).evaluate(node => {
        node.value = '3200';
        node.dispatchEvent(new Event('change',{bubbles:true}));
      });
    } else {
      await toggle.click();
    }
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releaseControl)).toBe('function');
    const oldCommands = async () => (await readState(page,'controlCalls'))
      .filter(call => call.session === stale).map(call => call.action.kind);
    await page.keyboard.press('Escape');
    await expect.poll(oldCommands).toEqual([kind,'stop']);
    await expect.poll(() => readState(page,'output')).toMatchObject({session:stale,state:'paused',heard:false});
    if (kind === 'play') {
      await releasePending(page,'releaseControl');
      await expect.poll(oldCommands).toEqual(['play','stop','stop']);
      const stopped = await readState(page,'output');
      await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(640));
      expect(await readState(page,'output')).toMatchObject({
        session:stale,state:'paused',position:stopped.position,heard:false
      });
    }
    await edit.click();
    const draft = page.getByLabel('수정 초안');
    await draft.fill('새로 쓴 회의');
    await play.click();
    await expect.poll(async () => (await readState(page,'output')).state).toBe('playing');
    const current = (await readState(page,'output')).session;
    expect(current).not.toBe(stale);
    if (kind !== 'play') await releasePending(page,'releaseControl');
    const polls = await readState(page,'statusPolls');
    await expect.poll(() => readState(page,'statusPolls')).toBeGreaterThan(polls + 1);
    expect(await readState(page,'output')).toMatchObject({session:current,state:'playing',heard:false});
    await expect(draft).toHaveValue('새로 쓴 회의');
    await expect(page.getByRole('button',{name:'이대로 교정 확정 (Ctrl/Command+Enter)',exact:true})).toBeDisabled();
    await finish(page,errors,`leaving during ${kind} stops the previous session before the reply`);
  }
  {
    const {page,errors} = await fixture();
    await startBinary(page);
    const play = page.getByRole('button',{name:'구간 재생 (Space)',exact:true});
    const yes = page.getByRole('button',{name:'Yes, 그대로 맞음 (1)',exact:true});
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.autoOutput = false;
      state.holdPlayReply = true;
    });
    await page.keyboard.press('Space');
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releasePlayReply)).toBe('function');
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(640));
    const first = await readState(page,'output');
    expect(first).toMatchObject({state:'playing',position:640});
    await page.keyboard.press('n');
    await expect(page.getByText('두 번째 자동 전사문',{exact:true})).toBeVisible();
    await expect.poll(() => readState(page,'output')).toMatchObject({session:first.session,state:'paused'});
    await expect(play).toBeDisabled();
    await releasePending(page,'releasePlayReply');
    await expect(play).toBeEnabled();
    await expect(yes).toBeDisabled();
    await play.click();
    await expect.poll(() => readState(page,'output')).toMatchObject({state:'playing',position:6400});
    expect((await readState(page,'output')).session).not.toBe(first.session);
    await expect(yes).toBeDisabled();
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(6400));
    await expect(yes).toBeEnabled();
    await finish(page,errors,'skipping before the first play reply stops the old line and requires listening to the next');
  }
  {
    const {page,errors} = await fixture({quick:true});
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.holdNextPlayback = true;
      state.autoOutput = false;
    });
    await startQuick(page);
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releasePlayback)).toBe('function');
    await page.keyboard.press('Space');
    await releasePending(page,'releasePlayback');
    await expect.poll(() => readState(page,'output')).toMatchObject({state:'playing',position:0});
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(8000));
    await expect(page.locator('.timeline-playhead')).toHaveAttribute('data-sample','8000');
    expect(await readState(page,'playCalls')).toHaveLength(1);
    expect(await readState(page,'controlCalls')).toEqual([]);
    expect(await readState(page,'markCalls')).toEqual([]);
    await finish(page,errors,'Space before the first sample keeps the initial preview and does not mark unheard audio');
  }
  for (const [held,reopen] of [['pause',false],['pause',true],['position',false],['resume',false]]) {
    const {page,errors} = await fixture({quick:true});
    const release = {pause:'releaseControl',position:'releaseStatusReply',resume:'releasePlayReply'}[held];
    await page.evaluate(() => { window.__REVIEW_TEST__.autoOutput = false; });
    await startQuick(page);
    await expect.poll(() => readState(page,'output')).toMatchObject({state:'playing',position:0});
    const old = await page.evaluate(held => {
      const state = window.__REVIEW_TEST__;
      if (held !== 'resume') state.advanceOutput(8000);
      if (held === 'position') state.holdStatusReply = true;
      if (held === 'pause') state.holdControl = true;
      if (held === 'resume') state.holdPlayReply = true;
      return state.output.session;
    },held);
    if (held !== 'position') await page.keyboard.press('Space');
    await expect.poll(() => page.evaluate(key => typeof window.__REVIEW_TEST__[key],release)).toBe('function');
    if (reopen) {
      await page.keyboard.press('Escape');
      await startQuick(page);
    } else {
      await page.keyboard.press('n');
    }
    const start = reopen ? 0 : 24000, end = start + 16000;
    await expect.poll(() => readState(page,'playCalls')).toHaveLength(2);
    const fresh = (await readState(page,'output')).session;
    expect(fresh).not.toBe(old);
    const oldStops = async () => (await readState(page,'controlCalls')).filter(call =>
      call.session === old && call.action.kind === 'stop').length;
    await expect.poll(oldStops).toBe(1);
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(16000));
    await expect(page.locator('.timeline-playhead')).toHaveAttribute('data-sample',String(end));
    await page.keyboard.press('Space');
    await expect(bar(page,'candidate',start,start+8000)).toBeVisible();
    await releasePending(page,release);
    if (held === 'resume') await expect.poll(oldStops).toBe(2);
    await page.keyboard.press('ArrowRight');
    await expect(bar(page,'candidate',start+8000,end)).toBeVisible();
    await expect(page.locator('main > [role="alert"]')).toHaveText('');
    expect((await readState(page,'controlCalls')).filter(call => call.session === fresh)
      .map(call => call.action.kind)).toEqual(['pause','stop']);
    expect(await readState(page,'markCalls')).toEqual([]);
    expect(await readState(page,'reviewCalls')).toBe(0);
    await finish(page,errors,`quick review after ${reopen ? 'reopening' : 'skipping'} ignores the old ${held} reply`);
  }
  {
    const {page,errors} = await fixture({quick:true});
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.autoOutput = false;
      state.holdControl = 'play';
    });
    await startQuick(page);
    await expect.poll(() => readState(page,'output')).toMatchObject({state:'playing',position:0});
    const session = (await readState(page,'output')).session;
    await page.keyboard.press('Space');
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releaseControl)).toBe('function');
    await page.keyboard.press('Escape');
    const calls = async () => (await readState(page,'controlCalls')).filter(call =>
      call.session === session).map(call => call.action.kind);
    await expect.poll(calls).toEqual(['pause','play','stop']);
    await releasePending(page,'releaseControl');
    await expect.poll(calls).toEqual(['pause','play','stop','stop']);
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(640));
    expect(await readState(page,'output')).toMatchObject({session,state:'paused',position:0,heard:false});
    expect(await readState(page,'markCalls')).toEqual([]);
    await finish(page,errors,'an early Space and a late resume after exit stop only the old preview a second time');
  }
  {
    const {page,errors} = await fixture({quick:true,long:true});
    await page.evaluate(() => { window.__REVIEW_TEST__.autoOutput = false; });
    await startQuick(page);
    await expect.poll(() => readState(page,'output')).toMatchObject({state:'playing',position:0});
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.holdNextWave = true;
      state.advanceOutput(480000);
    });
    await expect.poll(() => page.evaluate(() => typeof window.__REVIEW_TEST__.releaseWave)).toBe('function');
    await expect.poll(() => readState(page,'output')).toMatchObject({state:'playing',position:480000});
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(32000));
    await expect(page.getByText('녹음 끝',{exact:true})).toBeVisible();
    await expect(page.locator('.scan-timeline .timeline-playhead')).toHaveAttribute('data-sample','512000');
    const spectrum = page.locator('.scan-timeline .timeline-spectrum canvas');
    await expect(spectrum).toHaveAttribute('width','1');
    await releasePending(page,'releaseWave');
    await expect.poll(() => spectrum.evaluate(canvas => canvas.width)).toBeGreaterThan(1);
    await page.keyboard.press('Space');
    const candidate = page.locator('.candidate-timeline');
    await expect(candidate).toHaveAttribute('data-start','457600');
    await expect(candidate).toHaveAttribute('data-end','512000');
    expect(await readState(page,'playCalls')).toHaveLength(2);
    expect(await readState(page,'markCalls')).toEqual([]);
    expect(await readState(page,'reviewCalls')).toBe(0);
    await page.keyboard.press('ArrowRight');
    await expect(bar(page,'candidate',484800,512000)).toBeVisible();
    for (const key of ['Backspace','Escape']) {
      await page.keyboard.press(key);
      await expect(page.getByText('녹음 끝',{exact:true})).toBeVisible();
      await expect(page.locator('.scan-timeline .timeline-playhead')).toHaveAttribute('data-sample','512000');
      await expect.poll(() => spectrum.evaluate(canvas => canvas.width)).toBeGreaterThan(1);
      await page.keyboard.press('Space');
      await expect(bar(page,'candidate',457600,484800)).toBeVisible();
      expect(await readState(page,'playCalls')).toHaveLength(2);
      expect(await readState(page,'markCalls')).toEqual([]);
    }
    await page.keyboard.press('ArrowRight');
    await page.keyboard.press('Escape');
    await expect(page.getByText('녹음 끝',{exact:true})).toBeVisible();
    await page.keyboard.press('Space');
    await expect(candidate).toHaveCount(0);
    expect(await readState(page,'playCalls')).toHaveLength(2);
    const marks = await readState(page,'markCalls');
    expect(marks).toHaveLength(1);
    expect(marks[0].ranges).toEqual([{start:484800,end:512000}]);
    expect(await readState(page,'reviewCalls')).toBe(0);
    await finish(page,errors,'the last heard word can be marked again after cancellation until it is saved');
  }
  {
    const { page, errors } = await fixture({quick:true,branch:true,openRecording:false});
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.autoOutput = false;
      state.segments[2].range = {start:20000,end:24000};
    });
    await page.getByRole('button',{name:'시험 녹음.wav',exact:true}).click();
    await expect(page.getByText('첫 번째 최신전사문',{exact:true})).toBeVisible();
    await startQuick(page);
    await expect.poll(() => readState(page,'output')).toMatchObject({state:'playing',position:0});
    const playhead = page.locator('.scan-timeline .timeline-playhead');
    const context = page.locator('.transcript-context .transcript');
    const playing = page.locator('.transcript-context .playing-line .transcript');
    const active = page.locator('.scan-timeline .active-token');
    await page.keyboard.press('n');
    await expect.poll(() => readState(page,'output')).toMatchObject({state:'playing',position:20000});
    await expect(playhead).toHaveAttribute('data-sample','20000');
    await expect(active).toHaveText(['첫 번째 최신전사문','두 번째','세 번째 자동 전사문']);
    const allLines = ['첫 번째 최신전사문','두 번째 자동 전사문','세 번째 자동 전사문'];
    await expect(context).toHaveText(allLines);
    await expect(playing).toHaveText(allLines);
    await page.getByRole('button',{name:'다음 조각 (N)',exact:true}).click();
    await expect.poll(() => readState(page,'output')).toMatchObject({state:'playing',position:24000});
    await expect(playhead).toHaveAttribute('data-sample','24000');
    await expect(active).toHaveText(['자동 전사문']);
    await expect(context).toHaveText(['두 번째 자동 전사문']);
    await expect(playing).toHaveText(['두 번째 자동 전사문']);
    await page.evaluate(() => window.__REVIEW_TEST__.advanceOutput(8000));
    await expect(playhead).toHaveAttribute('data-sample','32000');
    await page.keyboard.press('Space');
    const candidate = page.locator('.candidate-timeline');
    await expect(candidate).toHaveAttribute('data-start','24000');
    await expect(candidate).toHaveAttribute('data-end','32000');
    await expect(bar(page,'candidate',24000,28000)).toBeVisible();
    expect((await readState(page,'playCalls')).map(range => range.start)).toEqual([0,20000,24000]);
    expect(await readState(page,'markCalls')).toEqual([]);
    expect(await readState(page,'reviewCalls')).toBe(0);
    await finish(page,errors,'quick review visits both edges of overlapping lines and marks only the new listening span');
  }
  {
    const { page, errors } = await fixture({quick:true,branch:true});
    await startQuick(page);
    await seekAndPause(page,2.25);
    const oldSession = (await readState(page,'output')).session;
    await page.evaluate(() => {
      Object.assign(window.__REVIEW_TEST__.output,{state:'failed',heard:false,error:'시험 출력 장치 오류'});
    });
    await expect(page.getByRole('alert')).toHaveText('시험 출력 장치 오류');
    await page.getByRole('button',{name:'재생 다시 시도',exact:true}).click();
    await expect.poll(async () => (await readState(page,'playCalls')).at(-1).start).toBe(36000);
    const session = (await readState(page,'output')).session;
    expect(session).not.toBe(oldSession);
    await page.getByRole('button',{name:'검수 나가기',exact:true}).click();
    await expect.poll(async () => (await readState(page,'controlCalls')).some(call =>
      call.session === session && call.action.kind === 'stop')).toBe(true);
    await expect(page.locator('audio,video')).toHaveCount(0);
    expect(await readState(page,'reviewPlaybackCalls')).toBe(0);
    expect(await readState(page,'reviewCalls')).toBe(0);
    await finish(page,errors,'runtime device error permits retry at the last confirmed source position and exit stops only that preview session');
  }
  {
    const { page, errors } = await fixture({ quick:true, branch:true });
    await startQuick(page);
    await seekAndPause(page,2.25);
    await page.keyboard.press('Space');
    await page.keyboard.press('ArrowRight');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Enter');
    await page.keyboard.press('ArrowUp');
    await page.keyboard.press('ArrowUp');
    await page.keyboard.press('Enter');
    await expect(bar(page,'locked',4000,20000)).toBeVisible();
    await page.keyboard.press('Backspace');
    await expect(bar(page,'locked',4000,20000)).toHaveCount(0);
    await page.keyboard.press('Backspace');
    expect(await clipRanges(page,'candidate')).toEqual([]);
    expect(await clipRanges(page,'retained')).toEqual([[20000,24000]]);
    expect(await readState(page,'markCalls')).toEqual([]);
    await page.keyboard.press('Escape');
    await expect.poll(() => readState(page,'markCalls')).toHaveLength(1);
    expect((await readState(page,'markCalls'))[0].ranges).toEqual([{start:20000,end:24000}]);
    await finish(page,errors,'Backspace at root discards the active candidate and Escape keeps the retained branch');
  }
  for (const failure of ['failSegments','failMarks']) {
    const {page, errors} = await fixture({quick:true,branch:true});
    await startQuick(page);
    await seekAndPause(page, 2.25);
    await page.keyboard.press('Space');
    await expect(bar(page,'candidate',4000,20000)).toBeVisible();
    await page.keyboard.press('ArrowRight');
    await page.keyboard.press('Enter');
    await expect(bar(page,'candidate',20000,28000)).toBeVisible();
    await page.evaluate(key => { window.__REVIEW_TEST__[key] = '교정 목록 조회 실패'; }, failure);
    await page.keyboard.press('Escape');
    const queue = page.getByRole('complementary',{name:'교정 대기'});
    const open = queue.getByRole('button',{name:'교정 목록 열기',exact:true});
    const retry = queue.getByRole('button',{name:'교정 목록 다시 불러오기',exact:true});
    await expect(retry).toBeEnabled();
    await expect(open).toHaveCount(0);
    await expect(queue.getByRole('listitem')).toHaveCount(0);
    await expect(page.getByRole('main').getByRole('alert')).toHaveText('교정 목록 조회 실패');
    await retry.click();
    await expect(open).toBeEnabled();
    await expect(queue.getByRole('listitem')).toHaveCount(1);
    await expect(page.getByRole('main').getByRole('alert')).toBeEmpty();
    expect(await readState(page,'markCalls')).toHaveLength(1);
    await open.click();
    await expect(page.getByRole('heading',{name:'수정본 그대로 확인',exact:true})).toBeVisible();
    await finish(page,errors,`quick review reloads a saved mark without writing it twice: ${failure}`);
  }
  {
    const { page, errors } = await fixture({ quick:true, branch:true });
    await startQuick(page);
    await seekAndPause(page,2.25);
    await page.keyboard.press('Space');
    await expect(bar(page,'candidate',4000,20000)).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.locator('.candidate-timeline')).toHaveCount(0);
    expect(await readState(page,'markCalls')).toEqual([]);

    // Restart at sample zero so the same original candidate is available again.
    await page.keyboard.press('Escape');
    await startQuick(page);
    await seekAndPause(page,2.25);
    await page.keyboard.press('Space');
    await page.keyboard.press('ArrowRight');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Enter');
    await page.keyboard.press('ArrowUp');
    await page.keyboard.press('ArrowUp');
    await expect(bar(page,'candidate',4000,20000)).toBeVisible();
    await page.keyboard.press('Escape');
    await expect.poll(() => readState(page,'markCalls')).toHaveLength(1);
    expect((await readState(page,'markCalls'))[0].ranges).toEqual([{start:20000,end:24000}]);
    await finish(page,errors,'Escape saves only explicitly selected audio when the root shows its default left half');
  }
  {
    const { page, errors } = await fixture({ quick:true, branch:true });
    await startQuick(page);
    await seekAndPause(page,2.25);
    for (const key of ['Space','ArrowRight','Enter','Enter','ArrowUp','ArrowUp','Enter']) {
      await page.keyboard.press(key);
    }
    await page.evaluate(() => { window.__REVIEW_TEST__.failNextMark = true; });
    await page.keyboard.press('Escape');
    await expect(page.getByRole('alert')).toHaveText('시험 오류 구간 저장 실패');
    expect(await clipRanges(page,'retained')).toEqual([[20000,24000]]);
    await page.keyboard.press('Backspace');
    await expect(bar(page,'candidate',4000,20000)).toBeVisible();
    await page.keyboard.press('Enter');
    await page.keyboard.press('ArrowRight');
    await expect(bar(page,'candidate',12000,20000)).toBeVisible();
    await page.keyboard.press('Escape');
    await expect.poll(() => readState(page,'markCalls')).toHaveLength(2);
    const [failed, edited] = await readState(page,'markCalls');
    expect(edited.id).not.toEqual(failed.id);
    expect(edited.ranges).toEqual([{start:20000,end:24000},{start:12000,end:20000}]);
    expect(await readState(page,'marks')).toHaveLength(2);
    await finish(page,errors,'Backspace after a failed write keeps retained branches and allows a different request');
  }
  {
    const { page, errors } = await fixture({quick:true,branch:true,phone:true});
    await expect(page.getByRole('button',{name:'빠른 검수 시작'})).toHaveCount(0);
    await expect(page.getByRole('button',{name:'오류와 수정본 교정 목록'})).toHaveCount(0);
    await expect(page.getByRole('button',{name:'이 조각 재생, 편집'})).toHaveCount(0);
    await expect(page.getByRole('button',{name:'저장한 글 복사'})).toHaveCount(0);
    await expect(page.getByRole('button',{name:'텍스트 파일로 저장'})).toHaveCount(0);
    await expect(page.getByText('조각별 검증',{exact:true})).toHaveCount(0);
    await page.getByRole('button',{name:'전사 듣기',exact:true}).tap();
    await seekAndPause(page,2.25);
    await expect(page.locator('.scan-timeline canvas')).toBeVisible();
    await expect(page.locator('.scan-timeline').getByText('자동 전사문',{exact:true})).toBeVisible();
    await expect(page.getByRole('button',{name:'오류 표시'})).toHaveCount(0);
    await expect(page.getByRole('complementary',{name:'교정 대기'})).toHaveCount(0);
    await page.keyboard.press('Space');
    expect(await readState(page,'markCalls')).toEqual([]);
    expect(await readState(page,'reviewCalls')).toBe(0);
    await page.getByRole('button',{name:'듣기 나가기'}).tap();
    await finish(page,errors,'phone uses a read-only timeline and never sends review edits');
  }
  {
    const { page, errors } = await fixture({phone:true,openRecording:false});
    await page.evaluate(() => { window.__REVIEW_TEST__.nextImport = '새로 가져온 음성.wav'; });
    await page.getByRole('button',{name:'음성 파일 가져오기'}).tap();
    await expect(page.getByRole('button',{name:'새로 가져온 음성.wav'})).toHaveAttribute('aria-pressed','true');
    await page.getByRole('button',{name:'음성 듣기',exact:true}).tap();
    await seekAndPause(page,0.25);
    await expect(page.locator('.scan-timeline canvas')).toBeVisible();
    await expect(page.getByRole('button',{name:'오류 표시'})).toHaveCount(0);
    await page.getByRole('button',{name:'듣기 나가기'}).tap();
    await finish(page,errors,'a phone can listen to a new import without waiting for a transcript');
  }
  {
    const { page, errors } = await fixture({phone:true});
    const panel = page.getByRole('region',{name:'데스크톱으로 보내기'});
    const step = next => page.evaluate(next => { window.__REVIEW_TEST__.handoff.step = next; },next);
    await expect(page.getByRole('region',{name:'휴대폰에서 받기'})).toHaveCount(0);
    await panel.getByRole('button',{name:'데스크톱 찾기'}).tap();
    await expect(panel.getByText('받는 중인 데스크톱을 찾지 못했습니다.',{exact:false})).toBeVisible();
    await page.evaluate(() => { window.__REVIEW_TEST__.desktops = [{id:'192.168.0.2:47823',name:'서재 맥'}]; });
    await panel.getByRole('button',{name:'데스크톱 찾기'}).tap();
    await panel.getByRole('button',{name:'서재 맥'}).tap();
    await expect(panel.getByText('시험 녹음.wav')).toBeVisible();
    await step({state:'comparing',code:'042917'});
    await expect(panel.getByLabel('확인 번호')).toHaveText('042917');
    await captureReview(page,'mobile-handoff');
    await panel.getByRole('button',{name:'번호가 같습니다'}).tap();
    await expect(panel.getByText('데스크톱에서 받기를 누르면 보내기 시작합니다.')).toBeVisible();
    await expect(panel.getByRole('button',{name:'번호가 같습니다'})).toHaveCount(0);
    await step({state:'sending',sent:50,total:200});
    await expect(panel.getByRole('progressbar',{name:'보내는 중'})).toHaveAttribute('value','25');
    await expect(panel.getByRole('button',{name:'데스크톱 찾기'})).toHaveCount(0);
    await panel.getByRole('button',{name:'보내기 취소'}).tap();
    await expect(panel.getByText('보내기를 취소했습니다.')).toBeVisible();
    await expect(panel.getByRole('button',{name:'보내기 취소'})).toHaveCount(0);
    expect(await readState(page,'handoffCalls')).toEqual([
      ['start_handoff',{desktopId:'192.168.0.2:47823',recordingId:'r',revision:1}],
      ['confirm_handoff',{session:'handoff-1'}],
      ['cancel_handoff',{session:'handoff-1'}],
    ]);
    await panel.getByRole('button',{name:'데스크톱 찾기'}).tap();
    await panel.getByRole('button',{name:'서재 맥'}).tap();
    await step({state:'sending',sent:200,total:200});
    await expect(panel.getByRole('button',{name:'보내기 취소'})).toBeVisible();
    await step({state:'saving'});
    await expect(panel.getByText('이제 취소할 수 없습니다.',{exact:false})).toBeVisible();
    await expect(panel.getByRole('button',{name:'보내기 취소'})).toHaveCount(0);
    await expect(panel.getByRole('button',{name:'데스크톱 찾기'})).toHaveCount(0);
    await step({state:'failed',reason:'상대 기기와 연결이 끊겼습니다.'});
    await expect(panel.getByText('상대 기기와 연결이 끊겼습니다.')).toBeVisible();
    await expect(page.getByRole('button',{name:/교정|오류 표시|검수/})).toHaveCount(0);
    expect(await readState(page,'reviewCalls')).toBe(0);
    await finish(page,errors,'phone finds a desktop, compares digits, sends and cancels without a correction entry');
  }
  {
    const { page, errors } = await fixture({openRecording:false});
    const panel = page.getByRole('region',{name:'휴대폰에서 받기'});
    const visit = (session,step) => page.evaluate(({session,step}) => {
      window.__REVIEW_TEST__.receiving.visit = {session,sender:'민지의 휴대폰',step};
    },{session,step});
    const offered = {state:'offered',code:'042917',title:'회의 녹음',samples:976000,lines:3};
    await expect(page.getByRole('region',{name:'데스크톱으로 보내기'})).toHaveCount(0);
    await panel.getByRole('button',{name:'받기 켜기'}).click();
    await expect(panel.getByText("'서재 맥' 이름으로 휴대폰을 기다립니다.")).toBeVisible();
    await visit('first',{state:'comparing',code:'042917'});
    await expect(panel.getByLabel('확인 번호')).toHaveText('042917');
    await expect(panel.getByRole('button',{name:'받기',exact:true})).toHaveCount(0);
    await visit('first',offered);
    await expect(panel.getByText('회의 녹음')).toBeVisible();
    await expect(panel.getByText('1:01 · 글 3줄')).toBeVisible();
    await captureReview(page,'desktop-receive');
    await panel.getByRole('button',{name:'거절'}).click();
    await expect(panel.getByText('받지 않았습니다.')).toBeVisible();
    await visit('second',offered);
    await panel.getByRole('button',{name:'받기',exact:true}).click();
    await visit('second',{state:'receiving',received:100,total:200});
    await expect(panel.getByRole('progressbar',{name:'받는 중'})).toHaveAttribute('value','50');
    await expect(panel.getByRole('button',{name:'받기 취소'})).toBeVisible();
    await visit('second',{state:'saving'});
    await expect(panel.getByText('보관함에 저장하는 중입니다.')).toBeVisible();
    await expect(panel.getByRole('button',{name:'받기 취소'})).toHaveCount(0);
    await expect(panel.getByRole('button',{name:'거절'})).toHaveCount(0);
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      const recording = {...state.recordings[0],id:'received',name:'회의 녹음',engine:'전달받은 전사'};
      state.recordings.unshift(recording);
      state.receiving.visit.step = {state:'saved',recording};
    });
    await expect(page.getByRole('button',{name:'회의 녹음'})).toHaveAttribute('aria-pressed','true');
    expect(await readState(page,'receiveCalls')).toEqual([{session:'first',accept:false},{session:'second',accept:true}]);
    await visit('third',{state:'saving'});
    await expect(panel.getByText('보관함에 저장하는 중입니다.')).toBeVisible();
    await page.evaluate(() => {
      const state = window.__REVIEW_TEST__;
      state.savedOnStop = {...state.recordings[0],id:'saved-on-stop',name:'끄는 동안 저장한 녹음'};
    });
    await panel.getByRole('button',{name:'받기 끄기'}).click();
    await expect(page.getByRole('button',{name:'끄는 동안 저장한 녹음'})).toHaveAttribute('aria-pressed','true');
    await expect(panel).toHaveCount(0);
    await page.getByRole('button',{name:'보관함',exact:true}).click();
    await expect(panel.getByRole('button',{name:'받기 켜기'})).toBeVisible();
    await finish(page,errors,'desktop shows who is sending, then declines, receives and opens the recording, even one saved while it stops');
  }
  {
    const { page, errors } = await fixture({quick:true,branch:true,phone:true,readOnly:false});
    const tap = name => page.getByRole('button',{name,exact:true}).tap();
    await tap('빠른 검수 시작');
    await seekAndPause(page,2.25);
    await expect(page.getByRole('button',{name:'오류 표시',exact:true})).toBeVisible();
    await expect(page.getByRole('button',{name:'오류 표시 (Space)',exact:true})).toHaveCount(0);
    await captureReview(page,'mobile-listen');
    await tap('오류 표시');
    await expect(page.getByRole('button',{name:'보관 후 올라가기'})).toBeDisabled();
    await tap('이어듣기');
    expect(await readState(page,'markCalls')).toEqual([]);
    await tap('검수 나가기');
    await tap('빠른 검수 시작');
    await seekAndPause(page,2.25);
    await tap('오류 표시');
    await tap('뒤 절반 듣기');
    await expect.poll(async () => (await readState(page,'playCalls')).at(-1)).toEqual({start:20000,end:36000});
    await tap('뒤 절반 선택');
    await tap('더 좁히기');
    await tap('더 좁히기');
    await tap('보관 후 올라가기');
    await tap('보관 후 올라가기');
    await tap('더 좁히기');
    await tap('뒤 절반 선택');
    await tap('선택 취소');
    await tap('더 좁히기');
    await expect(bar(page,'candidate',4000,12000)).toBeVisible();
    await expect(bar(page,'retained',20000,24000)).toBeVisible();
    await captureReview(page,'mobile-narrow');
    await page.evaluate(() => { window.__REVIEW_TEST__.lostMarkReply = true; });
    await tap('저장 후 이어듣기');
    await tap('저장 다시 시도');
    const attempts = await readState(page,'markCalls');
    expect(attempts).toHaveLength(2);
    expect(attempts[0]).toEqual(attempts[1]);
    expect(attempts[0].ranges).toEqual([{start:20000,end:24000},{start:4000,end:12000}]);
    const queue = page.getByRole('complementary',{name:'교정 대기'});
    await expect(queue.getByRole('listitem')).toHaveCount(2);
    await expect(queue.getByText('오류 2개')).toBeVisible();
    await expect(page.locator('.scan-timeline .timeline-bar.retained')).toHaveCount(2);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
    await captureReview(page,'mobile-pending');
    await tap('교정 목록 열기');
    await expect(page.getByRole('heading',{name:'수정본 그대로 확인',exact:true})).toBeVisible();
    await finish(page,errors,'narrow desktop touch review compares both halves, retains branches, cancels a choice and retries a save');
  }
  {
    const page = await browser.newPage({viewport:{width:1280,height:900}});
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('response', response => { if (!response.ok()) errors.push(`${response.status()} ${response.url()}`); });
    await page.goto(`${url}/download/`);
    await expect(page.getByRole('heading',{level:1})).toHaveText(/녹음부터 교정까지/);
    expect(await page.getByRole('img').evaluate(img => img.naturalWidth)).toBeGreaterThan(0);
    await captureReview(page,'download-desktop');
    await page.getByRole('link',{name:'시험 빌드 보기',exact:true}).click();
    await expect(page).toHaveURL(/#download$/);
    await expect(page.getByRole('link',{name:'GitHub 빌드 목록'})).toHaveAttribute('href','https://github.com/guny524/seamone/actions/workflows/build.yml');
    await expect(page.getByText('이 버전은 모델 변경분을 서버에 보내지 않습니다.')).toBeVisible();
    await page.setViewportSize({width:390,height:844});
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
    await finish(page,errors,'download page loads its preview, explains current and planned privacy and links to test builds');
  }
  {
    const { page, errors } = await fixture({openRecording:false});
    let requests = 0;
    const receiver = createServer((_request, response) => {
      requests++;
      response.writeHead(204, { 'Access-Control-Allow-Origin': url }).end();
    });
    try {
      await new Promise((done, reject) => {
        receiver.once('error', reject);
        receiver.listen(0, '127.0.0.1', done);
      });
      const target = `http://127.0.0.1:${receiver.address().port}/csp-probe`;
      const result = await page.evaluate(async target => {
        window.probeViolations = [];
        document.addEventListener('securitypolicyviolation', event => {
          if (event.effectiveDirective === 'connect-src') {
            window.probeViolations.push({ blocked: event.blockedURI, disposition: event.disposition });
          }
        });
        const options = { credentials:'omit', referrerPolicy:'no-referrer', cache:'no-store', signal:AbortSignal.timeout(3000) };
        const local = await fetch('/favicon.ico', options);
        try {
          const foreign = await fetch(target, options);
          return { local:local.status, foreign:foreign.status };
        } catch (error) {
          return { local:local.status, error:error.name };
        }
      }, target);
      expect(result).toEqual({local:204, error:'TypeError'});
      await expect.poll(() => page.evaluate(origin => window.probeViolations.some(event =>
        event.disposition === 'enforce' && new URL(event.blocked).origin === origin
      ), new URL(target).origin)).toBe(true);
      expect(requests).toBe(0);
      await finish(page, errors.filter(message => !message.includes(target)),
        'app CSP permits local fetch and blocks cross-origin fetch before it reaches a server');
    } finally {
      if (!page.isClosed()) await page.close();
      if (receiver.listening) await new Promise(done => receiver.close(done));
    }
  }
  console.log(`${completed} browser scenarios passed`);
} finally { await browser.close(); await new Promise(done => server.close(done)); }
