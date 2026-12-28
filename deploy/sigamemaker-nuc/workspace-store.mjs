/**
 * Single-writer workspace metadata. Each committed draft revision lives in an
 * immutable JSON file. The small manifest is the only commit pointer; a crash
 * before its atomic replacement cannot expose a partial draft transaction.
 * Legacy state.json/history are intentionally never migrated in place.
 */
import fs from 'node:fs/promises';
import path from 'node:path';
import {randomUUID} from 'node:crypto';

const SCHEMA_VERSION = 1;
const MAX_DOCUMENT = 32 * 1024 * 1024 + 1024;
const MAX_MANIFEST = 16 * 1024 * 1024;
const MAX_DRAFTS = 1000;
const MAX_HISTORY = 50;
const MAX_OPERATIONS = 128;
const MAX_NAME = 256;
const UUID = /^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/;
const SHA = /^[a-f0-9]{64}$/;
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/;
const record = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const own = (value, key) => Object.hasOwn(value, key);
const validRevision = value => Number.isSafeInteger(value) && value >= 1;
const validId = value => typeof value === 'string' && value.length > 0 && value.length <= 256 && !CONTROL.test(value);
const validDraftId = value => typeof value === 'string' && UUID.test(value);
// Child/media IDs are interpolated in existing DOM attributes and SIQ paths.
// Imported package.id itself is authored metadata and escaped on output.
const editorToken = value => typeof value === 'string' && /^[A-Za-z0-9_-]{1,256}$/.test(value);

export function workspaceError(status, message, code, details = {}) {
    return Object.assign(new Error(message), {status, code, ...details});
}

function invalid(message, code = 'invalid_draft') {
    return workspaceError(400, message, code);
}

function normalizedName(value) {
    if (typeof value !== 'string' || value.length > MAX_NAME || CONTROL.test(value) || !value.trim()) {
        throw invalid('Draft name must be a nonempty string, at most 256 characters');
    }
    return value.trim();
}

function validRevisionFile(entry) {
    if (!record(entry) || !validRevision(entry.revision)) return false;
    const prefix = String(entry.revision) + '-';
    const name = entry.file;
    // Never use arbitrary manifest paths: only one safe generated filename.
    return typeof name === 'string' && name.startsWith(prefix) && name.endsWith('.json')
        && UUID.test(name.slice(prefix.length, -5));
}

function validPointer(entry) {
    if (!validRevisionFile(entry) || !validDraftId(entry.id) || !Array.isArray(entry.history)
        || entry.history.length > MAX_HISTORY) return false;
    try {
        if (normalizedName(entry.name) !== entry.name) return false;
    } catch { return false; }
    let previous = entry.revision;
    for (const history of entry.history) {
        if (!validRevisionFile(history) || history.revision >= previous) return false;
        previous = history.revision;
    }
    return true;
}

