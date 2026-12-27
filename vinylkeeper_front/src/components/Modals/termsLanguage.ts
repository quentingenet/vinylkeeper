import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { currentLanguage, type AppLanguage } from "@utils/i18n";

// The day of the latest version of the terms, as YYYY-MM-DD: shown in the words of each language
export const TERMS_LAST_UPDATED = "2026-12-27";

/** The date of the terms in the words of their language: "27 December 2026", "27 décembre 2026". */
export function formatTermsDate(language: AppLanguage): string {
  const locale = language === "en" ? "en-GB" : language;
  return new Intl.DateTimeFormat(locale, {
    day: "numeric",
    month: "long",
    year: "numeric",
  }).format(new Date(`${TERMS_LAST_UPDATED}T12:00:00`));
}

/** The language the terms are read in: the one of the interface at first, then the one picked. */
export function useTermsLanguage() {
  return useState<AppLanguage>(currentLanguage);
}

/** The translator of the terms in their language, whatever the language of the interface. */
export function useTermsTranslation(language: AppLanguage) {
  const { i18n } = useTranslation("terms");
  return useMemo(() => i18n.getFixedT(language, "terms"), [i18n, language]);
}
