import { useEffect, useState } from "react";
import { Badge, Box, Fab, Fade, Tooltip } from "@mui/material";
import FilterListIcon from "@mui/icons-material/FilterList";
import { FILTERS_BUTTON_DELAY_MS } from "@components/SpinningNow/filtersButtonDelay";
import useDetectMobile from "@hooks/useDetectMobile";
import { colors } from "@styles/colors";
import { useTranslation } from "react-i18next";

const FADE_MS = 1500;

interface SpinningNowFiltersFabProps {
  /** Filters chosen, shown on the button since the filters themselves are folded away */
  activeCount: number;
  onClick: () => void;
}

/**
 * Opens the filters. Sits right above the "Add a record" button (AddRecordFab), on every screen size.
 * Rendered once the page is ready, it fades in a moment later.
 */
export default function SpinningNowFiltersFab({ activeCount, onClick }: SpinningNowFiltersFabProps) {
  const { t } = useTranslation("spinningNow");
  const { isMobile } = useDetectMobile();
  const label = t("filters.title");
  const [isShown, setIsShown] = useState(false);

  useEffect(() => {
    const timer = setTimeout(() => setIsShown(true), FILTERS_BUTTON_DELAY_MS);
    return () => clearTimeout(timer);
  }, []);

  return (
    <Fade in={isShown} timeout={FADE_MS}>
      <Box
        // The scrollbar compensation of the popups, so that the button does not jump when one opens
        className="mui-fixed"
        sx={{
          position: "fixed",
          zIndex: "fab",
          right: { xs: 16, md: 32 },
          bottom: { xs: "calc(88px + var(--safe-bottom))", md: 96 },
        }}
      >
        <Badge badgeContent={activeCount} color="error" overlap={isMobile ? "circular" : "rectangular"}>
          <Tooltip title={isMobile ? label : ""} placement="left">
            <Fab
              variant={isMobile ? "circular" : "extended"}
              aria-label={activeCount > 0 ? `${label} (${activeCount})` : label}
              aria-haspopup="dialog"
              onClick={onClick}
              sx={{
                // A Fab has its own z-index, higher than the badge: it would cover the count
                zIndex: 0,
                gap: 1,
                backgroundColor: colors.deep,
                color: "primary.main",
                border: `1px solid ${colors.gold}`,
                fontWeight: "bold",
                "&:hover": { backgroundColor: colors.raised },
              }}
            >
              <FilterListIcon />
              {!isMobile && label}
            </Fab>
          </Tooltip>
        </Badge>
      </Box>
    </Fade>
  );
}
