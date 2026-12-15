// The guess (spec 5.9): what to do with words typed or said, by rules, cheap and predictable.
// In Ask, "draw me…" draws and "read this aloud" reads; in Draw, a question is asked.

const LEAD = String.raw`^(?:(?:ok(?:ay)?|now|and|so|hey|please)[\s,]+)*(?:(?:can|could|would|will) you\s+)?(?:please\s+)?`;
const KIND = String.raw`(?:(?:a|an|the|some)\s+)?(?:picture|image|drawing|painting|sketch|illustration)s?\s+of\s+`;
const DRAW = [
  new RegExp(`${LEAD}(?:draw|paint|sketch|illustrate)\\b\\s*(?:me\\s+|us\\s+)?(?:${KIND})?(.+)$`, 'is'),
  new RegExp(`${LEAD}(?:make|create|generate)\\s+(?:me\\s+|us\\s+)?${KIND}(.+)$`, 'is'),
];
const SPEAK = new RegExp(`${LEAD}read\\s+(?:this|that|it)?\\s*(?:out\\s+loud|aloud)\\b[\\s:,.!?-]*(.*)$`, 'is');
const QUESTION = /\?\s*$|^(?:what|how|why|who|where|when|which|is|are|do|does|did|can|could|would|will|should|tell me|describe|explain)\b/i;

const subject = s => s.trim().replace(/[\s.!?,]+$/, '').replace(/,?\s+please$/i, '');

/** { mode: 'ask' | 'draw' | 'speak', text }: `text` is the picture's subject, or the words to read */
export function guess(words, pick = 'ask') {
  const t = words.trim();
  const drawn = DRAW.map(re => subject(t.match(re)?.[1] ?? '')).find(Boolean);
  if (pick === 'draw') return QUESTION.test(t) && !drawn ? { mode: 'ask', text: t } : { mode: 'draw', text: drawn || t };
  const read = t.match(SPEAK);
  if (read) return { mode: 'speak', text: read[1].trim() };
  return drawn ? { mode: 'draw', text: drawn } : { mode: 'ask', text: t };
}

/** a question about the picture: it goes with the picture to the model that reads pictures */
export function aboutPicture(q, pictureLast) {
  return /\b(?:picture|image|drawing|painting|sketch|photo)s?\b|\b(?:describe|about|in|of)\s+(?:it|this|that)\b|\blooks?\s+like\b|\bdo you see\b/i.test(q)
    || (pictureLast && /\b(?:it|this|that|you think)\b/i.test(q));
}
