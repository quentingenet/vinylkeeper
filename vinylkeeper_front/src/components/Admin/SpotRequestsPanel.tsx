import { useState } from "react";
import {
  Alert,
  Box,
  CircularProgress,
  IconButton,
  Paper,
  Snackbar,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TablePagination,
  TableRow,
} from "@mui/material";
import { Delete, Edit, Visibility } from "@mui/icons-material";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { queryKeys } from "@utils/queryKeys";
import { adminApiService, type ModerationRequest } from "@services/AdminApiService";
import { useModerationActions } from "@hooks/useModerationActions";
import { useModerationStats } from "@hooks/useModerationStats";
import AdminSpotEditDialog from "@components/Admin/AdminSpotEditDialog";
import AdminViewToggle from "@components/Admin/AdminViewToggle";
import ModerationDetailDialog from "@components/Admin/ModerationDetailDialog";
import RemoveSpotDialog from "@components/Admin/RemoveSpotDialog";
import { ADMIN_LIVE_QUERY, formatDate, getStatusChip, tablePaginationSx } from "@components/Admin/adminUtils";
import { colors } from "@styles/colors";
import { useTranslation } from "react-i18next";

type RequestView = "pending" | "all";

const ROWS_PER_PAGE_OPTIONS = [10, 25, 50];
const COLUMNS: Record<RequestView, string[]> = {
  pending: ["spot", "city", "user", "date", "actions"],
  all: ["spot", "city", "user", "status", "date", "updated", "actions"],
};
const headCellSx = { color: "primary.main", fontWeight: "bold" };
const cellSx = { color: colors.textLight };

/** A spot taken off the map keeps its row, for the history */
const statusOf = ({ place, status }: ModerationRequest) =>
  place?.is_valid === false && status?.name !== "rejected" ? "removed" : (status?.name ?? "unknown");

