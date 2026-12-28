import assert from 'node:assert/strict';
import {mkdtemp, readFile, readdir, rm, writeFile, rename, access} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawn} from 'node:child_process';
import {createHash, randomUUID} from 'node:crypto';
import {createServer} from 'node:net';
import {once} from 'node:events';
import {setTimeout as delay} from 'node:timers/promises';
import {WorkspaceStore} from '../workspace-store.mjs';

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const data = await mkdtemp(join(tmpdir(), 'quiz-workspace-'));
const header = {'X-Quiz-Workspace': '1'};
const legacyPath = join(data, 'state.json');
const manifestPath = join(data, 'workspace.json');
let server, base;

async function freePort() {
    const probe = createServer();
    probe.listen(0, '127.0.0.1');
    await once(probe, 'listening');
    const {port} = probe.address();
    await new Promise((resolve, reject) => probe.close(error => error ? reject(error) : resolve()));
    return port;
}

async function start() {
    const port = await freePort();
    base = 'http://127.0.0.1:' + port;
    server = spawn(process.execPath, ['server.mjs'], {
        cwd: root, env: {...process.env, DATA_DIR: data, PORT: String(port), HOST: '127.0.0.1'},
        stdio: ['ignore', 'ignore', 'inherit'],
    });
    for (let attempt = 0; attempt < 100; attempt++) {
        if (server.exitCode !== null) throw new Error('Workspace server exited');
        try { if ((await fetch(base + '/api/state', {headers: header})).ok) return; } catch {}
        await delay(50);
    }
    throw new Error('Workspace server not ready');
}

async function stop() {
    if (server && server.exitCode === null) {
        server.kill(); await once(server, 'exit');
    }
}

function request(url, options = {}) {
    return fetch(base + url, {...options, headers: {...header, ...options.headers}});
}

async function json(url, method = 'GET', body, status = 200) {
    const response = await request(url, {
        method, ...(body === undefined ? {} : {body: JSON.stringify(body), headers: {'Content-Type': 'application/json'}}),
    });
    const value = await response.json();
    assert.equal(response.status, status, JSON.stringify(value));
    return value;
}

async function upload(bytes, type = 'image/png') {
    const hash = createHash('sha256').update(bytes).digest('hex');
    const response = await request('/api/blob/' + hash, {method: 'PUT', body: bytes});
    assert.equal(response.status, 200);
    return {__quizBlob: hash, type};
}

const question = (id, answer, mediaId = undefined) => ({
    id, type: 'simple', price: 100, answer, alternatives: '', wrong: '', comment: '', source: '',
    steps: [
        {id: id + '-prompt', type: 'text', value: 'Neutral fixture question', duration: 0, wait: true},
        ...(mediaId ? [{id: id + '-media', type: 'image', mediaId, filename: 'neutral.png', duration: 0, wait: true}] : []),
        {id: id + '-answer', type: 'answer', duration: 0, wait: true},
    ],
});
const pack = (prefix, name, answer, mediaId = undefined) => ({
    id: prefix + '-pack', name, author: '', description: '', difficulty: 5, language: 'ru-RU',
    rounds: [{id: prefix + '-round', name: 'Round', type: 'standard', themes: [
        {id: prefix + '-theme', name: 'Theme', questions: [question(prefix + '-question', answer, mediaId)]},
    ]}],
});
const selectedQuestion = doc => doc.current.rounds[0].themes[0].questions[0];
const draftPath = id => '/api/workspace/drafts/' + id;
const getDraft = id => json(draftPath(id));
const save = (doc, expected = 200) => json(draftPath(doc.id), 'PUT', doc, expected);

async function hasFile(file) {
    try { await access(file); return true; } catch (error) {
        if (error.code === 'ENOENT') return false;
        throw error;
    }
}

async function historyBytes() {
    const dir = join(data, 'history');
    return Object.fromEntries(await Promise.all((await readdir(dir)).map(async name => [name, await readFile(join(dir, name))])));
}