function checkPack(pack, mediaIds) {
    if (pack === null) return;
    if (!record(pack) || !Array.isArray(pack.rounds)) throw invalid('Draft current must be a pack or null');
    // Match the operations helper's stable ID namespace across the entire
    // editor pack, including dormant custom reveal steps. An incomplete draft
    // is allowed, but duplicate/missing IDs make context and edits ambiguous.
    const ids = new Set();
    function add(item, authoredPackage = false) {
        if (!record(item) || !(authoredPackage ? validId(item.id) : editorToken(item.id)) || ids.has(item.id)) {
            throw invalid('Missing or duplicate editor object identifier', 'invalid_model');
        }
        ids.add(item.id);
    }
    add(pack, true);
    for (const round of pack.rounds) {
        add(round);
        if (!Array.isArray(round.themes) || !editorToken(round.type)) throw invalid('Invalid draft round');
        for (const theme of round.themes) {
            add(theme);
            if (!Array.isArray(theme.questions)) throw invalid('Invalid draft theme');
            for (const question of theme.questions) {
                add(question);
                if (!Array.isArray(question.steps)) throw invalid('Invalid draft question');
                if (own(question, 'customRevealSteps') && !Array.isArray(question.customRevealSteps)) {
                    throw invalid('Invalid custom reveal steps');
                }
                for (const step of [...question.steps, ...(question.customRevealSteps ?? [])]) {
                    add(step);
                    if (!editorToken(step.type)) throw invalid('Invalid content step type');
                }
            }
        }
    }
    // Preserve opaque authored metadata while validating all media IDs,
    // including future nested content and dormant reveal material.
    const stack = [{value: pack, depth: 0}];
    let nodes = 0;
    while (stack.length) {
        const {value, depth} = stack.pop();
        if (++nodes > 1_000_000 || depth > 100) throw invalid('Draft exceeds nesting or node limit', 'invalid_model');
        if (!value || typeof value !== 'object') continue;
        if (own(value, 'mediaId') && value.mediaId !== undefined && value.mediaId !== null && value.mediaId !== ''
            && (!editorToken(value.mediaId) || !mediaIds.has(value.mediaId))) {
            throw invalid('Draft content references a missing media ID', 'missing_media_id');
        }
        for (const child of Object.values(value)) stack.push({value: child, depth: depth + 1});
    }
}

function mediaIndexIds(entries) {
    if (!Array.isArray(entries)) throw invalid('Invalid draft media index');
    const mediaIds = new Set();
    for (const entry of entries) {
        if (!Array.isArray(entry) || entry.length !== 2 || !editorToken(entry[0]) || mediaIds.has(entry[0])
            || !record(entry[1]) || typeof entry[1].__quizBlob !== 'string'
            || !SHA.test(entry[1].__quizBlob) || typeof entry[1].type !== 'string' || entry[1].type.length > 200) {
            throw invalid('Invalid or duplicate draft media reference');
        }
        mediaIds.add(entry[0]);
    }
    return mediaIds;
}

function checkMerge(merge) {
    if (merge === null) return;
    if (!record(merge) || !record(merge.pack) || !record(merge.media) || !Array.isArray(merge.sources)) {
        throw invalid('Invalid encoded merge workspace');
    }
    checkPack(merge.pack, mediaIndexIds(merge.media.__quizMap));
    for (const source of merge.sources) {
        if (source === null) continue;
        if (!record(source) || !record(source.pack) || !record(source.media)) throw invalid('Invalid encoded merge source');
        checkPack(source.pack, mediaIndexIds(source.media.__quizMap));
    }
}

/** Validate storage shape, not export/playability: incomplete drafts are allowed. */
export function draftFields(input, {create = false} = {}) {
    if (!record(input) || !own(input, 'current') || !Array.isArray(input.media)
        || (!create && !own(input, 'merge'))) {
        throw invalid('Invalid draft document');
    }
    const name = normalizedName(input.name);
    checkPack(input.current, mediaIndexIds(input.media));
    const merge = input.merge ?? null;
    checkMerge(merge);
    return {name, current: input.current, media: input.media, merge};
}

function contextShape(input) {
    if (!record(input) || !validId(input.session) || !['draftId', 'roundId', 'themeId', 'questionId'].every(key => own(input, key))) {
        throw invalid('Invalid workspace context', 'invalid_context');
    }
    for (const key of ['roundId', 'themeId', 'questionId']) {
        if (input[key] !== null && !editorToken(input[key])) throw invalid('Invalid context ID', 'invalid_context');
    }
    if (input.draftId !== null && !validDraftId(input.draftId)) throw invalid('Invalid context draft ID', 'invalid_context');
    if ((input.draftId === null && input.roundId !== null)
        || (input.roundId === null && input.themeId !== null)
        || (input.themeId === null && input.questionId !== null)) {
        throw invalid('Context must identify a valid draft, round, theme and question hierarchy', 'invalid_context');
    }
    return {
        session: input.session, draftId: input.draftId, roundId: input.roundId,
        themeId: input.themeId, questionId: input.questionId,
    };
}

