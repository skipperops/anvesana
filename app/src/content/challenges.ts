import countErrors from './challenges/count-errors.json';
import extractUsers from './challenges/extract-users.json';
import sumColumn from './challenges/sum-column.json';
import departmentReport from './challenges/department-report.json';
import shellThreshold from './challenges/shell-threshold.json';
import { assertValidChallenge, type Challenge } from './schema';
import { withBase } from '../lib/paths';

export type { Challenge, ChallengeSolution, Difficulty, ExpectedOutcome } from './schema';

const challengeFiles: Array<[string, unknown]> = [
  ['count-errors', countErrors],
  ['extract-users', extractUsers],
  ['sum-column', sumColumn],
  ['department-report', departmentReport],
  ['shell-threshold', shellThreshold],
];

export const challenges: Challenge[] = challengeFiles
  .map(([label, value]) => assertValidChallenge(value, `challenge ${label}`))
  .sort((a, b) => a.order - b.order);

export function getChallenge(id: string): Challenge | undefined {
  return challenges.find((challenge) => challenge.id === id);
}

export function challengePath(challenge: Pick<Challenge, 'id'>): string {
  return withBase(`/challenges/${challenge.id}/`);
}

export const tracks = Array.from(new Set(challenges.map((challenge) => challenge.track)));
