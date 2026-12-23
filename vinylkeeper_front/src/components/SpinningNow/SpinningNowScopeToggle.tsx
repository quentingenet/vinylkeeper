import { Box, Collapse, FormControlLabel, Switch, ToggleButton, ToggleButtonGroup } from "@mui/material";
import { useTranslation } from "react-i18next";
import type { SpinningNowScope, SpinningNowSource } from "@models/ISpinningNow";

interface SpinningNowScopeToggleProps {
  source: SpinningNowSource;
  /** The user's collections holding records: "My collection" or "My collections" */
  collectionsCount: number;
  onScopeChange: (scope: SpinningNowScope) => void;
  onHideOwnedChange: (hideOwned: boolean) => void;
}

/** Where the records come from: the user's own collections, or the whole community. */
export default function SpinningNowScopeToggle({
  source,
  collectionsCount,
  onScopeChange,
  onHideOwnedChange,
}: SpinningNowScopeToggleProps) {
  const { t } = useTranslation("spinningNow");

  return (
    <Box sx={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 1, mb: 3 }}>
      <ToggleButtonGroup
        exclusive
        size="small"
        color="primary"
        value={source.scope}
        // A click on the selected button gives null: one of the two stays selected
        onChange={(_event, next: SpinningNowScope | null) => {
          if (next) onScopeChange(next);
        }}
        aria-label={t("scope.label")}
      >
        {/* Without any collection yet, still "My collection" */}
        <ToggleButton value="mine">{t("scope.mine", { count: Math.max(1, collectionsCount) })}</ToggleButton>
        <ToggleButton value="community">{t("scope.community")}</ToggleButton>
      </ToggleButtonGroup>
      {/* Opens and closes smoothly: the content below slides instead of jumping */}
      <Collapse in={source.scope === "community"} unmountOnExit>
        <FormControlLabel
          control={
            <Switch
              size="small"
              checked={source.hideOwned}
              onChange={(event) => onHideOwnedChange(event.target.checked)}
            />
          }
          label={t("hideOwned")}
          slotProps={{ typography: { variant: "body2", sx: { color: "text.secondary" } } }}
        />
      </Collapse>
    </Box>
  );
}