/** The spots suggested by members: those waiting for a decision, or all of them. */
export default function SpotRequestsPanel() {
  const { t } = useTranslation("admin");
  const [view, setView] = useState<RequestView>("pending");
  const [page, setPage] = useState(0);
  const [rowsPerPage, setRowsPerPage] = useState(ROWS_PER_PAGE_OPTIONS[0]);
  const { data: stats } = useModerationStats();
  const actions = useModerationActions();

  const pending = useQuery({
    queryKey: queryKeys.moderation.pendingList(page + 1, rowsPerPage),
    queryFn: () => adminApiService.getPendingModerationRequests(page + 1, rowsPerPage),
    enabled: view === "pending",
    placeholderData: keepPreviousData,
    ...ADMIN_LIVE_QUERY,
  });
  const all = useQuery({
    queryKey: queryKeys.moderation.list(page + 1, rowsPerPage),
    queryFn: () => adminApiService.getModerationRequests(page + 1, rowsPerPage),
    enabled: view === "all",
    placeholderData: keepPreviousData,
    ...ADMIN_LIVE_QUERY,
  });
  const requests = view === "pending" ? pending : all;

  // The last request of a page was decided
  const lastPage = Math.max(0, Math.ceil((requests.data?.total ?? 0) / rowsPerPage) - 1);
  if (requests.data && !requests.isPlaceholderData && page > lastPage) setPage(lastPage);

  const showView = (next: RequestView) => {
    setView(next);
    setPage(0);
  };

  return (
    <Box>
      <Snackbar
        open={actions.feedback.open}
        autoHideDuration={4500}
        onClose={actions.closeFeedback}
        anchorOrigin={{ vertical: "top", horizontal: "center" }}
      >
        <Alert severity={actions.feedback.severity} variant="filled" onClose={actions.closeFeedback} sx={{ width: "100%" }}>
          {actions.feedback.message}
        </Alert>
      </Snackbar>

      <AdminViewToggle
        label={t("requests.shown")}
        value={view}
        onChange={showView}
        views={[
          { value: "pending", label: t("requests.pending", { count: stats?.pending ?? 0 }) },
          { value: "all", label: t("requests.all", { count: stats?.total ?? 0 }) },
        ]}
      />

      {requests.isError && <Alert severity="error" sx={{ mb: 2 }}>{t("page.loadError")}</Alert>}
      {actions.moderationActionError && (
        <Alert severity="error" sx={{ mb: 2 }}>{actions.moderationActionError}</Alert>
      )}
      {requests.isPending && (
        <Box sx={{ display: "flex", justifyContent: "center", p: 4 }}>
          <CircularProgress />
        </Box>
      )}
      {requests.data?.items.length === 0 && (
        <Alert severity="info">{view === "pending" ? t("page.noPending") : t("requests.none")}</Alert>
      )}
      {requests.data && requests.data.items.length > 0 && (
        <Paper sx={{ bgcolor: colors.surface }}>
          <TableContainer>
            <Table size="small" sx={{ whiteSpace: "nowrap" }}>
              <TableHead>
                <TableRow>
                  {COLUMNS[view].map((column) => (
                    <TableCell key={column} sx={headCellSx}>{t(`columns.${column}`)}</TableCell>
                  ))}
                </TableRow>
              </TableHead>
              <TableBody>
                {requests.data.items.map((request) => (
                  <TableRow key={request.id}>
                    <TableCell sx={cellSx}>{request.place?.name ?? "N/A"}</TableCell>
                    <TableCell sx={cellSx}>{request.place?.city}, {request.place?.country}</TableCell>
                    <TableCell sx={cellSx}>{request.user?.username ?? "N/A"}</TableCell>
                    {view === "all" && <TableCell>{getStatusChip(statusOf(request))}</TableCell>}
                    <TableCell sx={cellSx}>{formatDate(request.created_at)}</TableCell>
                    {view === "all" && (
                      <TableCell sx={cellSx}>
                        {request.place?.updated_at ? formatDate(request.place.updated_at) : "N/A"}
                      </TableCell>
                    )}
                    <TableCell>
                      <IconButton onClick={() => actions.handleViewDetails(request)} sx={{ color: "primary.main" }} size="small" aria-label={t("actions.view")}>
                        <Visibility />
                      </IconButton>
                      {request.place?.is_valid !== false && (
                        <>
                          <IconButton onClick={() => actions.handleEdit(request)} sx={{ color: "primary.main" }} size="small" aria-label={t("actions.edit")}>
                            <Edit />
                          </IconButton>
                          <IconButton onClick={() => actions.handleRemove(request)} sx={{ color: colors.error }} size="small" aria-label={t("actions.remove")}>
                            <Delete />
                          </IconButton>
                        </>
                      )}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </TableContainer>
          <TablePagination
            component="div"
            count={requests.data.total}
            page={page}
            rowsPerPage={rowsPerPage}
            rowsPerPageOptions={ROWS_PER_PAGE_OPTIONS}
            onPageChange={(_event, next) => setPage(next)}
            onRowsPerPageChange={(event) => {
              setRowsPerPage(Number(event.target.value));
              setPage(0);
            }}
            sx={tablePaginationSx}
          />
        </Paper>
      )}

      <ModerationDetailDialog
        open={actions.detailDialogOpen}
        onClose={actions.closeDialog}
        selectedRequest={actions.selectedRequest}
        onApprove={actions.handleApprove}
        onReject={actions.handleReject}
        isApproving={actions.isApproving}
        isRejecting={actions.isRejecting}
      />

      {/* Edited from the moderation lists: no report to resolve here */}
      <AdminSpotEditDialog
        place={actions.editingPlace}
        onClose={actions.closeEdit}
        onSaved={() => void actions.handleSpotSaved()}
        canResolve={false}
      />

      <RemoveSpotDialog
        spot={actions.removingPlace}
        onCancel={actions.cancelRemove}
        onConfirm={actions.confirmRemove}
        isPending={actions.isRemoving}
      />
    </Box>
  );
}
