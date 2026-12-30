import React, { useState } from "react";
import {
  Box,
  Typography,
  Paper,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TableRow,
  TablePagination,
  Alert,
  CircularProgress,
  IconButton,
  Snackbar,
} from "@mui/material";
import { Visibility, AdminPanelSettings, Edit, Delete } from "@mui/icons-material";
import { useQuery } from "@tanstack/react-query";
import { queryKeys } from "@utils/queryKeys";
import { adminApiService } from "@services/AdminApiService";
import { useUserContext } from "@contexts/UserContext";
import useDetectMobile from "@hooks/useDetectMobile";
import { useModerationActions } from "@hooks/useModerationActions";
import ModerationStatsCards from "@components/Admin/ModerationStatsCards";
import ModerationDetailDialog from "@components/Admin/ModerationDetailDialog";
import PlaceReportsPanel from "@components/Admin/PlaceReportsPanel";
import CollectionReportsPanel from "@components/Admin/CollectionReportsPanel";
import DiscogsUsagePanel from "@components/Admin/DiscogsUsagePanel";
import UserBlocksPanel from "@components/Admin/UserBlocksPanel";
import AdminSpotEditDialog from "@components/Admin/AdminSpotEditDialog";
import RemoveSpotDialog from "@components/Admin/RemoveSpotDialog";
import { ADMIN_LIVE_QUERY, getStatusChip, formatDate, tablePaginationSx } from "@components/Admin/adminUtils";
import { colors } from "@styles/colors";
import { useTranslation } from "react-i18next";

const ROWS_PER_PAGE_OPTIONS = [10, 25, 50];

