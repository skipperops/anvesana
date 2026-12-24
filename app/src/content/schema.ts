/* Runtime content schemas.
 * Authored JSON is validated at load time so malformed content fails the build
 * instead of reaching templates or the engine validation path.
 */

export type Difficulty = 'Beginner' | 'Intermediate' | 'Advanced';

export const TRACK_NAMES = [
  'Linux CLI Fundamentals',
  'Log Analysis',
  'Text Processing',
  'Shell Workflows',
] as const;

export type TrackName = (typeof TRACK_NAMES)[number];

export interface TrackDefinition {
  name: TrackName;
  description: string;
}

export const TRACKS: readonly TrackDefinition[] = [
  {
    name: 'Linux CLI Fundamentals',
    description: 'The stream model, redirection, and exit status that every later lab builds on.',
  },
  {
    name: 'Log Analysis',
    description: 'Search, filter, and count what happened in a service log.',
  },
  {
    name: 'Text Processing',
    description: 'Select fields, aggregate records, and build small text pipelines.',
  },
  {
    name: 'Shell Workflows',
    description: 'Use tests, branches, and loops to turn a command into a repeatable script.',
  },
];

export function isTrackName(value: unknown): value is TrackName {
  return typeof value === 'string' && (TRACK_NAMES as readonly string[]).includes(value);
}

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
  track: TrackName;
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

export interface LessonExample {
  command: string;
  output?: string;
}

export interface LessonSection {
  heading: string;
  paragraphs?: string[];
  examples?: LessonExample[];
  note?: string;
}

export interface Lesson {
  id: string;
  title: string;
  track: TrackName;
  order: number;
  minutes: number;
  summary: string;
  objectives: string[];
  sections: LessonSection[];
  keyPoints: string[];
  practiceChallenges: string[];
  practiceTerminal?: boolean;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value);
}

function isNonEmptyString(value: unknown): value is string {
  return typeof value === 'string' && value.trim().length > 0;
}

function isStringArray(value: unknown): value is string[] {
  return Array.isArray(value) && value.every((item) => typeof item === 'string');
}

function isStringMap(value: unknown): value is Record<string, string> {
  return isRecord(value) && Object.values(value).every((item) => typeof item === 'string');
}

function validateOutcome(value: unknown, label: string, errors: string[]): void {
  if (!isRecord(value)) {
    errors.push(`${label} must be an object`);
    return;
  }
  if (typeof value.stdout !== 'string') errors.push(`${label}.stdout must be a string`);
  if (typeof value.exit_status !== 'number' || !Number.isFinite(value.exit_status)) {
    errors.push(`${label}.exit_status must be a number`);
  }
  if (value.stderr !== undefined && typeof value.stderr !== 'string') {
    errors.push(`${label}.stderr must be a string`);
  }
  if (value.signal !== undefined && value.signal !== null && typeof value.signal !== 'string') {
    errors.push(`${label}.signal must be a string or null`);
  }
}

function validateSolutionList(value: unknown, label: string, errors: string[]): void {
  if (!Array.isArray(value) || value.length === 0) {
    errors.push(`${label} must be a non-empty array`);
    return;
  }
  value.forEach((raw, index) => {
    const item = `${label}[${index}]`;
    if (!isRecord(raw)) {
      errors.push(`${item} must be an object`);
      return;
    }
    if (!isNonEmptyString(raw.id)) errors.push(`${item}.id must be a non-empty string`);
    if (!isNonEmptyString(raw.command)) errors.push(`${item}.command must be a non-empty string`);
    if (!isRecord(raw.expected)) {
      errors.push(`${item}.expected must be an object`);
      return;
    }
    validateOutcome(raw.expected.visible, `${item}.expected.visible`, errors);
    validateOutcome(raw.expected.hidden, `${item}.expected.hidden`, errors);
  });
}