function uniqueById(items, id) {
    if (!Array.isArray(items)) return null;
    const matches = items.filter(item => record(item) && item.id === id);
    return matches.length === 1 ? matches[0] : null;
}

function contextExists(context, draft) {
    if (!context || !draft || context.draftId !== draft.id) return false;
    if (context.roundId === null) return true;
    const round = uniqueById(draft.current?.rounds, context.roundId);
    if (!round) return false;
    if (context.themeId === null) return true;
    const theme = uniqueById(round.themes, context.themeId);
    if (!theme) return false;
    if (context.questionId === null) return true;
    return uniqueById(theme.questions, context.questionId) !== null;
}

async function syncDir(dir) {
    const handle = await fs.open(dir, 'r');
    try { await handle.sync(); } finally { await handle.close(); }
}

function jsonBytes(value, limit, message) {
    const bytes = JSON.stringify(value);
    if (Buffer.byteLength(bytes, 'utf8') > limit) throw workspaceError(413, message, 'workspace_size_limit');
    return bytes;
}

async function readJsonFile(file, limit) {
    const handle = await fs.open(file, 'r');
    try {
        const stat = await handle.stat();
        if (!stat.isFile() || stat.size > limit) throw new Error('Invalid stored workspace document size');
        const bytes = await handle.readFile();
        if (bytes.length > limit) throw new Error('Stored workspace document exceeds limit');
        return JSON.parse(bytes.toString('utf8'));
    } finally { await handle.close(); }
}

export class WorkspaceStore {
    #data;
    #manifestPath;
    #docs;
    #atomic;
    #verifyRefs;
    #manifest = null;
    #contextValid = false;
    #poisoned = false;

    constructor({data, atomic, verifyRefs}) {
        this.#data = data;
        this.#manifestPath = path.join(data, 'workspace.json');
        this.#docs = path.join(data, 'workspace-drafts');
        this.#atomic = atomic;
        this.#verifyRefs = verifyRefs;
    }

    static async open(options) {
        const store = new WorkspaceStore(options);
        await store.#load();
        return store;
    }

    get migrated() { return this.#manifest !== null; }
    // A failed manifest fsync/rename may have published the pointer; never
    // allow an old client to write during this uncertainty.
    get legacyWritable() { return !this.migrated && !this.#poisoned; }

    #healthy() {
        if (this.#poisoned) {
            throw workspaceError(503, 'Workspace commit outcome is uncertain; preserve the data directory and restart the server', 'workspace_storage_unavailable');
        }
    }

    #ready() {
        this.#healthy();
        if (!this.#manifest) throw workspaceError(503, 'Workspace is not initialized', 'workspace_uninitialized');
    }

    async #load() {
        let manifest;
        try { manifest = await readJsonFile(this.#manifestPath, MAX_MANIFEST); }
        catch (error) {
            if (error.code === 'ENOENT') return;
            throw error;
        }
        if (!record(manifest) || manifest.schema_version !== SCHEMA_VERSION || !Array.isArray(manifest.drafts)
            || manifest.drafts.length > MAX_DRAFTS || !own(manifest, 'context')) {
            throw new Error('Unsupported or invalid workspace manifest; preserve data and restore a verified backup');
        }
        const ids = new Set();
        for (const entry of manifest.drafts) {
            if (!validPointer(entry) || ids.has(entry.id)) throw new Error('Invalid workspace draft pointer');
            ids.add(entry.id);
            // Do not silently drop a missing revision or restore an older one.
            const stat = await fs.lstat(this.#documentPath(entry));
            if (!stat.isFile() || stat.size > MAX_DOCUMENT) throw new Error('Invalid committed workspace revision');
        }
        if (manifest.context !== null) contextShape(manifest.context);
        this.#manifest = manifest;
        if (manifest.context?.draftId) {
            const entry = this.#entry(manifest.context.draftId);
            this.#contextValid = !!entry && contextExists(manifest.context, await this.#read(entry));
        }
    }

    #documentPath(entry) {
        return path.join(this.#docs, entry.id, entry.file);
    }

    #entry(id) {
        return this.#manifest?.drafts.find(entry => entry.id === id) ?? null;
    }

    #getEntry(id) {
        if (!validDraftId(id)) throw invalid('Invalid workspace draft ID', 'invalid_draft_id');
        const entry = this.#entry(id);
        if (!entry) throw workspaceError(404, 'Workspace draft not found', 'draft_not_found');
        return entry;
    }

    async #readRevision(id, pointer) {
        const doc = await readJsonFile(this.#documentPath({id, file: pointer.file}), MAX_DOCUMENT);
        if (!record(doc) || doc.id !== id || doc.revision !== pointer.revision
            || !Array.isArray(doc.media) || !own(doc, 'current') || !own(doc, 'merge')) {
            throw new Error('Committed workspace document does not match manifest pointer');
        }
        return doc;
    }

    async #read(entry) {
        const doc = await this.#readRevision(entry.id, entry);
        if (doc.name !== entry.name) throw new Error('Committed workspace name does not match manifest pointer');
        return doc;
    }

