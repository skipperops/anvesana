import countErrors from './challenges/count-errors.json';
import extractUsers from './challenges/extract-users.json';
import sumColumn from './challenges/sum-column.json';
import departmentReport from './challenges/department-report.json';
import shellThreshold from './challenges/shell-threshold.json';

export type Difficulty = 'Beginner' | 'Intermediate' | 'Advanced';

export interface ExpectedOutcome {
  stdout: string;
  stderr?: string;
  exit_status: number;
  signal?: string | null;
  timed_out?: boolean;
  truncated?: boolean;
}

export interface ChallengeSolution {
  id: string;
  command: string;
  expected: {
    visible: ExpectedOutcome;
    hidden: ExpectedOutcome;
  };
}

export interface Challenge {
  id: string;
  title: string;
  difficulty: Difficulty;
  track: string;
  order: number;
  summary: string;
  description: string;
  objectives: string[];
  hints: string[];
  fixtures: {
    visible: Record<string, string>;
    hidden: Record<string, string>;
  };
  normalization: {
    line_order: 'preserve' | 'sorted';
    numeric_tolerance: number;
  };
  reference_solutions: ChallengeSolution[];
  valid_alternatives: ChallengeSolution[];
}

export const challenges: Challenge[] = [
  countErrors,
  extractUsers,
  sumColumn,
  departmentReport,
  shellThreshold,
]
  .map((challenge) => challenge as unknown as Challenge)
  .sort((a, b) => a.order - b.order);

export function getChallenge(id: string): Challenge | undefined {
  return challenges.find((challenge) => challenge.id === id);
}

export function challengePath(challenge: Pick<Challenge, 'id'>): string {
  return `/challenges/${challenge.id}/`;
}

export const tracks = Array.from(new Set(challenges.map((challenge) => challenge.track)));
