export interface HudCardView {
  headline: string;
  answer: string;
  talkingPoint: string;
  sourceRef: string;
  confidence: string;
  empty: boolean;
  offline: boolean;
  cloudStt: boolean;
}

export function headlineWords(headline: string): number {
  return headline.trim().split(/\s+/).filter(Boolean).length;
}

export function fitsGlance(card: HudCardView): boolean {
  if (card.empty) return true;
  const sentences = card.answer.split(/[.!?]/).filter((part) => part.trim().length > 0).length;
  return headlineWords(card.headline) <= 8 && sentences <= 2 && !card.talkingPoint.includes("\n");
}