    async #stageDocument(doc) {
        const bytes = jsonBytes(doc, MAX_DOCUMENT, 'Draft too large');
        await fs.mkdir(this.#docs, {recursive: true, mode: 0o700});
        await syncDir(this.#data);
        await fs.mkdir(path.join(this.#docs, doc.id), {recursive: true, mode: 0o700});
        await syncDir(this.#docs);
        const entry = {id: doc.id, name: doc.name, revision: doc.revision, file: doc.revision + '-' + randomUUID() + '.json', history: []};
        // New names are unique and never overwritten. An interrupted staged
        // revision is deliberately retained; only a manifest pointer commits it.
        await this.#atomic(this.#documentPath(entry), bytes);
        return entry;
    }

    async #publish(manifest, contextValid) {
        const bytes = jsonBytes(manifest, MAX_MANIFEST, 'Workspace catalog too large');
        try { await this.#atomic(this.#manifestPath, bytes); }
        catch (error) {
            // If rename succeeded but the following fsync failed, subsequent
            // in-memory writes must not advance from a potentially stale pointer.
            this.#poisoned = true;
            throw error;
        }
        this.#manifest = manifest;
        this.#contextValid = contextValid;
    }

    async #validate(doc) {
        jsonBytes(doc, MAX_DOCUMENT, 'Draft too large');
        await this.#verifyRefs(doc);
    }

    /** Called under the same server serialization lock as legacy PUT. */
    async ensureMigrated(legacy) {
        this.#healthy();
        if (this.migrated) return;
        const drafts = [];
        if (!record(legacy) || !Number.isSafeInteger(legacy.revision) || legacy.revision < 0 || !Array.isArray(legacy.media)) {
            throw workspaceError(409, 'Legacy draft cannot be migrated safely; preserve the original data directory', 'legacy_migration_failed');
        }
        const current = legacy.current ?? null;
        const merge = legacy.merge ?? null;
        const copied = legacy.revision > 0 || current !== null || legacy.media.length > 0 || merge !== null;
        if (copied) {
            const title = typeof current?.name === 'string'
                ? current.name.replace(/[\u0000-\u001f\u007f-\u009f]/g, ' ').trim().slice(0, MAX_NAME) : '';
            let doc;
            try {
                const fields = draftFields({name: title || 'Imported workspace', current, media: legacy.media, merge}, {create: true});
                doc = {id: randomUUID(), revision: 1, ...fields};
                await this.#validate(doc);
            } catch (error) {
                if (!error.status) throw error;
                throw workspaceError(409, 'Legacy draft cannot be migrated safely: ' + error.message + '. Original data is unchanged.', 'legacy_migration_failed');
            }
            drafts.push(await this.#stageDocument(doc));
        }
        await this.#publish({
            schema_version: SCHEMA_VERSION, drafts, context: null,
            migration: {legacy_revision: legacy.revision, draft_copied: copied},
        }, false);
    }

    summary() {
        this.#ready();
        return {
            schema_version: SCHEMA_VERSION,
            drafts: this.#manifest.drafts.map(({id, name, revision}) => ({id, name, revision})),
            context: this.context(),
        };
    }

    context() {
        this.#ready();
        return this.#contextValid ? structuredClone(this.#manifest.context) : null;
    }

    async get(id) {
        this.#ready();
        // Capture the immutable pointer; a concurrent commit may publish a
        // newer revision but cannot modify the file we are reading.
        return this.#read(this.#getEntry(id));
    }

    history(id) {
        this.#ready();
        const entry = this.#getEntry(id);
        return {id, revision: entry.revision, history: entry.history.map(({revision}) => ({revision}))};
    }

    /** Preview or restore a retained revision without rolling back the counter. */
    async restore(id, input) {
        if (!record(input) || !validRevision(input.restoreRevision) || typeof input.dryRun !== 'boolean') {
            throw invalid('Restore needs revision, restoreRevision and explicit dryRun', 'invalid_restore');
        }
        const target = await this.#committedRevision(id, input.revision);
        const entry = this.#getEntry(id);
        const previous = entry.history.find(item => item.revision === input.restoreRevision);
        if (!previous) throw workspaceError(404, 'Retained draft revision not found', 'revision_not_found');
        const source = await this.#readRevision(id, previous);
        const doc = {id, ...draftFields(source), revision: input.dryRun ? target.revision : this.#nextRevision(target.revision)};
        await this.#validate(doc);
        if (!input.dryRun) await this.#commitDoc(doc);
        return {...doc, restoreRevision: previous.revision, dryRun: input.dryRun};
    }

    async create(input) {
        this.#ready();
        if (this.#manifest.drafts.length >= MAX_DRAFTS) throw workspaceError(413, 'Workspace has too many drafts', 'workspace_size_limit');
        const fields = draftFields(input, {create: true});
        const doc = {id: randomUUID(), ...fields, revision: 1};
        await this.#validate(doc);
        await this.#commitDoc(doc);
        return doc;
    }

    async #committedRevision(id, revision) {
        this.#ready();
        if (!validRevision(revision)) throw invalid('Invalid draft revision', 'invalid_revision');
        const entry = this.#getEntry(id);
        if (revision !== entry.revision) {
            throw workspaceError(409, 'Draft changed on another device. Preserve unsaved edits before reloading.', 'revision_conflict', {revision: entry.revision});
        }
        return this.#read(entry);
    }

    #nextRevision(revision) {
        if (!validRevision(revision + 1)) throw workspaceError(409, 'Draft revision limit reached', 'revision_limit');
        return revision + 1;
    }

    async #commitDoc(doc) {
        const entry = await this.#stageDocument(doc);
        const drafts = this.#manifest.drafts.slice();
        const index = drafts.findIndex(item => item.id === doc.id);
        let evicted = [];
        if (index >= 0) {
            const previous = drafts[index];
            const history = [{revision: previous.revision, file: previous.file}, ...previous.history];
            entry.history = history.slice(0, MAX_HISTORY);
            evicted = history.slice(MAX_HISTORY);
            drafts[index] = entry;
        } else drafts.push(entry);
        const ctx = this.#manifest.context;
        const contextValid = ctx?.draftId === doc.id ? contextExists(ctx, doc) : this.#contextValid;
        await this.#publish({...this.#manifest, drafts}, contextValid);
        // Only previously committed, now unreferenced history files are
        // eligible for pruning. The manifest is durable first; an interrupted
        // cleanup merely leaves extra files, not a missing committed pointer.
        // Never prune legacy history, staged/orphan files or shared blobs.
        for (const history of evicted) {
            await fs.rm(this.#documentPath({id: doc.id, file: history.file}), {force: true})
                .catch(() => console.warn('Workspace history cleanup failed; old data retained'));
        }
    }

    async update(id, input) {
        if (!record(input)) throw invalid('Invalid draft document');
        const current = await this.#committedRevision(id, input.revision);
        const fields = draftFields(input);
        const doc = {id, ...fields, revision: this.#nextRevision(current.revision)};
        await this.#validate(doc);
        await this.#commitDoc(doc);
        return doc;
    }

    async setContext(input) {
        this.#ready();
        const context = contextShape(input);
        if (context.draftId === null) {
            await this.#publish({...this.#manifest, context: null}, false);
            return null;
        }
        const entry = this.#entry(context.draftId);
        if (!entry || !contextExists(context, await this.#read(entry))) {
            throw invalid('Context refers to a missing or ambiguous draft, round, theme or question', 'invalid_context');
        }
        await this.#publish({...this.#manifest, context}, true);
        return context;
    }

    /**
     * Target and explicitly referenced source revisions are read under the
     * server's shared transaction lock. The helper is pure; only this method
     * can publish a new target pointer. No file is written on dry run.
     */
    async apply(id, input, applyWorkspaceOperations) {
        if (!record(input) || !Array.isArray(input.operations) || !input.operations.length
            || input.operations.length > MAX_OPERATIONS || (own(input, 'dryRun') && typeof input.dryRun !== 'boolean')) {
            throw invalid('Invalid operation batch', 'invalid_operations');
        }
        const target = await this.#committedRevision(id, input.revision);
        const snapshots = new Map([[target.id, target]]);
        for (let index = 0; index < input.operations.length; index++) {
            const operation = input.operations[index];
            if (!record(operation)) throw workspaceError(400, 'Invalid workspace operation', 'invalid_operations', {operationIndex: index});
            if (!own(operation, 'sourceDraftId')) continue;
            const sourceId = operation.sourceDraftId;
            if (!validDraftId(sourceId)) {
                throw workspaceError(400, 'Invalid source draft ID', 'invalid_source_draft_id', {operationIndex: index});
            }
            if (!snapshots.has(sourceId)) {
                const entry = this.#entry(sourceId);
                snapshots.set(sourceId, entry ? await this.#read(entry) : null);
            }
            const source = snapshots.get(sourceId);
            if (!source) throw workspaceError(404, 'Source draft not found', 'source_draft_not_found', {operationIndex: index});
            if (!validRevision(operation.sourceRevision)) {
                throw workspaceError(400, 'Source revision is required', 'invalid_source_revision', {operationIndex: index});
            }
            if (source.revision !== operation.sourceRevision) {
                throw workspaceError(409, 'Source draft changed. Reload before copying.', 'source_revision_conflict',
                    {operationIndex: index, revision: source.revision});
            }
        }
        const result = applyWorkspaceOperations({
            target: structuredClone(target),
            operations: input.operations,
            getDraft: key => snapshots.get(key) ? structuredClone(snapshots.get(key)) : null,
        });
        if (!record(result)) throw new Error('Workspace operation helper returned an invalid result');
        // Keep the workspace display label independent unless the caller
        // explicitly requested a package rename through the operations API.
        const renamesPack = input.operations.some(operation => operation.op === 'setPack'
            && record(operation.fields) && own(operation.fields, 'name'));
        const name = renamesPack ? result.current?.name : target.name;
        const fields = draftFields({name, current: result.current, media: result.media, merge: result.merge});
        // Omitted dryRun is a safe preview. Only explicit false publishes.
        const dryRun = input.dryRun !== false;
        const doc = {id, ...fields, revision: dryRun ? target.revision : this.#nextRevision(target.revision)};
        await this.#validate(doc);
        if (!dryRun) await this.#commitDoc(doc);
        return {...doc, changes: result.changes ?? [], dryRun};
    }
}
