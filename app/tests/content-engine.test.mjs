#!/usr/bin/env node
// Validate authored challenge content and run every reference solution and
// valid alternative through the real shared WASM engine (visible + hidden).
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { Engine } = require('../../poc/harness/engine.js');
const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repoRoot = path.resolve(appRoot, '..');
const contentDir = path.join(appRoot, 'src', 'content', 'challenges');
const wasmPath = path.join(appRoot, 'public', 'engine', 'engine.wasm');

const results = [];
function check(name, cond, detail) {
  results.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, JSON.stringify(detail));
}

const files = fs.readdirSync(contentDir).filter((f) => f.endsWith('.json')).sort();
check('five seed challenges present', files.length === 5, files);
const challenges = files.map((f) => JSON.parse(fs.readFileSync(path.join(contentDir, f), 'utf8')));
const ids = new Set();
const orders = new Set();
for (const challenge of challenges) {
  const id = challenge.id;
  check(`${id}: unique id`, typeof id === 'string' && !ids.has(id), id);
  ids.add(id);
  check(`${id}: file id matches`, `${id}.json` === files.find((f) => f.startsWith(id + '.json')), id);
  check(`${id}: unique order`, Number.isInteger(challenge.order) && !orders.has(challenge.order), challenge.order);
  orders.add(challenge.order);
  check(
    `${id}: required metadata`,
    typeof challenge.title === 'string' &&
      challenge.title.length > 0 &&
      ['Beginner', 'Intermediate', 'Advanced'].includes(challenge.difficulty) &&
      typeof challenge.track === 'string' &&
      challenge.track.length > 0 &&
      typeof challenge.summary === 'string' &&
      typeof challenge.description === 'string' &&
      Array.isArray(challenge.objectives) &&
      challenge.objectives.length > 0 &&
      Array.isArray(challenge.hints) &&
      challenge.hints.length > 0,
  );
  const visible = challenge.fixtures?.visible;
  const hidden = challenge.fixtures?.hidden;
  check(
    `${id}: visible and hidden fixtures`,
    visible && hidden && Object.keys(visible).length > 0 && Object.keys(hidden).length > 0,
  );
  check(
    `${id}: normalization schema`,
    challenge.normalization &&
      ['preserve', 'sorted'].includes(challenge.normalization.line_order) &&
      typeof challenge.normalization.numeric_tolerance === 'number',
  );
  check(
    `${id}: reference and alternatives present`,
    Array.isArray(challenge.reference_solutions) &&
      challenge.reference_solutions.length > 0 &&
      Array.isArray(challenge.valid_alternatives) &&
      challenge.valid_alternatives.length > 0,
  );
  const ref = challenge.reference_solutions?.[0];
  check(
    `${id}: first reference expected outcomes`,
    ref?.expected?.visible &&
      typeof ref.expected.visible.stdout === 'string' &&
      typeof ref.expected.visible.exit_status === 'number' &&
      ref?.expected?.hidden &&
      typeof ref.expected.hidden.stdout === 'string' &&
      typeof ref.expected.hidden.exit_status === 'number',
  );
}

const engine = await Engine.instantiate(fs.readFileSync(wasmPath));
engine.dispatch({ type: 'init', mode: 'validator' });

for (const challenge of challenges) {
  const visible = challenge.fixtures.visible;
  const hidden = challenge.fixtures.hidden;
  const solutions = [
    ...challenge.reference_solutions.map((s) => ({ ...s, kind: 'reference' })),
    ...challenge.valid_alternatives.map((s) => ({ ...s, kind: 'valid_alternative' })),
  ];
  for (const solution of solutions) {
    const response = engine.dispatch({
      type: 'validate',
      challenge,
      command: solution.command,
      visible,
      hidden,
    });
    check(
      `${challenge.id}: ${solution.kind} accepted (${solution.id})`,
      response && response.status === 'pass',
      { command: solution.command, response },
    );
  }
  const wrong = engine.dispatch({
    type: 'validate',
    challenge,
    command: 'echo definitely-not-the-answer',
    visible,
    hidden,
  });
  check(`${challenge.id}: wrong command rejected`, wrong && wrong.status === 'fail', wrong);
}

const lessonDir = path.join(appRoot, 'src', 'content', 'lessons');
const lessonFiles = fs.readdirSync(lessonDir).filter((f) => f.endsWith('.json')).sort();
check('five seed lessons present', lessonFiles.length === 5, lessonFiles);
const lessons = lessonFiles.map((f) => JSON.parse(fs.readFileSync(path.join(lessonDir, f), 'utf8')));
const lessonIds = new Set();
const lessonOrders = new Set();
const challengeIds = new Set(challenges.map((challenge) => challenge.id));
const lessonTracks = new Set([...challenges.map((challenge) => challenge.track), 'Linux CLI Fundamentals']);
for (const lesson of lessons) {
  const id = lesson.id;
  check(`lesson ${id}: unique id`, typeof id === 'string' && !lessonIds.has(id), id);
  lessonIds.add(id);
  check(`lesson ${id}: file id matches`, `${id}.json` === lessonFiles.find((f) => f.startsWith(id + '.json')), id);
  check(
    `lesson ${id}: unique order`,
    Number.isInteger(lesson.order) && !lessonOrders.has(lesson.order),
    lesson.order,
  );
  lessonOrders.add(lesson.order);
  check(
    `lesson ${id}: required metadata`,
    typeof lesson.title === 'string' &&
      lesson.title.length > 0 &&
      typeof lesson.track === 'string' &&
      lessonTracks.has(lesson.track) &&
      Number.isInteger(lesson.minutes) &&
      lesson.minutes > 0 &&
      typeof lesson.summary === 'string' &&
      lesson.summary.length > 0,
  );
  check(
    `lesson ${id}: objectives, sections, and key points`,
    Array.isArray(lesson.objectives) &&
      lesson.objectives.length > 0 &&
      Array.isArray(lesson.sections) &&
      lesson.sections.length > 0 &&
      lesson.sections.every(
        (section) =>
          typeof section.heading === 'string' &&
          section.heading.length > 0 &&
          (section.examples === undefined ||
            (Array.isArray(section.examples) &&
              section.examples.every(
                (example) => typeof example.command === 'string' && example.command.length > 0,
              ))),
      ) &&
      lesson.sections.some((section) => Array.isArray(section.examples) && section.examples.length > 0) &&
      Array.isArray(lesson.keyPoints) &&
      lesson.keyPoints.length > 0,
  );
  check(
    `lesson ${id}: practice challenge references`,
    Array.isArray(lesson.practiceChallenges) &&
      lesson.practiceChallenges.every((challengeId) => challengeIds.has(challengeId)),
    lesson.practiceChallenges,
  );
}
for (const challengeId of challengeIds) {
  check(
    `challenge ${challengeId}: has related lesson`,
    lessons.some((lesson) => lesson.practiceChallenges.includes(challengeId)),
  );
}

const countErrors = challenges.find((c) => c.id === 'count-errors');
if (countErrors) {
  const hardcoded = engine.dispatch({
    type: 'validate',
    challenge: countErrors,
    command: 'echo 3',
    visible: countErrors.fixtures.visible,
    hidden: countErrors.fixtures.hidden,
  });
  check(
    'count-errors: hard-coded visible answer fails hidden and classifies',
    hardcoded.status === 'fail' && hardcoded.classification === 'hard_coded_output',
    hardcoded,
  );
}

const summary = {
  schema: 'anvesana.app-content-engine.v1',
  total: results.length,
  passed: results.filter((r) => r.pass).length,
  results,
};
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
