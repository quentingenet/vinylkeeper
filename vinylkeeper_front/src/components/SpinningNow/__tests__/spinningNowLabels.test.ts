import { describe, it, expect } from "vitest";
import { albumTitleOnly, formatDecade, formatMoodName } from "@components/SpinningNow/spinningNowLabels";
import { buildSpinningNowQuery } from "@services/SpinningNowApiService";

describe("spinning now labels", () => {
  it("formats mood names", () => {
    expect(formatMoodName("laid_back")).toBe("Laid back");
    expect(formatMoodName("calm")).toBe("Calm");
  });

  it("formats decades", () => {
    expect(formatDecade(1970)).toBe("1970s");
  });

  it("keeps the title part of 'Artist - Title'", () => {
    expect(albumTitleOnly("AC/DC - Highway To Hell")).toBe("Highway To Hell");
    expect(albumTitleOnly("Artist - Live - Part 1")).toBe("Live - Part 1");
    expect(albumTitleOnly("No separator")).toBe("No separator");
    expect(albumTitleOnly(null)).toBe("");
  });
});

const MINE = { scope: "mine", hideOwned: false } as const;
const NO_FILTERS = { moods: [], eras: [], genres: [], collections: [] };

describe("buildSpinningNowQuery", () => {
  it("repeats keys for list filters, as the API expects", () => {
    const query = buildSpinningNowQuery(
      { moods: ["calm", "laid_back"], eras: [1970], genres: ["Funk / Soul"], collections: [7, 8] },
      MINE,
      12
    );

    expect(query).toBe(
      "moods=calm&moods=laid_back&eras=1970&genres=Funk+%2F+Soul&collections=7&collections=8&limit=12"
    );
  });

  it("sends only the limit without filters, on the user's own records", () => {
    expect(buildSpinningNowQuery(NO_FILTERS, MINE, 1)).toBe("limit=1");
  });

  it("asks the community without collections, hiding owned records only when asked", () => {
    const filters = { ...NO_FILTERS, moods: ["calm"], collections: [7] };

    expect(buildSpinningNowQuery(filters, { scope: "community", hideOwned: false }, 12)).toBe(
      "moods=calm&scope=community&limit=12"
    );
    expect(buildSpinningNowQuery(filters, { scope: "community", hideOwned: true }, 12)).toBe(
      "moods=calm&scope=community&hide_owned=true&limit=12"
    );
  });

  it("sends the seed and the page of a shuffle", () => {
    expect(buildSpinningNowQuery(NO_FILTERS, MINE, 12, { seed: "a1b2", page: 3 })).toBe(
      "limit=12&seed=a1b2&page=3"
    );
  });
});
