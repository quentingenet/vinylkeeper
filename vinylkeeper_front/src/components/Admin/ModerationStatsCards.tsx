import { Box, CircularProgress, Paper, Typography } from "@mui/material";
import { colors } from "@styles/colors";
import type { ModerationStats } from "@services/AdminApiService";
import { useTranslation } from "react-i18next";

interface Props {
  stats: ModerationStats | undefined;
  isLoading: boolean;
}

const STAT_CARDS = [
  { key: "total", color: "primary.main" },
  { key: "pending", color: colors.warning },
  { key: "approved", color: colors.success },
  { key: "rejected", color: colors.error },
] as const;

/** Suggested spots, spot reports and collection reports added up */
const addUp = (stats: ModerationStats | undefined) => {
  const reports = [stats?.place_reports, stats?.collection_reports];
  const sum = (own: number | undefined, key: "total" | "open" | "resolved" | "dismissed") =>
    reports.reduce((total, counts) => total + (counts?.[key] ?? 0), own ?? 0);
  return {
    total: sum(stats?.total, "total"),
    pending: sum(stats?.pending, "open"),
    approved: sum(stats?.approved, "resolved"),
    rejected: sum(stats?.rejected, "dismissed"),
  };
};

/** All there is to moderate in one line of figures. */
export default function ModerationStatsCards({ stats, isLoading }: Props) {
  const { t } = useTranslation("admin");
  const totals = addUp(stats);
  return (
    <Box sx={{ mb: 2 }}>
      <Box sx={{ display: "grid", gridTemplateColumns: { xs: "repeat(2, 1fr)", md: "repeat(4, 1fr)" }, gap: 1 }}>
        {STAT_CARDS.map(({ key, color }) => (
          <Paper
            key={key}
            sx={{
              bgcolor: colors.surface,
              color: colors.textLight,
              px: 1.5,
              py: 1,
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 1,
            }}
          >
            <Typography variant="body2" sx={{ color }}>
              {t(`stats.${key}`)}
            </Typography>
            <Typography data-testid={`stat-${key}`} sx={{ fontSize: "1.25rem", fontWeight: "bold" }}>
              {isLoading ? <CircularProgress size={18} /> : totals[key]}
            </Typography>
          </Paper>
        ))}
      </Box>
      <Typography variant="caption" component="p" sx={{ color: "text.secondary", mt: 0.5 }}>
        {t("stats.description")}
      </Typography>
    </Box>
  );
}
