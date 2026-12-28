import { Button, Dialog, DialogActions, DialogContent, DialogTitle, IconButton, Typography } from "@mui/material";
import CloseIcon from "@mui/icons-material/Close";
import FilterChipGroup from "@components/SpinningNow/FilterChipGroup";
import SpinningNowScopeToggle from "@components/SpinningNow/SpinningNowScopeToggle";
import { formatDecade, formatMoodName } from "@components/SpinningNow/spinningNowLabels";
import useDetectMobile from "@hooks/useDetectMobile";
import { useNativeBackButton } from "@hooks/useNativeBackButton";
import type { useSpinningNow } from "@hooks/useSpinningNow";
import type { SpinningNowOptions } from "@models/ISpinningNow";
import { useTranslation } from "react-i18next";

interface SpinningNowFiltersDialogProps {
  open: boolean;
  onClose: () => void;
  options: SpinningNowOptions;
  spinningNow: ReturnType<typeof useSpinningNow>;
}

/** Where the records come from and what they must match. Each choice applies at once to the page behind. */
export default function SpinningNowFiltersDialog({
  open,
  onClose,
  options,
  spinningNow,
}: SpinningNowFiltersDialogProps) {
  const { t } = useTranslation("spinningNow");
  const { isMobile } = useDetectMobile();
  useNativeBackButton(onClose, open);

  const { filters, source, shownSource, hasFilters, hasAlbums, resultsQuery } = spinningNow;
  const { moods, eras, genres, collections } = options;
  // Albums just added (or not yet found on Discogs) have no tags until enriched
  const hasFilterOptions = moods.length + eras.length + genres.length > 0;
  const total = hasAlbums ? (resultsQuery.data?.total ?? 0) : 0;

  return (
    <Dialog
      open={open}
      onClose={onClose}
      fullScreen={isMobile}
      fullWidth
      maxWidth="sm"
      // The scrollbar of the page stays: taking it away shifts what is behind (phones have none to lose)
      disableScrollLock={!isMobile}
      aria-labelledby="spinning-now-filters-title"
      // Held at the top: the buttons stay in place when the list of filters gets longer or shorter
      sx={{ "& .MuiDialog-container": { alignItems: "flex-start" } }}
    >
      <DialogTitle
        id="spinning-now-filters-title"
        sx={{ color: "primary.main", display: "flex", justifyContent: "space-between", alignItems: "center" }}
      >
        {t("filters.title")}
        <IconButton aria-label={t("common:actions.close")} onClick={onClose} sx={{ color: "text.primary" }}>
          <CloseIcon />
        </IconButton>
      </DialogTitle>
      <DialogContent sx={{ overscrollBehavior: "contain" }}>
        <SpinningNowScopeToggle
          source={source}
          collectionsCount={collections.length}
          onScopeChange={spinningNow.changeScope}
          onHideOwnedChange={spinningNow.changeHideOwned}
        />
        {hasAlbums && (
          <>
            {!hasFilterOptions && (
              <Typography variant="body2" sx={{ color: "text.secondary", textAlign: "center" }}>
                {t("notAnalysed")}
              </Typography>
            )}
            <FilterChipGroup
              title={t("filters.mood")}
              options={moods.map((m) => ({
                value: m.name,
                label: formatMoodName(m.name),
                count: m.albums_count,
                tooltip: m.description,
              }))}
              selected={filters.moods}
              onToggle={spinningNow.toggleMood}
              defaultExpanded={!isMobile}
            />
            <FilterChipGroup
              title={t("filters.era")}
              options={eras.map((e) => ({ value: e.decade, label: formatDecade(e.decade), count: e.albums_count }))}
              selected={filters.eras}
              onToggle={spinningNow.toggleEra}
              defaultExpanded={!isMobile}
            />
            <FilterChipGroup
              title={t("filters.genre")}
              options={genres.map((g) => ({ value: g.name, label: g.name, count: g.albums_count }))}
              selected={filters.genres}
              onToggle={spinningNow.toggleGenre}
              defaultExpanded={!isMobile}
            />
            {/* Choosing among collections only makes sense among the user's own, at least two of them */}
            {shownSource.scope === "mine" && collections.length > 1 && (
              <FilterChipGroup
                title={t("filters.collection")}
                options={collections.map((c) => ({ value: c.id, label: c.name, count: c.albums_count }))}
                selected={filters.collections}
                onToggle={spinningNow.toggleCollection}
                defaultExpanded={!isMobile}
              />
            )}
          </>
        )}
      </DialogContent>
      <DialogActions sx={{ px: 3, py: 2 }}>
        {hasFilters && (
          <Button variant="text" onClick={spinningNow.clearFilters}>
            {t("clear")}
          </Button>
        )}
        <Button variant="contained" onClick={onClose}>
          {total > 0 ? t("filters.show", { count: total }) : t("common:actions.close")}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
