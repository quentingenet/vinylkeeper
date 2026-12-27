import type { ReactNode } from "react";
import { Box, Chip, Modal, Typography, Button, Link } from "@mui/material";
import { colors } from "@styles/colors";
import { DISCOGS_DISCLAIMER } from "@utils/discogsLinks";
import { LANGUAGE_NAMES, SUPPORTED_LANGUAGES, type AppLanguage } from "@utils/i18n";
import { Trans, useTranslation } from "react-i18next";
import { formatTermsDate, useTermsLanguage, useTermsTranslation } from "./termsLanguage";

// The popup has a light background: its links take the color of the text around them (black),
// underlined, whatever the theme of the page opening it (the gold primary is unreadable on it)
const readableLink = { color: "inherit", underline: "always", sx: { fontWeight: 600 } } as const;

export const CONTACT_EMAIL = "vinylkeeper@quentingenet.fr";

const ExternalLink = ({ href, children }: { href: string; children?: ReactNode }) => (
  <Link {...readableLink} href={href} target="_blank" rel="noopener noreferrer">
    {children}
  </Link>
);

// The tags of the texts of terms.json ("<mail>{{email}}</mail>") and the links they become
const TERMS_LINKS = {
  mail: <Link {...readableLink} href={`mailto:${CONTACT_EMAIL}`} />,
  hostinger: <ExternalLink href="https://www.hostinger.com" />,
  netlify: <ExternalLink href="https://www.netlify.com" />,
  netlifyMail: <Link {...readableLink} href="mailto:privacy@netlify.com" />,
  cnil: <ExternalLink href="https://www.cnil.fr" />,
  discogs: <ExternalLink href="https://www.discogs.com" />,
  site: <ExternalLink href="https://vinylkeeper.org" />,
  github: <ExternalLink href="https://github.com/quentingenet/vinylkeeper" />,
};

// The Discogs statement keeps the English words Discogs asks for, in every language
const TERMS_VALUES = { email: CONTACT_EMAIL, discogsDisclaimer: DISCOGS_DISCLAIMER };

interface TermsSection {
  title: string;
  paragraphs: string[];
}

/** Picks the language of the terms only: the interface keeps its own. */
export function TermsLanguagePicker({
  value,
  onChange,
}: {
  value: AppLanguage;
  onChange: (language: AppLanguage) => void;
}) {
  const t = useTermsTranslation(value);
  return (
    <Box
      role="group"
      aria-label={t("readIn")}
      sx={{ display: "flex", flexWrap: "wrap", gap: 0.75, justifyContent: "center", alignItems: "center", mt: 1.5 }}
    >
      <Typography variant="body2" sx={{ color: "black" }}>
        {t("readIn")}
      </Typography>
      {SUPPORTED_LANGUAGES.map((code) => {
        const selected = code === value;
        return (
          <Chip
            key={code}
            size="small"
            lang={code}
            label={LANGUAGE_NAMES[code]}
            onClick={() => onChange(code)}
            aria-pressed={selected}
            variant={selected ? "filled" : "outlined"}
            sx={{
              color: selected ? "white" : "black",
              bgcolor: selected ? colors.black : "transparent",
              borderColor: colors.black,
              "&:hover": { bgcolor: selected ? colors.black : "rgba(0, 0, 0, 0.08)" },
            }}
          />
        );
      })}
    </Box>
  );
}

/**
 * The terms and the privacy notice, as one text: shown in the popup of the footer and, for whoever
 * needs an address to link to (the app stores ask for one), on the public page /terms.
 */
export function TermsContent({ language }: { language: AppLanguage }) {
  const t = useTermsTranslation(language);
  const sections = t("text.sections", { returnObjects: true }) as TermsSection[];
  const text = (key: string) => <Trans t={t} i18nKey={key} values={TERMS_VALUES} components={TERMS_LINKS} />;

  return (
    <Box lang={language}>
      <Typography sx={{ color: "black", fontWeight: 700 }}>{text("text.intro")}</Typography>

      <Typography sx={{ mt: 2, textAlign: "center", color: "black" }}>
        {text("text.available")}
        <br />
        {text("text.sourceCode")}
      </Typography>
      <Typography sx={{ mt: 1, textAlign: "center", color: "black", fontStyle: "italic" }}>
        {t("lastUpdated", { date: formatTermsDate(language) })}
      </Typography>

      {sections.map((section, sectionIndex) => (
        <Box key={sectionIndex} component="section" sx={{ mt: 2.5 }}>
          <Typography component="h3" sx={{ color: "black", fontWeight: 700 }}>
            {section.title}
          </Typography>
          {section.paragraphs.map((_, paragraphIndex) => (
            <Typography key={paragraphIndex} variant="body2" sx={{ color: "black", mt: 0.75 }}>
              {text(`text.sections.${sectionIndex}.paragraphs.${paragraphIndex}`)}
            </Typography>
          ))}
        </Box>
      ))}
    </Box>
  );
}

interface ModalTermsVinylKeeperProps {
  setOpenTermsModal: (value: boolean) => void;
  openTermsModal: boolean;
}

export default function ModalTermsVinylKeeper(props: ModalTermsVinylKeeperProps) {
  const { t } = useTranslation("terms");
  const { setOpenTermsModal, openTermsModal } = props;
  const [language, setLanguage] = useTermsLanguage();
  const termsT = useTermsTranslation(language);

  const handleClose = () => setOpenTermsModal(false);

  const style = {
    position: "absolute",
    top: "50%",
    left: "50%",
    overflowY: "scroll",
    transform: "translate(-50%, -50%)",
    width: { xs: "80%", sm: "60%", md: "50%", lg: "40%", xl: "30%" },
    maxHeight: "50%",
    bgcolor: colors.offWhite,
    border: `2px solid ${colors.black}`,
    boxShadow: 24,
    opacity: 0.8,
    p: 2,
  };

  return (
    <Modal
      open={openTermsModal}
      onClose={handleClose}
      aria-labelledby="terms-modal-title"
      aria-describedby="terms-modal-description"
      disableAutoFocus
      disableEnforceFocus
    >
      <Box sx={style}>
        <Typography id="terms-modal-title" variant="h6" component="h2" sx={{ color: "black", textAlign: "center" }}>
          {termsT("modalTitle")}
        </Typography>
        <TermsLanguagePicker value={language} onChange={setLanguage} />

        <Box id="terms-modal-description" sx={{ mt: 2, color: "black" }}>
          <TermsContent language={language} />
        </Box>

        <Box sx={{ mt: 3, display: "flex", justifyContent: "center", alignItems: "center" }}>
          <Button variant="contained" onClick={handleClose} sx={{ color: "white", px: 4, py: 1 }}>
            {t("common:actions.understood")}
          </Button>
        </Box>
      </Box>
    </Modal>
  );
}
