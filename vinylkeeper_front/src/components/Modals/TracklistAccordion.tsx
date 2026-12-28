import { useState } from "react";
import {
  Typography,
  Accordion,
  AccordionSummary,
  AccordionDetails,
  List,
  ListItem,
  ListItemButton,
  ListItemText,
} from "@mui/material";
import ExpandMoreIcon from "@mui/icons-material/ExpandMore";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import ListenMenu from "@components/Modals/ListenMenu";
import { trackStreamingQuery } from "@services/MusicStreamingService";
import { colors } from "@styles/colors";
import { useTranslation } from "react-i18next";

interface Track {
  position: string;
  title: string;
  duration: string;
}

interface TracklistAccordionProps {
  tracklist: Track[];
  /** Searched with the title of the track in the music apps */
  artist: string;
}

/** Discogs lists the headings of a side or a disc among the tracks, without position nor duration */
const isHeading = (track: Track) => !track.position && !track.duration;

export default function TracklistAccordion({ tracklist, artist }: TracklistAccordionProps) {
  const { t } = useTranslation("records");
  const [anchorEl, setAnchorEl] = useState<HTMLElement | null>(null);
  const [query, setQuery] = useState("");

  return (
    <Accordion
      sx={{
        backgroundColor: colors.surface,
        color: colors.textLight,
        mb: 2,
        "&:before": { display: "none" },
        "& .MuiAccordionSummary-root": {
          backgroundColor: colors.deep,
          color: "primary.main",
          fontWeight: "bold",
        },
        "& .MuiAccordionSummary-expandIconWrapper": { color: "primary.main" },
        "& .MuiAccordionDetails-root": { backgroundColor: colors.panel },
      }}
    >
      <AccordionSummary expandIcon={<ExpandMoreIcon />}>
        <Typography variant="subtitle1" sx={{ fontWeight: "bold" }}>
          {t("tracklist.title")}
        </Typography>
      </AccordionSummary>
      <AccordionDetails>
        <List sx={{ maxHeight: 200, overflow: "auto", p: 0 }}>
          {tracklist.map((track, index) => {
            const text = (
              <ListItemText
                primary={
                  <Typography sx={{ color: colors.textLight }}>
                    {track.position} {track.title}
                  </Typography>
                }
                secondary={
                  <Typography sx={{ color: colors.textMuted }}>
                    {track.duration}
                  </Typography>
                }
              />
            );
            return isHeading(track) ? (
              <ListItem key={index} sx={{ py: 0.5, px: 1 }}>
                {text}
              </ListItem>
            ) : (
              <ListItem key={index} disablePadding>
                <ListItemButton
                  aria-haspopup="menu"
                  onClick={(event) => {
                    setQuery(trackStreamingQuery(track.title, artist));
                    setAnchorEl(event.currentTarget);
                  }}
                  sx={{ py: 0.5, px: 1, gap: 1, borderRadius: 1 }}
                >
                  {text}
                  <PlayArrowIcon sx={{ color: "primary.main" }} />
                </ListItemButton>
              </ListItem>
            );
          })}
        </List>
        <ListenMenu anchorEl={anchorEl} onClose={() => setAnchorEl(null)} query={query} />
      </AccordionDetails>
    </Accordion>
  );
}
