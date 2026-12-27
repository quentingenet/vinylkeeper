import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, cleanup, fireEvent, within } from "@testing-library/react";
import ModalTermsVinylKeeper from "@components/Modals/ModalTermsVinylKeeper";
import { TERMS_LAST_UPDATED, formatTermsDate } from "@components/Modals/termsLanguage";
import i18n, { SUPPORTED_LANGUAGES } from "@utils/i18n";

afterEach(cleanup);

interface TermsText {
  intro: string;
  available: string;
  sourceCode: string;
  sections: { title: string; paragraphs: string[] }[];
}

const termsText = (language: string) => (i18n.getResourceBundle(language, "terms") as { text: TermsText }).text;
// The links and the values of a text: every translation must keep the same ones
const markers = (text: string) => [...(text.match(/<\/?\w+>|\{\{\w+\}\}/g) ?? [])].sort();

describe("ModalTermsVinylKeeper", () => {
  it("tells that the dashboard shows the latest additions of every collection, private ones too", () => {
    render(<ModalTermsVinylKeeper openTermsModal setOpenTermsModal={vi.fn()} />);

    expect(
      screen.getByText(
        /The latest records and artists added by members, with the username of who added them, appear on the dashboard of every member, whether the collection they were added to is public or private\./
      )
    ).toBeInTheDocument();
  });

  it("is dated of the version that tells it, in the words of its language", () => {
    render(<ModalTermsVinylKeeper openTermsModal setOpenTermsModal={vi.fn()} />);

    expect(TERMS_LAST_UPDATED).toBe("2026-12-27");
    expect(screen.getByText("Last updated: 27 December 2026")).toBeInTheDocument();
    expect(formatTermsDate("fr")).toBe("27 décembre 2026");
  });

  it("no longer says that only the English version applies", () => {
    render(<ModalTermsVinylKeeper openTermsModal setOpenTermsModal={vi.fn()} />);

    expect(screen.queryByText(/only version that applies/i)).not.toBeInTheDocument();
    for (const language of SUPPORTED_LANGUAGES) {
      expect(i18n.getResourceBundle(language, "terms")).not.toHaveProperty("englishOnly");
    }
  });

  it("is read in the language picked, while the interface keeps its own", () => {
    render(<ModalTermsVinylKeeper openTermsModal setOpenTermsModal={vi.fn()} />);

    const picker = screen.getByRole("group", { name: "Read in" });
    fireEvent.click(within(picker).getByText("Français"));

    expect(screen.getByText("7. Données personnelles (RGPD)")).toBeInTheDocument();
    expect(screen.getByText("Dernière mise à jour : 27 décembre 2026")).toBeInTheDocument();
    expect(
      within(screen.getByRole("group", { name: "Lire en" })).getByRole("button", { name: "Français" })
    ).toHaveAttribute("aria-pressed", "true");
    expect(i18n.language).toBe("en");
  });

  it("keeps the links in every language", () => {
    render(<ModalTermsVinylKeeper openTermsModal setOpenTermsModal={vi.fn()} />);
    fireEvent.click(within(screen.getByRole("group", { name: "Read in" })).getByText("Deutsch"));

    expect(screen.getAllByRole("link", { name: "vinylkeeper@quentingenet.fr" }).length).toBeGreaterThan(0);
    expect(screen.getByRole("link", { name: "www.cnil.fr" })).toHaveAttribute("href", "https://www.cnil.fr");
    expect(screen.getByText(/This application uses Discogs’ API/)).toBeInTheDocument();
  });

  it.each(SUPPORTED_LANGUAGES.filter((language) => language !== "en"))(
    "%s has the sections, paragraphs and links of the English terms",
    (language) => {
      const english = termsText("en");
      const translated = termsText(language);

      for (const key of ["intro", "available", "sourceCode"] as const) {
        expect(markers(translated[key])).toEqual(markers(english[key]));
      }
      expect(translated.sections.map((section) => section.paragraphs.length)).toEqual(
        english.sections.map((section) => section.paragraphs.length)
      );
      translated.sections.forEach((section, sectionIndex) =>
        section.paragraphs.forEach((paragraph, paragraphIndex) => {
          const source = english.sections[sectionIndex].paragraphs[paragraphIndex];
          expect({ sectionIndex, paragraphIndex, markers: markers(paragraph) }).toEqual({
            sectionIndex,
            paragraphIndex,
            markers: markers(source),
          });
          // Same numbering as the English article
          expect(paragraph.startsWith(source.match(/^\d+\.\d+\./)?.[0] ?? "")).toBe(true);
        })
      );
    }
  );
});