try {
    await start();
    assert.equal((await fetch(base + '/api/workspace')).status, 403);
    assert.equal((await request('/api/workspace', {headers: {'Sec-Fetch-Site': 'cross-site'}})).status, 403);
    assert.equal((await request('/api/workspace/drafts', {method: 'POST', headers: {'Sec-Fetch-Site': 'same-site'}})).status, 403);
    assert.equal(await hasFile(manifestPath), false, 'no unauthorized initialization');
    await json('/api/workspace/drafts', 'POST', {name: ''}, 400);
    await json('/api/workspace/context', 'PUT', {session: ''}, 409);
    assert.equal(await hasFile(manifestPath), false, 'invalid writes must not activate migration');

    // Seed the actual legacy API first, with merge maps and shared immutable
    // media. Verify exact state/history bytes after migration and restart.
    const firstBytes = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL6WQAAAABJRU5ErkJggg==', 'base64');
    // Distinct storage bytes are intentional; the backend does not decode media.
    const secondBytes = Buffer.concat([firstBytes, Buffer.from('neutral fixture 2')]);
    const firstRef = await upload(firstBytes);
    const secondRef = await upload(secondBytes);
    const legacy = pack('legacy', 'Migrated pack', 'Old answer', 'shared-id');
    const oldMerge = {stage: 1, sources: [{pack: legacy, media: {__quizMap: [['shared-id', firstRef]]}}, null],
        pack: legacy, media: {__quizMap: [['shared-id', firstRef]]}};
    const legacyMedia = [['shared-id', firstRef]];
    assert.equal((await json('/api/state', 'PUT', {revision: 0, current: legacy, media: legacyMedia, merge: oldMerge})).revision, 1);
    const newLegacy = structuredClone(legacy);
    newLegacy.rounds[0].themes[0].questions[0].answer = 'Latest legacy answer';
    assert.equal((await json('/api/state', 'PUT', {revision: 1, current: newLegacy, media: legacyMedia, merge: oldMerge})).revision, 2);
    const legacyBytes = await readFile(legacyPath);
    const legacyHistory = await historyBytes();
    assert.ok(Object.keys(legacyHistory).length >= 1);
    const frozenLegacy = await json('/api/state');

    const catalog = await json('/api/workspace');
    assert.equal(catalog.schema_version, 1);
    assert.equal(catalog.context, null);
    assert.equal(catalog.drafts.length, 1);
    const migratedId = catalog.drafts[0].id;
    const migrated = await getDraft(migratedId);
    assert.deepEqual(catalog.drafts, [{id: migratedId, name: newLegacy.name, revision: 1}]);
    assert.deepEqual(migrated, {id: migratedId, name: newLegacy.name, revision: 1, current: newLegacy, media: legacyMedia, merge: oldMerge});
    assert.deepEqual(await readFile(legacyPath), legacyBytes);
    assert.deepEqual(await historyBytes(), legacyHistory);
    assert.deepEqual(await json('/api/state'), frozenLegacy);
    assert.equal((await json('/api/state', 'PUT', frozenLegacy, 409)).code, 'workspace_migrated');

    // The same media ID may refer to different immutable blobs in independent
    // drafts. A create/update cannot change another draft's bytes or merge.
    const draftA = await json('/api/workspace/drafts', 'POST', {
        name: 'Draft A', current: pack('a', 'Pack A', 'A answer', 'shared-id'), media: [['shared-id', firstRef]],
    }, 201);
    const draftB = await json('/api/workspace/drafts', 'POST', {
        name: 'Draft B', current: pack('b', 'Pack B', 'B answer', 'shared-id'), media: [['shared-id', secondRef]], merge: null,
    }, 201);
    assert.notEqual(draftA.id, draftB.id);
    assert.equal(draftA.revision, 1);
    assert.equal(draftA.merge, null);
    const mergerOnly = await json('/api/workspace/drafts', 'POST', {
        name: 'Merger only', current: null, media: [], merge: oldMerge,
    }, 201);
    assert.equal(mergerOnly.current, null);
    assert.deepEqual(mergerOnly.merge, oldMerge);
    assert.deepEqual(await getDraft(draftB.id), draftB);
    assert.deepEqual(Buffer.from(await (await request('/api/blob/' + firstRef.__quizBlob)).arrayBuffer()), firstBytes);
    assert.deepEqual(Buffer.from(await (await request('/api/blob/' + secondRef.__quizBlob)).arrayBuffer()), secondBytes);
    assert.equal((await readdir(join(data, 'blobs'))).length, 2);
    await json('/api/workspace/drafts/' + randomUUID(), 'GET', undefined, 404);

    const beforeInvalid = await json('/api/workspace');
    for (const invalid of [
        {name: 'Missing blob', current: null, media: [['x', {__quizBlob: 'f'.repeat(64), type: 'image/png'}]]},
        {name: 'Duplicate media', current: null, media: [['x', firstRef], ['x', secondRef]]},
        {name: 'Dangling step', current: pack('bad', 'Bad pack', 'Answer', 'missing-id'), media: []},
        {name: 'Malformed encoded map', current: null, media: [], merge: {__quizMap: [null]}},
        {name: 'Broken rounds', current: {rounds: [{themes: null}]}, media: []},
    ]) await json('/api/workspace/drafts', 'POST', invalid, 400);
    assert.deepEqual(await json('/api/workspace'), beforeInvalid);

    // Stable editor IDs and raw DOM/path identifiers fail closed. Authored
    // package IDs remain opaque escaped metadata, not media/DOM identifiers.
    const validFields = {name: 'Stable IDs', current: pack('ids', 'IDs pack', 'Answer'), media: []};
    const duplicate = structuredClone(validFields);
    duplicate.current.rounds[0].themes[0].questions.push(structuredClone(duplicate.current.rounds[0].themes[0].questions[0]));
    const missing = structuredClone(validFields); delete missing.current.rounds[0].themes[0].questions[0].steps[0].id;
    const repeatedTheme = structuredClone(validFields);
    const secondRound = structuredClone(repeatedTheme.current.rounds[0]); secondRound.id = 'another-round';
    repeatedTheme.current.rounds.push(secondRound);
    const unsafeMarkup = structuredClone(validFields); unsafeMarkup.current.rounds[0].id = 'bad" aria-label="injected';
    const unsafeMedia = {name: 'Bad path', current: pack('media', 'Bad path', 'Answer', '../unsafe'), media: [['../unsafe', firstRef]]};
    const unsafeMerge = structuredClone(oldMerge); unsafeMerge.sources[0].pack.rounds[0].themes[0].id = 'bad" markup';
    for (const invalid of [duplicate, missing, repeatedTheme, unsafeMarkup, unsafeMedia,
        {name:'Unsafe merger',current:null,media:[],merge:unsafeMerge}]) {
        await json('/api/workspace/drafts', 'POST', invalid, 400);
    }
    assert.deepEqual(await json('/api/workspace'), beforeInvalid);
    const customId = structuredClone(validFields); customId.current.id = 'авторский id "quoted"';
    const authored = await json('/api/workspace/drafts', 'POST', customId, 201);
    assert.equal(authored.current.id, customId.current.id);


    // Competing clients with the same revision cannot both win.
    const edit1 = structuredClone(draftA); edit1.name = 'Edited A 1'; selectedQuestion(edit1).answer = 'First writer';
    const edit2 = structuredClone(draftA); edit2.name = 'Edited A 2'; selectedQuestion(edit2).answer = 'Second writer';
    const responses = await Promise.all([edit1, edit2].map(body => request(draftPath(draftA.id), {
        method: 'PUT', headers: {'Content-Type': 'application/json'}, body: JSON.stringify(body),
    })));
    assert.deepEqual(responses.map(res => res.status).sort(), [200, 409]);
    const winner = await responses.find(res => res.status === 200).json();
    const conflict = await responses.find(res => res.status === 409).json();
    assert.equal(winner.revision, 2);
    assert.equal(conflict.code, 'revision_conflict');
    assert.equal(conflict.revision, 2);
    assert.deepEqual(await getDraft(draftA.id), winner);
    assert.deepEqual(await getDraft(draftB.id), draftB);
    await save({...winner, media: []}, 400);
    assert.deepEqual(await getDraft(draftA.id), winner);
    const invalidUpdate = structuredClone(winner);
    invalidUpdate.current.rounds[0].themes[0].questions[0].steps[1].id = invalidUpdate.current.rounds[0].themes[0].questions[0].steps[0].id;
    await save(invalidUpdate, 400);
    assert.deepEqual(await getDraft(draftA.id), winner);


    // Last active selection validates exact ancestry without editing a draft.
    const contextA = {session: 'desktop-test', draftId: draftA.id, roundId: 'a-round', themeId: 'a-theme', questionId: 'a-question'};
    assert.deepEqual(await json('/api/workspace/context', 'PUT', contextA), contextA);
    assert.deepEqual(await json('/api/workspace/context'), contextA);
    assert.deepEqual((await json('/api/workspace')).context, contextA);
    await json('/api/workspace/context', 'PUT', {...contextA, themeId: 'b-theme'}, 400);
    await json('/api/workspace/context', 'PUT', {...contextA, roundId: null}, 400);
    assert.deepEqual(await json('/api/workspace/context'), contextA);
    assert.deepEqual(await getDraft(draftA.id), winner);
    assert.equal(await json('/api/workspace/context', 'PUT', {session: 'desktop-test', draftId: null, roundId: null, themeId: null, questionId: null}), null);

    // The backend draft PR works independently; the integrated branch runs
    // the real helper through HTTP, including revision and dry-run checks.
    const hasOps = await hasFile(join(root, 'workspace-ops.mjs'));
    let latestA = winner;
    if (hasOps) {
        const operations = [{op: 'setQuestion', questionId: 'a-question', fields: {answer: 'Operation answer'}}];
        const beforeDry = await readFile(manifestPath);
        const dirBeforeDry = await readdir(join(data, 'workspace-drafts', draftA.id));
        const preview = await json(draftPath(draftA.id) + '/apply', 'POST', {revision: latestA.revision, operations, dryRun: true});
        assert.equal(preview.dryRun, true);
        assert.equal(preview.revision, latestA.revision);
        assert.equal(selectedQuestion(preview).answer, 'Operation answer');
        assert.deepEqual(await getDraft(draftA.id), latestA);
        assert.deepEqual(await readFile(manifestPath), beforeDry);
        assert.deepEqual(await readdir(join(data, 'workspace-drafts', draftA.id)), dirBeforeDry);
        const omitted = await json(draftPath(draftA.id) + '/apply', 'POST', {revision: latestA.revision, operations});
        assert.equal(omitted.dryRun, true, 'omitted dryRun must not commit');
        assert.equal(omitted.revision, latestA.revision);
        assert.deepEqual(await readFile(manifestPath), beforeDry);

        const executed = await json(draftPath(draftA.id) + '/apply', 'POST', {revision: latestA.revision, operations, dryRun: false});
        assert.equal(executed.dryRun, false);
        assert.equal(executed.revision, latestA.revision + 1);
        assert.equal(selectedQuestion(executed).answer, 'Operation answer');
        latestA = await getDraft(draftA.id);
        const renameResult = await json(draftPath(draftA.id) + '/apply', 'POST', {
            revision: latestA.revision, operations: [{op:'setPack', packId:'a-pack', fields:{name:'Renamed pack'}}], dryRun:false,
        });
        assert.equal(renameResult.name, 'Renamed pack');
        assert.equal(renameResult.current.name, 'Renamed pack');
        latestA = await getDraft(draftA.id);
        await json(draftPath(draftA.id) + '/apply', 'POST', {revision: latestA.revision - 1, operations}, 409);
        const batch = [...operations, {op: 'setQuestion', questionId: 'no-such-question', fields: {answer: 'Never commit'}}];
        const bad = await request(draftPath(draftA.id) + '/apply', {method: 'POST', headers: {'Content-Type': 'application/json'}, body: JSON.stringify({revision: latestA.revision, operations: batch})});
        assert.ok([400, 404].includes(bad.status));
        assert.deepEqual(await getDraft(draftA.id), latestA);
        const copy = {op: 'copyQuestion', sourceDraftId: draftB.id, sourceRevision: draftB.revision, questionId: 'b-question', targetThemeId: 'a-theme'};
        const wrongSource = await json(draftPath(draftA.id) + '/apply', 'POST', {
            revision: latestA.revision, operations: [{...copy, sourceRevision: draftB.revision + 1}],
        }, 409);
        assert.equal(wrongSource.code, 'source_revision_conflict');
        assert.equal(wrongSource.operationIndex, 0);
        const copied = await json(draftPath(draftA.id) + '/apply', 'POST', {revision: latestA.revision, operations: [copy], dryRun: false});
        const added = copied.current.rounds[0].themes[0].questions[1];
        assert.notEqual(added.id, 'b-question');
        const addedMedia = added.steps.find(step => step.mediaId).mediaId;
        assert.notEqual(addedMedia, 'shared-id');
        assert.deepEqual(new Map(copied.media).get(addedMedia), secondRef);
        assert.deepEqual(await getDraft(draftB.id), draftB);
        latestA = await getDraft(draftA.id);
    } else {
        const unavailable = await json(draftPath(draftA.id) + '/apply', 'POST', {revision: latestA.revision, operations: []}, 501);
        assert.equal(unavailable.code, 'operations_unavailable');
    }

    // Stale location becomes unavailable to callers, not a GET side-effect.
    const contextB = {session: 'phone-test', draftId: draftB.id, roundId: 'b-round', themeId: 'b-theme', questionId: 'b-question'};
    await json('/api/workspace/context', 'PUT', contextB);
    const modifiedB = structuredClone(draftB); modifiedB.current.rounds[0].themes = [];
    const updatedB = await save(modifiedB);
    const manifestAfterEdit = await readFile(manifestPath);
    assert.equal(await json('/api/workspace/context'), null);
    assert.equal((await json('/api/workspace')).context, null);
    assert.deepEqual(await readFile(manifestPath), manifestAfterEdit, 'polling never changes manifest');
    assert.deepEqual(await getDraft(draftA.id), latestA);

    // Bounded immutable version history: 50 prior committed docs plus the
    // current pointer, with no pruning of blobs or legacy state/history.
    for (let i = 0; i < 53; i++) latestA = await save({...latestA, name: 'Revision ' + i});
    const manifest = JSON.parse(await readFile(manifestPath, 'utf8'));
    const entryA = manifest.drafts.find(entry => entry.id === draftA.id);
    assert.equal(entryA.history.length, 50);
    assert.equal(entryA.revision, latestA.revision);
    assert.equal((await readdir(join(data, 'workspace-drafts', draftA.id))).length, 51);
    assert.deepEqual(JSON.parse(await readFile(join(data, 'workspace-drafts', draftA.id, entryA.file), 'utf8')), latestA);

    const historyUrl = draftPath(draftA.id) + '/history';
    const restoreUrl = draftPath(draftA.id) + '/restore';
    const publicHistory = await json(historyUrl);
    assert.deepEqual(publicHistory, {id:draftA.id, revision:latestA.revision, history:entryA.history.map(({revision})=>({revision}))});
    const old = entryA.history[0];
    const oldDoc = JSON.parse(await readFile(join(data,'workspace-drafts',draftA.id,old.file),'utf8'));
    const beforeRestore = await readFile(manifestPath);
    await json(restoreUrl, 'POST', {revision:latestA.revision,restoreRevision:old.revision}, 400);
    await json(restoreUrl, 'POST', {revision:latestA.revision-1,restoreRevision:old.revision,dryRun:false}, 409);
    await json(restoreUrl, 'POST', {revision:latestA.revision,restoreRevision:1,dryRun:false}, 404);
    const restorePreview = await json(restoreUrl,'POST',{revision:latestA.revision,restoreRevision:old.revision,dryRun:true});
    assert.equal(restorePreview.dryRun,true);
    assert.equal(restorePreview.restoreRevision,old.revision);
    assert.equal(restorePreview.revision,latestA.revision);
    assert.deepEqual(restorePreview.current,oldDoc.current);
    assert.deepEqual(restorePreview.media,oldDoc.media);
    assert.deepEqual(await readFile(manifestPath),beforeRestore);
    assert.deepEqual(await getDraft(draftA.id),latestA);
    const beforeRevision = latestA.revision;
    const restored = await json(restoreUrl,'POST',{revision:beforeRevision,restoreRevision:old.revision,dryRun:false});
    assert.equal(restored.revision,beforeRevision+1);
    assert.equal(restored.name,oldDoc.name);
    assert.equal(restored.dryRun,false);
    assert.equal((await json(historyUrl)).history[0].revision,beforeRevision,'restore retains the previous current revision');
    latestA=await getDraft(draftA.id);

    assert.deepEqual(await readFile(legacyPath), legacyBytes);
    assert.deepEqual(await historyBytes(), legacyHistory);
    assert.equal((await readdir(join(data, 'blobs'))).length, 2);

    await stop(); await start();
    assert.deepEqual(await getDraft(draftA.id), latestA);
    assert.deepEqual(await getDraft(draftB.id), updatedB);
    assert.deepEqual(await getDraft(migratedId), migrated);
    assert.deepEqual(await getDraft(mergerOnly.id), mergerOnly);
    assert.equal(await json('/api/workspace/context'), null);
    assert.equal((await json('/api/state', 'PUT', frozenLegacy, 409)).code, 'workspace_migrated');
    assert.deepEqual(await readFile(legacyPath), legacyBytes);
    assert.deepEqual(await historyBytes(), legacyHistory);
    console.log('PASS: HTTP workspace migration, frozen legacy backups, independent drafts/media, revision conflict, validated context, bounded history/restore, stable safe IDs, restart, operations availability' + (hasOps ? ' + actual apply/dry-run/cross-copy' : ' (helper not yet stacked)'));
} finally {
    await stop();
    await rm(data, {recursive: true, force: true});
}