export function validateChallenge(value: unknown): string[] {
  const errors: string[] = [];
  if (!isRecord(value)) return ['challenge must be an object'];
  if (!isNonEmptyString(value.id)) errors.push('id must be a non-empty string');
  if (!isNonEmptyString(value.title)) errors.push('title must be a non-empty string');
  if (!['Beginner', 'Intermediate', 'Advanced'].includes(String(value.difficulty))) {
    errors.push('difficulty must be Beginner, Intermediate, or Advanced');
  }
  if (!isTrackName(value.track)) errors.push(`track must be one of: ${TRACK_NAMES.join(', ')}`);
  if (!Number.isInteger(value.order)) errors.push('order must be an integer');
  if (!isNonEmptyString(value.summary)) errors.push('summary must be a non-empty string');
  if (!isNonEmptyString(value.description)) errors.push('description must be a non-empty string');
  if (!isStringArray(value.objectives) || value.objectives.length === 0) {
    errors.push('objectives must be a non-empty string array');
  }
  if (!isStringArray(value.hints) || value.hints.length === 0) {
    errors.push('hints must be a non-empty string array');
  }
  if (!isRecord(value.fixtures)) {
    errors.push('fixtures must be an object');
  } else {
    if (!isStringMap(value.fixtures.visible) || Object.keys(value.fixtures.visible).length === 0) {
      errors.push('fixtures.visible must be a non-empty string map');
    }
    if (!isStringMap(value.fixtures.hidden) || Object.keys(value.fixtures.hidden).length === 0) {
      errors.push('fixtures.hidden must be a non-empty string map');
    }
  }
  if (!isRecord(value.normalization)) {
    errors.push('normalization must be an object');
  } else {
    if (!['preserve', 'sorted'].includes(String(value.normalization.line_order))) {
      errors.push('normalization.line_order must be preserve or sorted');
    }
    if (typeof value.normalization.numeric_tolerance !== 'number') {
      errors.push('normalization.numeric_tolerance must be a number');
    }
  }
  validateSolutionList(value.reference_solutions, 'reference_solutions', errors);
  validateSolutionList(value.valid_alternatives, 'valid_alternatives', errors);
  return errors;
}

export function validateLesson(value: unknown): string[] {
  const errors: string[] = [];
  if (!isRecord(value)) return ['lesson must be an object'];
  if (!isNonEmptyString(value.id)) errors.push('id must be a non-empty string');
  if (!isNonEmptyString(value.title)) errors.push('title must be a non-empty string');
  if (!isTrackName(value.track)) errors.push(`track must be one of: ${TRACK_NAMES.join(', ')}`);
  if (!Number.isInteger(value.order)) errors.push('order must be an integer');
  if (!Number.isInteger(value.minutes) || (value.minutes as number) <= 0) {
    errors.push('minutes must be a positive integer');
  }
  if (!isNonEmptyString(value.summary)) errors.push('summary must be a non-empty string');
  if (!isStringArray(value.objectives) || value.objectives.length === 0) {
    errors.push('objectives must be a non-empty string array');
  }
  if (!Array.isArray(value.sections) || value.sections.length === 0) {
    errors.push('sections must be a non-empty array');
  } else {
    value.sections.forEach((raw, index) => {
      const item = `sections[${index}]`;
      if (!isRecord(raw)) {
        errors.push(`${item} must be an object`);
        return;
      }
      if (!isNonEmptyString(raw.heading)) errors.push(`${item}.heading must be a non-empty string`);
      if (raw.paragraphs !== undefined && !isStringArray(raw.paragraphs)) {
        errors.push(`${item}.paragraphs must be a string array`);
      }
      if (raw.note !== undefined && typeof raw.note !== 'string') {
        errors.push(`${item}.note must be a string`);
      }
      if (raw.examples !== undefined) {
        if (!Array.isArray(raw.examples)) {
          errors.push(`${item}.examples must be an array`);
        } else {
          raw.examples.forEach((example, exampleIndex) => {
            const label = `${item}.examples[${exampleIndex}]`;
            if (!isRecord(example)) {
              errors.push(`${label} must be an object`);
              return;
            }
            if (!isNonEmptyString(example.command)) errors.push(`${label}.command must be a non-empty string`);
            if (example.output !== undefined && typeof example.output !== 'string') {
              errors.push(`${label}.output must be a string`);
            }
          });
        }
      }
    });
  }
  if (!isStringArray(value.keyPoints) || value.keyPoints.length === 0) {
    errors.push('keyPoints must be a non-empty string array');
  }
  if (!isStringArray(value.practiceChallenges)) {
    errors.push('practiceChallenges must be a string array');
  }
  if (value.practiceTerminal !== undefined && typeof value.practiceTerminal !== 'boolean') {
    errors.push('practiceTerminal must be a boolean');
  }
  return errors;
}

export function assertValidChallenge(value: unknown, label = 'challenge'): Challenge {
  const errors = validateChallenge(value);
  if (errors.length > 0) throw new Error(`invalid ${label}: ${errors.join('; ')}`);
  return value as Challenge;
}

export function listTrackNames(): TrackName[] {
  return [...TRACK_NAMES];
}

export function assertValidLesson(value: unknown, label = 'lesson'): Lesson {
  const errors = validateLesson(value);
  if (errors.length > 0) throw new Error(`invalid ${label}: ${errors.join('; ')}`);
  return value as Lesson;
}
