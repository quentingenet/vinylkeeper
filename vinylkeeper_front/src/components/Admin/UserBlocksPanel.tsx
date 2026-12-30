import {
  Alert,
  Box,
  CircularProgress,
  Paper,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  Typography,
} from "@mui/material";
import { Block } from "@mui/icons-material";
import { useQuery } from "@tanstack/react-query";
import { adminApiService } from "@services/AdminApiService";
import { queryKeys } from "@utils/queryKeys";
import { ADMIN_LIVE_QUERY, formatDate } from "@components/Admin/adminUtils";
import { colors } from "@styles/colors";
import { useTranslation } from "react-i18next";

const COLUMNS = ["blocker", "blocked", "date"] as const;

/** The latest blocks between members: who blocked whom, and when. Nobody is told by mail. */
export default function UserBlocksPanel() {
  const { t } = useTranslation("admin");
  const blocks = useQuery({
    queryKey: queryKeys.moderation.userBlocks(),
    queryFn: () => adminApiService.getUserBlocks(),
    ...ADMIN_LIVE_QUERY,
  });

  return (
    <Paper sx={{ bgcolor: colors.surface, color: colors.textLight, p: { xs: 1.5, sm: 2 }, mb: 4 }}>
      <Box sx={{ display: "flex", alignItems: "center", gap: 1, mb: 1 }}>
        <Block sx={{ color: "primary.main" }} />
        <Typography variant="h5" sx={{ color: "primary.main", fontSize: { xs: "1.25rem", sm: "1.5rem" } }}>
          {t("userBlocks.title", { total: blocks.data?.length ?? 0 })}
        </Typography>
      </Box>
      <Typography variant="body2" sx={{ color: "text.secondary", mb: 2 }}>
        {t("userBlocks.description")}
      </Typography>

      {blocks.isError && <Alert severity="error">{t("userBlocks.loadError")}</Alert>}
      {blocks.isPending && (
        <Box sx={{ display: "flex", justifyContent: "center", p: 2 }}>
          <CircularProgress aria-label={t("userBlocks.loading")} />
        </Box>
      )}
      {blocks.data && blocks.data.length === 0 && (
        <Typography variant="body2" sx={{ color: colors.textLight }}>
          {t("userBlocks.empty")}
        </Typography>
      )}
      {blocks.data && blocks.data.length > 0 && (
        <Box sx={{ overflowX: "auto" }}>
          <Table size="small">
            <TableHead>
              <TableRow>
                {COLUMNS.map((column) => (
                  <TableCell key={column} sx={{ color: "primary.main", fontWeight: "bold" }}>
                    {t(`userBlocks.columns.${column}`)}
                  </TableCell>
                ))}
              </TableRow>
            </TableHead>
            <TableBody>
              {blocks.data.map((block) => (
                <TableRow key={`${block.blocker_username}-${block.blocked_username}`}>
                  <TableCell sx={{ color: colors.textLight }}>{block.blocker_username}</TableCell>
                  <TableCell sx={{ color: colors.textLight }}>{block.blocked_username}</TableCell>
                  <TableCell sx={{ color: colors.textLight }}>{formatDate(block.blocked_at)}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </Box>
      )}
    </Paper>
  );
}
