import { useState, type MouseEvent } from "react";
import { IconButton, Tooltip } from "@mui/material";
import MoreVertIcon from "@mui/icons-material/MoreVert";
import { useQueryClient } from "@tanstack/react-query";
import { useLocation, useNavigate } from "react-router-dom";
import AppMenu from "@components/UI/AppMenu";
import AppMenuItem from "@components/UI/AppMenuItem";
import ReportCollectionDialog from "@components/Collections/ReportCollectionDialog";
import BlockMemberDialog from "@components/Members/BlockMemberDialog";
import { userApiService } from "@services/UserApiService";
import { useUserContext } from "@contexts/UserContext";
import { queryKeys } from "@utils/queryKeys";
import { communityListAfterBlock, type BlockedOwnerState } from "@utils/collectionsBackTo";
import { useTranslation } from "react-i18next";

interface CollectionReportMenuProps {
  collectionId: number;
  collectionName: string;
  ownerUuid?: string;
  ownerUsername?: string;
}

/**
 * A discreet "more" menu on the page of a public collection of someone else, with "Report abuse"
 * and "Block this user". The page decides when it shows (logged in, not the owner, public collection).
 */
export default function CollectionReportMenu({
  collectionId,
  collectionName,
  ownerUuid,
  ownerUsername,
}: CollectionReportMenuProps) {
  const { t } = useTranslation("collections");
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [reporting, setReporting] = useState(false);
  const [blocking, setBlocking] = useState(false);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const location = useLocation();
  const { currentUser } = useUserContext();

  const block = async () => {
    if (!ownerUuid) return;
    await userApiService.blockMember(ownerUuid);
    setBlocking(false);
    // The community list refreshes itself once the cards of the member have faded out
    void queryClient.invalidateQueries({ queryKey: queryKeys.dashboard.stats() });
    void queryClient.invalidateQueries({ queryKey: queryKeys.spinningNow.all() });
    void queryClient.invalidateQueries({ queryKey: queryKeys.wishlist.all() });
    void queryClient.invalidateQueries({ queryKey: queryKeys.blockedMembers(currentUser?.user_uuid) });
    const state: BlockedOwnerState = { blockedOwnerUuid: ownerUuid };
    void navigate(communityListAfterBlock(location.state), { replace: true, state });
    queryClient.removeQueries({ queryKey: queryKeys.collections.detail(collectionId) });
  };

  return (
    <>
      <Tooltip title={t("report.more")}>
        <IconButton
          size="small"
          aria-label={t("report.more")}
          aria-haspopup="menu"
          onClick={(event: MouseEvent<HTMLElement>) => setAnchor(event.currentTarget)}
          sx={{ color: "text.secondary" }}
        >
          <MoreVertIcon fontSize="small" />
        </IconButton>
      </Tooltip>
      <AppMenu anchorEl={anchor} onClose={() => setAnchor(null)}>
        <AppMenuItem
          label={t("report.action")}
          onClick={() => {
            setAnchor(null);
            setReporting(true);
          }}
        />
        {ownerUuid && ownerUsername && (
          <AppMenuItem
            label={t("block.action")}
            onClick={() => {
              setAnchor(null);
              setBlocking(true);
            }}
          />
        )}
      </AppMenu>
      <ReportCollectionDialog
        open={reporting}
        onClose={() => setReporting(false)}
        collectionId={collectionId}
        collectionName={collectionName}
      />
      {ownerUuid && ownerUsername && (
        <BlockMemberDialog
          open={blocking}
          action="block"
          username={ownerUsername}
          onConfirm={block}
          onClose={() => setBlocking(false)}
        />
      )}
    </>
  );
}