// Exercise the commit pointer transaction separately with injected disk
// errors. No production failure switch or external data is used.
const failureData = await mkdtemp(join(tmpdir(), 'quiz-workspace-fail-'));
try {
    let fail = null;
    const atomic = async (file, bytes) => {
        if (file.endsWith('workspace.json') && fail === 'before') throw new Error('Injected pre-publication failure');
        const temporary = file + '.test-' + randomUUID();
        await writeFile(temporary, bytes, {flag: 'wx'});
        await rename(temporary, file);
        if (file.endsWith('workspace.json') && fail === 'after') throw new Error('Injected post-rename failure');
    };
    const options = {data: failureData, atomic, verifyRefs: async () => {}};
    let store = await WorkspaceStore.open(options);
    const malformedLegacy = pack('malformed', 'Legacy with duplicate IDs', 'Answer');
    malformedLegacy.rounds[0].themes[0].id = malformedLegacy.rounds[0].id;
    await assert.rejects(store.ensureMigrated({revision: 1,current:malformedLegacy,media:[],merge:null}),
        error=>error.code==='legacy_migration_failed');
    assert.equal(store.legacyWritable,true);
    assert.equal(await hasFile(join(failureData,'workspace.json')),false);
    await store.ensureMigrated({revision: 0, current: null, media: [], merge: null});
    const doc = await store.create({name: 'Before failure', current: null, media: []});
    const pointer = join(failureData, 'workspace.json');
    const initialBytes = await readFile(pointer);
    fail = 'before';
    await assert.rejects(store.update(doc.id, {...doc, name: 'Never published'}));
    assert.deepEqual(await readFile(pointer), initialBytes);
    assert.equal(store.legacyWritable, false);
    assert.throws(() => store.summary(), error => error.code === 'workspace_storage_unavailable');
    fail = null;
    store = await WorkspaceStore.open(options);
    assert.deepEqual(await store.get(doc.id), doc);
    fail = 'after';
    await assert.rejects(store.update(doc.id, {...doc, name: 'Renamed before failure'}));
    assert.throws(() => store.summary(), error => error.code === 'workspace_storage_unavailable');
    fail = null;
    store = await WorkspaceStore.open(options);
    const committed = await store.get(doc.id);
    assert.equal(committed.name, 'Renamed before failure');
    assert.equal(committed.revision, 2);
    assert.equal((await readdir(join(failureData, 'workspace-drafts', doc.id))).length, 3,
        'failed staged file retained; no historical/committed bytes were destroyed');
    console.log('PASS: injected pre-publish and ambiguous post-rename failures preserve exact committed revision and fail closed until restart');
} finally { await rm(failureData, {recursive: true, force: true}); }
