import { useState } from "react";
import {
  Alert,
  Box,
  Chip,
  CircularProgress,
  IconButton,
  Paper,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TablePagination,
  TableRow,
  TextField,
  Tooltip,
  Typography,
} from "@mui/material";
import { Delete, Group, PersonOff, RestartAlt } from "@mui/icons-material";
import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { adminApiService, type ManagedMember } from "@services/AdminApiService";
import { queryKeys } from "@utils/queryKeys";
import { useDebounce } from "@hooks/useDebounce";
import { ADMIN_LIVE_QUERY, formatDate, tablePaginationSx } from "@components/Admin/adminUtils";
import { ReportFeedback } from "@components/Admin/AdminReportList";
import MemberActionDialog, { type MemberAction } from "@components/Admin/MemberActionDialog";
import { useReportFeedback } from "@components/Admin/reportListState";
import { colors } from "@styles/colors";
import { useTranslation } from "react-i18next";

const COLUMNS = ["username", "collections", "createdAt", "lastSeen", "status", "actions"] as const;
const ROWS_PER_PAGE_OPTIONS = [10, 25, 50];

interface MemberChange {
  kind: MemberAction["kind"] | "enable";
  username: string;
  userUuid: string;
}

const CHANGES: Record<MemberChange["kind"], (userUuid: string) => Promise<void>> = {
  disable: (userUuid) => adminApiService.disableMember(userUuid),
  enable: (userUuid) => adminApiService.enableMember(userUuid),
  delete: (userUuid) => adminApiService.deleteMember(userUuid),
};

