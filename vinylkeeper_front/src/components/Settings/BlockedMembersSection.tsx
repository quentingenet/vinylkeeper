import { useState } from "react";
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  CircularProgress,
  List,
  ListItem,
  ListItemText,
  Typography,
} from "@mui/material";
import { Block } from "@mui/icons-material";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { userApiService, type BlockedMember } from "@services/UserApiService";
import { useUserContext } from "@contexts/UserContext";
import BlockMemberDialog from "@components/Members/BlockMemberDialog";
import { queryKeys } from "@utils/queryKeys";
import { formatLocale } from "@utils/i18n";

/** The members the user blocked, each with Unblock after a confirmation. */
export default function BlockedMembersSection() {
  const { t } = useTranslation("settingsUsersVk");
  const { currentUser } = useUserContext();
  const queryClient = useQueryClient();
  const [unblocking, setUnblocking] = useState<BlockedMember | null>(null);
  const queryKey = queryKeys.blockedMembers(currentUser?.user_uuid);

  const { data: members, isLoading, error } = useQuery({
    queryKey,
    queryFn: userApiService.getBlockedMembers,
    enabled: !!currentUser?.user_uuid,
  });

  const unblock = async () => {
    if (!unblocking) return;
    await userApiService.unblockMember(unblocking.user_uuid);
    setUnblocking(null);
    void queryClient.invalidateQueries({ queryKey });
    // Their collections, wishlist and additions show again
    void queryClient.invalidateQueries({ queryKey: queryKeys.collections.public.all() });
    void queryClient.invalidateQueries({ queryKey: queryKeys.dashboard.stats() });
    void queryClient.invalidateQueries({ queryKey: queryKeys.spinningNow.all() });
    void queryClient.invalidateQueries({ queryKey: queryKeys.wishlist.all() });
  };

  return (
    <Card sx={{ mb: 4 }}>
      <CardContent>
        <Box sx={{ display: "flex", alignItems: "center", mb: 2 }}>
          <Block sx={{ color: "primary.main", mr: 1 }} />
          <Typography variant="h6">{t("blocking.section.title")}</Typography>
        </Box>
        <Typography variant="body2" sx={{ color: "text.secondary", mb: 2 }}>
          {t("blocking.section.description")}
        </Typography>
        {isLoading && <CircularProgress size={24} aria-label={t("common:actions.loading")} />}
        {error && <Alert severity="error">{t("blocking.section.loadError")}</Alert>}
        {members && members.length === 0 && (
          <Typography variant="body2">{t("blocking.section.empty")}</Typography>
        )}
        {members && members.length > 0 && (
          <List disablePadding aria-label={t("blocking.section.title")}>
            {members.map((member) => (
              <ListItem
                key={member.user_uuid}
                disableGutters
                divider
                secondaryAction={
                  <Button size="small" variant="outlined" onClick={() => setUnblocking(member)}>
                    {t("blocking.unblock.action")}
                  </Button>
                }
              >
                <ListItemText
                  primary={member.username}
                  secondary={t("blocking.section.since", {
                    date: new Date(member.blocked_at).toLocaleDateString(formatLocale()),
                  })}
                />
              </ListItem>
            ))}
          </List>
        )}
      </CardContent>
      {unblocking && (
        <BlockMemberDialog
          open
          action="unblock"
          username={unblocking.username}
          onConfirm={unblock}
          onClose={() => setUnblocking(null)}
        />
      )}
    </Card>
  );
}
