#!/usr/bin/env node
// Runtime content validation and safe text rendering checks.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { assertValidChallenge, assertValidLesson, validateChallenge, validateLesson } from '../src/content/schema.ts';
import { splitInlineCode } from '../src/lib/rich-text.ts';
import { loadTsModule } from './ts-module.mjs';

const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const results = [];
function check(name, cond, detail) {
  results.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, detail === undefined ? '' : JSON.stringify(detail));
}

function jsonFiles(dir) {
  const full = path.join(appRoot, 'src', 'content', dir);
  return fs
    .readdirSync(full)
    .filter((name) => name.endsWith('.json'))
    .sort()
    .map((name) => ({ name, value: JSON.parse(fs.readFileSync(path.join(full, name), 'utf8')) }));
}

const challenges = jsonFiles('challenges');
const lessons = jsonFiles('lessons');
check('five challenge fixtures validate at runtime', challenges.length === 5 && challenges.every(({ value }) => validateChallenge(value).length === 0), challenges.map(({ name, value }) => ({ name, errors: validateChallenge(value) })));
check('fourteen lesson fixtures validate at runtime', lessons.length === 14 && lessons.every(({ value }) => validateLesson(value).length === 0), lessons.map(({ name, value }) => ({ name, errors: validateLesson(value) })));

const badTrackChallenge = structuredClone(challenges[0].value);
badTrackChallenge.track = 'Invented Track';
check(
  'challenge validator rejects unknown track names',
  validateChallenge(badTrackChallenge).some((e) => e.includes('track must be one of')),
  validateChallenge(badTrackChallenge),
);
const badTrackLesson = structuredClone(lessons[0].value);
badTrackLesson.track = 'Invented Track';
check(
  'lesson validator rejects unknown track names',
  validateLesson(badTrackLesson).some((e) => e.includes('track must be one of')),
  validateLesson(badTrackLesson),
);
const schemaModule = await loadTsModule('src/content/schema.ts');
check(
  'central track catalog lists four tracks in order',
  JSON.stringify(schemaModule.listTrackNames()) ===
    JSON.stringify(['Linux CLI Fundamentals', 'Log Analysis', 'Text Processing', 'Shell Workflows']),
  schemaModule.listTrackNames(),
);
const curriculumModule = await loadTsModule('src/content/curriculum.ts');
check(
  'authored curriculum passes integrity checks',
  curriculumModule.totalLessons === 14 &&
    curriculumModule.totalChallenges === 5 &&
    curriculumModule.curriculumTracks.length === 4 &&
    curriculumModule.collectCurriculumErrors(
      Array.from({ length: 5 }, (_, i) => ({ id: 'l' + i, order: i + 1, track: 'Log Analysis', practiceChallenges: [] })),
      Array.from({ length: 5 }, (_, i) => ({ id: 'c' + i, order: i + 1, track: 'Text Processing' })),
    ).length === 0,
);
check(
  'curriculum validation catches duplicate/unknown ids, orders, tracks, and references',
  (() => {
    const errors = curriculumModule.collectCurriculumErrors(
      [
        { id: 'l1', order: 1, track: 'Log Analysis', practiceChallenges: ['missing-c'] },
        { id: 'l1', order: 1, track: 'Imaginary', practiceChallenges: [] },
      ],
      [
        { id: 'c1', order: 1, track: 'Text Processing' },
        { id: 'c1', order: 1, track: 'Imaginary' },
      ],
    );
    return (
      errors.some((e) => e.includes('duplicate lesson id: l1')) &&
      errors.some((e) => e.includes('duplicate lesson order: 1')) &&
      errors.some((e) => e.includes('lesson l1 has unknown track: Imaginary')) &&
      errors.some((e) => e.includes('duplicate challenge id: c1')) &&
      errors.some((e) => e.includes('duplicate challenge order: 1')) &&
      errors.some((e) => e.includes('challenge c1 has unknown track: Imaginary')) &&
      errors.some((e) => e.includes('lesson l1 references unknown challenge: missing-c'))
    );
  })(),
);