/** The accounts: found by username, disabled, enabled again or deleted. Admins are listed only. */
export default function MembersPanel() {
  const { t } = useTranslation("admin");
  const queryClient = useQueryClient();
  const [typed, setTyped] = useState("");
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(0);
  const [rowsPerPage, setRowsPerPage] = useState(ROWS_PER_PAGE_OPTIONS[0]);
  const [action, setAction] = useState<MemberAction | null>(null);
  const { feedback, clear, succeeded, failed } = useReportFeedback();

  useDebounce(
    () => {
      if (typed.trim() === search) return;
      setSearch(typed.trim());
      setPage(0);
    },
    300,
    [typed]
  );

  const members = useQuery({
    queryKey: queryKeys.moderation.members(search, page + 1, rowsPerPage),
    queryFn: () => adminApiService.getMembers(search, page + 1, rowsPerPage),
    ...ADMIN_LIVE_QUERY,
    placeholderData: keepPreviousData,
  });

  const change = useMutation({
    mutationFn: ({ kind, userUuid }: MemberChange) => CHANGES[kind](userUuid),
    onSuccess: (_, { kind, username }) => {
      succeeded(t(`members.${kind}Done`, { name: username }));
      // The last account of a page was deleted
      if (kind === "delete" && members.data?.items.length === 1 && page > 0) setPage(page - 1);
      void queryClient.invalidateQueries({ queryKey: queryKeys.moderation.allMembers() });
      if (kind === "delete") {
        // Their collections, spots and blocks go with the account, and what was reported in them
        for (const queryKey of [
          queryKeys.moderation.stats(),
          queryKeys.moderation.all(),
          queryKeys.moderation.pending(),
          queryKeys.moderation.allPlaceReports(),
          queryKeys.moderation.allCollectionReports(),
          queryKeys.moderation.userBlocks(),
        ]) {
          void queryClient.invalidateQueries({ queryKey });
        }
      }
      // Their collections leave the community, or come back
      void queryClient.invalidateQueries({ queryKey: queryKeys.collections.public.all() });
    },
    onError: failed(t("members.failed")),
  });

  const confirm = (confirmed: MemberAction) => {
    setAction(null);
    change.mutate(confirmed);
  };

  const status = (member: ManagedMember) => {
    if (!member.is_active) return <Chip label={t("members.disabled")} color="error" size="small" />;
    if (member.is_admin) return <Chip label={t("members.admin")} color="primary" size="small" />;
    return <Chip label={t("members.active")} color="success" size="small" />;
  };

  const actions = (member: ManagedMember) => {
    if (member.is_admin) return null;
    const target = { username: member.username, userUuid: member.user_uuid };
    const name = { name: member.username };
    return (
      <>
        {member.is_active ? (
          <Tooltip title={t("members.disable", name)}>
            <IconButton
              size="small"
              aria-label={t("members.disable", name)}
              disabled={change.isPending}
              onClick={() => setAction({ kind: "disable", ...target })}
              sx={{ color: "primary.main" }}
            >
              <PersonOff />
            </IconButton>
          </Tooltip>
        ) : (
          <Tooltip title={t("members.enable", name)}>
            <IconButton
              size="small"
              aria-label={t("members.enable", name)}
              disabled={change.isPending}
              onClick={() => change.mutate({ kind: "enable", ...target })}
              sx={{ color: "primary.main" }}
            >
              <RestartAlt />
            </IconButton>
          </Tooltip>
        )}
        <Tooltip title={t("members.delete", name)}>
          <IconButton
            size="small"
            aria-label={t("members.delete", name)}
            disabled={change.isPending}
            onClick={() => setAction({ kind: "delete", ...target })}
            sx={{ color: colors.error }}
          >
            <Delete />
          </IconButton>
        </Tooltip>
      </>
    );
  };

  return (
    <Paper sx={{ bgcolor: colors.surface, color: colors.textLight, p: { xs: 1.5, sm: 2 }, mb: 4 }}>
      <ReportFeedback feedback={feedback} onClose={clear} />
      <Box sx={{ display: "flex", alignItems: "center", gap: 1, mb: 1 }}>
        <Group sx={{ color: "primary.main" }} />
        <Typography variant="h5" sx={{ color: "primary.main", fontSize: { xs: "1.25rem", sm: "1.5rem" } }}>
          {t("members.title", { total: members.data?.total ?? 0 })}
        </Typography>
      </Box>
      <Typography variant="body2" sx={{ color: "text.secondary", mb: 2 }}>
        {t("members.description")}
      </Typography>
      <TextField
        size="small"
        label={t("members.search")}
        value={typed}
        onChange={(event) => setTyped(event.target.value)}
        autoComplete="off"
        sx={{ mb: 2, width: "100%", maxWidth: 320 }}
      />

      {members.isError && <Alert severity="error">{t("members.loadError")}</Alert>}
      {members.isPending && (
        <Box sx={{ display: "flex", justifyContent: "center", p: 2 }}>
          <CircularProgress aria-label={t("members.loading")} />
        </Box>
      )}
      {members.data?.items.length === 0 && <Typography variant="body2">{t("members.empty")}</Typography>}
      {members.data && members.data.items.length > 0 && (
        <>
          <Box sx={{ overflowX: "auto" }}>
            <Table size="small" sx={{ whiteSpace: "nowrap" }}>
              <TableHead>
                <TableRow>
                  {COLUMNS.map((column) => (
                    <TableCell key={column} sx={{ color: "primary.main", fontWeight: "bold" }}>
                      {t(`members.columns.${column}`)}
                    </TableCell>
                  ))}
                </TableRow>
              </TableHead>
              <TableBody>
                {members.data.items.map((member) => (
                  <TableRow key={member.user_uuid}>
                    <TableCell sx={{ color: colors.textLight }}>{member.username}</TableCell>
                    <TableCell sx={{ color: colors.textLight }}>
                      {member.collections_count} ({member.public_collections_count})
                    </TableCell>
                    <TableCell sx={{ color: colors.textLight }}>{formatDate(member.created_at)}</TableCell>
                    <TableCell sx={{ color: colors.textLight }}>
                      {member.last_seen_at ? formatDate(member.last_seen_at) : t("members.never")}
                    </TableCell>
                    <TableCell>{status(member)}</TableCell>
                    <TableCell>{actions(member)}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </Box>
          <TablePagination
            component="div"
            count={members.data.total}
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
        </>
      )}

      {action && <MemberActionDialog action={action} onCancel={() => setAction(null)} onConfirm={confirm} />}
    </Paper>
  );
}
