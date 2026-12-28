import { useState } from "react";
import { IconButton, Tooltip } from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import ListenMenu from "@components/Modals/ListenMenu";
import { streamingQuery } from "@services/MusicStreamingService";
import { colors } from "@styles/colors";
import { useTranslation } from "react-i18next";

interface ListenMenuButtonProps {
  itemTitle: string;
  itemArtist: string;
  itemType: "album" | "artist";
}

/** Round play button: its menu opens the record or the artist in a music app. */
export default function ListenMenuButton({ itemTitle, itemArtist, itemType }: ListenMenuButtonProps) {
  const { t } = useTranslation("records");
  const [anchorEl, setAnchorEl] = useState<HTMLElement | null>(null);

  return (
    <>
      <Tooltip title={t("streaming.listen")}>
        <IconButton
          aria-label={t("streaming.listen")}
          aria-haspopup="menu"
          aria-expanded={anchorEl !== null}
          onClick={(event) => setAnchorEl(event.currentTarget)}
          sx={{
            width: 48,
            height: 48,
            backgroundColor: "primary.main",
            color: colors.deep,
            "&:hover": { backgroundColor: colors.goldHover },
          }}
        >
          <PlayArrowIcon sx={{ fontSize: 32 }} />
        </IconButton>
      </Tooltip>
      <ListenMenu
        anchorEl={anchorEl}
        onClose={() => setAnchorEl(null)}
        query={streamingQuery(itemTitle, itemArtist, itemType)}
      />
    </>
  );
}
