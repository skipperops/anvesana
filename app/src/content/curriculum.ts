import { challenges, type Challenge } from './challenges';
import { lessons, type Lesson } from './lessons';
import { TRACKS, TRACK_NAMES, type TrackDefinition, type TrackName } from './schema';

export interface CurriculumTrack {
  name: TrackName;
  description: string;
  lessons: Lesson[];
  challenges: Challenge[];
}

/**
 * Pure catalog integrity validation: track membership comes from the central
 * schema enum, and IDs, orders, and cross-references must be unique/resolved.
 * Exported separately so tests can exercise malformed catalogs without
 * mutating authored content.
 */
export function collectCurriculumErrors(
  lessonList: readonly Pick<Lesson, 'id' | 'order' | 'track' | 'practiceChallenges'>[],
  challengeList: readonly Pick<Challenge, 'id' | 'order' | 'track'>[],
  trackDefs: readonly TrackDefinition[] = TRACKS,
): string[] {
  const errors: string[] = [];
  const trackNames = new Set<string>();
  for (const track of trackDefs) {
    if (!TRACK_NAMES.includes(track.name)) errors.push(`unknown track definition: ${track.name}`);
    if (trackNames.has(track.name)) errors.push(`duplicate curriculum track: ${track.name}`);
    trackNames.add(track.name);
  }
  for (const name of TRACK_NAMES) {
    if (!trackNames.has(name)) errors.push(`missing curriculum track definition: ${name}`);
  }

  const lessonIds = new Set<string>();
  const lessonOrders = new Set<number>();
  for (const lesson of lessonList) {
    if (lessonIds.has(lesson.id)) errors.push(`duplicate lesson id: ${lesson.id}`);
    lessonIds.add(lesson.id);
    if (lessonOrders.has(lesson.order)) errors.push(`duplicate lesson order: ${lesson.order}`);
    lessonOrders.add(lesson.order);
    if (!trackNames.has(lesson.track)) errors.push(`lesson ${lesson.id} has unknown track: ${lesson.track}`);
  }

  const challengeIds = new Set<string>();
  const challengeOrders = new Set<number>();
  for (const challenge of challengeList) {
    if (challengeIds.has(challenge.id)) errors.push(`duplicate challenge id: ${challenge.id}`);
    challengeIds.add(challenge.id);
    if (challengeOrders.has(challenge.order)) errors.push(`duplicate challenge order: ${challenge.order}`);
    challengeOrders.add(challenge.order);
    if (!trackNames.has(challenge.track)) {
      errors.push(`challenge ${challenge.id} has unknown track: ${challenge.track}`);
    }
  }

  for (const lesson of lessonList) {
    for (const challengeId of lesson.practiceChallenges) {
      if (!challengeIds.has(challengeId)) {
        errors.push(`lesson ${lesson.id} references unknown challenge: ${challengeId}`);
      }
    }
  }
  return errors;
}

function assertCurriculumIntegrity(): void {
  const errors = collectCurriculumErrors(lessons, challenges);
  if (errors.length > 0) throw new Error(`invalid curriculum: ${errors.join('; ')}`);
}

assertCurriculumIntegrity();

export const curriculumTracks: CurriculumTrack[] = TRACKS.map((definition) => ({
  ...definition,
  lessons: lessons.filter((lesson) => lesson.track === definition.name),
  challenges: challenges.filter((challenge) => challenge.track === definition.name),
}));

export const totalLessons = lessons.length;
export const totalChallenges = challenges.length;
