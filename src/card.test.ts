import { describe, expect, it } from "vitest";
import { fitsGlance, type HudCardView } from "./card";

const card = (headline: string): HudCardView => ({
  headline,
  answer: "We support a single-tenant VPC.",
  talkingPoint: "Offer the architecture brief.",
  sourceRef: "security.md",
  confidence: "high",
  empty: false,
  offline: false,
  cloudStt: false,
});

describe("glanceable card", () => {
  it("accepts a short headline and an empty hud", () => {
    expect(fitsGlance(card("On-prem is supported"))).toBe(true);
    expect(fitsGlance({ ...card(""), empty: true })).toBe(true);
  });

  it("rejects a headline over eight words", () => {
    expect(fitsGlance(card("one two three four five six seven eight nine"))).toBe(false);
  });
});