const Admin: React.FC = () => {
  const { t } = useTranslation("admin");
  const { isMobile } = useDetectMobile();
  const { currentUser } = useUserContext();

  const [allPage, setAllPage] = useState(0);
  const [allRowsPerPage, setAllRowsPerPage] = useState(10);
  const [pendingPage, setPendingPage] = useState(0);
  const [pendingRowsPerPage, setPendingRowsPerPage] = useState(10);

  const isAdmin = currentUser?.is_admin === true;

  const {
    selectedRequest,
    detailDialogOpen,
    moderationActionError,
    feedback,
    closeFeedback,
    closeDialog,
    handleViewDetails,
    handleApprove,
    handleReject,
    editingPlace,
    handleEdit,
    closeEdit,
    handleSpotSaved,
    removingPlace,
    handleRemove,
    cancelRemove,
    confirmRemove,
    isRemoving,
    isApproving,
    isRejecting,
  } = useModerationActions();

  const { data: moderationData, isLoading: isLoadingRequests, error: requestsError } = useQuery({
    queryKey: queryKeys.moderation.list(allPage + 1, allRowsPerPage),
    queryFn: () => adminApiService.getModerationRequests(allPage + 1, allRowsPerPage),
    enabled: isAdmin,
    ...ADMIN_LIVE_QUERY,
    gcTime: 5 * 60 * 1000,
  });

  const { data: pendingData, isLoading: isLoadingPending } = useQuery({
    queryKey: queryKeys.moderation.pendingList(pendingPage + 1, pendingRowsPerPage),
    queryFn: () => adminApiService.getPendingModerationRequests(pendingPage + 1, pendingRowsPerPage),
    enabled: isAdmin,
    ...ADMIN_LIVE_QUERY,
    gcTime: 5 * 60 * 1000,
  });

  const { data: stats, isLoading: isLoadingStats } = useQuery({
    queryKey: queryKeys.moderation.stats(),
    queryFn: () => adminApiService.getModerationStats(),
    enabled: isAdmin,
    ...ADMIN_LIVE_QUERY,
    gcTime: 5 * 60 * 1000,
  });

  if (!isAdmin) {
    return (
      <Box
        sx={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          minHeight: "60vh",
          p: 3,
        }}
      >
        <AdminPanelSettings sx={{ fontSize: 64, color: "primary.main", mb: 2 }} />
        <Typography variant="h4" sx={{ color: "primary.main", mb: 2 }}>
          {t("page.deniedTitle")}
        </Typography>
        <Typography variant="body1" sx={{ color: colors.textLight, textAlign: "center" }}>
          {t("page.deniedText")}
        </Typography>
      </Box>
    );
  }

  return (
    <Box sx={{ p: { xs: 1, sm: 2, md: 3 }, maxWidth: isMobile ? "100dvw" : "1200px", margin: "0 auto" }}>
      <Snackbar
        open={feedback.open}
        autoHideDuration={4500}
        onClose={closeFeedback}
        anchorOrigin={{ vertical: "top", horizontal: "center" }}
      >
        <Alert severity={feedback.severity} variant="filled" onClose={closeFeedback} sx={{ width: "100%" }}>
          {feedback.message}
        </Alert>
      </Snackbar>

      <Box sx={{ display: "flex", alignItems: "center", mb: 3, flexWrap: "wrap" }}>
        <AdminPanelSettings sx={{ fontSize: { xs: 24, sm: 28, md: 32 }, color: "primary.main", mr: 2 }} />
        <Typography variant="h4" sx={{ color: "primary.main", fontSize: { xs: "1.5rem", sm: "2rem", md: "2.125rem" } }}>
          {t("page.title")}
        </Typography>
      </Box>

      <ModerationStatsCards stats={stats} isLoading={isLoadingStats} />

      {requestsError && (
        <Alert severity="error" sx={{ mb: 3 }}>{t("page.loadError")}</Alert>
      )}
      {moderationActionError && (
        <Alert severity="error" sx={{ mb: 3 }}>{moderationActionError}</Alert>
      )}

      <PlaceReportsPanel />

      <CollectionReportsPanel />

      <UserBlocksPanel />

      <DiscogsUsagePanel />

      {/* Pending Requests */}
      <Typography variant="h5" sx={{ color: "primary.main", mb: 2, fontSize: { xs: "1.25rem", sm: "1.5rem" } }}>
        {t("page.pending", { count: pendingData?.total ?? 0 })}
      </Typography>
      {isLoadingPending ? (
        <Box sx={{ display: "flex", justifyContent: "center", p: 4 }}>
          <CircularProgress />
        </Box>
      ) : pendingData && pendingData.items.length > 0 ? (
        <Paper sx={{ bgcolor: colors.surface, mb: 4, overflowX: "auto" }}>
          <TableContainer>
            <Table sx={{ minWidth: { xs: 300, sm: 650 } }}>
              <TableHead>
                <TableRow>
                  {["spot", "city", "user", "date", "actions"].map((h) => (
                    <TableCell key={h} sx={{ color: "primary.main", fontWeight: "bold", fontSize: { xs: "0.75rem", sm: "0.875rem" } }}>
                      {t(`columns.${h}`)}
                    </TableCell>
                  ))}
                </TableRow>
              </TableHead>
              <TableBody>
                {pendingData.items.map((request) => (
                  <TableRow key={request.id}>
                    <TableCell sx={{ color: colors.textLight, fontSize: { xs: "0.75rem", sm: "0.875rem" } }}>{request.place?.name ?? "N/A"}</TableCell>
                    <TableCell sx={{ color: colors.textLight, fontSize: { xs: "0.75rem", sm: "0.875rem" } }}>{request.place?.city}, {request.place?.country}</TableCell>
                    <TableCell sx={{ color: colors.textLight, fontSize: { xs: "0.75rem", sm: "0.875rem" } }}>{request.user?.username ?? "N/A"}</TableCell>
                    <TableCell sx={{ color: colors.textLight, fontSize: { xs: "0.75rem", sm: "0.875rem" } }}>{formatDate(request.created_at)}</TableCell>
                    <TableCell sx={{ whiteSpace: "nowrap" }}>
                      <IconButton onClick={() => handleViewDetails(request)} sx={{ color: "primary.main" }} size="small" aria-label={t("actions.view")}>
                        <Visibility />
                      </IconButton>
                      {request.place?.is_valid !== false && (
                        <>
                          <IconButton onClick={() => handleEdit(request)} sx={{ color: "primary.main" }} size="small" aria-label={t("actions.edit")}>
                            <Edit />
                          </IconButton>
                          <IconButton onClick={() => handleRemove(request)} sx={{ color: colors.error }} size="small" aria-label={t("actions.remove")}>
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
            count={pendingData.total}
            page={pendingPage}
            rowsPerPage={pendingRowsPerPage}
            rowsPerPageOptions={ROWS_PER_PAGE_OPTIONS}
            onPageChange={(_e, newPage) => setPendingPage(newPage)}
            onRowsPerPageChange={(e) => { setPendingRowsPerPage(parseInt(e.target.value, 10)); setPendingPage(0); }}
            sx={tablePaginationSx}
          />
        </Paper>
      ) : (
        <Alert severity="info" sx={{ mb: 4 }}>{t("page.noPending")}</Alert>
      )}

      {/* All Requests */}
      <Typography variant="h5" sx={{ color: "primary.main", mb: 2, fontSize: { xs: "1.25rem", sm: "1.5rem" } }}>
        {t("page.all", { count: moderationData?.total ?? 0 })}
      </Typography>
      {isLoadingRequests ? (
        <Box sx={{ display: "flex", justifyContent: "center", p: 4 }}>
          <CircularProgress />
        </Box>
      ) : moderationData ? (
        <Paper sx={{ bgcolor: colors.surface, overflowX: "auto" }}>
          <TableContainer>
            <Table sx={{ minWidth: { xs: 300, sm: 650 } }}>
              <TableHead>
                <TableRow>
                  {["spot", "city", "user", "status", "date", "updated", "actions"].map((h) => (
                    <TableCell key={h} sx={{ color: "primary.main", fontWeight: "bold", fontSize: { xs: "0.75rem", sm: "0.875rem" } }}>
                      {t(`columns.${h}`)}
                    </TableCell>
                  ))}
                </TableRow>
              </TableHead>
              <TableBody>
                {moderationData.items.map((request) => (
                  <TableRow key={request.id}>
                    <TableCell sx={{ color: colors.textLight, fontSize: { xs: "0.75rem", sm: "0.875rem" } }}>{request.place?.name ?? "N/A"}</TableCell>
                    <TableCell sx={{ color: colors.textLight, fontSize: { xs: "0.75rem", sm: "0.875rem" } }}>{request.place?.city}, {request.place?.country}</TableCell>
                    <TableCell sx={{ color: colors.textLight, fontSize: { xs: "0.75rem", sm: "0.875rem" } }}>{request.user?.username ?? "N/A"}</TableCell>
                    <TableCell>
                      {/* A spot taken off the map keeps its row, for the history */}
                      {getStatusChip(request.place?.is_valid === false && request.status?.name !== "rejected" ? "removed" : request.status?.name ?? "unknown")}
                    </TableCell>
                    <TableCell sx={{ color: colors.textLight, fontSize: { xs: "0.75rem", sm: "0.875rem" } }}>{formatDate(request.created_at)}</TableCell>
                    <TableCell sx={{ color: colors.textLight, fontSize: { xs: "0.75rem", sm: "0.875rem" } }}>{request.place?.updated_at ? formatDate(request.place.updated_at) : "N/A"}</TableCell>
                    <TableCell sx={{ whiteSpace: "nowrap" }}>
                      <IconButton onClick={() => handleViewDetails(request)} sx={{ color: "primary.main" }} size="small" aria-label={t("actions.view")}>
                        <Visibility />
                      </IconButton>
                      {request.place?.is_valid !== false && (
                        <>
                          <IconButton onClick={() => handleEdit(request)} sx={{ color: "primary.main" }} size="small" aria-label={t("actions.edit")}>
                            <Edit />
                          </IconButton>
                          <IconButton onClick={() => handleRemove(request)} sx={{ color: colors.error }} size="small" aria-label={t("actions.remove")}>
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
            count={moderationData.total}
            page={allPage}
            rowsPerPage={allRowsPerPage}
            rowsPerPageOptions={ROWS_PER_PAGE_OPTIONS}
            onPageChange={(_e, newPage) => setAllPage(newPage)}
            onRowsPerPageChange={(e) => { setAllRowsPerPage(parseInt(e.target.value, 10)); setAllPage(0); }}
            sx={tablePaginationSx}
          />
        </Paper>
      ) : null}

      <ModerationDetailDialog
        open={detailDialogOpen}
        onClose={closeDialog}
        selectedRequest={selectedRequest}
        onApprove={handleApprove}
        onReject={handleReject}
        isApproving={isApproving}
        isRejecting={isRejecting}
      />

      {/* Edited from the moderation lists: no report to resolve here */}
      <AdminSpotEditDialog place={editingPlace} onClose={closeEdit} onSaved={() => void handleSpotSaved()} canResolve={false} />

      <RemoveSpotDialog spot={removingPlace} onCancel={cancelRemove} onConfirm={confirmRemove} isPending={isRemoving} />
    </Box>
  );
};

export default Admin;