const sampleChallenge = structuredClone(challenges[0].value);
sampleChallenge.difficulty = 'Expert';
sampleChallenge.hints = [];
delete sampleChallenge.fixtures.hidden;
sampleChallenge.objectives = ['ok', 3];
sampleChallenge.reference_solutions = [];
delete sampleChallenge.normalization.line_order;
const challengeErrors = validateChallenge(sampleChallenge);
check(
  'malformed challenge reports every broken area',
  challengeErrors.some((e) => e.includes('difficulty')) &&
    challengeErrors.some((e) => e.includes('hints')) &&
    challengeErrors.some((e) => e.includes('fixtures.hidden')) &&
    challengeErrors.some((e) => e.includes('objectives')) &&
    challengeErrors.some((e) => e.includes('reference_solutions')) &&
    challengeErrors.some((e) => e.includes('line_order')),
  challengeErrors,
);

const sampleLesson = structuredClone(lessons[0].value);
sampleLesson.minutes = 0;
sampleLesson.sections = [{ heading: '', paragraphs: 'bad', examples: [{ output: 3 }] }];
sampleLesson.keyPoints = [];
sampleLesson.practiceTerminal = 'yes';
const lessonErrors = validateLesson(sampleLesson);
check(
  'malformed lesson reports every broken area',
  lessonErrors.some((e) => e.includes('minutes')) &&
    lessonErrors.some((e) => e.includes('sections[0].heading')) &&
    lessonErrors.some((e) => e.includes('sections[0].paragraphs')) &&
    lessonErrors.some((e) => e.includes('examples[0].command')) &&
    lessonErrors.some((e) => e.includes('keyPoints')) &&
    lessonErrors.some((e) => e.includes('practiceTerminal')),
  lessonErrors,
);

let threwLabel = '';
try {
  assertValidChallenge({ id: 'broken' }, 'challenge broken');
} catch (error) {
  threwLabel = error instanceof Error ? error.message : String(error);
}
check('assertValidChallenge throws descriptive label', threwLabel.includes('invalid challenge broken') && threwLabel.includes('title'), threwLabel);
let threwLesson = '';
try {
  assertValidLesson({ id: 'broken' }, 'lesson broken');
} catch (error) {
  threwLesson = error instanceof Error ? error.message : String(error);
}
check('assertValidLesson throws descriptive label', threwLesson.includes('invalid lesson broken') && threwLesson.includes('sections'), threwLesson);
check('valid fixtures pass assertions', !!assertValidChallenge(challenges[0].value) && !!assertValidLesson(lessons[0].value));

const inline = splitInlineCode('Run `grep -c ERROR app.log` now.');
check(
  'inline code tokenizer preserves surrounding text',
  inline.length === 3 &&
    inline[0].kind === 'text' &&
    inline[0].text === 'Run ' &&
    inline[1].kind === 'code' &&
    inline[1].text === 'grep -c ERROR app.log' &&
    inline[2].kind === 'text' &&
    inline[2].text === ' now.',
  inline,
);

const hostile = splitInlineCode('<img src=x onerror=alert(1)> and `<script>alert(1)</script>`');
check(
  'hostile markup remains literal text or code text',
  hostile[0].kind === 'text' &&
    hostile[0].text.includes('<img src=x onerror=alert(1)>') &&
    hostile[1].kind === 'code' &&
    hostile[1].text === '<script>alert(1)</script>',
  hostile,
);
const unmatched = splitInlineCode('one `two');
check(
  'unmatched backtick stays plain text',
  unmatched.length === 1 && unmatched[0].kind === 'text' && unmatched[0].text === 'one `two',
  unmatched,
);

function allSourceFiles(dir) {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...allSourceFiles(full));
    else out.push(full);
  }
  return out;
}
const sourceFiles = allSourceFiles(path.join(appRoot, 'src'));
const unsafeTemplates = sourceFiles
  .filter((file) => fs.readFileSync(file, 'utf8').includes('set:html'))
  .map((file) => path.relative(appRoot, file));
check('no Astro templates use set:html', unsafeTemplates.length === 0, unsafeTemplates);
const challengePage = fs.readFileSync(path.join(appRoot, 'src', 'pages', 'challenges', '[id].astro'), 'utf8');
check(
  'challenge hints render through safe inline-code tokenizer',
  challengePage.includes('splitInlineCode(hint)') && challengePage.includes('<code>{part.text}</code>'),
);

const summary = {
  schema: 'anvesana.app-safety.v1',
  total: results.length,
  passed: results.filter((r) => r.pass).length,
  results,
};
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
